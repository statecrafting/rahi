//! spec 012 B-6: the cache group is derived state, and this file pins what
//! "derived" actually costs with hiqlite 0.14.
//!
//! B-6 as first written expected a restart to clear the cache, and was
//! amended on 2026-09-12 (spec 012 D-10) because it does not: hiqlite persists
//! the cache Raft log under `data_dir` and replays it at startup, so a KV
//! value and a counter both outlive the process (spec 012 D-6). What makes
//! the group unfit for durable state is everything else about it: entries
//! expire on their own TTL, a cleared cache is gone, a restore resets the
//! cluster, and nothing in it is written by the transaction that decided
//! anything. The assertions below record hiqlite's real behaviour so an
//! upgrade that changes it is caught here rather than inside a controller.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::time::Duration;

use rahi_store::{Store, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Session {
    sub: String,
}

#[derive(Debug, Deserialize)]
struct Count {
    n: i64,
}

fn session(sub: &str) -> Session {
    Session {
        sub: sub.to_owned(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cached_value_expires_and_can_be_deleted() {
    let f = common::open().await;
    let store = f.store.handle();

    store
        .kv_put("hello:s-1", &session("s-1"), None)
        .await
        .unwrap();
    assert_eq!(
        store.kv_get::<Session>("hello:s-1").await.unwrap(),
        Some(session("s-1"))
    );
    store.kv_del("hello:s-1").await.unwrap();
    assert_eq!(store.kv_get::<Session>("hello:s-1").await.unwrap(), None);

    store
        .kv_put("hello:s-2", &session("s-2"), Some(1))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        store.kv_get::<Session>("hello:s-2").await.unwrap(),
        None,
        "a value with a TTL is gone when it expires, which is why it is not a record"
    );

    assert_eq!(store.counter_get("rate:s-1").await.unwrap(), None);
    assert_eq!(store.counter_add("rate:s-1", 2).await.unwrap(), 2);
    assert_eq!(store.counter_add("rate:s-1", 1).await.unwrap(), 3);
    assert_eq!(store.counter_get("rate:s-1").await.unwrap(), Some(3));

    f.store.shutdown().await.unwrap();
}

/// The SQL group is durable. The cache group is replayed, which is not the
/// same thing and is not something an application may lean on: see this
/// file's header and spec 012 D-6.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restart_keeps_the_sql_group_and_replays_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = common::config(&dir.path().join("hiqlite"));

    let store = Store::open(&cfg).await.unwrap();
    let handle = store.handle();
    handle
        .execute("CREATE TABLE durable (id INTEGER PRIMARY KEY)", vec![])
        .await
        .unwrap();
    handle
        .execute(
            "INSERT INTO durable (id) VALUES ($1)",
            vec![Value::from(1i64)],
        )
        .await
        .unwrap();
    handle
        .kv_put("hello:s-1", &session("s-1"), None)
        .await
        .unwrap();
    handle
        .kv_put("hello:s-2", &session("s-2"), None)
        .await
        .unwrap();
    handle.kv_del("hello:s-2").await.unwrap();
    handle.counter_add("rate:s-1", 3).await.unwrap();

    store.shutdown().await.unwrap();
    drop(store);

    let store = Store::open(&cfg).await.unwrap();
    let handle = store.handle();
    let rows: Vec<Count> = handle
        .query("SELECT COUNT(*) AS n FROM durable", vec![])
        .await
        .unwrap();
    assert_eq!(rows[0].n, 1, "the SQL group is durable");
    assert_eq!(
        handle.kv_get::<Session>("hello:s-1").await.unwrap(),
        Some(session("s-1")),
        "hiqlite 0.14 replays the cache log at startup: B-6's restart is not the eviction"
    );
    assert_eq!(
        handle.kv_get::<Session>("hello:s-2").await.unwrap(),
        None,
        "the replay honours the delete"
    );
    assert_eq!(
        handle.counter_get("rate:s-1").await.unwrap(),
        Some(3),
        "counters are replayed with the rest of the cache log"
    );

    store.shutdown().await.unwrap();
}

/// spec 012 D-11 / spec 051 D-8: a principal with no `email` claim is cached
/// and read back. `rahi_types::Principal.email` is omitted on the wire when
/// absent (`skip_serializing_if`), which a positional codec cannot survive:
/// the read used to panic `capacity overflow`. The self-describing cache form
/// round-trips it, present or absent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_principal_with_no_email_round_trips_through_the_cache() {
    use std::collections::BTreeSet;

    use rahi_types::{Email, Principal, Sub, UnixSeconds};

    let f = common::open().await;
    let store = f.store.handle();

    let no_email = Principal {
        sub: Sub::new("s-no-email"),
        email: None,
        email_verified: false,
        roles: BTreeSet::new(),
        issued_at: UnixSeconds::new(0),
    };
    store.kv_put("session:none", &no_email, None).await.unwrap();
    assert_eq!(
        store.kv_get::<Principal>("session:none").await.unwrap(),
        Some(no_email),
        "a principal with no email claim reads back instead of panicking"
    );

    let with_email = Principal {
        sub: Sub::new("s-email"),
        email: Some(Email::new("a@example.com")),
        email_verified: true,
        roles: BTreeSet::new(),
        issued_at: UnixSeconds::new(1),
    };
    store
        .kv_put("session:some", &with_email, None)
        .await
        .unwrap();
    assert_eq!(
        store.kv_get::<Principal>("session:some").await.unwrap(),
        Some(with_email),
        "a principal with an email claim round-trips too"
    );
}

/// spec 012 D-12: a value is stored under a reserved key, deleting removes it,
/// and a caller key that already carries the reserved prefix is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_reserved_key_round_trips_deletes_and_refuses_its_own_prefix() {
    let f = common::open().await;
    let store = f.store.handle();

    store
        .kv_put("session:z", &session("z"), None)
        .await
        .unwrap();
    assert_eq!(
        store.kv_get::<Session>("session:z").await.unwrap(),
        Some(session("z"))
    );
    store.kv_del("session:z").await.unwrap();
    assert_eq!(store.kv_get::<Session>("session:z").await.unwrap(), None);
    // Deleting an absent value is still not an error: both the reserved and
    // the bare key are attempted.
    store.kv_del("session:z").await.unwrap();

    // A caller key that already begins with the reserved prefix is refused on
    // every operation, so it can never share a name with a value a build
    // before this form stored under a bare key.
    for op in ["put", "get", "del"] {
        let err = match op {
            "put" => store.kv_put("kv.json1:x", &session("x"), None).await,
            "get" => store.kv_get::<Session>("kv.json1:x").await.map(|_| ()),
            _ => store.kv_del("kv.json1:x").await,
        }
        .expect_err("a reserved-prefix key is refused");
        assert!(
            matches!(err, rahi_types::Error::Integrity(_)),
            "{op}: {err:?}"
        );
    }
}

