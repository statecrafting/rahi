//! Spec 043 B-4a, B-5, FR-008 and FR-011: the cell's two locks, its two
//! fences, the no-replace rename, the whole-file publisher, and the one gate
//! every entry point passes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use rahi_ops::cell_lock::{
    self, CELL_LOCK_FILE, Entry, Legacy, SupervisorFence, TRANSITION_LOCK_FILE,
};
use rahi_ops::upgrade::{self, Faults, Phase, Record};
use rahi_ops::{Published, first_boot, publish_whole, rauthy_env, rename_noreplace};
use rahi_types::{Config, Error};

fn env(data_dir: &Path) -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            "RAHI_PUBLIC_URL".to_owned(),
            "http://localhost:8080".to_owned(),
        ),
        ("RAHI_DATA_DIR".to_owned(), data_dir.display().to_string()),
    ])
}

/// The volume's config. Every fixture here is a volume this release
/// started first, so it carries spec 053 B-10's mark, and these cases test
/// 043's gate behind it; `patched_volume_refused.rs` tests the volumes
/// without it.
fn config(data_dir: &Path) -> Config {
    std::fs::create_dir_all(data_dir).unwrap();
    std::fs::write(data_dir.join(cell_lock::UPSTREAM_MARK_FILE), b"fixture\n").unwrap();
    Config::from_env(&env(data_dir)).unwrap()
}

fn no_env(_: &str) -> Option<OsString> {
    None
}

fn gate(config: &Config, entry: Entry) -> rahi_types::Result<cell_lock::Gate> {
    cell_lock::gate_with_env(config, entry, &no_env)
}

/// Every path under `root`, relative, with its bytes (directories as `None`).
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(dir: &Path, root: &Path, into: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let rel = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                into.insert(rel, None);
                walk(&path, root, into);
            } else {
                into.insert(rel, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn write_record(config: &Config, phase: Phase) {
    let mut record = Record::begin("0".repeat(32));
    record.phase = phase;
    upgrade::write(config, &record).unwrap();
}

/// A pre-043 volume: a store at the legacy path.
fn legacy_store(config: &Config) {
    let db = config.legacy_hiqlite_dir().join("state_machine").join("db");
    std::fs::create_dir_all(&db).unwrap();
    std::fs::write(db.join("hiqlite.db"), b"sqlite").unwrap();
    std::fs::write(rahi_ops::legacy_marker(config), b"").unwrap();
}

#[test]
fn a_no_replace_rename_never_replaces_a_file_or_a_non_empty_directory() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from");
    std::fs::write(&from, b"from").unwrap();

    let file = dir.path().join("file");
    std::fs::write(&file, b"file").unwrap();
    assert!(matches!(
        rename_noreplace(&from, &file),
        Err(Error::Conflict(_))
    ));
    assert_eq!(std::fs::read(&from).unwrap(), b"from");
    assert_eq!(std::fs::read(&file).unwrap(), b"file");

    let full = dir.path().join("full");
    std::fs::create_dir(&full).unwrap();
    std::fs::write(full.join("inside"), b"inside").unwrap();
    let from_dir = dir.path().join("from-dir");
    std::fs::create_dir(&from_dir).unwrap();
    assert!(rename_noreplace(&from_dir, &full).is_err());
    assert!(from_dir.is_dir());
    assert_eq!(std::fs::read(full.join("inside")).unwrap(), b"inside");

    let to = dir.path().join("to");
    rename_noreplace(&from, &to).unwrap();
    assert!(!from.exists());
    assert_eq!(std::fs::read(&to).unwrap(), b"from");
}

#[test]
fn the_publisher_writes_whole_or_leaves_the_destination_alone() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("lock");
    assert_eq!(
        publish_whole(&dest, ".tmp-a", b"first").unwrap(),
        Published::Created
    );
    assert_eq!(std::fs::read(&dest).unwrap(), b"first");
    assert_eq!(
        publish_whole(&dest, ".tmp-b", b"second").unwrap(),
        Published::Exists
    );
    assert_eq!(std::fs::read(&dest).unwrap(), b"first");
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![OsString::from("lock")], "no temporary is left");
}

