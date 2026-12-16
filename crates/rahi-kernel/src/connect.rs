//! The governed connection (spec 059): resolve once, judge every address,
//! dial the pinned one, and complete TLS against the admitted name.
//!
//! `http.egress` hands the caller a [`crate::Permit`] and lets its own client
//! connect (spec 015 B-5). That leaves the name resolved by the caller, after
//! the kernel decided, so the address the kernel judged and the address the
//! socket reached can differ. For `net.connect` the chassis dials (D-2): only
//! the party that dials can pin the address and refuse loopback.
//!
//! The [`Connector`] holds the three seams spec 059 FR-002 allows, a
//! resolver, a dialer, and extra trust roots, and nothing else. The address
//! policy ([`address_policy`]) and the certificate verifier
//! (`rustls-platform-verifier`, checking the admitted name) are not seams:
//! every connector uses them, and an extra root can only add a trust anchor
//! to that verifier.
//!
//! Adjudication happens before this module is reached, in
//! [`crate::Governed::connect`], so nothing here resolves a name the
//! manifest did not admit (B-3).

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use rahi_types::Error;
use rustls_platform_verifier::Verifier;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{self, CertificateError, ClientConfig};

/// The bound on resolution, dial and handshake together (spec 059 B-7).
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(10);

/// The reason a decision names when no grant covers the host, port and
/// protocol (spec 059 B-3, B-8).
pub const REASON_NO_GRANT: &str = "no-grant";
/// The reason a decision names when the address policy refused an answer
/// (spec 059 B-4, B-5, B-8).
pub const REASON_ADDRESS_REFUSED: &str = "address-refused";
/// The reason a decision names when the certificate did not verify (spec 059
/// B-6, B-8).
pub const REASON_TLS_VERIFICATION: &str = "tls-verification";

/// What the address policy says about one resolved address (spec 059 B-5,
/// FR-001).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressPolicy {
    /// Reachable under any `net.connect` grant.
    Admit,
    /// Never reachable, whatever the grant says. Carries the range's name.
    RefuseAlways(String),
    /// Reachable only under a grant that declares `allow_private = true`.
    /// Carries the range's name.
    RefuseUnlessPrivate(String),
}

impl AddressPolicy {
    /// Whether a grant with `allow_private` may reach the address; `Err`
    /// carries the range that refuses it.
    fn admits(&self, allow_private: bool) -> Result<(), &str> {
        match self {
            Self::Admit => Ok(()),
            Self::RefuseUnlessPrivate(_) if allow_private => Ok(()),
            Self::RefuseAlways(range) | Self::RefuseUnlessPrivate(range) => Err(range),
        }
    }

    /// The same verdict, its range named as reached through an embedding.
    fn embedded_in(self, outer: &str) -> Self {
        match self {
            Self::Admit => Self::Admit,
            Self::RefuseAlways(range) => Self::RefuseAlways(format!("{outer} embedding {range}")),
            Self::RefuseUnlessPrivate(range) => {
                Self::RefuseUnlessPrivate(format!("{outer} embedding {range}"))
            }
        }
    }
}

/// The address policy of spec 059 B-5: one pure function over an address.
///
/// Loopback, unspecified, link-local, multicast and reserved space is always
/// refused; private and shared space is refused unless the grant opts in. An
/// IPv6 address that carries an IPv4 address in a form the cell can read
/// (IPv4-mapped, the RFC 6052 well-known NAT64 prefix, 6to4) is judged by the
/// IPv4 address it carries, exactly as if that had been the answer. One whose
/// embedded address cannot be read reliably, or whose form is deprecated, is
/// refused outright.
#[must_use]
pub fn address_policy(addr: IpAddr) -> AddressPolicy {
    match addr {
        IpAddr::V4(v4) => v4_policy(v4),
        IpAddr::V6(v6) => v6_policy(v6),
    }
}

