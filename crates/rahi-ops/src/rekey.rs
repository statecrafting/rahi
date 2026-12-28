//! The operator's re-key of a classic backup key (spec 063).
//!
//! A cell first booted before spec 056 holds a classic age X25519
//! `backup.key`, which this release neither seals to nor opens with. This
//! module moves such a cell to a post-quantum key in place: it switches the
//! key file, keeps the classic one under [`CLASSIC_ASIDE_FILE`] for the
//! operator, and proves the new key with a backup it opens again.
//!
//! The switch is one atomic exchange of two complete files, so `backup.key`
//! is a whole key at every instant (B-7). Which step an interrupted re-key
//! reached is read from the files alone:
//!
//! | `backup.key` | beside it | meaning |
//! |---|---|---|
//! | classic | nothing, or an unused new key | not switched yet |
//! | post-quantum | the classic key, no proof recorded | switched, not proven |
//! | post-quantum | the classic key, proof recorded | done |
//! | missing | the classic key | moved aside by hand, or by other tools |
//!
//! Nothing here runs at boot, in a backup or in a restore (B-1).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use rahi_store::Store;
use rahi_types::{Config, EnvReader, Error, Result};

use crate::archive::{self, ArchiveEpoch};
use crate::backup::{self, Destination, Outcome};
use crate::cell_lock::LockFile;
use crate::rauthy_api::RauthyApi;
use crate::{BACKUP_KEY_FILE, KEY_FILE_MODE, KeySet};

/// Where the classic key is kept, beside [`BACKUP_KEY_FILE`] (B-2). It is
/// not part of the key set: [`KeySet::export`] leaves it out, so no archive
/// carries it (B-5).
pub const CLASSIC_ASIDE_FILE: &str = "backup.key.classic-pre-056";

/// The new key until the exchange, and the classic one for the instant
/// between the exchange and its rename to [`CLASSIC_ASIDE_FILE`]. Not part
/// of the key set either.
pub const STAGED_KEY_FILE: &str = ".backup.key.rekey";

/// The record that a backup under the new key was taken and opened (B-7),
/// relative to the data directory.
pub const REKEY_MARKER: &str = "rekey.marker";

/// What the operator must do next, and what older archives need (B-5, B-6).
pub const AFTER_REKEY: &str = "take keys/backup.key.classic-pre-056 offline and keep it: every \
    archive taken before this re-key is sealed to that classic key and can be restored only by a \
    pre-056 release holding it. The new post-quantum key does not open those archives";

/// Whether `name` is a file this module keeps in the key directory that is
/// not part of the key set.
#[must_use]
pub fn is_outside_key_set(name: &str) -> bool {
    name == CLASSIC_ASIDE_FILE || name == STAGED_KEY_FILE
}

/// The proof recorded in [`REKEY_MARKER`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Proof {
    /// The hash of the recipient the archive was sealed to, so a proof of
    /// one key is never read as a proof of another.
    recipient_sha256: String,
    /// The archive that was opened.
    archive: String,
}

/// A re-key that may proceed: every refusal of B-4 has been passed, and no
/// backup and no other re-key can start while this value lives.
#[derive(Debug)]
pub struct Rekey {
    keys: KeySet,
    marker: PathBuf,
    switched: bool,
    _exclusive: LockFile,
}