#[test]
fn locks_are_non_blocking_and_shared_only_with_shared() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.lock");
    let exclusive = cell_lock::try_lock(&path, true).unwrap().unwrap();
    assert!(cell_lock::try_lock(&path, true).unwrap().is_none());
    assert!(cell_lock::try_lock(&path, false).unwrap().is_none());
    drop(exclusive);
    let a = cell_lock::try_lock(&path, false).unwrap().unwrap();
    let b = cell_lock::try_lock(&path, false).unwrap().unwrap();
    assert!(cell_lock::try_lock(&path, true).unwrap().is_none());
    drop((a, b));
    assert!(cell_lock::try_lock(&path, true).unwrap().is_some());
}

#[test]
fn a_fresh_volume_gets_both_fences_before_any_app_store() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let gate = gate(&config, Entry::Serve).unwrap();
    assert!(gate.fenced());
    assert!(gate.owns_cell());
    let Legacy::Fence { marker, debris } = gate.legacy() else {
        panic!("the legacy path is the fence: {:?}", gate.legacy());
    };
    assert!(marker.starts_with(cell_lock::FENCE_PREFIX));
    assert!(debris.is_empty());
    assert_eq!(gate.supervisor_fence(), SupervisorFence::Fence);
    assert!(
        rauthy_env::legacy_env_path(&config)
            .join(cell_lock::SUPERVISOR_FENCE_FILE)
            .is_file()
    );
    assert!(
        !config.hiqlite_dir().exists(),
        "the gate creates no app store"
    );
    // The legacy path is the marker and nothing else.
    let legacy = tree(&config.legacy_hiqlite_dir());
    assert_eq!(
        legacy.keys().cloned().collect::<Vec<_>>(),
        vec![
            PathBuf::from("state_machine"),
            PathBuf::from("state_machine/lock")
        ]
    );
}

/// Fails at the `n`th fault point, as a kill there would leave the volume.
struct CrashAt {
    n: usize,
    seen: AtomicUsize,
}

impl Faults for CrashAt {
    fn hit(&self, point: &str) -> rahi_types::Result<()> {
        if self.seen.fetch_add(1, Ordering::SeqCst) + 1 == self.n {
            return Err(Error::Io(format!("injected crash at {point}")));
        }
        Ok(())
    }
}

/// The fence temporaries left directly in `dir`.
fn fence_temps(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(cell_lock::FENCE_TEMP_PREFIX))
        .collect()
}

/// Spec 048 D-6, spec 043 D-28: a crash at any instant of fresh-volume
/// fencing leaves the legacy path absent or the whole fence, never a
/// `state_machine/` without its marker, and the next entry point completes
/// both fences and clears what the crash left.
#[test]
fn a_crash_at_every_point_of_fencing_leaves_a_volume_the_next_start_fences() {
    let mut crashed = 0;
    for n in 1.. {
        let dir = tempfile::tempdir().unwrap();
        let config = config(dir.path());
        let faults = CrashAt {
            n,
            seen: AtomicUsize::new(0),
        };
        if cell_lock::create_fences(&config, true, &faults).is_ok() {
            break;
        }
        crashed += 1;
        // What the crash left: no half fence, and a legacy fence only with
        // the supervisor fence beside it.
        match cell_lock::inspect_legacy(&config).unwrap() {
            Legacy::Absent => {}
            Legacy::Fence { debris, .. } => {
                assert!(debris.is_empty(), "crash {n}: {debris:?}");
                assert_eq!(
                    cell_lock::inspect_supervisor_fence(&config).unwrap(),
                    SupervisorFence::Fence,
                    "crash {n}: a legacy fence without the supervisor fence"
                );
            }
            other @ Legacy::Other { .. } => panic!("crash {n} left {other:?}"),
        }

        let first = gate(&config, Entry::FirstBoot).unwrap();
        assert!(
            matches!(first.legacy(), Legacy::Fence { debris, .. } if debris.is_empty()),
            "crash {n}: {:?}",
            first.legacy()
        );
        assert_eq!(first.supervisor_fence(), SupervisorFence::Fence);
        assert!(fence_temps(&config.data_dir).is_empty(), "crash {n}");
        assert!(
            fence_temps(&rahi_ops::rauthy_dir(&config)).is_empty(),
            "crash {n}"
        );
        drop(first);
        gate(&config, Entry::Serve).unwrap();
    }
    assert!(crashed >= 5, "every step has a fault point: {crashed}");
}

