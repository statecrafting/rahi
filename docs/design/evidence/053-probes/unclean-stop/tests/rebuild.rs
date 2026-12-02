//! Spec 053's unclean-stop probe on upstream hiqlite 0.17.0.
//!
//! A single voter shaped like rahi's is SIGKILLed after its log has been
//! snapshotted and purged, and restarted three ways:
//!
//! - without `auto-heal` and untouched (`cargo test`): does it start?
//! - without `auto-heal` after spec 048 B-8's procedure (`cargo test`): move
//!   `state_machine/db` and `state_machine/lock` aside, then start;
//! - with `auto-heal` (`cargo test --features heal`): start untouched.
//!
//! Every write is one transaction that inserts row `i` and bumps two
//! aggregates (`n += 1`, `s += i`). A replay that skipped an entry, or
//! applied one twice, breaks `count == n` or `s == sum(ids)`; a lost
//! acknowledged write breaks `count >= acked`. The reader records whether
//! the startup replay had finished when it read (`REPLAY_DB`).
//!
//! The test binary is its own child: a child is started on the `child` test
//! with `PROBE_PHASE` set.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use hiqlite::Param;
use probe_unclean_stop::{Cache, LOGS_UNTIL_SNAPSHOT, node_config};

const WRITES_QUIESCED: i64 = 600;
/// Fewer writes than one snapshot interval: the rebuild is the log alone.
const WRITES_BEFORE_SNAPSHOT: i64 = 30;
/// Mid-interval (snapshots land every 50 entries), so the rebuild replays a
/// log tail on top of the snapshot rather than a snapshot alone.
const KILL_AFTER: i64 = 425;

type Lines = BTreeMap<String, String>;

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn spawn(phase: &str, dir: &Path, raft: u16, api: u16) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env("PROBE_PHASE", phase)
        .env("PROBE_DIR", dir)
        .env("PROBE_RAFT", raft.to_string())
        .env("PROBE_API", api.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Read the child's `@@ KEY value` lines until `until`; `None` when the
/// child ended first.
fn read_until(child: &mut Child, until: &str) -> Option<Lines> {
    let out = child.stdout.as_mut().unwrap();
    let mut seen = BTreeMap::new();
    for line in BufReader::new(out).lines() {
        let line = line.unwrap();
        let Some((_, record)) = line.split_once("@@ ") else {
            continue;
        };
        let (k, v) = record.split_once(' ').unwrap_or((record, ""));
        seen.insert(k.to_owned(), v.to_owned());
        if k == until {
            return Some(seen);
        }
    }
    None
}

fn marker(dir: &Path) -> PathBuf {
    dir.join("state_machine").join("lock")
}

/// Write, then SIGKILL the writer at `until`. Answers the writer's lines.
fn write_then_kill(phase: &str, until: &str, dir: &Path, raft: u16, api: u16) -> Lines {
    let mut writer = spawn(phase, dir, raft, api);
    let wrote = read_until(&mut writer, until).expect("the writer reached its mark");
    writer.kill().unwrap(); // SIGKILL: no shutdown runs
    writer.wait().unwrap();
    assert!(
        marker(dir).exists(),
        "the SIGKILL must leave hiqlite's unclean-stop marker"
    );
    wrote
}

/// Start a reader, which reads once and stops cleanly.
fn read(dir: &Path, raft: u16, api: u16) -> Lines {
    let mut reader = spawn("read", dir, raft, api);
    let lines = read_until(&mut reader, "DONE");
    let status = reader.wait().unwrap();
    let mut err = String::new();
    reader.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    let lines = lines.unwrap_or_else(|| panic!("the reader ended {status} before DONE:\n{err}"));
    assert!(status.success(), "{err}");
    assert!(!marker(dir).exists(), "a clean stop removes the marker");
    lines
}

/// Spec 048 B-8: move the state machine's database and the marker aside,
/// with no process on the directory.
fn b8_move_aside(dir: &Path) {
    let aside = dir.parent().unwrap().join("b8-evidence");
    std::fs::create_dir_all(&aside).unwrap();
    let sm = dir.join("state_machine");
    std::fs::rename(sm.join("db"), aside.join("db")).unwrap();
    std::fs::rename(sm.join("lock"), aside.join("lock")).unwrap();
}

/// A read without its timing-dependent evidence lines.
fn settled(read: &Lines) -> Lines {
    let mut r = read.clone();
    r.remove("EARLY_COUNT");
    r.remove("REPLAY_AT_START");
    r
}

fn num(map: &Lines, key: &str) -> i64 {
    map.get(key)
        .unwrap_or_else(|| panic!("{key} missing in {map:?}"))
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn assert_consistent(read: &Lines) {
    let (count, n, s, max) = (
        num(read, "COUNT"),
        num(read, "N"),
        num(read, "S"),
        num(read, "MAX"),
    );
    assert_eq!(count, n, "every insert bumped n once: {read:?}");
    assert_eq!(max, count, "ids are contiguous from 1: {read:?}");
    assert_eq!(s, count * (count + 1) / 2, "s is the sum of the ids: {read:?}");
    assert_eq!(read.get("REPLAY_DB").map(String::as_str), Some("true"), "{read:?}");
}

/// Kill at `until`, recover (B-8 without `heal`, `auto-heal` with it), read
/// twice. Answers what the writer saw and both reads.
fn crash_and_recover(phase: &str, until: &str) -> (Lines, Lines, Lines) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hiqlite");
    let (raft, api) = (free_port(), free_port());
    let wrote = write_then_kill(phase, until, &dir, raft, api);
    if !cfg!(feature = "heal") {
        b8_move_aside(&dir);
    }
    let first = read(&dir, raft, api);
    let again = read(&dir, raft, api);
    (wrote, first, again)
}

/// Without `auto-heal`, a restart over the marker does not start: it
/// panics inside `start_node*`, naming the marker.
#[cfg(not(feature = "heal"))]
#[test]
fn without_heal_a_restart_over_the_marker_panics() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hiqlite");
    let (raft, api) = (free_port(), free_port());
    write_then_kill("write-flowing", "KILL", &dir, raft, api);
    let mut reader = spawn("read", &dir, raft, api);
    assert!(read_until(&mut reader, "DONE").is_none(), "the reader read");
    let status = reader.wait().unwrap();
    let mut err = String::new();
    reader.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    eprintln!("@@ status {status}\n{err}");
    assert!(!status.success());
    assert!(
        err.contains("Node did not shut down gracefully - needs manual interaction"),
        "{err}"
    );
    assert!(marker(&dir).exists(), "the refused start leaves the marker");
}

