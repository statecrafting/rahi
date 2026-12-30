//! The backup verb (spec 030 FR-001): all four parts, or no archive.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use rahi_ops::archive::{self, APP_DIR, KEYS_DIR, RAUTHY_DIR};
use rahi_ops::backup::{self, Destination};
use rahi_ops::{KeySet, backups_dir};
use rahi_types::Error;

#[tokio::test]
async fn one_archive_holds_every_part() {
    let dir = tempfile::tempdir().unwrap();
    let stub = common::stub(b"rauthy-snapshot-bytes", false).await;
    let config = common::config(dir.path(), stub.addr);
    let keys = common::write_keys(&config.keys_dir());
    let store = common::open_store(&config, &keys).await;
    let ledger = common::open_ledger(&store, &keys).await;
    let hash = ledger.genesis_parent().to_string();

    let env: BTreeMap<&str, &str> = BTreeMap::new();
    let outcome = backup::run(
        &store,
        &stub.api(),
        &keys,
        &hash,
        &Destination::default_for(&config),
        &env,
    )
    .await
    .expect("a backup with every part present");

    assert!(outcome.name.starts_with(archive::NAME_PREFIX));
    assert!(outcome.name.ends_with(archive::NAME_SUFFIX));
    let path = backups_dir(&config).join(&outcome.name);
    assert!(path.is_file(), "the archive landed at {}", path.display());
    assert_eq!(outcome.location, path.display().to_string());
    assert!(
        std::fs::read_dir(backups_dir(&config)).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".partial")),
        "no partial file is left behind"
    );

    let sealed = std::fs::read(&path).unwrap();
    let (manifest, parts) = archive::open(&sealed, &keys.backup_identity().unwrap())
        .expect("the deployment's key opens its own archive");
    assert_eq!(manifest, outcome.manifest);
    assert_eq!(manifest.manifest_hash, hash);
    let dirs = |d: &str| parts.iter().filter(|p| p.dir() == d).count();
    assert_eq!(dirs(APP_DIR), 1, "one app snapshot");
    assert_eq!(dirs(RAUTHY_DIR), 1, "one rauthy snapshot");
    // Every file in the key directory, named rather than counted: the
    // required set, rauthy's own secrets, and the backup admin's passkey
    // (spec 037 B-1). The passkey is not in `REQUIRED`, because a key set
    // minted before that spec has none; it is in the archive, because a
    // restored cell needs the private key whose registration the restored
    // rauthy holds.
    let mut key_parts: Vec<&str> = parts
        .iter()
        .filter(|p| p.dir() == KEYS_DIR)
        .map(rahi_ops::archive::Part::name)
        .collect();
    key_parts.sort_unstable();
    assert_eq!(
        key_parts,
        vec![
            "backup.key",
            "backup_passkey.json",
            "hiqlite.json",
            "ledger.key",
            "rauthy.json",
            "rauthy_admin_token",
            "session.key",
        ]
    );
    for required in KeySet::REQUIRED {
        assert!(key_parts.contains(&required), "{required} is carried");
    }
    let rauthy = parts.iter().find(|p| p.dir() == RAUTHY_DIR).unwrap();
    assert_eq!(rauthy.bytes, b"rauthy-snapshot-bytes");
    let (triggers, fetched, taken) = {
        let log = stub.log.lock().unwrap();
        (log.triggers, log.fetched.clone(), log.taken.clone())
    };
    assert_eq!(triggers, 1, "rauthy was asked for exactly one snapshot");
    // The snapshot fetched is the one this trigger produced, named for the
    // second it was issued at (spec 037 B-1).
    let expected = format!("backup_node_1_{}.sqlite", taken[0]);
    assert_eq!(rauthy.name(), expected);
    assert_eq!(fetched, vec![expected]);

    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn no_rauthy_means_no_archive() {
    let dir = tempfile::tempdir().unwrap();
    let stub = common::stub(b"x", false).await;
    let config = common::config(dir.path(), stub.addr);
    let api = stub.api();
    drop(stub);
    let keys = common::write_keys(&config.keys_dir());
    let store = common::open_store(&config, &keys).await;

    let env: BTreeMap<&str, &str> = BTreeMap::new();
    let err = backup::run(
        &store,
        &api,
        &keys,
        "hash",
        &Destination::default_for(&config),
        &env,
    )
    .await
    .expect_err("no rauthy, no backup");
    assert!(matches!(err, Error::Upstream(_)), "{err}");
    assert!(
        !backups_dir(&config).exists(),
        "nothing was written to the destination"
    );
    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_refused_token_is_unauthorized_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let stub = common::stub(b"x", true).await;
    let config = common::config(dir.path(), stub.addr);
    let keys = common::write_keys(&config.keys_dir());
    let store = common::open_store(&config, &keys).await;

    let env: BTreeMap<&str, &str> = BTreeMap::new();
    let err = backup::run(
        &store,
        &stub.api(),
        &keys,
        "hash",
        &Destination::default_for(&config),
        &env,
    )
    .await
    .expect_err("a refused token is not a backup");
    assert!(matches!(err, Error::Unauthorized(_)), "{err}");
    assert!(!backups_dir(&config).exists());
    store.shutdown().await.unwrap();
}

