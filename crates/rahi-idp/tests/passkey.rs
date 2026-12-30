//! Spec 055 AC-1: the passkey capture behind the real proxy, against a stub
//! rauthy and a real app store, and the read's live confirmation.
//!
//! The registration bodies are `testdata/passkey/` (its README says how they
//! were made and what each must do). The stub answers the registration with
//! whatever status the test sets, and lists whatever passkeys the test says
//! rauthy holds.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

mod common;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use rahi_idp::passkey::{self, Outcome, REGISTERED_WINDOW_SECS};
use rahi_idp::{PasskeyCapture, PasskeyCredentials, Proxy, proxy_router};
use rahi_store::{EncKey, EncKeys, Store, StoreConfig, StoreHandle, StoreSecrets};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use common::{idp_config, serve};

const API_KEY: &str = "rahi-cell$0123456789";
const SUB: &str = "subjectA";
const OTHER: &str = "subjectB";

// -------------------------------------------------------------------- stub

#[derive(Default)]
struct Stub {
    /// What rauthy answers the registration.
    finish: u16,
    /// The passkeys rauthy holds, `(sub, name, registered)`.
    listed: Vec<(String, String, i64)>,
    /// What rauthy answers the list with, when not 200.
    list_status: Option<u16>,
    /// The bodies rauthy was sent.
    received: Vec<Vec<u8>>,
}

type Shared = Arc<Mutex<Stub>>;

fn stub(shared: Shared) -> Router {
    Router::new()
        .route("/auth/v1/users/{id}/webauthn/register/finish", post(finish))
        .route("/auth/v1/users/{id}/webauthn", get(list))
        .with_state(shared)
}

async fn finish(State(shared): State<Shared>, body: axum::body::Bytes) -> Response {
    let status = {
        let mut stub = shared.lock().unwrap();
        stub.received.push(body.to_vec());
        stub.finish
    };
    Response::builder()
        .status(status)
        .header("x-rauthy", "answered")
        .header(header::SET_COOKIE, "rauthy-mfa=1; Path=/auth")
        .body(Body::from(format!("{{\"rauthy\":{status}}}")))
        .unwrap()
}

async fn list(
    State(shared): State<Shared>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response {
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        != Some(&format!("API-Key {API_KEY}"))
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let stub = shared.lock().unwrap();
    if let Some(status) = stub.list_status {
        return StatusCode::from_u16(status).unwrap().into_response();
    }
    let listed: Vec<Value> = stub
        .listed
        .iter()
        .filter(|(sub, _, _)| *sub == id)
        .map(|(_, name, registered)| {
            json!({ "name": name, "registered": registered, "last_used": registered })
        })
        .collect();
    Json(listed).into_response()
}

// ------------------------------------------------------------------- cell

struct Cell {
    shared: Shared,
    proxy: Router,
    outcomes: Arc<Mutex<Vec<Outcome>>>,
    store: Store,
    upstream: common::Served,
    _dir: tempfile::TempDir,
}

impl Cell {
    async fn new() -> Self {
        let shared: Shared = Arc::new(Mutex::new(Stub {
            finish: 201,
            ..Stub::default()
        }));
        let upstream = serve(stub(shared.clone())).await;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&store_config(&dir.path().join("app-store")))
            .await
            .unwrap();
        let outcomes = Arc::new(Mutex::new(Vec::new()));
        let seen = outcomes.clone();
        let capture = PasskeyCapture::new(store.handle()).observed(Arc::new(move |event| {
            assert_eq!(
                event.warns(),
                !matches!(event.outcome, Outcome::Captured | Outcome::NotAccepted)
            );
            seen.lock().unwrap().push(event.outcome);
        }));
        let proxy = proxy_router(
            Proxy::new(&idp_config("https://cell.example.com", upstream.addr))
                .unwrap()
                .with_passkey_capture(capture),
        );
        Self {
            shared,
            proxy,
            outcomes,
            store,
            upstream,
            _dir: dir,
        }
    }

    fn handle(&self) -> StoreHandle {
        self.store.handle()
    }

    fn read(&self) -> PasskeyCredentials {
        PasskeyCredentials::new(self.handle(), &self.upstream.base(), API_KEY).unwrap()
    }

    fn rauthy_answers(&self, status: u16) {
        self.shared.lock().unwrap().finish = status;
    }

    fn rauthy_holds(&self, sub: &str, name: &str, registered: i64) {
        self.shared
            .lock()
            .unwrap()
            .listed
            .push((sub.to_owned(), name.to_owned(), registered));
    }

    fn last_outcome(&self) -> Option<Outcome> {
        self.outcomes.lock().unwrap().last().copied()
    }

    /// Register `fixture` for `sub` through the proxy, with its length
    /// declared as a browser declares it; the relayed answer.
    async fn register(&self, sub: &str, fixture: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let body = fixture_bytes(fixture);
        let request = Request::post(format!("/auth/v1/users/{sub}/webauthn/register/finish"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, body.len())
            .body(Body::from(body))
            .unwrap();
        send(&self.proxy, request).await
    }

    async fn rows(&self, sub: &str) -> Vec<Row> {
        self.handle()
            .query_consistent(
                "SELECT name, credential_id, cose_key, alg FROM rahi_passkey_credentials \
                 WHERE sub = ?1 ORDER BY name",
                vec![rahi_store::Value::from(sub.to_owned())],
            )
            .await
            .unwrap()
    }

    async fn shut(self) {
        self.store.shutdown().await.unwrap();
    }
}

#[derive(serde::Deserialize, Debug)]
struct Row {
    name: String,
    credential_id: Vec<u8>,
    cose_key: Vec<u8>,
    alg: i64,
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, headers, body.to_vec())
}

