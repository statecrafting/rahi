//! Where a completed sign-in lands, end to end against the in-process OIDC
//! stub (spec 057 AC-1 to AC-5, FR-004).
//!
//! Every redirect under test comes from the real `session_router`, driven
//! through a real code exchange and a real signed id token, so the
//! `Location` asserted is the one a browser would follow.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

mod oidc;

use axum::Router;
use axum::http::StatusCode;
use oidc::{Answer, Cell, T0, get_with, query_param, send};
use rahi_idp::login::RETURN_TO_MAX_BYTES;
use rahi_idp::{SESSION_PREFIX, SessionKey, Sessions, seal, session_router};
use rahi_types::Error;

/// The login cookie's name over plain `http`, which is the fixture origin.
const LOGIN_COOKIE: &str = "login";

/// The session routes over `sessions`, as `serve` mounts them.
fn router(sessions: Sessions) -> Router {
    Router::new().nest(SESSION_PREFIX, session_router(sessions))
}

/// `value` as one form-urlencoded query value.
fn encoded(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

/// Start a login at `start`, then finish it at the callback with whatever
/// login cookie the start set, and return both answers.
async fn sign_in(app: &Router, cell: &Cell, start: &str) -> (Answer, Answer) {
    let started = send(app, get_with(start, &[])).await;
    assert_eq!(started.status, StatusCode::SEE_OTHER, "{}", started.body);
    let authorize = started.location().to_owned();
    let state = query_param(&authorize, "state").expect("the redirect carries state");
    let nonce = query_param(&authorize, "nonce").expect("the redirect carries a nonce");
    let login = started
        .cookie(LOGIN_COOKIE)
        .expect("the login cookie is set");
    let finished = finish(app, cell, &state, &nonce, &login, "").await;
    (started, finished)
}

/// The callback leg, with `extra` appended to its query.
async fn finish(
    app: &Router,
    cell: &Cell,
    state: &str,
    nonce: &str,
    login: &str,
    extra: &str,
) -> Answer {
    let code = {
        let mut stub = cell.stub.lock().expect("the stub is not poisoned");
        stub.nonce = Some(nonce.to_owned());
        stub.code.clone()
    };
    let finished = send(
        app,
        get_with(
            &format!("/session/callback?code={code}&state={state}{extra}"),
            &[format!("{LOGIN_COOKIE}={login}")],
        ),
    )
    .await;
    assert_eq!(finished.status, StatusCode::SEE_OTHER, "{}", finished.body);
    assert!(
        finished.cookie("session").is_some(),
        "the sign-in completed: {:?}",
        finished.set_cookies()
    );
    finished
}

/// AC-1: with a landing of `/app/`, a plain sign-in lands there.
#[tokio::test]
async fn a_plain_sign_in_lands_on_the_declared_landing() {
    let cell = oidc::boot().await;
    let sessions = cell
        .sessions
        .clone()
        .with_landing("/app/")
        .expect("a same-origin landing");
    let app = router(sessions);

    let (_, finished) = sign_in(&app, &cell, "/session/login").await;
    assert_eq!(
        finished.location(),
        format!("{}/app/", cell.sessions.origin())
    );
    cell.shutdown().await;
}

/// AC-2: a sign-in started with a return-to lands on it, byte for byte.
#[tokio::test]
async fn a_sign_in_with_a_return_to_lands_on_it() {
    let cell = oidc::boot().await;
    let app = router(
        cell.sessions
            .clone()
            .with_landing("/app/")
            .expect("a landing"),
    );
    let origin = cell.sessions.origin().to_owned();

    let (_, finished) = sign_in(&app, &cell, "/session/login?return_to=/app/notes?id=7").await;
    assert_eq!(finished.location(), format!("{origin}/app/notes?id=7"));

    // FR-001's escaped value: decoded once to judge, answered still escaped.
    let start = format!("/session/login?return_to={}", encoded("/app/%250D%250A"));
    let (_, finished) = sign_in(&app, &cell, &start).await;
    assert_eq!(finished.location(), format!("{origin}/app/%250D%250A"));
    cell.shutdown().await;
}

/// AC-3: every refused value of FR-001 completes the sign-in and lands on
/// the landing; no answer of either leg points off the origin.
#[tokio::test]
async fn a_refused_return_to_lands_on_the_landing_and_never_off_the_origin() {
    let cell = oidc::boot().await;
    let app = router(
        cell.sessions
            .clone()
            .with_landing("/app/")
            .expect("a landing"),
    );
    let origin = cell.sessions.origin().to_owned();
    let landing = format!("{origin}/app/");

    let long = format!("/{}", "a".repeat(RETURN_TO_MAX_BYTES));
    let refused = [
        "//evil.example",
        "/\\evil.example",
        "/%2F%2Fevil.example",
        "/%5Cevil.example",
        "https://evil.example/",
        "evil",
        "",
        "/app notes",
        "/app\u{7}",
        "/app%0D%0A",
        "/app%0d%0aSet-Cookie:x=1",
        "/app%00",
        "/app%09",
        "/app%zz",
        "/app%4",
        "/session",
        "/session?x=1",
        "/session/login",
        "/auth",
        "/auth/v1/",
        "/%73ession/login",
        "/./session/login",
        "/app/../auth",
        long.as_str(),
    ];
    for value in refused {
        let start = format!("/session/login?return_to={}", encoded(value));
        let (started, finished) = sign_in(&app, &cell, &start).await;
        assert!(
            started.location().starts_with(&format!("{origin}/")),
            "{value:?}: the login start stays on the origin: {}",
            started.location()
        );
        assert_eq!(finished.location(), landing, "{value:?}");
    }

    // The callback never reads a target from its own query (B-5).
    let started = send(&app, get_with("/session/login", &[])).await;
    let authorize = started.location().to_owned();
    let finished = finish(
        &app,
        &cell,
        &query_param(&authorize, "state").expect("state"),
        &query_param(&authorize, "nonce").expect("nonce"),
        &started.cookie(LOGIN_COOKIE).expect("the login cookie"),
        "&return_to=%2F%2Fevil.example",
    )
    .await;
    assert_eq!(finished.location(), landing);
    cell.shutdown().await;
}

/// AC-4: a landing that is not a same-origin path is a configuration error.
#[tokio::test]
async fn a_landing_off_the_origin_is_refused_at_boot() {
    let cell = oidc::boot().await;
    for landing in ["//evil.example", "/session/x"] {
        match cell.sessions.clone().with_landing(landing) {
            Err(Error::Config(message)) => {
                assert!(
                    message.contains(landing),
                    "the refusal names the value: {message}"
                );
            }
            other => panic!("{landing:?} must be refused with Error::Config: {other:?}"),
        }
    }
    cell.shutdown().await;
}

/// AC-5: with no declared landing a sign-in lands on `/`, and a login cookie
/// sealed before spec 057, with no return-to field, still completes (B-6).
#[tokio::test]
async fn the_default_lands_on_the_root_and_an_old_login_cookie_completes() {
    let cell = oidc::boot().await;
    let app = router(cell.sessions.clone());
    let root = format!("{}/", cell.sessions.origin());

    let (_, finished) = sign_in(&app, &cell, "/session/login").await;
    assert_eq!(finished.location(), root);

    // The shape every login cookie had before this spec, sealed under the
    // fixture's session key: no `return_to` field at all.
    let old = serde_json::json!({
        "state": "a-state-sealed-before-057",
        "nonce": "a-nonce-sealed-before-057",
        "verifier": "a-verifier-sealed-before-057",
        "issued": T0,
    });
    let key = SessionKey::from_bytes(&[13u8; 32]).expect("the fixture's key");
    let sealed = seal(&old, &key).expect("it seals");
    let finished = finish(
        &app,
        &cell,
        "a-state-sealed-before-057",
        "a-nonce-sealed-before-057",
        &sealed,
        "",
    )
    .await;
    assert_eq!(finished.location(), root);
    cell.shutdown().await;
}