/// Spec 043 D-29: the holder's sweep removes a temporary a crashed run left
/// and keeps one an attaching process is still building, whose place then
/// loses to the holder's fence as a handled conflict.
#[test]
fn a_sweep_keeps_a_temporary_a_live_process_is_building() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let rauthy = rahi_ops::rauthy_dir(&config);
    std::fs::create_dir_all(&rauthy).unwrap();
    let stale = config
        .data_dir
        .join(format!("{}stale", cell_lock::FENCE_TEMP_PREFIX));
    std::fs::create_dir(&stale).unwrap();
    // The attacher has built its supervisor fence and not yet placed it.
    let attacher = cell_lock::build_supervisor_fence(&config).unwrap();

    cell_lock::create_fences(&config, true, &upgrade::NoFaults).unwrap();
    assert!(!stale.exists());
    assert!(attacher.path().is_dir());
    assert_eq!(
        cell_lock::inspect_supervisor_fence(&config).unwrap(),
        SupervisorFence::Fence
    );
    let err = cell_lock::place_supervisor_fence(&config, attacher.path()).unwrap_err();
    assert!(matches!(err, Error::Conflict(_)), "{err}");

    // Once its builder is gone, the next sweep removes it.
    let left = attacher.path().to_path_buf();
    drop(attacher);
    cell_lock::create_fences(&config, true, &upgrade::NoFaults).unwrap();
    assert!(!left.exists());
    assert!(fence_temps(&rauthy).is_empty());
    assert!(fence_temps(&config.data_dir).is_empty());
}

#[test]
fn a_fence_another_process_placed_first_is_kept_and_a_foreign_one_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    cell_lock::create_fences(&config, true, &upgrade::NoFaults).unwrap();
    let before = tree(dir.path());
    // An attaching process lost the race: it neither sweeps nor replaces.
    cell_lock::create_fences(&config, false, &upgrade::NoFaults).unwrap();
    assert_eq!(tree(dir.path()), before);

    let other = tempfile::tempdir().unwrap();
    let config = self::config(other.path());
    legacy_store(&config);
    let legacy = tree(&config.legacy_hiqlite_dir());
    let err = cell_lock::create_fences(&config, true, &upgrade::NoFaults).unwrap_err();
    assert!(matches!(err, Error::Conflict(_)), "{err}");
    assert_eq!(tree(&config.legacy_hiqlite_dir()), legacy);
    assert!(fence_temps(&config.data_dir).is_empty());
}

/// Pauses an attaching process at `point` and runs the owner's whole
/// fencing, sweep first, there, while the attacher holds an in-progress
/// temporary.
struct OwnerFencesAt<'a> {
    point: &'static str,
    config: &'a Config,
    ran: AtomicUsize,
}

impl Faults for OwnerFencesAt<'_> {
    fn hit(&self, point: &str) -> rahi_types::Result<()> {
        if point == self.point && self.ran.fetch_add(1, Ordering::SeqCst) == 0 {
            cell_lock::create_fences(self.config, true, &upgrade::NoFaults)?;
        }
        Ok(())
    }
}

