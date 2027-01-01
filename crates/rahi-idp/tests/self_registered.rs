//! A client that registers itself, against the pinned rauthy, with no
//! administrator in the loop (spec 052 FR-003 to FR-005, B-2, B-4, B-5).
//!
//! Opted in by `RAHI_TEST_RAUTHY`, the rauthy binary the image ships (which
//! `live.yml` extracts from the pinned image), as the harness's tests are
//! (052 D-10). The test starts that binary on its own loopback ports with a
//! fixture base environment and, on top of it, exactly the dynamic client
//! settings the packaging derives: [`Registration::rauthy_env`] for `token`
//! over this origin's [`Resource`], the registration token beside it. It
//! makes no admin API call: no scope, no client, no `default_aud` is
//! provisioned. The person who logs in is rauthy's bootstrap admin, whom
//! rauthy creates from its own environment.
//!
//! What it measures, on rauthy `v0.38.4`:
//!
//! - FR-003: a client registered with RFC 7591 metadata only, PKCE S256, and
//!   the published `resource` receives a token whose `aud` holds this
//!   resource, whose scopes are the allowed ones it asked for, and whose
//!   lifetime is the derived one, signed `RS256` because the packaging sets
//!   rauthy's default algorithm for a dynamic client (B-3, 052 D-18). It is
//!   admitted `200` by a scope-gated route and refused
//!   `403 insufficient_scope` by a route requiring a scope it was never
//!   allowed.
//! - B-3's refusals: a client that asks for `EdDSA` in the one RFC 7591
//!   field rauthy reads the algorithm from is signed `EdDSA`, and the
//!   resource server refuses that token on the algorithm.
//! - FR-004: another `resource` is refused `invalid_target` by rauthy; no
//!   `resource` yields a token refused `401 invalid_token` on the audience.
//! - FR-005: the published value is the origin with no path; the same value
//!   as a URL parser serializes it (a trailing `/`) is on the allow-list
//!   too, its token's `aud` holds that form, and the resource server admits
//!   it (052 D-4, D-20). The origin with any other path, port or scheme is
//!   refused `invalid_target`, because rauthy matches the list verbatim.
//!
//! Spec 074 AC-2 has its own test here, on a rauthy of its own: with
//! registration on, a self-registered client's service token is refused, an
//! administrator's service client is admitted where a route is declared
//! service-callable, and a person signing in through a self-registered client
//! is admitted. That test alone creates a client with the admin API key.

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

mod oidc;

use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use oidc::{query_param, send};
use rahi_idp::registration::{DynamicClients, RAUTHY_TOKEN_VAR};
use rahi_idp::{
    BearerRoutes, ClientName, ClientNames, Discovery, IdpConfig, Registration, RequireBearer,
    RequireScope, Resource, ResourceServer, with_bearer, with_scope,
};
use rahi_types::Config;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

/// The rauthy binary to start, which opts this test in.
const ENV_RAUTHY: &str = "RAHI_TEST_RAUTHY";
/// The bearer subtree of the cell under test.
const API_PREFIX: &str = "/api";
/// The scope the cell allows a self-registered client (B-4): one rauthy's
/// catalog holds from its first start, so no administrator creates it.
const SCOPE_ALLOWED: &str = "profile";
/// A scope in rauthy's catalog that the cell does not allow a
/// self-registered client, and the gate it does not open.
const SCOPE_WITHHELD: &str = "email";
/// The access token lifetime the cell derives for dynamic clients, which is
/// also the resource server's ceiling (B-4, 043 B-6).
const LIFETIME_SECS: u64 = 600;
/// The loopback redirect the client registers. Nothing listens on it:
/// rauthy answers the login with the code in a `Location`.
const REDIRECT: &str = "http://127.0.0.1:9876/callback";
/// The registration token rauthy is started with (B-1, `token`).
const REG_TOKEN: &str = "rahi-052-registration-token";
/// rauthy's bootstrap admin, the person who logs in.
const USER: &str = "admin@localhost";
/// That person's password.
const PASSWORD: &str = "Rahi052LiveAdminPassword123!";
/// The admin API key rauthy is started with, for spec 074's service client.
const API_KEY_NAME: &str = "rahi-074";
/// That key's secret.
const API_KEY_SECRET: &str = "Rahi074ApiKeySecret0123456789abcdefghijklmnopqrstuvwxyz0123456789";
/// What the key may do, as JSON: create a client, configure it, read its
/// secret.
const API_KEY_ACCESS: &str = r#"[{"group":"Clients","access_rights":["read","create","update"]},{"group":"Secrets","access_rights":["read"]}]"#;
/// What the key may do in spec 078's test instead: read a client, which is all
/// the reader needs, and delete one, which only the test does.
const NAME_KEY_ACCESS: &str = r#"[{"group":"Clients","access_rights":["read","delete"]}]"#;
/// The client an administrator creates (spec 074).
const SERVICE_CLIENT: &str = "rahi-074-service";
/// How long rauthy may take to answer its health route. A debug build
/// hashes the bootstrap password slowly; the shipped binary is much faster.
const BOOT_BUDGET: Duration = Duration::from_secs(240);

