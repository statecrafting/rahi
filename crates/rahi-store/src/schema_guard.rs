//! The check a running process makes on the schema it writes to (spec 075).
//!
//! A [`SchemaGuard`] holds the judgement `serve` made when it started and
//! keeps asking it. The judgement itself is the caller's function over the
//! recorded histories; nothing here knows the rule.
//!
//! Each write through a guarded handle carries one statement of its own,
//! first in its transaction, which fails unless the recorded history is as
//! long as the one last judged. Recorded versions are only ever added, so an
//! equal length is the same history. When the statement fails, the whole
//! transaction is rolled back, the history is read and judged again, and the
//! write is submitted again or refused.

use std::sync::{Arc, PoisonError, RwLock};

use rahi_types::Error;
use serde::Deserialize;
use tokio::sync::watch;

use crate::migrate::BASELINE_VERSION;
use crate::migration_set::{SetHistories, SetName};
use crate::query::Value;
use crate::store::StoreHandle;
use crate::txn::Statement;

/// A table that never holds a row: its one column refuses the only value
/// ever offered, which is how the check fails a transaction. Created with the
/// chassis's own tables when the node opens.
pub(crate) const GUARD_TABLE_SQL: &str =
    "CREATE TABLE IF NOT EXISTS rahi_schema_guard (refused INTEGER NOT NULL)";

/// What SQLite says when, and only when, the check failed.
const REFUSED: &str = "NOT NULL constraint failed: rahi_schema_guard.refused";

const TABLES_SQL: &str = "SELECT name FROM sqlite_master WHERE type = 'table' \
     AND name IN ('schema_version', 'schema_set_version')";

/// How often one write is submitted while the history keeps moving.
const ATTEMPTS: usize = 8;

type Judge = dyn Fn(&SetHistories) -> Result<(), Error> + Send + Sync;

/// The judgement a guarded [`StoreHandle`] asks on every write, and the
/// notice it gives once. Clones share both.
#[derive(Clone)]
pub struct SchemaGuard {
    inner: Arc<Inner>,
}

struct Inner {
    judge: Box<Judge>,
    /// The check for the history last judged servable.
    check: RwLock<Option<Statement>>,
    refused: watch::Sender<Option<Error>>,
}

impl std::fmt::Debug for SchemaGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaGuard")
            .field("refused", &self.refusal())
            .finish_non_exhaustive()
    }
}

impl SchemaGuard {
    /// A guard that asks `judge` whether a history may be served. Its error
    /// is what a refused write returns.
    #[must_use]
    pub fn new<F>(judge: F) -> Self
    where
        F: Fn(&SetHistories) -> Result<(), Error> + Send + Sync + 'static,
    {
        Self {
            inner: Arc::new(Inner {
                judge: Box::new(judge),
                check: RwLock::new(None),
                refused: watch::Sender::new(None),
            }),
        }
    }

    fn refusal(&self) -> Option<Error> {
        self.inner.refused.borrow().clone()
    }

    async fn refused(&self) -> Error {
        let mut told = self.inner.refused.subscribe();
        loop {
            if let Some(err) = told.borrow_and_update().clone() {
                return err;
            }
            if told.changed().await.is_err() {
                // The sender lives in `self`, so this is not reached.
                std::future::pending::<()>().await;
            }
        }
    }

    /// Ask the judgement. The first refusal is the notice, and it stands.
    ///
    /// # Errors
    ///
    /// The judgement's own refusal of `histories`.
    pub fn judge(&self, histories: &SetHistories) -> Result<(), Error> {
        let Err(err) = (self.inner.judge)(histories) else {
            return Ok(());
        };
        self.inner.refused.send_if_modified(|held| {
            let first = held.is_none();
            if first {
                *held = Some(err.clone());
            }
            first
        });
        Err(err)
    }

