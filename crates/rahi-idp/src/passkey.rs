//! The passkey credential read (spec 055).
//!
//! A cell that verifies a WebAuthn assertion over its own challenge needs
//! each passkey's credential id and COSE public key for the signed-in
//! principal. rauthy stores both and answers neither on any route, and rahi
//! never opens rauthy's store (two stores, never shared). Every registration
//! a browser makes passes through this crate's proxy, though, and the public
//! key is in what it sends. So:
//!
//! - **The capture** ([`PasskeyCapture`]) is what the proxy calls after
//!   rauthy answered `POST /auth/v1/users/{id}/webauthn/register/finish`.
//!   Only a `201` records anything; rauthy's acceptance is the authorization
//!   (B-1). The row keeps the credential id, the COSE_Key bytes exactly as
//!   the authenticator sent them, and their algorithm, and nothing else
//!   (B-2). A capture that fails changes nothing the browser is answered
//!   (B-3). The row itself is the store's: the table and its two statements
//!   live in rahi-store beside the other chassis tables (spec 055 D-7), so
//!   this crate still carries no SQL (spec 022 FR-004).
//! - **The read** ([`PasskeyCredentials`]) answers one sub's credentials,
//!   each confirmed against rauthy's current passkey list at the read, so a
//!   passkey removed by any path is never returned (B-4). It is a Rust API
//!   on the composed cell and nothing else (B-5).
//! - **The attestation reader** ([`read_registration`]) is the CBOR subset
//!   WebAuthn needs, bounded, with no dependency of its own (FR-001).
//!
//! What is not here: verifying an assertion, the act's challenge, and the
//! signature counter, which are the consuming cell's.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use rahi_store::StoreHandle;
use rahi_types::{Error, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::config::{API_KEY_SCHEME, AUTH_PREFIX};

/// The largest registration body the proxy reads (B-1). A larger one is
/// relayed unread and nothing is captured.
pub const MAX_REGISTRATION_BYTES: usize = 64 * 1024;

/// The COSE algorithms a credential may carry (B-2): ES256, EdDSA, PS256,
/// RS256.
pub const SUPPORTED_ALGORITHMS: [i64; 4] = [-7, -8, -37, -257];

/// How far rauthy's `registered` may lie from the row's `captured_at`, in
/// seconds, for the row to describe the passkey rauthy holds (B-4).
pub const REGISTERED_WINDOW_SECS: i64 = 120;

/// The path segment after `/users/{id}` that finishes a registration.
const REGISTER_FINISH: &str = "/webauthn/register/finish";

/// How deep a CBOR item may nest before the reader refuses it.
const MAX_DEPTH: usize = 8;

/// The attested credential data flag in authenticator data.
const FLAG_AT: u8 = 0x40;

/// The sub a registration-finish path names, when `path` is one.
#[must_use]
pub fn registering_sub(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(AUTH_PREFIX)?.strip_prefix("/v1/users/")?;
    let sub = rest.strip_suffix(REGISTER_FINISH)?;
    (!sub.is_empty() && !sub.contains('/')).then_some(sub)
}

// ------------------------------------------------------------------ reader

/// What a registration carries that the capture keeps.
#[derive(Clone, PartialEq, Eq)]
pub struct Attested {
    /// The passkey's name in rauthy, `passkey_name`.
    pub name: String,
    /// The raw credential id.
    pub credential_id: Vec<u8>,
    /// The `credentialPublicKey` COSE_Key, byte for byte.
    pub cose_key: Vec<u8>,
    /// The COSE algorithm, label `3` of the key.
    pub alg: i64,
}

impl std::fmt::Debug for Attested {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attested")
            .field("name", &self.name)
            .field("credential_id_len", &self.credential_id.len())
            .field("cose_key_len", &self.cose_key.len())
            .field("alg", &self.alg)
            .finish()
    }
}

/// Why a registration body records nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The body or the attestation object is not what WebAuthn sends.
    Malformed(String),
    /// The key's algorithm is outside [`SUPPORTED_ALGORITHMS`].
    Unsupported(i64),
    /// The credential id in the authenticator data is not `data.rawId`.
    Mismatch,
}

