//! The one place a hiqlite error becomes a workspace [`Error`].

use rahi_types::Error;

/// Map a hiqlite error onto the workspace `Error` by what the caller can do
/// about it: a bad statement is `Validation`, a constraint is `Conflict`, a
/// Raft or network failure is `Upstream`, a storage failure is `Io`.
///
/// hiqlite folds every rusqlite error that is not a constraint into
/// `Sqlite`, so the storage-class SQLite conditions are told apart by
/// their result-code names before the rest falls through to `Validation`.
///
/// A batch submitted through `txn` reports a failing statement's constraint
/// violation as `H::Transaction`, not `H::ConstraintViolation` (spec 045
/// D-16 found this: a guard's `NOT NULL` abort, and a bare primary-key
/// collision, both surfaced this way from inside a batch). The rule this
/// function already states for `H::ConstraintViolation` applies the same
/// way here: a constraint failure is `Conflict` whether it is hiqlite's own
/// variant or one folded into a transaction's.
const TERMINAL_PREFIX: &str = "storage-fatal:";
const UNAVAILABLE_PREFIX: &str = "unavailable:";
/// hiqlite 0.17.0's `Client::shutdown` when its wait elapses, as displayed.
const SHUTDOWN_TIMEOUT: &str = "Error: Timeout reached while shutting down Raft";

pub(crate) fn map(err: hiqlite::Error) -> Error {
    use hiqlite::Error as H;
    let msg = err.to_string();
    match err {
        H::Config(_) | H::Cryptr(_) => Error::Config(msg),
        H::ConstraintViolation(_) => Error::Conflict(msg),
        H::Transaction(_) if is_constraint_failure(&msg) => Error::Conflict(msg),
        H::Sqlite(_) if is_storage_failure(&msg) => Error::Io(msg),
        H::BadRequest(_)
        | H::PrepareStatement(_)
        | H::QueryParams(_)
        | H::Sqlite(_)
        | H::Transaction(_) => Error::Validation(msg),
        H::QueryReturnedNoRows(_) => Error::NotFound(msg),
        H::Unauthorized(_) | H::Token(_) => Error::Unauthorized(msg),
        H::Bincode(_) => Error::Integrity(msg),
        // openraft's `Fatal`: the Raft core of this node has stopped and no
        // retry against it changes that. Upstream hiqlite has no dedicated
        // "node failed" variant; this is how it reports one.
        H::RaftErrorFatalDb(_) | H::RaftErrorFatalCache(_) => {
            Error::Io(format!("{TERMINAL_PREFIX} {msg}"))
        }
        H::WAL(_)
        | H::SnapshotErrorDb(_)
        | H::SnapshotErrorCache(_)
        | H::InitializeErrorDb(_)
        | H::InitializeErrorCache(_) => Error::Io(msg),
        // Retryable by upstream's contract: the node is replaying its log,
        // has no leader yet, is not in a healthy group, or is shutting down.
        H::Unavailable(m) => Error::Upstream(format!("{UNAVAILABLE_PREFIX} {m}")),
        _ => Error::Upstream(msg),
    }
}

/// hiqlite's answer to `call`, or an error [`is_timeout`] recognises once
/// `limit` has passed. hiqlite limits how long an answer may take, but not
/// always how long a request waits to be handed over.
pub(crate) async fn within<T>(
    limit: std::time::Duration,
    what: &str,
    call: impl Future<Output = Result<T, hiqlite::Error>>,
) -> Result<T, Error> {
    match tokio::time::timeout(limit, call).await {
        Ok(answer) => answer.map_err(map),
        Err(_) => Err(map(hiqlite::Error::Timeout(format!(
            "{what} got no answer in {limit:?}"
        )))),
    }
}

/// [`map`] for a single statement submitted as a transaction of its own: a
/// storage failure is `Io` there too, as `execute` has always answered it.
pub(crate) fn map_one_statement(err: hiqlite::Error) -> Error {
    match &err {
        hiqlite::Error::Transaction(message) if is_storage_failure(message) => {
            Error::Io(err.to_string())
        }
        _ => map(err),
    }
}

