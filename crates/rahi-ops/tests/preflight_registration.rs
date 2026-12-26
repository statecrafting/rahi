//! `preflight` on the registration setting, through the verb's own entry
//! point and against a rauthy that answers over a socket (spec 052 FR-002,
//! AC-2).
//!
//! The stub is rauthy as preflight sees it: the health route, the version
//! route, and the discovery document, which names a registration endpoint
//! exactly when dynamic registration is enabled. Each case is a volume, a
//! setting, and a rauthy in some state; the check under test is
//! `registration` and the verb fails whenever it does.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::net::SocketAddr;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use rahi_ops::preflight::{self, Verdict};

/// The public origin of every case.
const ORIGIN: &str = "http://localhost:8080";

/// A rauthy reporting `version`, serving registration or not.
async fn rauthy(version: &'static str, serving: bool) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let discovery = if serving {
        serde_json::json!({
            "issuer": format!("{ORIGIN}/auth/v1/"),
            "registration_endpoint": format!("{ORIGIN}/auth/v1/clients_dyn"),
        })
    } else {
        serde_json::json!({ "issuer": format!("{ORIGIN}/auth/v1/") })
    };
    let app = Router::new()
        .route("/auth/v1/health", get(|| async { StatusCode::OK }))
        .route(
            "/auth/v1/version",
            get(move || async move {
                axum::Json(serde_json::json!({ "current": version, "update_available": false }))
            }),
        )
        .route(
            "/auth/v1/.well-known/openid-configuration",
            get(move || async move { axum::Json(discovery) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, handle)
}

/// Run preflight on a fresh volume with `registration` (unset when `None`)
/// against a rauthy at `rauthy`, and return the report.
async fn run(registration: Option<&str>, rauthy: SocketAddr) -> preflight::Report {
    run_with_keys(registration, rauthy, true, &[]).await
}

/// [`run`], on a volume whose key set was written or not, with `extra`
/// added to the environment.
async fn run_with_keys(
    registration: Option<&str>,
    rauthy: SocketAddr,
    keys: bool,
    extra: &[(&'static str, &'static str)],
) -> preflight::Report {
    let dir = tempfile::tempdir().unwrap();
    // The volume, marked as this release creates it (spec 053 B-10).
    let _ = common::config(dir.path(), rauthy);
    if keys {
        common::write_keys(&dir.path().join("keys"));
    }
    let data = dir.path().display().to_string();
    let api = common::free_addr().to_string();
    let raft = common::free_addr().to_string();
    let rauthy = rauthy.to_string();
    let mut env = BTreeMap::from([
        ("RAHI_PUBLIC_URL", ORIGIN),
        ("RAHI_DATA_DIR", data.as_str()),
        ("RAHI_HIQLITE_API_ADDR", api.as_str()),
        ("RAHI_HIQLITE_RAFT_ADDR", raft.as_str()),
        ("RAHI_RAUTHY_ADDR", rauthy.as_str()),
    ]);
    if let Some(registration) = registration {
        env.insert("RAHI_IDP_REGISTRATION", registration);
    }
    env.extend(extra.iter().copied());
    preflight::run(&env, common::MANIFEST).await
}

fn registration(report: &preflight::Report) -> &Verdict {
    &report
        .check("registration")
        .expect("the check is reported by name")
        .verdict
}

fn assert_fails(report: &preflight::Report, saying: &str) {
    match registration(report) {
        Verdict::Fail(why) => assert!(why.contains(saying), "{why}"),
        other => panic!("registration should fail saying {saying:?}: {other:?}\n{report}"),
    }
    assert!(!report.passed(), "the verb fails with the check:\n{report}");
    assert!(
        report.to_string().contains("FAIL registration:"),
        "{report}"
    );
}

/// FR-002, first clause: the default advertises registration, and the
/// rauthy that answers was started without it.
#[tokio::test]
async fn advertised_registration_rauthy_does_not_serve_fails_preflight() {
    let (addr, _stub) = rauthy("0.38.4", false).await;
    for setting in [None, Some("token"), Some("open")] {
        let report = run(setting, addr).await;
        assert_fails(&report, "is not serving it");
    }
}

/// FR-002, second clause: registration enabled on a rauthy older than the
/// allow-list.
#[tokio::test]
async fn registration_on_a_rauthy_without_allowed_resources_fails_preflight() {
    let (addr, _stub) = rauthy("0.36.2", true).await;
    let report = run(Some("open"), addr).await;
    assert_fails(&report, "has no dynamic_clients.allowed_resources");
}

/// 052 D-19: registration enabled on a rauthy with the allow-list and
/// without a dynamic client's default token algorithm, answering or pinned.
#[tokio::test]
async fn registration_on_a_rauthy_without_the_default_token_alg_fails_preflight() {
    let (old, _old_stub) = rauthy("0.38.2", true).await;
    let report = run(Some("open"), old).await;
    assert_fails(
        &report,
        "rauthy 0.38.2 has no dynamic_clients.default_token_alg",
    );

    let (current, _current_stub) = rauthy("0.38.4", true).await;
    let report = run_with_keys(
        Some("token"),
        current,
        true,
        &[(
            "RAHI_RAUTHY_IMAGE",
            "ghcr.io/sebadob/rauthy:0.38.2@sha256:00",
        )],
    )
    .await;
    assert_fails(&report, "has no dynamic_clients.default_token_alg");
}

#[tokio::test]
async fn registration_served_as_advertised_by_a_current_rauthy_passes() {
    let (addr, _stub) = rauthy("0.38.4", true).await;
    for setting in [None, Some("open")] {
        let report = run(setting, addr).await;
        match registration(&report) {
            Verdict::Pass(said) => {
                assert!(said.contains("rauthy 0.38.4"), "{said}");
                assert!(said.contains(ORIGIN), "{said}");
            }
            other => panic!("registration should pass: {other:?}\n{report}"),
        }
    }
}

#[tokio::test]
async fn off_passes_only_while_rauthy_serves_no_registration() {
    let (quiet, _quiet_stub) = rauthy("0.38.4", false).await;
    let report = run(Some("off"), quiet).await;
    assert!(
        matches!(registration(&report), Verdict::Pass(_)),
        "{report}"
    );

    let (serving, _serving_stub) = rauthy("0.38.4", true).await;
    let report = run(Some("off"), serving).await;
    assert_fails(&report, "still serves dynamic registration");
}

/// A setting nobody defined is a failure of this check, with or without
/// rauthy: it is not read as the default.
#[tokio::test]
async fn a_misspelled_setting_fails_preflight() {
    let (addr, _stub) = rauthy("0.38.4", true).await;
    let report = run(Some("opne"), addr).await;
    assert_fails(
        &report,
        "RAHI_IDP_REGISTRATION must be one of off, token, open",
    );
}

/// Without a key set the `keys` check has already failed and the token
/// cannot be derived, so the rest of this check is skipped rather than
/// reported twice; a setting nobody defined still fails.
#[tokio::test]
async fn a_volume_without_keys_skips_all_but_the_setting() {
    let (addr, _stub) = rauthy("0.38.4", true).await;
    let report = run_with_keys(Some("token"), addr, false, &[]).await;
    assert!(
        matches!(registration(&report), Verdict::Skipped(why) if why.contains("key set")),
        "{report}"
    );
    let report = run_with_keys(Some("opne"), addr, false, &[]).await;
    assert_fails(
        &report,
        "RAHI_IDP_REGISTRATION must be one of off, token, open",
    );
}

/// A cell that mounts no identity publishes no resource metadata, so there
/// is nothing to advertise and nothing to hold rauthy to.
#[tokio::test]
async fn a_cell_without_identity_passes_whatever_rauthy_says() {
    let (addr, _stub) = rauthy("0.36.2", false).await;
    let report = run_with_keys(Some("token"), addr, true, &[("RAHI_RAUTHY_MODE", "none")]).await;
    assert!(
        matches!(registration(&report), Verdict::Pass(said) if said.contains("no identity")),
        "{report}"
    );
}

/// FR-002, second clause, read from the pinned version: the image the
/// packaged build declares is held to the allow-list release even while a
/// newer rauthy answers. The first run pins a 0.36 image and fails; the
/// second pins the current release over the same answering rauthy and is
/// the control that passes, so the failure is the pin's and nothing else.
#[tokio::test]
async fn registration_on_a_pinned_rauthy_without_allowed_resources_fails_preflight() {
    let (addr, _stub) = rauthy("0.38.4", true).await;
    let report = run_with_keys(
        Some("open"),
        addr,
        true,
        &[(
            "RAHI_RAUTHY_IMAGE",
            "ghcr.io/bartekus/rauthy-patched:0.36.2-patched.3@sha256:00",
        )],
    )
    .await;
    assert_fails(&report, "pinned rauthy image");

    // The control: the same answering rauthy under a current pin passes.
    let report = run_with_keys(
        Some("open"),
        addr,
        true,
        &[(
            "RAHI_RAUTHY_IMAGE",
            "ghcr.io/sebadob/rauthy:0.38.4@sha256:00",
        )],
    )
    .await;
    assert!(
        matches!(registration(&report), Verdict::Pass(_)),
        "{report}"
    );
}

/// Spec 062 AC-3, through the verb: an open registration with a sub-hour
/// interval on an https origin warns, naming the interval, beside a check that
/// otherwise passed. The unset interval is the control that plainly passes.
#[tokio::test]
async fn a_sub_hour_open_registration_interval_warns_beside_a_passing_check() {
    let origin = "https://cell.example.com";
    let (addr, _stub) = rauthy("0.38.4", true).await;

    let report = run_with_keys(
        Some("open"),
        addr,
        true,
        &[
            ("RAHI_PUBLIC_URL", origin),
            ("RAHI_IDP_REGISTRATION_INTERVAL", "10m"),
        ],
    )
    .await;
    match registration(&report) {
        Verdict::Warn(said) => {
            assert!(said.contains("10m"), "{said}");
            assert!(said.contains(origin), "{said}");
            // The passing check's own detail is still there.
            assert!(said.contains("rauthy 0.38.4"), "{said}");
        }
        other => panic!("registration should warn: {other:?}\n{report}"),
    }
    assert!(
        !report.to_string().contains("FAIL registration:"),
        "{report}"
    );

    let report = run_with_keys(Some("open"), addr, true, &[("RAHI_PUBLIC_URL", origin)]).await;
    assert!(
        matches!(registration(&report), Verdict::Pass(_)),
        "{report}"
    );
}