/// Spec 037 B-4: a skip is a pass only when the runner did not ask for
/// rauthy.
fn skip(message: &str) {
    assert!(
        std::env::var("RAHI_REQUIRE_RAUTHY").as_deref() != Ok("1"),
        "RAHI_REQUIRE_RAUTHY=1 and skipped: {message}"
    );
    eprintln!("skipped: {message}");
}

#[tokio::test]
async fn a_self_registered_client_gets_a_token_for_this_cell_with_no_administrator() {
    let Some(binary) = std::env::var_os(ENV_RAUTHY).map(PathBuf::from) else {
        skip(&format!(
            "set {ENV_RAUTHY} to a rauthy binary at the pinned release to run spec 052 FR-003"
        ));
        return;
    };
    let rauthy = LiveRauthy::start(&binary);
    let origin = rauthy.origin.clone();

    let env = BTreeMap::from([
        ("RAHI_PUBLIC_URL", origin.as_str()),
        ("RAHI_RAUTHY_ADDR", rauthy.addr.as_str()),
    ]);
    let config = Config::from_env(&env).expect("the origin is a well formed public url");
    let idp = IdpConfig::derive(&config, "self-registered").expect("the identity derives");
    let resource = Resource::derive(&idp).expect("the resource derives");
    let published = resource.metadata().resource;
    assert_eq!(published, origin, "the published resource is the origin");

    let discovery = Discovery::fetch_within(&idp, Duration::from_secs(10))
        .await
        .expect("the pinned rauthy publishes a document this cell accepts");
    let live = Flow::new(&origin);
    assert_eq!(
        live.discovery()
            .await
            .get("registration_endpoint")
            .and_then(Value::as_str),
        Some(format!("{origin}/auth/v1/clients_dyn").as_str()),
        "B-1: rauthy serves the endpoint the metadata advertises"
    );

    // B-1, `token`: without the derived token nobody registers.
    assert_eq!(
        live.register_status(None, &standard_metadata()).await,
        StatusCode::UNAUTHORIZED,
        "registration under `token` needs the token"
    );

    // The cell under test: rauthy's real key set, this origin's resource,
    // the derived lifetime as its ceiling, and two scope gates.
    let cell = oidc::boot().await;
    let jwks = rahi_idp::Jwks::load(&discovery)
        .await
        .expect("rauthy's key set loads");
    let server = ResourceServer::new(
        &config,
        Resource::derive(&idp).expect("the resource derives"),
        jwks,
        cell.sessions.store().clone(),
        cell.kernel.clone(),
    )
    .with_lifetime(Duration::from_secs(LIFETIME_SECS));
    let granted = with_scope(
        RequireScope::new(SCOPE_ALLOWED, cell.kernel.clone()),
        Router::new().route("/read", get(|| async { "read" })),
    );
    let withheld = with_scope(
        RequireScope::new(SCOPE_WITHHELD, cell.kernel.clone()),
        Router::new().route("/write", get(|| async { "write" })),
    );
    let app = with_bearer(
        RequireBearer::new(server.clone(), BearerRoutes::new().route(API_PREFIX)),
        Router::new().nest(API_PREFIX, granted.merge(withheld)),
    );

    // FR-003, as a standards-only client sends it.
    let standard = live.register(&standard_metadata()).await;
    let token = live
        .token(&standard, Some(&published), Some(&published))
        .await;
    let (head, claims) = decoded(&token);
    assert_eq!(claims["aud"], json!([standard, published]), "B-2");
    assert_eq!(
        claims["scope"],
        json!(format!("openid {SCOPE_ALLOWED}")),
        "B-4: the allowed scope it asked for, and not the withheld one"
    );
    assert_eq!(
        claims["exp"].as_u64().unwrap() - claims["iat"].as_u64().unwrap(),
        LIFETIME_SECS,
        "B-4: the derived lifetime, not rauthy's thirty minutes"
    );
    // B-3 (052 D-3 (b), D-18): the client requested no algorithm, and the
    // packaging sets rauthy's default for one to the algorithm the resource
    // server verifies, so the token it is issued is admitted unchanged.
    assert_eq!(
        head["alg"],
        json!("RS256"),
        "DYN_CLIENT_DEFAULT_TOKEN_ALG reached rauthy"
    );
    let client = standard;
    let admitted = send(&app, with_token("/api/read", &token)).await;
    assert_eq!(
        admitted.status,
        StatusCode::OK,
        "FR-003: a standards-only client's token opens the allowed scope: {}",
        admitted.body
    );
    let forbidden = send(&app, with_token("/api/write", &token)).await;
    assert_eq!(
        forbidden.status,
        StatusCode::FORBIDDEN,
        "{}",
        forbidden.body
    );
    let challenge = forbidden.headers[header::WWW_AUTHENTICATE]
        .to_str()
        .expect("the challenge is ascii");
    assert!(challenge.contains("insufficient_scope"), "{challenge}");
    assert!(challenge.contains(SCOPE_WITHHELD), "{challenge}");
    eprintln!(
        "052 FR-003 (standards-only): aud {}, scope {}, lifetime {LIFETIME_SECS}s, alg RS256, \
         read 200, write 403 insufficient_scope",
        claims["aud"], claims["scope"]
    );

    // B-3's refusals hold: a client that asks for EdDSA in the one RFC 7591
    // field rauthy reads the algorithm from gets it, and the resource
    // server, which verifies RS256 only, refuses it on the algorithm before
    // the audience is read.
    let mut eddsa = standard_metadata();
    eddsa["token_endpoint_auth_signing_alg"] = json!("EdDSA");
    let asked = live.register(&eddsa).await;
    let token = live.token(&asked, Some(&published), Some(&published)).await;
    let (head, claims) = decoded(&token);
    assert_eq!(head["alg"], json!("EdDSA"));
    assert_eq!(claims["aud"], json!([asked, published]), "B-2");
    let refused = server
        .validate(&token)
        .await
        .expect_err("the chassis verifies RS256 only");
    assert!(
        matches!(&refused, rahi_types::Error::Unauthorized(why) if why.contains("\"EdDSA\"")),
        "refused on the algorithm, before the audience is read: {refused}"
    );
    eprintln!("052 B-3 (EdDSA requested): refused on the algorithm");

    // FR-004: another resource is refused by rauthy at the authorization
    // request, which answers the client's redirect with `invalid_target`;
    // a resource the code was not issued for, at the exchange.
    let elsewhere = "https://elsewhere.example.com";
    assert_eq!(
        live.authorization_error(&client, elsewhere).await,
        Some("invalid_target".to_owned()),
        "another resource at authorization"
    );
    assert_eq!(
        live.authorization_error(&client, &published).await,
        None,
        "the published resource is accepted at authorization"
    );
    let verifier = pkce_verifier();
    let (status, body) = live.login(&client, Some(&published), &verifier).await;
    assert!(status.is_success(), "{status}: {body}");
    let code = query_param(&body, "code").expect("the login yields a code");
    let (status, body) = live
        .exchange(&client, &code, &verifier, Some(elsewhere))
        .await;
    assert_invalid_target(status, &body, "another resource at the exchange");
    eprintln!("052 FR-004: another resource refused invalid_target at authorization and exchange");

    // FR-004: no resource at all is a token without this audience.
    let token = live.token(&client, None, None).await;
    let (_, claims) = decoded(&token);
    assert_eq!(claims["aud"], json!(client), "only the client itself");
    let unaddressed = send(&app, with_token("/api/read", &token)).await;
    assert_eq!(unaddressed.status, StatusCode::UNAUTHORIZED);
    assert!(
        unaddressed.headers[header::WWW_AUTHENTICATE]
            .to_str()
            .unwrap()
            .contains("error=\"invalid_token\""),
        "{:?}",
        unaddressed.headers
    );
    let refused = server.validate(&token).await.expect_err("no audience");
    assert!(
        matches!(&refused, rahi_types::Error::Unauthorized(why)
            if why == &format!("the token's audience does not include this resource {origin:?}")),
        "refused on the audience: {refused}"
    );
    eprintln!("052 FR-004: no resource, 401 invalid_token on the audience");

    // FR-005: the value as a URL parser serializes it.
    let serialized = url::Url::parse(&published)
        .expect("the resource is a URL")
        .to_string();
    assert_eq!(
        serialized,
        format!("{published}/"),
        "a parser adds the path"
    );
    assert_eq!(
        live.authorization_error(&client, &serialized).await,
        None,
        "the serialized form at authorization"
    );
    let token = live
        .token(&client, Some(&serialized), Some(&serialized))
        .await;
    let (_, claims) = decoded(&token);
    assert!(
        claims["aud"]
            .as_array()
            .is_some_and(|aud| aud.contains(&json!(serialized))),
        "rauthy puts the form the client asked for in `aud`: {}",
        claims["aud"]
    );
    let admitted = send(&app, with_token("/api/read", &token)).await;
    assert_eq!(admitted.status, StatusCode::OK, "{}", admitted.body);
    let authority = published.strip_prefix("http://").expect("an http origin");
    let (host, _) = authority.rsplit_once(':').expect("a port");
    for other in [
        format!("{published}/mcp"),
        format!("{published}//"),
        format!("http://{host}:1/"),
        format!("https://{authority}/"),
        "http://elsewhere.example.com/".to_owned(),
    ] {
        assert_eq!(
            live.authorization_error(&client, &other).await,
            Some("invalid_target".to_owned()),
            "{other}"
        );
    }
    eprintln!(
        "052 FR-005: published {published:?} and serialized {serialized:?} admitted; any \
         other path, port, scheme or host refused invalid_target"
    );
    cell.shutdown().await;
}

