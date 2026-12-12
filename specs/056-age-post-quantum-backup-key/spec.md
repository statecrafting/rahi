---
id: "056-age-post-quantum-backup-key"
title: "Move backups to age 0.13: new key sets seal to a post-quantum recipient, and every archive a 0.10.x release wrote still restores"
status: draft
kind: kernel
domain: ops
created: "2026-12-11"
authors: ["Bartek Kus"]
implementation: pending
risk: critical
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "030-operational-verbs"
  - "031-single-container-packaging"
summary: >
  age 0.13 deprecates the X25519 recipient, puts it behind new `legacy` and
  `legacy-decrypt` features (rahi builds age with default features off, so
  the Dependabot bump in PR 219 fails to compile with seven errors), and adds
  the hybrid post-quantum `age::pq` recipient. rahi seals every backup to
  the X25519 identity in `keys/backup.key` (030 D-4), and a backup is the
  consumer's only recovery path, so the move is a key-material change, not a
  lockfile bump. This spec moves rahi-ops to age 0.13, has first boot mint a
  post-quantum backup identity, keeps a key set minted by 0.10.x sealing to
  its X25519 identity with no operator action, and proves that an archive a
  0.10.x release wrote still restores. As a side effect it removes the two
  advisory ignores 010 D-8 and D-9 hold for age 0.12's dependency tree.
extends:
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.dependencies" }, nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "deny.toml", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/Cargo.toml", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/archive.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/restore.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/backup.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/restore.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/keys.rs", nature: amending }
establishes:
  - "crates/rahi-ops/tests/backup_key_pq.rs"
  - "crates/rahi-ops/testdata/age-0-12-archive/"
---

# 056: Move backups to age 0.13 with a post-quantum backup key

## 1. Purpose

Constitution invariant: backup is one artifact with its keys, and restore is
the consumer's recovery path. Spec 030 seals that artifact with age, to the
X25519 identity in `keys/backup.key` (030 D-4), with `age` pinned at 0.12
and `default-features = false`.

age 0.13.0 (2026-12-01) changes three things rahi depends on:

- `age::x25519` is gated behind the new `legacy-decrypt` feature, and
  X25519 encryption (`Identity::generate`, the `Recipient` impl and
  `FromStr`) behind `legacy`. Both are default features, which rahi turns
  off, so the Dependabot bump (PR 219) fails to compile with seven errors
  in rahi-ops.
- X25519 encryption is deprecated, with the upstream note that the legacy
  features will be off by default in a future release. `age::pq` (ML-KEM-768
  plus X25519, hybrid) is the native recipient upstream now recommends.
- The dependency tree moves to `x25519-dalek 3` (`curve25519-dalek 5`) and
  `p256 0.14`, the versions 010 D-8 (RUSTSEC-2026-0387) and D-9
  (RUSTSEC-2026-0620, its 4.x half) wait for before removing their
  `deny.toml` ignores.

The question PR 219 cannot answer is whether archives written by 0.10.x
still restore. This spec answers yes, makes that a tested property, and
moves new deployments onto the post-quantum recipient without forcing
existing ones to rotate a key.

## 2. Territory

The workspace dependency entry for `age` and the rahi-ops manifest's use of
it; the backup key type and its parse and mint functions in
`crates/rahi-ops/src/lib.rs`; `archive::seal` and `archive::open`; the
identity read in `restore.rs`; first boot's minting of `backup.key` in
`keys.rs`; one preflight check; the two `deny.toml` ignores 010 D-8 and D-9
hold for age 0.12. It establishes one test file and one fixture directory:
an archive sealed by rahi 0.10.2 with its X25519 key, committed so the
restore property is checked on every build rather than once.

## 3. Behavior

- **B-1 (age 0.13, features named).** The workspace pins `age` at `0.13`
  with `default-features = false` and enables exactly the features rahi
  uses: `legacy`, for sealing to a key set minted before this spec (B-4).
  No other age feature is enabled. Every use of a deprecated age item is
  confined to one module of rahi-ops with a scoped `#[allow(deprecated)]`
  and a comment naming this spec; nowhere else may allow the lint.
- **B-2 (the backup key file).** `keys/backup.key` holds one native age
  identity, either an X25519 identity (`AGE-SECRET-KEY-1...`, every key set
  minted by 0.10.x) or a post-quantum identity (`AGE-SECRET-KEY-PQ-1...`).
  rahi-ops reads it as a `BackupIdentity`, a type that is one of the two;
  the key file's name, mode, and place in the key set (030 D-4) are
  unchanged.
- **B-3 (first boot mints post-quantum).** A key set minted by first boot
  (031 B-2) after this spec holds a post-quantum `backup.key`.
