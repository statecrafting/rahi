---
id: "063-operator-backup-key-rekey"
title: "Operator-initiated backup key re-key: a verb that moves a cell from its classic age backup key to a post-quantum one in place, with a fresh verified backup, so a live cell need not be rebuilt on a new volume to adopt spec 056"
status: approved
kind: feature
domain: ops
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: in-progress
risk: critical
wave: 3
depends_on:
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "056-age-post-quantum-backup-key"
summary: >
  Spec 056 moves backups to a post-quantum age backup key and refuses a
  classic X25519 key or archive by name (056 B-6, D-1). A cell first-booted
  before 056 holds a classic `backup.key`; because keys are minted once at
  first boot (031 B-2) and never over an existing file, the only path 056
  offers such a cell is a fresh volume, which recreates the IdP's users,
  clients and passkeys a second time on a live platform. This spec adds an
  explicit operator verb that re-keys a cell in place: it mints a post-quantum
  identity beside the classic key, switches sealing to it, and proves the new
  key by taking and opening a fresh backup before it reports success. It never
  runs at boot and never automatically. The classic key is removed from the
  key set and left to the operator to keep offline for old archives, which
  stay restorable only by a pre-056 release holding that classic key. The verb
  neither seals to nor opens with a classic key, so it does not contradict 056
  D-1, whose text stays as it is by the owner's decision (section 7, D-1).
extends:
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: additive }
  - { spec: "056-age-post-quantum-backup-key", unit: "crates/rahi-ops/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/backup.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/verbs.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/tests/cli.rs", nature: additive }
  - { spec: "053-upstream-dependency-return", unit: "crates/rahi-cli/tests/patched_volume_refused.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/secret.example.yaml", nature: additive }
establishes:
  - "crates/rahi-ops/src/rekey.rs"
  - "crates/rahi-ops/tests/rekey.rs"
---

# 063: Operator-initiated backup key re-key

## 1. Purpose

Constitution invariant: backup is one artifact with its keys, and restore is
the consumer's recovery path. Spec 056 (B-2, D-1) makes the backup key a
post-quantum age identity and refuses a classic X25519 key or archive by
name. A cell first-booted before 056 holds a classic `backup.key`. Keys are
minted once at first boot and never over an existing file (031 B-2; keys.rs
"a second first boot generates nothing"), so 056 gives such a cell exactly one
path: start again on a fresh volume, which on a live platform means
recreating the IdP's users, clients and passkeys a second time (the 053
crossing already did it once). For a production cell that is not acceptable as
the only path.

This spec gives the operator a second, in-place path: a verb that replaces the
classic backup key with a post-quantum one and proves the new key with a fresh
backup, without opening or re-sealing anything with the classic key. It does
not weaken 056: the new release still never seals to or opens with a classic
key. It only stops a key-kind change from forcing a volume rebuild.

## 2. Territory