    fn check(&self) -> Option<Statement> {
        self.inner
            .check
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Read the history through the leader, judge it, and keep the check that
    /// holds for exactly it.
    ///
    /// Which tables exist is read first. If either read answers less than the
    /// store holds, or a migration lands between them, the check they give
    /// does not match and the write asks again.
    async fn judge_again(&self, store: &StoreHandle) -> Result<Statement, Error> {
        #[derive(Deserialize)]
        struct Table {
            name: String,
        }
        let tables: Vec<Table> = store.query_consistent(TABLES_SQL, vec![]).await?;
        let histories = store.recorded_set_migrations().await?;
        self.judge(&histories)?;
        let has = |name: &str| tables.iter().any(|table| table.name == name);
        let app = SetName::app();
        let (mut in_app, mut in_sets) = (0, 0);
        for (set, rows) in &histories {
            *(if set == &app {
                &mut in_app
            } else {
                &mut in_sets
            }) += rows.len();
        }
        let check = check_statement(
            has("schema_version").then_some(in_app),
            has("schema_set_version").then_some(in_sets),
        )?;
        *self
            .inner
            .check
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(check.clone());
        Ok(check)
    }

    /// Submit `statements` behind the check, answering their results only.
    pub(crate) async fn submit(
        &self,
        store: &StoreHandle,
        statements: Vec<Statement>,
        map: fn(hiqlite::Error) -> Error,
    ) -> Result<Vec<usize>, Error> {
        for _ in 0..ATTEMPTS {
            if let Some(err) = self.refusal() {
                return Err(err);
            }
            let check = match self.check() {
                Some(check) => check,
                None => self.judge_again(store).await?,
            };
            let mut batch = Vec::with_capacity(statements.len().saturating_add(1));
            batch.push(check);
            batch.extend(statements.iter().cloned());
            match store.submit(batch, map).await {
                Ok(mut results) => {
                    if results.is_empty() {
                        return Err(Error::Integrity(
                            "a guarded write got no result for its schema check".to_owned(),
                        ));
                    }
                    results.remove(0);
                    return Ok(results);
                }
                Err(Error::Conflict(message)) if message.contains(REFUSED) => {
                    self.judge_again(store).await?;
                }
                Err(err) => return Err(err),
            }
        }
        Err(Error::Upstream(format!(
            "the store's recorded migrations could not be read as one history in {ATTEMPTS} \
             attempts; the write was not made"
        )))
    }

    /// Judge what this node's own replica records.
    async fn watch(&self, store: &StoreHandle) {
        if self.refusal().is_some() {
            return;
        }
        let Ok(histories) = store.local_set_migrations().await else {
            return;
        };
        // A local read that faults answers no rows, and every migrated store
        // holds the baseline row.
        let answered = histories
            .get(&SetName::app())
            .is_some_and(|rows| rows.iter().any(|row| row.version == BASELINE_VERSION));
        if answered {
            let _ = self.judge(&histories);
        }
    }
}

/// The statement that fails unless each table holds as many rows as were
/// judged; `None` for a table that did not exist, which must still not.
fn check_statement(app: Option<usize>, sets: Option<usize>) -> Result<Statement, Error> {
    let mut moved = Vec::with_capacity(2);
    let mut params = Vec::new();
    for (table, rows) in [("schema_version", app), ("schema_set_version", sets)] {
        if let Some(rows) = rows {
            params.push(Value::Integer(i64::try_from(rows).map_err(|_| {
                Error::Integrity(format!("{table} holds more rows than fit an integer"))
            })?));
            moved.push(format!(
                "(SELECT COUNT(*) FROM {table}) <> ?{}",
                params.len()
            ));
        } else {
            moved.push(format!(
                "EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '{table}')"
            ));
        }
    }
    Ok(Statement::with_params(
        format!(
            "INSERT INTO rahi_schema_guard (refused) SELECT NULL WHERE {}",
            moved.join(" OR ")
        ),
        params,
    ))
}

impl StoreHandle {
    /// This handle, asking `guard` inside every transaction it writes (spec
    /// 075 B-2). The handle it was made from is unchanged.
    #[must_use]
    pub fn guarded(&self, guard: SchemaGuard) -> Self {
        let mut guarded = self.clone();
        guarded.guard = Some(guard);
        guarded
    }

    /// Why this handle's process may no longer serve the store, once that has
    /// been noticed; it is never withdrawn (spec 075 B-3, B-4). `None` for a
    /// handle without a guard.
    #[must_use]
    pub fn schema_refusal(&self) -> Option<Error> {
        self.guard.as_ref().and_then(SchemaGuard::refusal)
    }

    /// Resolve with [`Self::schema_refusal`] when it is first noticed; never,
    /// for a handle without a guard.
    pub async fn schema_refused(&self) -> Error {
        match &self.guard {
            Some(guard) => guard.refused().await,
            None => std::future::pending().await,
        }
    }

    /// Ask the guard about this node's own replica (spec 075 B-3). A read
    /// that fails, or that lacks the baseline row, changes nothing.
    pub async fn watch_schema(&self) {
        if let Some(guard) = &self.guard {
            guard.watch(self).await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_check_names_each_table_by_whether_it_was_there() {
        let both = check_statement(Some(3), Some(0)).unwrap();
        assert_eq!(both.params, [Value::Integer(3), Value::Integer(0)]);
        assert!(!both.sql.contains("sqlite_master"), "{}", both.sql);
        let sets = check_statement(None, Some(2)).unwrap();
        assert_eq!(sets.params, [Value::Integer(2)]);
        assert!(
            sets.sql.contains("name = 'schema_version'") && sets.sql.contains("<> ?1"),
            "{}",
            sets.sql
        );
        assert!(check_statement(None, None).unwrap().params.is_empty());
    }
}