/// Whether an error represents a terminal storage failure: hiqlite's Raft
/// core stopped with a fatal error (spec 043 B-7).
#[must_use]
pub fn is_terminal(err: &Error) -> bool {
    match err {
        Error::Io(msg) => msg.starts_with(TERMINAL_PREFIX),
        _ => false,
    }
}

/// Whether an error is a hiqlite timeout: its `Error::Timeout`, or what
/// `Client::shutdown` answers when its caller-side wait
/// ([`crate::SHUTDOWN_WAIT`]) elapses (spec 043 B-9, B-10's
/// `store_timeout`). hiqlite 0.17.0 reports the second as a plain
/// `Error::Error`, so it is told apart by its text (spec 053 D-34).
#[must_use]
pub fn is_timeout(err: &Error) -> bool {
    match err {
        Error::Upstream(msg) => msg.starts_with("Timeout:") || msg == SHUTDOWN_TIMEOUT,
        _ => false,
    }
}

/// Whether an error is hiqlite's `Error::Unavailable`: the node is up but
/// not serving yet (replaying its startup log, no leader, leaving), and a
/// retry later can succeed (spec 043 D-15).
#[must_use]
pub fn is_recovering(err: &Error) -> bool {
    match err {
        Error::Upstream(msg) => msg.starts_with(UNAVAILABLE_PREFIX),
        _ => false,
    }
}

/// Whether a transaction's error names a SQL constraint (a `NOT NULL`,
/// `UNIQUE`, or primary-key violation) rather than a bad statement.
fn is_constraint_failure(msg: &str) -> bool {
    msg.to_ascii_uppercase().contains("CONSTRAINT FAILED")
}

/// SQLite result codes that mean the storage, not the statement, failed.
fn is_storage_failure(msg: &str) -> bool {
    const CODES: [&str; 8] = [
        "SQLITE_CORRUPT",
        "SQLITE_FULL",
        "SQLITE_IOERR",
        "SQLITE_NOTADB",
        "SQLITE_CANTOPEN",
        "SQLITE_READONLY",
        "SQLITE_NOMEM",
        "SQLITE_PROTOCOL",
    ];
    let upper = msg.to_ascii_uppercase();
    CODES.iter().any(|c| upper.contains(c))
        || upper.contains("DATABASE DISK IMAGE IS MALFORMED")
        || upper.contains("DATABASE OR DISK IS FULL")
        || upper.contains("DISK I/O ERROR")
}

#[cfg(test)]
mod tests {
    use super::*;

    // hiqlite's fatal variants wrap openraft's `Fatal`, which this crate
    // cannot construct; the mapping from a real stopped node is covered by
    // `rahi-cli/tests/terminal.rs`. This pins the classification only.
    #[test]
    fn a_fatal_raft_error_is_terminal() {
        let mapped = Error::Io(format!("{TERMINAL_PREFIX} RaftErrorFatalDb: stopped"));
        assert!(is_terminal(&mapped));
        assert!(!is_recovering(&mapped));
        assert_eq!(mapped.exit_code(), 3);
        assert!(!is_terminal(&map(hiqlite::Error::WAL(
            "short write".into()
        ))));
    }

    #[test]
    fn a_shutdown_timeout_is_told_apart() {
        let mapped = map(hiqlite::Error::Timeout(
            "the shutdown did not finish".into(),
        ));
        assert!(is_timeout(&mapped));
        assert!(!is_terminal(&mapped) && !is_recovering(&mapped));
        // hiqlite 0.17.0's own words, from `Client::shutdown`.
        let shutdown = map(hiqlite::Error::Error(
            "Timeout reached while shutting down Raft".into(),
        ));
        assert!(is_timeout(&shutdown));
        assert!(!is_terminal(&shutdown) && !is_recovering(&shutdown));
        assert!(!is_timeout(&map(hiqlite::Error::Error("other".into()))));
    }

    #[test]
    fn unavailable_maps_to_a_retryable_upstream_error() {
        let h_err = hiqlite::Error::Unavailable("applying startup log".into());
        let mapped = map(h_err);
        assert!(matches!(mapped, Error::Upstream(_)));
        assert!(is_recovering(&mapped));
        assert!(!is_terminal(&mapped));
        assert_eq!(mapped.exit_code(), 3);
        assert!(mapped.message().starts_with(UNAVAILABLE_PREFIX));
    }
}
