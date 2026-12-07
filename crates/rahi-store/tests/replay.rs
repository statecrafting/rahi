//! Spec 053 B-5, FR-005: a node opened over a log with committed but
//! unapplied entries accepts no work until hiqlite 0.17.0's startup replay
//! completes. Upstream completes it inside `start_node`, so no handle exists
//! in the window and none ever answers recovering on a single node (D-20).
//!
//! The unapplied entries are made the way an operator makes them: spec 048
//! B-8's procedure moves `state_machine/db` aside on a stopped node, so the
//! next start re-applies every entry since the last snapshot. Each entry is
//! one short statement whose apply inserts many rows, so the replay is long
//! enough to observe while the log stays small.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::time::Instant;

use rahi_store::Store;

/// The statements written before the stop, each one log entry.
const ENTRIES: i64 = 120;

/// The rows each entry's apply inserts.
const ROWS_PER_ENTRY: i64 = 20_000;

#[derive(serde::Deserialize)]
struct Count {
    n: i64,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_over_an_unapplied_log_serves_only_after_the_replay() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("hiqlite");
    let cfg = common::config(&data);

    let store = Store::open(&cfg).await.unwrap();
    let handle = store.handle();
    handle
        .execute(
            "CREATE TABLE heavy (id INTEGER PRIMARY KEY AUTOINCREMENT, v INTEGER NOT NULL)",
            vec![],
        )
        .await
        .unwrap();
    let heavy = format!(
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c \
         WHERE x < {ROWS_PER_ENTRY}) INSERT INTO heavy (v) SELECT x FROM c"
    );
    for _ in 0..ENTRIES {
        handle.execute(heavy.clone(), vec![]).await.unwrap();
    }
    store.shutdown().await.unwrap();
    drop((handle, store));

    // Spec 048 B-8 on a stopped node: the state machine goes aside, the log
    // stays, and the next start re-applies it.
    let state_machine = data.join("state_machine");
    std::fs::rename(state_machine.join("db"), dir.path().join("db-aside")).unwrap();
    assert!(
        !state_machine.join("lock").exists(),
        "a clean stop leaves no marker"
    );

    let started = Instant::now();
    let store = Store::open(&cfg).await.unwrap();
    let handle = store.handle();
    let open_took = started.elapsed();

    // hiqlite 0.17.0 finishes the startup replay before `start_node`
    // returns, so the first handle this node ever gives out is already past
    // it: health is not recovering, and every replayed row is visible
    // (spec 053 D-20). A cluster node's backstop answer, recovering, is
    // pinned by rahi-edge's probes unit test (D-20).
    let health = handle.health().await;
    assert!(
        health.is_ok(),
        "the first handle after open is past the replay: {health:?}"
    );
    let rows: Vec<Count> = handle
        .query_consistent("SELECT COUNT(*) AS n FROM heavy", vec![])
        .await
        .unwrap();
    assert_eq!(
        rows[0].n,
        ENTRIES * ROWS_PER_ENTRY,
        "every entry was re-applied before the open returned"
    );

    // A write accepted after the open lands after every replayed entry.
    handle
        .execute("INSERT INTO heavy (v) VALUES (-1)", vec![])
        .await
        .unwrap();
    let last: Vec<Count> = handle
        .query_consistent("SELECT v AS n FROM heavy ORDER BY id DESC LIMIT 1", vec![])
        .await
        .unwrap();
    assert_eq!(last[0].n, -1, "the write follows the replayed entries");
    eprintln!("open over {ENTRIES} unapplied entries took {open_took:?}");
    store.shutdown().await.unwrap();
}
