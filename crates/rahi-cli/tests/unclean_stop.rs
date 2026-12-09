//! Spec 053 B-14, FR-010: what a cell on upstream hiqlite 0.17.0 does after
//! a SIGKILL, the `kill -9` or power-loss stop no handler sees.
//!
//! `serve` is killed while writes are committing. A write is acknowledged
//! (`200`) only after its `execute` returned, so an acknowledged write is a
//! committed one. (A denial is not a witness: spec 035 B-4 answers `403`
//! before the append and excludes SIGKILL from its promise.)
//!
//! The next boot must refuse with exit `3`, name the unclean stop and spec
//! 048 B-8, and leave the marker. After B-8's procedure (move
//! `state_machine/db` and `state_machine/lock` aside with no process on the
//! volume) the boot after that must be ready, hold every acknowledged write,
//! and its chain must verify.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use rahi_cli::Cell;
use rahi_edge::{AppState, Route, RouteClass};
use rahi_store::{Migration, StoreHandle, Value};

use stop_fixture::{FIXTURE_VERB, Node, READY_BUDGET, http_get};

const PUT_PATH: &str = "/api/put/{id}";
const IDS_PATH: &str = "/api/ids";

const MANIFEST: &str = r#"schema_version = "1.0.0"

[app]
name = "unclean-stop"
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

[services.items]
capabilities = ["items-read", "items-migrate"]

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "unclean-stop-operator"

[contract]
version = "1.0.0"
"#;

static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    vec![Migration::new(1, "items", "CREATE TABLE items (id INTEGER PRIMARY KEY)").additive()]
});

/// A cell whose write answers only after the store committed it.
struct DurableCell;

impl Cell for DurableCell {
    fn manifest() -> &'static str {
        MANIFEST
    }
    fn migrations() -> &'static [Migration] {
        &MIGRATIONS
    }
    fn routes(state: AppState) -> Router {
        Router::new()
            .route(PUT_PATH, get(put))
            .route(IDS_PATH, get(ids))
            .with_state(state.store().clone())
    }
    fn exposed() -> Vec<Route> {
        vec![
            Route::new(PUT_PATH, RouteClass::Public),
            Route::new(IDS_PATH, RouteClass::Public),
        ]
    }
}

