---
id: "056-age-post-quantum-backup-key"
title: "Move backups to age 0.13 with a post-quantum backup key only: no classic recipient is sealed to or accepted"
status: approved
kind: kernel
domain: ops
created: "2026-12-11"
authors: ["Bartek Kus"]
implementation: complete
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
  the X25519 identity in `keys/backup.key` (030 D-4). No deployment written
  by a 0.10.x release needs to be carried forward, so this spec takes the
  future-proof path: rahi-ops moves to age 0.13 with neither legacy feature,
  `backup.key` is a post-quantum identity, every backup seals to its
  post-quantum recipient, and an X25519 key or an X25519-sealed archive is
  refused with a message that names the cause. It also removes the advisory
  ignores 010 D-8 and D-9 hold for age 0.12's dependency tree.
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
---

# 056: Move backups to age 0.13 with a post-quantum backup key only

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
- X25519 encryption is deprecated, and upstream says both legacy features
  will be off by default in a future release. `age::pq` (ML-KEM-768 plus
  X25519, hybrid) is the native recipient upstream now recommends, and it
  needs no feature.
- The dependency tree moves to `x25519-dalek 3` (`curve25519-dalek 5`) and
  `p256 0.14`, the versions 010 D-8 (RUSTSEC-2026-0387) and D-9
  (RUSTSEC-2026-0620, its 4.x half) wait for before removing their
  `deny.toml` ignores.

No deployment or archive written by a 0.10.x release has to survive this
change (D-1). The spec therefore puts rahi on the recipient upstream is
moving to, with no deprecated API in the build and nothing that a later age
release turning the legacy features off could break.

## 2. Territory

The workspace dependency entry for `age` and the rahi-ops manifest's use of
it; the backup key type and its parse and mint functions in
`crates/rahi-ops/src/lib.rs`; `archive::seal` and `archive::open`; the
identity read in `restore.rs`; first boot's minting of `backup.key` in
`keys.rs`; one preflight check; the two `deny.toml` ignores 010 D-8 and D-9
hold for age 0.12. It establishes one test file.

## 3. Behavior

- **B-1 (age 0.13, no legacy features).** The workspace pins `age` at
  `0.13` with `default-features = false` and enables neither `legacy` nor
  `legacy-decrypt`. rahi uses no deprecated age item and allows the
  `deprecated` lint nowhere.
- **B-2 (the backup key file).** `keys/backup.key` holds exactly one age
  post-quantum identity (`AGE-SECRET-KEY-PQ-1...`). The key file's name,
  mode, and place in the key set are unchanged from 030 D-4; its content
  kind is what this spec changes.
- **B-3 (first boot mints post-quantum).** First boot (031 B-2) mints the
  post-quantum identity into `backup.key`.
- **B-4 (backup seals post-quantum).** `backup` seals each archive to the
  post-quantum recipient derived from `backup.key`. The archive format other
  than the age header's stanza is unchanged.
- **B-5 (restore opens post-quantum).** `restore` opens an archive sealed to
  a post-quantum recipient given the matching identity through `--key` or
  the key set. A non-matching post-quantum key is refused as today
  (`Error::Unauthorized`), before anything is written.
- **B-6 (classic keys and archives are refused, by name).** A `backup.key`
  or `--key` file holding an X25519 identity (`AGE-SECRET-KEY-1...`) is
  refused with `Error::Config` whose message says the key is a classic age
  X25519 key, which this release does not accept, and that the key set
  predates spec 056. An archive whose header carries only an `X25519`
  stanza is refused before anything is written, with a message naming the
  same cause, not reported as a key mismatch or as damage. `preflight`
  fails its key check on an X25519 `backup.key` with the same message.
- **B-7 (advisory ignores end).** `deny.toml` drops the RUSTSEC-2026-0387
  ignore (010 D-8) and the 4.x half of the RUSTSEC-2026-0620 ignore (010
  D-9) when `cargo deny check` passes without them on the age 0.13 tree. If
  either advisory still matches a crate in the tree, its ignore stays with a
  dated decision in this spec naming the crate that still pulls it.

## 4. Functional requirements

- **FR-001.** `KeySet::backup_identity` returns an `age::pq::Identity` and
  `KeySet::backup_recipient` an `age::pq::Recipient`. `archive::seal` and
  `archive::open` take them through age's `Recipient` and `Identity`
  traits, so a later recipient kind changes the key type and not the
  archive code.
- **FR-002.** `parse_backup_identity` accepts a post-quantum identity and
  distinguishes the X25519 prefix from other parse failures, so B-6's
  message is exact. It recognises the classic prefix by its text, without
  the `legacy-decrypt` feature.
- **FR-003.** `generate_backup_identity()` returns a serialised
  post-quantum identity.