/// Spec 043 D-29: the owner's sweep keeps a temporary an attaching process
/// is building; the attacher's place then loses to the owner's fences as a
/// handled conflict, it succeeds instead of failing its gate, and nothing
/// is left behind.
#[test]
fn an_attacher_paused_mid_build_survives_the_owners_fencing() {
    for point in [
        "fence.supervisor.build",
        "fence.legacy.build",
        "fence.legacy.marker",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let config = config(dir.path());
        let owner = OwnerFencesAt {
            point,
            config: &config,
            ran: AtomicUsize::new(0),
        };
        cell_lock::create_fences(&config, false, &owner)
            .unwrap_or_else(|err| panic!("{point}: {err}"));
        assert_eq!(owner.ran.load(Ordering::SeqCst), 1, "{point}");
        assert!(
            matches!(cell_lock::inspect_legacy(&config).unwrap(), Legacy::Fence { debris, .. } if debris.is_empty()),
            "{point}"
        );
        assert_eq!(
            cell_lock::inspect_supervisor_fence(&config).unwrap(),
            SupervisorFence::Fence,
            "{point}"
        );
        assert!(fence_temps(&config.data_dir).is_empty(), "{point}");
        assert!(
            fence_temps(&rahi_ops::rauthy_dir(&config)).is_empty(),
            "{point}"
        );
    }
}

#[test]
fn each_refused_variable_refuses_before_any_lock() {
    for (name, _) in cell_lock::REFUSED_ENV {
        let dir = tempfile::tempdir().unwrap();
        let config = config(dir.path());
        let before = tree(dir.path());
        for entry in [
            Entry::UpgradeCache,
            Entry::Abort,
            Entry::Supervise,
            Entry::Serve,
            Entry::FirstBoot,
            Entry::Store { may_attach: true },
            Entry::Restore,
        ] {
            let set = |key: &str| (key == name).then(|| OsString::from("true"));
            let err = cell_lock::gate_with_env(&config, entry, &set).unwrap_err();
            assert!(matches!(err, Error::Config(_)), "{name}: {err}");
            assert!(err.message().contains(name));
        }
        assert_eq!(
            tree(dir.path()),
            before,
            "{name}: nothing on the volume changed"
        );
    }
}

#[test]
fn a_legacy_store_is_refused_by_every_entry_point_but_the_verb_and_first_boot() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    legacy_store(&config);
    for entry in [
        Entry::Supervise,
        Entry::Serve,
        Entry::Store { may_attach: false },
        Entry::Restore,
    ] {
        let err = gate(&config, entry).unwrap_err();
        assert!(matches!(err, Error::Conflict(_)), "{entry:?}: {err}");
        assert!(err.message().contains("rahi upgrade-cache"), "{err}");
    }
    let before = tree(&config.legacy_hiqlite_dir());
    for entry in [Entry::UpgradeCache, Entry::Abort, Entry::FirstBoot] {
        let gate = gate(&config, entry).unwrap();
        assert!(!gate.fenced());
        assert!(matches!(gate.legacy(), Legacy::Other { .. }));
    }
    assert_eq!(tree(&config.legacy_hiqlite_dir()), before);
    assert!(!rauthy_env::legacy_env_path(&config).exists());
}

#[test]
fn a_foreign_or_absent_marker_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    std::fs::create_dir_all(config.legacy_hiqlite_dir().join("state_machine/backups")).unwrap();
    let err = gate(&config, Entry::Serve).unwrap_err();
    assert!(err.message().contains("is absent"), "{err}");
    std::fs::write(rahi_ops::legacy_marker(&config), b"").unwrap();
    let err = gate(&config, Entry::Serve).unwrap_err();
    assert!(err.message().contains("not a fence"), "{err}");
}