/// Spec 074 AC-2, against the pinned rauthy with registration on and the
/// packaging's `CLIENT_CREDENTIALS_MAP_SUB=true`.
#[tokio::test]
async fn a_service_client_is_one_an_administrator_created() {
    let Some(binary) = std::env::var_os(ENV_RAUTHY).map(PathBuf::from) else {
        skip(&format!(
            "set {ENV_RAUTHY} to a rauthy binary at the pinned release to run spec 074 AC-2"
        ));
        return;
    };
    let rauthy = LiveRauthy::start(&binary);
    let origin = rauthy.origin.clone();
    let env = BTreeMap::from([
        ("RAHI_PUBLIC_URL", origin.as_str()),
        ("RAHI_RAUTHY_ADDR", rauthy.addr.as_str()),
    ]);
    let config = Config::from_env(&env).expect("the origin is a well formed public url");
    let idp = IdpConfig::derive(&config, "self-registered").expect("the identity derives");
    let discovery = Discovery::fetch_within(&idp, Duration::from_secs(10))
        .await
        .expect("the pinned rauthy publishes a document this cell accepts");
    let cell = oidc::boot().await;
    let server = ResourceServer::new(
        &config,
        Resource::derive(&idp).expect("the resource derives"),
        rahi_idp::Jwks::load(&discovery)
            .await
            .expect("rauthy's key set loads"),
        cell.sessions.store().clone(),
        cell.kernel.clone(),
    )
    .with_lifetime(Duration::from_secs(LIFETIME_SECS));
    let app = with_bearer(
        RequireBearer::new(
            server,
            BearerRoutes::new()
                .route(API_PREFIX)
                .service_route("/api/ingest"),
        ),
        Router::new()
            .route("/api/read", get(|| async { "read" }))
            .route("/api/ingest", get(|| async { "ingested" })),
    );
    let live = Flow::new(&origin);

    // A client that registered itself for the client credentials grant gets a
    // token rauthy signed for this resource, with a subject.
    let registered = live
        .registered(&json!({
            "client_name": "rahi-074",
            "redirect_uris": [REDIRECT],
            "grant_types": ["client_credentials"],
            "token_endpoint_auth_method": "client_secret_post",
        }))
        .await;
    let id = registered["client_id"].as_str().expect("a client id");
    let secret = registered["client_secret"].as_str().expect("a secret");
    assert!(id.starts_with(rahi_idp::bearer::SELF_REGISTERED_PREFIX));
    let token = live.service_token(id, secret, &origin).await;
    let (head, claims) = decoded(&token);
    assert_eq!(head["alg"], json!("RS256"));
    assert_eq!(claims["sub"], json!(id), "the setting maps the subject");
    assert_eq!(claims["azp"], json!(id));
    assert_eq!(claims["aud"], json!([id, origin]));
    for path in ["/api/ingest", "/api/read"] {
        let refused = send(&app, with_token(path, &token)).await;
        assert_eq!(
            refused.status,
            StatusCode::UNAUTHORIZED,
            "{path}: {}",
            refused.body
        );
        assert!(
            refused.headers[header::WWW_AUTHENTICATE]
                .to_str()
                .expect("the challenge is ascii")
                .contains("error=\"invalid_token\""),
            "{path}: {:?}",
            refused.headers
        );
        assert!(
            refused.body.contains("registered itself"),
            "{path}: refused for this reason and no other: {}",
            refused.body
        );
    }

    // The same grant for a client an administrator created.
    let secret = live.create_service_client(&origin).await;
    let token = live.service_token(SERVICE_CLIENT, &secret, &origin).await;
    let (_, claims) = decoded(&token);
    assert_eq!(claims["sub"], json!(SERVICE_CLIENT));
    assert_eq!(claims["azp"], json!(SERVICE_CLIENT));
    let admitted = send(&app, with_token("/api/ingest", &token)).await;
    assert_eq!(admitted.status, StatusCode::OK, "{}", admitted.body);
    let refused = send(&app, with_token("/api/read", &token)).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert!(
        refused.json()["decision"].is_string(),
        "025 B-4: the refusal is ledgered: {}",
        refused.body
    );

    // A person through a self-registered client is a person.
    let client = live.register(&standard_metadata()).await;
    let token = live.token(&client, Some(&origin), Some(&origin)).await;
    let (_, claims) = decoded(&token);
    assert_ne!(claims["sub"], claims["azp"], "the subject is the person");
    for path in ["/api/read", "/api/ingest"] {
        let admitted = send(&app, with_token(path, &token)).await;
        assert_eq!(admitted.status, StatusCode::OK, "{path}: {}", admitted.body);
    }
    eprintln!(
        "074 AC-2: self-registered service 401 on both routes; administered service 200 where \
         declared and 403 elsewhere; a person through a self-registered client 200"
    );
    cell.shutdown().await;
}

