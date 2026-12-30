//! Liveness and readiness against a real cell (spec 020 FR-001, B-6).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

mod common;

use axum::http::StatusCode;
use rahi_edge::probes::{CellReadiness, CellReadinessChecks};
use rahi_edge::{Edge, HEALTHZ_PATH, READYZ_PATH, STARTUPZ_PATH};
use rahi_types::Error;

use common::{boot, get, send};

/// The two probes answer different questions: readiness touches the store and
/// the chain, liveness touches nothing, and stopping the node moves only one
/// of the two answers.
#[tokio::test]
async fn liveness_survives_the_store_that_readiness_reports() {
    let cell = boot("https://cell.example.com").await;
    let router = Edge::builder(cell.state.clone()).build();

    let ready = send(&router, get(READYZ_PATH)).await;
    assert_eq!(ready.status, StatusCode::OK, "{}", ready.body);
    assert_eq!(ready.json()["status"], "ready");
    assert_eq!(ready.json()["store"], "up");
    assert_eq!(ready.json()["ledger"], "verified");

    let alive = send(&router, get(HEALTHZ_PATH)).await;
    assert_eq!(alive.status, StatusCode::OK, "{}", alive.body);
    assert_eq!(alive.json()["status"], "alive");

    cell.stop().await;

    let alive = send(&router, get(HEALTHZ_PATH)).await;
    assert_eq!(
        alive.status,
        StatusCode::OK,
        "liveness touches no dependency: {}",
        alive.body
    );

    let ready = send(&router, get(READYZ_PATH)).await;
    assert_eq!(
        ready.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        ready.body
    );
    let body = ready.json();
    assert_eq!(body["status"], "not_ready");
    let component = body["component"].as_str().expect("a named component");
    assert_eq!(
        component, "store",
        "the stopped dependency is the one named: {}",
        ready.body
    );
    assert!(
        !body["message"].as_str().unwrap_or_default().is_empty(),
        "the answer says why: {}",
        ready.body
    );
}

/// The probes are mounted outside the CSRF and rate-limit layers (B-2): they
/// answer without a token and are not counted against a client's window.
#[tokio::test]
async fn the_probes_are_outside_the_guarded_layers() {
    let cell = boot("https://cell.example.com").await;
    let router = Edge::builder(cell.state.clone())
        .rate_limits(rahi_edge::RateLimits::new().default_limit(1))
        .build();

    for _ in 0..8 {
        let answer = send(&router, get(HEALTHZ_PATH)).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert!(
            answer.header("set-cookie").is_none(),
            "a probe is not issued a CSRF token"
        );
    }
    cell.stop().await;
}

/// Spec 073 B-2, B-3, B-6, B-7: a cell's failing check is named in a 200 that
/// keeps its message out, is not asked by the other probes, and never stands
/// in for a chassis failure (AC-1, AC-2).
#[tokio::test]
async fn a_cells_failing_check_degrades_and_never_masks_the_store() {
    let cell = boot("https://cell.example.com").await;
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    let checks = CellReadinessChecks::new(
        vec![
            CellReadiness::new("schema", || async { Ok(()) }),
            CellReadiness::new("dead_letters", move || {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { Err(Error::Upstream("41 letters in queue-seven".to_owned())) }
            }),
        ],
        &prometheus::Registry::new(),
    )
    .expect("the declaration is well formed");
    let router = Edge::builder(cell.state.clone().with_extension(checks)).build();
    let times = || asked.load(std::sync::atomic::Ordering::SeqCst);

    for path in [HEALTHZ_PATH, STARTUPZ_PATH] {
        let answer = send(&router, get(path)).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert!(!answer.body.contains("degraded"), "{}", answer.body);
    }
    assert_eq!(times(), 0, "only readiness asks the cell");

    let ready = send(&router, get(READYZ_PATH)).await;
    assert_eq!(ready.status, StatusCode::OK, "{}", ready.body);
    assert_eq!(ready.json()["status"], "ready");
    assert_eq!(
        ready.json()["degraded"],
        serde_json::json!(["dead_letters"])
    );
    assert!(!ready.body.contains("queue-seven"), "{}", ready.body);
    assert_eq!(times(), 1);

    cell.stop().await;
    let ready = send(&router, get(READYZ_PATH)).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json()["component"], "store", "{}", ready.body);
    assert!(!ready.body.contains("dead_letters"), "{}", ready.body);
    assert_eq!(times(), 1, "the chassis failed first");
}