- **B-4 (no forced rotation).** A deployment whose key set holds an X25519
  `backup.key` keeps working with no operator action: `backup` seals to its
  X25519 recipient, and `restore` opens its archives. This spec adds no
  verb and no key rotation; rotating an existing key set is out of scope.
- **B-5 (backup seals to the key set's own recipient).** `backup` seals
  each archive to the recipient derived from `backup.key`, X25519 or
  post-quantum according to B-2. The archive format other than the age
  stanza is unchanged.
- **B-6 (restore reads every archive 0.10.x wrote).** `restore` opens an
  archive sealed to an X25519 recipient by any rahi release from 0.10.0 on,
  given the matching X25519 identity through `--key` or the key set, and
  an archive sealed to a post-quantum recipient given the matching
  post-quantum identity. A key that does not match the archive's stanza is
  refused as today (`Error::Unauthorized`), before anything is written.
- **B-7 (preflight names the key kind).** `preflight` reports which kind
  of backup identity the key set holds. An X25519 identity is a pass with a
  note that the recipient is classic, not a failure.
- **B-8 (advisory ignores end).** `deny.toml` drops the RUSTSEC-2026-0387
  ignore (010 D-8) and the 4.x half of the RUSTSEC-2026-0620 ignore (010
  D-9) when `cargo deny check` passes without them on the age 0.13 tree. If
  either advisory still matches a crate in the tree, its ignore stays with a
  dated decision naming the crate that still pulls it.

## 4. Functional requirements

- **FR-001.** `BackupIdentity` exposes `parse(&str)`, `recipient()`, and
  `identity()` returning something `archive::open` accepts; `archive::seal`
  takes the recipient and `archive::open` takes the identity through
  `age`'s `Recipient` and `Identity` traits, so neither names a key kind.
- **FR-002.** `generate_backup_identity()` returns a serialised
  post-quantum identity.
- **FR-003.** The fixture under `crates/rahi-ops/testdata/age-0-12-archive/`
  is an archive written by the rahi 0.10.2 `backup` verb against a fixture
  cell, plus the X25519 identity it was sealed to and a note recording the
  command and version that produced it. The identity is a test key that
  protects nothing else. File names carry no colon (039's packaging trap).
- **FR-004.** Tests cover: restore of the 0.10.2 fixture under age 0.13;
  a backup and restore round trip with an X25519 key set; the same round
  trip with a post-quantum key set; refusal of a mismatched key in each
  direction (classic key on a post-quantum archive and the reverse); first
  boot minting a post-quantum `backup.key`.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-ops --locked` and `cargo test -p rahi-cli
  --locked` pass with `age` at 0.13.
- **AC-2.** `cargo test -p rahi-ops --locked --test backup_key_pq` passes,
  including the restore of the committed 0.10.2 archive (FR-003, FR-004).
- **AC-3.** `cargo clippy --workspace --all-targets --locked -- -D
  warnings` passes, and `#[allow(deprecated)]` occurs in rahi-ops only in
  the one module B-1 names.
- **AC-4.** `cargo deny check` passes, and `deny.toml` carries no ignore
  for RUSTSEC-2026-0387 or the 4.x half of RUSTSEC-2026-0620 unless a
  dated decision in this spec names the crate still pulling it (B-8).
- **AC-5.** `cargo package --workspace --locked` succeeds (the fixture
  must not break 039's packaging).

## 6. Out of scope

- Rotating an existing key set from X25519 to post-quantum, and any verb
  for it. That needs a re-seal story for archives already written and
  belongs to a later spec, due before age turns `legacy` off by default.
- Passphrase (`scrypt`), SSH, tag, and plugin recipients.
- The archive layout and manifest (030, 036).

## 7. Resolved decisions

- **D-1 (2026-12-11, drafting session; for the owner to confirm at
  approval).** Existing X25519 key sets keep sealing with X25519 (B-4)
  through age's `legacy` feature, while new key sets mint post-quantum.
  Alternatives rejected: (a) building with `legacy-decrypt` only and
  refusing `backup` until the operator replaces `backup.key`, which breaks
  every running deployment's backup schedule on upgrade and needs a new
  030 B-1 verb or an external key tool, and leaves a read-only key mount
  (032 B-2) with no in-place fix; (b) staying on X25519 for new key sets
  too, which keeps a deprecated recipient as the default for new
  deployments; (c) closing PR 219 and pinning age 0.12, which leaves the
  010 D-8 and D-9 advisory ignores in place with no exit.

## Verification

```verify:cli
cargo test -p rahi-ops --locked
cargo test -p rahi-ops --locked --test backup_key_pq
cargo test -p rahi-cli --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo deny check
```
