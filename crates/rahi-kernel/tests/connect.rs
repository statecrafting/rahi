//! A governed TLS connection (spec 059 AC-1 to AC-5, FR-002 to FR-004).
//!
//! Every connection test boots a real single-voter cell, because a refusal
//! that is not written to a real chain is not evidence of anything. The
//! resolver and the dialer are FR-002's seams: the resolver answers a fixed
//! set and counts its calls, and the dialer records the address it was asked
//! for and connects to a loopback TLS listener instead. The verifier is the
//! production one in every test (FR-004): the test's root reaches it only as
//! an extra trust anchor.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rahi_kernel::{
    CapabilityKind, Connector, DialFuture, Egress, Governed, Kernel, KernelOptions, Manifest,
    ResolveFuture, observe,
};
use rahi_ledger::{Decision, Ledger, LedgerSigner, Outcome};
use rahi_store::{EncKey, EncKeys, Store, StoreConfig, StoreHandle, StoreSecrets};
use rahi_types::{Error, Sub};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{self, ServerConfig};

/// The ceiling these tests connect under: one public grant, one that may
/// reach private space, and nothing else.
const MANIFEST: &str = include_str!("../testdata/manifests/connect.toml");

/// A public address outside every refused range (RFC 5737 TEST-NET-3).
const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10));

/// The greeting the listener writes once the handshake completes.
const GREETING: &[u8] = b"* OK governed\r\n";

// ------------------------------------------------------------ the fixture

/// What the seams saw.
#[derive(Default)]
struct Seen {
    resolved: AtomicUsize,
    dialed: Mutex<Vec<SocketAddr>>,
}

impl Seen {
    fn resolved(&self) -> usize {
        self.resolved.load(Ordering::SeqCst)
    }

    fn dialed(&self) -> Vec<SocketAddr> {
        self.dialed.lock().unwrap().clone()
    }
}

/// A root, a certificate it signed, and that certificate's key.
struct Pki {
    root: CertificateDer<'static>,
    leaf: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

/// Make `params` valid from a day ago for a month: a platform verifier
/// refuses a certificate that lives for decades.
fn valid_around_now(params: &mut CertificateParams) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch");
    let day = Duration::from_secs(86_400);
    let epoch = rcgen::date_time_ymd(1970, 1, 1);
    params.not_before = epoch + (now - day);
    params.not_after = epoch + (now + day * 30);
}

/// Mint a root and a leaf for `name`.
fn mint(name: &str) -> Pki {
    let root_key = KeyPair::generate().expect("a root key");
    let mut root = CertificateParams::new(Vec::<String>::new()).expect("root params");
    root.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    root.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    root.distinguished_name
        .push(DnType::CommonName, "rahi spec 059 test root");
    valid_around_now(&mut root);
    let root_cert = root.self_signed(&root_key).expect("the root signs itself");
    let issuer = Issuer::from_params(&root, &root_key);

    let leaf_key = KeyPair::generate().expect("a leaf key");
    let mut leaf = CertificateParams::new(vec![name.to_owned()]).expect("leaf params");
    leaf.distinguished_name.push(DnType::CommonName, name);
    leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    valid_around_now(&mut leaf);
    let leaf_cert = leaf
        .signed_by(&leaf_key, &issuer)
        .expect("the root signs the leaf");

    Pki {
        root: root_cert.der().clone(),
        leaf: leaf_cert.der().clone(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
    }
}

/// A loopback TLS listener presenting `pki`'s leaf, writing [`GREETING`] to
/// every client that completes the handshake.
async fn listener(pki: &Pki) -> SocketAddr {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(vec![pki.leaf.clone()], pki.key.clone_key())
        .expect("the server certificate");
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("a loopback listener");
    let addr = socket.local_addr().expect("its address");
    tokio::spawn(async move {
        while let Ok((tcp, _)) = socket.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(mut tls) = acceptor.accept(tcp).await {
                    let _ = tls.write_all(GREETING).await;
                    let _ = tls.shutdown().await;
                }
            });
        }
    });
    addr
}