/// Spec 043 D-32, spec 048 D-6: a pre-D-28 build killed between creating
/// `state_machine/` and publishing its marker left an empty directory, which
/// every later start refused. It now reads as absent and is fenced; the same
/// directory with anything in it or beside it is refused as before.
#[test]
fn an_empty_abandoned_fence_is_fenced_as_fresh_and_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    std::fs::create_dir_all(cfg.legacy_hiqlite_dir().join("state_machine")).unwrap();
    let gate_ = gate(&cfg, Entry::Serve).unwrap();
    assert!(gate_.fenced());
    assert!(matches!(gate_.legacy(), Legacy::Fence { debris, .. } if debris.is_empty()));
    drop(gate_);

    for extra in ["state_machine/db", "logs", "state_machine/x"] {
        let dir = tempfile::tempdir().unwrap();
        let cfg = config(dir.path());
        std::fs::create_dir_all(cfg.legacy_hiqlite_dir().join("state_machine")).unwrap();
        let path = cfg.legacy_hiqlite_dir().join(extra);
        if extra.ends_with("x") {
            std::fs::write(&path, b"").unwrap();
        } else {
            std::fs::create_dir_all(&path).unwrap();
        }
        let before = tree(&cfg.legacy_hiqlite_dir());
        let err = gate(&cfg, Entry::Serve).unwrap_err();
        assert!(err.message().contains("is absent"), "{extra}: {err}");
        assert_eq!(tree(&cfg.legacy_hiqlite_dir()), before, "{extra}");
    }

    // An empty legacy directory, as a stop between the two removals leaves
    // it, is fenced too, so that interruption is not a stuck volume.
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    std::fs::create_dir_all(cfg.legacy_hiqlite_dir()).unwrap();
    assert!(gate(&cfg, Entry::Serve).unwrap().fenced());

    // The verb does not fence, so it does not remove the directory either.
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    std::fs::create_dir_all(cfg.legacy_hiqlite_dir().join("state_machine")).unwrap();
    let _ = gate(&cfg, Entry::UpgradeCache);
    assert!(cfg.legacy_hiqlite_dir().join("state_machine").is_dir());
}

#[test]
fn debris_beside_the_fence_is_reported_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    drop(gate(&config, Entry::Serve).unwrap());
    let legacy = config.legacy_hiqlite_dir();
    std::fs::create_dir_all(legacy.join("logs")).unwrap();
    std::fs::write(legacy.join("logs").join("lock.hql"), b"").unwrap();
    std::fs::write(legacy.join("state_machine").join("meta.hql"), b"x").unwrap();
    let before = tree(&legacy);
    let gate = gate(&config, Entry::Serve).unwrap();
    assert!(!gate.fenced());
    assert_eq!(
        gate.debris(),
        &[
            PathBuf::from("logs"),
            PathBuf::from("state_machine/meta.hql")
        ]
    );
    assert_eq!(tree(&legacy), before);
}

#[test]
fn a_legacy_database_file_beside_the_fence_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    drop(gate(&config, Entry::Serve).unwrap());
    let db = config.legacy_hiqlite_dir().join("state_machine").join("db");
    std::fs::create_dir_all(&db).unwrap();
    std::fs::write(db.join("hiqlite.db"), b"sqlite").unwrap();
    let err = gate(&config, Entry::Serve).unwrap_err();
    assert!(
        err.message().contains("a store is at the legacy path"),
        "{err}"
    );
}

#[test]
fn each_entry_point_accepts_exactly_its_transition_states() {
    let serving = [Phase::Floored, Phase::RauthyDone, Phase::Done];
    let all = [
        Phase::Begin,
        Phase::Guarded,
        Phase::Verifying,
        Phase::Verified,
        Phase::Relocating,
        Phase::Relocated,
        Phase::Flooring,
        Phase::Floored,
        Phase::RauthyDone,
        Phase::Done,
        Phase::Aborted,
    ];
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    drop(gate(&config, Entry::Serve).unwrap());
    for phase in all {
        write_record(&config, phase);
        // Spec 043 D-22: the store verbs accept what supervise and serve do.
        for entry in [
            Entry::Supervise,
            Entry::Serve,
            Entry::Store { may_attach: false },
        ] {
            assert_eq!(
                gate(&config, entry).is_ok(),
                serving.contains(&phase),
                "{entry:?} at {phase:?}"
            );
        }
        assert_eq!(
            gate(&config, Entry::Restore).is_ok(),
            phase == Phase::Done,
            "restore at {phase:?}"
        );
        for entry in [Entry::UpgradeCache, Entry::Abort, Entry::FirstBoot] {
            assert!(gate(&config, entry).is_ok(), "{entry:?} at {phase:?}");
        }
    }
}