- **FR-004.** Tests cover: a backup and restore round trip with a
  post-quantum key set; refusal of a non-matching post-quantum key; refusal
  of an X25519 `backup.key` at backup, restore, and preflight with B-6's
  message; refusal of an archive whose header carries only an `X25519`
  stanza (built in the test from the header bytes, with no legacy feature);
  first boot minting a post-quantum `backup.key`.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-ops --locked` and `cargo test -p rahi-cli
  --locked` pass with `age` at 0.13.
- **AC-2.** `cargo test -p rahi-ops --locked --test backup_key_pq` passes
  (FR-004).
- **AC-3.** `cargo clippy --workspace --all-targets --locked -- -D
  warnings` passes; `cargo tree -e features -p rahi-ops` shows neither
  `age/legacy` nor `age/legacy-decrypt`; no source file in the workspace
  contains `allow(deprecated)` for an age item.
- **AC-4.** `cargo deny check` passes, and `deny.toml` carries no ignore
  for RUSTSEC-2026-0387 or the 4.x half of RUSTSEC-2026-0620 unless a
  dated decision in this spec names the crate still pulling it (B-7).

## 6. Out of scope

- Restoring an archive, or adopting a key set, written by a 0.10.x release
  (D-1).
- Passphrase (`scrypt`), SSH, tag, and plugin recipients.
- The archive layout and manifest (030, 036).

## 7. Resolved decisions

- **D-1 (2026-12-11, owner decision).** No deployment or archive written by
  a 0.10.x release needs to be carried forward ("this is a fresh build, do
  what is future proof"). rahi therefore builds age with neither legacy
  feature, accepts only post-quantum backup keys, and refuses classic keys
  and archives by name (B-6). Alternatives rejected: (a) keeping existing
  X25519 key sets sealing through `legacy`, which depends on a deprecated
  API upstream will turn off by default; (b) `legacy-decrypt` alone, so
  0.10.x archives still restore, which keeps a deprecated, soon
  default-off feature in the build for archives nobody needs; (c) staying
  on age 0.12, which leaves the 010 D-8 and D-9 advisory ignores with no
  exit. 030 D-4's "one age X25519 identity" is superseded for `backup.key`
  by B-2; 030's text is left as written, and this decision is the record.
- **D-2 (2026-12-14, owner ratification).** On the owner's instruction
  "Proceed with all supervisor recommendations", given after reviewing the
  morning decision table, this spec moves from `draft` to `approved`, and
  the `extends` edges held in a frontmatter comment while it was draft
  (so the ratification check froze no approved file) are restored in this
  same change, before any code is written (Constitution III). The
  approval itself is the owner's `statecraft-review-exception` approval on
  this change's run; this entry records the instruction, it does not
  substitute for that approval.
- **D-3 (2026-12-22, build decision).** The policy-isolation guard (spec
  044 section 3.3) refuses a pull request that changes a dependency file
  (`Cargo.toml`, `Cargo.lock`) and code together, so a breaking bump is
  reviewed on its own. age 0.12 to 0.13 is breaking (the X25519 API is
  deprecated and feature-gated), so this spec lands in four parts, each
  building and passing alone: (A) add `#[allow(deprecated)]` to the classic
  x25519 sites while still on 0.12, where it is inert; (B) move
  `Cargo.toml` / `Cargo.lock` to age 0.13 with the `legacy` and
  `legacy-decrypt` features so the unchanged x25519 code keeps compiling,
  the allows from A suppressing the now-live deprecation; (C) move the code
  to `age::pq` and remove every allow (FR-001, FR-002, B-2, B-6); (D) drop
  the two legacy features and the 010 D-8 / D-9 deny ignores (B-7). The end
  state carries neither legacy feature, so B-1 and D-1 hold. Parts B, C and D
  are a dependency-ordered stack: B is based on A, C on B, D on C, so the
  governance gate's refusal of a non-main base keeps any part from merging
  before the one under it (which is why this part's `governance` and
  `preflight` fail while A is unmerged; that is the ordering working, not a
  defect). Each part's pull request is also marked "do not merge before
  0.12.1". So between part B merging and part D merging, the merged tree does
  carry the legacy features and seals classic X25519 archives, which B-1 and
  B-6 prohibit in the end state: that transitional window is the accepted
  cost of the policy-isolation split, it exists only on `main` during the
  ordered rollout after 0.12.1, it is never cut as a release, and part D
  restores the prohibition. The legacy features change no runtime behaviour
  on the classic path: age 0.13 keeps the same `X25519` stanza tag and
  wrap/unwrap, with no added warning, so a tree between B and C seals and
  opens classic archives exactly as 0.12 did. Whether that window is
  acceptable, or the four parts should instead be gated to land within one
  release, is the owner's call (recorded open against this spec); nothing a
  build session writes here settles it. Alternative rejected: one pull
  request bundling the bump and the code behind an owner
  `statecraft-review-exception`, which the guard exists to prevent and which
  no build session may self-approve.
