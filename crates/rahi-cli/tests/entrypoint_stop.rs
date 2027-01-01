//! Spec 031 D-11: a stop that arrives while the entry script is still at
//! `first-boot` or `migrate`.
//!
//! In a container the script's shell is PID 1, and the kernel drops a SIGTERM
//! that PID 1 has no handler for. So on Linux each script here runs as PID 1
//! of a PID namespace of its own, which is what a container gives it; that
//! needs root or a `sudo` that asks nothing, which CI has. Elsewhere the
//! scripts run as plain processes.
//!
//! `rahi` on the script's PATH is a stand-in: its `migrate` is either the
//! real verb over a cell with slow migrations (this test binary), or a few
//! lines of shell, and its `supervise` only says that it ran.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::fs::File;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axum::Router;
use rahi_cli::Cell;
use rahi_edge::{AppState, Route};
use rahi_store::Migration;

use stop_fixture::{FIXTURE, FIXTURE_VERB, Node};

const MANIFEST: &str = r#"schema_version = "1.0.0"

[app]
name = "slow-migrations"
org = "rahi-tests"

[resources]
tables = ["items"]

[[capabilities]]
id = "items-read"
kind = "db.read"
resource = "items"

[services.items]
capabilities = ["items-read"]

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "slow-migrations-operator"

[contract]
version = "1.0.0"
"#;

/// Together longer than the ten seconds a stop leaves `migrate` (spec 048
/// B-3), each alone short enough to end soon after them.
const SLOW_MIGRATIONS: u32 = 12;
const SLOW_ROWS: u32 = 8_000_000;

static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    (1..=SLOW_MIGRATIONS)
        .map(|n| {
            let sql = format!(
                "CREATE TABLE slow_{n} AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < {SLOW_ROWS}) \
                 SELECT count(*) AS n FROM c"
            );
            Migration::new(
                n,
                Box::leak(format!("slow_{n}").into_boxed_str()),
                Box::leak(sql.into_boxed_str()),
            )
            .additive()
        })
        .collect()
});

struct SlowCell;

impl Cell for SlowCell {
    fn manifest() -> &'static str {
        MANIFEST
    }
    fn migrations() -> &'static [Migration] {
        &MIGRATIONS
    }
    fn routes(_state: AppState) -> Router {
        Router::new()
    }
    fn exposed() -> Vec<Route> {
        Vec::new()
    }
}

/// The process entry of the cell with slow migrations.
#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<SlowCell>(
        &args,
        &rahi_cli::process_env(),
    ));
}