A new operator verb and its implementation: `crates/rahi-ops/src/rekey.rs`
(new) and its test `crates/rahi-ops/tests/rekey.rs` (new); the verb's argv and
dispatch in `crates/rahi-cli/src/lib.rs` (030's); and the key-set helpers in
`crates/rahi-ops/src/lib.rs` that 056 established for detecting a classic key
and minting a post-quantum one. It adds no new dependency and renders no new
rauthy environment.

## 3. Behavior

- **B-1 (an explicit operator verb, never automatic, never at boot).** A new
  verb (working name `rahi backup rekey`) performs the re-key. No boot path
  (`supervise`, `serve`, `first-boot`, `migrate`), no backup and no restore
  ever triggers it, and it is never run to "repair" a refused classic key on
  its own. The operator invokes it deliberately, once, against a cell whose
  data directory it can write.
- **B-2 (mint the new key beside the classic one, then switch sealing).** The
  verb mints a post-quantum identity (056 `generate_backup_identity`) and
  installs it as the key set's `backup.key`, with the same name, mode and
  place 030 D-4 and 056 B-2 give it. It first moves the existing classic
  `backup.key` aside to a clearly named file in the key directory (working
  name `backup.key.classic-pre-056`) with the same restrictive mode, so no
  byte of the classic secret is destroyed by the verb and the operator can
  take it offline. From the moment the switch completes, `backup` seals to the
  post-quantum recipient (056 B-4) and nothing seals to the classic key again.
- **B-3 (prove the new key with a fresh, verified backup before success).**
  Before the verb reports success it takes one backup under the new
  post-quantum key and opens that backup with the new key (056 B-4, B-5),
  failing if the round trip does not verify. The verb reports success only
  after a backup sealed to the new key has been produced and proven openable;
  a failure here leaves the new `backup.key` in place (the cell is already on
  the new key) and says so, naming the backup that must be retaken.
- **B-4 (refuse while a backup is running).** The verb refuses, before it
  changes any key file, if a backup is in progress for this cell (the same
  mutual exclusion `backup` already observes), so it never races a running
  backup or switches the sealing key out from under one. It also refuses if
  the current `backup.key` is already a post-quantum key (nothing to do) and
  if the key set holds no `backup.key` at all (there is nothing to re-key; a
  cell with no key set has not first-booted).
- **B-5 (the classic key is kept by the operator, never read again by this
  release).** After the verb runs, this release never reads the moved-aside
  classic key: it is not part of the key set the chassis loads, and
  `backup.key` is the post-quantum one. The verb prints that the operator must
  take `backup.key.classic-pre-056` offline and that archives sealed to it
  stay restorable only with a pre-056 release holding that classic key. This
  release will still refuse that classic key by name (056 B-6) if it is ever
  put back as `backup.key`.
- **B-6 (old archives, stated by name).** The verb's output and `deploy`'s
  upgrade note state, by name, that every archive taken before the re-key is
  sealed to the classic key and is restorable only by a pre-056 release using
  the retained classic key; the post-quantum key does not and cannot open
  them. The re-key does not and cannot migrate an existing archive's contents.
- **B-7 (a re-run heals an interrupted re-key).** The verb is safe to run
  again after an interruption. At every instant of its work the cell has one
  usable `backup.key`: a re-key is interrupted either before the switch (the
  classic key is still, or again, at `backup.key`) or after it (a post-quantum
  key is at `backup.key`), never with `backup.key` missing. A re-run detects a
  half-finished re-key, by the presence of the moved-aside classic file beside
  a `backup.key` and the absence of a verified backup under the new key, and
  either finishes it (takes and verifies the backup, B-3) or, if the switch had
  not completed, puts the classic key back at `backup.key`. It never leaves the
  cell with no usable backup key and never silently seals under an unverified
  new key.

## 4. Functional requirements

- **FR-001.** The verb is pure ops: a function in `rekey.rs` that takes the
  resolved data directory (or `KeySet`) and the backup seam 030 exposes, so
  the test drives it without a container. It reuses 056's
  `is_classic_backup_key`, `generate_backup_identity`, `backup_recipient` and
  `backup_identity`; it adds no second way to mint or parse a key.
- **FR-002.** The move-aside is crash-safe in the 043 sense: the classic key
  is renamed (not copied-then-deleted) and the new key written whole, so an
  interrupted re-key leaves either the classic key at `backup.key` or the
  post-quantum key at `backup.key` with the classic one beside it, never a
  truncated or absent key. The verb's steps are ordered and each is
  individually recoverable so a re-run (B-7) can tell which step was reached
  from the files on disk alone and resume or roll back from there.
- **FR-003.** The verb exits non-zero with a message naming the cause when a
  backup is running (B-4), when `backup.key` is already post-quantum (B-4),
  when there is no key set (B-4), and when the proving backup fails to verify
  (B-3), each distinct from the others.
- **FR-004.** Tests cover: a classic key set re-keyed to post-quantum, after
  which `backup` seals to and `restore` opens under the new key and the
  classic key sits at `backup.key.classic-pre-056` unread; refusal when
  `backup.key` is already post-quantum; refusal when no key set exists;
  refusal when a backup is in progress; the proving backup is taken and opened
  before success; and that an archive sealed before the re-key is refused by
  056 B-6 when offered to this release with the post-quantum key.
- **FR-005.** A test simulates an interruption between moving the classic key
  aside and the verified backup (B-7): with the classic file moved aside and
  the new key in place but no verified backup recorded, a re-run completes and
  leaves a working post-quantum `backup.key` with a verified backup; with the
  classic file moved aside and the new key not yet written, a re-run restores
  the classic key at `backup.key`. In neither case is the cell left with no
  usable backup key.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-ops --locked --test rekey` passes (FR-004).
- **AC-2.** `cargo test -p rahi-ops --locked` and `cargo test -p rahi-cli
  --locked` pass.
- **AC-3.** After the verb runs against a classic key set in a fixture data
  directory, `backup.key` parses as a post-quantum identity,
  `backup.key.classic-pre-056` holds the original classic bytes unchanged with
  the same mode, and a backup then taken opens with the new key and is refused
  by a classic key.
- **AC-4.** `cargo clippy --workspace --all-targets --locked -- -D warnings`
  passes.
- **AC-5.** The interruption test (FR-005) passes: a re-key interrupted
  between the move-aside and the verified backup either completes on re-run
  (a working post-quantum `backup.key` with a verified backup) or, if the
  switch had not completed, restores the classic key at `backup.key`; the cell
  is never left with no usable backup key.

## 6. Out of scope

- Migrating the contents of an existing classic-sealed archive to the new key
  (B-6): impossible without opening it, which needs a pre-056 release and the
  classic key. The operator re-takes backups under the new key.
- Any automatic or boot-time re-key (B-1).
- Rotating a post-quantum key to another post-quantum key (this verb moves a
  classic key to post-quantum only); a post-quantum-to-post-quantum rotation,
  if ever wanted, is a later spec.
- The registration-interval setting and the forwarded-address fix (unrelated
  specs).

## 7. Resolved decisions

- **D-1 (2026-12-23, owner decision; this verb is consistent with 056 D-1,
  which is not amended).** 056 D-1 refuses a classic age key "for sealing and
  opening": B-6 forbids sealing a backup to a classic key and opening an
  archive with one. This verb does neither. It never seals to the classic key
  and never opens an archive with it; it detects that `backup.key` is classic
  by its prefix (056 `is_classic_backup_key`, no `legacy-decrypt` feature),
  moves that file aside untouched, and installs a fresh post-quantum key. So
  056 D-1's rule holds unchanged after this spec, and 056 B-6 still refuses a
  classic key presented as `backup.key`. The owner decided "056 D-1 as is":
  its text does not change. Alternative rejected: adding a sentence to 056 D-1
  saying that an operator re-key (spec 063) may move a classic `backup.key`
  aside without reading it as an identity.
- **D-2 (drafted 2026-12-22; approved with this spec on 2026-12-24; the
  classic key is retained, not destroyed).** The verb moves the classic key aside rather than deleting it,
  because it is the only key that can open archives taken before the re-key,
  and destroying it would make those archives permanently unrecoverable.
  Keeping it in the key directory under a named file lets the operator copy it
  offline and then remove it at their discretion. Alternative rejected:
  deleting the classic key on re-key, which trades an operator step for
  irreversible data loss of older archives.
- **D-3 (drafted 2026-12-22; approved with this spec on 2026-12-24; proving
  backup before success).** The verb proves the new key by taking and opening a backup
  before reporting success (B-3), so an operator never learns at
  disaster-recovery time that the new key was never exercised. Alternative
  rejected: switching the key and reporting success without a round trip,
  which leaves the first real backup unverified.
- **D-4 (2026-12-28, build decision; one atomic exchange).** FR-002 says the
  classic key is renamed, and B-7 says `backup.key` is never missing. Two
  plain renames leave an instant without it. The new key is written whole
  under a staging name, `.backup.key.rekey`, exchanged with `backup.key` in
  one call (`RENAME_EXCHANGE`), and the classic key, now under the staging
  name, is renamed to its kept name. Both rules hold, and a re-run finishes
  the last rename. Rejected: a hard link to the kept name, because while both
  names are one file, any write to `backup.key` in place would destroy the
  kept key too.
- **D-5 (2026-12-28, build decision; a lock backups hold).** B-4 names the
  mutual exclusion `backup` already observes. Between processes there was
  none: `cell.lock` belongs to the running cell, and a backup attaches beside
  it. `backup.lock`, beside the app store, is that exclusion now: every backup
  holds it shared, so backups still run side by side, and a re-key holds it
  alone. While a re-key runs, a backup refuses.
- **D-6 (2026-12-28, build decision; the proof is recorded).** B-7 asks a
  re-run to see that no backup under the new key was verified. A successful
  re-key writes `rekey.marker` in the data directory: the hash of the new
  recipient and the archive that was opened. It holds no secret. A record of
  another key counts as none.
- **D-7 (2026-12-28, build decision; the kept key is outside the key set).**
  `KeySet::export` copied every file in the key directory into each archive,
  so it would have read the kept classic key and sealed it into every new
  backup. It skips the kept and the staging name, as B-5 requires.
- **D-8 (2026-12-28, build decision; what is refused before the switch).**
  Besides B-4's cases, the verb changes nothing when Rauthy does not answer,
  because the proving backup needs it; when the key directory cannot be
  written, as with a mounted Secret; and when a kept classic key is already
  there, which it never overwrites. A mounted Secret is changed by its
  operator, and the upgrade note in `deploy/README.md` says how.
- **D-9 (2026-12-28, build decision; a rollback ends the run).** When
  `backup.key` is missing and the classic key was moved aside, the verb puts
  it back, exits 1 and says to run it again. It does not go on to re-key in
  the same run, because FR-005 asks for the classic key at `backup.key`.

## Verification

```verify:cli
cargo test -p rahi-ops --locked --test rekey
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
