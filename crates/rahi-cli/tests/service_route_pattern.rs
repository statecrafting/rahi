//! A route declared service-callable by pattern, through the router `serve`
//! composes, and the boot that refuses an invalid one (spec 077 AC-3, AC-4).
//!
//! The composition is the one of spec 051's suite: `serve`'s own CSRF
//! exemption and identity layers over an edge, against a loopback stub. The
//! tokens are signed with the key `rahi-idp`'s own suite signs with. No
//! prefix is declared, so only the patterns can admit anything.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use rahi_cli::serve::{csrf_exemption, with_identity_layers};
use rahi_cli::{Cell, EmptyCell};
use rahi_edge::{AppState, Edge};
use rahi_idp::{
    Authenticated, BearerRoutes, Discovery, Envelope, IdpClaims, IdpConfig, Jwks, RequireBearer,
    Resource, ResourceServer, SessionId, SessionKey, Sessions, seal,
};
use rahi_kernel::{Kernel, KernelOptions, Manifest};
use rahi_ledger::{Ledger, LedgerSigner};
use rahi_store::{EncKey, EncKeys, Migration, Store, StoreConfig, StoreSecrets};
use rahi_types::{Config, Sub};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde_json::{Value, json};
use stop_fixture::{FIXTURE_VERB, Node, free_port};

/// The app's client id at the stub.
const CLIENT_ID: &str = "hello-cell";
/// The session cookie's name over plain `http`, which the stub origin is.
const SESSION_COOKIE: &str = "session";
/// The key pair of `rahi-idp`'s own suite.
const SIGNING_KEY_PEM: &str = include_str!("../../rahi-idp/testdata/oidc/signing-key.pkcs8.pem");
const JWKS: &str = include_str!("../../rahi-idp/testdata/oidc/jwks.json");

/// The smallest manifest the kernel boots against.
const MANIFEST: &str = r#"
schema_version = "1.0.0"

[app]
name = "hello-cell"
org = "statecrafting"

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "rahi-operator"

[contract]
version = "1.0.0"
"#;

/// AC-3: a merged and a nested route are both matched where the gate reads
/// them, and the fixed sibling stays closed in both.
#[tokio::test]
async fn a_declared_pattern_admits_a_service_through_the_composed_router() {
    let cell = boot().await;
    let bearer = format!("Bearer {}", service_token(&cell.origin));
    let token = [(header::AUTHORIZATION, bearer.as_str())];

    for prefix in ["/api", "/nested"] {
        let on = format!("{prefix}/things/7/parts");
        let admitted = send(&cell.router, request("POST", &on, &token)).await;
        assert_eq!(admitted.status, StatusCode::OK, "{on}: {}", admitted.body);
        assert_eq!(admitted.body, CLIENT_ID);

        for (method, path) in [
            ("GET", format!("{prefix}/things/7/parts")),
            ("POST", format!("{prefix}/things/special/parts")),
            ("POST", format!("{prefix}/things/a%2Fb/parts")),
        ] {
            let refused = send(&cell.router, request(method, &path, &token)).await;
            assert_eq!(
                refused.status,
                StatusCode::BAD_REQUEST,
                "{method} {path}: {}",
                refused.body
            );
        }
    }
    cell.stop().await;
}

/// B-6: a request with a session cookie on a path only the pattern has is
/// still held to the CSRF pair, on the declared route and on its sibling. An
/// anonymous one passes the check and is still not authenticated.
#[tokio::test]
async fn a_cookie_on_a_pattern_path_is_still_checked() {
    let cell = boot().await;
    let cookie = format!("{SESSION_COOKIE}={}", cell.live_session().await);
    for (path, declared) in [
        ("/api/things/7/parts", true),
        ("/api/things/special/parts", false),
    ] {
        let cookied = send(
            &cell.router,
            request("POST", path, &[(header::COOKIE, &cookie)]),
        )
        .await;
        assert_eq!(cookied.status, StatusCode::FORBIDDEN, "{}", cookied.body);
        assert_eq!(cookied.json()["error"], json!("csrf"), "{path}");

        let anonymous = send(&cell.router, request("POST", path, &[])).await;
        assert_eq!(
            anonymous.status,
            StatusCode::UNAUTHORIZED,
            "{path}: {}",
            anonymous.body
        );
        assert_eq!(
            anonymous.headers.contains_key(header::WWW_AUTHENTICATE),
            declared,
            "only the declared route answers with the discovery challenge: {path}"
        );
    }
    cell.stop().await;
}

/// The cell AC-4 starts: its one declaration is a wildcard.
struct InvalidPattern;

impl Cell for InvalidPattern {
    fn manifest() -> &'static str {
        EmptyCell::MANIFEST
    }

    fn migrations() -> &'static [Migration] {
        EmptyCell::migrations()
    }

    fn routes(_state: AppState) -> Router {
        Router::new()
    }

    fn bearer_routes() -> BearerRoutes {
        BearerRoutes::new().service_route_pattern(Method::POST, "/api/{*rest}")
    }
}

