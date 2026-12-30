//! Spec 053 B-10, FR-008: a volume a patched-dependency release wrote is
//! refused by every entry point with exit `2`, before either store is opened
//! or Rauthy is started, and is left exactly as found; a fresh volume, and
//! one this release created and stopped, start.
//!
//! The fixtures are shaped as rahi 0.7.x and 0.8.x leave a volume: the
//! layout is 043's, which those releases share with this one, so the
//! "together" fixture is a volume this binary migrated with its era mark
//! taken away, and each "alone" fixture holds one of the four pieces of
//! evidence B-10 names.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use base64::Engine as _;
use rahi_cli::VERBS;
use rahi_ops::KeySet;
use rahi_ops::cell_lock::UPSTREAM_MARK_FILE;
use rahi_store::{EncKey, EncKeys, StoreSecrets};

/// A loopback port no concurrently running test process was handed: the
/// workspace's one allocator (spec 030 D-10), copied as every test binary
/// copies it.
fn free_port() -> String {
    use std::fs::{File, OpenOptions};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Mutex, PoisonError};

    const FLOOR: u32 = 20_000;
    const SPAN: u32 = 12_000;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    static HELD: Mutex<Vec<File>> = Mutex::new(Vec::new());

    let dir = std::env::temp_dir().join("rahi-test-ports");
    std::fs::create_dir_all(&dir).expect("the port lock directory");
    let offset = std::process::id().wrapping_mul(7919) % SPAN;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!(
            n < SPAN,
            "every test port in {FLOOR}..{} is taken",
            FLOOR + SPAN
        );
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
            return format!("127.0.0.1:{port}");
        }
    }
}

/// One volume with a full key set, free ports, and a stub Rauthy that
/// records whether it was ever executed, outside the volume.
struct Volume {
    dir: tempfile::TempDir,
    outside: tempfile::TempDir,
    env: Vec<(String, String)>,
}

impl Volume {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let keys = KeySet::at(dir.path().join("keys"));
        let seed = base64::engine::general_purpose::STANDARD.encode([5u8; 32]);
        keys.write(rahi_ops::LEDGER_KEY_FILE, seed.as_bytes())
            .unwrap();
        keys.write(rahi_ops::SESSION_KEY_FILE, &[3u8; 32]).unwrap();
        let secrets = StoreSecrets {
            secret_raft: "raft-secret-for-tests-0000".to_owned(),
            secret_api: "api-secret-for-tests-00000".to_owned(),
            enc_keys: EncKeys {
                active: "test".to_owned(),
                keys: vec![EncKey {
                    id: "test".to_owned(),
                    key: vec![7u8; 32],
                }],
            },
        };
        keys.write(
            rahi_ops::STORE_SECRETS_FILE,
            serde_json::to_string(&secrets).unwrap().as_bytes(),
        )
        .unwrap();
        keys.write(
            rahi_ops::BACKUP_KEY_FILE,
            rahi_ops::generate_backup_identity().as_bytes(),
        )
        .unwrap();
        keys.write(rahi_ops::ADMIN_TOKEN_FILE, b"token").unwrap();
        let stub = outside.path().join("rauthy-stub.sh");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\ntouch {}\nsleep 30\n",
                outside.path().join("rauthy-ran").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = vec![
            (
                "RAHI_PUBLIC_URL".to_owned(),
                "http://localhost:8080".to_owned(),
            ),
            ("RAHI_DATA_DIR".to_owned(), dir.path().display().to_string()),
            ("RAHI_HIQLITE_API_ADDR".to_owned(), free_port()),
            ("RAHI_HIQLITE_RAFT_ADDR".to_owned(), free_port()),
            ("RAHI_RAUTHY_ADDR".to_owned(), free_port()),
            ("RAHI_RAUTHY_BIN".to_owned(), stub.display().to_string()),
            ("RAHI_LISTEN_ADDR".to_owned(), free_port()),
        ];
        Self { dir, outside, env }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn rauthy_ran(&self) -> bool {
        self.outside.path().join("rauthy-ran").exists()
    }