/// Spec 078 AC-5, against the pinned rauthy: the name a client registered
/// with, no name for one that gave none, and no name once it is deleted.
#[tokio::test]
async fn a_registered_client_answers_its_name_until_it_is_deleted() {
    let Some(binary) = std::env::var_os(ENV_RAUTHY).map(PathBuf::from) else {
        skip(&format!(
            "set {ENV_RAUTHY} to a rauthy binary at the pinned release to run spec 078 AC-5"
        ));
        return;
    };
    let rauthy = LiveRauthy::start_with_key(&binary, NAME_KEY_ACCESS);
    let live = Flow::new(&rauthy.origin);
    let named = live.register(&standard_metadata()).await;
    let mut metadata = standard_metadata();
    metadata
        .as_object_mut()
        .expect("an object")
        .remove("client_name");
    let unnamed = live.register(&metadata).await;

    // A fresh reader for each question, and again when a loaded machine does
    // not answer within the 500 ms.
    let ask = async |id: &str| {
        for _ in 0..20 {
            let answer = ClientNames::new(
                &format!("http://{}", rauthy.addr),
                &format!("{API_KEY_NAME}${API_KEY_SECRET}"),
            )
            .expect("the reader builds")
            .name_of(id)
            .await;
            if answer != ClientName::CouldNotAsk {
                return answer;
            }
        }
        ClientName::CouldNotAsk
    };
    assert_eq!(ask(&named).await, ClientName::Name("rahi-052".to_owned()));
    assert_eq!(ask(&unnamed).await, ClientName::NoName);

    let deleted = live
        .http
        .delete(format!("{}/auth/v1/clients/{named}", live.origin))
        .header(
            header::AUTHORIZATION,
            format!("API-Key {API_KEY_NAME}${API_KEY_SECRET}"),
        )
        .send()
        .await
        .expect("rauthy answers the deletion");
    assert!(deleted.status().is_success(), "{}", deleted.status());
    assert_eq!(ask(&named).await, ClientName::NoName);
}

