//! Spec 073: a cell's own readiness checks through `serve`, against a real
//! process.
//!
//! As in spec 047's suite, this test binary is the fixture: a child started
//! through `stop_fixture::Node` composes [`CheckedCell`], whose checks
//! [`MODE_VAR`] chooses.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::time::{Duration, Instant};

use axum::Router;
use rahi_cli::{Cell, EmptyCell};
use rahi_edge::AppState;
use rahi_edge::probes::CellReadiness;
use rahi_store::Migration;
use rahi_types::Error;
use stop_fixture::{FIXTURE_VERB, Node, READY_BUDGET, http_get};

/// Set on a child to what [`CheckedCell`] declares.
const MODE_VAR: &str = "RAHI_TEST_READINESS";
/// One check that passes, one that fails and one that never returns.
const MODE_MIXED: &str = "mixed";
/// A check with a name the chassis reports itself.
const MODE_RESERVED: &str = "reserved";

/// What the failing check says, with a line break the log must not follow.
const DETAIL: &str = "41 letters\nin queue-seven";

struct CheckedCell;

impl Cell for CheckedCell {
    fn manifest() -> &'static str {
        EmptyCell::MANIFEST
    }

    fn migrations() -> &'static [Migration] {
        EmptyCell::migrations()
    }

    fn routes(_state: AppState) -> Router {
        Router::new()
    }

    fn readiness_checks(state: AppState) -> Vec<CellReadiness> {
        if std::env::var(MODE_VAR).as_deref() == Ok(MODE_RESERVED) {
            return vec![CellReadiness::new("ledger", || async { Ok(()) })];
        }
        let store = state.store().clone();
        vec![
            CellReadiness::new("schema", move || {
                let store = store.clone();
                async move {
                    let _: Vec<(i64,)> = store.query("SELECT 1", vec![]).await?;
                    Ok(())
                }
            }),
            CellReadiness::new("dead_letters", || async {
                Err(Error::Upstream(DETAIL.to_owned()))
            }),
            CellReadiness::new("model", std::future::pending),
        ]
    }
}

#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<CheckedCell>(
        &args,
        &rahi_cli::process_env(),
    ));
}

/// A migrated node whose children declare `mode`'s checks.
fn node(mode: &str) -> Node {
    let mut node = Node::new();
    node.set_env(MODE_VAR, mode);
    let migrated = node.run("migrate");
    assert_eq!(migrated.code, Some(0), "migrate\n{}", migrated.logs());
    node
}

/// AC-1, AC-3: `serve` runs what the cell declared, stays ready, answers
/// before a probe's one second, and reports each check where B-6 says.
#[test]
fn a_degraded_cell_is_served_ready_and_reported() {
    let node = node(MODE_MIXED);
    let mut cell = node.spawn("serve");
    node.wait_ready(&mut cell, READY_BUDGET);

    let asked = Instant::now();
    let (status, body) = http_get(&node.listen, "/readyz").unwrap();
    let took = asked.elapsed();
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["status"], "ready");
    assert_eq!(
        json["degraded"],
        serde_json::json!(["dead_letters", "model"])
    );
    assert!(!body.contains("queue-seven"), "{body}");
    // Far above the budget, so a loaded machine does not fail it: this only
    // shows that a hung check does not hold a served answer.
    assert!(took < Duration::from_secs(5), "answered after {took:?}");

    let (_, metrics) = http_get(&node.listen, "/metrics").unwrap();
    for line in [
        r#"rahi_cell_readiness{check="schema"} 1"#,
        r#"rahi_cell_readiness{check="dead_letters"} 0"#,
        r#"rahi_cell_readiness{check="model"} 0"#,
    ] {
        assert!(metrics.contains(line), "no {line} in\n{metrics}");
    }

    cell.sigterm();
    let finished = cell.wait(Duration::from_secs(60));
    assert_eq!(finished.code, Some(0), "{}", finished.logs());
    let logged: Vec<&str> = finished
        .stderr
        .lines()
        .filter(|line| line.contains("the cell's check"))
        .collect();
    assert_eq!(
        logged.len(),
        2,
        "once per change, not per probe: {logged:?}"
    );
    assert!(
        logged
            .iter()
            .any(|l| l.contains("dead_letters") && l.contains("queue-seven")),
        "the log carries the message, on one line: {logged:?}"
    );
}

/// B-5: a declaration the answer cannot carry stops the boot and is named.
#[test]
fn serve_refuses_a_name_the_chassis_reports() {
    let finished = node(MODE_RESERVED).run("serve");
    assert_ne!(finished.code, Some(0), "{}", finished.logs());
    assert!(
        finished.stderr.contains(r#"readiness check "ledger""#),
        "{}",
        finished.logs()
    );
}
