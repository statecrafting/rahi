//! Spec 075 AC-1 to AC-4: a running `serve` whose store moves past it.
//!
//! As in spec 043's stop suite, the test binary is the fixture. One cell
//! stands for each binary of a rollout: [`SCHEMA_VAR`] picks the migrations
//! and the manifest it was built with.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use rahi_cli::{Cell, ManagedService, ServiceShutdown};
use rahi_edge::stream::{Event, StreamRoutes as _, stream};
use rahi_edge::{AppState, Route, RouteClass, StreamHub};
use rahi_kernel::{CapabilityKind, Governed};
use rahi_store::{Migration, MigrationSet, Statement, StoreHandle, Value, coordination_set};
use rahi_types::{Error, Result, Sub};
use stop_fixture::{EVENTS_PATH, Node, OpenStream, READY_BUDGET, Running, http_get};

/// Which binary a child is.
const SCHEMA_VAR: &str = "RAHI_TEST_SCHEMA";
/// Before the cell's first migration.
const EMPTY: &str = "empty";
/// The older binary: migration 1.
const OLDER: &str = "older";
/// [`OLDER`], and migration 2, declared additive.
const ADDITIVE: &str = "additive";
/// Migrations 1 and 2 as [`OLDER`] and not additive, with a manifest that
/// grants more.
const NEWER: &str = "newer";

const WRITE_PATH: &str = "/api/write";
const READ_PATH: &str = "/api/read";
const PROBE_PATHS: [&str; 3] = ["/healthz", "/startupz", "/metrics"];
/// The line the service prints a decision id on.
const DENIED: &str = "DENIED ";
/// The line the reporter prints when the chain holds that id.
const CHAINED: &str = "CHAINED ";

const MANIFEST: &str = r#"
schema_version = "1.0.0"

[app]
name = "schema-cell"
org = "rahi-tests"

[resources]
tables = ["items"]

[[capabilities]]
id = "items-read"
kind = "db.read"
resource = "items"

[[capabilities]]
id = "items-migrate"
kind = "db.migrate"
resource = "items"

[[capabilities]]
id = "items-lease"
kind = "lock.acquire"
resource = "job"

[[capabilities]]
id = "items-txn"
kind = "db.txn"
resource = "items"

[services.items]
capabilities = ["items-read", "items-lease", "items-txn"]

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "schema-cell-operator"

[contract]
version = "1.0.0"
"#;

static NEWER_MANIFEST: LazyLock<String> = LazyLock::new(|| {
    let newer = MANIFEST.replace(r#""items-txn"]"#, r#""items-txn", "items-migrate"]"#);
    assert_ne!(newer, MANIFEST);
    newer
});

static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    let first = Migration::new(
        1,
        "items",
        "CREATE TABLE items (id TEXT PRIMARY KEY, fence INTEGER NOT NULL DEFAULT 0)",
    );
    let second = Migration::new(2, "tags", "CREATE TABLE tags (id TEXT PRIMARY KEY)");
    match schema().as_str() {
        EMPTY => vec![],
        OLDER => vec![first],
        ADDITIVE => vec![first, second.additive()],
        NEWER => vec![first, second],
        other => panic!("unknown {SCHEMA_VAR} {other:?}"),
    }
});

fn schema() -> String {
    std::env::var(SCHEMA_VAR).unwrap_or_default()
}

struct SchemaCell;

