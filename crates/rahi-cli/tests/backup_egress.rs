//! A backup to a bucket asks the manifest's egress ceiling first (spec 072).
//!
//! The test binary is the cell: a child process runs [`fixture_cell`] with a
//! verb and one of the manifests below, against a stand-in rauthy and a
//! stand-in bucket that count what reaches them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::process::Command;
use std::sync::{Arc, Mutex};

use axum::Router;
use base64::Engine as _;
use rahi_cli::Cell;
use rahi_edge::AppState;
use rahi_ops::KeySet;
use rahi_ops::backup_egress::{ACTOR, SERVICE};
use rahi_store::{EncKey, EncKeys, Migration, StoreSecrets};

/// The libtest name of the fixture's process entry.
const FIXTURE: &str = "fixture_cell";
/// Set on a child to the verb the fixture runs.
const VERB: &str = "RAHI_TEST_FIXTURE_VERB";
/// Set on a child to the manifest it carries.
const CEILING: &str = "RAHI_TEST_CEILING";

macro_rules! ceiling {
    ($grants:literal) => {
        concat!(
            "schema_version = \"1.0.0\"\n[app]\nname = \"egress-cell\"\n",
            "org = \"rahi-tests\"\n",
            $grants,
            "[ledger]\nschema_version = \"1.0.0\"\nmax_record_bytes = 65536\n",
            "[observability]\nmetrics_path = \"/metrics\"\notel = false\n",
            "[auth]\noperator_role = \"egress-operator\"\n",
            "[contract]\nversion = \"1.0.0\"\n",
        )
    };
}

/// No grant, and no `rahi-backup` service.
const BARE: &str = ceiling!("");
/// The stand-in bucket's address, granted as B-3 writes it.
const GRANTED: &str = ceiling!(
    r#"[resources]
egress = ["127.0.0.1"]
[[capabilities]]
id = "backup-egress"
kind = "http.egress"
resource = "127.0.0.1"
[services.rahi-backup]
capabilities = ["backup-egress"]
"#
);
/// The endpoint's host, and not its buckets.
const ENDPOINT_ONLY: &str = ceiling!(
    r#"[resources]
egress = ["s3.localhost"]
[[capabilities]]
id = "backup-egress"
kind = "http.egress"
resource = "s3.localhost"
[services.rahi-backup]
capabilities = ["backup-egress"]
"#
);

macro_rules! cell {
    ($name:ident, $manifest:ident) => {
        struct $name;
        impl Cell for $name {
            fn manifest() -> &'static str {
                $manifest
            }
            fn migrations() -> &'static [Migration] {
                &[]
            }
            fn routes(_state: AppState) -> Router {
                Router::new()
            }
        }
    };
}
cell!(Bare, BARE);
cell!(Granted, GRANTED);
cell!(EndpointOnly, ENDPOINT_ONLY);

#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    let env = rahi_cli::process_env();
    let code = match std::env::var(CEILING).unwrap().as_str() {
        "granted" => rahi_cli::run_with::<Granted>(&args, &env),
        "endpoint-only" => rahi_cli::run_with::<EndpointOnly>(&args, &env),
        _ => rahi_cli::run_with::<Bare>(&args, &env),
    };
    std::process::exit(code);
}

/// A loopback port no concurrently running test process was handed (spec
/// 030 D-10), as every copy of this allocator in the workspace.
fn loopback_port() -> u16 {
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
            return port;
        }
    }
}

/// The requests a stand-in received, as `METHOD path`.
type Asked = Arc<Mutex<Vec<String>>>;

struct Stub {
    addr: String,
    asked: Asked,
    _runtime: tokio::runtime::Runtime,
}

impl Stub {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn counted(app: Router) -> (Router, Asked) {
    let asked: Asked = Arc::default();
    let log = asked.clone();
    let app = app.layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            log.lock()
                .unwrap()
                .push(format!("{} {}", request.method(), request.uri().path()));
            next.run(request)
        },
    ));
    (app, asked)
}

/// A bucket that takes every upload and holds nothing.
fn stub_bucket() -> Stub {
    use axum::http::{Method, StatusCode};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (app, asked) = counted(Router::new().fallback(|method: Method| async move {
        if method == Method::PUT {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        }
    }));
    runtime.spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Stub {
        addr,
        asked,
        _runtime: runtime,
    }
}