/// spec 012 D-12: bytes a build before the self-describing form wrote under
/// the bare key are never what `kv_get` returns for that caller key, and
/// `kv_del` removes the bare key as well, so a value deleted after the change
/// cannot reappear under the other name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bare_key_value_is_never_returned_and_del_removes_it() {
    let f = common::open().await;
    let store = f.store.handle();

    // A build before this form stored under the bare key. The exact bytes do
    // not matter; here they are arbitrary and would not decode as a Session.
    store
        .kv_put_bare_bytes_for_test("session:z", vec![0xff; 16])
        .await
        .unwrap();
    assert!(
        store
            .kv_get_bare_bytes_for_test("session:z")
            .await
            .unwrap()
            .is_some(),
        "the bare value is present to begin with"
    );

    // This build reads the reserved key, so it never returns the bare value.
    assert_eq!(
        store.kv_get::<Session>("session:z").await.unwrap(),
        None,
        "a value under the bare key is not returned for the caller key"
    );

    // This build's own value coexists under the reserved key.
    store
        .kv_put("session:z", &session("z"), None)
        .await
        .unwrap();
    assert_eq!(
        store.kv_get::<Session>("session:z").await.unwrap(),
        Some(session("z"))
    );

    // Deleting removes both names: the reserved value and the bare value.
    store.kv_del("session:z").await.unwrap();
    assert_eq!(store.kv_get::<Session>("session:z").await.unwrap(), None);
    assert_eq!(
        store.kv_get_bare_bytes_for_test("session:z").await.unwrap(),
        None,
        "kv_del removed the bare key as well"
    );
}