/// Decide whether this cell can be re-keyed, or finish undoing a re-key that
/// never switched (B-4, B-7).
///
/// It needs neither store open, because a cell whose `backup.key` is missing
/// cannot open them. It mints and switches nothing.
///
/// # Errors
///
/// [`Error::Conflict`] when a backup or another re-key is running, when the
/// key is already post-quantum, when a moved-aside key would have to be
/// overwritten, and after a missing `backup.key` was put back;
/// [`Error::NotFound`] when there is no backup key at all;
/// [`Error::Config`] when the key is of no known kind or the key directory
/// cannot be written; [`Error::Io`] when a file cannot be read or moved.
pub fn prepare(config: &Config, keys: &KeySet) -> Result<Rekey> {
    let current = keys.path(BACKUP_KEY_FILE);
    let aside = keys.path(CLASSIC_ASIDE_FILE);
    let staged = keys.path(STAGED_KEY_FILE);
    if !exists(&current)? && !exists(&aside)? {
        return Err(Error::NotFound(format!(
            "{} does not exist, so there is no backup key to re-key: this cell has not \
             first-booted (spec 063 B-4)",
            current.display()
        )));
    }
    let exclusive = backup::lock(&config.hiqlite_dir(), true)?;

    if !exists(&current)? {
        writable(keys)?;
        crate::rename_noreplace(&aside, &current)?;
        crate::fsync_dir(keys.dir())?;
        return Err(Error::Conflict(format!(
            "{} was missing, so the classic key was put back there from {CLASSIC_ASIDE_FILE}; \
             nothing was re-keyed. Run the verb again to re-key (spec 063 B-7)",
            current.display()
        )));
    }

    let marker = config.data_dir.join(REKEY_MARKER);
    let ready = |switched| Rekey {
        keys: keys.clone(),
        marker: marker.clone(),
        switched,
        _exclusive: exclusive,
    };

    if crate::is_classic_backup_key(&keys.read_text(BACKUP_KEY_FILE)?) {
        writable(keys)?;
        if exists(&aside)? {
            return Err(Error::Conflict(format!(
                "{} already exists beside a classic {BACKUP_KEY_FILE}; the re-key never \
                 overwrites a kept key. Move that file away first; nothing was changed (spec 063 \
                 B-2)",
                aside.display()
            )));
        }
        return Ok(ready(false));
    }

    let recipient = keys.backup_recipient()?;
    // The exchange happened and the classic key's own rename did not.
    if exists(&staged)? && crate::is_classic_backup_key(&keys.read_text(STAGED_KEY_FILE)?) {
        crate::rename_noreplace(&staged, &aside)?;
        crate::fsync_dir(keys.dir())?;
    }
    if exists(&aside)? && !proven(&marker, &recipient.to_string())? {
        return Ok(ready(true));
    }
    Err(Error::Conflict(format!(
        "{} is already a post-quantum key; there is nothing to re-key (spec 063 B-4)",
        current.display()
    )))
}

impl Rekey {
    /// Switch the key if that has not happened, then take one backup into
    /// `dir` and open it with the new key (B-2, B-3).
    ///
    /// Rauthy must answer before anything is switched, because the backup
    /// that proves the new key needs it.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when Rauthy does not answer, with nothing
    /// changed; [`Error::Io`] when the switch fails; and the proving
    /// backup's own failure, saying that the cell is on the new key and that
    /// the backup must be taken again.
    pub async fn run(
        self,
        store: &Store,
        rauthy: &RauthyApi,
        manifest_hash: &str,
        epoch: Option<ArchiveEpoch>,
        dir: &Path,
        env: &dyn EnvReader,
    ) -> Result<Outcome> {
        if !self.switched {
            rauthy.health().await.map_err(|err| {
                Error::Upstream(format!(
                    "{}; the proving backup needs Rauthy, so no key was changed",
                    err.message()
                ))
            })?;
            switch(&self.keys)?;
        }
        self.prove(store, rauthy, manifest_hash, epoch, dir, env)
            .await
            .map_err(unproven)
    }