impl Cell for SchemaCell {
    fn manifest() -> &'static str {
        if schema() == NEWER {
            &NEWER_MANIFEST
        } else {
            MANIFEST
        }
    }

    fn migrations() -> &'static [Migration] {
        &MIGRATIONS
    }

    fn migration_sets() -> Vec<MigrationSet> {
        if schema() == EMPTY {
            vec![]
        } else {
            vec![coordination_set()]
        }
    }

    fn routes(state: AppState) -> Router {
        let hub = state.extension::<StreamHub>().unwrap_or_default();
        Router::new()
            .route(WRITE_PATH, get(write))
            .route(READ_PATH, get(|| async { "read" }))
            .with_state(state.store().clone())
            .merge(Router::new().stream_route(
                EVENTS_PATH,
                get(move || {
                    let (tx, rx) = hub.channel();
                    tokio::spawn(async move {
                        let _ = tx.emit(Event::new("hello", "open"));
                        tx.cancelled().await;
                    });
                    async move { stream(rx) }
                }),
            ))
    }

    fn exposed() -> Vec<Route> {
        [WRITE_PATH, READ_PATH, EVENTS_PATH]
            .map(|path| Route::new(path, RouteClass::Public))
            .to_vec()
    }

    /// `last` does what a worker does at the stop broadcast: a last write,
    /// whose refusal it returns. Before it come a denied write, and one
    /// under the lease it holds, which the kernel performs. `report` says on the next boot whether the chain holds that denial.
    fn services(state: AppState, shutdown: ServiceShutdown) -> Result<Vec<ManagedService>> {
        let governed = |kind, resource: &str| {
            Governed::new(
                state.kernel(),
                "items",
                kind,
                resource,
                state.store().clone(),
            )
        };
        let writes = governed(CapabilityKind::DbWrite, "items")?;
        let leases = governed(CapabilityKind::LockAcquire, "job")?;
        let store = state.store().clone();
        let last = {
            let shutdown = shutdown.clone();
            ManagedService::new("last", async move {
                let worker = Sub::new("worker");
                let lease = if schema() == OLDER {
                    Some(leases.lease(&worker, "job").await?)
                } else {
                    None
                };
                shutdown.cancelled().await;
                if let Some(lease) = lease {
                    let update = vec![Statement::new("UPDATE items SET id = 'leased'")];
                    let answer = lease.fenced_txn(&worker, "items", update).await;
                    println!(
                        "LEASED {}",
                        answer.map_or_else(|err| err.kind(), |_| "written")
                    );
                }
                let denied = writes
                    .execute(&worker, "DELETE FROM items", vec![])
                    .await
                    .expect_err("the manifest grants no write");
                println!(
                    "{DENIED}{}",
                    rahi_edge::error::decision_id(&denied).unwrap()
                );
                insert(&store, "last").await
            })
        };
        let ledger = state.ledger().clone();
        let report = ManagedService::new("report", async move {
            if let Ok(id) = std::env::var("RAHI_TEST_DECISION") {
                let found = ledger
                    .records()
                    .await?
                    .iter()
                    .any(|r| r.record.id.as_str() == id);
                println!("{CHAINED}{found}");
            }
            shutdown.cancelled().await;
            Ok(())
        });
        Ok(vec![last, report])
    }
}

async fn insert(store: &StoreHandle, id: &str) -> Result<()> {
    store
        .execute("INSERT INTO items (id) VALUES (?1)", vec![Value::from(id)])
        .await
        .map(|_| ())
}

/// Writes `?<id>`, and answers a failure with its whole text, as a handler
/// that uses the edge's error mapping does.
async fn write(State(store): State<StoreHandle>, RawQuery(id): RawQuery) -> Response {
    match insert(&store, &id.unwrap_or_default()).await {
        Ok(()) => "written".into_response(),
        Err(err @ Error::Stale(_)) => rahi_edge::error::response(&err),
        Err(err) => (axum::http::StatusCode::IM_A_TEAPOT, err.to_string()).into_response(),
    }
}

#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(stop_fixture::FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<SchemaCell>(
        &args,
        &rahi_cli::process_env(),
    ));
}

/// Run `migrate --adopt-manifest` as the rollout's Job does: a client of the
/// running nodes, from the binary `schema`.
fn migrate_as(node: &mut Node, schema: &str) {
    node.set_env(SCHEMA_VAR, schema);
    node.set_env("RAHI_STORE_CLIENT", "true");
    let done = node.run("migrate --adopt-manifest");
    node.env.retain(|(key, _)| key != "RAHI_STORE_CLIENT");
    assert_eq!(done.code, Some(0), "{}", done.logs());
}

/// One node of the older binary, migrated and serving.
fn older() -> (Node, Running) {
    let mut node = Node::cluster(1).remove(0);
    node.set_env(SCHEMA_VAR, OLDER);
    let done = node.run("migrate --adopt-manifest");
    assert_eq!(done.code, Some(0), "{}", done.logs());
    let mut serve = node.spawn("serve");
    node.wait_ready(&mut serve, READY_BUDGET);
    (node, serve)
}

