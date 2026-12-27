//! The leader-only backup surface (spec 011 B-5, constitution XII).
//!
//! `backup` issues hiqlite's `VACUUM main INTO` on the writer thread and,
//! with an S3 target configured, encrypts and pushes the file. Restore is
//! not here: it is a cluster reset and a boot-time concern of spec 030.
//!
//! # What a backup returns (spec 037 B-2)
//!
//! hiqlite's `Client::backup` returns before the file exists, and it
//! *silently ignores* a request made within [`SUPPRESSION_WINDOW`] of the
//! last one while acknowledging it as success (hiqlite 0.14,
//! `state_machine/sqlite/writer.rs`). Reporting the newest file on disk
//! after such a call reports somebody else's snapshot as this call's.
//!
//! What makes freshness decidable is the name: hiqlite writes
//! `backup_node_<id>_<ts>.sqlite`, where `<ts>` is the epoch second at
//! which the request was issued, and the writer applies the log in order,
//! so the `VACUUM` behind a snapshot whose `<ts>` is at or after the
//! second this process triggered in ran after that trigger, whoever issued
//! it. Age on disk proves nothing of the kind and is not used.
//!
//! So [`StoreHandle::backup`] serialises rahi's own requests, waits out
//! the remainder of the suppression window before it triggers, accepts
//! only a snapshot at or after its own trigger second, triggers again when
//! an outside request wins the window, and bounds the whole sequence by
//! one deadline. It never reports a stale file as a success.

use std::collections::BTreeSet;
use std::future::Future;
use std::time::Duration;

use tokio::time::Instant;

use rahi_types::Error;
use serde::{Deserialize, Serialize};

use crate::error::map;
use crate::store::StoreHandle;

/// How long the whole of [`StoreHandle::backup`] may take: the wait for
/// hiqlite's suppression window, the trigger, and the wait for the file
/// (spec 037 B-2).
pub const BACKUP_DEADLINE: Duration = Duration::from_secs(120);

/// hiqlite ignores a backup request made within this long of the one
/// before and acknowledges it anyway. Its timer is process-local, so the
/// first request after a restart is never suppressed.
pub const SUPPRESSION_WINDOW: Duration = Duration::from_secs(60);

/// How long one trigger is given to produce its file before the sequence
/// assumes the request was suppressed and tries again inside the deadline.
pub const FILE_WAIT: Duration = Duration::from_secs(30);

/// How often the local listing is re-read while waiting.
pub const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// One process takes one backup at a time, so that two callers of this
/// chassis never race each other into hiqlite's suppression window. It
/// says nothing about a request from outside this process, which is what
/// the trigger-second rule is for.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One absolute deadline shared by all phases of a store's backup.
///
/// A caller timing out does not cancel an accepted Raft or HTTP request.
/// [`Self::serialised`] keeps the local gate until its worker finishes the
/// current request; [`Self::observe`] refuses its late result before another
/// phase can run. Queued callers spend their own budget waiting for that gate.
#[derive(Clone, Copy)]
pub struct BackupDeadline {
    end: Instant,
    budget: Duration,
}

impl BackupDeadline {
    /// Start the budget at entry to the backup API.
    #[must_use]
    pub fn new(budget: Duration) -> Self {
        Self {
            end: Instant::now() + budget,
            budget,
        }
    }

    fn expired(self) -> Error {
        Error::Upstream(format!(
            "backup exceeded its {} second deadline ({} ms); hiqlite ignores a backup request \
             within {} seconds of the one before; an accepted request may still finish",
            self.budget.as_secs(),
            self.budget.as_millis(),
            SUPPRESSION_WINDOW.as_secs(),
        ))
    }

    /// Refuse to start another phase or report a result after expiry.
    ///
    /// # Errors
    /// [`Error::Upstream`] naming the bound when it has expired.
    pub fn check(self) -> Result<(), Error> {
        if Instant::now() >= self.end {
            Err(self.expired())
        } else {
            Ok(())
        }
    }

    /// Await cancellation-safe work under the remaining budget, rejecting
    /// even a non-yielding future's late success or late error.
    ///
    /// # Errors
    /// The operation's error, or [`Error::Upstream`] on expiry.
    pub async fn wait<T>(self, work: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
        self.check()?;
        let result = tokio::time::timeout_at(self.end, work).await;
        self.check()?;
        result.map_err(|_| self.expired())?
    }

    /// Let an underlying request settle without dropping its receiver, then
    /// reject a late answer. Use inside [`Self::serialised`]'s worker only.
    ///
    /// # Errors
    /// The operation's error, or [`Error::Upstream`] on expiry.
    pub async fn observe<T>(
        self,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        self.check()?;
        let result = work.await;
        self.check()?;
        result
    }

