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
    // Three outcomes, told apart: a grant, a lock error, or still waiting.
    let outcome = match &second {
        Ok(Ok(_)) => "GRANTED",
        Ok(Err(_)) => "FAILED with an error",
        Err(_) => "still waiting",
    };
    eprintln!(
        "@@ live holder: second asker after {:?}: {outcome}; holder still is_locked={}",
        asked.elapsed(),
        held.is_locked()
    );
    assert!(
        second.is_err(),
        "a live holder's lease was not kept from the second asker: {outcome}"
    );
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
    // Only a grant counts: a lock error is not a woken waiter.
    let outcome = match &got {
        Ok(Ok(_)) => "GRANTED",
        Ok(Err(_)) => "FAILED with an error",
        Err(_) => "NOT woken",
    };
    eprintln!(
        "@@ dead holder after restart: queued waiter {outcome} after {:?}",
        asked.elapsed()
    );
    assert!(
        matches!(got, Ok(Ok(_))),
        "the queued waiter was not granted the key: {outcome}"
    );
    drop(got);
    client.shutdown().await.unwrap();
}

/// Spec 053 B-15's holder-side deadline, on hiqlite 0.17.0's own types: the
/// holder's task hangs while its runtime (and so hiqlite's heartbeat) lives,
/// and a watchdog task that owns the `Lock` drops it at the deadline. Is the
/// key released, and is a waiter queued before the deadline woken? This is
/// the mechanism rahi's `Lease` would use; the fencing half (a hung holder's
/// later write refused) is rahi's `lease_fence` and is FR-012's to test.
#[tokio::test(flavor = "multi_thread")]
async fn a_watchdog_that_drops_a_hung_holders_lock_releases_the_key() {
    const DEADLINE: Duration = Duration::from_secs(4);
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

    let lock = client.lock("guarded").await.unwrap();
    let acquired = Instant::now();
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(lock)));

    // The watchdog: at the deadline, take the lock out of the shared slot
    // and drop it (hiqlite's Drop stops the heartbeat, then releases).
    let watchdog_slot = slot.clone();
    let watchdog = tokio::spawn(async move {
        tokio::time::sleep_until((acquired + DEADLINE).into()).await;
        let taken = watchdog_slot.lock().unwrap().take();
        drop(taken);
    });

    // The holder: hangs forever on a future that never completes, while the
    // runtime keeps running hiqlite's heartbeat task.
    let hung = tokio::spawn(async { std::future::pending::<()>().await });

    // A waiter queued well before the deadline. It is never abandoned: an
    // abandoned ask leaves a claim behind that costs the next waiter one
    // lease window (`an_abandoned_ask_delays_the_next_waiter`).
    tokio::time::sleep(Duration::from_secs(1)).await;
    let c = client.clone();
    let waiter = tokio::spawn(async move { (c.lock("guarded").await.unwrap(), Instant::now()) });

    // Past the server's own window (2 s debug), the live holder still has it.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!waiter.is_finished(), "the key was granted before the deadline");

    let (got, granted) = tokio::time::timeout(Duration::from_secs(20), waiter)
        .await
        .expect("the watchdog's drop did not release the key")
        .unwrap();
    let since_acquire = granted.duration_since(acquired);
    eprintln!(
        "@@ hung holder, deadline {DEADLINE:?}: queued waiter granted {since_acquire:?} after acquire"
    );
    assert!(since_acquire >= DEADLINE, "granted before the deadline");
    assert!(
        since_acquire < DEADLINE + Duration::from_secs(1),
        "the release was not prompt: the server's expiry, not the watchdog, freed the key"
    );
    assert!(!hung.is_finished(), "the holder was meant to still be hung");
    hung.abort();
    watchdog.await.unwrap();
    drop(got);
    client.shutdown().await.unwrap();
}

/// Does a `lock()` call that its caller abandons (a timeout drops the
/// future) leave a queued claim behind? The holder releases normally; the
/// waiter asks after the abandoned ask. If the abandoned ask is granted
/// first, nobody heartbeats it and the real waiter waits one lease window.
#[tokio::test(flavor = "multi_thread")]
async fn an_abandoned_ask_delays_the_next_waiter() {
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

    for abandon in [false, true] {
        let key = format!("guarded-{abandon}");
        let held = client.lock(key.clone()).await.unwrap();
        if abandon {
            let early =
                tokio::time::timeout(Duration::from_millis(200), client.lock(key.clone())).await;
            assert!(early.is_err());
        }
        let c = client.clone();
        let k = key.clone();
        let waiter = tokio::spawn(async move {
            let asked = Instant::now();
            let l = c.lock(k).await.unwrap();
            (asked, Instant::now(), l)
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        let released = Instant::now();
        drop(held);
        let (_, granted, l) = waiter.await.unwrap();
        eprintln!(
            "@@ abandoned ask before the waiter: {abandon}; waiter granted {:?} after the release",
            granted.duration_since(released)
        );
        drop(l);
    }
    client.shutdown().await.unwrap();
}