/// A connector whose resolver answers `answers` and whose dialer reaches
/// `listener` whatever address it is asked for, trusting `root` besides the
/// platform store.
fn connector(
    answers: Vec<IpAddr>,
    listener: SocketAddr,
    root: CertificateDer<'static>,
) -> (Connector, Arc<Seen>) {
    let seen = Arc::new(Seen::default());
    let resolving = Arc::clone(&seen);
    let resolver = move |_host: &str, port: u16| -> ResolveFuture {
        resolving.resolved.fetch_add(1, Ordering::SeqCst);
        let addrs = answers
            .iter()
            .map(|ip| SocketAddr::new(*ip, port))
            .collect();
        Box::pin(async move { Ok(addrs) })
    };
    let dialing = Arc::clone(&seen);
    let dialer = move |addr: SocketAddr| -> DialFuture {
        dialing.dialed.lock().unwrap().push(addr);
        Box::pin(TcpStream::connect(listener))
    };
    let connector = Connector::new(Arc::new(resolver), Arc::new(dialer), vec![root])
        .expect("the connector builds");
    (connector, seen)
}

// ------------------------------------------------------------ the cell

fn free_addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], loopback_port()))
}

/// The workspace's loopback port allocator (spec 015 D-10): 20000..32000,
/// an offset from the process id, an exclusive lock per port, and a bind
/// probe before the port is handed out.
fn loopback_port() -> u16 {
    use std::fs::{File, OpenOptions};
    use std::net::{TcpListener, TcpStream};
    use std::sync::PoisonError;

    const FLOOR: u32 = 20_000;
    const SPAN: u32 = 12_000;
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

    let dir = std::env::temp_dir().join("rahi-test-ports");
    std::fs::create_dir_all(&dir).expect("the port lock directory");
    let offset = std::process::id().wrapping_mul(7919) % SPAN;
    loop {
        let n = u32::try_from(NEXT.fetch_add(1, Ordering::Relaxed)).expect("a u32");
        assert!(
            n < SPAN,
            "every test port in {FLOOR}..{} is taken",
            FLOOR + SPAN
        );
        let port = u16::try_from(FLOOR + (offset + n) % SPAN).expect("a u16 port");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{port}.lock")))
            .expect("a port lock file");
        // A child spawned while the probe was open can hold a copy of its
        // socket; such a port still answers after the probe is dropped.
        if lock.try_lock().is_ok()
            && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
            && TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err()
        {
            HELD.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(lock);
            return port;
        }
    }
}

fn store_config(data_dir: &Path) -> StoreConfig {
    StoreConfig {
        node_id: 1,
        nodes: Vec::new(),
        data_dir: data_dir.to_path_buf(),
        raft_addr: free_addr(),
        api_addr: free_addr(),
        secrets: StoreSecrets {
            secret_raft: "raft-secret-for-tests-0000".to_owned(),
            secret_api: "api-secret-for-tests-00000".to_owned(),
            enc_keys: EncKeys {
                active: "test".to_owned(),
                keys: vec![EncKey {
                    id: "test".to_owned(),
                    key: vec![7u8; 32],
                }],
            },
        },
        backup_keep_days: 1,
        s3: None,
    }
}

struct Cell {
    kernel: Kernel,
    store: StoreHandle,
    egress: Governed<Egress>,
    _node: Store,
    _dir: tempfile::TempDir,
}

impl Cell {
    /// Every decision the chain holds, after the appender has caught up.
    async fn chain_ids(&self) -> Vec<String> {
        self.kernel
            .flush(Duration::from_secs(10))
            .await
            .expect("the appender drains");
        let ledger = Ledger::open(
            self.store.clone(),
            LedgerSigner::from_seed([5u8; 32]),
            self.kernel.manifest_hash().clone(),
        )
        .await
        .expect("the chain reopens and verifies");
        ledger
            .records()
            .await
            .expect("records")
            .iter()
            .map(|r| r.record.id.clone())
            .collect()
    }
}

async fn boot() -> Cell {
    let manifest = Manifest::parse(MANIFEST).expect("the connect manifest parses");
    let dir = tempfile::tempdir().expect("a temp dir");
    let node = Store::open(&store_config(&dir.path().join("hiqlite")))
        .await
        .expect("a single-voter node opens");
    let store = node.handle();
    let ledger = Ledger::open(
        store.clone(),
        LedgerSigner::from_seed([5u8; 32]),
        manifest.hash().expect("hashes"),
    )
    .await
    .expect("the chain opens");
    let kernel = Kernel::boot_with(manifest, store.clone(), ledger, KernelOptions::default())
        .await
        .expect("the kernel boots");
    let egress = Governed::new(
        &kernel,
        "mail",
        CapabilityKind::NetConnect,
        "imap.example.com",
        Egress,
    )
    .expect("mail is declared");
    Cell {
        kernel,
        store,
        egress,
        _node: node,
        _dir: dir,
    }
}