    /// Run `args`; `rauthy` leaves Rauthy's mode at its default (the local
    /// child the supervisor spawns), and otherwise it is `none`.
    fn run(&self, args: &[&str], rauthy: bool) -> Run {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rahi"));
        cmd.args(args);
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd.env_remove(rahi_ops::RESTORE_ENV_VAR);
        if rauthy {
            cmd.env_remove("RAHI_RAUTHY_MODE");
        } else {
            cmd.env("RAHI_RAUTHY_MODE", "none");
        }
        Run::of(cmd.output().unwrap())
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    fn of(output: Output) -> Self {
        Self {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

/// Every path under `root` with its bytes (`None` for a directory).
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(dir: &Path, root: &Path, into: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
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

/// The argv of each verb of [`VERBS`] for `volume`; one this file does not
/// know fails the test, so a new verb cannot skip B-10.
fn argv_of(verb: &str, volume: &Path) -> Vec<String> {
    let archive = volume
        .join("backups")
        .join("none.age")
        .display()
        .to_string();
    match verb {
        "serve" | "preflight" | "migrate" | "backup" | "supervise" | "first-boot" => {
            vec![verb.to_owned()]
        }
        "backup rekey" => vec!["backup".to_owned(), "rekey".to_owned()],
        "restore" => vec!["restore".to_owned(), archive],
        "ledger verify" => vec!["ledger".to_owned(), "verify".to_owned()],
        "ledger export" => vec![
            "ledger".to_owned(),
            "export".to_owned(),
            volume.join("export.jsonl").display().to_string(),
        ],
        "ledger reindex" => vec![
            "ledger".to_owned(),
            "reindex".to_owned(),
            volume.join("ledger-archive").display().to_string(),
        ],
        "idp registration-token" => vec!["idp".to_owned(), "registration-token".to_owned()],
        "idp blocks" => vec!["idp".to_owned(), "blocks".to_owned()],
        "idp unblock" => vec![
            "idp".to_owned(),
            "unblock".to_owned(),
            "203.0.113.7".to_owned(),
        ],
        "idp delete-user" => vec!["idp".to_owned(), "delete-user".to_owned(), "u1".to_owned()],
        other => panic!("spec 053 FR-008: {other:?} has no argv here; add it"),
    }
}

/// A volume this release migrated, with its era mark taken away: the app
/// store, both of 043's fences and the key set exactly as a patched-era
/// release on 043's layout leaves them.
fn migrated_without_mark() -> Volume {
    let volume = Volume::new();
    let run = volume.run(&["migrate"], false);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    std::fs::remove_file(volume.path().join(UPSTREAM_MARK_FILE)).unwrap();
    volume
}

/// The four pieces of evidence B-10 names, each alone, and all together.
fn fixtures() -> Vec<(&'static str, Volume)> {
    let app_store = Volume::new();
    let db = app_store
        .path()
        .join("app-store")
        .join("state_machine")
        .join("db");
    std::fs::create_dir_all(&db).unwrap();
    std::fs::write(db.join("app.sqlite"), b"SQLite format 3\0").unwrap();

    let rauthy_store = Volume::new();
    let rauthy = rauthy_store
        .path()
        .join("rauthy")
        .join("hiqlite")
        .join("logs");
    std::fs::create_dir_all(&rauthy).unwrap();
    std::fs::write(rauthy.join("0000.wal"), b"wal").unwrap();

    let fence = Volume::new();
    std::fs::create_dir_all(fence.path().join("hiqlite")).unwrap();
    std::fs::write(
        fence.path().join("hiqlite").join("FENCE"),
        rahi_ops::cell_lock::fence_content(),
    )
    .unwrap();

    let record = Volume::new();
    std::fs::write(
        record.path().join(rahi_ops::upgrade::STATE_FILE),
        br#"{"phase":"done"}"#,
    )
    .unwrap();

    let together = migrated_without_mark();
    std::fs::write(
        together.path().join(rahi_ops::upgrade::STATE_FILE),
        br#"{"phase":"done"}"#,
    )
    .unwrap();
    let logs = together.path().join("rauthy").join("hiqlite").join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("0000.wal"), b"wal").unwrap();

    vec![
        ("an app store alone", app_store),
        ("a Rauthy store alone", rauthy_store),
        ("043's fence alone", fence),
        ("043's transition record alone", record),
        ("all four together", together),
    ]
}

#[test]
fn every_entry_point_refuses_a_patched_era_volume_and_changes_nothing() {
    for (shape, volume) in fixtures() {
        let before = tree(volume.path());
        for verb in VERBS.iter().filter(|v| **v != "upgrade-cache") {
            let argv = argv_of(verb, volume.path());
            let args: Vec<&str> = argv.iter().map(String::as_str).collect();
            let run = volume.run(&args, true);
            let said = format!("{}{}", run.stdout, run.stderr);
            // Spec 060 D-5: the registration token verb opens neither store
            // and starts no Rauthy, so it is not one of B-10's store-opening
            // verbs and has no refusal to give; what follows the refusal
            // assertions still holds for it. Spec 058 D-9: nor are the
            // operator verbs, which only call a running rauthy. Named one by
            // one, so a later `idp` verb must refuse until its spec says
            // otherwise.
            if !matches!(
                *verb,
                "idp registration-token" | "idp blocks" | "idp unblock" | "idp delete-user"
            ) {
                assert_eq!(run.code, 2, "{shape}, {verb}: exit 2\n{said}");
                for needle in [
                    "spec 053 B-10",
                    "patched-dependency release",
                    "fresh volume",
                ] {
                    assert!(
                        said.contains(needle),
                        "{shape}, {verb}: names {needle:?}\n{said}"
                    );
                }
            }
            assert!(
                !volume.rauthy_ran(),
                "{shape}, {verb}: no Rauthy was started"
            );
            assert_eq!(
                tree(volume.path()),
                before,
                "{shape}, {verb}: the volume is exactly as found"
            );
        }
    }
}

#[test]
fn a_fresh_volume_and_one_this_release_created_and_stopped_start() {
    let volume = Volume::new();
    let first = volume.run(&["migrate"], false);
    assert_eq!(
        first.code, 0,
        "a fresh volume starts\n{}{}",
        first.stdout, first.stderr
    );
    let mark = std::fs::read_to_string(volume.path().join(UPSTREAM_MARK_FILE)).unwrap();
    assert!(mark.starts_with("rahi-upstream-era "), "{mark}");

    let again = volume.run(&["migrate"], false);
    assert_eq!(
        again.code, 0,
        "a volume this release created and stopped starts\n{}{}",
        again.stdout, again.stderr
    );
    let verify = volume.run(&["ledger", "verify"], false);
    assert_eq!(verify.code, 0, "{}{}", verify.stdout, verify.stderr);
}
