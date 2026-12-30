//! Spec 063: the operator's re-key of a classic backup key. The verb is
//! driven as a function against a live single-voter store and the stub
//! rauthy, so no container is needed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use rahi_ops::archive::{self, CLASSIC_ARCHIVE_REFUSED, KEYS_DIR};
use rahi_ops::backup::{self, Destination, Outcome};
use rahi_ops::rekey::{self, CLASSIC_ASIDE_FILE, REKEY_MARKER, STAGED_KEY_FILE};
use rahi_ops::restore::{self, KeySource};
use rahi_ops::{
    BACKUP_KEY_FILE, CLASSIC_KEY_REFUSED, KeySet, backups_dir, generate_backup_identity,
    parse_backup_identity,
};
use rahi_store::Store;
use rahi_types::{Config, Error, Result};

/// A stand-in for a classic key: only its prefix matters, and it is not a
/// real key (as in `backup_key_pq.rs`). The newline shows that the bytes are
/// kept as they were.
const CLASSIC: &[u8] = b"AGE-SECRET-KEY-1-NOT-A-REAL-KEY-ONLY-THE-PREFIX-MATTERS\n";

struct Cell {
    _dir: tempfile::TempDir,
    stub: common::Stub,
    config: Config,
    keys: KeySet,
    store: Store,
    hash: String,
}

impl Cell {
    /// A running cell whose `backup.key` is classic.
    async fn classic() -> Self {
        Self::with(common::stub(b"rauthy-snapshot", false).await).await
    }

    async fn with(stub: common::Stub) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = common::config(dir.path(), stub.addr);
        let keys = common::write_keys(&config.keys_dir());
        let store = common::open_store(&config, &keys).await;
        let ledger = common::open_ledger(&store, &keys).await;
        let hash = ledger.genesis_parent().to_string();
        keys.write(BACKUP_KEY_FILE, CLASSIC).unwrap();
        Self {
            _dir: dir,
            stub,
            config,
            keys,
            store,
            hash,
        }
    }

    async fn rekey(&self) -> Result<Outcome> {
        let env: BTreeMap<&str, &str> = BTreeMap::new();
        rekey::prepare(&self.config, &self.keys)?
            .run(
                &self.store,
                &self.stub.api(),
                &self.hash,
                None,
                &backups_dir(&self.config),
                &env,
            )
            .await
    }

    async fn backup(&self) -> Result<Outcome> {
        let env: BTreeMap<&str, &str> = BTreeMap::new();
        let to = Destination::default_for(&self.config);
        backup::run(
            &self.store,
            &self.stub.api(),
            &self.keys,
            &self.hash,
            &to,
            &env,
        )
        .await
    }

    fn key(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.keys.path(name)).ok()
    }

    /// The classic key is in place and nothing else was left.
    fn assert_untouched(&self) {
        assert_eq!(self.key(BACKUP_KEY_FILE).unwrap(), CLASSIC);
        assert!(self.key(CLASSIC_ASIDE_FILE).is_none());
        assert!(self.key(STAGED_KEY_FILE).is_none());
        assert!(!self.config.data_dir.join(REKEY_MARKER).exists());
    }

    /// The re-key is complete: a post-quantum key, the classic one kept
    /// byte for byte, and a proof.
    fn assert_done(&self) {
        self.keys.backup_identity().expect("a post-quantum key");
        self.keys.check().expect("the key set is valid");
        assert_eq!(self.key(CLASSIC_ASIDE_FILE).unwrap(), CLASSIC);
        assert_eq!(mode(&self.keys.path(CLASSIC_ASIDE_FILE)), 0o600);
        assert_eq!(mode(&self.keys.path(BACKUP_KEY_FILE)), 0o600);
        assert!(self.key(STAGED_KEY_FILE).is_none());
        assert!(self.config.data_dir.join(REKEY_MARKER).is_file());
    }
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn conflict(result: Result<impl Sized>, says: &str) {
    match result.map(|_| ()) {
        Err(Error::Conflict(message)) => assert!(message.contains(says), "{message}"),
        other => panic!("expected a conflict saying {says:?}, got {other:?}"),
    }
}