/// Every decision observed in this test binary.
fn observed() -> &'static Mutex<Vec<Decision>> {
    static SEEN: OnceLock<Mutex<Vec<Decision>>> = OnceLock::new();
    SEEN.get_or_init(|| {
        observe::on_decision(|decision| {
            observed().lock().unwrap().push(decision.clone());
        });
        Mutex::new(Vec::new())
    })
}

fn observed_for(actor: &Sub) -> Vec<Decision> {
    observed()
        .lock()
        .unwrap()
        .iter()
        .filter(|d| &d.actor == actor)
        .cloned()
        .collect()
}

/// The one denial `actor` produced, asserted to lead `err`.
fn the_denial(actor: &Sub, err: &Error) -> Decision {
    assert_eq!(err.kind(), "denied", "{err}");
    let denials: Vec<Decision> = observed_for(actor)
        .into_iter()
        .filter(|d| d.outcome == Outcome::Deny)
        .collect();
    assert_eq!(denials.len(), 1, "exactly one denial: {denials:?}");
    let decision = denials.into_iter().next().unwrap();
    assert!(
        err.message().starts_with(decision.id.as_str()),
        "the error names the decision: {err}"
    );
    assert_eq!(decision.kind.as_str(), "net.connect");
    decision
}

// ------------------------------------------------------------ AC-1

#[tokio::test]
async fn ac1_a_granted_connection_dials_the_pinned_address_and_verifies_the_name() {
    let _ = observed();
    let cell = boot().await;
    let pki = mint("imap.example.com");
    let listening = listener(&pki).await;
    let (connector, seen) = connector(vec![PUBLIC], listening, pki.root.clone());
    let actor = Sub::new("ac1-actor");

    let mut connection = cell
        .egress
        .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
        .await
        .expect("the grant admits it and the certificate verifies");

    assert_eq!(seen.resolved(), 1, "resolved once");
    assert_eq!(
        seen.dialed(),
        vec![SocketAddr::new(PUBLIC, 993)],
        "the dialer is asked for exactly the resolved address"
    );
    assert_eq!(connection.peer(), SocketAddr::new(PUBLIC, 993));
    assert_eq!(connection.host(), "imap.example.com");
    assert_eq!(connection.port(), 993);
    assert_eq!(connection.protocol(), "imaps");

    let mut greeting = Vec::new();
    connection
        .read_to_end(&mut greeting)
        .await
        .expect("the verified stream reads");
    assert_eq!(greeting, GREETING);

    // Observed, with the pinned address, and never ledgered (B-8).
    let seen_decisions = observed_for(&actor);
    assert_eq!(seen_decisions.len(), 1, "{seen_decisions:?}");
    let admitted = &seen_decisions[0];
    assert_eq!(admitted.outcome, Outcome::Allow);
    assert_eq!(
        admitted.capability.as_ref().map(|c| c.as_str()),
        Some("mail-imaps")
    );
    let payload = admitted.payload.as_value();
    assert_eq!(payload["host"], "imap.example.com");
    assert_eq!(payload["port"], 993);
    assert_eq!(payload["protocol"], "imaps");
    assert_eq!(payload["address"], PUBLIC.to_string());
    assert!(
        !cell
            .chain_ids()
            .await
            .contains(&admitted.id.as_str().to_owned()),
        "an admitted connection is not ledgered"
    );
}

// ------------------------------------------------------------ AC-2

#[tokio::test]
async fn ac2_a_port_a_protocol_or_a_host_outside_the_grant_is_refused_before_any_packet() {
    let _ = observed();
    let cell = boot().await;
    let pki = mint("imap.example.com");
    let listening = listener(&pki).await;

    for (n, (host, port, protocol)) in [
        ("imap.example.com", 143, "imaps"),
        ("imap.example.com", 993, "imap"),
        ("smtp.example.com", 993, "imaps"),
    ]
    .into_iter()
    .enumerate()
    {
        let (connector, seen) = connector(vec![PUBLIC], listening, pki.root.clone());
        let actor = Sub::new(format!("ac2-actor-{n}"));
        let err = cell
            .egress
            .connect_with(&connector, &actor, host, port, protocol)
            .await
            .expect_err("outside the grant");
        let decision = the_denial(&actor, &err);
        let payload = decision.payload.as_value();
        assert_eq!(payload["reason"], "no-grant", "{host}:{port} {protocol}");
        assert_eq!(payload["host"], host);
        assert_eq!(payload["port"], port);
        assert_eq!(payload["protocol"], protocol);
        assert_eq!(seen.resolved(), 0, "{host}:{port} {protocol} was resolved");
        assert!(
            seen.dialed().is_empty(),
            "{host}:{port} {protocol} was dialed"
        );
        assert!(
            cell.chain_ids()
                .await
                .contains(&decision.id.as_str().to_owned()),
            "the refusal is ledgered"
        );
    }
}

