//! Spec 043 B-4, B-5a, FR-003 and AC-4 (a), (b), (e), (f): the cache
//! transition against real stores in temporary directories, interrupted at
//! every fault point and resumed.
//!
//! The legacy store is a real hiqlite store opened at the legacy path; the
//! workspace takes no dependency on hiqlite 0.14 (FR-010), so the old-format
//! caches are this build's own. What is under test here is the verb's
//! mechanics: the guard, quiescence, the identity plan, evidence, the floor,
//! and recovery by identity. The real v0.2.0 legs run in the live workflow.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs::File;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rahi_ops::archive::{self, ArchiveManifest, Part};
use rahi_ops::cell_lock::{self, Legacy, SupervisorFence};
use rahi_ops::upgrade::{self, Faults, NoFaults, Outcome, Phase};
use rahi_ops::{KeySet, rauthy_env};
use rahi_store::Store;
use rahi_types::{Config, Error, Result};

struct Volume {
    _dir: tempfile::TempDir,
    env: BTreeMap<String, String>,
    archive: PathBuf,
}

impl Volume {
    /// The volume's config. 043's crossing is exercised as the library
    /// still carries it, behind spec 053 B-10's mark; the verb is retired
    /// (053 B-12) and a volume without the mark is `patched_volume_refused.rs`'s.
    fn config(&self) -> Config {
        let config = Config::from_env(&self.env).unwrap();
        std::fs::create_dir_all(&config.data_dir).unwrap();
        std::fs::write(
            config
                .data_dir
                .join(rahi_ops::cell_lock::UPSTREAM_MARK_FILE),
            b"fixture\n",
        )
        .unwrap();
        config
    }
}

/// A pre-043 volume: keys, a store with one row at the legacy path, the
/// rendered Rauthy environment at the old path, and a verifying archive.
async fn pre043() -> Volume {
    let dir = tempfile::tempdir().unwrap();
    let env = BTreeMap::from([
        (
            "RAHI_PUBLIC_URL".to_owned(),
            "http://localhost:8080".to_owned(),
        ),
        ("RAHI_DATA_DIR".to_owned(), dir.path().display().to_string()),
        ("RAHI_HIQLITE_API_ADDR".to_owned(), free_addr().to_string()),
        ("RAHI_HIQLITE_RAFT_ADDR".to_owned(), free_addr().to_string()),
    ]);
    let config = Config::from_env(&env).unwrap();
    let keys = KeySet::of(&config);
    rahi_ops::keys::generate(&keys).unwrap();

    let mut legacy_cfg =
        rahi_ops::store_config(&config, &env, keys.store_secrets().unwrap()).unwrap();
    legacy_cfg.data_dir = config.legacy_hiqlite_dir();
    let store = Store::open(&legacy_cfg).await.unwrap();
    let handle = store.handle();
    handle
        .execute("CREATE TABLE app_rows (v TEXT NOT NULL)", vec![])
        .await
        .unwrap();
    handle
        .execute("INSERT INTO app_rows (v) VALUES ('kept')", vec![])
        .await
        .unwrap();
    store.shutdown().await.unwrap();
    drop(store);
    clean_stop(&config.legacy_hiqlite_dir());

    let old_env = rauthy_env::legacy_env_path(&config);
    std::fs::create_dir_all(old_env.parent().unwrap()).unwrap();
    std::fs::write(&old_env, b"RAUTHY_OLD=1\n").unwrap();

    let parts = vec![
        Part::new(archive::APP_DIR, "a.sqlite", b"app".to_vec()),
        Part::new(archive::RAUTHY_DIR, "r.sqlite", b"rauthy".to_vec()),
        Part::new(archive::KEYS_DIR, "ledger.key", b"k".to_vec()),
    ];
    let manifest = ArchiveManifest::over(&parts, 1, "sha256:test".to_owned(), None);
    let sealed = archive::seal(&parts, &manifest, &keys.backup_recipient().unwrap()).unwrap();
    let archive = dir.path().join("pre-upgrade.tar.age");
    std::fs::write(&archive, sealed).unwrap();
    Volume {
        _dir: dir,
        env,
        archive,
    }
}

