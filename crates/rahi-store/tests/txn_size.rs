//! spec 064: a transaction whose encoded entry would exceed the bound is
//! refused before it reaches the engine, and the store keeps serving.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use rahi_store::{MAX_TRANSACTION_BYTES, Statement, Value, encoded_size};
use rahi_types::Error;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Count {
    n: i64,
}

const BLOB: usize = 64 * 1024;

fn batch(count: usize, start_id: i64) -> Vec<Statement> {
    (0..count)
        .map(|i| {
            Statement::with_params(
                "INSERT INTO t (id, v) VALUES ($1, $2)",
                vec![
                    Value::from(start_id + i as i64),
                    Value::from(vec![0u8; BLOB]),
                ],
            )
        })
        .collect()
}

async fn count(store: &rahi_store::StoreHandle) -> i64 {
    store
        .query::<Count>("SELECT COUNT(*) AS n FROM t", vec![])
        .await
        .unwrap()[0]
        .n
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_oversized_transaction_is_refused_and_the_store_keeps_serving() {
    let f = common::open().await;
    let store = f.store.handle();
    store
        .execute(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, v BLOB NOT NULL)",
            vec![],
        )
        .await
        .unwrap();

    // The largest batch within the bound, and the first batch over it.
    let mut k = 1usize;
    while encoded_size(&batch(k, 1)) <= MAX_TRANSACTION_BYTES {
        k += 1;
    }
    let k_over = k;
    let k_ok = k - 1;
    assert!(encoded_size(&batch(k_ok, 1)) <= MAX_TRANSACTION_BYTES);
    assert!(encoded_size(&batch(k_over, 1)) > MAX_TRANSACTION_BYTES);

    // At the bound: the engine accepts it, proving the bound sits below the
    // file-size cliff rather than at it.
    store
        .txn(batch(k_ok, 1))
        .await
        .expect("the at-bound batch commits");
    assert_eq!(count(&store).await, k_ok as i64);

    // Over the bound: refused before the engine, with a stable error, and
    // nothing is written.
    let err = store.txn(batch(k_over, 10_000)).await.unwrap_err();
    match &err {
        Error::Validation(msg) => assert!(
            msg.contains("exceeds") && msg.contains("limit"),
            "unexpected message: {msg}"
        ),
        other => panic!("expected Error::Validation, got {other:?}"),
    }
    assert_eq!(
        count(&store).await,
        k_ok as i64,
        "the refused batch wrote nothing"
    );

    // The store still serves: a normal write and a read both succeed.
    store
        .txn(vec![Statement::with_params(
            "INSERT INTO t (id, v) VALUES ($1, $2)",
            vec![Value::from(999_999i64), Value::from(vec![1u8; 8])],
        )])
        .await
        .expect("a normal write after a refusal still commits");
    assert_eq!(count(&store).await, k_ok as i64 + 1);

    // A single oversized `execute` is refused the same way.
    let big = "x".repeat(MAX_TRANSACTION_BYTES + 1);
    let err = store.execute(big, vec![]).await.unwrap_err();
    assert!(matches!(err, Error::Validation(_)));
}
