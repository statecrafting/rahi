//! The application store of the rahi chassis (spec 011).
//!
//! hiqlite is a library, and this crate is the one place the chassis opens
//! it. The surface is deliberately narrow: [`Store::open`] starts the node;
//! [`StoreHandle`] is the cheap clone every other crate holds; a write is
//! [`StoreHandle::execute`] or, for anything with an invariant,
//! [`StoreHandle::txn`]; a read names its consistency by calling either
//! [`StoreHandle::query`] (local replica) or [`StoreHandle::query_consistent`]
//! (leader round-trip); migrations are versioned DDL applied by
//! [`StoreHandle::migrate`] from the `migrate` verb, never at boot; and the
//! backup verbs are leader-only.
//!
//! Nothing else in the workspace names hiqlite. Coordination (locks, notify,
//! the outbox, the revision watermark) is spec 012's territory in this same
//! crate.
//!
//! Spec 016 adds bytes and one refusal: a BLOB parameter and a BLOB column
//! are ordinary ([`Blob`], [`MAX_VALUE_BYTES`]), a sweep is a loop over
//! [`StoreHandle::query_paged`], and no SQLite extension is ever loaded on
//! any node, because hiqlite replicates the statement and an engine that
//! differs between nodes diverges silently.
//!
//! The coordination plane (spec 012) adds the four primitives a controller
//! needs and the one rule that ties them together: [`StoreHandle::lease`]
//! takes a fenced lease, [`Notify`] publishes and subscribes to key-only
//! [`Envelope`]s, [`Outbox`] stages an envelope in the same [`TxnBuilder`] as
//! the resource it describes, and [`Watermark`] stamps and re-reads the
//! revision that makes notify a hint rather than a guarantee. The tables
//! those primitives need are DDL like any other, applied by the `migrate`
//! verb through [`coordination_migration`].
//!
//! # Opening and shutting down (spec 048)
//!
//! hiqlite writes an unclean-stop marker, `state_machine/lock`, when the node
//! starts, and removes it only inside [`Store::shutdown`]. A process that ends
//! any other way leaves it, and the next [`Store::open`] of that directory
//! refuses with "did not stop cleanly" until an operator recovers it. Three
//! things end a process without the shutdown: a `?` or early `return`
//! between open and shutdown, a panic, and SIGTERM or SIGINT with no handler
//! (a program that only listens for Ctrl-C still dies on SIGTERM, which is
//! what every orchestrator sends).
//!
//! A program that owns a node therefore opens it through [`Store::run`]:
//!
//! ```no_run
//! # async fn serve(
//! #     store: rahi_store::StoreHandle,
//! #     stop: impl std::future::Future<Output = ()>,
//! # ) -> Result<(), rahi_types::Error> { Ok(()) }
//! # async fn f(cfg: &rahi_store::StoreConfig) -> Result<(), rahi_types::Error> {
//! rahi_store::Store::run(cfg, |store, stopping| async move {
//!     store.migrate(&[]).await?;
//!     // Drain on SIGTERM or SIGINT; the node is shut down afterwards.
//!     serve(store, stopping.requested()).await
//! })
//! .await
//! # }
//! ```
//!
//! `run` arms SIGTERM and SIGINT before the node starts, hands the body a
//! [`Stopping`] to watch, and shuts the node down when the body returns
//! `Ok` or `Err`, when it panics (the panic resumes afterwards), and when a
//! stop was requested and the body is still running [`STOP_GRACE`] later
//! (the body is dropped, and the answer is an error [`is_stopped`]
//! recognises). [`Store::run_until`] takes the caller's [`Stopping`] instead
//! of the signals, and [`Store::close_after`] gives the same guarantee to a
//! store the caller opened with [`Store::open`]. Arm [`stop_on_signal`] in the
//! binary, not in a library: once armed, the process no longer terminates on
//! either signal by default.
//!
//! Dropping a node-owning [`Store`] that was never shut down prints a warning
//! on stderr; it cannot shut the node down, because shutting down is async.
//!
//! What no pattern covers is a process that cannot run its shutdown at all:
//! SIGKILL (an orchestrator's grace ran out), an abort, power loss. For a
//! single voter the recovery, with no process on the directory, is to move
//! `state_machine/db` and `state_machine/lock` aside and start again: the
//! node rebuilds its database from the latest snapshot and the Raft log
//! (spec 048 B-8), or to restore a backup. hiqlite's `auto-heal` feature,
//! which does the same automatically, is deliberately not enabled
//! (spec 048 D-3).

