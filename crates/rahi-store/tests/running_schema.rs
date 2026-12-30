//! Spec 075 B-1 to B-3, FR-002: a guarded handle writes only while the
//! store's recorded history is one its process may serve.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rahi_store::{
    Envelope, Migration, MigrationSet, Outbox, SchemaGuard, SetHistories, Statement, StoreHandle,
    TxnBuilder, Value, coordination_set,
};
use rahi_types::{Error, Revision};
use serde::Deserialize;

const INSERT: &str = "INSERT INTO notes (id) VALUES (?1)";

/// The rule of 036 B-8 and 046 B-10 over what a process carries. The
/// chassis's own judgement is `rahi_ops::migrate`'s, tested there; this crate
/// takes it as a function.
fn guard(carried: &[(&str, u32)]) -> SchemaGuard {
    let carried: BTreeMap<String, u32> = carried
        .iter()
        .map(|(set, last)| ((*set).to_owned(), *last))
        .collect();
    SchemaGuard::new(move |histories: &SetHistories| {
        for (set, rows) in histories {
            let last = carried.get(set.as_str()).copied().unwrap_or(0);
            if let Some(row) = rows.iter().find(|r| r.version > last && !r.is_additive()) {
                return Err(Error::Stale(format!("{set} is at {}", row.version)));
            }
        }
        Ok(())
    })
}

fn notes() -> Migration {
    Migration::new(1, "notes", "CREATE TABLE notes (id TEXT PRIMARY KEY)")
}

fn later(additive: bool) -> Migration {
    let m = Migration::new(2, "tags", "CREATE TABLE tags (id TEXT PRIMARY KEY)");
    if additive { m.additive() } else { m }
}

fn lib(versions: u32) -> MigrationSet {
    let migrations = (1..=versions)
        .map(|v| {
            Migration::new(
                v,
                format!("lib-{v}"),
                format!("CREATE TABLE lib_{v} (id TEXT)"),
            )
        })
        .collect();
    MigrationSet::new("lib", migrations).unwrap()
}

fn insert(id: &str) -> Statement {
    Statement::with_params(INSERT, vec![Value::from(id)])
}

async fn ids(store: &StoreHandle) -> Vec<String> {
    #[derive(Deserialize)]
    struct Row {
        id: String,
    }
    store
        .query_consistent::<Row>("SELECT id FROM notes ORDER BY id", vec![])
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.id)
        .collect()
}

fn stale<T: std::fmt::Debug>(answer: Result<T, Error>, says: &str) {
    match answer {
        Err(Error::Stale(message)) => assert!(message.contains(says), "{message}"),
        other => panic!("expected a refusal naming {says:?}, got {other:?}"),
    }
}

/// FR-002, in the three places a version can be recorded, for both writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_after_a_migration_that_is_not_additive_leaves_no_row() {
    type Carried = &'static [(&'static str, u32)];
    type Newer = (Vec<Migration>, Vec<MigrationSet>, &'static str);
    let cases: [(Carried, Vec<MigrationSet>, Newer); 3] = [
        (
            &[("app", 1)],
            vec![],
            (vec![notes(), later(false)], vec![], "app is at 2"),
        ),
        (
            &[("app", 1), ("lib", 1)],
            vec![lib(1)],
            (vec![notes()], vec![lib(2)], "lib is at 2"),
        ),
        (
            &[("app", 1)],
            vec![],
            (vec![notes()], vec![lib(1)], "lib is at 1"),
        ),
    ];
    for (carried, sets, (app, newer_sets, says)) in cases {
        let f = common::open().await;
        let newer = f.store.handle();
        newer.migrate_sets(&[notes()], &sets).await.unwrap();

        let older = newer.guarded(guard(carried));
        let written = older.execute(INSERT, vec![Value::from("a")]).await;
        assert_eq!(written.unwrap().rows_affected, 1);
        older.txn(vec![insert("b")]).await.unwrap();
        assert!(older.schema_refusal().is_none());

        newer.migrate_sets(&app, &newer_sets).await.unwrap();
        // One guard for each call, so that each is refused by the store and
        // not by the notice the other gave.
        for noticed in [false, true] {
            let by_execute = newer.guarded(guard(carried));
            let by_txn = newer.guarded(guard(carried));
            let (by_execute, by_txn) = if noticed {
                (&older, &older)
            } else {
                (&by_execute, &by_txn)
            };
            let answer = by_execute.execute(INSERT, vec![Value::from("c")]).await;
            stale(answer, says);
            stale(by_txn.txn(vec![insert("d"), insert("e")]).await, says);
            assert!(by_txn.schema_refusal().is_some());
        }
        assert_eq!(ids(&newer).await, ["a", "b"]);
        f.store.shutdown().await.unwrap();
    }
}

