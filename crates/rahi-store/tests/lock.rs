//! spec 012 FR-001 and FR-002: the lease, its fencing token, and the batch
//! a superseded holder cannot land.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rahi_store::{Migration, Statement, StoreHandle, Value, coordination_migration};
use rahi_types::Error;
use serde::Deserialize;

const GUARDED: &str = "CREATE TABLE guarded (\
    id INTEGER PRIMARY KEY, \
    v TEXT NOT NULL, \
    fence INTEGER NOT NULL DEFAULT 0)";

const UPDATE: &str = "UPDATE guarded SET v = $1 WHERE id = $2";

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Row {
    id: i64,
    v: String,
    fence: i64,
}

async fn prepare(store: &StoreHandle) {
    store
        .migrate(&[
            coordination_migration(1),
            Migration::new(2, "guarded", GUARDED),
        ])
        .await
        .unwrap();
    store
        .txn(vec![
            Statement::with_params(
                "INSERT INTO guarded (id, v) VALUES ($1, $2)",
                vec![Value::from(1i64), Value::from("first")],
            ),
            Statement::with_params(
                "INSERT INTO guarded (id, v) VALUES ($1, $2)",
                vec![Value::from(2i64), Value::from("second")],
            ),
        ])
        .await
        .unwrap();
}

async fn rows(store: &StoreHandle) -> Vec<Row> {
    store
        .query("SELECT id, v, fence FROM guarded ORDER BY id", vec![])
        .await
        .unwrap()
}

/// FR-001, the release half: the second lease waits for the first, and the
/// token it is minted is strictly greater.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_lease_on_one_key_waits_for_the_first_and_gets_a_higher_token() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    let first = store.lease("guarded").await.unwrap();
    let first_token = first.token;

    let acquired = Arc::new(AtomicBool::new(false));
    let waiter = tokio::spawn({
        let store = store.clone();
        let acquired = Arc::clone(&acquired);
        async move {
            let second = store.lease("guarded").await.unwrap();
            acquired.store(true, Ordering::SeqCst);
            second
        }
    });

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !acquired.load(Ordering::SeqCst),
        "the second lease waits while the first is held"
    );

    first.release().await;
    let second = tokio::time::timeout(Duration::from_secs(5), waiter)
        .await
        .expect("the release wakes the waiter")
        .unwrap();
    assert!(
        second.token > first_token,
        "tokens are strictly increasing: {:?} then {:?}",
        first_token,
        second.token
    );

    second.release().await;
    f.store.shutdown().await.unwrap();
}

/// D-15: a lease whose taking timed out is not taken. Its ask stays queued,
/// is granted once the holder releases, and is given back at once, so the
/// next caller gets the key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lease_that_timed_out_is_given_back_when_it_is_granted() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    let first = store.lease("guarded").await.unwrap();
    let err = store
        .with_wait_limit(Duration::from_secs(1))
        .lease("guarded")
        .await
        .expect_err("the key is held");
    assert!(rahi_store::is_timeout(&err), "{err}");
    assert!(first.is_held(), "the holder is not disturbed");

    first.release().await;
    let next = tokio::time::timeout(Duration::from_secs(20), store.lease("guarded"))
        .await
        .expect("the abandoned ask does not keep the key")
        .unwrap();
    assert!(next.is_held());
    next.release().await;
    f.store.shutdown().await.unwrap();
}

/// FR-002: a stale token affects no row and is a conflict; a fresh one lands
/// and records itself in the row's `fence` column.
///
/// The takeover is simulated by minting a newer token for the key directly,
/// which is exactly what a second acquisition does, so the assertion is about
/// the fencing predicate and not about the ten-second TTL (which
/// `a_lease_that_outlives_its_ttl_...` covers).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_token_affects_no_row_and_a_fresh_one_succeeds() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    let lease = store.lease("guarded").await.unwrap();
    let results = store
        .fenced_txn(
            &lease,
            vec![Statement::with_params(
                UPDATE,
                vec![Value::from("held"), Value::from(1i64)],
            )],
        )
        .await
        .expect("a fresh token succeeds");
    assert_eq!(results.len(), 1, "the guard's result is not the caller's");
    assert_eq!(results[0].rows_affected, 1);
    let after_fresh = rows(&store).await;
    assert_eq!(after_fresh[0].v, "held");
    assert_eq!(
        after_fresh[0].fence,
        i64::try_from(lease.token.get()).unwrap(),
        "the row records the lease that wrote it"
    );

    store
        .execute(
            "UPDATE lease_fence SET token = token + 1 WHERE lease_key = $1",
            vec![Value::from("guarded")],
        )
        .await
        .unwrap();

    let err = store
        .fenced_txn(
            &lease,
            vec![
                Statement::with_params(UPDATE, vec![Value::from("zombie"), Value::from(1i64)]),
                Statement::with_params(UPDATE, vec![Value::from("zombie"), Value::from(2i64)]),
            ],
        )
        .await
        .expect_err("a superseded lease cannot write");
    assert!(matches!(err, Error::Conflict(_)), "{err}");
    assert_eq!(
        rows(&store).await,
        after_fresh,
        "the whole batch rolled back: no row from it landed"
    );

    f.store.shutdown().await.unwrap();
}