- **D-4 (2026-12-23, owner decision).** The window D-3 recorded open is now
  settled by the owner. The transitional
  window on `main` is accepted, with two bounds. First, no release is cut inside
  it: a release-path guard (its own spec, the release legacy guard) refuses to
  tag a tree that still carries the `legacy` / `legacy-decrypt` age features,
  so the window lives only on `main` between parts B and D and is never
  published, exactly as D-3 described it and the owner now ratifies. Second,
  re-key first: no release carrying this spec is cut until an in-place
  backup-key re-key verb exists (spec 063, operator-initiated backup key
  re-key), so an operator can move a cell minted before 056 from its classic
  `backup.key` to the post-quantum recipient, with a fresh verified backup,
  before the end state refuses the classic key (B-6, D-1). This entry settles
  the open question in D-3 and amends no requirement: B-1 and B-6 still fix the
  end state, D-1 stands as written (the owner kept its text as is), and the
  only new content is the owner's answer. It bears on this part (B): the
  age-0.13-with-legacy tree this pull request puts on `main` is the start of
  the accepted, release-guarded window, not a defect.
- **D-5 (2026-12-27, build note; D-3's compatibility claim, measured).** D-3
  says age 0.13 with the legacy features seals and opens classic archives as
  0.12 did. Two small programs, one on age 0.12.1 and one on 0.13.0 with
  `legacy` and `legacy-decrypt`, each built from this workspace's lockfile for
  that version, sealed 3 MB of random data to a classic key and opened each
  other's archive. Every pairing returned the same bytes, with a key minted by
  either version, and every archive carried the `X25519` stanza. The programs
  are not in the tree; they exercised age directly, not `rahi backup`.
- **D-6 (2026-12-25, build decision).** `keys.rs` needs no textual change
  for B-3. First boot's minting already calls `generate_backup_identity()`
  (`keys.rs` line 103), and FR-003 makes that function return a
  post-quantum identity, so first boot mints a post-quantum `backup.key`
  with no edit to `keys.rs`. The `extends` edge on `keys.rs` is kept as a
  territory claim (the minting site this spec reasons about lives there) but
  is left unexercised; the coverage and coupling gates accept an unexercised
  declared edge. Alternative rejected: duplicating the mint call's kind in
  `keys.rs`, which would restate in two places what `generate_backup_identity`
  already fixes in one.
- **D-7 (2026-12-25, build decision).** B-6's archive half tells a
  classic-only archive apart from a post-quantum one by the age recipient
  stanza tag, read through `age::Decryptor::has_recipient_stanza_tag`
  (`age` 0.13): an archive is refused by name when it carries the `X25519`
  stanza and not the `mlkem768x25519` stanza, before `decrypt`, so the
  refusal is neither a key mismatch (`NoMatchingKeys`) nor damage, and no
  `legacy`/`legacy-decrypt` feature is linked to read it. The test builds
  the `X25519` header from bytes (FR-004), since sealing one would need a
  legacy feature. B-6's preflight half folds into the existing `keys` check
  rather than adding a new one: `keys_verdict` runs `KeySet::check` and then
  `KeySet::backup_identity`, so a classic X25519 `backup.key` fails the one
  `keys` check with the by-name message the verbs give, and the chassis
  check set and `preflight::CHECKS` are unchanged ("one preflight check", as
  the territory says). The `preflight.rs` edge stays `additive`: it adds
  validation to the key check and no report line. An earlier draft added a
  separate `backup_key` check; that changed the observable check set and
  broke the rahi-cli preflight tests that assert `preflight::CHECKS`, which
  is why the validation is folded into the existing check instead.

- **D-8 (2026-12-25, build decision).** B-7 is discharged: on the age 0.13
  tree with neither legacy feature, the workspace resolves crypto-bigint
  0.7.12 (not 0.5), curve25519-dalek 5.1.0 (the `>= 5.1.0` 010 D-9 waited
  for, not 4.1.3), p256 0.14.0 and x25519-dalek 3.0.0, so neither
  RUSTSEC-2026-0387 nor the 4.x half of RUSTSEC-2026-0620 matches a crate in
  the tree. Both `deny.toml` ignores are removed and `cargo deny check`
  passes without them (advisories ok, bans ok, licenses ok, sources ok), so
  no ignore stays and B-7 needs no surviving-crate decision. The s3-simple
  quick-xml ignores (RUSTSEC-2026-0194, RUSTSEC-2026-0195) are unrelated and
  untouched.
- **D-9 (2026-12-30, completion).** D-3's four parts are on `main` (#276, #277,
  #316 and #323) and D-4's re-key verb is too (spec 063, #327). All seven
  verification commands pass on that tree, so AC-1 to AC-4 hold and this spec
  is `complete`. The window D-3 and D-4 describe is closed.

## Verification

```verify:cli
cargo test -p rahi-ops --locked
cargo test -p rahi-ops --locked --test backup_key_pq
cargo test -p rahi-cli --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo deny check
sh -c '! cargo tree -e features -p rahi-ops --locked | grep -qE "age feature \"legacy(-decrypt)?\""'
sh -c '! grep -rn "allow(deprecated)" crates apps --include=*.rs'
```