/// What a pre-043 node's clean stop leaves (D-P12): SQLite closed, so no
/// `-wal` and no `-shm` beside the database. In this process hiqlite's
/// connections outlive `shutdown`, so the WAL is checkpointed into the
/// database and the two files are removed, which a closing last connection
/// would have done.
fn clean_stop(store_dir: &Path) {
    let db = store_dir
        .join("state_machine")
        .join("db")
        .join("hiqlite.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    for suffix in ["-wal", "-shm"] {
        let path = PathBuf::from(format!("{}{suffix}", db.display()));
        if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }
}

async fn run(volume: &Volume, faults: &dyn Faults) -> Result<Outcome> {
    upgrade::run(&volume.config(), &volume.env, &volume.archive, faults).await
}

/// Fails the `n`th fault point it meets, as a crash there would.
struct FailAt {
    n: usize,
    seen: AtomicUsize,
    last: Mutex<String>,
}

impl FailAt {
    fn new(n: usize) -> Self {
        Self {
            n,
            seen: AtomicUsize::new(0),
            last: Mutex::new(String::new()),
        }
    }
}

impl Faults for FailAt {
    fn hit(&self, point: &str) -> Result<()> {
        if self.seen.fetch_add(1, Ordering::SeqCst) + 1 == self.n {
            point.clone_into(&mut self.last.lock().unwrap());
            return Err(Error::Io(format!("injected fault at {point}")));
        }
        Ok(())
    }
}

/// Fails once at one named fault point.
struct FailOn {
    point: &'static str,
    hit: AtomicBool,
}

impl FailOn {
    fn new(point: &'static str) -> Self {
        Self {
            point,
            hit: AtomicBool::new(false),
        }
    }
}

impl Faults for FailOn {
    fn hit(&self, point: &str) -> Result<()> {
        if point == self.point && !self.hit.swap(true, Ordering::SeqCst) {
            return Err(Error::Io(format!("injected fault at {point}")));
        }
        Ok(())
    }
}

enum Pre043Action {
    HoldLog,
    TruncateMarker,
    UnlinkMarker,
    LeaveDatabaseOpen,
}

/// Performs one pre-043 action after T1 publishes and syncs its guard.
struct Pre043Interleave {
    config: Config,
    action: Pre043Action,
    ran: AtomicBool,
    held: Mutex<Option<File>>,
}

impl Pre043Interleave {
    fn new(config: Config, action: Pre043Action) -> Self {
        Self {
            config,
            action,
            ran: AtomicBool::new(false),
            held: Mutex::new(None),
        }
    }
}

impl Faults for Pre043Interleave {
    fn hit(&self, point: &str) -> Result<()> {
        if point != "t1.dirsync" || self.ran.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let legacy = self.config.legacy_hiqlite_dir();
        let marker = rahi_ops::legacy_marker(&self.config);
        match self.action {
            Pre043Action::HoldLog => {
                let path = legacy.join("logs").join("lock.hql");
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(path)
                    .unwrap();
                file.try_lock().unwrap();
                *self.held.lock().unwrap() = Some(file);
            }
            Pre043Action::TruncateMarker => {
                drop(File::create(marker).unwrap());
            }
            Pre043Action::UnlinkMarker => {
                std::fs::remove_file(marker).unwrap();
            }
            Pre043Action::LeaveDatabaseOpen => {
                let db = legacy.join("state_machine").join("db");
                std::fs::create_dir_all(&db).unwrap();
                std::fs::write(db.join("hiqlite.db-wal"), b"wal").unwrap();
                std::fs::write(db.join("hiqlite.db-shm"), b"shm").unwrap();
            }
        }
        Ok(())
    }
}