// ------------------------------------------------------------ AC-3

#[tokio::test]
async fn ac3_a_refused_answer_refuses_the_connection_without_a_dial() {
    let _ = observed();
    let cell = boot().await;
    let pki = mint("imap.example.com");
    let listening = listener(&pki).await;

    let cases: [(&str, Vec<IpAddr>, &str, &str); 5] = [
        (
            "loopback",
            vec!["127.0.0.1".parse().unwrap()],
            "127.0.0.1",
            "127.0.0.0/8",
        ),
        (
            "metadata",
            vec!["169.254.169.254".parse().unwrap()],
            "169.254.169.254",
            "169.254.0.0/16",
        ),
        (
            "v6-loopback",
            vec!["::1".parse().unwrap()],
            "::1",
            "::1/128",
        ),
        (
            "mapped",
            vec!["::ffff:127.0.0.1".parse().unwrap()],
            "::ffff:127.0.0.1",
            "::ffff:0:0/96 embedding 127.0.0.0/8",
        ),
        (
            "mixed",
            vec![PUBLIC, "10.0.0.5".parse().unwrap()],
            "10.0.0.5",
            "10.0.0.0/8",
        ),
    ];
    for (label, answers, address, range) in cases {
        let (connector, seen) = connector(answers, listening, pki.root.clone());
        let actor = Sub::new(format!("ac3-actor-{label}"));
        let err = cell
            .egress
            .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
            .await
            .expect_err("a refused answer");
        let decision = the_denial(&actor, &err);
        let payload = decision.payload.as_value();
        assert_eq!(payload["reason"], "address-refused", "{label}");
        assert_eq!(payload["address"], address, "{label}");
        assert_eq!(payload["range"], range, "{label}");
        assert_eq!(
            decision.capability.as_ref().map(|c| c.as_str()),
            Some("mail-imaps"),
            "{label}"
        );
        assert!(err.message().contains(range), "{label}: {err}");
        assert_eq!(seen.resolved(), 1, "{label}");
        assert!(seen.dialed().is_empty(), "{label} was dialed");
        assert!(
            cell.chain_ids()
                .await
                .contains(&decision.id.as_str().to_owned()),
            "{label} is ledgered"
        );
    }
}

#[tokio::test]
async fn ac3_allow_private_admits_private_space_and_never_loopback() {
    let _ = observed();
    let cell = boot().await;
    let internal = Governed::new(
        &cell.kernel,
        "mail",
        CapabilityKind::NetConnect,
        "imap.internal.example",
        Egress,
    )
    .expect("declared");
    let pki = mint("imap.internal.example");
    let listening = listener(&pki).await;
    let private: IpAddr = "10.0.0.5".parse().unwrap();

    let (connector_private, seen) = connector(vec![private], listening, pki.root.clone());
    let actor = Sub::new("ac3-private-actor");
    let connection = internal
        .connect_with(
            &connector_private,
            &actor,
            "imap.internal.example",
            993,
            "imaps",
        )
        .await
        .expect("allow_private admits 10.0.0.5");
    assert_eq!(connection.peer(), SocketAddr::new(private, 993));
    assert_eq!(seen.dialed(), vec![SocketAddr::new(private, 993)]);

    let (connector_loopback, seen) = connector(
        vec!["127.0.0.1".parse().unwrap()],
        listening,
        pki.root.clone(),
    );
    let actor = Sub::new("ac3-private-loopback-actor");
    let err = internal
        .connect_with(
            &connector_loopback,
            &actor,
            "imap.internal.example",
            993,
            "imaps",
        )
        .await
        .expect_err("loopback stays refused");
    let decision = the_denial(&actor, &err);
    assert_eq!(decision.payload.as_value()["reason"], "address-refused");
    assert_eq!(decision.payload.as_value()["range"], "127.0.0.0/8");
    assert!(seen.dialed().is_empty());

    // The public grant does not inherit the other grant's opt-in.
    let (connector_public_grant, seen) = connector(vec![private], listening, pki.root.clone());
    let actor = Sub::new("ac3-public-grant-private-actor");
    let err = cell
        .egress
        .connect_with(
            &connector_public_grant,
            &actor,
            "imap.example.com",
            993,
            "imaps",
        )
        .await
        .expect_err("mail-imaps does not allow private space");
    assert_eq!(
        the_denial(&actor, &err).payload.as_value()["range"],
        "10.0.0.0/8"
    );
    assert!(seen.dialed().is_empty());
}

