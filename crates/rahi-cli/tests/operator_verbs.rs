//! Spec 058 B-4: `rahi idp blocks`, `unblock` and `delete-user`, run as the
//! binary against a stub rauthy (AC-2, AC-3, AC-4), and against the pinned
//! rauthy under `supervise` (AC-6).
//!
//! The live leg is gated on `RAHI_TEST_RAUTHY`; with `RAHI_REQUIRE_RAUTHY=1`
//! (the live workflow) a missing rauthy fails instead of skipping (spec 037
//! B-4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use rahi_ops::rauthy_session::AdminSession;
use rahi_ops::{ADMIN_TOKEN_FILE, KeySet, OPERATOR_TOKEN_FILE};
use serde_json::{Value, json};
use stop_fixture::Node;

fixture_entry!();

const OPERATOR: &str = "API-Key rahi-operator$held";

/// `METHOD path authorization` of every request.
type Seen = Arc<Mutex<Vec<String>>>;

struct Stub {
    addr: String,
    seen: Seen,
    _runtime: tokio::runtime::Runtime,
}

impl Stub {
    fn start() -> Self {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let seen = Seen::default();
        let app = Router::new().fallback(answer).with_state(seen.clone());
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        runtime.spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            addr,
            seen,
            _runtime: runtime,
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

async fn answer(
    State(seen): State<Seen>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> (StatusCode, String) {
    let authorization = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("none");
    seen.lock()
        .unwrap()
        .push(format!("{method} {} {authorization}", uri.path()));
    match (method.as_str(), uri.path()) {
        ("GET", "/auth/v1/blacklist") => (
            StatusCode::OK,
            json!({ "ips": [
                { "ip": "203.0.113.7", "exp": 1_800_000_000 },
                { "ip": "2001:db8::1", "exp": 1_800_000_060 },
            ] })
            .to_string(),
        ),
        ("DELETE", "/auth/v1/blacklist/203.0.113.7" | "/auth/v1/blacklist/2001:db8::1") => {
            (StatusCode::OK, String::new())
        }
        ("GET", "/auth/v1/users/u1") => (
            StatusCode::OK,
            json!({ "id": "u1", "email": "temp@localhost", "enabled": true }).to_string(),
        ),
        ("DELETE", "/auth/v1/users/u1") => (StatusCode::NO_CONTENT, String::new()),
        _ => (
            StatusCode::NOT_FOUND,
            json!({ "error": "NotFound", "message": "no rows returned" }).to_string(),
        ),
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

/// A volume holding the app token and, with `operator`, the operator token.
fn volume(operator: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let keys = KeySet::at(dir.path().join("keys"));
    keys.write(ADMIN_TOKEN_FILE, b"rahi$app-secret").unwrap();
    if operator {
        keys.write(OPERATOR_TOKEN_FILE, b"rahi-operator$held")
            .unwrap();
    }
    dir
}

fn rahi(args: &[&str], env: &[(&str, &str)]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_rahi"))
        .args(args)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .envs(env.iter().copied())
        .output()
        .unwrap();
    Run {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn against(stub: &Stub, volume: &tempfile::TempDir, args: &[&str]) -> Run {
    let run = rahi(
        args,
        &[
            ("RAHI_PUBLIC_URL", "https://cell.example"),
            ("RAHI_DATA_DIR", volume.path().to_str().unwrap()),
            ("RAHI_RAUTHY_ADDR", &stub.addr),
        ],
    );
    for secret in ["app-secret", "$held"] {
        assert!(
            !format!("{}{}", run.stdout, run.stderr).contains(secret),
            "{args:?} printed a token"
        );
    }
    run
}

#[test]
fn blocks_lists_each_address_with_its_expiry() {
    let (stub, volume) = (Stub::start(), volume(true));
    let run = against(&stub, &volume, &["idp", "blocks"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "203.0.113.7 until 20270115T080000Z\n2001:db8::1 until 20270115T080100Z\n"
    );
    assert_eq!(
        stub.seen(),
        [format!("GET /auth/v1/blacklist {OPERATOR}")],
        "the operator token, on B-4's route and no other"
    );
}

/// AC-2, and the IPv6 form.
#[test]
fn unblock_deletes_that_block_with_the_operator_token() {
    let (stub, volume) = (Stub::start(), volume(true));
    for ip in ["203.0.113.7", "2001:DB8:0::1"] {
        let run = against(&stub, &volume, &["idp", "unblock", ip]);
        assert_eq!(run.code, 0, "{}", run.stderr);
    }
    assert_eq!(
        stub.seen(),
        [
            format!("DELETE /auth/v1/blacklist/203.0.113.7 {OPERATOR}"),
            format!("DELETE /auth/v1/blacklist/2001:db8::1 {OPERATOR}"),
        ]
    );
}

/// AC-4, and a user id that would name another route.
#[test]
fn a_value_that_is_not_an_address_or_an_id_reaches_no_request() {
    let (stub, volume) = (Stub::start(), volume(true));
    for args in [
        &["idp", "unblock", "not-an-ip"][..],
        &["idp", "unblock", "203.0.113.0/24"],
        &["idp", "unblock"],
        &["idp", "delete-user", "u1/../u2", "--yes"],
        &["idp", "delete-user", "--yes"],
        &["idp", "delete-user"],
        &["idp", "delete-user", "u1", "--force"],
    ] {
        let run = against(&stub, &volume, args);
        assert_eq!(run.code, 1, "{args:?}: {}", run.stderr);
    }
    assert!(stub.seen().is_empty(), "{:?}", stub.seen());
}

/// AC-3.
#[test]
fn delete_user_shows_the_user_and_deletes_only_with_yes() {
    let (stub, volume) = (Stub::start(), volume(true));
    let read = format!("GET /auth/v1/users/u1 {OPERATOR}");
    let run = against(&stub, &volume, &["idp", "delete-user", "u1"]);
    assert_ne!(run.code, 0);
    assert!(
        run.stdout.contains("u1 temp@localhost") && run.stderr.contains("--yes"),
        "{}{}",
        run.stdout,
        run.stderr
    );
    assert_eq!(stub.seen(), std::slice::from_ref(&read));

    let run = against(&stub, &volume, &["idp", "delete-user", "u1", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("u1 temp@localhost"), "{}", run.stdout);
    assert_eq!(
        stub.seen()[1..],
        [read, format!("DELETE /auth/v1/users/u1 {OPERATOR}")]
    );
}

/// B-4: rauthy's refusal is its status and body; an absent token is named.
#[test]
fn a_refusal_and_an_absent_token_are_said() {
    let stub = Stub::start();
    let run = against(
        &stub,
        &volume(true),
        &["idp", "delete-user", "gone", "--yes"],
    );
    assert_ne!(run.code, 0);
    assert!(
        run.stderr.contains("404") && run.stderr.contains("no rows returned"),
        "{}",
        run.stderr
    );
    assert_eq!(stub.seen().len(), 1, "nothing is deleted after a refusal");

    for args in [
        &["idp", "blocks"][..],
        &["idp", "unblock", "203.0.113.7"],
        &["idp", "delete-user", "u1", "--yes"],
    ] {
        let run = against(&stub, &volume(false), args);
        assert_ne!(run.code, 0);
        assert!(run.stderr.contains("operator_token"), "{}", run.stderr);
    }
    assert_eq!(stub.seen().len(), 1, "no token, no request");
}

/// AC-6: a cell under `supervise` provisions the key; an address the backup
/// admin's session blocks is listed and lifted, and a temporary user is
/// removed, each by its verb. The app key is refused both deletions.
#[test]
fn ac6_the_verbs_work_against_the_pinned_rauthy() {
    let Some(rauthy) = stop_fixture::test_rauthy() else {
        eprintln!("skipped: set RAHI_TEST_RAUTHY to run spec 058 AC-6");
        return;
    };
    let node = Node::with_rauthy(&rauthy);
    let mut cell = node.spawn("supervise");
    node.wait_ready(&mut cell, Duration::from_secs(180));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let outcome = runtime.block_on(prove(&node));
    cell.sigterm();
    let _ = cell.wait(Duration::from_secs(60));
    if let Err(message) = outcome {
        panic!("{message}\n{}", cell.logs());
    }
}

async fn prove(node: &Node) -> Result<(), String> {
    const BLOCKED: &str = "203.0.113.7";
    let keys = KeySet::at(node.data_dir.join("keys"));
    let text = |err: rahi_types::Error| err.to_string();
    let env: Vec<(&str, &str)> = node
        .env
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let verb = |args: &[&str]| -> Result<String, String> {
        let run = rahi(args, &env);
        if run.code == 0 {
            return Ok(run.stdout);
        }
        Err(format!("{args:?} exited {}: {}", run.code, run.stderr))
    };

    let base = format!("http://{}", node.var("RAHI_RAUTHY_ADDR"));
    let passkey = keys
        .backup_passkey()
        .map_err(text)?
        .ok_or("no backup passkey")?;
    let mut admin = AdminSession::new(&base).map_err(text)?;
    admin.login(&passkey).await.map_err(text)?;
    let exp = rahi_ops::unix_now() + 3600;
    let (status, body) = admin
        .call(
            Method::POST,
            "/auth/v1/blacklist",
            Some(&json!({ "ip": BLOCKED, "exp": exp })),
        )
        .await
        .map_err(text)?;
    if !status.is_success() {
        return Err(format!("blocking {BLOCKED} answered {status}: {body}"));
    }
    let (status, body) = admin
        .call(
            Method::POST,
            "/auth/v1/users",
            Some(&json!({
                "email": "temporary@localhost", "given_name": "Temporary", "family_name": "User",
                "language": "en", "roles": [], "groups": null, "user_expires": null,
            })),
        )
        .await
        .map_err(text)?;
    let user: Value = serde_json::from_str(&body).map_err(|e| format!("{status} {e}: {body}"))?;
    let id = user["id"].as_str().ok_or("a user without an id")?;

    // Least privilege, as rauthy enforces it: the app key does neither.
    let http = rahi_idp::back_channel::builder()
        .map_err(text)?
        .build()
        .map_err(|e| e.to_string())?;
    let app_key = format!("API-Key {}", keys.admin_token().map_err(text)?);
    for path in [format!("blacklist/{BLOCKED}"), format!("users/{id}")] {
        let refused = http
            .delete(format!("{base}/auth/v1/{path}"))
            .header("authorization", &app_key)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .status();
        if refused != StatusCode::FORBIDDEN && refused != StatusCode::UNAUTHORIZED {
            return Err(format!("the app key's DELETE {path} answered {refused}"));
        }
    }

    let listed = verb(&["idp", "blocks"])?;
    if !listed.contains(&format!("{BLOCKED} until ")) {
        return Err(format!("{BLOCKED} is not listed: {listed}"));
    }
    verb(&["idp", "unblock", BLOCKED])?;
    let listed = verb(&["idp", "blocks"])?;
    if listed.contains(BLOCKED) {
        return Err(format!("{BLOCKED} is still listed: {listed}"));
    }

    let kept = verb(&["idp", "delete-user", id]);
    if !kept.as_ref().is_err_and(|said| said.contains("--yes")) {
        return Err(format!("delete-user without --yes: {kept:?}"));
    }
    let shown = verb(&["idp", "delete-user", id, "--yes"])?;
    if !shown.contains("temporary@localhost") {
        return Err(format!("the user was not shown: {shown}"));
    }
    let (status, _) = admin
        .call(Method::GET, &format!("/auth/v1/users/{id}"), None)
        .await
        .map_err(text)?;
    if status != StatusCode::NOT_FOUND {
        return Err(format!("the deleted user answers {status}"));
    }
    Ok(())
}