/// AC-3's end state as far as the verb reaches it (`floored`).
async fn assert_floored(volume: &Volume) {
    let config = volume.config();
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Floored);
    // The legacy path is the fence: the guard and nothing else.
    let Legacy::Fence { marker, debris } = cell_lock::inspect_legacy(&config).unwrap() else {
        panic!("the legacy path is the fence");
    };
    assert_eq!(marker, format!("{}{}", cell_lock::GUARD_PREFIX, record.id));
    assert!(debris.is_empty(), "{debris:?}");
    assert_eq!(
        cell_lock::inspect_supervisor_fence(&config).unwrap(),
        SupervisorFence::Fence
    );
    assert_eq!(
        std::fs::read(rauthy_env::env_path(&config)).unwrap(),
        b"RAUTHY_OLD=1\n"
    );
    // The old rendered file is in evidence, whole.
    let t1e = record.evidence.iter().find(|m| m.step == "t1e").unwrap();
    assert_eq!(std::fs::read(&t1e.destination).unwrap(), b"RAUTHY_OLD=1\n");
    // The app store's caches are aside, and nothing named pre-upgrade-*.
    let aside = upgrade::aside_dir(&config, &record.id);
    assert!(aside.join("logs_cache").exists());
    let app: Vec<String> = std::fs::read_dir(config.hiqlite_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !app.iter().any(|n| n.starts_with("pre-upgrade-")),
        "{app:?}"
    );
    // Both old caches are aside; T3's open made the app store's new ones.
    assert!(aside.join("state_machine_cache").exists());

    // The store opens at its new path with its rows and the floor.
    let keys = KeySet::of(&config);
    let cfg = rahi_ops::store_config(&config, &volume.env, keys.store_secrets().unwrap()).unwrap();
    let store = Store::open(&cfg).await.unwrap();
    #[derive(serde::Deserialize)]
    struct Row {
        v: String,
    }
    let rows: Vec<Row> = store
        .handle()
        .query_consistent("SELECT v FROM app_rows", vec![])
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].v, "kept");
    assert_eq!(
        store.handle().revocation_floor().await.unwrap(),
        record.instant
    );
    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_transition_reaches_floored_and_a_second_run_changes_nothing() {
    let volume = pre043().await;
    let Outcome::Floored { instant, .. } = run(&volume, &NoFaults).await.unwrap() else {
        panic!("floored");
    };
    assert!(instant > 0);
    assert_floored(&volume).await;
    let before = upgrade::read(&volume.config()).unwrap();
    assert_eq!(
        run(&volume, &NoFaults).await.unwrap(),
        Outcome::Already {
            phase: Phase::Floored
        }
    );
    assert_eq!(upgrade::read(&volume.config()).unwrap(), before);
    // The gate now admits serve and supervise.
    assert!(cell_lock::gate(&volume.config(), cell_lock::Entry::Serve).is_ok());
}

/// FR-003, AC-4 (a): every fault point, then a rerun that reaches the end.
#[tokio::test]
async fn every_interruption_resumes_to_the_same_end_state() {
    let mut n = 1;
    loop {
        let volume = pre043().await;
        let faults = FailAt::new(n);
        let first = run(&volume, &faults).await;
        let point = faults.last.lock().unwrap().clone();
        if point.is_empty() {
            assert!(first.is_ok(), "the uninterrupted run completes: {first:?}");
            break;
        }
        assert!(first.is_err(), "the fault at {point} stopped the run");
        let resumed = run(&volume, &NoFaults).await;
        assert!(
            matches!(
                resumed,
                Ok(Outcome::Floored { .. }
                    | Outcome::Already {
                        phase: Phase::Floored
                    })
            ),
            "after a fault at {point} (#{n}): {resumed:?}"
        );
        assert_floored(&volume).await;
        n += 1;
    }
    assert!(n > 15, "the verb exposes its fault points: {n}");
}

/// AC-3 and D-23: without a verifying archive the verb refuses before it
/// records `begin`, so it writes no guard, no fence and no record.
#[tokio::test]
async fn the_verb_without_a_verifying_archive_refuses_and_changes_nothing() {
    let volume = pre043().await;
    let config = volume.config();
    std::fs::write(&volume.archive, b"not an archive").unwrap();
    let marker = rahi_ops::legacy_marker(&config);
    let before = std::fs::read(&marker).ok();
    assert!(run(&volume, &NoFaults).await.is_err());
    assert!(upgrade::read(&config).unwrap().is_none(), "no record");
    assert_eq!(std::fs::read(&marker).ok(), before, "no guard");
    assert!(
        config.data_dir.join("rauthy").join("rauthy.env").is_file(),
        "no supervisor fence"
    );
    assert!(!config.hiqlite_dir().join("state_machine").exists());
}