// ------------------------------------------------------------ AC-4

#[tokio::test]
async fn ac4_a_certificate_for_another_name_is_refused_and_ledgered() {
    let _ = observed();
    let cell = boot().await;
    // The root is trusted; the leaf it signed names somebody else.
    let pki = mint("mail.elsewhere.test");
    let listening = listener(&pki).await;
    let (connector, seen) = connector(vec![PUBLIC], listening, pki.root.clone());
    let actor = Sub::new("ac4-actor");

    let err = cell
        .egress
        .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
        .await
        .expect_err("the certificate names another host");
    let decision = the_denial(&actor, &err);
    let payload = decision.payload.as_value();
    assert_eq!(payload["reason"], "tls-verification");
    assert_eq!(payload["class"], "not-valid-for-name", "{payload}");
    assert_eq!(payload["host"], "imap.example.com");
    assert_eq!(seen.dialed(), vec![SocketAddr::new(PUBLIC, 993)]);
    assert!(
        cell.chain_ids()
            .await
            .contains(&decision.id.as_str().to_owned()),
        "the refusal is ledgered"
    );
}

#[tokio::test]
async fn an_untrusted_root_is_refused_by_the_production_verifier() {
    let _ = observed();
    let cell = boot().await;
    let presented = mint("imap.example.com");
    let listening = listener(&presented).await;
    // The connector trusts a different root than the one that signed the leaf.
    let (connector, _seen) = connector(vec![PUBLIC], listening, mint("x.test").root);
    let actor = Sub::new("untrusted-root-actor");

    let err = cell
        .egress
        .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
        .await
        .expect_err("the leaf chains to no trusted root");
    let decision = the_denial(&actor, &err);
    assert_eq!(decision.payload.as_value()["reason"], "tls-verification");
}

// ------------------------------------------------------------ B-7

#[tokio::test]
async fn a_failed_dial_is_upstream_and_not_a_decision() {
    let _ = observed();
    let cell = boot().await;
    let pki = mint("imap.example.com");
    // A port the workspace allocator reserves for this process (its lock is
    // held until exit) but nothing listens on, so the dial is refused without
    // the bind-and-drop race that let a parallel listener reuse the port.
    let closed = SocketAddr::from((Ipv4Addr::LOCALHOST, loopback_port()));
    let (connector, seen) = connector(vec![PUBLIC], closed, pki.root.clone());
    let actor = Sub::new("dial-failure-actor");

    let err = cell
        .egress
        .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
        .await
        .expect_err("nothing listens");
    assert_eq!(err.kind(), "upstream", "{err}");
    assert_eq!(seen.dialed().len(), 1);
    assert!(observed_for(&actor).is_empty(), "no decision was made");
}

#[tokio::test]
async fn the_deadline_names_the_stage_it_ran_out_in() {
    let _ = observed();
    let cell = boot().await;
    let pki = mint("imap.example.com");
    let resolver = |_host: &str, _port: u16| -> ResolveFuture {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(Vec::new())
        })
    };
    let dialer = |addr: SocketAddr| -> DialFuture { Box::pin(TcpStream::connect(addr)) };
    let connector = Connector::new(Arc::new(resolver), Arc::new(dialer), vec![pki.root])
        .expect("builds")
        .within(Duration::from_millis(100));
    let actor = Sub::new("deadline-actor");

    let err = cell
        .egress
        .connect_with(&connector, &actor, "imap.example.com", 993, "imaps")
        .await
        .expect_err("the resolver never answers");
    assert_eq!(err.kind(), "upstream", "{err}");
    assert!(err.message().contains("resolving"), "{err}");
    assert!(observed_for(&actor).is_empty(), "no decision was made");
}

