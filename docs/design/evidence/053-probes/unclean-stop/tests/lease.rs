//! Spec 053's lease probe on upstream hiqlite 0.17.0: does a lock still
//! expire after a fixed ten seconds (012 B-1), or does it live as long as
//! its holder?
//!
//! - A live holder that never releases: is the key granted to a second
//!   asker after 12 seconds?
//! - A holder whose process is SIGKILLed: how long until a second asker,
//!   queued before the kill, gets the key?
//!
//! Run in both profiles; hiqlite's lease window depends on
//! `debug_assertions`: `cargo test --test lease` and
//! `cargo test --release --test lease`.

use std::io::{BufRead as _, BufReader};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use probe_unclean_stop::{Cache, node_config};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_holder_keeps_the_lease_past_the_old_ttl() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hiqlite");
    let client = hiqlite::start_node_with_cache::<Cache>(node_config(
        dir.to_str().unwrap(),
        free_port(),
        free_port(),
    ))
    .await
    .unwrap();
    client.wait_until_healthy_db().await;

    let held = client.lock("guarded").await.unwrap();
    let asked = Instant::now();
    let second = tokio::time::timeout(Duration::from_secs(12), client.lock("guarded")).await;
    eprintln!(
        "@@ live holder: second asker after {:?}: {}; holder still is_locked={}",
        asked.elapsed(),
        if second.is_ok() { "GRANTED" } else { "still waiting" },
        held.is_locked()
    );
    assert!(second.is_err(), "a live holder's lease was taken over");
    assert!(held.is_locked());
    drop(held);
    drop(second);
    client.shutdown().await.unwrap();
}

/// The child: join the node as its only voter, take the lock, say so, wait
/// for the SIGKILL.
#[tokio::test(flavor = "multi_thread")]
async fn holder_child() {
    let Ok(dir) = std::env::var("PROBE_DIR") else {
        return;
    };
    let raft: u16 = std::env::var("PROBE_RAFT").unwrap().parse().unwrap();
    let api: u16 = std::env::var("PROBE_API").unwrap().parse().unwrap();
    let client = hiqlite::start_node_with_cache::<Cache>(node_config(&dir, raft, api))
        .await
        .unwrap();
    client.wait_until_healthy_db().await;
    let _held = client.lock("guarded").await.unwrap();
    println!("@@ HELD");
    tokio::time::sleep(Duration::from_secs(600)).await;
}

/// A single voter cannot outlive its holder's process, so the dead holder is
/// a process that held the lock on a node that is then restarted: hiqlite
/// replays lock state from the cache log (045 D-22). A waiter queued on the
/// restarted node before the window has passed: is it woken?
#[tokio::test(flavor = "multi_thread")]
async fn a_lock_held_at_a_kill_is_taken_over_after_restart_and_the_queued_waiter_is_woken() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hiqlite");
    let (raft, api) = (free_port(), free_port());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "holder_child", "--nocapture", "--test-threads=1"])
        .env("PROBE_DIR", &dir)
        .env("PROBE_RAFT", raft.to_string())
        .env("PROBE_API", api.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let out = child.stdout.take().unwrap();
    let held = BufReader::new(out)
        .lines()
        .map_while(Result::ok)
        .any(|l| l.contains("@@ HELD"));
    assert!(held, "the child took the lock");
    child.kill().unwrap();
    child.wait().unwrap();
    // B-8 so the node starts (no auto-heal in this build).
    let sm = dir.join("state_machine");
    let aside = tmp.path().join("aside");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::rename(sm.join("db"), aside.join("db")).unwrap();
    std::fs::rename(sm.join("lock"), aside.join("lock")).unwrap();

    let client = hiqlite::start_node_with_cache::<Cache>(node_config(
        dir.to_str().unwrap(),
        raft,
        api,
    ))
    .await
    .unwrap();
    client.wait_until_healthy_db().await;
    let asked = Instant::now();
    let got = tokio::time::timeout(Duration::from_secs(90), client.lock("guarded")).await;
    eprintln!(
        "@@ dead holder after restart: queued waiter {} after {:?}",
        if got.is_ok() { "GRANTED" } else { "NOT woken" },
        asked.elapsed()
    );
    assert!(got.is_ok(), "the queued waiter was never woken");
    drop(got);
    client.shutdown().await.unwrap();
}