/// AC-5: a live pre-043 node (its log lock held) refuses T1 and leaves the
/// guard; an unclean stop's marker refuses and is left alone.
#[tokio::test]
async fn a_live_or_uncleanly_stopped_pre043_node_is_refused() {
    let volume = pre043().await;
    let config = volume.config();
    let lock = config.legacy_hiqlite_dir().join("logs").join("lock.hql");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock)
        .unwrap();
    held.try_lock().unwrap();
    let err = run(&volume, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("live"), "{err}");
    let marker = rahi_ops::legacy_marker(&config);
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        format!("{}{}", cell_lock::GUARD_PREFIX, record.id),
        "the guard stays"
    );
    drop(held);

    let unclean = pre043().await;
    let marker = rahi_ops::legacy_marker(&unclean.config());
    std::fs::write(&marker, b"").unwrap();
    let err = run(&unclean, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("uncleanly"), "{err}");
    assert_eq!(std::fs::read(&marker).unwrap(), b"", "the marker is left");

    let open_db = pre043().await;
    let db = open_db
        .config()
        .legacy_hiqlite_dir()
        .join("state_machine")
        .join("db");
    std::fs::create_dir_all(&db).unwrap();
    std::fs::write(db.join("hiqlite.db-wal"), b"").unwrap();
    std::fs::write(db.join("hiqlite.db-shm"), b"").unwrap();
    let err = run(&open_db, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("-wal"), "{err}");
}

/// The environment variable that turns [`sqlite_holder`] from a no-op into
/// the helper process D-36's tests hold a SQLite connection in. A POSIX
/// lock is reported by `F_GETLK` only to another process, so the holder
/// must be one.
const HOLD_SQLITE: &str = "RAHI_TEST_HOLD_SQLITE";
/// With [`HOLD_SQLITE`]: exit right after the read, without closing the
/// connection, as an exit that cuts the last close short does.
const HOLD_EXIT_UNCLOSED: &str = "RAHI_TEST_HOLD_EXIT_UNCLOSED";

/// Not a test of its own: the helper process D-36's tests spawn. Opens the
/// database named by [`HOLD_SQLITE`] in WAL mode, reads it (which takes the
/// lock and creates the `-wal` and `-shm`), says `held`, and keeps the
/// connection open until its stdin closes.
#[test]
fn sqlite_holder() {
    use std::io::{Read as _, Write as _};
    let Ok(path) = std::env::var(HOLD_SQLITE) else {
        return;
    };
    let conn = rusqlite::Connection::open(&path).unwrap();
    let _: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
        .unwrap();
    println!("held");
    std::io::stdout().flush().unwrap();
    if std::env::var_os(HOLD_EXIT_UNCLOSED).is_some() {
        std::process::exit(0);
    }
    let mut rest = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut rest);
    drop(conn);
}

/// Spawn [`sqlite_holder`] on `database` and wait until it holds it.
fn hold_sqlite(database: &Path, exit_unclosed: bool) -> std::process::Child {
    use std::io::BufRead as _;
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "sqlite_holder",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOLD_SQLITE, database)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    if exit_unclosed {
        command.env(HOLD_EXIT_UNCLOSED, "1");
    }
    let mut child = command.spawn().unwrap();
    let mut lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    // libtest prints `test sqlite_holder ... ` before the test's own
    // output, on the same line.
    let held = lines
        .by_ref()
        .map_while(std::result::Result::ok)
        .any(|line| line.ends_with("held"));
    assert!(held, "the holder opened {}", database.display());
    // The rest of its output is drained, so its own last lines never meet a
    // closed pipe.
    std::thread::spawn(move || lines.for_each(drop));
    child
}