/// Read a `register/finish` body (B-2).
///
/// # Errors
///
/// [`Unread`] naming why nothing may be recorded.
pub fn read_registration(body: &[u8]) -> std::result::Result<Attested, Unread> {
    let document: Value = serde_json::from_slice(body)
        .map_err(|err| Unread::Malformed(format!("the body is not JSON: {err}")))?;
    let name = document
        .get("passkey_name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| Unread::Malformed("no passkey_name".to_owned()))?;
    let raw_id = document
        .pointer("/data/rawId")
        .and_then(Value::as_str)
        .ok_or_else(|| Unread::Malformed("no data.rawId".to_owned()))
        .and_then(b64u)?;
    let object = document
        .pointer("/data/response/attestationObject")
        .and_then(Value::as_str)
        .ok_or_else(|| Unread::Malformed("no data.response.attestationObject".to_owned()))
        .and_then(b64u)?;

    let auth_data = auth_data_of(&object)?;
    let (credential_id, cose_key) = attested_credential(auth_data)?;
    if credential_id != raw_id.as_slice() {
        return Err(Unread::Mismatch);
    }
    let alg = cose_alg(cose_key)?;
    if !SUPPORTED_ALGORITHMS.contains(&alg) {
        return Err(Unread::Unsupported(alg));
    }
    Ok(Attested {
        name: name.to_owned(),
        credential_id: credential_id.to_vec(),
        cose_key: cose_key.to_vec(),
        alg,
    })
}

fn b64u(text: &str) -> std::result::Result<Vec<u8>, Unread> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text.trim_end_matches('='))
        .map_err(|err| Unread::Malformed(format!("not url-safe base64: {err}")))
}

/// The `authData` byte string of an attestation object.
fn auth_data_of(object: &[u8]) -> std::result::Result<&[u8], Unread> {
    let mut reader = Cbor::new(object);
    let pairs = reader.map_len()?;
    let mut found = None;
    for _ in 0..pairs {
        let key = reader.text()?;
        if key == "authData" {
            if found.is_some() {
                return Err(Unread::Malformed(
                    "the attestation object names authData twice".to_owned(),
                ));
            }
            found = Some(reader.bytes()?);
        } else {
            reader.skip(0)?;
        }
    }
    reader.end()?;
    found.ok_or_else(|| Unread::Malformed("the attestation object has no authData".to_owned()))
}

/// The credential id and the COSE_Key's exact span in authenticator data.
fn attested_credential(auth_data: &[u8]) -> std::result::Result<(&[u8], &[u8]), Unread> {
    // rpIdHash (32) || flags (1) || signCount (4) || aaguid (16) || L (2)
    let flags = *auth_data
        .get(32)
        .ok_or_else(|| Unread::Malformed("the authenticator data is short".to_owned()))?;
    if flags & FLAG_AT == 0 {
        return Err(Unread::Malformed(
            "the authenticator data attests no credential".to_owned(),
        ));
    }
    let len_at = 32 + 1 + 4 + 16;
    let len = auth_data
        .get(len_at..len_at + 2)
        .map(be)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| Unread::Malformed("the authenticator data is short".to_owned()))?;
    let id_at = len_at + 2;
    let credential_id = auth_data
        .get(id_at..id_at + len)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Unread::Malformed("the credential id is cut short".to_owned()))?;
    let key_at = id_at + len;
    let rest = auth_data
        .get(key_at..)
        .ok_or_else(|| Unread::Malformed("no credential public key".to_owned()))?;
    let mut reader = Cbor::new(rest);
    reader.skip(0)?;
    let cose_key = rest
        .get(..reader.at)
        .ok_or_else(|| Unread::Malformed("no credential public key".to_owned()))?;
    Ok((credential_id, cose_key))
}

/// Label `3` of a COSE_Key.
fn cose_alg(key: &[u8]) -> std::result::Result<i64, Unread> {
    let mut reader = Cbor::new(key);
    let pairs = reader.map_len()?;
    let mut alg = None;
    for _ in 0..pairs {
        let label = reader.int_or_skip()?;
        if label == Some(3) {
            if alg.is_some() {
                return Err(Unread::Malformed("the key names alg twice".to_owned()));
            }
            alg = reader.int_or_skip()?;
            if alg.is_none() {
                return Err(Unread::Malformed(
                    "the key's alg is not an integer".to_owned(),
                ));
            }
        } else {
            reader.skip(0)?;
        }
    }
    alg.ok_or_else(|| Unread::Malformed("the key names no alg".to_owned()))
}