/// The IPv4 half of [`address_policy`].
fn v4_policy(addr: Ipv4Addr) -> AddressPolicy {
    const ALWAYS: [(u32, u8, &str); 5] = [
        (0x0000_0000, 8, "0.0.0.0/8"),
        (0x7f00_0000, 8, "127.0.0.0/8"),
        (0xa9fe_0000, 16, "169.254.0.0/16"),
        (0xe000_0000, 4, "224.0.0.0/4"),
        (0xf000_0000, 4, "240.0.0.0/4"),
    ];
    const PRIVATE: [(u32, u8, &str); 4] = [
        (0x0a00_0000, 8, "10.0.0.0/8"),
        (0xac10_0000, 12, "172.16.0.0/12"),
        (0xc0a8_0000, 16, "192.168.0.0/16"),
        (0x6440_0000, 10, "100.64.0.0/10"),
    ];
    let bits = u32::from(addr);
    let within = |net: u32, len: u8| bits >> (32 - len) == net >> (32 - len);
    if let Some((_, _, name)) = ALWAYS.iter().find(|(net, len, _)| within(*net, *len)) {
        return AddressPolicy::RefuseAlways((*name).to_owned());
    }
    if let Some((_, _, name)) = PRIVATE.iter().find(|(net, len, _)| within(*net, *len)) {
        return AddressPolicy::RefuseUnlessPrivate((*name).to_owned());
    }
    AddressPolicy::Admit
}

/// The IPv6 half of [`address_policy`].
fn v6_policy(addr: Ipv6Addr) -> AddressPolicy {
    let bits = u128::from(addr);
    let within = |net: u128, len: u32| bits >> (128 - len) == net >> (128 - len);
    let low32 = || Ipv4Addr::from((bits & 0xffff_ffff) as u32);

    if bits == 0 {
        return AddressPolicy::RefuseAlways("::/128".to_owned());
    }
    if bits == 1 {
        return AddressPolicy::RefuseAlways("::1/128".to_owned());
    }
    // IPv4-mapped: the low 32 bits are the address.
    if within(0xffff_0000_0000, 96) {
        return v4_policy(low32()).embedded_in("::ffff:0:0/96");
    }
    // SIIT IPv4-translated (RFC 2765), deprecated.
    if within(0xffff_0000_0000_0000, 96) {
        return AddressPolicy::RefuseAlways("::ffff:0:0:0/96".to_owned());
    }
    // IPv4-compatible, deprecated; `::` and `::1` were judged above.
    if within(0, 96) {
        return AddressPolicy::RefuseAlways("::/96".to_owned());
    }
    // RFC 6052 well-known NAT64: the low 32 bits are the address.
    if within(0x0064_ff9b_u128 << 96, 96) {
        return v4_policy(low32()).embedded_in("64:ff9b::/96");
    }
    // RFC 8215 local-use NAT64, whose embedding depends on a prefix length the
    // cell cannot know.
    if within(0x0064_ff9b_0001_u128 << 80, 48) {
        return AddressPolicy::RefuseAlways("64:ff9b:1::/48".to_owned());
    }
    // Teredo, whose IPv4 is obfuscated.
    if within(0x2001_u128 << 112, 32) {
        return AddressPolicy::RefuseAlways("2001::/32".to_owned());
    }
    // 6to4: bits 16 to 47 are the address.
    if within(0x2002_u128 << 112, 16) {
        let embedded = Ipv4Addr::from(((bits >> 80) & 0xffff_ffff) as u32);
        return v4_policy(embedded).embedded_in("2002::/16");
    }
    if within(0xfe80_u128 << 112, 10) {
        return AddressPolicy::RefuseAlways("fe80::/10".to_owned());
    }
    if within(0xff00_u128 << 112, 8) {
        return AddressPolicy::RefuseAlways("ff00::/8".to_owned());
    }
    if within(0xfc00_u128 << 112, 7) {
        return AddressPolicy::RefuseUnlessPrivate("fc00::/7".to_owned());
    }
    AddressPolicy::Admit
}

/// What a resolver returns: every address the name answered with.
pub type ResolveFuture = Pin<Box<dyn Future<Output = io::Result<Vec<SocketAddr>>> + Send>>;