#[test]
fn a_destination_parses_dirs_and_buckets() {
    assert_eq!(
        Destination::parse("/data/backups").unwrap(),
        Destination::Dir("/data/backups".into())
    );
    assert_eq!(
        Destination::parse("s3://cell-backups/prod/").unwrap(),
        Destination::S3 {
            bucket: "cell-backups".to_owned(),
            prefix: "prod".to_owned()
        }
    );
    assert!(Destination::parse("s3://").is_err());
}

#[test]
fn seal_refuses_a_manifest_that_is_incomplete_or_stale() {
    let identity = age::pq::Identity::generate();
    let parts = vec![
        archive::Part::new(APP_DIR, "a.sqlite", b"a".to_vec()),
        archive::Part::new(RAUTHY_DIR, "r.sqlite", b"r".to_vec()),
    ];
    let manifest = archive::ArchiveManifest::over(&parts, 0, "h".to_owned(), None);
    let err = archive::seal(&parts, &manifest, &identity.to_public()).unwrap_err();
    assert!(matches!(err, Error::Validation(_)), "no keys/ part: {err}");

    let mut parts = parts;
    parts.push(archive::Part::new(KEYS_DIR, "k", b"k".to_vec()));
    let manifest = archive::ArchiveManifest::over(&parts, 0, "h".to_owned(), None);
    parts[0].bytes = b"changed".to_vec();
    let err = archive::seal(&parts, &manifest, &identity.to_public()).unwrap_err();
    assert!(
        matches!(err, Error::Validation(_)),
        "a part changed after hashing: {err}"
    );
}

#[test]
fn utc_stamp_is_the_expected_calendar() {
    assert_eq!(rahi_ops::utc_stamp(0), "19700101T000000Z");
    assert_eq!(rahi_ops::utc_stamp(1_767_225_600), "20260101T000000Z");
    assert_eq!(rahi_ops::utc_stamp(951_782_400), "20000229T000000Z");
}

#[tokio::test]
async fn an_existing_future_rauthy_snapshot_is_not_fresh() {
    if !common::disposable_process("an_existing_future_rauthy_snapshot_is_not_fresh", 10) {
        return;
    }
    let stub = common::stub(b"old snapshot", false).await;
    stub.log
        .lock()
        .unwrap()
        .taken
        .push(i64::try_from(rahi_ops::unix_now()).unwrap() + 3600);
    let result = stub
        .api()
        .backup_within(std::time::Duration::from_secs(1))
        .await;
    assert!(matches!(result, Err(Error::Upstream(_))), "{result:?}");
    let log = stub.log.lock().unwrap();
    assert_eq!(
        log.triggers, 0,
        "wait for the future timestamp before triggering"
    );
    assert!(
        log.fetched.is_empty(),
        "never download a pre-existing snapshot"
    );
}