/// A `migrate` that stops as the real one does: on the signal, with exit 3.
const MIGRATE_UNTIL_STOPPED: &str = "trap 'echo migrate-got-the-stop; exit 3' TERM
  echo migrate-began
  i=0
  while [ \"$i\" -lt 200 ]; do sleep 0.1; i=$((i + 1)); done
  echo migrate-ended-by-itself";

const FIRST_BOOT: &str = "echo first-boot-ran";

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

/// The image's entry script.
fn entrypoint() -> String {
    std::fs::read_to_string(repo("docker/entrypoint.sh")).unwrap()
}

/// The script the three-replica overlay runs in its place.
fn n3_script() -> String {
    let yaml = std::fs::read_to_string(repo("deploy/n3/replicas.yaml")).unwrap();
    assert!(yaml.contains(r#"command: ["/bin/sh", "-ec"]"#));
    let (_, block) = yaml.split_once("            - |\n").unwrap();
    block
        .lines()
        .map(|line| line.strip_prefix("              ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One start of an entry script.
struct Start {
    child: Child,
    log: PathBuf,
    /// Names this start's processes in `/proc`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    token: String,
}

impl Start {
    fn new(node: &Node, script: &str, first_boot: &str, migrate: &str) -> Self {
        static STARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = STARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let token = format!("entry-{}-{n}", std::process::id());
        let bin = node.root.path().join(format!("bin-{n}"));
        std::fs::create_dir_all(&bin).unwrap();
        let rahi = bin.join("rahi");
        std::fs::write(
            &rahi,
            format!(
                "#!/bin/sh\ncase \"$1\" in\nfirst-boot)\n  {first_boot}\n  ;;\nmigrate)\n  \
                 echo \"migrate's parent is $PPID\"\n  {migrate}\n  ;;\nsupervise) echo \
                 supervise-ran ;;\nesac\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&rahi, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut cmd = as_pid_one();
        cmd.arg("env");
        cmd.args(node.env.iter().map(|(k, v)| format!("{k}={v}")));
        cmd.arg(format!(
            "PATH={}:{}",
            bin.display(),
            std::env::var("PATH").unwrap()
        ));
        cmd.args(["/bin/sh", "-ec", script, &token]);
        let log = node.root.path().join(format!("log-{n}"));
        let out = File::create(&log).unwrap();
        cmd.stdout(out.try_clone().unwrap()).stderr(out);
        Self {
            child: cmd.spawn().unwrap(),
            log,
            token,
        }
    }

    fn logs(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }

    /// Wait until `seen` holds, while the script runs.
    fn wait_until(&mut self, what: &str, seen: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !seen(&self.logs()) {
            let ended = self.child.try_wait().unwrap();
            assert!(ended.is_none(), "{what}: ended first\n{}", self.logs());
            assert!(Instant::now() < deadline, "{what}\n{}", self.logs());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The script's shell as this process sees it.
    fn shell(&self) -> Option<u32> {
        #[cfg(target_os = "linux")]
        {
            std::fs::read_dir("/proc").unwrap().find_map(|entry| {
                let dir = entry.ok()?.path();
                let pid: u32 = dir.file_name()?.to_str()?.parse().ok()?;
                let cmdline = std::fs::read(dir.join("cmdline")).ok()?;
                let status = std::fs::read_to_string(dir.join("status")).ok()?;
                let inner = status.lines().find(|l| l.starts_with("NSpid:"))?;
                let ids: Vec<&str> = inner.split_whitespace().skip(1).collect();
                (ids.len() > 1
                    && ids.last() == Some(&"1")
                    && String::from_utf8_lossy(&cmdline).contains(&self.token))
                .then_some(pid)
            })
        }
        #[cfg(not(target_os = "linux"))]
        Some(self.child.id())
    }

    fn signal(&self, name: &str) -> bool {
        self.shell().is_some_and(|pid| {
            Command::new("kill")
                .args([format!("-{name}"), pid.to_string()])
                .status()
                .unwrap()
                .success()
        })
    }

    /// The exit code, once the script has ended.
    fn finish(mut self, within: Duration) -> (Option<i32>, String) {
        let deadline = Instant::now() + within;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return (status.code(), self.logs());
            }
            assert!(
                Instant::now() < deadline,
                "the script did not end within {within:?}\n{}",
                self.logs()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Start {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.signal("KILL");
            let _ = self.child.wait();
        }
    }
}

/// A command whose arguments run as PID 1 of a new PID namespace, as this
/// user.
#[cfg(target_os = "linux")]
fn as_pid_one() -> Command {
    let id = |flag: &str| {
        let out = Command::new("id").arg(flag).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let (uid, gid) = (id("-u"), id("-g"));
    let mut cmd = if uid == "0" {
        Command::new("unshare")
    } else {
        let mut sudo = Command::new("sudo");
        sudo.args(["-n", "unshare"]);
        sudo
    };
    cmd.args(["--pid", "--fork", "--mount-proc", "setpriv"]);
    cmd.args(["--reuid", &uid, "--regid", &gid, "--clear-groups"]);
    cmd
}

#[cfg(not(target_os = "linux"))]
fn as_pid_one() -> Command {
    Command::new("env")
}

/// Whether this machine lets the scripts run as PID 1. CI must.
fn can_run() -> bool {
    let can = as_pid_one()
        .arg("true")
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(
        can || std::env::var_os("CI").is_none(),
        "CI gives no PID namespace, so spec 031 D-11 is not tested"
    );
    if !can {
        eprintln!("skipped: a PID namespace needs root or a sudo that asks nothing");
    }
    can
}

fn assert_parent_is_pid_one(log: &str) {
    if cfg!(target_os = "linux") {
        assert!(log.contains("migrate's parent is 1\n"), "{log}");
    }
}

#[test]
fn a_stop_during_a_slow_migrate_closes_the_store_and_the_next_start_completes() {
    if !can_run() {
        return;
    }
    let node = Node::new();
    let marker = node.data_dir.join("app-store/state_machine/lock");
    let migrate = format!(
        "{FIXTURE_VERB}=\"$*\" exec '{}' {FIXTURE} --exact --nocapture --test-threads=1",
        std::env::current_exe().unwrap().display()
    );

    let mut start = Start::new(&node, &entrypoint(), FIRST_BOOT, &migrate);
    start.wait_until("the store is open", |_| marker.exists());
    // The marker is written as the node starts; the migrations follow.
    std::thread::sleep(Duration::from_secs(3));
    assert!(marker.exists() && !start.logs().contains("migrate: schema_version"));
    assert!(start.signal("TERM"));
    let (code, log) = start.finish(Duration::from_secs(50));
    assert_parent_is_pid_one(&log);
    assert_eq!(
        code,
        Some(3),
        "`migrate`'s own code for a cut-off run\n{log}"
    );
    assert!(log.contains("stopped: a stop was requested"), "{log}");
    assert!(!log.contains("supervise-ran"), "{log}");
    assert!(!marker.exists(), "the store was not closed\n{log}");

    let next = Start::new(&node, &entrypoint(), FIRST_BOOT, &migrate);
    let (code, log) = next.finish(Duration::from_secs(120));
    assert_eq!(code, Some(0), "{log}");
    assert!(
        log.contains(&format!("-> {SLOW_MIGRATIONS}, applied:")),
        "the migrations the stop cut off were not applied\n{log}"
    );
    assert!(log.contains("supervise-ran"), "{log}");
    assert!(!marker.exists(), "{log}");
}

#[test]
fn a_stop_reaches_migrate_and_nothing_starts_after_it() {
    if !can_run() {
        return;
    }
    for script in [entrypoint(), n3_script()] {
        let node = Node::new();
        let mut start = Start::new(&node, &script, FIRST_BOOT, MIGRATE_UNTIL_STOPPED);
        start.wait_until("migrate began", |log| log.contains("migrate-began"));
        assert!(start.signal("TERM"));
        let (code, log) = start.finish(Duration::from_secs(10));
        assert_parent_is_pid_one(&log);
        assert_eq!(code, Some(3), "{log}");
        assert!(log.contains("migrate-got-the-stop"), "{log}");
        assert!(!log.contains("supervise-ran"), "{log}");
    }
}

#[test]
fn a_stop_during_first_boot_lets_it_finish_and_starts_nothing() {
    if !can_run() {
        return;
    }
    // A signal passed on would end this at once: it has no handler, as the
    // real `first-boot` has none.
    let first_boot = "echo first-boot-began; sleep 2; echo first-boot-ended";
    for script in [entrypoint(), n3_script()] {
        let node = Node::new();
        let mut start = Start::new(&node, &script, first_boot, "echo migrate-ran");
        start.wait_until("first-boot began", |log| log.contains("first-boot-began"));
        assert!(start.signal("TERM"));
        let (code, log) = start.finish(Duration::from_secs(10));
        assert_eq!(code, Some(0), "{log}");
        assert!(log.contains("first-boot-ended"), "{log}");
        assert!(!log.contains("migrate-ran"), "{log}");
        assert!(!log.contains("supervise-ran"), "{log}");
    }
}

#[test]
fn a_step_that_fails_keeps_its_exit_code_and_a_follower_carries_on_at_n3() {
    if !can_run() {
        return;
    }
    let node = Node::new();
    // (script, first-boot, migrate, the exit code, whether supervise runs)
    let cases = [
        (entrypoint(), FIRST_BOOT, "exit 0", 0, true),
        (entrypoint(), FIRST_BOOT, "exit 2", 2, false),
        (entrypoint(), FIRST_BOOT, "exit 4", 4, false),
        (entrypoint(), "exit 3", "exit 0", 3, false),
        (n3_script(), FIRST_BOOT, "exit 0", 0, true),
        (n3_script(), FIRST_BOOT, "exit 2", 0, true),
        (n3_script(), FIRST_BOOT, "exit 4", 4, false),
        (n3_script(), "exit 3", "exit 0", 3, false),
    ];
    for (script, first_boot, migrate, want, supervises) in cases {
        let start = Start::new(&node, &script, first_boot, migrate);
        let (code, log) = start.finish(Duration::from_secs(10));
        assert_eq!(code, Some(want), "{first_boot} / {migrate}\n{log}");
        assert_eq!(
            log.contains("supervise-ran"),
            supervises,
            "{migrate}\n{log}"
        );
    }
}