#[test]
fn a_second_owner_is_refused_and_an_attaching_verb_attaches() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let serving = gate(&config, Entry::Serve).unwrap();
    for entry in [
        Entry::Serve,
        Entry::Supervise,
        Entry::FirstBoot,
        Entry::Store { may_attach: false },
        Entry::UpgradeCache,
        Entry::Restore,
    ] {
        let err = gate(&config, entry).unwrap_err();
        assert!(err.message().contains(CELL_LOCK_FILE), "{entry:?}: {err}");
    }
    let attached = gate(&config, Entry::Store { may_attach: true }).unwrap();
    assert!(!attached.owns_cell());
    assert!(!attached.transition_lock().exclusive());
    drop((serving, attached));
}

#[test]
fn a_layout_change_excludes_every_other_entry_point_and_waits_for_none() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    drop(gate(&config, Entry::Serve).unwrap());
    // An attached verb holds the layout shared: no restore begins.
    let holder = cell_lock::try_lock(&dir.path().join(CELL_LOCK_FILE), true)
        .unwrap()
        .unwrap();
    let attached = gate(&config, Entry::Store { may_attach: true }).unwrap();
    drop(holder);
    let err = gate(&config, Entry::Restore).unwrap_err();
    assert!(err.message().contains(TRANSITION_LOCK_FILE), "{err}");
    drop(attached);
    // A restore holds it exclusively: nothing attaches or starts.
    let restoring = gate(&config, Entry::Restore).unwrap();
    let holder_path = dir.path().join(TRANSITION_LOCK_FILE);
    assert!(cell_lock::try_lock(&holder_path, false).unwrap().is_none());
    drop(restoring);
    assert!(gate(&config, Entry::Store { may_attach: true }).is_ok());
}

#[test]
fn concurrent_entry_points_have_exactly_one_admitted_lock_owner() {
    for (left, right) in [
        (Entry::FirstBoot, Entry::UpgradeCache),
        (Entry::Restore, Entry::FirstBoot),
        (Entry::Store { may_attach: true }, Entry::UpgradeCache),
        (Entry::Store { may_attach: true }, Entry::Restore),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let config = config(dir.path());
        drop(gate(&config, Entry::Serve).unwrap());
        let barrier = Arc::new(Barrier::new(3));
        let results = std::thread::scope(|scope| {
            let start = Arc::clone(&barrier);
            let left_config = config.clone();
            let a = scope.spawn(move || {
                start.wait();
                let result = gate(&left_config, left);
                start.wait();
                result
            });
            let start = Arc::clone(&barrier);
            let right_config = config.clone();
            let b = scope.spawn(move || {
                start.wait();
                let result = gate(&right_config, right);
                start.wait();
                result
            });
            barrier.wait();
            barrier.wait();
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(
            results.iter().filter(|result| result.is_ok()).count(),
            1,
            "{left:?} racing {right:?}: {results:?}"
        );
    }
}

#[tokio::test]
async fn first_boot_fences_a_fresh_volume_and_opens_neither_store() {
    let dir = tempfile::tempdir().unwrap();
    let env = env(dir.path());
    let config = Config::from_env(&env).unwrap();
    first_boot::run(&env, "hello-cell").await.unwrap();
    assert!(matches!(
        cell_lock::inspect_legacy(&config).unwrap(),
        Legacy::Fence { .. }
    ));
    assert_eq!(
        cell_lock::inspect_supervisor_fence(&config).unwrap(),
        SupervisorFence::Fence
    );
    assert!(rauthy_env::env_path(&config).is_file());
    // The app store is an empty directory, and Rauthy's directory holds only
    // what rahi renders there.
    assert!(tree(&config.hiqlite_dir()).is_empty());
    let rauthy: Vec<_> = tree(&rahi_ops::rauthy_dir(&config)).into_keys().collect();
    assert_eq!(
        rauthy,
        vec![
            PathBuf::from("config.toml"),
            PathBuf::from("rauthy.env"),
            PathBuf::from("rauthy.env/FENCE"),
        ]
    );
    // Its locks are released at exit.
    assert!(gate(&config, Entry::Serve).is_ok());
}