/// hiqlite's lease window for a holder whose heartbeat stopped, plus its
/// leader's one-second sweep (spec 053 B-15): 2 s with `debug_assertions`,
/// as the test profile builds hiqlite, and 10 s without.
const DEAD_HOLDER_WINDOW: Duration = if cfg!(debug_assertions) {
    Duration::from_secs(3)
} else {
    Duration::from_secs(11)
};

/// Spec 053 FR-011 (replacing 012 FR-001's TTL takeover): a holder whose
/// task hangs while its runtime heartbeats loses the key at its deadline. A
/// waiter queued before the deadline is granted the key within one second of
/// it with a strictly greater token, the hung holder's `is_held()` is false,
/// and its next `fenced_txn` is refused with `Conflict`.
///
/// This test spends ten seconds by design: the deadline is fixed (B-15).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hung_holder_loses_the_key_at_its_deadline() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    // hiqlite starts the deadline somewhere inside this call: `asked` is
    // before it and `acquired` after it, so each bound below is measured
    // from the side that cannot make it pass early (053 D-29).
    let asked = tokio::time::Instant::now();
    let hung = store.lease("guarded").await.unwrap();
    let acquired = tokio::time::Instant::now();
    assert!(hung.is_held());
    tokio::time::sleep(Duration::from_secs(1)).await;

    let waiter = {
        let store = store.clone();
        tokio::spawn(async move { store.lease("guarded").await })
    };
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(
        !waiter.is_finished(),
        "the heartbeat keeps a live holder's key past hiqlite's own window"
    );
    assert!(hung.is_held(), "the holder is still inside its deadline");

    let fresh = tokio::time::timeout(Duration::from_secs(15), waiter)
        .await
        .expect("the waiter is granted the key")
        .unwrap()
        .unwrap();
    let (since_asked, waited) = (asked.elapsed(), acquired.elapsed());
    let deadline = Duration::from_secs(rahi_store::LEASE_TTL_SECONDS);
    assert!(
        since_asked >= deadline && waited <= deadline + Duration::from_secs(1),
        "granted {since_asked:?} after the hung holder asked and {waited:?} after it \
         acquired; its deadline is {deadline:?}"
    );
    assert!(
        fresh.token > hung.token,
        "tokens are strictly increasing across a deadline: {:?} then {:?}",
        hung.token,
        fresh.token
    );
    assert!(!hung.is_held(), "the hung holder knows it lost the key");

    store
        .fenced_txn(
            &fresh,
            vec![Statement::with_params(
                UPDATE,
                vec![Value::from("fresh"), Value::from(1i64)],
            )],
        )
        .await
        .expect("the new holder writes");
    let err = store
        .fenced_txn(
            &hung,
            vec![Statement::with_params(
                UPDATE,
                vec![Value::from("hung"), Value::from(1i64)],
            )],
        )
        .await
        .expect_err("the superseded holder cannot write");
    assert!(matches!(err, Error::Conflict(_)), "{err}");
    assert_eq!(rows(&store).await[0].v, "fresh");

    drop(hung);
    fresh.release().await;
    f.store.shutdown().await.unwrap();
}

/// Spec 053 FR-011: a holder that releases before its deadline hands over at
/// once, and its watchdog does not fire later against the next holder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_release_before_the_deadline_hands_over_at_once() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    let first = store.lease("guarded").await.unwrap();
    let first_acquired = tokio::time::Instant::now();
    let waiter = {
        let store = store.clone();
        tokio::spawn(async move { store.lease("guarded").await })
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    let released = tokio::time::Instant::now();
    first.release().await;
    let second = tokio::time::timeout(Duration::from_secs(5), waiter)
        .await
        .expect("the waiter is granted the key")
        .unwrap()
        .unwrap();
    assert!(
        released.elapsed() <= Duration::from_secs(1),
        "handed over {:?} after the release",
        released.elapsed()
    );

    // Past the first holder's deadline, and before the second's (about 12 s
    // after the first acquired), the second still holds the key and a third
    // asker is not granted it.
    tokio::time::sleep_until(first_acquired + Duration::from_millis(10_500)).await;
    assert!(second.is_held(), "the first lease's watchdog did not fire");
    let third = tokio::time::timeout(Duration::from_millis(500), store.lease("guarded")).await;
    assert!(third.is_err(), "the key is still the second holder's");

    second.release().await;
    f.store.shutdown().await.unwrap();
}

