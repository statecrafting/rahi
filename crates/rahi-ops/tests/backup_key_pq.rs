//! Spec 056: the backup key is an age post-quantum identity, a classic
//! X25519 key is refused by name, and a backup round-trips under the
//! post-quantum key. The archive-only-X25519-stanza refusal (056 B-6, the
//! archive half) and the preflight key check are covered in their own change.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use rahi_ops::archive::{self, APP_DIR, KEYS_DIR, RAUTHY_DIR};
use rahi_ops::{
    BACKUP_KEY_FILE, CLASSIC_KEY_REFUSED, KeySet, generate_backup_identity, is_classic_backup_key,
    parse_backup_identity,
};
use rahi_types::Error;

/// A stand-in for a classic age X25519 secret key. Only its `AGE-SECRET-KEY-1`
/// prefix matters (spec 056 FR-002 recognises the kind by prefix with no
/// `legacy-decrypt` feature), so this is deliberately NOT a real key: the
/// refusal fires on the prefix before any parse, and a real-looking secret
/// here would (rightly) trip the secret scanner.
const CLASSIC_KEY: &str = "AGE-SECRET-KEY-1-NOT-A-REAL-KEY-ONLY-THE-PREFIX-MATTERS";

fn parts() -> Vec<archive::Part> {
    vec![
        archive::Part::new(APP_DIR, "a.sqlite", b"app-bytes".to_vec()),
        archive::Part::new(RAUTHY_DIR, "r.sqlite", b"rauthy-bytes".to_vec()),
        archive::Part::new(KEYS_DIR, "ledger.key", b"key-bytes".to_vec()),
    ]
}

#[test]
fn a_post_quantum_key_set_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let keys = KeySet::at(dir.path());
    keys.write(BACKUP_KEY_FILE, generate_backup_identity().as_bytes())
        .unwrap();

    let parts = parts();
    let manifest = archive::ArchiveManifest::over(&parts, 0, "h".to_owned(), None);
    let sealed = archive::seal(&parts, &manifest, &keys.backup_recipient().unwrap()).unwrap();

    let (opened_manifest, opened_parts) = archive::open(&sealed, &keys.backup_identity().unwrap())
        .expect("the post-quantum identity opens its own archive");
    assert_eq!(opened_manifest.parts.len(), parts.len());
    assert_eq!(opened_parts.len(), parts.len());
}

#[test]
fn a_non_matching_post_quantum_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let keys = KeySet::at(dir.path());
    keys.write(BACKUP_KEY_FILE, generate_backup_identity().as_bytes())
        .unwrap();

    let parts = parts();
    let manifest = archive::ArchiveManifest::over(&parts, 0, "h".to_owned(), None);
    let sealed = archive::seal(&parts, &manifest, &keys.backup_recipient().unwrap()).unwrap();

    // A different post-quantum identity: the right kind, the wrong key.
    let other = parse_backup_identity(&generate_backup_identity()).unwrap();
    let err = archive::open(&sealed, &other).unwrap_err();
    assert!(
        matches!(err, Error::Unauthorized(_)),
        "a non-matching post-quantum key is unauthorized, not: {err}"
    );
}

#[test]
fn a_classic_x25519_backup_key_is_refused_by_name() {
    assert!(is_classic_backup_key(CLASSIC_KEY));
    assert!(!is_classic_backup_key(&generate_backup_identity()));

    let dir = tempfile::tempdir().unwrap();
    let keys = KeySet::at(dir.path());
    keys.write(BACKUP_KEY_FILE, CLASSIC_KEY.as_bytes()).unwrap();

    // Both the identity and the recipient read refuse the classic key, by
    // name, which is the path `backup` and `restore` (key set) both take.
    // A let-else for the identity: `age::pq::Identity` does not implement
    // `Debug`, so neither `unwrap_err` nor `expect_err` is available on its
    // Result; `age::pq::Recipient` does, so its `expect_err` is fine.
    let Err(identity_err) = keys.backup_identity() else {
        panic!("a classic backup.key must be refused by backup_identity");
    };
    let recipient_err = keys
        .backup_recipient()
        .expect_err("a classic backup.key must be refused by backup_recipient");
    for err in [identity_err, recipient_err] {
        match err {
            Error::Config(message) => {
                assert!(
                    message.contains(CLASSIC_KEY_REFUSED),
                    "the classic refusal names the cause: {message}"
                );
                assert!(
                    message.contains("classic age X25519 key"),
                    "the message says what kind of key it is: {message}"
                );
                assert!(
                    message.contains("deploy/README.md"),
                    "the message tells the operator where to look next: {message}"
                );
            }
            other => panic!("a classic key is a Config refusal, not: {other}"),
        }
    }
}

#[test]
fn a_minted_backup_key_is_a_post_quantum_identity() {
    let minted = generate_backup_identity();
    assert!(
        minted.starts_with("AGE-SECRET-KEY-PQ-1"),
        "first boot mints a post-quantum identity: {minted}"
    );
    parse_backup_identity(&minted).expect("a minted key parses as post-quantum");
    assert!(!is_classic_backup_key(&minted));
}
