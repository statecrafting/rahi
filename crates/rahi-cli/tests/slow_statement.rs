//! Spec 048 D-10: a stop while `migrate` is at one SQL statement that
//! outlasts both the stop's grace (B-3) and the store's shutdown wait.
//!
//! SQLite finishes a statement it has begun, and the store cannot close
//! before it has. A `migrate` that gives up waiting ends with the unclean-stop
//! marker on disk, and the next start refuses.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axum::Router;
use rahi_cli::Cell;
use rahi_edge::{AppState, Route};
use rahi_store::{Migration, STOP_GRACE};

use stop_fixture::{FIXTURE_VERB, Node};

const MANIFEST: &str = r#"schema_version = "1.0.0"

[app]
name = "slow-statement"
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
operator_role = "slow-statement-operator"

[contract]
version = "1.0.0"
"#;

/// One statement of the better part of a minute. The test asserts that it
/// outlasted the waits, so a machine too fast for it fails rather than
/// passing without the proof.
static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    vec![
        Migration::new(
            1,
            "slow",
            "CREATE TABLE slow AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 220000000) \
             SELECT count(*) AS n FROM c",
        )
        .additive(),
    ]
});

struct SlowCell;

impl Cell for SlowCell {
    fn manifest() -> &'static str {
        MANIFEST
    }
    fn migrations() -> &'static [Migration] {
        &MIGRATIONS
    }
    fn routes(_state: AppState) -> Router {
        Router::new()
    }
    fn exposed() -> Vec<Route> {
        Vec::new()
    }
}

/// The process entry of the cell with the slow statement.
#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<SlowCell>(
        &args,
        &rahi_cli::process_env(),
    ));
}

#[test]
fn a_stopped_migrate_waits_for_the_statement_it_cannot_interrupt() {
    let node = Node::new();
    let marker = node.data_dir.join("app-store/state_machine/lock");
    let mut migrate = node.spawn("migrate");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !marker.exists() {
        assert!(Instant::now() < deadline, "{}", migrate.logs());
        std::thread::sleep(Duration::from_millis(20));
    }
    // The marker is written as the node starts; the statement follows.
    std::thread::sleep(Duration::from_secs(3));
    let stopped_at = Instant::now();
    migrate.sigterm();
    let stopped = migrate.wait(Duration::from_secs(300));
    let took = stopped_at.elapsed();

    assert_eq!(stopped.code, Some(3), "{}", stopped.logs());
    assert!(
        !marker.exists(),
        "`migrate` ended {took:?} after the stop with the store open\n{}",
        stopped.logs()
    );
    assert!(
        took > STOP_GRACE && stopped.stderr.contains("the store is still closing"),
        "the statement ended within the waits ({took:?}), so this proved nothing\n{}",
        stopped.logs()
    );

    // The statement ran to its end and was committed before the store closed.
    let next = node.run("migrate");
    assert_eq!(next.code, Some(0), "{}", next.logs());
    assert!(
        next.stdout.contains("schema_version 1 -> 1, applied: none"),
        "{}",
        next.logs()
    );
}