/// What a dialer returns: a TCP stream to the address it was given.
pub type DialFuture = Pin<Box<dyn Future<Output = io::Result<TcpStream>> + Send>>;

/// Name to addresses: the first seam of spec 059 FR-002.
pub trait Resolve: Send + Sync {
    /// Every address `host` answers with, each carrying `port`.
    fn resolve(&self, host: &str, port: u16) -> ResolveFuture;
}

impl<F> Resolve for F
where
    F: Fn(&str, u16) -> ResolveFuture + Send + Sync,
{
    fn resolve(&self, host: &str, port: u16) -> ResolveFuture {
        self(host, port)
    }
}

/// Address to TCP stream: the second seam of spec 059 FR-002.
pub trait Dial: Send + Sync {
    /// A TCP stream to `addr`.
    fn dial(&self, addr: SocketAddr) -> DialFuture;
}

impl<F> Dial for F
where
    F: Fn(SocketAddr) -> DialFuture + Send + Sync,
{
    fn dial(&self, addr: SocketAddr) -> DialFuture {
        self(addr)
    }
}

/// The system resolver, `tokio::net::lookup_host`.
fn system_resolve(host: &str, port: u16) -> ResolveFuture {
    let host = host.to_owned();
    Box::pin(async move {
        Ok(tokio::net::lookup_host((host.as_str(), port))
            .await?
            .collect())
    })
}

/// The system dialer, `TcpStream::connect`.
fn system_dial(addr: SocketAddr) -> DialFuture {
    Box::pin(TcpStream::connect(addr))
}

/// Resolves, judges, dials and verifies one connection (spec 059 B-4 to B-7).
///
/// Build it with [`Connector::new`] when the seams matter (tests) or
/// [`Connector::system`] for the production ones; [`crate::Governed::connect`]
/// uses a shared system connector.
#[derive(Clone)]
pub struct Connector {
    resolver: Arc<dyn Resolve>,
    dialer: Arc<dyn Dial>,
    tls: Arc<ClientConfig>,
    deadline: Duration,
}

impl fmt::Debug for Connector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connector")
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