async fn put(State(store): State<StoreHandle>, Path(id): Path<i64>) -> StatusCode {
    match store
        .execute("INSERT INTO items (id) VALUES ($1)", vec![Value::from(id)])
        .await
    {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn ids(State(store): State<StoreHandle>) -> String {
    let rows: Vec<serde_json::Value> = store
        .query_consistent("SELECT id FROM items ORDER BY id", vec![])
        .await
        .unwrap();
    rows.iter()
        .map(|r| r["id"].to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// This file's fixture entry: `Node` runs the test binary on `fixture_cell`
/// with the verb in [`FIXTURE_VERB`].
#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    let code = rahi_cli::run_with::<DurableCell>(&args, &rahi_cli::process_env());
    std::process::exit(code);
}

/// Kill `serve` while writes commit, refuse, recover by B-8, and check every
/// acknowledged write.
#[test]
fn a_sigkill_is_refused_then_recovered_by_b8_with_every_acknowledged_write() {
    for run in 0..5u64 {
        let node = Node::new();
        let store = node.data_dir.join("app-store");
        let marker = store.join("state_machine/lock");

        let migrated = node.run("migrate");
        assert_eq!(migrated.code, Some(0), "{}", migrated.logs());
        let mut serve = node.spawn("serve");
        node.wait_ready(&mut serve, READY_BUDGET);

        // Eight writers; the edge admits 300 requests a minute per client,
        // so the kill lands inside that first burst while writes commit.
        let flowing = Arc::new(AtomicBool::new(true));
        let next_id = Arc::new(AtomicU64::new(1));
        let first_ack = Arc::new(AtomicU64::new(0));
        let writers: Vec<_> = (0..8)
            .map(|_| {
                let (flowing, next_id, first_ack) = (
                    Arc::clone(&flowing),
                    Arc::clone(&next_id),
                    Arc::clone(&first_ack),
                );
                let listen = node.listen.clone();
                std::thread::spawn(move || {
                    let mut acked = Vec::new();
                    let mut other: BTreeMap<Option<u16>, usize> = BTreeMap::new();
                    while flowing.load(Ordering::SeqCst) {
                        let id = next_id.fetch_add(1, Ordering::SeqCst);
                        match http_get(&listen, &format!("/api/put/{id}")) {
                            Ok((200, _)) => {
                                acked.push(id);
                                first_ack.fetch_add(1, Ordering::SeqCst);
                            }
                            Ok((status, _)) => *other.entry(Some(status)).or_default() += 1,
                            Err(_) => *other.entry(None).or_default() += 1,
                        }
                    }
                    (acked, other)
                })
            })
            .collect();
        // The kill lands after the first acknowledged write, not after a
        // fixed sleep: with every write synced to disk (053) the first ack
        // can take longer than any fixed delay (053 D-29). The jitter keeps
        // each run's kill at a different point in the burst.
        let ack_by = std::time::Instant::now() + Duration::from_secs(30);
        while first_ack.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < ack_by {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(10 * run));
        serve.sigkill();
        let killed = serve.wait(Duration::from_secs(10));
        flowing.store(false, Ordering::SeqCst);
        let mut acked = BTreeSet::new();
        let mut other: BTreeMap<Option<u16>, usize> = BTreeMap::new();
        for w in writers {
            let (a, o) = w.join().unwrap();
            acked.extend(a);
            for (k, v) in o {
                *other.entry(k).or_default() += v;
            }
        }
        assert_eq!(killed.code, None, "a signal death\n{}", killed.logs());
        assert!(
            !acked.is_empty(),
            "writes were acknowledged before the kill"
        );
        assert!(marker.exists(), "the SIGKILL leaves hiqlite's marker");

        // Unattended: the next boot refuses, names the procedure, keeps the marker.
        let refused = node.run("serve");
        assert_eq!(refused.code, Some(3), "{}", refused.logs());
        assert!(
            refused.stderr.contains("did not stop cleanly"),
            "{}",
            refused.logs()
        );
        assert!(refused.stderr.contains("048 B-8"), "{}", refused.logs());
        assert!(marker.exists(), "a refused boot leaves the marker");

        // Spec 048 B-8, with no process on the volume.
        let aside = node.root.path().join("b8-evidence");
        std::fs::create_dir_all(&aside).unwrap();
        std::fs::rename(store.join("state_machine/db"), aside.join("db")).unwrap();
        std::fs::rename(&marker, aside.join("lock")).unwrap();

        let mut next = node.spawn("serve");
        node.wait_ready(&mut next, READY_BUDGET);
        // The edge's per-client counters live in the cache group, which B-8
        // leaves in place, so the killed boot's burst may still be counted.
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        let body = loop {
            let (status, body) = http_get(&node.listen, IDS_PATH).unwrap();
            if status == 200 {
                break body;
            }
            assert!(
                status == 429 && std::time::Instant::now() < deadline,
                "{status} {body}"
            );
            std::thread::sleep(Duration::from_secs(2));
        };
        next.sigterm();
        let next = next.wait(Duration::from_secs(90));
        assert_eq!(next.code, Some(0), "{}", next.logs());
        assert!(!marker.exists(), "a clean stop removes the marker");

        let held: BTreeSet<u64> = body
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap())
            .collect();
        let lost: Vec<&u64> = acked.difference(&held).collect();
        eprintln!(
            "run {run}: {} acknowledged, {} held after recovery, {} lost; other answers {other:?}",
            acked.len(),
            held.len(),
            lost.len()
        );
        assert!(lost.is_empty(), "acknowledged writes lost: {lost:?}");

        let verified = node.run("ledger verify");
        assert_eq!(verified.code, Some(0), "{}", verified.logs());
    }
}
