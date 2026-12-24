//! Spec 058 AC-1 and AC-2: the operator key is provisioned through the
//! backup admin's session against a loopback stub that records every
//! request, custodied at `0600`, and never confused with the app key.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};
use rahi_ops::operator_key::{Ensured, Operator, ensure};
use rahi_ops::rauthy_env::OPERATOR_KEY_ACCESS;
use rahi_ops::{ADMIN_TOKEN_FILE, BACKUP_PASSKEY_FILE, KeySet, OPERATOR_TOKEN_FILE};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

const APP_TOKEN: &str = "rahi$app-secret";
const COOKIE: &str = "RauthySession=stub";

/// One request as the stub saw it.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    authorization: Option<String>,
    session: bool,
    body: Value,
}

/// The stub's one API key of interest, and every request it was sent.
#[derive(Default)]
struct Rauthy {
    seen: Vec<Seen>,
    /// `(token, access, expires)` of `rahi-operator`, when it exists.
    key: Option<(String, Value, Option<i64>)>,
    minted: usize,
    /// What `POST` and `PUT .../secret` answer instead of a token.
    bad_secret: bool,
    /// Whether the `test` route is broken.
    test_fails: bool,
}

type Shared = Arc<Mutex<Rauthy>>;

struct Stub {
    base: String,
    state: Shared,
    handle: JoinHandle<()>,
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl Stub {
    async fn start(rauthy: Rauthy) -> Self {
        let state = Arc::new(Mutex::new(rauthy));
        let app = Router::new().fallback(answer).with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            base,
            state,
            handle,
        }
    }

    /// Every request so far, forgotten once read.
    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut self.state.lock().unwrap().seen)
    }
}

fn exact() -> Value {
    serde_json::from_str(OPERATOR_KEY_ACCESS).unwrap()
}

fn ok(body: impl Into<String>) -> Response {
    (StatusCode::OK, body.into()).into_response()
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, json!({ "message": message }).to_string()).into_response()
}

async fn answer(
    State(state): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let seen = Seen {
        method: method.to_string(),
        path: uri.path().to_owned(),
        authorization: header("authorization"),
        session: header("cookie").is_some_and(|c| c.contains(COOKIE))
            && header("x-csrf-token").as_deref() == Some("stub-csrf"),
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    };
    let mut rauthy = state.lock().unwrap();
    rauthy.seen.push(seen.clone());
    let administers = matches!(
        (seen.method.as_str(), seen.path.as_str()),
        ("GET" | "POST", "/auth/v1/api_keys")
            | (
                "PUT",
                "/auth/v1/api_keys/rahi-operator" | "/auth/v1/api_keys/rahi-operator/secret"
            )
    );
    if administers && (!seen.session || seen.authorization.is_some()) {
        return refuse(StatusCode::FORBIDDEN, "only the admin session");
    }
    match (seen.method.as_str(), seen.path.as_str()) {
        ("GET", "/auth/v1/.well-known/openid-configuration") => {
            ok(json!({ "issuer": "https://cell.example/auth/v1/" }).to_string())
        }
        ("POST", "/auth/v1/oidc/session") => (
            StatusCode::CREATED,
            [("set-cookie", format!("{COOKIE}; Path=/"))],
            json!({ "csrf_token": "stub-csrf" }).to_string(),
        )
            .into_response(),
        ("POST", "/auth/v1/pow") => ok("1:0:0:salt:hash:"),
        ("POST", "/auth/v1/oidc/authorize") => ok(json!([{ "code": "c", "exp": 60 }]).to_string()),
        ("POST", "/auth/v1/users/webauthn_start") => ok(json!({
            "code": "c", "rcr": { "publicKey": { "challenge": "c3R1Yg" } }
        })
        .to_string()),
        ("POST", "/auth/v1/users/webauthn_finish") => ok("{}"),
        ("GET", "/auth/v1/api_keys/rahi-operator/test") => {
            if rauthy.test_fails {
                return refuse(StatusCode::INTERNAL_SERVER_ERROR, "broken");
            }
            match &rauthy.key {
                Some((token, access, expires))
                    if seen.authorization == Some(format!("API-Key {token}")) =>
                {
                    ok(json!({
                        "name": "rahi-operator", "created": 1, "expires": expires,
                        "access": access,
                    })
                    .to_string())
                }
                _ => refuse(StatusCode::UNAUTHORIZED, "No API Key given"),
            }
        }
        ("GET", "/auth/v1/api_keys") => {
            let mut keys = vec![json!({ "name": "rahi", "created": 1, "access": [] })];
            if rauthy.key.is_some() {
                keys.push(json!({ "name": "rahi-operator", "created": 1, "access": [] }));
            }
            ok(json!({ "keys": keys }).to_string())
        }
        ("POST", "/auth/v1/api_keys") => {
            if rauthy.key.is_some() {
                return refuse(StatusCode::INTERNAL_SERVER_ERROR, "UNIQUE constraint");
            }
            let token = rauthy.mint();
            rauthy.key = Some((token.clone(), seen.body["access"].clone(), None));
            ok(token)
        }
        ("PUT", "/auth/v1/api_keys/rahi-operator") => {
            let Some(key) = rauthy.key.as_mut() else {
                return refuse(StatusCode::NOT_FOUND, "no rows returned");
            };
            key.1 = seen.body["access"].clone();
            key.2 = seen.body["exp"].as_i64();
            ok("")
        }
        ("PUT", "/auth/v1/api_keys/rahi-operator/secret") => {
            let token = rauthy.mint();
            let Some(key) = rauthy.key.as_mut() else {
                return refuse(StatusCode::NOT_FOUND, "no rows returned");
            };
            key.0 = token.clone();
            ok(token)
        }
        ("GET", "/auth/v1/blacklist") => {
            ok(json!({ "ips": [{ "ip": "203.0.113.7", "exp": 1_800_000_000 }] }).to_string())
        }
        ("DELETE", "/auth/v1/blacklist/203.0.113.7") => ok(""),
        ("DELETE", _) => refuse(StatusCode::NOT_FOUND, "no such user"),
        _ => refuse(StatusCode::NOT_FOUND, "not a route this stub knows"),
    }
}