/// A stand-in rauthy: health, the backup admin's login and the backup routes,
/// as `cli.rs` has it.
fn stub_rauthy() -> Stub {
    use axum::routing::{get, post};
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    // Every accepted trigger records the second it arrived in, which is
    // what the file name carries.
    let taken: std::sync::Arc<std::sync::Mutex<Vec<i64>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let list = taken.clone();
    let code = "a".repeat(48);
    let login_code = code.clone();
    let app = axum::Router::new()
        .route("/auth/v1/health", get(|| async { "ok" }))
        // The login reads its redirect URI from the issuer (037 D-11).
        .route(
            "/auth/v1/.well-known/openid-configuration",
            get(|| async {
                serde_json::json!({"issuer": "http://127.0.0.1/auth/v1/"}).to_string()
            }),
        )
        .route(
            "/auth/v1/oidc/session",
            post(|| async {
                (
                    [(axum::http::header::SET_COOKIE, "RauthySession=stub; Path=/")],
                    serde_json::json!({"csrf_token": "stub-csrf"}).to_string(),
                )
            }),
        )
        // Difficulty zero: any counter solves it, so the verb's own solver
        // returns at once and the stub stays a stub.
        .route("/auth/v1/pow", post(|| async { "1:0:0:salt:hash:" }))
        .route(
            "/auth/v1/oidc/authorize",
            post(move || {
                let code = code.clone();
                async move { serde_json::json!({"code": code, "exp": 60}).to_string() }
            }),
        )
        .route(
            "/auth/v1/users/webauthn_start",
            post(move || {
                let code = login_code.clone();
                async move {
                    serde_json::json!({
                        "code": code,
                        "rcr": {"publicKey": {"challenge": "c3R1Yg"}},
                    })
                    .to_string()
                }
            }),
        )
        .route("/auth/v1/users/webauthn_finish", post(|| async { "{}" }))
        .route(
            "/auth/v1/backup",
            get(move || {
                let taken = list.lock().unwrap().clone();
                async move {
                    let local: Vec<serde_json::Value> = taken
                        .iter()
                        .map(|ts| {
                            serde_json::json!({
                                "name": format!("backup_node_1_{ts}.sqlite"),
                                "last_modified": ts,
                                "size": 6,
                            })
                        })
                        .collect();
                    serde_json::json!({"local": local, "s3": []}).to_string()
                }
            })
            .post(move || {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs() as i64;
                taken.lock().unwrap().push(now);
                async { "" }
            }),
        )
        .route("/auth/v1/backup/local/{name}", get(|| async { "rauthy" }));
    let (app, asked) = counted(app);
    runtime.spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Stub {
        addr,
        asked,
        _runtime: runtime,
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

/// One migrated volume, its rauthy and its bucket.
struct Cellar {
    dir: tempfile::TempDir,
    env: Vec<(String, String)>,
    rauthy: Stub,
    bucket: Stub,
}

impl Cellar {
    fn new(ceiling: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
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
        // Spec 037 B-1: the key set carries the backup admin's passkey,
        // because rauthy's backup routes take an admin session and the API
        // key above is refused on them.
        let passkey_config = rahi_types::Config::from_env(&std::collections::BTreeMap::from([(
            "RAHI_PUBLIC_URL",
            "http://localhost:8080",
        )]))
        .unwrap();
        keys.write(
            rahi_ops::BACKUP_PASSKEY_FILE,
            rahi_ops::rauthy_session::Passkey::generate(&passkey_config)
                .unwrap()
                .to_json()
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
        let rauthy = stub_rauthy();
        let bucket = stub_bucket();
        let port = || format!("127.0.0.1:{}", loopback_port());
        let env = [
            ("RAHI_PUBLIC_URL", "http://localhost:8080".to_owned()),
            ("RAHI_DATA_DIR", dir.path().display().to_string()),
            ("RAHI_HIQLITE_API_ADDR", port()),
            ("RAHI_HIQLITE_RAFT_ADDR", port()),
            ("RAHI_LISTEN_ADDR", port()),
            ("RAHI_RAUTHY_ADDR", rauthy.addr.clone()),
            ("RAHI_RAUTHY_MODE", "none".to_owned()),
            ("RAHI_BACKUP_S3_ENDPOINT", format!("http://{}", bucket.addr)),
            ("RAHI_BACKUP_S3_PATH_STYLE", "true".to_owned()),
            ("RAHI_BACKUP_S3_ACCESS_KEY", "access".to_owned()),
            ("RAHI_BACKUP_S3_SECRET_KEY", "secret".to_owned()),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .to_vec();
        let cell = Self {
            dir,
            env,
            rauthy,
            bucket,
        };
        let run = cell.run(ceiling, "migrate --adopt-manifest");
        assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
        cell
    }

    fn set(&mut self, key: &str, value: String) {
        self.env.retain(|(k, _)| k != key);
        self.env.push((key.to_owned(), value));
    }

    fn run(&self, ceiling: &str, verb: &str) -> Run {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", FIXTURE, "--nocapture", "--test-threads=1"]);
        for (k, _) in std::env::vars() {
            if k.starts_with("RAHI_") {
                cmd.env_remove(k);
            }
        }
        cmd.envs(self.env.iter().map(|(k, v)| (k, v)))
            .env(VERB, verb)
            .env(CEILING, ceiling);
        let out = cmd.output().unwrap();
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    /// The denials in the chain, read through `ledger export`.
    fn denials(&self, ceiling: &str) -> Vec<serde_json::Value> {
        let path = self.dir.path().join("chain.jsonl");
        let run = self.run(ceiling, &format!("ledger export {}", path.display()));
        assert_eq!(run.code, 0, "{}", run.stderr);
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|record| record["payload"]["outcome"] == "deny")
            .collect()
    }

    fn assert_untouched(&self) {
        assert_eq!(self.rauthy.asked(), Vec::<String>::new(), "rauthy");
        assert_eq!(self.bucket.asked(), Vec::<String>::new(), "the bucket");
        assert!(!self.dir.path().join("backups").exists());
        let snapshots = self
            .dir
            .path()
            .join("app-store")
            .join("state_machine")
            .join("backups");
        let taken = std::fs::read_dir(snapshots).map_or(0, Iterator::count);
        assert_eq!(taken, 0, "no app snapshot was taken");
    }
}

/// AC-1 and, on the same volume, AC-4: the refusal is one record and nothing
/// was contacted; a directory is not asked about.
#[test]
fn an_ungranted_bucket_is_refused_before_any_work_and_a_directory_is_not_asked_about() {
    let cell = Cellar::new("bare");
    let run = cell.run("bare", "backup --to s3://cell-backups/prod");
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    cell.assert_untouched();
    for part in [
        "error: denied: kernel:",
        "The refusal is in the ledger",
        "rahi-backup",
        "resource = \"127.0.0.1\"",
        "rahi migrate --adopt-manifest",
    ] {
        assert!(run.stderr.contains(part), "{part}: {}", run.stderr);
    }
    let denials = cell.denials("bare");
    assert_eq!(denials.len(), 1, "{denials:?}");
    let decision = &denials[0]["payload"];
    assert_eq!(decision["actor"], ACTOR);
    assert_eq!(decision["kind"], "http.egress");
    assert_eq!(decision["payload"]["service"], SERVICE);
    assert_eq!(decision["payload"]["host"], "127.0.0.1");
    assert!(run.stderr.contains(denials[0]["id"].as_str().unwrap()));

    let elsewhere = tempfile::tempdir().unwrap();
    let run = cell.run(
        "bare",
        &format!("backup --to {}", elsewhere.path().display()),
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 1);
    assert_eq!(cell.denials("bare").len(), 1);
    assert_eq!(cell.bucket.asked(), Vec::<String>::new());
}

/// AC-2.
#[test]
fn a_granted_bucket_receives_one_archive() {
    let cell = Cellar::new("granted");
    let run = cell.run("granted", "backup --to s3://cell-backups/prod");
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("s3://cell-backups/prod/rahi-backup-"),
        "{}",
        run.stdout
    );
    let uploads: Vec<String> = cell
        .bucket
        .asked()
        .into_iter()
        .filter(|asked| asked.starts_with("PUT /cell-backups/prod/rahi-backup-"))
        .collect();
    assert_eq!(uploads.len(), 1, "{:?}", cell.bucket.asked());
    assert_eq!(cell.denials("granted").len(), 0);
}

/// AC-3: a grant for the endpoint alone does not cover the bucket's own host.
#[test]
fn a_grant_for_the_endpoint_alone_does_not_cover_the_buckets_host() {
    let mut cell = Cellar::new("endpoint-only");
    let port = cell.bucket.addr.rsplit(':').next().unwrap().to_owned();
    cell.set(
        "RAHI_BACKUP_S3_ENDPOINT",
        format!("http://s3.localhost:{port}"),
    );
    cell.set("RAHI_BACKUP_S3_PATH_STYLE", "false".to_owned());
    let run = cell.run("endpoint-only", "backup --to s3://cell-backups/prod");
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stderr.contains("cell-backups.s3.localhost"),
        "{}",
        run.stderr
    );
    cell.assert_untouched();
    let denials = cell.denials("endpoint-only");
    assert_eq!(denials.len(), 1, "{denials:?}");
    assert_eq!(
        denials[0]["payload"]["payload"]["host"],
        "cell-backups.s3.localhost"
    );
}

/// B-5: a manifest the chain has not adopted grants nothing yet, and a
/// directory backup can still be taken before the deploy step.
#[test]
fn an_unadopted_grant_is_stale_and_a_directory_backup_still_runs() {
    let cell = Cellar::new("bare");
    let run = cell.run("granted", "backup --to s3://cell-backups/prod");
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stderr.contains("rahi migrate --adopt-manifest"),
        "{}",
        run.stderr
    );
    cell.assert_untouched();
    let run = cell.run("granted", "backup");
    assert_eq!(run.code, 0, "{}", run.stderr);
}

/// B-6, and a missing setting is reported before the node is opened.
#[test]
fn preflight_names_the_missing_grant_and_a_missing_setting_is_exit_3() {
    let mut cell = Cellar::new("bare");
    let run = cell.run("bare", "preflight");
    assert!(
        run.stdout.contains("WARN backup_egress: ") && run.stdout.contains("127.0.0.1"),
        "{}",
        run.stdout
    );
    cell.set("RAHI_BACKUP_S3_ENDPOINT", String::new());
    let run = cell.run("bare", "preflight");
    assert!(
        run.stdout.contains("PASS backup_egress: "),
        "{}",
        run.stdout
    );
    let run = cell.run("bare", "backup --to s3://cell-backups/prod");
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert!(
        run.stderr.contains("RAHI_BACKUP_S3_ENDPOINT is required"),
        "{}",
        run.stderr
    );
    assert!(cell.bucket.asked().is_empty());
}
