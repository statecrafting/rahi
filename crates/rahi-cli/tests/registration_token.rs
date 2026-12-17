//! Spec 060: `rahi idp registration-token` prints the token 052 D-6 derives
//! from the key set, to stdout only, refuses under `open` and `off`, and
//! changes nothing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use rahi_ops::KeySet;
use rahi_ops::rauthy_env::RauthySecrets;

/// A data directory holding the key set first boot mints (spec 031 B-2), of
/// which the verb reads only `keys/rauthy.json`.
struct Cell {
    dir: tempfile::TempDir,
    secrets: RauthySecrets,
}

impl Cell {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let keys = KeySet::at(dir.path().join("keys"));
        rahi_ops::keys::generate(&keys).unwrap();
        let secrets = keys.rauthy_secrets().unwrap();
        Self { dir, secrets }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn token(&self) -> String {
        self.secrets.registration_token()
    }

    /// Run the verb with `setting` as `RAHI_IDP_REGISTRATION` (unset when
    /// `None`) and `extra` on top of the cell's environment.
    fn run(&self, setting: Option<&str>, extra: &[(&str, &str)]) -> Run {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rahi"));
        cmd.args(["idp", "registration-token"])
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("RAHI_PUBLIC_URL", "https://cell.example")
            .env("RAHI_DATA_DIR", self.path())
            // Nothing listens here: the verb calls no rauthy (B-1).
            .env("RAHI_RAUTHY_ADDR", "127.0.0.1:9");
        if let Some(setting) = setting {
            cmd.env(rahi_idp::registration::ENV_REGISTRATION, setting);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        let out = cmd.output().unwrap();
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        }
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Every file under `root`, with its bytes.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

/// FR-001: under `token`, and with the setting unset since `token` is the
/// default (025 B-7), stdout is the token the supervisor gives rauthy and
/// one newline (B-5), stderr does not carry it, and the exit is `0`.
#[test]
fn under_token_the_verb_prints_the_derived_token_and_only_to_stdout() {
    let cell = Cell::new();
    for setting in [Some("token"), None] {
        let run = cell.run(setting, &[]);
        assert_eq!(run.code, 0, "{setting:?}: {}", run.stderr);
        assert_eq!(run.stdout, format!("{}\n", cell.token()), "{setting:?}");
        assert!(!run.stderr.contains(&cell.token()), "{setting:?}");
    }
}

/// FR-002: under `open` and `off` the verb exits nonzero, prints nothing to
/// stdout and names the setting on stderr; a setting that does not parse is
/// refused as `preflight` refuses it (052 D-9).
#[test]
fn under_open_and_off_the_verb_refuses_and_prints_no_token() {
    let cell = Cell::new();
    for setting in ["open", "off"] {
        let run = cell.run(Some(setting), &[]);
        assert_ne!(run.code, 0, "{setting}");
        assert!(run.stdout.is_empty(), "{setting}: {}", run.stdout);
        assert!(
            run.stderr
                .contains(&format!("RAHI_IDP_REGISTRATION is {setting}"))
                && run.stderr.contains("no registration token"),
            "{setting}: {}",
            run.stderr
        );
        assert!(!run.stderr.contains(&cell.token()), "{setting}");
    }
    let run = cell.run(Some("toke"), &[]);
    assert_ne!(run.code, 0);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr
            .contains("RAHI_IDP_REGISTRATION must be one of off, token, open"),
        "{}",
        run.stderr
    );
}

/// FR-003 (B-1): against a key set whose directory and files are read-only,
/// with no rauthy listening, the verb succeeds and leaves every file under
/// the data directory byte-identical, and creates none.
#[test]
fn the_verb_reads_a_read_only_key_set_and_changes_nothing() {
    let cell = Cell::new();
    let keys = cell.path().join("keys");
    let file = keys.join(rahi_ops::RAUTHY_SECRETS_FILE);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o400)).unwrap();
    std::fs::set_permissions(&keys, std::fs::Permissions::from_mode(0o500)).unwrap();
    let before = snapshot(cell.path());

    let run = cell.run(Some("token"), &[]);

    let after = snapshot(cell.path());
    std::fs::set_permissions(&keys, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("{}\n", cell.token()));
    assert_eq!(after, before, "nothing under the data directory changed");
}

/// FR-004 (B-3): with tracing at its most verbose the token is on stdout
/// and nowhere else, on success and on a failure.
#[test]
fn at_trace_the_token_reaches_stdout_only() {
    let cell = Cell::new();
    let trace = [("RUST_LOG", "trace"), ("RAHI_LOG", "trace")];
    let run = cell.run(Some("token"), &trace);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("{}\n", cell.token()));
    assert!(!run.stderr.contains(&cell.token()), "{}", run.stderr);

    // A failure: a public URL that does not parse is refused, and nothing
    // carries the token.
    let run = cell.run(Some("token"), &[("RAHI_PUBLIC_URL", "not a url"), trace[0]]);
    assert_ne!(run.code, 0);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(!run.stderr.contains(&cell.token()), "{}", run.stderr);
}
