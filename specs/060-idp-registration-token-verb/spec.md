---
id: "060-idp-registration-token-verb"
title: "Print the derived dynamic client registration token: a read-only operator verb, `rahi idp registration-token`, so an operator can hand a client the token 052 D-6 derives from the key set"
status: approved
kind: feature
domain: ops
created: "2026-12-17"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "052-self-registered-client-tokens"
summary: >
  Under `RAHI_IDP_REGISTRATION=token`, the default, rauthy's dynamic client
  registration endpoint requires a registration token, and spec 052 D-6
  derives that token from the key set (HMAC-SHA-256 over a fixed label,
  keyed with the rauthy API key's secret) instead of storing it. Nothing
  prints it, so an operator who wants to let a client register itself has no
  supported way to read the value. This spec adds one read-only operator
  verb, `rahi idp registration-token`, that derives the token from the key
  set and writes it to stdout, refuses under `open` and `off` where no token
  exists, and never writes it to a log or the ledger. The owner ruled for
  the verb on 2026-12-17 with those conditions, and approved this spec the
  same day (D-3).
establishes:
  - "crates/rahi-cli/tests/registration_token.rs"
extends:
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/verbs.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/tests/cli.rs", nature: additive }
  - { spec: "053-upstream-dependency-return", unit: "crates/rahi-cli/tests/patched_volume_refused.rs", nature: additive }
references:
  - { unit: { kind: file, path: "crates/rahi-ops/src/rauthy_env.rs" }, role: context }
  - { unit: { kind: file, path: "crates/rahi-ops/src/first_boot.rs" }, role: context }
  - { unit: { kind: file, path: "specs/030-operational-verbs/spec.md" }, role: context }
---

# 060: Print the derived dynamic client registration token

## 1. Purpose

Spec 025 B-7 makes `token` the default dynamic registration setting, and
spec 052 B-1 passes it to rauthy with "the registration token from the key
set". The key set holds no such token, so 052 D-6 derives it:
HMAC-SHA-256 over the label `rahi dynamic client registration token v1`,
keyed with the rauthy API key's secret from `keys/rauthy.json`, as unpadded
URL-safe base64 (`RauthySecrets::registration_token`). Every replica, a
restored volume, and a key set mounted read-only derive the same value with
nothing written.

What 052 D-6 left open is the operator's side: a client registering through
`POST /auth/v1/clients_dyn` must present that token, and no verb prints it.
An operator would have to recompute an HMAC by hand from a key file. 052's
Status note proposed a verb; the owner ruled for it on 2026-12-17 (D-1). This
spec is that verb and nothing more.

## 2. Territory

- `crates/rahi-cli/src/verbs.rs` and `crates/rahi-cli/src/lib.rs` (030's):
  the verb joins the parsing table, `VERBS`, and the usage text, and its
  dispatch.
- `crates/rahi-ops/src/lib.rs` (030's) and `crates/rahi-ops/src/rauthy_env.rs`
  (031's): the operation that opens the key set, derives the token through
  `RauthySecrets::registration_token`, and judges the setting. No new
  derivation: the function 052 D-6 added is the only one.
- `crates/rahi-cli/tests/registration_token.rs` (new): the verb's tests.
- `specs/030-operational-verbs/spec.md`: B-1's argv list gains
  `` `idp registration-token` (060) ``, in the approving change, as 042's
  approval added `` `ledger reindex <archive>` (042) `` (D-2).

While this spec was `draft` the existing units were `references` edges (as
050 D-2 and 052 D-2). The approving change turned them into `extends` edges:
`additive` on 030's `verbs.rs`, `lib.rs` (rahi-cli), `lib.rs` (rahi-ops),
and `cli.rs` if its expectation needs the new verb, and on 031's
`rauthy_env.rs` only if a helper must be exposed there.

## 3. Behavior

The four conditions of the owner's ruling (D-1) are B-1 to B-4, verbatim in
substance.

- **B-1 (read-only, like `rahi idp blocks`).** `rahi idp registration-token`
  MUST read the key set and the cell's configuration and change nothing: no
  file is written, no key is minted, rauthy is not called, the store is not
  opened, and nothing is ledgered. It MUST work against a stopped cell and
  against a key set mounted read-only (032 B-2).
- **B-2 (refuses under `open` and `off`).** When `RAHI_IDP_REGISTRATION`
  resolves to `open` or `off`, rauthy holds no registration token, and the
  verb MUST refuse with a nonzero exit, print no token, and say on stderr
  which setting is in force and that no token exists under it. A setting
  that does not parse is refused the way `preflight`'s `registration` check
  refuses it (052 D-9). Under `token` it prints the token.
- **B-3 (stdout only, never logs or the ledger).** The token MUST be written
  to stdout and nowhere else: one line, the token and a newline, so
  `$(rahi idp registration-token)` captures exactly the value. It MUST NOT
  reach a log line, a tracing span or field, stderr, a metric, the ledger,
  or an error message, on success or on any failure.
- **B-4 (documented lifetime).** The verb's usage text and doc comment MUST
  say that the token is valid until the rauthy API key rotates: it is a
  function of that key's secret, so a rotation changes the token, and a
  client must then be given the new one. A token printed before a restore
  is valid after it exactly when the restored key set is the same.
- **B-5 (one derivation).** The value MUST be the one the supervisor gives
  rauthy as `DYN_CLIENT_REG_TOKEN` for the same key set (052 D-6, D-8): the
  verb calls the same function and has no copy of the label or the
  algorithm.

## 4. Functional requirements

- **FR-001.** A test asserts that for a fixture key set under `token`, the
  verb's stdout equals `RauthySecrets::registration_token` for that key set
  followed by one newline, its stderr does not contain the token, and its
  exit code is `0`.
- **FR-002.** A test asserts that under `open` and under `off` the verb
  exits nonzero, writes nothing to stdout, names the setting on stderr, and
  that a setting that does not parse is refused.
- **FR-003.** A test asserts B-1: the verb runs against a key set directory
  whose files are read-only and leaves every file under the data directory
  byte-identical, with no rauthy listening.
- **FR-004.** A test asserts B-3 with tracing at its most verbose
  (`RUST_LOG=trace`): the token appears on stdout only.
- **FR-005.** The verb joins 030 B-1's verb set through the parsing table,
  so 030 AC-2's derivation covers it with no edit to that test's
  expectation once B-1 carries the annotated entry (D-2).

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-cli --locked --test registration_token`
  passes, covering FR-001 to FR-004.
- **AC-2.** `cargo test -p rahi-cli --locked --test cli` passes with the
  verb in `VERBS` and in `--help`, and its usage text states B-4.

## 6. Out of scope

Rotating the token apart from the rauthy API key, which would need a stored
token and reopens what 052 D-6 rejected. Printing any other secret of the
key set. A verb that registers a client on the operator's behalf. The
`rahi idp blocks` verbs, which are 058's; whichever of 058 and this spec is
built first introduces the `idp` verb group and the other joins it.

## 7. Resolved decisions

- **D-1 (2026-12-17; the owner's ruling).** 052 D-6 left the operator with no
  supported way to read the derived token, and its Status note (2026-12-14)
  proposed `rahi idp registration-token`, refusing under `open` and `off`,
  read-only like 058's `rahi idp blocks`. On 2026-12-17 the owner ruled for
  the proposal, with four conditions, which are B-1 to B-4: read-only, like
  `rahi idp blocks`; refuses under `open` and `off`, where no token exists;
  prints to stdout only, never to logs or the ledger; and says in its
  documentation that the token is valid until the rauthy API key rotates.
  The reason, as 052 D-6 and D-17 frame it: under the default `token`
  setting a self-registered client cannot register at all unless the
  operator can hand it the token, and the derivation that keeps the key set
  read-only and replica-consistent must not cost the operator a hand-rolled
  HMAC. The ruling decides that the verb is wanted and on what terms; it
  did not ratify this spec; D-3 records the approval.
- **D-2 (2026-12-17; a new spec, not an edit of 030).** The verb set is
  030's, and 030 is `complete`. Adding the verb by editing 030's text would
  leave a complete spec with unimplemented behavior until this build lands.
  As 042 and 047 did, a later spec adds the verb: 030 B-1's argv list
  carries an annotated entry, `` `idp registration-token` (060) ``, added in
  the change that approves this spec, and 030 AC-2's test resolves the
  annotation against this spec's `implementation` field, so the required
  verb set grows when this spec flips to `in-progress` and not before.
  Rejected: amending 030 directly; carrying the verb inside 052, whose
  territory names no verb (052 D-6).
- **D-3 (2026-12-17; approved).** The owner approved this spec on
  2026-12-17. The approving change flips `status` to `approved`, adds
  `` `idp registration-token` (060) `` to 030 B-1's argv list (D-2), and turns
  the `references` edges on 030's `verbs.rs`, `lib.rs` (rahi-cli) and
  `lib.rs` (rahi-ops) into `additive` `extends` edges. `cli.rs` gets no edge:
  FR-005 needs no edit to its expectation. `rauthy_env.rs` stays a
  reference until a build shows a helper must be exposed there, and the build
  then declares the edge.
- **D-4 (2026-12-17; the verb is not an entry point of 043 B-4a).** 043
  FR-008's test in `cli.rs` runs every verb of `VERBS` against a volume
  whose locks are held elsewhere and requires each to refuse at a lock. 043
  B-4a's gate is for an entry point "that can open, attach to or reset the
  app store, or spawn Rauthy", and B-1 forbids this verb all four, so it
  takes no lock: taking one would make it refuse exactly while the cell
  runs, which is when an operator needs the token. The verb is therefore
  answered in `run_with` before the runtime is built, as `--version` is,
  and never reaches the gate, the back channel or the store. FR-008's test
  keeps its assertions for every other verb and, for this one, still
  asserts that nothing on the volume was created, the record was not
  touched and no Rauthy was spawned; that one-verb branch is the `additive`
  edge on 030's `cli.rs`, which D-3 left to the build. Rejected: taking
  `transition.lock` shared, which buys nothing for a process that reads one
  key file, and a lock-free entry in B-4a's table, which is 043's text.
- **D-5 (2026-12-19; the verb is not a store-opening verb of 053 B-10).**
  053 FR-008's test in `patched_volume_refused.rs` runs every verb of
  `VERBS` against a patched-era volume and requires each to exit `2` with
  B-10's message. B-10 binds "every store-opening verb", and its refusal
  runs inside 043's gate after the locks (053 D-17). B-1 forbids this verb
  to open a store or start Rauthy, and D-4 keeps it out of that gate, so it
  has no refusal to give: on such a volume it prints the token when
  `keys/rauthy.json` is there and fails on the missing key file when it is
  not. The token it prints is the one that key set derives, which is true
  whatever release wrote the stores. FR-008's test keeps every assertion
  for every other verb and, for this one, still asserts that no Rauthy was
  started and that the volume is exactly as found; that one-verb branch is
  an `additive` edge on 053's `patched_volume_refused.rs`. Rejected:
  inspecting the volume for B-10's evidence outside the gate, which reads
  the volume before 043's locks (the alternative 053 D-17 rejected), and
  entering the gate, which D-4 rejected.

## Verification

```verify:cli
cargo test -p rahi-cli --locked --test registration_token
cargo test -p rahi-cli --locked --test cli
```