/// Every HTTP phase spends the same budget, including login and the final
/// successful download. The server deliberately finishes after the caller.
#[tokio::test]
async fn slow_backup_calls_and_late_success_obey_one_deadline() {
    if !common::disposable_process("slow_backup_calls_and_late_success_obey_one_deadline", 20) {
        return;
    }
    use std::time::{Duration, Instant};
    for (method, path, occurrence) in [
        ("POST", "/auth/v1/oidc/session", 0),
        ("GET", "/auth/v1/backup", 0),
        ("POST", "/auth/v1/backup", 0),
        ("GET", "/auth/v1/backup", 1),
        ("GET", "/auth/v1/backup", 2),
        ("GET", "/auth/v1/backup", 2),
    ] {
        let stub = common::delayed_stub(
            b"fresh snapshot",
            false,
            method,
            path,
            occurrence,
            Duration::from_millis(400),
        )
        .await;
        let started = Instant::now();
        let result = stub.api().backup_within(Duration::from_millis(150)).await;
        assert!(
            matches!(&result, Err(rahi_types::Error::Upstream(text)) if text.contains("deadline") && text.contains("150 ms")),
            "{method} {path} #{occurrence}: {result:?}"
        );
        assert!(
            started.elapsed() < Duration::from_millis(350),
            "{method} {path}: {:?}",
            started.elapsed()
        );
        // Let the server and retained worker finish. A late listing must not
        // advance to a download, and a late login must not trigger a backup.
        tokio::time::sleep(Duration::from_millis(450)).await;
        assert!(stub.log.lock().unwrap().fetched.is_empty());
        if path == "/auth/v1/oidc/session" {
            assert_eq!(stub.log.lock().unwrap().triggers, 0);
        }
    }
    // The download name is chosen by the real trigger, so delay by prefix.
    let stub = common::delayed_stub(
        b"fresh snapshot",
        false,
        "GET",
        "/auth/v1/backup/local/",
        0,
        Duration::from_millis(400),
    )
    .await;
    let started = Instant::now();
    let result = stub.api().backup_within(Duration::from_millis(150)).await;
    assert!(
        matches!(&result, Err(rahi_types::Error::Upstream(text)) if text.contains("deadline")),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_millis(350));
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(
        stub.log.lock().unwrap().fetched.len(),
        1,
        "the late successful download really ran"
    );
}

