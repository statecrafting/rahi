//! Spec 055 AC-2, against the pinned rauthy: a software authenticator
//! registers a passkey through the cell's origin, and the cell's in-process
//! read returns its credential id and a COSE key that verifies an assertion
//! the authenticator signs; another user's sub does not return it; once the
//! passkey is deleted in rauthy, the read no longer returns it.
//!
//! The cell is a fixture composed by `supervise` exactly as a product's is.
//! Its one route hands the read's answer back so the test can see it: that
//! route is this fixture's, as a product's own route would be, and no
//! chassis route answers the read (B-5).
//!
//! Gated on `RAHI_TEST_RAUTHY`; with `RAHI_REQUIRE_RAUTHY=1` (the live
//! workflow) a missing rauthy fails instead of skipping (spec 037 B-4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use base64::Engine as _;
use rahi_cli::Cell;
use rahi_edge::{AppState, Route, RouteClass};
use rahi_idp::PasskeyCredentials;
use rahi_ops::KeySet;
use rahi_ops::rauthy_session::{AdminSession, Passkey};
use rahi_store::Migration;
use ring::digest::{SHA256, digest};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde_json::{Value, json};
use stop_fixture::{FIXTURE_VERB, Node, Running, http_get};

const READ_PATH: &str = "/api/passkeys/{sub}";
const PASSKEY_NAME: &str = "laptop";
const PASSWORD: &str = "Passkey-proof-55-aA1!";

const MANIFEST: &str = r#"# The passkey cell: identity, and one route that reports the read.

schema_version = "1.0.0"

[app]
name = "passkey-cell"
org = "rahi-tests"

[resources]
tables = ["items"]

[[capabilities]]
id = "items-read"
kind = "db.read"
resource = "items"

[services.items]
capabilities = ["items-read"]

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "passkey-cell-operator"

[contract]
version = "1.0.0"
"#;

struct PasskeyCell;

impl Cell for PasskeyCell {
    fn manifest() -> &'static str {
        MANIFEST
    }

    fn migrations() -> &'static [Migration] {
        &[]
    }

    fn routes(state: AppState) -> Router {
        Router::new()
            .route(READ_PATH, get(read))
            .with_state(state.extension::<PasskeyCredentials>())
    }

    fn exposed() -> Vec<Route> {
        vec![Route::new("/api/passkeys", RouteClass::Public)]
    }
}