/// A big-endian unsigned integer of at most eight bytes.
fn be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |acc, b| (acc << 8) | u64::from(*b))
}

/// The CBOR subset WebAuthn needs: unsigned and negative integers, byte and
/// text strings, arrays and maps, definite lengths only, nesting bounded by
/// [`MAX_DEPTH`] and every length by the input (FR-001).
struct Cbor<'a> {
    input: &'a [u8],
    at: usize,
}

impl<'a> Cbor<'a> {
    const fn new(input: &'a [u8]) -> Self {
        Self { input, at: 0 }
    }

    fn short() -> Unread {
        Unread::Malformed("the CBOR is cut short".to_owned())
    }

    fn take(&mut self, n: usize) -> std::result::Result<&'a [u8], Unread> {
        let end = self.at.checked_add(n).ok_or_else(Self::short)?;
        let slice = self.input.get(self.at..end).ok_or_else(Self::short)?;
        self.at = end;
        Ok(slice)
    }

    /// The major type and the argument of the next head.
    fn head(&mut self) -> std::result::Result<(u8, u64), Unread> {
        let initial = *self.input.get(self.at).ok_or_else(Self::short)?;
        self.at += 1;
        let major = initial >> 5;
        let info = initial & 0x1f;
        let argument = match info {
            0..=23 => u64::from(info),
            24 => be(self.take(1)?),
            25 => be(self.take(2)?),
            26 => be(self.take(4)?),
            27 => be(self.take(8)?),
            _ => {
                return Err(Unread::Malformed(
                    "indefinite or reserved CBOR lengths are not read".to_owned(),
                ));
            }
        };
        Ok((major, argument))
    }

    fn length(argument: u64) -> std::result::Result<usize, Unread> {
        usize::try_from(argument).map_err(|_| Self::short())
    }

    fn map_len(&mut self) -> std::result::Result<u64, Unread> {
        match self.head()? {
            (5, n) => Ok(n),
            _ => Err(Unread::Malformed("expected a CBOR map".to_owned())),
        }
    }

    fn text(&mut self) -> std::result::Result<&'a str, Unread> {
        match self.head()? {
            (3, n) => std::str::from_utf8(self.take(Self::length(n)?)?)
                .map_err(|_| Unread::Malformed("a CBOR text is not UTF-8".to_owned())),
            _ => Err(Unread::Malformed("expected a CBOR text key".to_owned())),
        }
    }

    fn bytes(&mut self) -> std::result::Result<&'a [u8], Unread> {
        match self.head()? {
            (2, n) => self.take(Self::length(n)?),
            _ => Err(Unread::Malformed("expected a CBOR byte string".to_owned())),
        }
    }

    /// The next item as an integer, or `None` after skipping it when it is
    /// not one.
    fn int_or_skip(&mut self) -> std::result::Result<Option<i64>, Unread> {
        let start = self.at;
        match self.head()? {
            (0, n) => Ok(Some(i64::try_from(n).map_err(|_| Self::short())?)),
            (1, n) => Ok(Some(-1 - i64::try_from(n).map_err(|_| Self::short())?)),
            _ => {
                self.at = start;
                self.skip(0)?;
                Ok(None)
            }
        }
    }

    /// Skip one whole item.
    fn skip(&mut self, depth: usize) -> std::result::Result<(), Unread> {
        if depth >= MAX_DEPTH {
            return Err(Unread::Malformed("the CBOR nests too deeply".to_owned()));
        }
        match self.head()? {
            (0 | 1, _) => Ok(()),
            (2 | 3, n) => self.take(Self::length(n)?).map(|_| ()),
            (4, n) => {
                for _ in 0..n {
                    self.skip(depth + 1)?;
                }
                Ok(())
            }
            (5, n) => {
                for _ in 0..n {
                    self.skip(depth + 1)?;
                    self.skip(depth + 1)?;
                }
                Ok(())
            }
            (major, _) => Err(Unread::Malformed(format!(
                "CBOR major type {major} is not read"
            ))),
        }
    }

    fn end(&self) -> std::result::Result<(), Unread> {
        if self.at == self.input.len() {
            Ok(())
        } else {
            Err(Unread::Malformed(
                "trailing bytes after the attestation object".to_owned(),
            ))
        }
    }
}