/// Spec 053 FR-011: a `lease` future dropped while it is queued does not
/// delay the next waiter past one second after the release.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_abandoned_ask_does_not_delay_the_next_waiter() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;

    let holder = store.lease("guarded").await.unwrap();
    let abandoned = tokio::time::timeout(Duration::from_millis(200), store.lease("guarded")).await;
    assert!(abandoned.is_err(), "the ask was queued, then given up");

    let waiter = {
        let store = store.clone();
        tokio::spawn(async move { store.lease("guarded").await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let released = tokio::time::Instant::now();
    holder.release().await;
    let next = tokio::time::timeout(Duration::from_secs(15), waiter)
        .await
        .expect("the waiter is granted the key")
        .unwrap()
        .unwrap();
    assert!(
        released.elapsed() <= Duration::from_secs(1),
        "the waiter was granted the key {:?} after the release",
        released.elapsed()
    );

    next.release().await;
    f.store.shutdown().await.unwrap();
}

/// The environment variable that turns this test binary into the holder
/// process [`a_killed_holder_is_superseded_within_the_window`] kills.
const CHILD_ENV: &str = "RAHI_LOCK_TEST_CHILD";

/// The child half: attach to the parent's node, take the lease, say so, and
/// hold it until killed. Ignored unless the parent runs it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "run only as the child process of a_killed_holder_is_superseded_within_the_window"]
async fn child_holds_the_lease_until_killed() {
    let Ok(spec) = std::env::var(CHILD_ENV) else {
        return;
    };
    let mut parts = spec.split('|');
    let data_dir = std::path::PathBuf::from(parts.next().unwrap());
    let mut cfg = common::config(&data_dir);
    cfg.raft_addr = parts.next().unwrap().parse().unwrap();
    cfg.api_addr = parts.next().unwrap().parse().unwrap();
    cfg.nodes = vec![rahi_store::Peer {
        id: 1,
        raft_addr: cfg.raft_addr.to_string(),
        api_addr: cfg.api_addr.to_string(),
    }];
    let store = tokio::time::timeout(Duration::from_secs(20), rahi_store::Store::connect(&cfg))
        .await
        .expect("attach answers within 20 s")
        .unwrap();
    let lease = tokio::time::timeout(Duration::from_secs(20), store.handle().lease("guarded"))
        .await
        .expect("the lease is granted within 20 s")
        .unwrap();
    println!("HELD {}", lease.token.get());
    std::future::pending::<()>().await;
}

/// Spec 053 FR-011: a holder whose process is killed is superseded within
/// hiqlite's lease window plus the sweep plus one second.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_killed_holder_is_superseded_within_the_window() {
    use std::io::BufRead;

    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;
    let cfg = f.store.config();

    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_holds_the_lease_until_killed",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(
            CHILD_ENV,
            format!(
                "{}|{}|{}",
                cfg.data_dir.display(),
                cfg.raft_addr,
                cfg.api_addr
            ),
        )
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let held: u64 = tokio::task::spawn_blocking(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            // libtest prints the test's name before its output on one line.
            let line = line.unwrap();
            if let Some((_, token)) = line.split_once("HELD ") {
                return token.trim().parse().unwrap();
            }
        }
        panic!("the child ended without taking the lease");
    })
    .await
    .unwrap();

    child.kill().unwrap();
    child.wait().unwrap();
    let killed = tokio::time::Instant::now();
    let next = tokio::time::timeout(
        DEAD_HOLDER_WINDOW + Duration::from_secs(5),
        store.lease("guarded"),
    )
    .await
    .expect("the dead holder's key is freed")
    .unwrap();
    assert!(
        killed.elapsed() <= DEAD_HOLDER_WINDOW + Duration::from_secs(1),
        "superseded {:?} after the kill; the window is {DEAD_HOLDER_WINDOW:?}",
        killed.elapsed()
    );
    assert!(next.token.get() > held, "{held} then {:?}", next.token);

    next.release().await;
    f.store.shutdown().await.unwrap();
}

/// A batch under a lease is still a batch: a failing statement takes the rest
/// of it down, and the guard does not turn a caller's own conflict into a
/// fencing conflict.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failing_statement_rolls_the_fenced_batch_back() {
    let f = common::open().await;
    let store = f.store.handle();
    prepare(&store).await;
    let before = rows(&store).await;

    let lease = store.lease("guarded").await.unwrap();
    let err = store
        .fenced_txn(
            &lease,
            vec![
                Statement::with_params(UPDATE, vec![Value::from("held"), Value::from(1i64)]),
                Statement::new("UPDATE guarded SET v = NULL WHERE id = 2"),
            ],
        )
        .await
        .expect_err("a NOT NULL violation fails the batch");
    assert!(
        matches!(err, Error::Conflict(_) | Error::Validation(_)),
        "{err}"
    );
    assert_eq!(rows(&store).await, before, "the batch rolled back whole");

    let err = store.fenced_txn(&lease, vec![]).await.unwrap_err();
    assert!(matches!(err, Error::Validation(_)), "{err}");

    lease.release().await;
    f.store.shutdown().await.unwrap();
}