async fn read(State(read): State<Option<PasskeyCredentials>>, Path(sub): Path<String>) -> Response {
    let Some(read) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "no passkey read composed").into_response();
    };
    match read.for_sub(&sub).await {
        Ok(credentials) => axum::Json(
            credentials
                .iter()
                .map(|c| {
                    json!({
                        "name": c.name,
                        "alg": c.alg,
                        "registered": c.registered,
                        "credential_id": b64u(&c.credential_id),
                        "cose_key": b64u(&c.cose_key),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => (StatusCode::BAD_GATEWAY, err.to_string()).into_response(),
    }
}

#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    let code = rahi_cli::run_with::<PasskeyCell>(&args, &rahi_cli::process_env());
    std::process::exit(code);
}

fn b64u(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn b64u_decode(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text.trim_end_matches('='))
        .unwrap()
}

/// The cell's public origin and the address the test dials it on.
struct Origin {
    public: String,
    dial: String,
    listen: String,
}

#[test]
fn ac2_a_passkey_registered_through_the_cell_is_read_and_verifies() {
    let Some(rauthy) = stop_fixture::test_rauthy() else {
        eprintln!("skipped: set RAHI_TEST_RAUTHY to run spec 055 AC-2");
        return;
    };
    let node = Node::with_rauthy(&rauthy);
    let mut cell = node.spawn("supervise");
    node.wait_ready(&mut cell, Duration::from_secs(180));
    let origin = Origin {
        public: node.var("RAHI_PUBLIC_URL"),
        dial: format!("http://{}", node.listen),
        listen: node.listen.clone(),
    };
    let keys = KeySet::at(node.data_dir.join("keys"));
    let api_key = keys.admin_token().unwrap();
    let backup_admin = keys
        .backup_passkey()
        .unwrap()
        .expect("first-boot mints the backup admin's passkey");

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let outcome = runtime.block_on(prove(&origin, &api_key, &backup_admin));
    stop(&mut cell);
    if let Err(message) = outcome {
        panic!("{message}\n{}", cell.logs());
    }
}

fn stop(cell: &mut Running) {
    cell.sigterm();
    let _ = cell.wait(Duration::from_secs(60));
}

async fn prove(origin: &Origin, api_key: &str, backup_admin: &Passkey) -> Result<(), String> {
    // The back channel's client: no client crate of the test's own, and
    // it follows no redirect.
    let http = rahi_idp::back_channel::builder()
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    let admin = |method: &str, path: &str| {
        let url = format!("{}{path}", origin.dial);
        let builder = match method {
            "POST" => http.post(url),
            "PUT" => http.put(url),
            _ => http.get(url),
        };
        builder.header("authorization", format!("API-Key {api_key}"))
    };

    // Two ordinary password users, created through the cell's origin.
    let mut subs = Vec::new();
    for email in ["passkey-a@localhost", "passkey-b@localhost"] {
        let created = admin("POST", "/auth/v1/users")
            .json(&json!({
                "email": email, "given_name": "Passkey", "family_name": "Proof",
                "language": "en", "roles": [], "groups": null, "user_expires": null,
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = created.status().as_u16();
        let body: Value = created.json().await.map_err(|e| e.to_string())?;
        if status != 200 && status != 201 {
            return Err(format!("creating {email} answered {status}: {body}"));
        }
        let id = body["id"]
            .as_str()
            .ok_or("a user without an id")?
            .to_owned();
        let set = admin("PUT", &format!("/auth/v1/users/{id}"))
            .json(&json!({
                "email": email, "given_name": "Passkey", "family_name": "Proof",
                "language": "en", "password": PASSWORD, "roles": [], "groups": null,
                "enabled": true, "email_verified": true, "user_expires": null,
                "user_values": null,
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !set.status().is_success() {
            return Err(format!(
                "setting {email}'s password answered {}",
                set.status()
            ));
        }
        subs.push(id);
    }
    let (sub_a, sub_b) = (subs[0].clone(), subs[1].clone());

    // User A registers a software authenticator through the cell's origin,
    // as a browser on the account page does.
    let config = rahi_types::Config::from_env(&std::collections::BTreeMap::from([(
        "RAHI_PUBLIC_URL",
        origin.public.as_str(),
    )]))
    .map_err(|e| e.to_string())?;
    let passkey =
        Passkey::generate_for(&config, "passkey-a@localhost").map_err(|e| e.to_string())?;
    let mut session = AdminSession::new(&origin.dial).map_err(|e| e.to_string())?;
    session
        .login_password(passkey.email(), PASSWORD)
        .await
        .map_err(|e| e.to_string())?;
    let mod_token = mfa_token(&mut session, &sub_a).await?;
    let (status, body) = session
        .call(
            reqwest_method("POST"),
            &format!("/auth/v1/users/{sub_a}/webauthn/register/start"),
            Some(&json!({ "passkey_name": PASSKEY_NAME, "mfa_mod_token_id": mod_token })),
        )
        .await
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("register/start answered {status}: {body}"));
    }
    let challenge: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let challenge = challenge
        .pointer("/publicKey/challenge")
        .and_then(Value::as_str)
        .ok_or("no registration challenge")?;
    let registration = passkey.registration(challenge);
    let (status, body) = session
        .call(
            reqwest_method("POST"),
            &format!("/auth/v1/users/{sub_a}/webauthn/register/finish"),
            Some(&json!({
                "passkey_name": PASSKEY_NAME,
                "mfa_mod_token_id": mod_token,
                "data": registration,
            })),
        )
        .await
        .map_err(|e| e.to_string())?;
    if status.as_u16() != 201 {
        return Err(format!("register/finish answered {status}: {body}"));
    }

    // The read returns its id and a COSE key that verifies an assertion.
    let read = read_back(origin, &sub_a).await?;
    if read.len() != 1 {
        return Err(format!("expected one credential for A, read {read:?}"));
    }
    let credential = &read[0];
    let raw_id = b64u_decode(registration["rawId"].as_str().unwrap());
    if b64u_decode(credential["credential_id"].as_str().unwrap()) != raw_id {
        return Err("the read's credential id is not the authenticator's".to_owned());
    }
    if credential["alg"] != json!(-7) || credential["name"] != json!(PASSKEY_NAME) {
        return Err(format!("unexpected credential {credential}"));
    }
    let cose = b64u_decode(credential["cose_key"].as_str().unwrap());
    let assertion = passkey
        .assertion("c3BlYy0wNTUtYWN0LWNoYWxsZW5nZQ")
        .map_err(|e| e.to_string())?;
    let auth_data = b64u_decode(assertion["response"]["authenticatorData"].as_str().unwrap());
    let client_data = b64u_decode(assertion["response"]["clientDataJSON"].as_str().unwrap());
    let signature = b64u_decode(assertion["response"]["signature"].as_str().unwrap());
    let mut signed = auth_data;
    signed.extend_from_slice(digest(&SHA256, &client_data).as_ref());
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, es256_point(&cose)?)
        .verify(&signed, &signature)
        .map_err(|_| "the read's COSE key does not verify the authenticator's assertion")?;

    // Another user's sub does not return it.
    let other = read_back(origin, &sub_b).await?;
    if !other.is_empty() {
        return Err(format!("B's sub returned {other:?}"));
    }

    // The capture was counted.
    let (_, metrics) = http_get(&origin.listen, "/metrics").map_err(|e| e.to_string())?;
    if !metrics.contains("rahi_passkey_capture_total{outcome=\"captured\"} 1") {
        return Err("rahi_passkey_capture_total does not count the capture".to_owned());
    }
    if !metrics.contains("rahi_passkey_capture_total{outcome=\"write_failed\"} 0") {
        return Err("the capture outcomes are not all published at zero".to_owned());
    }

    // Deleted in rauthy by an administrator: never returned. A user who
    // holds a passkey needs that passkey to delete one of their own, so the
    // deletion is the admin's, made by the cell's passkey-only backup admin
    // (spec 037 B-1) signed in through the cell's origin.
    let mut operator = AdminSession::new(&origin.dial).map_err(|e| e.to_string())?;
    operator
        .login(backup_admin)
        .await
        .map_err(|e| e.to_string())?;
    let (status, body) = operator
        .call(
            reqwest_method("DELETE"),
            &format!("/auth/v1/users/{sub_a}/webauthn/delete/{PASSKEY_NAME}"),
            Some(&json!({})),
        )
        .await
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("deleting the passkey answered {status}: {body}"));
    }
    let after = read_back(origin, &sub_a).await?;
    if !after.is_empty() {
        return Err(format!("a deleted passkey is still returned: {after:?}"));
    }
    Ok(())
}

fn reqwest_method(name: &str) -> Method {
    Method::from_bytes(name.as_bytes()).unwrap()
}

async fn mfa_token(session: &mut AdminSession, sub: &str) -> Result<String, String> {
    let (status, body) = session
        .call(
            reqwest_method("POST"),
            &format!("/auth/v1/users/{sub}/mfa_token"),
            Some(&json!({ "password": PASSWORD })),
        )
        .await
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("mfa_token answered {status}: {body}"));
    }
    let doc: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    doc["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("an MFA token without an id: {body}"))
}

async fn read_back(origin: &Origin, sub: &str) -> Result<Vec<Value>, String> {
    let (status, text) =
        http_get(&origin.listen, &format!("/api/passkeys/{sub}")).map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("the read answered {status}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{e}: {text}"))
}

/// `0x04 || x || y` from an EC2 P-256 COSE_Key as the software
/// authenticator writes it: `{1: 2, 3: -7, -1: 1, -2: x, -3: y}`.
fn es256_point(cose: &[u8]) -> Result<Vec<u8>, String> {
    const HEAD: [u8; 10] = [0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
    const MID: [u8; 3] = [0x22, 0x58, 0x20];
    if cose.len() != 77 || cose[..10] != HEAD || cose[42..45] != MID {
        return Err(format!(
            "not the authenticator's ES256 COSE_Key: {}",
            b64u(cose)
        ));
    }
    let mut point = vec![0x04];
    point.extend_from_slice(&cose[10..42]);
    point.extend_from_slice(&cose[45..77]);
    Ok(point)
}