// ----------------------------------------------------------------- capture

/// What one registration the proxy saw came to (B-3); the label of
/// `rahi_passkey_capture_total{outcome}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// rauthy answered `201` and the row was written.
    Captured,
    /// rauthy answered anything but `201`; nothing is recorded.
    NotAccepted,
    /// The body was not read: it was larger than
    /// [`MAX_REGISTRATION_BYTES`] or declared no length, and was relayed
    /// unread; or the length it declared never arrived whole, and the
    /// proxy answered `400` without reaching rauthy (spec 055 D-6). The
    /// warning's reason tells the two apart; B-3's label set does not.
    Unread,
    /// The body or its attestation object did not parse.
    Malformed,
    /// The key's algorithm is not one of [`SUPPORTED_ALGORITHMS`].
    Unsupported,
    /// The attested credential id is not `data.rawId`.
    Mismatch,
    /// rauthy accepted it and the row could not be written.
    WriteFailed,
}

impl Outcome {
    /// Every outcome, for a test or an exporter.
    pub const ALL: [Self; 7] = [
        Self::Captured,
        Self::NotAccepted,
        Self::Unread,
        Self::Malformed,
        Self::Unsupported,
        Self::Mismatch,
        Self::WriteFailed,
    ];

    /// The metric label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Captured => "captured",
            Self::NotAccepted => "not_accepted",
            Self::Unread => "unread",
            Self::Malformed => "malformed",
            Self::Unsupported => "unsupported",
            Self::Mismatch => "mismatch",
            Self::WriteFailed => "write_failed",
        }
    }
}

/// What one registration came to, as the capture reports it (B-3): the
/// sub and the name, never key or id bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureEvent {
    /// The sub the registration path named.
    pub sub: String,
    /// The passkey's name, once the body was read.
    pub name: Option<String>,
    /// What it came to.
    pub outcome: Outcome,
    /// Why nothing was recorded, when that is known.
    pub why: String,
}

impl CaptureEvent {
    /// Whether B-3 asks for a warning: rauthy accepted a registration, or
    /// sent one this proxy could not read, and nothing was recorded.
    #[must_use]
    pub fn warns(&self) -> bool {
        !matches!(self.outcome, Outcome::Captured | Outcome::NotAccepted)
    }
}

/// Where a capture reports every event: the composer hands in the edge's
/// counter and structured log (spec 055 D-9); a test hands a recorder.
pub type Observer = Arc<dyn Fn(&CaptureEvent) + Send + Sync>;

/// The proxy's half: record a credential rauthy accepted (B-1 to B-3).
#[derive(Clone)]
pub struct PasskeyCapture {
    store: StoreHandle,
    observe: Observer,
}

impl std::fmt::Debug for PasskeyCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyCapture").finish_non_exhaustive()
    }
}

impl PasskeyCapture {
    /// A capture writing to `store`, reporting nowhere.
    #[must_use]
    pub fn new(store: StoreHandle) -> Self {
        Self {
            store,
            observe: Arc::new(|_| {}),
        }
    }

    /// Report every event to `observe`.
    #[must_use]
    pub fn observed(mut self, observe: Observer) -> Self {
        self.observe = observe;
        self
    }

    /// Report an outcome decided before rauthy answered (an unread body).
    pub fn report(&self, sub: &str, outcome: Outcome, why: &str) {
        (self.observe)(&CaptureEvent {
            sub: sub.to_owned(),
            name: None,
            outcome,
            why: why.to_owned(),
        });
    }

    /// rauthy answered `status` to `body`, a registration for `sub`: record
    /// it when that was `201` (B-1). Never fails; what went wrong is the
    /// outcome, reported to the observer (B-3).
    pub async fn capture(&self, sub: &str, status: u16, body: &[u8]) -> Outcome {
        let event = self.decide(sub, status, body).await;
        (self.observe)(&event);
        event.outcome
    }