/// RFC 7591 metadata and nothing else: a redirect URI, the grants, and a
/// public client's authentication method.
fn standard_metadata() -> Value {
    json!({
        "client_name": "rahi-052",
        "redirect_uris": [REDIRECT],
        "grant_types": ["authorization_code"],
        "token_endpoint_auth_method": "none",
    })
}

fn assert_invalid_target(status: reqwest::StatusCode, body: &str, what: &str) {
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{what}: {body}");
    assert!(body.contains("invalid_target"), "{what}: {body}");
}

/// A GET carrying a bearer credential.
fn with_token(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .expect("a request")
}

/// A JWT's header and claims, decoded without verification: the resource
/// server verifies every token that matters here on its own.
fn decoded(token: &str) -> (Value, Value) {
    let parts: Vec<_> = token.split('.').collect();
    assert_eq!(parts.len(), 3, "rauthy issues a three-part JWT");
    let decode = |part: &str| -> Value {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).expect("base64url")).expect("JSON")
    };
    (decode(parts[0]), decode(parts[1]))
}

/// A PKCE verifier: 32 random bytes, base64url without padding.
fn pkce_verifier() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system entropy source answers");
    URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()))
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|addr| addr.port())
        .expect("a free loopback port")
}

/// The pinned rauthy, started for this test and stopped with it.
struct LiveRauthy {
    child: Child,
    origin: String,
    addr: String,
    _dir: tempfile::TempDir,
}

impl LiveRauthy {
    /// Start `binary` with a fixture base environment and the dynamic client
    /// settings the packaging derives for this origin under `token`.
    fn start(binary: &Path) -> Self {
        Self::start_with_key(binary, API_KEY_ACCESS)
    }