/// The refusal is the transaction's own: a handle that judged the store just
/// before the migration still commits nothing after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_txn_judged_before_the_migration_is_refused_after_it() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer.migrate(&[notes()]).await.unwrap();
    let older = newer.guarded(guard(&[("app", 1)]));
    older.txn(vec![insert("a")]).await.unwrap();
    newer.migrate(&[notes(), later(false)]).await.unwrap();
    stale(
        older.txn(vec![insert("b"), insert("c")]).await,
        "app is at 2",
    );
    assert_eq!(ids(&newer).await, ["a"]);
    // Every clone shares the notice, and a handle without a guard has none.
    assert!(older.clone().schema_refusal().is_some());
    newer.txn(vec![insert("d")]).await.unwrap();
    assert!(newer.schema_refusal().is_none());
    f.store.shutdown().await.unwrap();
}

/// B-7, and B-2's results: an additive migration is not seen by the caller.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_additive_migration_changes_nothing_for_a_writer() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer.migrate(&[notes()]).await.unwrap();
    let older = newer.guarded(guard(&[("app", 1)]));
    older.txn(vec![insert("a")]).await.unwrap();
    newer.migrate(&[notes(), later(true)]).await.unwrap();

    let results = older
        .txn(vec![
            insert("b"),
            Statement::new("UPDATE notes SET id = id"),
        ])
        .await
        .unwrap();
    let rows: Vec<u64> = results.iter().map(|r| r.rows_affected).collect();
    assert_eq!(rows, [1, 2], "the caller's statements only");
    assert_eq!(ids(&newer).await, ["a", "b"]);
    older.watch_schema().await;
    assert!(older.schema_refusal().is_none());
    f.store.shutdown().await.unwrap();
}

/// A guard changes no error a caller could already meet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_statement_fails_as_it_did_without_a_guard() {
    let f = common::open().await;
    let plain = f.store.handle();
    plain.migrate(&[notes()]).await.unwrap();
    let guarded = plain.guarded(guard(&[("app", 1)]));
    guarded.txn(vec![insert("a")]).await.unwrap();
    for sql in [INSERT, "INSERT INTO nowhere (id) VALUES (?1)", "INSRT ?1"] {
        let values = || vec![Value::from("a")];
        let a = plain.execute(sql, values()).await.unwrap_err();
        let b = guarded.execute(sql, values()).await.unwrap_err();
        assert_eq!(a.kind(), b.kind(), "{sql}: {a} / {b}");
        let statement = || vec![Statement::with_params(sql, values())];
        let a = plain.txn(statement()).await.unwrap_err();
        let b = guarded.txn(statement()).await.unwrap_err();
        assert_eq!(a, b);
    }
    assert!(matches!(
        guarded.txn(vec![]).await,
        Err(Error::Validation(_))
    ));
    assert!(guarded.schema_refusal().is_none());
    f.store.shutdown().await.unwrap();
}

/// A store no migration has touched has neither table, and one an earlier
/// release migrated has no `schema_set_version`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_without_the_version_tables_is_written_until_they_say_no() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer
        .execute("CREATE TABLE notes (id TEXT PRIMARY KEY)", vec![])
        .await
        .unwrap();
    let older = newer.guarded(guard(&[]));
    older.txn(vec![insert("a")]).await.unwrap();
    older.watch_schema().await;
    assert!(older.schema_refusal().is_none(), "no table is no answer");

    newer.migrate(&[]).await.unwrap();
    newer
        .execute("DROP TABLE schema_set_version", vec![])
        .await
        .unwrap();
    older.txn(vec![insert("b")]).await.unwrap();

    newer.migrate_sets(&[], &[lib(1)]).await.unwrap();
    stale(older.txn(vec![insert("c")]).await, "lib is at 1");
    assert_eq!(ids(&newer).await, ["a", "b"]);
    f.store.shutdown().await.unwrap();
}

/// A row written before spec 036 does not say it is additive.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_that_does_not_say_it_is_additive_is_not() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer.migrate(&[notes()]).await.unwrap();
    let older = newer.guarded(guard(&[("app", 1)]));
    newer
        .execute(
            "INSERT INTO schema_version (version, name) VALUES (2, 'undeclared')",
            vec![],
        )
        .await
        .unwrap();
    stale(older.txn(vec![insert("a")]).await, "app is at 2");
    f.store.shutdown().await.unwrap();
}