fn testdata() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/passkey"))
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(testdata().join(name)).unwrap()
}

fn expected(name: &str) -> (Vec<u8>, Vec<u8>, i64) {
    let all: Value = serde_json::from_slice(&fixture_bytes("expected.json")).unwrap();
    let entry = &all[name];
    let b64 = |key: &str| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(entry[key].as_str().unwrap())
            .unwrap()
    };
    (
        b64("credential_id"),
        b64("cose_key"),
        entry["alg"].as_i64().unwrap(),
    )
}

/// The relayed answer is exactly what the stub sent for `status`.
fn assert_relayed(answer: &(StatusCode, HeaderMap, Vec<u8>), status: u16) {
    assert_eq!(answer.0.as_u16(), status);
    assert_eq!(answer.2, format!("{{\"rauthy\":{status}}}").into_bytes());
    assert_eq!(
        answer.1.get("x-rauthy").and_then(|v| v.to_str().ok()),
        Some("answered")
    );
    assert_eq!(
        answer
            .1
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok()),
        Some("rauthy-mfa=1; Path=/auth")
    );
}

fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

// ------------------------------------------------------------------- tests

/// B-1, B-2, B-3: a `201` is captured with the exact COSE bytes; a `400`,
/// a malformed object, an unknown algorithm and an id mismatch are not; the
/// relayed answer is the stub's, byte for byte, every time; rauthy receives
/// the body unchanged.
#[tokio::test]
async fn only_an_accepted_well_formed_registration_is_recorded() {
    let cell = Cell::new().await;

    cell.rauthy_answers(400);
    let answer = cell.register(SUB, "es256.json").await;
    assert_relayed(&answer, 400);
    assert_eq!(cell.last_outcome(), Some(Outcome::NotAccepted));
    assert!(cell.rows(SUB).await.is_empty(), "a 400 records nothing");

    cell.rauthy_answers(201);
    for (fixture, outcome) in [
        ("malformed.json", Outcome::Malformed),
        ("unsupported_alg.json", Outcome::Unsupported),
        ("mismatched_raw_id.json", Outcome::Mismatch),
    ] {
        let answer = cell.register(SUB, fixture).await;
        assert_relayed(&answer, 201);
        assert_eq!(cell.last_outcome(), Some(outcome), "{fixture}");
        assert!(cell.rows(SUB).await.is_empty(), "{fixture} records nothing");
    }

    for fixture in ["es256.json", "eddsa_packed.json"] {
        let answer = cell.register(SUB, fixture).await;
        assert_relayed(&answer, 201);
        assert_eq!(cell.last_outcome(), Some(Outcome::Captured), "{fixture}");
    }
    let rows = cell.rows(SUB).await;
    assert_eq!(rows.len(), 2, "{rows:?}");
    for (row, fixture, name) in [
        (&rows[0], "es256.json", "laptop"),
        (&rows[1], "eddsa_packed.json", "yubikey"),
    ] {
        let (id, cose, alg) = expected(fixture);
        assert_eq!(row.name, name);
        assert_eq!(row.credential_id, id, "{fixture}: the credential id");
        assert_eq!(row.cose_key, cose, "{fixture}: the COSE_Key, byte for byte");
        assert_eq!(row.alg, alg);
    }
    assert!(
        cell.rows(OTHER).await.is_empty(),
        "only under the path's sub"
    );

    // rauthy was sent every body unchanged.
    let received = cell.shared.lock().unwrap().received.clone();
    assert_eq!(received.len(), 6);
    assert_eq!(received[5], fixture_bytes("eddsa_packed.json"));

    // A later accepted registration under the same name replaces the row.
    let replaced = fixture_bytes("eddsa_packed.json");
    let mut doc: Value = serde_json::from_slice(&replaced).unwrap();
    doc["passkey_name"] = json!("laptop");
    let body = serde_json::to_vec(&doc).unwrap();
    let request = Request::post(format!("/auth/v1/users/{SUB}/webauthn/register/finish"))
        .header(header::CONTENT_LENGTH, body.len())
        .body(Body::from(body))
        .unwrap();
    assert_relayed(&send(&cell.proxy, request).await, 201);
    let rows = cell.rows(SUB).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].alg, -8, "laptop is now the EdDSA key");

    cell.shut().await;
}