/// AC-3: the whole path, from a classic key to a restore under the new one.
#[tokio::test]
async fn a_classic_cell_is_rekeyed_and_its_new_backup_restores() {
    let cell = Cell::classic().await;
    assert!(
        cell.backup().await.is_err(),
        "056: a classic key seals nothing"
    );

    let proof = cell.rekey().await.expect("the re-key");
    cell.assert_done();
    assert!(Path::new(&proof.location).is_file(), "the proving backup");

    // Neither the kept key nor its name is in any archive (B-5).
    let sealed = std::fs::read(&proof.location).unwrap();
    let identity = cell.keys.backup_identity().unwrap();
    let (_, parts) = archive::open(&sealed, &identity).unwrap();
    let names: Vec<&str> = parts
        .iter()
        .filter(|p| p.dir() == KEYS_DIR)
        .map(archive::Part::name)
        .collect();
    assert!(names.contains(&BACKUP_KEY_FILE), "{names:?}");
    assert!(!names.contains(&CLASSIC_ASIDE_FILE), "{names:?}");

    // A second run has nothing to do and changes nothing.
    let key = cell.key(BACKUP_KEY_FILE);
    conflict(cell.rekey().await, "already a post-quantum key");
    assert_eq!(cell.key(BACKUP_KEY_FILE), key);
    cell.store.shutdown().await.unwrap();

    // The archive restores with the new key and is refused with the classic.
    let fresh = tempfile::tempdir().unwrap();
    let config = common::config(fresh.path(), common::free_addr());
    let archive = Path::new(&proof.location);
    let classic = KeySource::File(cell.keys.path(CLASSIC_ASIDE_FILE));
    let refused = restore::run(&config, archive, &classic, &common::compatibility()).await;
    assert!(
        matches!(&refused, Err(Error::Config(m)) if m.contains(CLASSIC_KEY_REFUSED)),
        "{refused:?}"
    );
    let new = KeySource::File(cell.keys.path(BACKUP_KEY_FILE));
    restore::run(&config, archive, &new, &common::compatibility())
        .await
        .expect("the new key restores");
    assert_eq!(
        std::fs::read(KeySet::of(&config).path(BACKUP_KEY_FILE)).ok(),
        key
    );
}

/// FR-004: an archive sealed before the re-key stays closed to the new key,
/// by 056 B-6's name. The header is built from bytes, as in
/// `backup_key_pq.rs`, because no `legacy` feature exists to seal one.
#[tokio::test]
async fn an_archive_from_before_the_rekey_is_refused_by_name() {
    let cell = Cell::classic().await;
    cell.rekey().await.unwrap();
    let field = "A".repeat(43);
    let mut old =
        format!("age-encryption.org/v1\n-> X25519 {field}\n{field}\n--- {field}\n").into_bytes();
    old.extend_from_slice(&[0u8; 16]);
    match archive::open(&old, &cell.keys.backup_identity().unwrap()) {
        Err(Error::Config(message)) => assert_eq!(message, CLASSIC_ARCHIVE_REFUSED),
        other => panic!("refused by name, not {:?}", other.map(|_| ())),
    }
    cell.store.shutdown().await.unwrap();
}

/// B-4: nothing to do, and nothing to start from. Neither needs a store.
#[test]
fn a_post_quantum_key_and_a_missing_key_set_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = common::config(dir.path(), common::free_addr());
    let keys = KeySet::of(&config);
    let missing = rekey::prepare(&config, &keys);
    assert!(
        matches!(&missing, Err(Error::NotFound(m)) if m.contains("has not first-booted")),
        "{missing:?}"
    );

    let minted = generate_backup_identity();
    keys.write(BACKUP_KEY_FILE, minted.as_bytes()).unwrap();
    conflict(rekey::prepare(&config, &keys), "already a post-quantum key");
    assert_eq!(keys.read_text(BACKUP_KEY_FILE).unwrap(), minted);
}

/// B-4: a running backup refuses the re-key, and a re-key refuses a backup.
#[tokio::test]
async fn a_backup_and_a_rekey_exclude_each_other() {
    let cell = Cell::classic().await;
    let store_dir = &cell.store.config().data_dir;
    let running = backup::lock(store_dir, false).unwrap();
    let beside = backup::lock(store_dir, false).expect("backups run side by side");
    conflict(cell.rekey().await, "a backup or another re-key is running");
    cell.assert_untouched();
    drop((running, beside));

    let rekey = rekey::prepare(&cell.config, &cell.keys).unwrap();
    conflict(cell.backup().await, "being re-keyed");
    conflict(
        rekey::prepare(&cell.config, &cell.keys),
        "a backup or another re-key is running",
    );
    drop(rekey);
    cell.assert_untouched();
    cell.store.shutdown().await.unwrap();
}

/// Without Rauthy the new key could not be proven, so nothing is switched.
#[tokio::test]
async fn a_cell_without_rauthy_keeps_its_classic_key() {
    let mut cell = Cell::classic().await;
    cell.stub.addr = common::free_addr();
    let err = cell.rekey().await.unwrap_err();
    assert!(
        matches!(&err, Error::Upstream(m) if m.contains("no key was changed")),
        "{err}"
    );
    cell.assert_untouched();
    cell.store.shutdown().await.unwrap();
}