/// Spec 043 D-36 (the owner's decision on D-35 (c)): T1 (c) accepts a
/// `-wal` without its `-shm` when no process holds a SQLite lock on the
/// database, and the transition completes with the database's rows; with
/// a `-shm` beside it, or with a lock held, it refuses naming the case and
/// the remedy, and `--abort` leaves the database files as they were.
#[tokio::test]
async fn a_wal_without_its_shm_is_accepted_only_with_no_sqlite_lock_held() {
    // A last close the exit cut short: a real connection, its process gone
    // without closing, then the `-shm` deleted as SQLite's own close does
    // first.
    let volume = pre043().await;
    let config = volume.config();
    let db = config.legacy_hiqlite_dir().join("state_machine").join("db");
    let database = db.join("hiqlite.db");
    let mut gone = hold_sqlite(&database, true);
    assert!(gone.wait().unwrap().success());
    std::fs::remove_file(db.join("hiqlite.db-shm")).unwrap();
    assert!(db.join("hiqlite.db-wal").exists(), "the -wal stays");
    let outcome = run(&volume, &NoFaults).await.unwrap();
    assert!(matches!(outcome, Outcome::Floored { .. }), "{outcome:?}");
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Floored);

    // The same shape with the connection still open: refused by the lock,
    // naming the holder; accepted once it closes.
    let volume = pre043().await;
    let config = volume.config();
    let db = config.legacy_hiqlite_dir().join("state_machine").join("db");
    let database = db.join("hiqlite.db");
    let mut open = hold_sqlite(&database, false);
    std::fs::remove_file(db.join("hiqlite.db-shm")).unwrap();
    let err = run(&volume, &NoFaults).await.unwrap_err();
    let message = err.message();
    assert!(message.contains("holds a SQLite lock"), "{err}");
    assert!(message.contains(&open.id().to_string()), "{err}");
    assert!(message.contains("upgrade-cache --abort"), "{err}");
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Begin, "T1 was not accepted");
    assert!(rahi_ops::legacy_marker(&config).exists(), "the guard stays");
    drop(open.stdin.take());
    assert!(open.wait().unwrap().success());
    let outcome = run(&volume, &NoFaults).await.unwrap();
    assert!(matches!(outcome, Outcome::Floored { .. }), "{outcome:?}");

    // A `-shm` beside the `-wal` still refuses, and `--abort` leaves both.
    let files = ["hiqlite.db-shm", "hiqlite.db-wal"];
    let volume = pre043().await;
    let config = volume.config();
    let db = config.legacy_hiqlite_dir().join("state_machine").join("db");
    for file in files {
        std::fs::write(db.join(file), b"frames").unwrap();
    }
    let err = run(&volume, &NoFaults).await.unwrap_err();
    let message = err.message();
    assert!(message.contains("still has its database open"), "{err}");
    assert!(message.contains(&files.join(" and ")), "{err}");
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Begin, "T1 was not accepted");
    let marker = rahi_ops::legacy_marker(&config);
    upgrade::abort(&config, &NoFaults).unwrap();
    assert!(!marker.exists(), "--abort removes the guard");
    for file in files {
        assert_eq!(std::fs::read(db.join(file)).unwrap(), b"frames", "{file}");
    }
}

/// FR-012 and AC-5: reproduce each pre-043 operation at a deterministic
/// point after the guard is durable and before T1 accepts it.
#[tokio::test]
async fn every_pre043_t1_interleaving_refuses_and_never_reaches_guarded() {
    for action in [
        Pre043Action::HoldLog,
        Pre043Action::TruncateMarker,
        Pre043Action::UnlinkMarker,
        Pre043Action::LeaveDatabaseOpen,
    ] {
        let volume = pre043().await;
        let faults = Pre043Interleave::new(volume.config(), action);
        let err = run(&volume, &faults).await.unwrap_err();
        assert!(
            err.message().contains("pre-043 node")
                || err.message().contains("database open")
                || err.message().contains("no longer this transition's guard"),
            "{err}"
        );
        let record = upgrade::read(&volume.config()).unwrap().unwrap();
        assert_eq!(record.phase, Phase::Begin, "T1 was not accepted");
    }
}

/// What a pre-043 start the guard refuses leaves in a legacy WAL directory
/// when its exit cuts hiqlite 0.14's metadata rewrite short (spec 043 D-33):
/// its own `lock.hql`, and `meta.hql` absent or holding a prefix of its bytes
/// (the rewrite is `remove_file`, `create_new`, then the magic, the version,
/// the checksum and the body, each its own `write`).
fn cut_wal_meta(logs: &Path, keep: Option<usize>) {
    drop(File::create(logs.join("lock.hql")).unwrap());
    let meta = logs.join("meta.hql");
    let bytes = std::fs::read(&meta).unwrap();
    std::fs::remove_file(&meta).unwrap();
    if let Some(keep) = keep {
        std::fs::write(&meta, &bytes[..keep]).unwrap();
    }
}

/// The cut-short shapes: absent, empty, the magic, the magic and version,
/// and those with the checksum.
const CUTS: [Option<usize>; 5] = [None, Some(0), Some(7), Some(8), Some(12)];

/// A refused pre-043 start at fault point `point` of a run that continues,
/// as the real start race of AC-5 interleaves it (D-33).
struct RefusedStartAt {
    config: Config,
    point: &'static str,
    keep: Option<usize>,
    ran: AtomicBool,
}

impl Faults for RefusedStartAt {
    fn hit(&self, point: &str) -> Result<()> {
        if point == self.point && !self.ran.swap(true, Ordering::SeqCst) {
            cut_wal_meta(&self.config.legacy_hiqlite_dir().join("logs"), self.keep);
        }
        Ok(())
    }
}