/// B-1: a body with no declared length, or one above the bound, is relayed
/// unread and records nothing; every other route still streams.
#[tokio::test]
async fn an_unbounded_body_is_relayed_unread() {
    let cell = Cell::new().await;
    let body = fixture_bytes("es256.json");
    // No content-length: what a chunked client sends.
    let request = Request::post(format!("/auth/v1/users/{SUB}/webauthn/register/finish"))
        .body(Body::from(body.clone()))
        .unwrap();
    let answer = send(&cell.proxy, request).await;
    assert_relayed(&answer, 201);
    assert_eq!(cell.last_outcome(), Some(Outcome::Unread));
    assert!(cell.rows(SUB).await.is_empty());
    assert_eq!(cell.shared.lock().unwrap().received[0], body);

    let request = Request::post(format!("/auth/v1/users/{SUB}/webauthn/register/finish"))
        .header(header::CONTENT_LENGTH, passkey::MAX_REGISTRATION_BYTES + 1)
        .body(Body::from(vec![b' '; passkey::MAX_REGISTRATION_BYTES + 1]))
        .unwrap();
    assert_relayed(&send(&cell.proxy, request).await, 201);
    assert_eq!(cell.last_outcome(), Some(Outcome::Unread));
    assert!(cell.rows(SUB).await.is_empty());
    cell.shut().await;
}

/// B-4: the read returns a row only while rauthy lists its name with a
/// `registered` inside the window, and is an error, never the rows, when
/// rauthy cannot be read.
#[tokio::test]
async fn the_read_is_confirmed_live_against_rauthy() {
    let cell = Cell::new().await;
    cell.register(SUB, "es256.json").await;
    cell.register(SUB, "eddsa_packed.json").await;
    let read = cell.read();

    assert!(
        read.for_sub(SUB).await.unwrap().is_empty(),
        "rauthy lists nothing yet: nothing is returned"
    );

    let t = now();
    cell.rauthy_holds(SUB, "laptop", t);
    cell.rauthy_holds(SUB, "yubikey", t - REGISTERED_WINDOW_SECS - 600);
    cell.rauthy_holds(OTHER, "laptop", t);
    let credentials = read.for_sub(SUB).await.unwrap();
    assert_eq!(credentials.len(), 1, "{credentials:?}");
    let (id, cose, alg) = expected("es256.json");
    assert_eq!(credentials[0].name, "laptop");
    assert_eq!(credentials[0].credential_id, id);
    assert_eq!(credentials[0].cose_key, cose);
    assert_eq!(credentials[0].alg, alg);
    assert_eq!(credentials[0].registered, t);

    assert!(
        read.for_sub(OTHER).await.unwrap().is_empty(),
        "a credential registered under one sub is never another's"
    );

    cell.shared.lock().unwrap().list_status = Some(500);
    assert!(
        read.for_sub(SUB).await.is_err(),
        "rauthy unreadable: an error"
    );
    cell.shared.lock().unwrap().list_status = None;

    let wrong_key = PasskeyCredentials::new(cell.handle(), &cell.upstream.base(), "x$y").unwrap();
    assert!(
        wrong_key.for_sub(SUB).await.is_err(),
        "a refused key: an error"
    );

    let gone = PasskeyCredentials::new(cell.handle(), &format!("http://{}", dead_addr()), API_KEY)
        .unwrap();
    assert!(gone.for_sub(SUB).await.is_err(), "rauthy down: an error");

    cell.shut().await;
}

fn dead_addr() -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    addr
}

// ------------------------------------------------------------------ store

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

/// The allocator every rahi test shares (spec 035 D-12).
fn free_addr() -> SocketAddr {
    use std::fs::{File, OpenOptions};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::PoisonError;
    use std::sync::atomic::AtomicU32;

    const FLOOR: u32 = 20_000;
    const SPAN: u32 = 12_000;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

    let dir = std::env::temp_dir().join("rahi-test-ports");
    std::fs::create_dir_all(&dir).expect("the port lock directory");
    let offset = std::process::id().wrapping_mul(7919) % SPAN;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!(n < SPAN, "every test port is taken");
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
            return SocketAddr::from(([127, 0, 0, 1], port));
        }
    }
}