    /// The same, with an admin API key that may do `access`.
    fn start_with_key(binary: &Path, access: &str) -> Self {
        let dir = tempfile::tempdir().expect("a scratch directory");
        let http = free_port();
        let origin = format!("http://localhost:{http}");
        let addr: SocketAddr = ([127, 0, 0, 1], http).into();

        let config = Config::from_env(&BTreeMap::from([("RAHI_PUBLIC_URL", origin.as_str())]))
            .expect("the origin is a well formed public url");
        let idp = IdpConfig::derive(&config, "self-registered").expect("the identity derives");
        let resource = Resource::derive(&idp).expect("the resource derives");
        let settings = DynamicClients::new(&resource, [SCOPE_ALLOWED], LIFETIME_SECS)
            .expect("the settings derive");
        let mut derived = Registration::Token.rauthy_env(&settings);
        derived.push((RAUTHY_TOKEN_VAR, REG_TOKEN.to_owned()));

        let config_file = dir.path().join("config.toml");
        std::fs::write(&config_file, "").expect("the empty config file");
        let (raft, api) = (free_port(), free_port());
        let mut command = Command::new(binary);
        command
            .arg("serve")
            .arg("-c")
            .arg(&config_file)
            .current_dir(dir.path())
            .env_clear()
            .envs([
                ("PUB_URL", format!("localhost:{http}")),
                ("LISTEN_SCHEME", "http".to_owned()),
                ("LISTEN_ADDRESS", "127.0.0.1".to_owned()),
                ("LISTEN_PORT_HTTP", http.to_string()),
                ("COOKIE_MODE", "danger-insecure".to_owned()),
                ("RP_ID", "localhost".to_owned()),
                ("RP_ORIGIN", origin.clone()),
                ("RP_NAME", "rahi-052".to_owned()),
                ("HQL_NODE_ID", "1".to_owned()),
                ("HQL_NODES", format!("1 127.0.0.1:{raft} 127.0.0.1:{api}")),
                ("HQL_LISTEN_ADDR_API", "127.0.0.1".to_owned()),
                ("HQL_LISTEN_ADDR_RAFT", "127.0.0.1".to_owned()),
                (
                    "HQL_DATA_DIR",
                    dir.path().join("hiqlite").display().to_string(),
                ),
                (
                    "HQL_SECRET_RAFT",
                    "Rahi052RaftSecret0123456789abcdefghijklmnopqrstuvwxyz0123456789".to_owned(),
                ),
                (
                    "HQL_SECRET_API",
                    "Rahi052ApiClusterSecret0123456789abcdefghijklmnopqrstuvwxyz0123456789"
                        .to_owned(),
                ),
                (
                    "ENC_KEYS",
                    "live/9/KslT9sVWd0aEnR9e0AVrd4aTue/etZIqCm4PsjsnU=".to_owned(),
                ),
                ("ENC_KEY_ACTIVE", "live".to_owned()),
                ("BOOTSTRAP_ADMIN_EMAIL", USER.to_owned()),
                ("BOOTSTRAP_ADMIN_PASSWORD_PLAIN", PASSWORD.to_owned()),
                // The packaging's fixed line (spec 074 B-1).
                ("CLIENT_CREDENTIALS_MAP_SUB", "true".to_owned()),
                (
                    "BOOTSTRAP_API_KEY",
                    STANDARD.encode(format!(
                        r#"{{"name":"{API_KEY_NAME}","exp":null,"access":{access}}}"#
                    )),
                ),
                ("BOOTSTRAP_API_KEY_SECRET", API_KEY_SECRET.to_owned()),
            ])
            .envs(derived)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for inherited in ["PATH", "HOME", "TZ"] {
            if let Some(value) = std::env::var_os(inherited) {
                command.env(inherited, value);
            }
        }
        let child = command.spawn().unwrap_or_else(|err| {
            panic!(
                "{ENV_RAUTHY} names {}, which does not start: {err}",
                binary.display()
            )
        });
        let mut live = Self {
            child,
            origin,
            addr: addr.to_string(),
            _dir: dir,
        };
        live.await_health();
        live
    }