    async fn prove(
        &self,
        store: &Store,
        rauthy: &RauthyApi,
        manifest_hash: &str,
        epoch: Option<ArchiveEpoch>,
        dir: &Path,
        env: &dyn EnvReader,
    ) -> Result<Outcome> {
        let to = Destination::Dir(dir.to_path_buf());
        let outcome =
            backup::run_locked(store, rauthy, &self.keys, manifest_hash, epoch, &to, env).await?;
        // Read back from where it landed: what is proven is the file an
        // operator would restore from. `open` checks every part's hash.
        let sealed = tokio::fs::read(&outcome.location).await.map_err(|err| {
            Error::Io(format!(
                "archive {} cannot be read back: {err}",
                outcome.location
            ))
        })?;
        let identity = self.keys.backup_identity()?;
        let (manifest, _) = archive::open(&sealed, &identity)?;
        if manifest != outcome.manifest {
            return Err(Error::Integrity(format!(
                "archive {} does not hold what was backed up",
                outcome.location
            )));
        }
        let proof = Proof {
            recipient_sha256: archive::sha256_hex(identity.to_public().to_string().as_bytes()),
            archive: outcome.location.clone(),
        };
        let text = serde_json::to_vec_pretty(&proof)
            .map_err(|err| Error::Io(format!("the re-key record cannot be serialised: {err}")))?;
        let partial = self.marker.with_extension("marker.partial");
        write_whole(&partial, &text)?;
        std::fs::rename(&partial, &self.marker).map_err(|err| {
            Error::Io(format!(
                "{} cannot be moved into place: {err}",
                self.marker.display()
            ))
        })?;
        if let Some(parent) = self.marker.parent() {
            crate::fsync_dir(parent)?;
        }
        Ok(outcome)
    }
}

/// Mint a post-quantum key and exchange it with the classic one (B-2).
fn switch(keys: &KeySet) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let current = keys.path(BACKUP_KEY_FILE);
    let staged = keys.path(STAGED_KEY_FILE);
    // A leftover here was never exchanged, so nothing was ever sealed to it:
    // `prepare` found `backup.key` still classic.
    if exists(&staged)? {
        std::fs::remove_file(&staged)
            .map_err(|err| Error::Io(format!("{} cannot be removed: {err}", staged.display())))?;
    }
    write_whole(&staged, crate::generate_backup_identity().as_bytes())?;
    crate::fsync_dir(keys.dir())?;
    renameat_with(CWD, &staged, CWD, &current, RenameFlags::EXCHANGE).map_err(|err| {
        Error::Io(format!(
            "the new key cannot be exchanged with {}: {err}; the classic key is still in place",
            current.display()
        ))
    })?;
    crate::fsync_dir(keys.dir())?;
    crate::rename_noreplace(&staged, &keys.path(CLASSIC_ASIDE_FILE))?;
    crate::fsync_dir(keys.dir())
}

/// A failed proof, keeping the exit code of its cause (B-3).
fn unproven(err: Error) -> Error {
    let said = format!(
        "the cell is on its new post-quantum backup key, but the backup that proves it failed: \
         {}. Take that backup again by running the verb again, and keep {CLASSIC_ASIDE_FILE} \
         until it succeeds (spec 063 B-3)",
        err.message()
    );
    match err {
        Error::Stale(_) => Error::Stale(said),
        Error::Io(_) | Error::Config(_) | Error::Upstream(_) => Error::Upstream(said),
        _ => Error::Integrity(said),
    }
}

/// Whether `marker` records a proof of `recipient`. A record that does not
/// parse proves nothing.
fn proven(marker: &Path, recipient: &str) -> Result<bool> {
    let bytes = match std::fs::read(marker) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => {
            return Err(Error::Io(format!(
                "{} cannot be read: {err}",
                marker.display()
            )));
        }
    };
    Ok(serde_json::from_slice::<Proof>(&bytes)
        .is_ok_and(|p| p.recipient_sha256 == archive::sha256_hex(recipient.as_bytes())))
}

fn writable(keys: &KeySet) -> Result<()> {
    if crate::dir_is_writable(keys.dir()) {
        return Ok(());
    }
    Err(Error::Config(format!(
        "key directory {} cannot be written, so the key was not changed. If it is a mounted \
         Secret, replace backup.key in the Secret instead: see the backup-key upgrade note in \
         deploy/README.md",
        keys.dir().display()
    )))
}

/// Whether anything is at `path`; an error that is not "absent" is an error.
fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(Error::Io(format!(
            "{} cannot be read: {err}",
            path.display()
        ))),
    }
}

/// Create or replace `path` with `bytes`, private from its first byte and
/// durable before this returns.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(KEY_FILE_MODE)
        .open(path)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .map_err(|err| Error::Io(format!("{} cannot be written: {err}", path.display())))?;
    crate::set_mode(path, KEY_FILE_MODE)
}