#[tokio::test]
async fn an_http_egress_facade_cannot_connect() {
    let cell = boot().await;
    let http = Governed::new(
        &cell.kernel,
        "mail",
        CapabilityKind::HttpEgress,
        "imap.example.com",
        Egress,
    )
    .expect("declared");
    let err = http
        .connect(&Sub::new("wrong-facade"), "imap.example.com", 993, "imaps")
        .await
        .expect_err("one facade is one capability");
    assert_eq!(err.kind(), "validation", "{err}");
}

// ------------------------------------------------------------ FR-003

/// The fixture ceiling of spec 015, written at 1.0.0.
const VALID_1_0_0: &str = include_str!("../testdata/manifests/valid.toml");

/// `MANIFEST` with one capability's constraints replaced.
fn with_constraints(constraints: &str) -> String {
    MANIFEST.replacen(
        r#"constraints = { port = 993, protocol = "imaps" }"#,
        constraints,
        1,
    )
}

fn refused(text: &str) -> String {
    let err = Manifest::parse(text).expect_err("refused");
    assert_eq!(err.kind(), "validation", "{err}");
    err.message().to_owned()
}

#[test]
fn fr003_a_connect_grant_declares_a_port_and_a_protocol() {
    let no_port = refused(&with_constraints(r#"constraints = { protocol = "imaps" }"#));
    assert!(
        no_port.contains("mail-imaps") && no_port.contains("no port"),
        "{no_port}"
    );

    let no_protocol = refused(&with_constraints("constraints = { port = 993 }"));
    assert!(
        no_protocol.contains("mail-imaps") && no_protocol.contains("no protocol"),
        "{no_protocol}"
    );

    let port_zero = refused(&with_constraints(
        r#"constraints = { port = 0, protocol = "imaps" }"#,
    ));
    assert!(port_zero.contains("port 0"), "{port_zero}");

    let bad_protocol = refused(&with_constraints(
        r#"constraints = { port = 993, protocol = "IMAPS" }"#,
    ));
    assert!(bad_protocol.contains("lowercase label"), "{bad_protocol}");
}

#[test]
fn fr003_a_connect_grant_names_a_dns_name_and_never_an_ip_literal() {
    let literal = MANIFEST
        .replace(
            r#"egress = ["imap.example.com", "imap.internal.example"]"#,
            r#"egress = ["203.0.113.10", "imap.internal.example"]"#,
        )
        .replacen(
            r#"resource = "imap.example.com""#,
            r#"resource = "203.0.113.10""#,
            1,
        );
    let message = refused(&literal);
    assert!(message.contains("IP literal"), "{message}");
}

#[test]
fn fr003_an_http_egress_grant_declares_no_connect_fields() {
    let http = VALID_1_0_0
        .replace(r#"schema_version = "1.0.0""#, r#"schema_version = "1.1.0""#)
        .replace(
            "kind = \"http.egress\"\nresource = \"*.example.com\"",
            "kind = \"http.egress\"\nresource = \"*.example.com\"\nconstraints = { port = 443 }",
        );
    assert_ne!(http, VALID_1_0_0, "the fixture changed");
    let message = refused(&http);
    assert!(
        message.contains("webhook-egress") && message.contains("port"),
        "{message}"
    );
}

#[test]
fn fr003_net_connect_at_schema_1_0_0_is_refused_naming_1_1_0() {
    let old = MANIFEST.replace(r#"schema_version = "1.1.0""#, r#"schema_version = "1.0.0""#);
    let message = refused(&old);
    assert!(message.contains("1.1.0"), "{message}");
}

#[test]
fn fr003_the_1_0_0_fixture_hashes_exactly_as_before() {
    // Recorded from this fixture before spec 059 changed the model; a field
    // defaulted into the serialization would move it (spec 059 B-9).
    let manifest = Manifest::parse(VALID_1_0_0).expect("the 1.0.0 fixture still loads");
    assert_eq!(
        manifest.hash().expect("hashes").as_str(),
        "sha256:f3407fd4af0c4bfb852e8349872397b4810557decdd5fd87dc0fbdb38d3f8f2f"
    );
    assert_eq!(
        manifest.gate().expect("assembles").config_hash(),
        "sha256:05c1b1f70c0ed558ad86b3f2e15551a1f5896daa562c184b4c7baff9c6b5f2ca"
    );
}