/// Every other write a cell can make goes through the same two calls, and
/// each keeps the refusal's kind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leases_the_outbox_and_migrations_are_refused_too() {
    let f = common::open().await;
    let newer = f.store.handle();
    let fenced = Migration::new(
        1,
        "notes",
        "CREATE TABLE notes (id TEXT PRIMARY KEY, fence INTEGER NOT NULL DEFAULT 0)",
    );
    let sets = [coordination_set()];
    newer
        .migrate_sets(std::slice::from_ref(&fenced), &sets)
        .await
        .unwrap();
    let carried = [("app", 1), ("rahi.coordination", 1)];
    let older = newer.guarded(guard(&carried));
    older.txn(vec![insert("a")]).await.unwrap();
    let lease = older.lease("job").await.unwrap();
    let mut staged = TxnBuilder::new();
    Outbox::stage(
        &mut staged,
        &Envelope::new("note", None, "a", Revision::new(1)),
    );
    older.txn(staged.into_statements()).await.unwrap();

    newer
        .migrate_sets(&[fenced.clone(), later(false)], &sets)
        .await
        .unwrap();
    let says = "app is at 2";
    let update = || vec![Statement::new("UPDATE notes SET id = 'b' WHERE id = 'a'")];
    for older in [&newer.guarded(guard(&carried)), &older] {
        stale(older.fenced_txn(&lease, update()).await, says);
    }
    stale(
        Outbox::drain(&newer.guarded(guard(&carried)), 10).await,
        says,
    );
    stale(
        newer
            .guarded(guard(&carried))
            .lease("other")
            .await
            .map(|_| ()),
        says,
    );
    let own = [
        fenced,
        Migration::new(3, "own", "CREATE TABLE own (id TEXT)"),
    ];
    stale(newer.guarded(guard(&carried)).migrate(&own).await, says);
    stale(
        newer
            .guarded(guard(&carried))
            .migrate_sets(&own, &sets)
            .await,
        says,
    );
    assert_eq!(ids(&newer).await, ["a"]);
    lease.release().await;
    f.store.shutdown().await.unwrap();
}

/// B-3: a process that writes nothing notices from its own replica, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_watch_notices_without_a_write() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer.migrate(&[notes()]).await.unwrap();
    let older = newer.guarded(guard(&[("app", 1)]));
    older.watch_schema().await;
    assert!(older.schema_refusal().is_none());
    let told = {
        let older = older.clone();
        tokio::spawn(async move { older.schema_refused().await })
    };
    newer.migrate(&[notes(), later(false)]).await.unwrap();
    older.watch_schema().await;
    stale::<()>(Err(told.await.unwrap()), "app is at 2");

    // A later answer that says nothing does not withdraw it.
    newer
        .execute("DELETE FROM schema_version WHERE version = 2", vec![])
        .await
        .unwrap();
    older.watch_schema().await;
    stale(older.txn(vec![insert("a")]).await, "app is at 2");
    f.store.shutdown().await.unwrap();
}

/// B-3: without the baseline row the read is no answer, whatever else it has.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_without_the_baseline_row_is_no_answer() {
    let f = common::open().await;
    let newer = f.store.handle();
    newer.migrate(&[notes(), later(false)]).await.unwrap();
    newer
        .execute("DELETE FROM schema_version WHERE version = 0", vec![])
        .await
        .unwrap();
    let older = newer.guarded(guard(&[("app", 1)]));
    older.watch_schema().await;
    assert!(older.schema_refusal().is_none());
    f.store.shutdown().await.unwrap();
}

/// FR-003: what the check adds to one write. Run by hand, in release:
/// `cargo test --release -p rahi-store --test running_schema -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a measurement, not a check"]
async fn measure_the_cost_of_the_check() {
    const ROUNDS: usize = 2_000;
    let f = common::open().await;
    let plain = f.store.handle();
    // A long history: 60 app versions and 20 of a set.
    let app: Vec<Migration> =
        std::iter::once(notes())
            .chain((2..=60).map(|v| {
                Migration::new(v, format!("m{v}"), format!("CREATE TABLE m_{v} (id TEXT)"))
            }))
            .collect();
    plain.migrate_sets(&app, &[lib(20)]).await.unwrap();
    let guarded = plain.guarded(guard(&[("app", 60), ("lib", 20)]));
    let mut took: [Vec<Duration>; 2] = [Vec::new(), Vec::new()];
    // Alternating, so drift in the disk falls on both alike.
    for n in 0..ROUNDS {
        for (which, store) in [&plain, &guarded].into_iter().enumerate() {
            let started = Instant::now();
            store
                .execute(INSERT, vec![Value::from(format!("{which}-{n}"))])
                .await
                .unwrap();
            took[which].push(started.elapsed());
        }
    }
    for (name, took) in ["plain", "guarded"].iter().zip(&mut took) {
        took.sort();
        println!(
            "{name}: p50 {:?}, p95 {:?}, mean {:?}",
            took[ROUNDS / 2],
            took[ROUNDS * 95 / 100],
            took.iter().sum::<Duration>() / u32::try_from(ROUNDS).unwrap()
        );
    }
    f.store.shutdown().await.unwrap();
}