    /// Run one local backup at a time. The caller is bounded even when the
    /// underlying request cannot be cancelled. A cancelled caller leaves
    /// the worker holding the gate until that request settles. No later
    /// phase starts after expiry; remote/background work may still finish.
    ///
    /// # Errors
    /// The operation's error, or [`Error::Upstream`] on expiry or worker failure.
    pub async fn serialised<T, F>(
        self,
        gate: &'static tokio::sync::Mutex<()>,
        work: F,
    ) -> Result<T, Error>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Error>> + Send + 'static,
    {
        let guard = self.wait(async { Ok(gate.lock().await) }).await?;
        let worker = tokio::spawn(async move {
            let _guard = guard;
            self.observe(work).await
        });
        self.wait(async {
            worker
                .await
                .map_err(|err| Error::Upstream(format!("backup worker failed: {err}")))?
        })
        .await
    }

    /// Wait out suppression only if the remaining budget can contain it.
    ///
    /// # Errors
    /// [`Error::Upstream`] if the window cannot clear before the deadline.
    pub async fn sleep(self, duration: Duration) -> Result<(), Error> {
        if duration >= self.end.saturating_duration_since(Instant::now()) {
            return Err(self.expired());
        }
        self.wait(async {
            tokio::time::sleep(duration).await;
            Ok(())
        })
        .await
    }
}

/// The name of one backup file, `backup_node_<id>_<ts>.sqlite`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BackupId(String);

impl BackupId {
    /// The file name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The epoch second hiqlite named this snapshot for: the second the
    /// request that produced it was issued at.
    #[must_use]
    pub fn taken_at(&self) -> Option<i64> {
        snapshot_ts(&self.0)
    }
}

/// The `<ts>` of `backup_node_<id>_<ts>.sqlite`.
#[must_use]
pub fn snapshot_ts(name: &str) -> Option<i64> {
    name.strip_prefix("backup_node_")?
        .strip_suffix(".sqlite")?
        .rsplit_once('_')
        .and_then(|(_, ts)| ts.parse().ok())
}

/// Seconds since the epoch.
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// One snapshot as listed locally or in S3.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupListing {
    /// The file or object name.
    pub id: BackupId,
    /// Last modification, seconds since the Unix epoch, as the lister reported.
    pub last_modified: i64,
    /// Size in bytes, when the lister knows it.
    pub size: Option<u64>,
}

impl StoreHandle {
    /// Take a backup and return the snapshot it produced. Leader-only.
    ///
    /// Bounded by [`BACKUP_DEADLINE`]; see the module documentation for
    /// what makes the returned snapshot this call's and not an older one.
    ///
    /// # Errors
    ///
    /// [`Error::Stale`] on a follower: the caller retries against the
    /// leader; [`Error::Upstream`] when hiqlite fails to write it, or when
    /// the deadline runs out before a snapshot of this call's own exists.
    pub async fn backup(&self) -> Result<BackupId, Error> {
        self.backup_within(BACKUP_DEADLINE).await
    }

    /// [`StoreHandle::backup`] under a deadline of your own. A deadline
    /// shorter than the remaining suppression window is a refusal, not a
    /// stale file.
    ///
    /// # Errors
    ///
    /// As [`StoreHandle::backup`].
    pub async fn backup_within(&self, deadline: Duration) -> Result<BackupId, Error> {
        let deadline = BackupDeadline::new(deadline);
        let store = self.clone();
        deadline
            .serialised(&ONE_AT_A_TIME, async move {
                store.backup_before(deadline).await
            })
            .await
    }

    async fn backup_before(&self, deadline: BackupDeadline) -> Result<BackupId, Error> {
        if !deadline
            .observe(async { Ok(self.is_leader().await) })
            .await?
        {
            return Err(Error::Stale(
                "backup is leader-only; this node is a follower".to_owned(),
            ));
        }
        let existing: BTreeSet<_> = deadline
            .observe(self.backup_list_local())
            .await?
            .into_iter()
            .map(|listing| listing.id)
            .collect();
        loop {
            // hiqlite would ignore a trigger inside the window of the
            // newest snapshot, and answer success anyway. Wait it out.
            if let Some(wait) = deadline.observe(self.suppressed_for()).await? {
                deadline.sleep(wait).await?;
            }
            deadline.check()?;
            let trigger = unix_now();
            deadline
                .observe(async { self.client().backup().await.map_err(map) })
                .await?;
            // Each trigger gets its own poll interval inside the original deadline.
            let wait_until = (Instant::now() + FILE_WAIT).min(deadline.end);
            loop {
                if let Some(id) = deadline
                    .observe(self.snapshot_since(trigger, &existing))
                    .await?
                {
                    return Ok(id);
                }
                if Instant::now() >= wait_until {
                    // Either the trigger was suppressed by a request from
                    // outside this process, or the writer is slow. Both are
                    // answered the same way: go round, wait the window out
                    // again, and trigger again inside the deadline.
                    break;
                }
                deadline
                    .wait(async {
                        tokio::time::sleep(POLL_INTERVAL).await;
                        Ok(())
                    })
                    .await?;
            }
            deadline.check()?;
        }
    }