impl Rauthy {
    fn mint(&mut self) -> String {
        self.minted += 1;
        if self.bad_secret {
            return "unexpected-secret-material".to_owned();
        }
        format!("rahi-operator$minted-{}", self.minted)
    }

    fn holding(token: &str, access: Value, expires: Option<i64>) -> Self {
        Self {
            key: Some((token.to_owned(), access, expires)),
            ..Self::default()
        }
    }
}

/// A volume: a key set with the app token and, unless told otherwise, the
/// backup passkey, and rauthy's directory beside it.
struct Volume {
    dir: tempfile::TempDir,
    keys: KeySet,
}

impl Volume {
    fn new() -> Self {
        let volume = Self::without_passkey();
        let passkey = common::test_passkey().to_json().unwrap();
        volume
            .keys
            .write(BACKUP_PASSKEY_FILE, passkey.as_bytes())
            .unwrap();
        volume
    }

    fn without_passkey() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let keys = KeySet::at(dir.path().join("keys"));
        keys.write(ADMIN_TOKEN_FILE, APP_TOKEN.as_bytes()).unwrap();
        std::fs::create_dir_all(dir.path().join("rauthy")).unwrap();
        Self { dir, keys }
    }

    fn with_token(token: &str) -> Self {
        let volume = Self::new();
        volume
            .keys
            .write(OPERATOR_TOKEN_FILE, token.as_bytes())
            .unwrap();
        volume
    }

    fn fallback(&self) -> PathBuf {
        self.dir.path().join("rauthy")
    }

    async fn ensure(&self, stub: &Stub) -> rahi_types::Result<Ensured> {
        ensure(&stub.base, &self.keys, &self.fallback()).await
    }

    fn token(&self) -> String {
        self.keys.read_text(OPERATOR_TOKEN_FILE).unwrap()
    }

    fn set_keys_mode(&self, mode: u32) {
        std::fs::set_permissions(self.keys.dir(), std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn mode_of(path: &std::path::Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The key administration requests among `seen`, as `METHOD path`.
fn administered(seen: &[Seen]) -> Vec<String> {
    seen.iter()
        .filter(|s| s.path.starts_with("/auth/v1/api_keys") && !s.path.ends_with("/test"))
        .map(|s| format!("{} {}", s.method, s.path))
        .collect()
}

/// AC-2: the app key never appears on any request provisioning makes, and
/// the operator token only on the `test` route.
fn assert_keys_kept_apart(seen: &[Seen]) {
    for s in seen {
        if let Some(authorization) = &s.authorization {
            assert!(
                authorization.starts_with("API-Key rahi-operator$") && s.path.ends_with("/test"),
                "{s:?}"
            );
        }
    }
}

/// AC-1, first and second start.
#[tokio::test]
async fn a_start_without_a_token_creates_the_key_and_the_next_administers_nothing() {
    let stub = Stub::start(Rauthy::default()).await;
    let volume = Volume::new();

    assert_eq!(volume.ensure(&stub).await.unwrap(), Ensured::Created);
    let seen = stub.take();
    assert_eq!(
        administered(&seen),
        ["GET /auth/v1/api_keys", "POST /auth/v1/api_keys"]
    );
    let login = seen
        .iter()
        .find(|s| s.path == "/auth/v1/oidc/authorize")
        .expect("the backup admin logs in");
    assert_eq!(login.body["email"], "rahi-backup@localhost");
    let created = seen
        .iter()
        .find(|s| s.method == "POST" && s.path == "/auth/v1/api_keys")
        .unwrap();
    assert_eq!(
        created.body,
        json!({ "name": "rahi-operator", "exp": null, "access": exact() })
    );
    assert_eq!(volume.token(), "rahi-operator$minted-1");
    assert_eq!(mode_of(&volume.keys.path(OPERATOR_TOKEN_FILE)), 0o600);
    assert!(
        volume
            .keys
            .export()
            .unwrap()
            .iter()
            .any(|(name, _)| name == OPERATOR_TOKEN_FILE),
        "a backup carries the token with the other keys (B-2)"
    );
    assert_keys_kept_apart(&seen);

    assert_eq!(volume.ensure(&stub).await.unwrap(), Ensured::Current);
    let seen = stub.take();
    assert_eq!(seen.len(), 1, "only the test route: {seen:?}");
    assert!(administered(&seen).is_empty());
    assert_eq!(volume.token(), "rahi-operator$minted-1");
}

/// AC-1, third start: wider access, narrower access, and an expiry are each
/// set back to B-1's, and the token that works is kept.
#[tokio::test]
async fn any_other_access_is_set_back_and_the_secret_is_kept() {
    let mut wider = exact();
    wider[1]["access_rights"] = json!(["read", "create", "delete"]);
    let mut another_group = exact();
    another_group
        .as_array_mut()
        .unwrap()
        .push(json!({ "group": "ApiKeys", "access_rights": ["update"] }));
    let narrower = json!([exact()[0]]);
    for (what, access, expires) in [
        ("wider", wider, None),
        ("another group", another_group, None),
        ("narrower", narrower, None),
        ("expiring", exact(), Some(1_900_000_000)),
    ] {
        let stub = Stub::start(Rauthy::holding("rahi-operator$held", access, expires)).await;
        let volume = Volume::with_token("rahi-operator$held");
        assert_eq!(
            volume.ensure(&stub).await.unwrap(),
            Ensured::AccessReset,
            "{what}"
        );
        let seen = stub.take();
        assert_eq!(
            administered(&seen),
            ["PUT /auth/v1/api_keys/rahi-operator"],
            "{what}"
        );
        assert_keys_kept_apart(&seen);
        let key = stub.state.lock().unwrap().key.clone().unwrap();
        assert_eq!(key, ("rahi-operator$held".to_owned(), exact(), None));
        assert_eq!(volume.token(), "rahi-operator$held", "{what}");
        assert_eq!(volume.ensure(&stub).await.unwrap(), Ensured::Current);
    }
}

/// B-1's access in another order is B-1's access.
#[tokio::test]
async fn the_order_rauthy_reports_access_in_is_not_a_difference() {
    let reordered = json!([
        { "group": "Users", "access_rights": ["delete", "read"] },
        { "group": "Blacklist", "access_rights": ["delete", "read"] },
    ]);
    let stub = Stub::start(Rauthy::holding("rahi-operator$held", reordered, None)).await;
    let volume = Volume::with_token("rahi-operator$held");
    assert_eq!(volume.ensure(&stub).await.unwrap(), Ensured::Current);
}

/// B-3: a key that exists behind an absent, refused, or malformed token gets
/// its access set and a fresh secret, and is not created again.
#[tokio::test]
async fn an_existing_key_without_a_working_token_gets_a_fresh_secret() {
    for held in [None, Some("rahi-operator$stale"), Some("rahi$app-secret")] {
        let stub = Stub::start(Rauthy::holding("rahi-operator$other", json!([]), None)).await;
        let volume = held.map_or_else(Volume::new, Volume::with_token);
        assert_eq!(
            volume.ensure(&stub).await.unwrap(),
            Ensured::Renewed,
            "{held:?}"
        );
        let seen = stub.take();
        assert_eq!(
            administered(&seen),
            [
                "GET /auth/v1/api_keys",
                "PUT /auth/v1/api_keys/rahi-operator",
                "PUT /auth/v1/api_keys/rahi-operator/secret",
            ],
            "{held:?}"
        );
        assert_keys_kept_apart(&seen);
        assert_eq!(volume.token(), "rahi-operator$minted-1");
        assert_eq!(stub.state.lock().unwrap().key.clone().unwrap().1, exact());
    }
}

/// B-3: with no backup passkey the step is skipped before any request.
#[tokio::test]
async fn without_a_backup_passkey_nothing_is_asked() {
    let stub = Stub::start(Rauthy::default()).await;
    let volume = Volume::without_passkey();
    assert_eq!(volume.ensure(&stub).await.unwrap(), Ensured::NoPasskey);
    assert!(stub.take().is_empty());
}

/// A test route that fails for another reason is not a refusal: the working
/// secret is not replaced on a guess.
#[tokio::test]
async fn a_broken_test_route_changes_nothing() {
    let mut rauthy = Rauthy::holding("rahi-operator$held", exact(), None);
    rauthy.test_fails = true;
    let stub = Stub::start(rauthy).await;
    let volume = Volume::with_token("rahi-operator$held");
    let err = volume.ensure(&stub).await.unwrap_err();
    assert!(err.to_string().contains("500"), "{err}");
    assert!(administered(&stub.take()).is_empty());
    assert_eq!(volume.token(), "rahi-operator$held");
}

/// An answer that is not this key's token is refused without being quoted.
#[tokio::test]
async fn an_unexpected_secret_is_neither_custodied_nor_printed() {
    let rauthy = Rauthy {
        bad_secret: true,
        ..Rauthy::default()
    };
    let stub = Stub::start(rauthy).await;
    let volume = Volume::new();
    let err = volume.ensure(&stub).await.unwrap_err().to_string();
    assert!(!err.contains("unexpected-secret-material"), "{err}");
    assert!(!volume.keys.path(OPERATOR_TOKEN_FILE).exists());
}

/// D-7: a read-only key set (spec 032 B-2) keeps the token in rauthy's
/// directory on the volume, where the verbs find it; one that carries a
/// refused token is told so before the secret is replaced.
#[tokio::test]
async fn a_read_only_key_set_custodies_the_token_on_the_volume() {
    let stub = Stub::start(Rauthy::default()).await;
    let volume = Volume::new();
    volume.set_keys_mode(0o500);
    let first = volume.ensure(&stub).await;
    let second = volume.ensure(&stub).await;
    volume.set_keys_mode(0o700);
    assert_eq!(first.unwrap(), Ensured::Created);
    assert_eq!(second.unwrap(), Ensured::Current);
    assert!(!volume.keys.path(OPERATOR_TOKEN_FILE).exists());
    let file = volume.fallback().join(OPERATOR_TOKEN_FILE);
    assert_eq!(mode_of(&file), 0o600);
    Operator::open(&stub.base, &volume.keys, &volume.fallback())
        .unwrap()
        .blocks()
        .await
        .unwrap();

    let stub = Stub::start(Rauthy::holding("rahi-operator$new", exact(), None)).await;
    let volume = Volume::with_token("rahi-operator$stale");
    volume.set_keys_mode(0o500);
    let refused = volume.ensure(&stub).await;
    volume.set_keys_mode(0o700);
    assert!(refused.unwrap_err().to_string().contains("operator_token"));
    assert!(administered(&stub.take()).is_empty());
}

/// AC-2: the lift is B-4's route with the operator token, and nothing
/// carries the app key.
#[tokio::test]
async fn unblock_presents_the_operator_token() {
    let stub = Stub::start(Rauthy::default()).await;
    let volume = Volume::with_token("rahi-operator$held");
    let operator = Operator::open(&stub.base, &volume.keys, &volume.fallback()).unwrap();
    operator
        .unblock("203.0.113.7".parse().unwrap())
        .await
        .unwrap();
    let seen = stub.take();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "DELETE");
    assert_eq!(seen[0].path, "/auth/v1/blacklist/203.0.113.7");
    assert_eq!(
        seen[0].authorization.as_deref(),
        Some("API-Key rahi-operator$held")
    );
    let err = operator.delete_user("nobody").await.unwrap_err();
    let said = err.to_string();
    assert!(
        said.contains("404") && said.contains("no such user"),
        "{said}"
    );
}