    async fn decide(&self, sub: &str, status: u16, body: &[u8]) -> CaptureEvent {
        let event = |name: Option<&str>, outcome: Outcome, why: String| CaptureEvent {
            sub: sub.to_owned(),
            name: name.map(str::to_owned),
            outcome,
            why,
        };
        if status != 201 {
            return event(
                None,
                Outcome::NotAccepted,
                format!("rauthy answered {status}"),
            );
        }
        let attested = match read_registration(body) {
            Ok(attested) => attested,
            Err(Unread::Malformed(why)) => return event(None, Outcome::Malformed, why),
            Err(Unread::Unsupported(alg)) => {
                return event(None, Outcome::Unsupported, format!("algorithm {alg}"));
            }
            Err(Unread::Mismatch) => {
                return event(
                    None,
                    Outcome::Mismatch,
                    "the attested credential id is not data.rawId".to_owned(),
                );
            }
        };
        let written = self
            .store
            .record_passkey_credential(
                sub,
                &attested.name,
                &attested.credential_id,
                &attested.cose_key,
                attested.alg,
                now_secs(),
            )
            .await;
        match written {
            Ok(()) => event(Some(&attested.name), Outcome::Captured, String::new()),
            Err(err) => event(Some(&attested.name), Outcome::WriteFailed, err.to_string()),
        }
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

// -------------------------------------------------------------------- read

/// One passkey credential of a sub, confirmed live against rauthy (FR-004).
///
/// It carries no signature counter: the consuming cell keeps its own.
#[derive(Clone, PartialEq, Eq)]
pub struct PasskeyCredential {
    /// The raw credential id an assertion names.
    pub credential_id: Vec<u8>,
    /// The COSE_Key, exactly as the authenticator sent it.
    pub cose_key: Vec<u8>,
    /// The COSE algorithm: `-7`, `-8`, `-37` or `-257`.
    pub alg: i64,
    /// The passkey's name in rauthy.
    pub name: String,
    /// When rauthy registered it, unix seconds, as rauthy answers it.
    pub registered: i64,
}

impl std::fmt::Debug for PasskeyCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyCredential")
            .field("name", &self.name)
            .field("alg", &self.alg)
            .field("registered", &self.registered)
            .field("credential_id_len", &self.credential_id.len())
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    registered: i64,
}

/// The cell's read (B-4 to B-6): one sub's credentials, each confirmed
/// against rauthy's current passkey list.
#[derive(Clone)]
pub struct PasskeyCredentials {
    store: StoreHandle,
    base: String,
    api_key: String,
    client: reqwest::Client,
}

impl std::fmt::Debug for PasskeyCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyCredentials")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl PasskeyCredentials {
    /// The read over `store`, confirming against rauthy at `base` (its
    /// loopback, or the back channel) with the custodied `api_key`
    /// (`name$secret`).
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the HTTP client cannot be built.
    pub fn new(store: StoreHandle, base: &str, api_key: &str) -> Result<Self> {
        let client = crate::back_channel::builder()?
            .build()
            .map_err(|err| Error::Config(format!("the loopback client cannot be built: {err}")))?;
        Ok(Self {
            store,
            base: base.trim_end_matches('/').to_owned(),
            api_key: api_key.to_owned(),
            client,
        })
    }

    /// The credentials registered under `sub` that rauthy still holds.
    ///
    /// A row is returned only when its name is in rauthy's answer to
    /// `GET /auth/v1/users/{sub}/webauthn` and rauthy's `registered` lies
    /// within [`REGISTERED_WINDOW_SECS`] of the capture (B-4).
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when rauthy cannot be read or answers anything
    /// but its list; the store's error when the table cannot be read. Never
    /// the stored rows unchecked.
    pub async fn for_sub(&self, sub: &str) -> Result<Vec<PasskeyCredential>> {
        let rows = self.store.passkey_credential_rows(sub).await?;
        let listed = self.listed(sub).await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let registered = listed
                    .iter()
                    .find(|l| l.name == row.name)
                    .map(|l| l.registered)?;
                (registered.abs_diff(row.captured_at) <= REGISTERED_WINDOW_SECS.unsigned_abs())
                    .then_some(PasskeyCredential {
                        credential_id: row.credential_id,
                        cose_key: row.cose_key,
                        alg: row.alg,
                        name: row.name,
                        registered,
                    })
            })
            .collect())
    }

    /// rauthy's current list for `sub`. A user rauthy does not know has
    /// none.
    async fn listed(&self, sub: &str) -> Result<Vec<Listed>> {
        let url = list_url(&self.base, sub)?;
        let response = self
            .client
            .get(url.clone())
            .header(
                reqwest::header::AUTHORIZATION,
                format!("{API_KEY_SCHEME} {}", self.api_key),
            )
            .send()
            .await
            .map_err(|err| Error::Upstream(format!("rauthy did not answer at {url}: {err}")))?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        if !status.is_success() {
            return Err(Error::Upstream(format!(
                "rauthy answered {status} to the passkey list for {sub}"
            )));
        }
        response.json().await.map_err(|err| {
            Error::Upstream(format!(
                "rauthy's passkey list for {sub} does not parse: {err}"
            ))
        })
    }
}