    fn await_health(&mut self) {
        let health = format!("http://{}/auth/v1/health", self.addr);
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().expect("the child can be polled") {
                panic!("rauthy exited before it was healthy: {status}");
            }
            if health_ok(&health) {
                return;
            }
            assert!(
                started.elapsed() < BOOT_BUDGET,
                "rauthy did not answer {health} within {BOOT_BUDGET:?}"
            );
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for LiveRauthy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A health probe without an async runtime: one HTTP/1.0 GET over a plain
/// socket, answered `200` or not.
fn health_ok(url: &str) -> bool {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect(authority) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let request = format!("GET /{path} HTTP/1.0\r\nHost: {authority}\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    let Ok(n) = stream.read(&mut head) else {
        return false;
    };
    let head = String::from_utf8_lossy(&head[..n]);
    head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200")
}

/// The client's side of the flow, over rauthy's own HTTP API.
struct Flow {
    origin: String,
    http: reqwest::Client,
}

impl Flow {
    fn new(origin: &str) -> Self {
        Self {
            origin: origin.to_owned(),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                // rauthy refuses a login with an empty `User-Agent`.
                .user_agent("rahi-052")
                .build()
                .expect("a client builds"),
        }
    }

    async fn discovery(&self) -> Value {
        self.http
            .get(format!(
                "{}/auth/v1/.well-known/openid-configuration",
                self.origin
            ))
            .send()
            .await
            .expect("rauthy answers discovery")
            .json()
            .await
            .expect("discovery is JSON")
    }

    /// The status of a registration with `metadata`, presenting `token`.
    async fn register_status(&self, token: Option<&str>, metadata: &Value) -> StatusCode {
        let mut request = self
            .http
            .post(format!("{}/auth/v1/clients_dyn", self.origin))
            .json(metadata);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let status = request
            .send()
            .await
            .expect("rauthy answers the registration")
            .status();
        StatusCode::from_u16(status.as_u16()).expect("a status")
    }

    /// Register a client with `metadata` through RFC 7591 (B-1, B-5).
    async fn register(&self, metadata: &Value) -> String {
        let body = self.registered(metadata).await;
        let id = body["client_id"].as_str().expect("a client id").to_owned();
        assert!(id.starts_with("dyn$"), "a dynamic client: {id}");
        id
    }

    /// The whole answer to a registration, which holds a confidential
    /// client's secret.
    async fn registered(&self, metadata: &Value) -> Value {
        let answer = self
            .http
            .post(format!("{}/auth/v1/clients_dyn", self.origin))
            .header(header::AUTHORIZATION, format!("Bearer {REG_TOKEN}"))
            .json(metadata)
            .send()
            .await
            .expect("rauthy answers the registration");
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        assert_eq!(
            status,
            reqwest::StatusCode::CREATED,
            "registration answered {status}: {body}"
        );
        serde_json::from_str(&body).expect("the registration is JSON")
    }

    /// Create [`SERVICE_CLIENT`] as an administrator does, for the client
    /// credentials grant and `resource` only. Returns its secret.
    async fn create_service_client(&self, resource: &str) -> String {
        let clients = format!("{}/auth/v1/clients", self.origin);
        let one = format!("{clients}/{SERVICE_CLIENT}");
        self.administer(self.http.post(&clients).json(&json!({
            "id": SERVICE_CLIENT,
            "name": SERVICE_CLIENT,
            "confidential": true,
            "redirect_uris": [REDIRECT],
        })))
        .await;
        self.administer(self.http.put(&one).json(&json!({
            "name": SERVICE_CLIENT,
            "confidential": true,
            "redirect_uris": [REDIRECT],
            "enabled": true,
            "flows_enabled": ["client_credentials"],
            "access_token_alg": "RS256",
            "id_token_alg": "RS256",
            "auth_code_lifetime": 60,
            "access_token_lifetime": LIFETIME_SECS,
            "scopes": ["openid"],
            "default_scopes": ["openid"],
            "challenges": ["S256"],
            "force_mfa": false,
            "allowed_resources": [resource],
        })))
        .await;
        self.administer(self.http.post(format!("{one}/secret")))
            .await["secret"]
            .as_str()
            .expect("a confidential client has a secret")
            .to_owned()
    }

    /// Send one admin request with the bootstrap API key.
    async fn administer(&self, request: reqwest::RequestBuilder) -> Value {
        let answer = request
            .header(
                header::AUTHORIZATION,
                format!("API-Key {API_KEY_NAME}${API_KEY_SECRET}"),
            )
            .send()
            .await
            .expect("rauthy answers the admin request");
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        assert!(
            status.is_success(),
            "the admin request answered {status}: {body}"
        );
        serde_json::from_str(&body).expect("the admin answer is JSON")
    }

    /// The access token of a client credentials grant for `resource`.
    async fn service_token(&self, client_id: &str, secret: &str, resource: &str) -> String {
        let answer = self
            .http
            .post(format!("{}/auth/v1/oidc/token", self.origin))
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", client_id),
                ("client_secret", secret),
                ("resource", resource),
            ])
            .send()
            .await
            .expect("rauthy answers the token request");
        let status = answer.status();
        let body = answer.text().await.unwrap_or_default();
        assert!(status.is_success(), "the grant answered {status}: {body}");
        let body: Value = serde_json::from_str(&body).expect("the token response is JSON");
        body["access_token"]
            .as_str()
            .expect("an access token")
            .to_owned()
    }

