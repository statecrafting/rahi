//! Spec 053 D-6's probe: what does acknowledging a write only after its
//! log entry is on disk cost a single voter on hiqlite 0.17.0?
//!
//! `LogSync::Immediate` runs a blocking flush (`msync(MS_SYNC)`) of the WAL
//! before openraft's append callback, and a single voter commits on that
//! callback, so the client's answer follows the flush. `ImmediateAsync`
//! (rahi's single-voter setting since 044 D-11) and `IntervalMillis` call
//! back first. For each mode, one fresh node takes `WRITES` sequential
//! two-statement transactions shaped like the rebuild probe's, and the
//! per-write latency is printed.
//!
//!   cargo test --release --test sync_cost -- --test-threads=1 --nocapture
//!
//! Where it runs matters more than anything here: macOS's `msync` does not
//! force the device cache, so only a Linux run on the target volume class
//! is a figure to decide on.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use hiqlite::{LogSync, Param};
use probe_unclean_stop::{Cache, node_config_with_sync};

const WRITES: i64 = 1000;

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn measure(label: &str, sync: LogSync) {
    let base = std::env::var("PROBE_SYNC_DIR").ok();
    let tmp = match &base {
        Some(b) => tempfile::tempdir_in(b).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    let dir = tmp.path().join("hiqlite");
    let client = hiqlite::start_node_with_cache::<Cache>(node_config_with_sync(
        dir.to_str().unwrap(),
        free_port(),
        free_port(),
        sync,
    ))
    .await
    .unwrap();
    client.wait_until_healthy_db().await;
    client
        .batch(
            "CREATE TABLE t (id INTEGER PRIMARY KEY);
             CREATE TABLE agg (k INTEGER PRIMARY KEY, n INTEGER NOT NULL, s INTEGER NOT NULL);
             INSERT INTO agg (k, n, s) VALUES (1, 0, 0);",
        )
        .await
        .unwrap();

    let mut each: Vec<Duration> = Vec::with_capacity(WRITES as usize);
    let all = Instant::now();
    for i in 1..=WRITES {
        let t = Instant::now();
        client
            .txn([
                ("INSERT INTO t (id) VALUES ($1)", vec![Param::from(i)]),
                (
                    "UPDATE agg SET n = n + 1, s = s + $1 WHERE k = 1",
                    vec![Param::from(i)],
                ),
            ])
            .await
            .unwrap();
        each.push(t.elapsed());
    }
    let total = all.elapsed();
    each.sort();
    let pct = |p: usize| each[(each.len() * p / 100).min(each.len() - 1)];
    eprintln!(
        "@@ {label:<15} {WRITES} writes in {total:?}: mean {:?}, p50 {:?}, p99 {:?}, max {:?}",
        total / u32::try_from(WRITES).unwrap(),
        pct(50),
        pct(99),
        each[each.len() - 1],
    );
    client.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn per_write_cost_by_log_sync_mode() {
    measure("ImmediateAsync", LogSync::ImmediateAsync).await;
    measure("Immediate", LogSync::Immediate).await;
    measure("IntervalMillis200", LogSync::IntervalMillis(200)).await;
    // The first mode again, so a warm-up effect would show as a difference
    // between the two ImmediateAsync rows.
    measure("ImmediateAsync", LogSync::ImmediateAsync).await;
}