#[test]
fn recovery_after_snapshots_and_purges_is_complete() {
    let (wrote, first, again) = crash_and_recover("write-quiesced", "DONE");
    eprintln!("@@ writer: {wrote:?}\nfirst: {first:?}\nagain: {again:?}");
    assert!(num(&wrote, "PURGED") > 0, "the log was purged: {wrote:?}");
    assert!(num(&wrote, "SNAPSHOT") > 0, "a snapshot was taken: {wrote:?}");
    assert_eq!(num(&first, "COUNT"), WRITES_QUIESCED);
    assert_consistent(&first);
    assert_eq!(settled(&first), settled(&again), "the recovered store reopens unchanged");
}

#[test]
fn recovery_after_a_kill_mid_write_keeps_every_acknowledged_write() {
    for run in 0..5 {
        let (wrote, first, again) = crash_and_recover("write-flowing", "KILL");
        eprintln!("@@ run {run} writer: {wrote:?}\nfirst: {first:?}\nagain: {again:?}");
        let acked = num(&wrote, "ACKED");
        assert!(acked >= KILL_AFTER);
        // The writer kept writing after it printed KILL, so the store may
        // hold more than the parent saw acknowledged; never less.
        assert!(num(&first, "COUNT") >= acked, "{first:?} lost acked {acked}");
        assert_consistent(&first);
        assert_eq!(settled(&first), settled(&again), "the recovered store reopens unchanged");
    }
}

#[test]
fn recovery_before_the_first_snapshot_replays_the_whole_log() {
    let mut stale = 0;
    for run in 0..7 {
        let (wrote, first, again) = crash_and_recover("write-small", "DONE");
        eprintln!("@@ run {run} writer: {wrote:?}\nfirst: {first:?}\nagain: {again:?}");
        assert_eq!(num(&wrote, "SNAPSHOT"), 0, "no snapshot yet: {wrote:?}");
        assert_eq!(num(&first, "COUNT"), WRITES_BEFORE_SNAPSHOT);
        assert_consistent(&first);
        assert_eq!(settled(&first), settled(&again), "the recovered store reopens unchanged");
        if num(&first, "EARLY_COUNT") < WRITES_BEFORE_SNAPSHOT {
            stale += 1;
        }
    }
    eprintln!("@@ STALE_UNGATED_READS {stale}/7");
}