    /// What rauthy answers the authorization request a browser would carry
    /// for `client_id` with `resource`: the `error` of the redirect it sends
    /// back to the client, or `None` when it shows the login instead.
    async fn authorization_error(&self, client_id: &str, resource: &str) -> Option<String> {
        let challenge = pkce_challenge(&pkce_verifier());
        let mut url = url::Url::parse(&format!("{}/auth/v1/oidc/authorize", self.origin))
            .expect("the authorization endpoint is a URL");
        url.query_pairs_mut().extend_pairs([
            ("client_id", client_id),
            ("redirect_uri", REDIRECT),
            ("response_type", "code"),
            ("scope", "openid profile"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", resource),
        ]);
        let answer = self
            .http
            .get(url.as_str())
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .expect("rauthy answers the authorization request");
        let status = answer.status();
        if status == reqwest::StatusCode::OK {
            return None;
        }
        let location = answer
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .unwrap_or_else(|| panic!("the authorization request answered {status}"));
        assert_eq!(
            location.split('?').next(),
            Some(REDIRECT),
            "an error goes back to the client's redirect"
        );
        query_param(&location, "error")
    }

    /// Log in and authorize, with `resource` on the authorization request.
    /// Returns the status and, on success, the `Location` with the code, or
    /// the body otherwise.
    async fn login(
        &self,
        client_id: &str,
        resource: Option<&str>,
        verifier: &str,
    ) -> (reqwest::StatusCode, String) {
        let (cookie, csrf) = self.session().await;
        let mut request = json!({
            "email": USER,
            "password": PASSWORD,
            "pow": self.proof_of_work().await,
            "client_id": client_id,
            "redirect_uri": REDIRECT,
            "scopes": ["openid", SCOPE_ALLOWED, SCOPE_WITHHELD],
            "code_challenge": pkce_challenge(verifier),
            "code_challenge_method": "S256",
        });
        if let Some(resource) = resource {
            request["resource"] = json!(resource);
        }
        let answer = self
            .http
            .post(format!("{}/auth/v1/oidc/authorize", self.origin))
            .header(header::COOKIE, cookie)
            .header("x-csrf-token", csrf)
            .json(&request)
            .send()
            .await
            .expect("rauthy answers the authorization request");
        let status = answer.status();
        let location = answer
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = answer.text().await.unwrap_or_default();
        match (status.is_success(), location) {
            (true, Some(location)) => {
                assert_eq!(location.split('?').next(), Some(REDIRECT));
                (status, location)
            }
            _ => (status, body),
        }
    }

    /// Exchange a code, with `resource` on the token request.
    async fn exchange(
        &self,
        client_id: &str,
        code: &str,
        verifier: &str,
        resource: Option<&str>,
    ) -> (reqwest::StatusCode, String) {
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
        ];
        if let Some(resource) = resource {
            form.push(("resource", resource));
        }
        let answer = self
            .http
            .post(format!("{}/auth/v1/oidc/token", self.origin))
            .form(&form)
            .send()
            .await
            .expect("rauthy answers the token request");
        (answer.status(), answer.text().await.unwrap_or_default())
    }

    /// The whole flow: a login with `at_authorization` and an exchange with
    /// `at_exchange`, both of which must succeed. Returns the access token.
    async fn token(
        &self,
        client_id: &str,
        at_authorization: Option<&str>,
        at_exchange: Option<&str>,
    ) -> String {
        let verifier = pkce_verifier();
        let (status, location) = self.login(client_id, at_authorization, &verifier).await;
        assert!(
            status.is_success(),
            "the login answered {status}: {location}"
        );
        let code = query_param(&location, "code").expect("the redirect carries the code");
        let (status, body) = self
            .exchange(client_id, &code, &verifier, at_exchange)
            .await;
        assert!(
            status.is_success(),
            "the exchange answered {status}: {body}"
        );
        let body: Value = serde_json::from_str(&body).expect("the token response is JSON");
        body["access_token"]
            .as_str()
            .expect("an access token")
            .to_owned()
    }

    /// An anonymous session, which rauthy's login endpoint requires.
    async fn session(&self) -> (String, String) {
        let answer = self
            .http
            .post(format!("{}/auth/v1/oidc/session", self.origin))
            .send()
            .await
            .expect("rauthy answers the session request");
        let cookie = answer.headers()[header::SET_COOKIE]
            .to_str()
            .expect("the cookie is ascii")
            .split(';')
            .next()
            .expect("a cookie pair")
            .to_owned();
        let body: Value = answer.json().await.expect("the session is JSON");
        let csrf = body["csrf_token"]
            .as_str()
            .expect("a csrf token")
            .to_owned();
        (cookie, csrf)
    }

    /// Fetch rauthy's proof of work challenge and solve it.
    async fn proof_of_work(&self) -> String {
        let challenge = self
            .http
            .post(format!("{}/auth/v1/pow", self.origin))
            .send()
            .await
            .expect("rauthy answers the proof of work request")
            .text()
            .await
            .expect("the challenge is text");
        let challenge = challenge.trim().to_owned();
        let difficulty: u32 = challenge
            .get(2..4)
            .and_then(|field| field.parse().ok())
            .expect("the challenge states its difficulty");
        for counter in 0u64.. {
            let attempt = format!("{challenge}{counter}");
            if leading_zero_bits(digest(&SHA256, attempt.as_bytes()).as_ref()) >= difficulty {
                return attempt;
            }
        }
        unreachable!("the counter is unbounded")
    }
}

fn leading_zero_bits(bytes: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in bytes {
        bits += byte.leading_zeros();
        if *byte != 0 {
            break;
        }
    }
    bits
}