/// D-33, AC-4 (a) and AC-5: a pre-043 start the guard refuses can cut the
/// legacy WAL metadata short. Whether it lands while the verb runs or between
/// two runs, the verb puts T1's bytes back before T3 opens the store and
/// reaches the same end state.
#[tokio::test]
async fn a_refused_pre043_start_that_cuts_the_wal_metadata_short_is_repaired() {
    for keep in CUTS {
        for point in ["guarded", "verified"] {
            let volume = pre043().await;
            let faults = RefusedStartAt {
                config: volume.config(),
                point,
                keep,
                ran: AtomicBool::new(false),
            };
            let outcome = run(&volume, &faults).await;
            assert!(
                matches!(outcome, Ok(Outcome::Floored { .. })),
                "cut {keep:?} at {point}: {outcome:?}"
            );
            assert_floored(&volume).await;
        }
        // Between runs: the verb stopped at `guarded`, the old image started.
        let volume = pre043().await;
        assert!(run(&volume, &FailOn::new("guarded")).await.is_err());
        cut_wal_meta(&volume.config().legacy_hiqlite_dir().join("logs"), keep);
        let outcome = run(&volume, &NoFaults).await;
        assert!(
            matches!(outcome, Ok(Outcome::Floored { .. })),
            "cut {keep:?} between runs: {outcome:?}"
        );
        assert_floored(&volume).await;
    }
}

/// D-33: a cut-short file that is not a prefix of T1's bytes refuses T3,
/// and a legacy metadata file that is already cut short when T1 starts
/// refuses before the guard, changing nothing.
#[tokio::test]
async fn wal_metadata_the_verb_cannot_account_for_refuses() {
    let volume = pre043().await;
    let config = volume.config();
    assert!(run(&volume, &FailOn::new("guarded")).await.is_err());
    let meta = config.legacy_hiqlite_dir().join("logs").join("meta.hql");
    std::fs::write(&meta, b"NOTMETA").unwrap();
    let err = run(&volume, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("not a prefix"), "{err}");
    // T2 moved the log; T3 refused and left the file as it found it.
    let moved = config.hiqlite_dir().join("logs").join("meta.hql");
    assert_eq!(std::fs::read(moved).unwrap(), b"NOTMETA");

    let volume = pre043().await;
    let config = volume.config();
    let meta = config.legacy_hiqlite_dir().join("logs").join("meta.hql");
    let whole = std::fs::read(&meta).unwrap();
    std::fs::write(&meta, &whole[..7]).unwrap();
    let err = run(&volume, &NoFaults).await.unwrap_err();
    assert!(
        err.message().contains("not a whole WAL metadata file"),
        "{err}"
    );
    assert!(
        !rahi_ops::legacy_marker(&config).exists(),
        "no guard was written"
    );
}

/// D-33 and AC-4 (e): `--abort` after a refused start cut the metadata
/// short returns the legacy store with T1's bytes, and the old layout opens.
#[tokio::test]
async fn abort_restores_wal_metadata_a_refused_start_cut_short() {
    for keep in CUTS {
        let volume = pre043().await;
        let config = volume.config();
        assert!(run(&volume, &FailOn::new("guarded")).await.is_err());
        let logs = config.legacy_hiqlite_dir().join("logs");
        let whole = std::fs::read(logs.join("meta.hql")).unwrap();
        cut_wal_meta(&logs, keep);
        assert!(matches!(
            upgrade::abort(&config, &NoFaults).unwrap(),
            Outcome::Aborted { .. }
        ));
        assert_eq!(std::fs::read(logs.join("meta.hql")).unwrap(), whole);
        let keys = KeySet::of(&config);
        let mut cfg =
            rahi_ops::store_config(&config, &volume.env, keys.store_secrets().unwrap()).unwrap();
        cfg.data_dir = config.legacy_hiqlite_dir();
        let store = Store::open(&cfg).await.unwrap();
        let rows: Vec<serde_json::Value> = store
            .handle()
            .query_consistent("SELECT v FROM app_rows", vec![])
            .await
            .unwrap();
        assert_eq!(rows.len(), 1, "cut {keep:?}");
        store.shutdown().await.unwrap();
    }
}

fn recreate_directory(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::write(path.join("occurrence"), bytes).unwrap();
}