/// Wait until `/readyz` says `schema_ahead`, answering how long it took.
fn wait_notice(node: &Node, serve: &Running, within: Duration) -> Duration {
    let started = Instant::now();
    loop {
        let (status, body) = http_get(&node.listen, "/readyz").unwrap();
        if status == 503 && body.contains("\"schema_ahead\"") {
            assert_eq!(body, r#"{"status":"schema_ahead"}"#);
            return started.elapsed();
        }
        assert!(
            started.elapsed() < within,
            "no notice within {within:?}; last {status} {body}\n{}",
            serve.logs()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A route of the cell answers 503 and says nothing of the schema.
fn assert_refused(node: &Node, path: &str) {
    let (status, body) = http_get(&node.listen, path).unwrap();
    assert_eq!(status, 503, "{path}: {body}");
    for told in ["version", "migration", "additive", "set app"] {
        assert!(!body.contains(told), "{path} discloses {told:?}: {body}");
    }
}

/// AC-1 and AC-4, with B-4's streams and services and B-6's denial.
#[test]
fn a_migration_that_is_not_additive_ends_the_serving_and_not_the_process() {
    let (mut node, mut serve) = older();
    assert_eq!(
        http_get(&node.listen, &format!("{WRITE_PATH}?a"))
            .unwrap()
            .0,
        200
    );
    let stream = OpenStream::open(&node.listen);

    migrate_as(&mut node, NEWER);
    let took = wait_notice(&node, &serve, Duration::from_secs(2));
    println!("the notice came {took:?} after the migration was seen to end");
    for path in [
        &format!("{WRITE_PATH}?b"),
        READ_PATH,
        EVENTS_PATH,
        "/binding",
        "/nowhere",
    ] {
        assert_refused(&node, path);
    }
    for path in PROBE_PATHS {
        assert_eq!(http_get(&node.listen, path).unwrap().0, 200, "{path}");
    }
    stream.read_to_close();

    // The service heard the broadcast, was refused its write, and returned
    // the error; a second later the process is still running.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !serve
        .logs()
        .contains("\"last\" ended after the schema notice")
    {
        assert!(Instant::now() < deadline, "{}", serve.logs());
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        serve.child.try_wait().unwrap().is_none(),
        "{}",
        serve.logs()
    );
    let logs = serve.logs();
    let notices: Vec<&str> = logs
        .lines()
        .filter(|l| l.contains("no longer serving"))
        .collect();
    assert_eq!(notices.len(), 1, "{logs}");
    for told in ["set app", "version 2", "last migration is 1"] {
        assert!(notices[0].contains(told), "{}", notices[0]);
    }

    serve.sigterm();
    let ended = serve.wait(rahi_ops::stop::SERVE_GRACE);
    assert_eq!(ended.code, Some(0), "{}", ended.logs());
    let record = node.stop_record().unwrap();
    assert_eq!(
        record.outcome,
        Some(rahi_ops::stop::Outcome::Confirmed),
        "{record:?}"
    );

    assert!(ended.stdout.contains("LEASED stale"), "{}", ended.logs());

    // B-2: neither refused write left a row; B-6: the denial is on the chain.
    let denied = ended
        .stdout
        .lines()
        .find_map(|line| line.split_once(DENIED))
        .unwrap_or_else(|| panic!("no denial in\n{}", ended.logs()))
        .1
        .to_owned();
    node.set_env("RAHI_TEST_DECISION", &denied);
    let mut serve = node.spawn("serve");
    node.wait_ready(&mut serve, READY_BUDGET);
    for id in ["b", "last"] {
        let (status, body) = http_get(&node.listen, &format!("{WRITE_PATH}?{id}")).unwrap();
        assert_eq!(status, 200, "{id} was not there: {body}");
    }
    let (status, _) = http_get(&node.listen, &format!("{WRITE_PATH}?a")).unwrap();
    assert_eq!(status, 418, "the admitted row is");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !serve.logs().contains(CHAINED) {
        assert!(Instant::now() < deadline, "{}", serve.logs());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        serve.logs().contains(&format!("{CHAINED}true")),
        "{}",
        serve.logs()
    );
    serve.sigterm();
    serve.wait(rahi_ops::stop::SERVE_GRACE);
}

/// AC-1's write: the first refusal is the notice, and its answer is the
/// cell's 503 without the refusal's text.
#[test]
fn the_first_refused_write_discloses_nothing() {
    let (mut node, mut serve) = older();
    // The writes run while the migration lands, so one of them is the first
    // the store refuses.
    let addr = node.listen.clone();
    let writer = std::thread::spawn(move || {
        let mut n = 0_u32;
        loop {
            let (status, body) = http_get(&addr, &format!("{WRITE_PATH}?w{n}")).unwrap();
            if status != 200 {
                return (status, body);
            }
            n += 1;
        }
    });
    migrate_as(&mut node, NEWER);
    let (status, body) = writer.join().unwrap();
    assert_eq!(status, 503, "{body}");
    assert!(body.contains("\"schema_ahead\""), "{body}");
    assert!(
        !body.contains("version") && !body.contains("additive"),
        "{body}"
    );
    serve.sigterm();
    assert_eq!(serve.wait(rahi_ops::stop::SERVE_GRACE).code, Some(0));
}

/// AC-2.
#[test]
fn an_additive_migration_changes_no_answer() {
    let (mut node, mut serve) = older();
    let stream = OpenStream::open(&node.listen);
    let paths = ["/readyz", READ_PATH, "/healthz", "/startupz", "/binding"];
    let answers = |node: &Node| paths.map(|path| http_get(&node.listen, path).unwrap());
    let before = answers(&node);
    migrate_as(&mut node, ADDITIVE);
    // Three turns of the watch.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(answers(&node), before);
    assert_eq!(
        http_get(&node.listen, &format!("{WRITE_PATH}?a"))
            .unwrap()
            .0,
        200
    );
    assert!(
        !serve.logs().contains("no longer serving"),
        "{}",
        serve.logs()
    );
    assert!(!serve.logs().contains(DENIED), "no service was stopped");
    serve.sigterm();
    stream.read_to_close();
    serve.wait(rahi_ops::stop::SERVE_GRACE);
}

/// AC-3: the rollout of `deploy/README.md`, on three nodes.
#[test]
fn three_older_nodes_let_the_migration_finish_and_are_replaced_one_at_a_time() {
    let mut nodes = Node::cluster(3);
    for node in &mut nodes {
        node.set_env(SCHEMA_VAR, EMPTY);
    }
    let mut serves: Vec<Running> = nodes.iter().map(|node| node.spawn("serve")).collect();
    for (node, serve) in nodes.iter().zip(&mut serves) {
        node.wait_ready(serve, READY_BUDGET);
    }

    // Two migrations, the first not additive, and a manifest transition
    // after them: all of it needs the quorum the older processes hold.
    migrate_as(&mut nodes[0], NEWER);
    for (node, serve) in nodes.iter().zip(&mut serves) {
        wait_notice(node, serve, Duration::from_secs(5));
        assert_refused(node, READ_PATH);
        assert!(
            serve.child.try_wait().unwrap().is_none(),
            "{}",
            serve.logs()
        );
    }

    // Highest ordinal first, as a StatefulSet replaces them.
    for i in (0..nodes.len()).rev() {
        serves[i].sigterm();
        let ended = serves[i].wait(rahi_ops::stop::SERVE_GRACE);
        assert_eq!(ended.code, Some(0), "node {}\n{}", i + 1, ended.logs());
        nodes[i].set_env(SCHEMA_VAR, NEWER);
        serves[i] = nodes[i].spawn("serve");
        nodes[i].wait_ready(&mut serves[i], READY_BUDGET);
        let (status, body) = http_get(&nodes[i].listen, &format!("{WRITE_PATH}?n{i}")).unwrap();
        assert_eq!(status, 200, "node {}: {body}", i + 1);
        for older in &nodes[..i] {
            assert_refused(older, READ_PATH);
            assert_eq!(http_get(&older.listen, "/healthz").unwrap().0, 200);
        }
    }
    for serve in &serves {
        serve.sigterm();
    }
    for serve in &mut serves {
        serve.wait(rahi_ops::stop::SERVE_GRACE);
    }
}
