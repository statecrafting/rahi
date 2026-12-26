//! A bound on a transaction's encoded size (spec 064).
//!
//! hiqlite serialises a write batch into one replication log entry, and that
//! entry has to fit the log file (`wal_size`). An entry larger than the file
//! cannot be written, and the write path does not recover from the attempt:
//! the node stops serving writes until it is restarted. The per-parameter
//! ceiling ([`crate::MAX_VALUE_BYTES`]) bounds one value but not the batch, so
//! a batch of many values under that ceiling can still exceed the file.
//!
//! This module refuses such a batch here, before it reaches the engine, with a
//! stable [`Error::Validation`]. The refusal submits nothing, so the store
//! keeps serving. The bound is deliberately well below the file size, and the
//! size estimate never undercounts (see [`encoded_size`]).

use rahi_types::Error;

use crate::query::Value;
use crate::txn::Statement;

/// The replication log file size rahi gives the engine, set explicitly so the
/// bound below is stable rather than inherited from a default that could move.
pub const WAL_SIZE: u32 = 8 * 1024 * 1024;

/// The most a single transaction's encoded entry may be, in bytes.
///
/// Held a wide margin below [`WAL_SIZE`] so that the estimate in
/// [`encoded_size`], plus the engine's own per-entry framing (a log-record
/// header and the replication entry wrapper, which the estimate does not
/// model), still fits the log file.
pub const MAX_TRANSACTION_BYTES: usize = WAL_SIZE as usize - 256 * 1024;

/// A fixed allowance per statement for the batch encoding's own bookkeeping
/// (length prefixes for the SQL string and the parameter list). Rounded up.
const PER_STATEMENT: usize = 32;

/// A fixed allowance per parameter for the encoding's bookkeeping (an enum tag
/// and a length prefix). Rounded up.
const PER_PARAMETER: usize = 24;

/// The bytes one parameter contributes to the entry: its own data. Text and
/// blobs are their byte length; the fixed-width kinds are eight bytes.
fn value_bytes(value: &Value) -> usize {
    match value {
        Value::Null => 1,
        Value::Integer(_) | Value::Real(_) => 8,
        Value::Text(text) => text.len(),
        Value::Blob(bytes) => bytes.len(),
    }
}

/// The bytes one statement contributes: its full SQL text plus its parameters.
///
/// The SQL length is counted whole, so a value inlined into the SQL text
/// (quotes doubled by escaping or not) is counted exactly as it stands.
/// Parameters are sent as data, never SQL-escaped, so each is counted at its
/// own byte length. Both are exact; only the fixed allowances round up.
fn statement_bytes(sql: &str, params: &[Value]) -> usize {
    PER_STATEMENT
        + sql.len()
        + params
            .iter()
            .map(|value| PER_PARAMETER + value_bytes(value))
            .sum::<usize>()
}

/// A safe upper bound on the encoded entry a batch produces.
///
/// The data bytes (SQL text and parameter bytes) are counted exactly and the
/// per-item allowances round up, so the result is never less than what the
/// engine encodes. It may be a little more, which only makes the refusal
/// slightly more conservative.
#[must_use]
pub fn encoded_size(statements: &[Statement]) -> usize {
    statements
        .iter()
        .map(|statement| statement_bytes(&statement.sql, &statement.params))
        .sum::<usize>()
        .saturating_add(16)
}

/// Refuse a batch whose encoded entry would exceed [`MAX_TRANSACTION_BYTES`].
///
/// # Errors
///
/// [`Error::Validation`] when the batch is too large. Submitting it would
/// stop the store, so it is refused before it reaches the engine.
pub fn check_transaction(statements: &[Statement]) -> Result<(), Error> {
    guard(encoded_size(statements))
}

/// Refuse a single statement whose encoded entry would exceed the bound.
///
/// # Errors
///
/// [`Error::Validation`] when the statement is too large.
pub fn check_statement(sql: &str, params: &[Value]) -> Result<(), Error> {
    guard(statement_bytes(sql, params).saturating_add(16))
}

fn guard(size: usize) -> Result<(), Error> {
    if size > MAX_TRANSACTION_BYTES {
        return Err(Error::Validation(format!(
            "transaction encoded size {size} bytes exceeds the \
             {MAX_TRANSACTION_BYTES}-byte limit; split it into smaller transactions"
        )));
    }
    Ok(())
}