fn t2_evidence(record: &upgrade::Record) -> Vec<&upgrade::EvidenceMove> {
    record.evidence.iter().filter(|m| m.step == "t2").collect()
}

/// FR-013 and AC-4 (f): three occurrences of the same debris receive three
/// names, including recovery after an intent and after a completed rename.
#[tokio::test]
async fn repeated_debris_is_recovered_by_identity_without_replacement() {
    let volume = pre043().await;
    assert!(run(&volume, &FailOn::new("t2.move.0")).await.is_err());
    let config = volume.config();
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Relocating);
    let source = record.plan[0].source.clone();
    assert_eq!(
        source.file_name().unwrap(),
        "logs",
        "the pre-043 WAL log moves before an old start can mutate it"
    );

    recreate_directory(&source, b"one");
    assert!(
        run(&volume, &FailOn::new("evidence.t2.intent"))
            .await
            .is_err()
    );
    let record = upgrade::read(&config).unwrap().unwrap();
    let first = t2_evidence(&record)[0];
    assert!(!first.done);
    assert_eq!(std::fs::read(source.join("occurrence")).unwrap(), b"one");

    assert!(
        run(&volume, &FailOn::new("evidence.recovered"))
            .await
            .is_err()
    );
    let record = upgrade::read(&config).unwrap().unwrap();
    let first = t2_evidence(&record)[0];
    assert!(first.done);
    assert_eq!(
        std::fs::read(first.destination.join("occurrence")).unwrap(),
        b"one"
    );

    recreate_directory(&source, b"two");
    assert!(
        run(&volume, &FailOn::new("evidence.t2.rename"))
            .await
            .is_err()
    );
    let record = upgrade::read(&config).unwrap().unwrap();
    let moves = t2_evidence(&record);
    assert_eq!(moves.len(), 2);
    assert!(moves[1].done);
    assert_eq!(
        std::fs::read(moves[1].destination.join("occurrence")).unwrap(),
        b"two"
    );

    recreate_directory(&source, b"three");
    run(&volume, &NoFaults).await.unwrap();
    let record = upgrade::read(&config).unwrap().unwrap();
    let moves = t2_evidence(&record);
    assert_eq!(moves.len(), 3);
    let mut destinations = moves.iter().map(|m| &m.destination).collect::<Vec<_>>();
    destinations.sort();
    destinations.dedup();
    assert_eq!(destinations.len(), 3);
    for (moved, bytes) in
        moves
            .iter()
            .zip([b"one".as_slice(), b"two".as_slice(), b"three".as_slice()])
    {
        assert!(moved.done);
        assert_eq!(
            std::fs::read(moved.destination.join("occurrence")).unwrap(),
            bytes
        );
    }
}

/// FR-013: an evidence name occupied by another identity refuses recovery
/// and preserves both the intended source and the foreign destination.
#[tokio::test]
async fn a_foreign_evidence_identity_refuses_without_replacing_anything() {
    let volume = pre043().await;
    assert!(run(&volume, &FailOn::new("t2.move.0")).await.is_err());
    let config = volume.config();
    let record = upgrade::read(&config).unwrap().unwrap();
    let source = record.plan[0].source.clone();
    recreate_directory(&source, b"source");
    assert!(
        run(&volume, &FailOn::new("evidence.t2.intent"))
            .await
            .is_err()
    );
    let record = upgrade::read(&config).unwrap().unwrap();
    let destination = t2_evidence(&record)[0].destination.clone();
    recreate_directory(&destination, b"foreign");

    let err = run(&volume, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("identity"), "{err}");
    assert_eq!(std::fs::read(source.join("occurrence")).unwrap(), b"source");
    assert_eq!(
        std::fs::read(destination.join("occurrence")).unwrap(),
        b"foreign"
    );
}

/// AC-4 (f): a non-empty app store refuses before T2's intent.
#[tokio::test]
async fn a_non_empty_app_store_refuses_t2_before_its_intent() {
    let volume = pre043().await;
    let app = volume.config().hiqlite_dir();
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("stray"), b"x").unwrap();
    let err = run(&volume, &NoFaults).await.unwrap_err();
    assert!(err.message().contains("not empty"), "{err}");
    let record = upgrade::read(&volume.config()).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Verified);
    assert!(record.plan.is_empty());
}