    /// How long until hiqlite would stop ignoring a backup request, given
    /// the newest snapshot already on disk. `None` when it would take one
    /// now.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the backup directory cannot be read.
    pub async fn suppressed_for(&self) -> Result<Option<Duration>, Error> {
        let newest = self
            .backup_list_local()
            .await?
            .iter()
            .filter_map(|l| l.id.taken_at())
            .max();
        let Some(newest) = newest else {
            return Ok(None);
        };
        let age = unix_now().saturating_sub(newest);
        let window = i64::try_from(SUPPRESSION_WINDOW.as_secs()).unwrap_or(60);
        if age < window {
            // One second past the window: hiqlite compares against a
            // timestamp of its own taking, which may be a fraction later
            // than the second its file name carries.
            let remaining = u64::try_from(window.saturating_sub(age))
                .unwrap_or(u64::MAX)
                .saturating_add(1);
            return Ok(Some(Duration::from_secs(remaining)));
        }
        Ok(None)
    }

    /// The snapshot this call's trigger produced: one whose name carries a
    /// second at or after `trigger`, excluding every file present before
    /// this backup. A clock rollback cannot make an existing file fresh.
    async fn snapshot_since(
        &self,
        trigger: i64,
        existing: &BTreeSet<BackupId>,
    ) -> Result<Option<BackupId>, Error> {
        Ok(self
            .backup_list_local()
            .await?
            .into_iter()
            .filter(|l| {
                !existing.contains(&l.id) && l.id.taken_at().is_some_and(|ts| ts >= trigger)
            })
            .map(|l| l.id)
            .max())
    }

    /// The finished snapshots under the local backup directory.
    ///
    /// Read from the filesystem inside the node and attached to it alike
    /// (spec 011 D-15), so another backup being written, published or
    /// removed meanwhile does not fail the listing. A missing directory is
    /// an empty list.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] from a client with no local node; [`Error::Io`]
    /// when the directory cannot be read.
    pub async fn backup_list_local(&self) -> Result<Vec<BackupListing>, Error> {
        let Some(dir) = self.backup_dir() else {
            return Err(Error::Config(
                "a client of the cluster has no local backup directory; run backup inside the leader replica".to_owned(),
            ));
        };
        let dir = dir.to_path_buf();
        let mut list = tokio::task::spawn_blocking(move || list_backup_dir(&dir, |_| ()))
            .await
            .map_err(|err| Error::Io(format!("backup listing worker failed: {err}")))??;
        list.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(list)
    }

    /// The snapshots in the S3 target.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when no S3 target is configured; [`Error::Upstream`]
    /// when the bucket cannot be listed.
    pub async fn backup_list_s3(&self) -> Result<Vec<BackupListing>, Error> {
        if !self.has_s3() {
            return Err(Error::Config(
                "no S3 backup target is configured".to_owned(),
            ));
        }
        let mut list: Vec<BackupListing> = self
            .client()
            .backup_list_s3()
            .await
            .map_err(map)?
            .into_iter()
            .map(|l| BackupListing {
                id: BackupId(l.name),
                last_modified: l.last_modified,
                size: l.size,
            })
            .collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(list)
    }
}

/// Whether `name` is exactly `backup_node_<id>_<ts>.sqlite`, both plain
/// integers: a finished snapshot, not the temporary file hiqlite writes
/// before renaming it into place.
fn is_snapshot_name(name: &str) -> bool {
    name.strip_prefix("backup_node_")
        .and_then(|rest| rest.strip_suffix(".sqlite"))
        .and_then(|stem| stem.rsplit_once('_'))
        .is_some_and(|(id, ts)| id.parse::<u64>().is_ok() && ts.parse::<i64>().is_ok())
}