#![forbid(unsafe_code)]

pub mod backup;
pub mod blob;
pub mod cache;
pub mod config;
mod error;
pub mod lifecycle;
pub mod lock;
pub mod migrate;
pub mod migration_set;
pub mod notify;
pub mod outbox;
mod peer_wait;
pub mod query;
pub mod receipt;
pub mod schema_guard;
pub mod store;
pub mod txn;
pub mod txn_size;
pub mod watermark;
pub mod work;

pub use backup::{BackupId, BackupListing};
pub use blob::{Blob, DEFAULT_PAGE_ROWS, EXTENSIONS, EngineReport, MAX_VALUE_BYTES};
pub use config::{EncKey, EncKeys, Peer, S3Backup, StoreConfig, StoreSecrets};
pub use error::{is_recovering, is_terminal, is_timeout};
pub use lifecycle::{STOP_GRACE, Stopping, is_stopped, stop_on_signal};

/// How long `Store::shutdown` waits for hiqlite's shutdown sequence before
/// it answers a timeout: hiqlite's own caller-side wait, which it does not
/// export (spec 043 B-9's H). The sequence goes on in its own task after it.
pub const SHUTDOWN_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
pub use lock::{FENCE_TABLE_SQL, LEASE_TTL_SECONDS, Lease};
pub use migrate::{Migration, MigrationReport, RecordedMigration, check_checksums};
pub use migration_set::{
    APP_SET, MigrationSet, PlannedMigration, SetHistories, SetMigrationReport, SetName,
    SetRequirement, check_set_checksums, plan, validate_sets,
};
pub use notify::{Envelope, Listen, Notify};
pub use outbox::{OUTBOX_TABLE_SQL, Outbox, TxnBuilder};
pub use query::{Page, Value};
pub use receipt::{
    Changed, Classification, ContentDigest, EraseScope, ReceiptKey, ReceiptMeta, ReceiptRevision,
    Receipts, receipt_set,
};
pub use schema_guard::SchemaGuard;
pub use store::{
    Cache, PASSKEY_CREDENTIALS_TABLE_SQL, PasskeyCredentialRow, REVOCATION_FLOOR_TABLE_SQL,
    REVOCATION_JTI_TABLE_SQL, REVOCATION_SUB_TABLE_SQL, Store, StoreHandle,
    UPGRADE_TRANSITION_TABLE_SQL, ensure_chassis_tables,
};
pub use txn::{ExecuteResult, Statement};
pub use txn_size::{MAX_TRANSACTION_BYTES, WAL_SIZE, encoded_size};
pub use watermark::Watermark;
pub use work::{
    AttemptRecord, Claim, DeadFilter, DeadItem, FailureDetail, ProcessingKey, QueueCounts,
    RetryPolicy, SweepReport, Work,
};

/// The coordination plane's own DDL, as one migration for the app's list.
///
/// The lease's fencing sequence and the outbox are chassis tables, but they
/// are still schema: they are created by the `migrate` verb at the `version`
/// the app gives them, never at boot (spec 011 B-4). An app that leases or
/// stages an envelope carries this migration; one that does neither does not
/// need the tables.
///
/// ```no_run
/// # async fn f(store: &rahi_store::StoreHandle) -> Result<(), rahi_types::Error> {
/// store
///     .migrate(&[
///         rahi_store::coordination_migration(1),
///         rahi_store::Migration::new(2, "notes", "CREATE TABLE notes (id TEXT PRIMARY KEY)"),
///     ])
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use]
pub fn coordination_migration(version: u32) -> Migration {
    coordination_migration_sql(version)
}

/// The chassis set `rahi.coordination` (spec 046 B-12): version 1 is byte
/// for byte [`coordination_migration`]'s SQL, so a store that already
/// created the tables records it as a no-op.
#[must_use]
pub fn coordination_set() -> MigrationSet {
    MigrationSet::chassis("coordination", vec![coordination_migration_sql(1)])
}

fn coordination_migration_sql(version: u32) -> Migration {
    Migration::new(
        version,
        "rahi-store coordination",
        format!("{FENCE_TABLE_SQL}; {OUTBOX_TABLE_SQL}"),
    )
}