#[tokio::test]
async fn queued_backup_expires_without_logging_in_or_triggering() {
    if !common::disposable_process("queued_backup_expires_without_logging_in_or_triggering", 10) {
        return;
    }
    use std::time::{Duration, Instant};
    let stub = common::delayed_stub(
        b"fresh snapshot",
        false,
        "POST",
        "/auth/v1/backup",
        0,
        Duration::from_millis(600),
    )
    .await;
    let first_api = stub.api();
    let first =
        tokio::spawn(async move { first_api.backup_within(Duration::from_millis(250)).await });
    tokio::time::timeout(Duration::from_secs(2), async {
        while stub.log.lock().unwrap().triggers == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let started = Instant::now();
    let queued = stub.api().backup_within(Duration::from_millis(50)).await;
    assert!(matches!(queued, Err(rahi_types::Error::Upstream(_))));
    assert!(started.elapsed() < Duration::from_millis(200));
    assert!(matches!(
        first.await.unwrap(),
        Err(rahi_types::Error::Upstream(_))
    ));
    // First caller has returned, but its trigger is still in flight. The
    // next caller also expires at the gate rather than racing that trigger.
    let queued = stub.api().backup_within(Duration::from_millis(50)).await;
    assert!(matches!(queued, Err(rahi_types::Error::Upstream(_))));
    assert_eq!(stub.log.lock().unwrap().logins, 1);
    assert_eq!(stub.log.lock().unwrap().triggers, 1);
    tokio::time::sleep(Duration::from_millis(650)).await;
    assert!(stub.log.lock().unwrap().fetched.is_empty());
    // Once the old request settles, the gate is usable again.
    let other = common::stub(b"next snapshot", false).await;
    assert!(
        other
            .api()
            .backup_within(Duration::from_secs(2))
            .await
            .is_ok()
    );
}

/// 037 D-11: a public URL on the default port gives the passkey an
/// `RP_ORIGIN` that names the port (`https://cell.example:443`), while
/// rauthy registers its client's callback under its issuer, which does not.
/// The login sends the registered callback, and the backup takes rauthy's
/// half; before D-11 it sent the passkey's origin and rauthy refused it as
/// "Invalid redirect uri".
#[tokio::test]
async fn a_default_port_public_url_logs_in_with_the_registered_callback() {
    let passkey_config = rahi_types::Config::from_env(&BTreeMap::from([(
        "RAHI_PUBLIC_URL",
        "https://cell.example",
    )]))
    .unwrap();
    let passkey = rahi_ops::rauthy_session::Passkey::generate(&passkey_config).unwrap();
    assert_eq!(passkey.origin(), "https://cell.example:443");

    let stub = common::stub(b"rauthy-snapshot-bytes", false).await;
    let (name, bytes) = stub
        .api_with(Some(passkey))
        .backup()
        .await
        .expect("the backup admin logs in with the callback rauthy registered");
    assert!(!name.is_empty());
    assert_eq!(bytes, b"rauthy-snapshot-bytes");
    let redirects = stub.log.lock().unwrap().redirects.clone();
    assert_eq!(redirects, vec![common::STUB_CALLBACK.to_owned()]);
}

/// Spec 072 B-4: a refused bucket backup is in the ledger when the check
/// returns, under an id the replica's own kernel cannot mint on the same head,
/// and a refusal that could not be written in time says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_bucket_backup_is_recorded_beside_the_replicas_own_denials() {
    use rahi_kernel::{CapabilityKind, Kernel, KernelOptions, Manifest, Request, ServiceName};
    use rahi_ops::backup_egress::{ACTOR, LEDGER_WAIT, NODE_OFFSET, SERVICE, authorize};
    use rahi_types::Sub;

    let dir = tempfile::tempdir().unwrap();
    let stub = common::stub(b"x", false).await;
    let config = common::config(dir.path(), stub.addr);
    let keys = common::write_keys(&config.keys_dir());
    let store = common::open_store(&config, &keys).await;
    let ledger = common::open_ledger(&store, &keys).await;
    let manifest = Manifest::parse(common::MANIFEST).unwrap();
    let to = Destination::parse("s3://cell-backups/prod").unwrap();
    let env = BTreeMap::from([
        (backup::ENV_S3_ENDPOINT, "https://s3.example.com"),
        (backup::ENV_S3_ACCESS_KEY, "access"),
        (backup::ENV_S3_SECRET_KEY, "secret"),
    ]);

    // The replica's kernel, booted on the head the verb will boot on.
    let node = store.config().node_id;
    let serving = Kernel::boot_with(
        manifest.clone(),
        store.handle(),
        ledger.clone(),
        KernelOptions {
            node_id: node,
            ..KernelOptions::default()
        },
    )
    .await
    .unwrap();

    let err = authorize(&manifest, &store, &ledger, &to, &env, LEDGER_WAIT)
        .await
        .expect_err("the fixture grants nothing");
    assert!(matches!(err, Error::Denied(_)), "{err}");
    assert_eq!(err.exit_code(), 1);
    let said = err.message();
    for part in [
        "The refusal is in the ledger",
        "cell-backups.s3.example.com",
        SERVICE,
        "rahi migrate --adopt-manifest",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let id = said.split_once(": ").unwrap().0.to_owned();
    assert_eq!(
        id,
        format!(
            "kernel:{}:{}:000000000000",
            serving.nonce(),
            node + NODE_OFFSET
        )
    );

    let other = Request::new(
        ServiceName::parse("notes").unwrap(),
        CapabilityKind::DbWrite,
        "notes",
        Sub::new("someone"),
    );
    let served = serving.admit(&other).await.unwrap_err();
    serving.flush(LEDGER_WAIT).await.unwrap();
    let served = served.message().split_once(": ").unwrap().0.to_owned();

    let records = ledger.records().await.unwrap();
    let decision = |id: &str| {
        records
            .iter()
            .find(|signed| signed.record.id == id)
            .unwrap_or_else(|| panic!("{id} is in the chain"))
            .decision()
            .unwrap()
    };
    decision(&served);
    let refused = decision(&id);
    assert_eq!(refused.actor.as_str(), ACTOR);
    assert_eq!(refused.kind.as_str(), "http.egress");

    let err = authorize(
        &manifest,
        &store,
        &ledger,
        &to,
        &env,
        std::time::Duration::ZERO,
    )
    .await
    .expect_err("still refused");
    assert!(matches!(err, Error::Denied(_)), "{err}");
    assert!(
        err.message()
            .contains("could NOT be confirmed in the ledger"),
        "{err}"
    );
    assert_eq!(stub.log.lock().unwrap().triggers, 0);

    drop(serving);
    store.shutdown().await.unwrap();
}