/// `COUNT(*)` of `t`, or -1 while the table does not exist yet.
async fn count(client: &hiqlite::Client) -> i64 {
    match client.query_raw("SELECT COUNT(*) AS c FROM t", vec![]).await {
        Ok(mut rows) => rows.pop().map_or(-1, |mut r| r.get::<i64>("c")),
        Err(_) => -1,
    }
}

/// The child process. A no-op unless `PROBE_PHASE` is set.
#[tokio::test(flavor = "multi_thread")]
async fn child() {
    let Ok(phase) = std::env::var("PROBE_PHASE") else {
        return;
    };
    let dir = std::env::var("PROBE_DIR").unwrap();
    let raft: u16 = std::env::var("PROBE_RAFT").unwrap().parse().unwrap();
    let api: u16 = std::env::var("PROBE_API").unwrap().parse().unwrap();
    let client = hiqlite::start_node_with_cache::<Cache>(node_config(&dir, raft, api))
        .await
        .unwrap();

    match phase.as_str() {
        "write-quiesced" | "write-flowing" | "write-small" => {
            client.wait_until_healthy_db().await;
            client
                .batch(
                    "CREATE TABLE t (id INTEGER PRIMARY KEY);
                     CREATE TABLE agg (k INTEGER PRIMARY KEY, n INTEGER NOT NULL, s INTEGER NOT NULL);
                     INSERT INTO agg (k, n, s) VALUES (1, 0, 0);",
                )
                .await
                .unwrap();
            let mut i: i64 = 0;
            loop {
                i += 1;
                let res = client
                    .txn([
                        ("INSERT INTO t (id) VALUES ($1)", vec![Param::from(i)]),
                        (
                            "UPDATE agg SET n = n + 1, s = s + $1 WHERE k = 1",
                            vec![Param::from(i)],
                        ),
                    ])
                    .await
                    .unwrap();
                for r in res {
                    assert_eq!(r.unwrap(), 1);
                }
                println!("@@ ACKED {i}");
                if phase == "write-flowing" && i == KILL_AFTER {
                    println!("@@ KILL {i}");
                }
                if (phase == "write-quiesced" && i == WRITES_QUIESCED)
                    || (phase == "write-small" && i == WRITES_BEFORE_SNAPSHOT)
                {
                    break;
                }
            }
            // Let the snapshot policy and the purge catch up with the log.
            for _ in 0..100 {
                let m = client.metrics_db().await.unwrap();
                let last = m.last_log_index.unwrap_or(0);
                let snap = m.snapshot.map_or(0, |l| l.index());
                if (m.purged.is_some() || phase == "write-small")
                    && last.saturating_sub(snap) < LOGS_UNTIL_SNAPSHOT
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let m = client.metrics_db().await.unwrap();
            println!("@@ LAST_LOG {}", m.last_log_index.unwrap_or(0));
            println!("@@ SNAPSHOT {}", m.snapshot.map_or(0, |l| l.index()));
            println!("@@ PURGED {}", m.purged.map_or(0, |l| l.index()));
            println!("@@ DONE");
            // Wait for the SIGKILL.
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
        "read" => {
            // Sampled at once, before any health wait.
            let replay_at_start = client.is_startup_replay_done_db().unwrap();
            // What a reader that trusts hiqlite's health alone would see.
            client.wait_until_healthy_db().await;
            let early = count(&client).await;
            // Spec 053 B-5's gate: the replay latch, read before health.
            let mut waited_ms = 0u64;
            while !client.is_startup_replay_done_db().unwrap() {
                assert!(waited_ms < 60_000, "the replay never finished");
                tokio::time::sleep(Duration::from_millis(10)).await;
                waited_ms += 10;
            }
            let mut rows = client
                .query_raw(
                    "SELECT (SELECT COUNT(*) FROM t) AS c, (SELECT COALESCE(MAX(id), 0) FROM t) AS m, \
                     n, s FROM agg WHERE k = 1",
                    vec![],
                )
                .await
                .unwrap();
            let mut row = rows.pop().expect("the agg row survives the recovery");
            println!("@@ REPLAY_AT_START {replay_at_start}");
            println!("@@ EARLY_COUNT {early}");
            println!("@@ REPLAY_DB true");
            println!("@@ COUNT {}", row.get::<i64>("c"));
            println!("@@ MAX {}", row.get::<i64>("m"));
            println!("@@ N {}", row.get::<i64>("n"));
            println!("@@ S {}", row.get::<i64>("s"));
            client.shutdown().await.unwrap();
            println!("@@ DONE");
        }
        other => panic!("unknown phase {other}"),
    }
}