/// B-3 and B-7: a failed proof is not a success, leaves the new key in place
/// and says so; a re-run proves that same key.
#[tokio::test]
async fn a_failed_proof_is_said_and_a_rerun_proves_the_same_key() {
    // The stub passes the health check and refuses the backup routes.
    let mut cell = Cell::with(common::stub(b"rauthy-snapshot", true).await).await;
    let err = cell.rekey().await.unwrap_err();
    assert!(
        err.message().contains("on its new post-quantum backup key")
            && err.message().contains("running the verb again"),
        "{err}"
    );
    let key = cell.key(BACKUP_KEY_FILE);
    cell.keys.backup_identity().unwrap();
    assert_eq!(cell.key(CLASSIC_ASIDE_FILE).unwrap(), CLASSIC);
    assert!(!cell.config.data_dir.join(REKEY_MARKER).exists());

    cell.stub = common::stub(b"rauthy-snapshot", false).await;
    cell.rekey().await.expect("the re-run proves the key");
    assert_eq!(cell.key(BACKUP_KEY_FILE), key, "no second key was minted");
    cell.assert_done();
    cell.store.shutdown().await.unwrap();
}

/// AC-5, before the switch: a leftover new key was never used, so a re-run
/// starts again; a classic key moved aside with nothing in its place goes
/// back, and the run after that re-keys.
#[tokio::test]
async fn an_interruption_before_the_switch_keeps_or_restores_the_classic_key() {
    let cell = Cell::classic().await;
    std::fs::rename(
        cell.keys.path(BACKUP_KEY_FILE),
        cell.keys.path(CLASSIC_ASIDE_FILE),
    )
    .unwrap();
    conflict(cell.rekey().await, "was put back");
    cell.assert_untouched();

    let leftover = generate_backup_identity();
    cell.keys
        .write(STAGED_KEY_FILE, &leftover.as_bytes()[..20])
        .unwrap();
    cell.rekey().await.expect("a re-run completes");
    cell.assert_done();
    cell.store.shutdown().await.unwrap();
}

/// AC-5, after the switch: with the classic key still under the staging name
/// or already aside, a re-run keeps the new key and proves it. A proof of
/// another key does not count.
#[tokio::test]
async fn an_interruption_after_the_switch_is_finished_by_a_rerun() {
    for classic_at in [STAGED_KEY_FILE, CLASSIC_ASIDE_FILE] {
        let cell = Cell::classic().await;
        let minted = generate_backup_identity();
        std::fs::rename(cell.keys.path(BACKUP_KEY_FILE), cell.keys.path(classic_at)).unwrap();
        cell.keys.write(BACKUP_KEY_FILE, minted.as_bytes()).unwrap();
        std::fs::write(
            cell.config.data_dir.join(REKEY_MARKER),
            br#"{"recipient_sha256":"another key","archive":"x"}"#,
        )
        .unwrap();
        // An ordinary backup in this state carries no classic key either.
        assert!(
            cell.keys
                .export()
                .unwrap()
                .iter()
                .all(|(name, _)| name != classic_at)
        );

        let proof = cell.rekey().await.expect("a re-run finishes");
        assert_eq!(cell.keys.read_text(BACKUP_KEY_FILE).unwrap(), minted);
        cell.assert_done();
        let sealed = std::fs::read(&proof.location).unwrap();
        archive::open(&sealed, &parse_backup_identity(&minted).unwrap()).unwrap();
        cell.store.shutdown().await.unwrap();
    }
}

/// B-2: a kept key is never overwritten, and a key directory that cannot be
/// written (a mounted Secret) is refused with nothing changed.
#[test]
fn a_kept_key_and_a_read_only_key_directory_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = common::config(dir.path(), common::free_addr());
    let keys = KeySet::of(&config);
    keys.write(BACKUP_KEY_FILE, CLASSIC).unwrap();
    keys.write(CLASSIC_ASIDE_FILE, b"an older kept key")
        .unwrap();
    conflict(
        rekey::prepare(&config, &keys),
        "never overwrites a kept key",
    );
    assert_eq!(
        std::fs::read(keys.path(CLASSIC_ASIDE_FILE)).unwrap(),
        b"an older kept key"
    );

    std::fs::remove_file(keys.path(CLASSIC_ASIDE_FILE)).unwrap();
    rahi_ops::set_mode(keys.dir(), 0o500).unwrap();
    if rahi_ops::is_read_only_dir(keys.dir()) {
        let err = rekey::prepare(&config, &keys).unwrap_err();
        assert!(
            matches!(&err, Error::Config(m) if m.contains("mounted Secret")),
            "{err}"
        );
    }
    rahi_ops::set_mode(keys.dir(), 0o700).unwrap();
    assert_eq!(std::fs::read(keys.path(BACKUP_KEY_FILE)).unwrap(), CLASSIC);
}