/// The finished snapshots under `dir`. A missing directory is an empty list.
///
/// The name is checked before the metadata is read, and a file that is gone
/// by then is skipped: hiqlite renames and removes files here while this
/// runs (spec 011 D-15). `seen` is called with each name between the two
/// steps, so a test can change the directory there.
fn list_backup_dir(
    dir: &std::path::Path,
    mut seen: impl FnMut(&str),
) -> Result<Vec<BackupListing>, Error> {
    let mut list = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(list),
        Err(err) => {
            return Err(Error::Io(format!(
                "backup directory {} cannot be read: {err}",
                dir.display()
            )));
        }
    };
    for entry in entries {
        let entry =
            entry.map_err(|err| Error::Io(format!("backup directory {}: {err}", dir.display())))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        seen(&name);
        if !is_snapshot_name(&name) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(Error::Io(format!("{}: {err}", entry.path().display()))),
        };
        if meta.is_dir() {
            continue;
        }
        let last_modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or_default();
        list.push(BackupListing {
            id: BackupId(name),
            last_modified,
            size: Some(meta.len()),
        });
    }
    Ok(list)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod deadline_tests {
    use super::*;

    #[tokio::test]
    async fn late_non_yielding_success_is_not_reported_as_a_snapshot() {
        let deadline = BackupDeadline::new(Duration::from_millis(10));
        let result = deadline
            .wait(async {
                std::thread::sleep(Duration::from_millis(30));
                Ok("late listing or download")
            })
            .await;
        assert!(matches!(result, Err(Error::Upstream(_))));
    }

    #[tokio::test]
    async fn cancellation_keeps_the_gate_until_underlying_work_settles() {
        static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let (started, running) = tokio::sync::oneshot::channel();
        let (finish, finished) = tokio::sync::oneshot::channel();
        let deadline = BackupDeadline::new(Duration::from_secs(1));
        let caller = tokio::spawn(deadline.serialised(&GATE, async move {
            let _ = started.send(());
            deadline
                .observe(async {
                    let _ = finished.await;
                    Ok(())
                })
                .await
        }));
        running.await.unwrap();
        caller.abort();
        let _ = caller.await;
        assert!(
            GATE.try_lock().is_err(),
            "cancellation cannot cancel the underlying work"
        );
        let queued = BackupDeadline::new(Duration::from_millis(20));
        let result = queued
            .serialised(&GATE, async {
                panic!("queued work must not run");
                #[allow(unreachable_code)]
                Ok(())
            })
            .await;
        assert!(matches!(result, Err(Error::Upstream(_))));
        finish.send(()).unwrap();
        let _settled = tokio::time::timeout(Duration::from_secs(1), GATE.lock())
            .await
            .unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod listing_tests {
    use super::*;

    const KEPT: &str = "backup_node_1_1700000000.sqlite";
    const NEXT: &str = "backup_node_1_1700000060.sqlite";
    const TEMP: &str = "backup_node_1_1700000060.sqlite.tmp";

    fn names(list: &[BackupListing]) -> Vec<&str> {
        list.iter().map(|l| l.id.as_str()).collect()
    }

    #[test]
    fn a_temporary_file_renamed_mid_listing_does_not_fail_the_listing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(KEPT), b"kept").unwrap();
        std::fs::write(dir.path().join(TEMP), b"next").unwrap();
        let mut renamed = false;
        let list = list_backup_dir(dir.path(), |name| {
            if name == TEMP {
                std::fs::rename(dir.path().join(TEMP), dir.path().join(NEXT)).unwrap();
                renamed = true;
            }
        })
        .unwrap();
        assert!(renamed, "the listing met the temporary file");
        assert!(names(&list).contains(&KEPT), "{list:?}");
        assert!(!names(&list).contains(&TEMP), "{list:?}");
    }

    #[test]
    fn a_snapshot_removed_mid_listing_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(KEPT), b"kept").unwrap();
        std::fs::write(dir.path().join(NEXT), b"next").unwrap();
        let list = list_backup_dir(dir.path(), |name| {
            if name == NEXT {
                std::fs::remove_file(dir.path().join(NEXT)).unwrap();
            }
        })
        .unwrap();
        assert_eq!(names(&list), [KEPT]);
    }

    #[test]
    fn only_finished_snapshots_are_listed_and_a_missing_directory_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        for name in [KEPT, TEMP, "backup_node_1_x.sqlite", "s3_latest"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let list = list_backup_dir(dir.path(), |_| ()).unwrap();
        assert_eq!(names(&list), [KEPT]);
        let missing = list_backup_dir(&dir.path().join("none"), |_| ()).unwrap();
        assert!(missing.is_empty());
    }

    #[test]
    fn a_directory_that_cannot_be_read_is_still_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(matches!(list_backup_dir(&file, |_| ()), Err(Error::Io(_))));
    }
}