impl Connector {
    /// A connector over a resolver, a dialer, and extra trust roots (spec 059
    /// FR-002).
    ///
    /// The roots are handed to `rustls-platform-verifier`'s extra-roots
    /// constructor: they add anchors to the platform trust store and change
    /// nothing else about verification, the name check included.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the verifier refuses a root or the TLS
    /// configuration cannot be built.
    pub fn new(
        resolver: Arc<dyn Resolve>,
        dialer: Arc<dyn Dial>,
        extra_roots: Vec<CertificateDer<'static>>,
    ) -> Result<Self, Error> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = Verifier::new_with_extra_roots(extra_roots, Arc::clone(&provider))
            .map_err(|err| Error::Config(format!("the TLS verifier refused a root: {err}")))?;
        let tls = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .map_err(|err| Error::Config(format!("the TLS configuration does not build: {err}")))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        Ok(Self {
            resolver,
            dialer,
            tls: Arc::new(tls),
            deadline: DEFAULT_DEADLINE,
        })
    }

    /// The production connector: the system resolver, `TcpStream::connect`,
    /// and the platform trust store alone.
    ///
    /// # Errors
    ///
    /// As [`Connector::new`].
    pub fn system() -> Result<Self, Error> {
        Self::new(Arc::new(system_resolve), Arc::new(system_dial), Vec::new())
    }

    /// The system connector, built once per process.
    pub(crate) fn shared() -> Result<Self, Error> {
        static SHARED: OnceLock<Connector> = OnceLock::new();
        if let Some(connector) = SHARED.get() {
            return Ok(connector.clone());
        }
        let connector = Self::system()?;
        Ok(SHARED.get_or_init(|| connector).clone())
    }

    /// This connector with a shorter deadline (spec 059 B-7). A deadline
    /// longer than [`DEFAULT_DEADLINE`] is clamped to it: a caller may
    /// shorten the bound and never lengthen it.
    #[must_use]
    pub fn within(mut self, deadline: Duration) -> Self {
        self.deadline = deadline.min(DEFAULT_DEADLINE);
        self
    }

    /// The bound on resolution, dial and handshake together.
    #[must_use]
    pub fn deadline(&self) -> Duration {
        self.deadline
    }

    /// Resolve `host` once, judge every answer, dial the pinned address and
    /// complete TLS against `host`.
    pub(crate) async fn open(
        &self,
        host: &str,
        port: u16,
        allow_private: bool,
    ) -> Result<(TlsStream<TcpStream>, SocketAddr), Failure> {
        // Before anything leaves the cell: a host the handshake could not
        // verify is not worth a DNS query.
        let name = ServerName::try_from(host.to_owned()).map_err(|err| {
            Failure::Upstream(Error::Validation(format!(
                "{host:?} is not a name a certificate can be verified against: {err}"
            )))
        })?;
        let deadline = Instant::now() + self.deadline;
        let bounded = |stage: &'static str| {
            move |_| {
                Failure::Upstream(Error::Upstream(format!(
                    "net.connect to {host}:{port} ran out of its {:?} deadline while {stage}",
                    self.deadline
                )))
            }
        };

        let addrs = tokio::time::timeout_at(deadline, self.resolver.resolve(host, port))
            .await
            .map_err(bounded("resolving"))?
            .map_err(|err| {
                Failure::Upstream(Error::Upstream(format!("{host} does not resolve: {err}")))
            })?;
        if addrs.is_empty() {
            return Err(Failure::Upstream(Error::Upstream(format!(
                "{host} resolved to no address"
            ))));
        }
        // D-4: one refused answer refuses the whole connection.
        for addr in &addrs {
            if let Err(range) = address_policy(addr.ip()).admits(allow_private) {
                return Err(Failure::Refused {
                    address: addr.ip(),
                    range: range.to_owned(),
                });
            }
        }

        let mut refusals = Vec::new();
        let mut dialed = None;
        for addr in addrs {
            match tokio::time::timeout_at(deadline, self.dialer.dial(addr))
                .await
                .map_err(bounded("dialing"))?
            {
                Ok(stream) => {
                    dialed = Some((stream, addr));
                    break;
                }
                Err(err) => refusals.push(format!("{addr}: {err}")),
            }
        }
        let Some((tcp, peer)) = dialed else {
            return Err(Failure::Upstream(Error::Upstream(format!(
                "no address of {host} accepted a connection on port {port}: {}",
                refusals.join("; ")
            ))));
        };

        let tls = TlsConnector::from(Arc::clone(&self.tls));
        match tokio::time::timeout_at(deadline, tls.connect(name, tcp))
            .await
            .map_err(bounded("completing the TLS handshake"))?
        {
            Ok(stream) => Ok((stream, peer)),
            Err(err) => Err(handshake_failure(host, peer, &err)),
        }
    }
}

/// Why a connection admitted by the gate did not open.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The address policy refused an answer (B-4, B-5): a decision.
    Refused {
        /// The refused address.
        address: IpAddr,
        /// The range that refused it.
        range: String,
    },
    /// The certificate did not verify (B-6): a decision.
    Tls {
        /// The verifier's error class.
        class: &'static str,
        /// What the verifier said.
        detail: String,
    },
    /// Resolution, dial, handshake transport or the deadline (B-7): not a
    /// decision, because nothing the policy decided failed.
    Upstream(Error),
}

/// Sort a handshake error into a verification refusal or a transport fault.
fn handshake_failure(host: &str, peer: SocketAddr, err: &io::Error) -> Failure {
    let rustls_error = err
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    if let Some(rustls::Error::InvalidCertificate(cert)) = rustls_error {
        return Failure::Tls {
            class: certificate_class(cert),
            detail: format!("the certificate {peer} presented for {host} does not verify: {cert}"),
        };
    }
    Failure::Upstream(Error::Upstream(format!(
        "the TLS handshake with {host} at {peer} failed: {err}"
    )))
}