/// Not a test of its own: the child AC-4 starts through `Node`.
#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<InvalidPattern>(
        &args,
        &rahi_cli::process_env(),
    ));
}

/// AC-4: `serve` exits 3 and names the pattern, and never says it listens.
#[test]
fn serve_refuses_an_invalid_pattern() {
    let node = Node::new();
    let migrated = node.run("migrate");
    assert_eq!(migrated.code, Some(0), "migrate\n{}", migrated.logs());
    let finished = node.run("serve");
    assert_eq!(
        finished.code,
        Some(rahi_types::error::EXIT_INFRA),
        "{}",
        finished.logs()
    );
    assert!(
        finished
            .stderr
            .contains(r#"POST "/api/{*rest}" is not valid"#),
        "{}",
        finished.logs()
    );
    assert!(
        !finished.logs().contains("listening"),
        "{}",
        finished.logs()
    );
}

// ------------------------------------------------------------- the fixture

/// The declared route and the fixed route beside it.
fn things(prefix: &str) -> Router {
    Router::new()
        .route(
            &format!("{prefix}/things/{{thing}}/parts"),
            post(whoami).get(whoami),
        )
        .route(&format!("{prefix}/things/special/parts"), post(whoami))
}

/// A client credentials token for this cell, valid for the next minutes.
fn service_token(origin: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs();
    let keys: Value = serde_json::from_str(JWKS).expect("the key set parses");
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let input = format!(
        "{}.{}",
        part(&json!({ "alg": "RS256", "typ": "JWT", "kid": keys["keys"][0]["kid"] })),
        part(&json!({
            "iss": format!("{origin}{}", rahi_idp::ISSUER_PATH),
            "aud": [CLIENT_ID, origin],
            "sub": CLIENT_ID,
            "azp": CLIENT_ID,
            "typ": "Bearer",
            "jti": "077-service-token",
            "iat": now,
            "nbf": now,
            "exp": now + 600,
            "scope": "",
        })),
    );
    let der: String = SIGNING_KEY_PEM
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let key = RsaKeyPair::from_pkcs8(&STANDARD.decode(der).expect("base64")).expect("PKCS#8");
    let mut signature = vec![0u8; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut signature,
    )
    .expect("the fixture key signs");
    format!("{input}.{}", URL_SAFE_NO_PAD.encode(&signature))
}

struct Composed {
    router: Router,
    sessions: Sessions,
    key: SessionKey,
    origin: String,
    node: Store,
    _dir: tempfile::TempDir,
    stub: tokio::task::JoinHandle<()>,
}

impl Composed {
    /// A sealed envelope over a minted assertion: the cookie a login leaves.
    async fn live_session(&self) -> String {
        let sid = SessionId::fresh().expect("a session id");
        let sub = Sub::new("rauthy-subject-1");
        let claims = IdpClaims {
            sub: Some(sub.as_str().to_owned()),
            email: Some("person@example.com".to_owned()),
            email_verified: Some(true),
            ..IdpClaims::default()
        };
        self.sessions
            .mint(&sid, sub.clone(), &claims, Some(3600))
            .await
            .expect("the assertion is stored");
        let envelope = Envelope::new(sid, sub, "a-refresh-token".to_owned(), self.sessions.now());
        seal(&envelope, &self.key).expect("the envelope seals")
    }

    async fn stop(self) {
        self.node.shutdown().await.expect("a clean shutdown");
        self.stub.abort();
    }
}

/// The stub, a single-voter store, the kernel, and the router `serve` builds.
async fn boot() -> Composed {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let addr = listener.local_addr().expect("its address");
    let stub = tokio::spawn(async move {
        let _ = axum::serve(listener, stub_router(addr)).await;
    });

    let origin = format!("http://{addr}");
    let config = config(addr);
    let idp = IdpConfig::derive(&config, CLIENT_ID).expect("the fixture configuration derives");
    let discovery = Discovery::fetch_within(&idp, Duration::from_secs(5))
        .await
        .expect("the stub's discovery document arrives");
    let jwks = Jwks::load(&discovery)
        .await
        .expect("the stub's key set loads");

    let dir = tempfile::tempdir().expect("a temp dir");
    let node = Store::open(&store_config(&dir.path().join("hiqlite")))
        .await
        .expect("a single-voter node opens");
    let store = node.handle();
    let manifest = Manifest::parse(MANIFEST).expect("the fixture manifest parses");
    let ledger = Ledger::open(
        store.clone(),
        LedgerSigner::from_seed([17u8; 32]),
        manifest.hash().expect("the manifest hashes"),
    )
    .await
    .expect("the chain opens and verifies");
    let kernel = Kernel::boot_with(
        manifest,
        store.clone(),
        ledger.clone(),
        KernelOptions {
            queue_capacity: 16,
            ..KernelOptions::default()
        },
    )
    .await
    .expect("the kernel boots against its own manifest");

    let key = SessionKey::from_bytes(&[19u8; 32]).expect("a key");
    let sessions = Sessions::new(
        &idp,
        &config,
        discovery,
        jwks.clone(),
        store.clone(),
        key.clone(),
        "the-client-secret".to_owned(),
    )
    .expect("the session context builds");
    let resource = Resource::derive(&idp).expect("the resource derives");
    let server = ResourceServer::new(&config, resource, jwks, store.clone(), kernel.clone());
    let bearer = RequireBearer::new(
        server,
        BearerRoutes::new()
            .service_route_pattern(Method::POST, "/api/things/{id}/parts")
            .service_route_pattern(Method::POST, "/nested/things/{id}/parts"),
    );
    let state = AppState::new(kernel, store, ledger, config.clone());
    let edge = Edge::builder(state)
        .mount("/", things("/api"))
        .mount("/nested", things(""))
        .csrf_exemption(csrf_exemption(config.cookie_scheme))
        .build();
    let router = with_identity_layers(edge, Some(sessions.clone()), Some(bearer));

    Composed {
        router,
        sessions,
        key,
        origin,
        node,
        _dir: dir,
        stub,
    }
}

/// An authenticated route: 401 for a request no layer authenticated.
async fn whoami(Authenticated(principal): Authenticated) -> String {
    principal.sub.as_str().to_owned()
}

/// Discovery and the fixture key set, the two documents the layers load.
fn stub_router(addr: SocketAddr) -> Router {
    let base = format!("http://{addr}");
    let issuer = format!("{base}{}", rahi_idp::ISSUER_PATH);
    let document = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{base}/auth/v1/oidc/authorize"),
        "token_endpoint": format!("{base}/auth/v1/oidc/token"),
        "userinfo_endpoint": format!("{base}/auth/v1/oidc/userinfo"),
        "end_session_endpoint": format!("{base}/auth/v1/oidc/logout"),
        "revocation_endpoint": format!("{base}/auth/v1/oidc/revoke"),
        "jwks_uri": format!("{base}/auth/v1/oidc/certs"),
    });
    Router::new()
        .route(
            "/auth/v1/.well-known/openid-configuration",
            get(move || {
                let document = document.clone();
                async move { axum::Json(document) }
            }),
        )
        .route(
            "/auth/v1/oidc/certs",
            get(|| async { ([(header::CONTENT_TYPE, "application/json")], JWKS) }),
        )
}