/// AC-4 (e), B-5a: `--abort` from `relocated` returns every planned entry
/// with its identity, the original rendered file, and removes the guard;
/// the store opens at the legacy path with its rows. Refused from
/// `flooring` on.
#[tokio::test]
async fn abort_before_flooring_restores_the_operational_data() {
    let volume = pre043().await;
    let config = volume.config();
    // Stop just after `relocated` is recorded.
    struct UntilRelocated;
    impl Faults for UntilRelocated {
        fn hit(&self, point: &str) -> Result<()> {
            if point == "relocated" {
                return Err(Error::Io("stop".to_owned()));
            }
            Ok(())
        }
    }
    assert!(run(&volume, &UntilRelocated).await.is_err());
    let record = upgrade::read(&config).unwrap().unwrap();
    assert_eq!(record.phase, Phase::Relocated);
    let plan = record.plan.clone();
    assert!(!plan.is_empty());

    let outcome = upgrade::abort(&config, &NoFaults).unwrap();
    assert_eq!(
        outcome,
        Outcome::Aborted {
            id: record.id.clone()
        }
    );
    for planned in &plan {
        assert_eq!(
            upgrade::Identity::of(&planned.source).unwrap(),
            Some(planned.identity),
            "{} is back with its identity",
            planned.source.display()
        );
    }
    assert!(
        !rahi_ops::legacy_marker(&config).exists(),
        "the guard is removed"
    );
    assert_eq!(
        std::fs::read(rauthy_env::legacy_env_path(&config)).unwrap(),
        b"RAUTHY_OLD=1\n"
    );
    assert!(
        !config.hiqlite_dir().exists(),
        "the empty app store is removed"
    );
    assert_eq!(
        upgrade::read(&config).unwrap().unwrap().phase,
        Phase::Aborted
    );

    // The old layout serves its rows.
    let keys = KeySet::of(&config);
    let mut cfg =
        rahi_ops::store_config(&config, &volume.env, keys.store_secrets().unwrap()).unwrap();
    cfg.data_dir = config.legacy_hiqlite_dir();
    let store = Store::open(&cfg).await.unwrap();
    let rows: Vec<serde_json::Value> = store
        .handle()
        .query_consistent("SELECT v FROM app_rows", vec![])
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    store.shutdown().await.unwrap();

    // From flooring on, abort is refused.
    let floored = pre043().await;
    run(&floored, &NoFaults).await.unwrap();
    let err = upgrade::abort(&floored.config(), &NoFaults).unwrap_err();
    assert!(err.message().contains("archive"), "{err}");
}

/// A fresh volume needs no transition, and the fence says so.
#[tokio::test]
async fn a_fresh_or_fenced_volume_needs_no_transition() {
    let dir = tempfile::tempdir().unwrap();
    let env = BTreeMap::from([
        (
            "RAHI_PUBLIC_URL".to_owned(),
            "http://localhost:8080".to_owned(),
        ),
        ("RAHI_DATA_DIR".to_owned(), dir.path().display().to_string()),
    ]);
    let config = Config::from_env(&env).unwrap();
    let archive = dir.path().join("none");
    assert!(matches!(
        upgrade::run(&config, &env, &archive, &NoFaults)
            .await
            .unwrap(),
        Outcome::Nothing(_)
    ));
    drop(cell_lock::gate(&config, cell_lock::Entry::Serve).unwrap());
    assert!(matches!(
        upgrade::run(&config, &env, &archive, &NoFaults)
            .await
            .unwrap(),
        Outcome::Nothing(_)
    ));
}

/// The workspace's shared loopback allocator (spec 022 D-10).
fn free_addr() -> SocketAddr {
    use std::fs::{File, OpenOptions};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::PoisonError;
    use std::sync::atomic::AtomicU32;

    const FLOOR: u32 = 20_000;
    const SPAN: u32 = 12_000;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

    let dir = std::env::temp_dir().join("rahi-test-ports");
    std::fs::create_dir_all(&dir).expect("the port lock directory");
    let offset = std::process::id().wrapping_mul(7919) % SPAN;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!(n < SPAN, "every test port is taken");
        let port = u16::try_from(FLOOR + (offset + n) % SPAN).expect("a u16 port");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{port}.lock")))
            .expect("a port lock file");
        // A child spawned while the probe was open can hold a copy of its
        // socket; such a port still answers after the probe is dropped.
        if lock.try_lock().is_ok()
            && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
            && TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err()
        {
            HELD.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(lock);
            return SocketAddr::from(([127, 0, 0, 1], port));
        }
    }
}