/// The stable class a ledgered `tls-verification` decision names.
fn certificate_class(err: &CertificateError) -> &'static str {
    match err {
        CertificateError::BadEncoding => "bad-encoding",
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => "expired",
        CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
            "not-valid-yet"
        }
        CertificateError::Revoked => "revoked",
        CertificateError::UnknownIssuer => "unknown-issuer",
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
            "not-valid-for-name"
        }
        CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. } => {
            "invalid-purpose"
        }
        CertificateError::ApplicationVerificationFailure => "application-verification-failure",
        _ => "other",
    }
}

/// A verified TLS connection to an admitted host, bound to one address for
/// its whole life (spec 059 B-4, B-6).
///
/// Read and write it as any tokio stream. Nothing re-resolves the name or
/// reconnects: a protocol's own referral is a new [`crate::Governed::connect`]
/// call, admitted afresh.
pub struct Connection {
    stream: TlsStream<TcpStream>,
    peer: SocketAddr,
    host: String,
    protocol: String,
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("host", &self.host)
            .field("peer", &self.peer)
            .field("protocol", &self.protocol)
            .finish_non_exhaustive()
    }
}

impl Connection {
    pub(crate) fn new(
        stream: TlsStream<TcpStream>,
        peer: SocketAddr,
        host: &str,
        protocol: &str,
    ) -> Self {
        Self {
            stream,
            peer,
            host: host.to_owned(),
            protocol: protocol.to_owned(),
        }
    }

    /// The pinned address: the one address this connection reached.
    #[must_use]
    pub fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// The admitted host, which the certificate was verified against.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The admitted port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.peer.port()
    }

    /// The admitted application protocol label.
    #[must_use]
    pub fn protocol(&self) -> &str {
        &self.protocol
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }
}