/// The cell's configuration: one origin, and it is the stub's.
fn config(addr: SocketAddr) -> Config {
    let public = format!("http://{addr}");
    let rauthy = addr.to_string();
    let env = BTreeMap::from([
        ("RAHI_PUBLIC_URL", public.as_str()),
        ("RAHI_RAUTHY_ADDR", rauthy.as_str()),
    ]);
    Config::from_env(&env).expect("the fixture environment is well formed")
}

fn request(method: &str, uri: &str, headers: &[(HeaderName, &str)]) -> Request<Body> {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    request.body(Body::empty()).expect("a well-formed request")
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// Serves the composed router on a loopback listener and sends `request`
/// over one HTTP/1.1 connection: the cell's own transport, with no
/// dependency beyond what the crate already has (051 D-9).
async fn send(router: &Router, request: Request<Body>) -> Answer {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a loopback listener");
    let addr = listener.local_addr().expect("the listener's address");
    let app = router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\nConnection: close\r\n",
        request.method(),
        request.uri()
    );
    for (name, value) in request.headers() {
        head.push_str(&format!(
            "{name}: {}\r\n",
            value.to_str().expect("a fixture header is visible ASCII")
        ));
    }
    head.push_str("\r\n");
    let raw = tokio::task::spawn_blocking(move || {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(addr).expect("a connection to the cell");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a read timeout");
        stream
            .write_all(head.as_bytes())
            .expect("the request is sent");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("the answer is read");
        raw
    })
    .await
    .expect("the exchange completes");
    server.abort();
    parse(&raw)
}

/// One HTTP/1.1 answer: status line, headers, and a body that is either
/// whole or chunked.
fn parse(raw: &[u8]) -> Answer {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("an answer with a header block");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("a status line");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .and_then(|code| StatusCode::from_u16(code).ok())
        .expect("a status code");
    let mut headers = HeaderMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').expect("a header line");
        headers.append(
            HeaderName::from_bytes(name.trim().as_bytes()).expect("a header name"),
            HeaderValue::from_str(value.trim()).expect("a header value"),
        );
    }
    let mut body = raw[split + 4..].to_vec();
    let chunked = headers
        .get(header::TRANSFER_ENCODING)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"chunked"));
    if chunked {
        body = dechunk(&body);
    }
    Answer {
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

fn dechunk(mut raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(line) = raw.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(String::from_utf8_lossy(&raw[..line]).trim(), 16)
            .expect("a chunk size");
        if size == 0 {
            break;
        }
        let chunk = raw
            .get(line + 2..line + 2 + size)
            .unwrap_or_else(|| panic!("a chunk declares {size} bytes but the answer ends first"));
        out.extend_from_slice(chunk);
        raw = raw.get(line + 4 + size..).unwrap_or_default();
    }
    out
}

fn store_config(data_dir: &std::path::Path) -> StoreConfig {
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

fn free_addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], free_port()))
}