/// rauthy's passkey list route for `sub`, the sub one percent-encoded path
/// segment.
fn list_url(base: &str, sub: &str) -> Result<url::Url> {
    let mut url = url::Url::parse(&format!("{base}{AUTH_PREFIX}/v1/users"))
        .map_err(|err| Error::Upstream(format!("rauthy's base {base} is not a URL: {err}")))?;
    url.path_segments_mut()
        .map_err(|()| Error::Upstream(format!("rauthy's base {base} cannot take a path")))?
        .push(sub)
        .push("webauthn");
    Ok(url)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_sub_is_one_percent_encoded_path_segment() {
        assert_eq!(
            list_url("http://127.0.0.1:8080", "a b/c").unwrap().as_str(),
            "http://127.0.0.1:8080/auth/v1/users/a%20b%2Fc/webauthn"
        );
    }

    #[test]
    fn only_the_finish_path_names_a_sub() {
        assert_eq!(
            registering_sub("/auth/v1/users/abc123/webauthn/register/finish"),
            Some("abc123")
        );
        assert_eq!(
            registering_sub("/auth/v1/users/abc123/webauthn/register/start"),
            None
        );
        assert_eq!(
            registering_sub("/auth/v1/users//webauthn/register/finish"),
            None
        );
        assert_eq!(
            registering_sub("/auth/v1/users/a/b/webauthn/register/finish"),
            None
        );
        assert_eq!(registering_sub("/auth/v1/users/webauthn_finish"), None);
    }

    #[test]
    fn negative_and_wide_integers_read() {
        // {3: -257, 1: 3}
        let key = [0xa2, 0x03, 0x39, 0x01, 0x00, 0x01, 0x03];
        assert_eq!(cose_alg(&key), Ok(-257));
        let key = [0xa1, 0x03, 0x26];
        assert_eq!(cose_alg(&key), Ok(-7));
    }

    #[test]
    fn a_duplicated_alg_or_auth_data_is_refused() {
        // {3: -65536, 3: -7}: the last value must not win.
        let key = [0xa2, 0x03, 0x39, 0xff, 0xff, 0x03, 0x26];
        assert!(matches!(cose_alg(&key), Err(Unread::Malformed(_))));
        // {"authData": h'00', "authData": h'01'}
        let mut object = vec![0xa2];
        for byte in [0x00, 0x01] {
            object.push(0x68);
            object.extend_from_slice(b"authData");
            object.extend_from_slice(&[0x41, byte]);
        }
        assert!(matches!(auth_data_of(&object), Err(Unread::Malformed(_))));
    }

    #[test]
    fn indefinite_lengths_and_deep_nesting_are_refused() {
        assert!(matches!(
            Cbor::new(&[0x9f, 0x01, 0xff]).skip(0),
            Err(Unread::Malformed(_))
        ));
        let deep = [0x81u8; 32];
        assert!(matches!(
            Cbor::new(&deep).skip(0),
            Err(Unread::Malformed(_))
        ));
        // Exactly MAX_DEPTH nested items are read; one more is refused.
        let mut at_limit = vec![0x81u8; MAX_DEPTH - 1];
        at_limit.push(0x01);
        assert_eq!(Cbor::new(&at_limit).skip(0), Ok(()));
        let mut past = vec![0x81u8; MAX_DEPTH];
        past.push(0x01);
        assert!(matches!(
            Cbor::new(&past).skip(0),
            Err(Unread::Malformed(_))
        ));
        assert!(matches!(
            Cbor::new(&[0x5a, 0xff, 0xff, 0xff, 0xff]).skip(0),
            Err(Unread::Malformed(_))
        ));
    }
}