/// FR-001: every range at its first and last address and one outside it.
#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn policy(text: &str) -> AddressPolicy {
        address_policy(text.parse().expect("an address literal"))
    }

    fn always(text: &str) -> bool {
        matches!(policy(text), AddressPolicy::RefuseAlways(_))
    }

    fn private(text: &str) -> bool {
        matches!(policy(text), AddressPolicy::RefuseUnlessPrivate(_))
    }

    fn admit(text: &str) -> bool {
        policy(text) == AddressPolicy::Admit
    }

    /// (first, last, one outside) for every always-refused IPv4 range.
    const V4_ALWAYS: [(&str, &str, &str); 5] = [
        ("0.0.0.0", "0.255.255.255", "1.0.0.0"),
        ("127.0.0.0", "127.255.255.255", "128.0.0.0"),
        ("169.254.0.0", "169.254.255.255", "169.255.0.0"),
        ("224.0.0.0", "239.255.255.255", "223.255.255.255"),
        ("240.0.0.0", "255.255.255.255", "223.255.255.254"),
    ];

    const V4_PRIVATE: [(&str, &str, &str); 4] = [
        ("10.0.0.0", "10.255.255.255", "11.0.0.0"),
        ("172.16.0.0", "172.31.255.255", "172.32.0.0"),
        ("192.168.0.0", "192.168.255.255", "192.169.0.0"),
        ("100.64.0.0", "100.127.255.255", "100.128.0.0"),
    ];

    const V6_ALWAYS: [(&str, &str, &str); 10] = [
        ("::", "::", "::2:0:0"),
        ("::1", "::1", "::1:0:0:0:1"),
        (
            "fe80::",
            "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "fec0::",
        ),
        (
            "ff00::",
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "feff::",
        ),
        ("::2", "::ffff:ffff", "::1:0:0"),
        ("::ffff:0:0:0", "::ffff:0:ffff:ffff", "::fffe:0:0:0"),
        (
            "64:ff9b:1::",
            "64:ff9b:1:ffff:ffff:ffff:ffff:ffff",
            "64:ff9b:2::",
        ),
        ("2001::", "2001:0:ffff:ffff:ffff:ffff:ffff:ffff", "2001:1::"),
        ("2002:7f00:1::1", "2002:7fff:ffff::1", "2002:8000::1"),
        (
            "::ffff:127.0.0.0",
            "::ffff:127.255.255.255",
            "::ffff:128.0.0.0",
        ),
    ];

    #[test]
    fn every_always_refused_range_is_refused_at_both_ends_and_not_beside() {
        for (first, last, outside) in V4_ALWAYS.into_iter().chain(V6_ALWAYS) {
            assert!(always(first), "{first} is refused: {:?}", policy(first));
            assert!(always(last), "{last} is refused: {:?}", policy(last));
            assert!(
                !always(outside),
                "{outside} is outside: {:?}",
                policy(outside)
            );
        }
    }

    #[test]
    fn every_private_range_is_refused_unless_allowed_at_both_ends_and_not_beside() {
        for (first, last, outside) in V4_PRIVATE {
            assert!(private(first), "{first}: {:?}", policy(first));
            assert!(private(last), "{last}: {:?}", policy(last));
            assert!(admit(outside), "{outside}: {:?}", policy(outside));
        }
        assert!(private("fc00::"));
        assert!(private("fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"));
        assert!(admit("fe00::"));
        assert!(admit("fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"));
    }

    #[test]
    fn an_embedded_ipv4_is_judged_as_if_answered_directly() {
        // IPv4-mapped.
        assert!(always("::ffff:127.0.0.1"));
        assert!(private("::ffff:10.0.0.1"));
        assert!(admit("::ffff:203.0.113.10"));
        // RFC 6052 well-known NAT64.
        assert!(always("64:ff9b::a9fe:a9fe"));
        assert!(always("64:ff9b::"));
        assert!(always("64:ff9b::ffff:ffff"));
        assert!(private("64:ff9b::a00:5"));
        assert!(admit("64:ff9b::cb00:710a"));
        assert!(
            admit("64:ff9b:0:0:0:1::"),
            "outside the /96 and outside every range"
        );
        // RFC 8215 local-use NAT64.
        assert!(always("64:ff9b:1::7f00:1"));
        // 6to4.
        assert!(always("2002:7f00:1::1"));
        assert!(private("2002:0a00:5::1"));
        assert!(admit("2002:cb00:710a::1"));
        assert!(always("2002::"), "6to4 for 0.0.0.0");
        assert!(
            always("2002:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            "6to4 for 255.255.255.255"
        );
        assert!(admit("2003::"));
        // Teredo and IPv4-compatible.
        assert!(always("2001:0:4136:e378::1"));
        assert!(always("::7f00:1"));
        // The cloud metadata address.
        assert!(always("169.254.169.254"));
    }

    #[test]
    fn a_refusal_names_its_range() {
        assert_eq!(
            policy("::ffff:127.0.0.1"),
            AddressPolicy::RefuseAlways("::ffff:0:0/96 embedding 127.0.0.0/8".to_owned())
        );
        assert_eq!(
            policy("10.0.0.5"),
            AddressPolicy::RefuseUnlessPrivate("10.0.0.0/8".to_owned())
        );
    }

    #[test]
    fn allow_private_widens_only_the_private_ranges() {
        assert!(policy("10.0.0.5").admits(true).is_ok());
        assert!(policy("10.0.0.5").admits(false).is_err());
        assert!(policy("127.0.0.1").admits(true).is_err());
        assert!(policy("::ffff:10.0.0.1").admits(true).is_ok());
    }

    #[test]
    fn a_caller_shortens_the_deadline_and_never_lengthens_it() {
        let connector = Connector::system().expect("the system connector builds");
        assert_eq!(connector.deadline(), DEFAULT_DEADLINE);
        let shorter = connector.clone().within(Duration::from_secs(2));
        assert_eq!(shorter.deadline(), Duration::from_secs(2));
        let longer = connector.within(Duration::from_secs(60));
        assert_eq!(longer.deadline(), DEFAULT_DEADLINE);
    }
}
