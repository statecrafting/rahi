---
id: "055-passkey-credential-read"
title: "Passkey credential read: the identity proxy records each passkey rauthy accepts, and the cell reads a principal's credential ids and COSE public keys, each confirmed live against rauthy at the read"
status: approved
kind: feature
domain: identity
created: "2026-12-07"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "011-store-hiqlite"
  - "021-idp-proxy-and-discovery"
  - "022-session-and-principal"
  - "030-operational-verbs"
  - "037-identity-recovery-and-live-proof"
  - "053-upstream-dependency-return"
summary: >
  A cell that verifies a WebAuthn assertion over its own challenge (platform
  spec 009, request M-1) needs each registered passkey's credential id and
  COSE public key for the signed-in principal's sub. Upstream rauthy 0.38.2
  stores both but answers neither on any route (PasskeyResponse carries name,
  times, flags and aaguid). rahi cannot read rauthy's store (two stores,
  never shared), and the patched-rauthy route 009 named is retired by 053.
  This spec records the credential where rahi already stands: the identity
  proxy reads the registration a browser sends to rauthy, and when rauthy
  accepts it, stores the credential id, COSE key and algorithm under the sub
  in a chassis table of the app store. The cell reads them in process, and
  every read confirms each record against rauthy's current passkey list
  through the custodied API key, so a passkey removed by any path is never
  returned.
establishes:
  - "crates/rahi-idp/src/passkey.rs"
  - "crates/rahi-idp/tests/passkey.rs"
  - "crates/rahi-idp/testdata/passkey/"
  - "crates/rahi-cli/tests/passkey_credentials.rs"
extends:
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/proxy.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: amending }
  - { spec: "023-observability", unit: "crates/rahi-edge/src/obs/metrics.rs", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: "crates/rahi-ops/src/rauthy_session.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/lib.rs", nature: additive }
references:
  - { unit: { kind: file, path: "crates/rahi-ops/src/rauthy_env.rs" }, role: context }
  - { unit: { kind: file, path: "crates/rahi-store/src/outbox.rs" }, role: context }
---

# 055: Passkey credential read

## 1. Purpose

Platform spec 009 (signed human acts) verifies a WebAuthn assertion over an
act's challenge, so that a third party can check the act from the decision
bundle and a root set alone. That needs, for the signed-in principal's `sub`,
each registered passkey's raw credential id and its COSE public key with its
algorithm (ES256 `-7`, EdDSA `-8`, PS256 `-37`, RS256 `-257`). 009 recorded
the gap as M-1 and addressed it to a patch of `rauthy-patched` under spec
043; spec 053 retired the patched era, and the request was re-addressed to
rahi on 2026-12-07 with the mechanism left to rahi.

Upstream rauthy 0.38.2 keeps `credential_id` and the serialized passkey in
its `passkeys` table (`src/data/src/entity/webauthn/passkey.rs`), hides both
from its `Debug` output, and answers only `PasskeyResponse` (name,
`registered`, `last_used`, `user_verified`, `resident_key`, `aaguid`,
`description`; `src/api_types/src/users.rs`) on
`GET /auth/v1/users/{id}/webauthn`. No route returns the key. Three ways
were weighed (D-1): reading rauthy's store is forbidden by the two-store
invariant; an upstream change is outside rahi's authority and timeline; a
seam of rahi's own is what this spec builds. rauthy is reached only through
the cell's origin (one deployment unit), so every passkey registration
passes through rahi's identity proxy (021 B-2), and the public key is in
the registration the browser sends.

## 2. Territory

- `crates/rahi-idp/src/passkey.rs` (new): the attestation reader, the
  `passkey_credentials` chassis table, the capture the proxy calls, and the
  read the cell calls.
- `crates/rahi-idp/src/proxy.rs` (021, amending): the one route the proxy
  reads instead of streaming, `POST /auth/v1/users/{id}/webauthn/register/finish`.
- `crates/rahi-idp/src/lib.rs` (021, additive): re-exports.
- `crates/rahi-cli/src/serve.rs` (030, amending): the composer hands the
  proxy the app store, and builds the reader with the custodied API key
  (031).
- Tests: `crates/rahi-idp/tests/passkey.rs` against recorded attestation
  objects under `crates/rahi-idp/testdata/passkey/` and a stub rauthy;
  `crates/rahi-cli/tests/passkey_credentials.rs` against a real rauthy when
  `RAHI_TEST_RAUTHY` is set, with spec 037's software authenticator
  (`rahi_ops::rauthy_session::Passkey`).

## 3. Behavior

- **B-1 (capture on acceptance only).** For a `POST` to
  `/auth/v1/users/{id}/webauthn/register/finish`, the proxy MUST read the
  request body (bounded, 64 KiB; a larger body is relayed unread and
  nothing is captured), forward it unchanged, and relay rauthy's answer
  unchanged. Only when rauthy answers `201` MUST it record the credential,
  under `sub = {id}` and the request's `passkey_name`. Any other answer
  records nothing. rauthy's acceptance is the authorization: the proxy MUST
  NOT judge who may register for `{id}`.
- **B-2 (what is recorded).** From `data.response.attestationObject`
  (base64url CBOR) the reader MUST take `authData`, require the attested
  credential data flag, and extract the credential id and the
  `credentialPublicKey` COSE_Key bytes exactly as the authenticator sent
  them, with its `alg` (label `3`). It MUST check that the credential id
  equals `data.rawId`. An algorithm outside `-7`, `-8`, `-37`, `-257`, a
  malformed object, or a mismatch records nothing. The row is `(sub, name,
  credential_id, cose_key, alg, captured_at)`; `(sub, name)` is the key,
  and a later accepted registration under the same name replaces the row,
  as rauthy does. No attestation statement, signature or private material
  is kept.
- **B-3 (capture never changes the answer).** A failure to parse or to
  write the row MUST NOT alter or delay the relayed answer beyond the write
  itself; it MUST be logged at `warn` with the sub and name (never the key
  or id bytes) and counted on `rahi_passkey_capture_total{outcome}`. The
  consequence is fail-closed: the cell's read does not return that
  credential.
- **B-4 (the read is live against rauthy).** `PasskeyCredentials::for_sub`
  MUST return, for one sub, only rows whose `name` appears in rauthy's
  current answer to `GET /auth/v1/users/{sub}/webauthn`, read with the API
  key spec 031 custodies (rendered access already includes `Users: read`),
  and whose `registered` lies within 120 seconds of `captured_at`. A row
  that fails either check is not returned (a passkey deleted, a user
  removed, or a name replaced outside the proxy, by any path, including a
  restore). If rauthy cannot be read, the read MUST answer an error, never
  the stored rows unchecked.
- **B-5 (in process only).** The read is a Rust API on the composed cell
  (`rahi_idp::PasskeyCredentials`). No HTTP route answers it, and the table
  is not part of `/operator`, `/binding` or any export beyond the app
  store's own backup.
- **B-6 (one tenant).** The table lives in the cell's app store, so its
  scope is the cell's one rauthy; a credential is returned only for the sub
  it was registered under.
- **B-7 (before the seam).** A passkey registered before this release, or
  while the row write failed, has no row and is not returned. The person
  re-registers it (deleting and adding it in rauthy's account page). This
  is stated in the CHANGELOG and the consumer contract.

## 4. Functional requirements

- **FR-001.** The attestation reader parses only the CBOR subset WebAuthn
  needs (maps, unsigned and negative integers, byte and text strings,
  arrays) with a depth and length bound, and returns the COSE_Key's exact
  byte span. It adds no workspace dependency; a CBOR crate would be a
  policy-path change in its own pull request first (D-2).
- **FR-002.** `passkey_credentials` is created with `CREATE TABLE IF NOT
  EXISTS` at store open, like `outbox` (011): `sub TEXT NOT NULL, name TEXT
  NOT NULL, credential_id BLOB NOT NULL, cose_key BLOB NOT NULL, alg
  INTEGER NOT NULL, captured_at INTEGER NOT NULL, PRIMARY KEY (sub, name)`.
- **FR-003.** The capture and the read take their store and rauthy client
  as injected seams, so `tests/passkey.rs` drives them with a stub rauthy
  and recorded attestation objects (ES256 and EdDSA at least, one
  malformed, one with a mismatched `rawId`).
- **FR-004.** `PasskeyCredential` carries `credential_id: Vec<u8>`,
  `cose_key: Vec<u8>`, `alg: i64`, `name: String`, `registered: i64`. It
  carries no signature counter; the cell keeps its own (009 B-5).

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-idp --locked --test passkey` passes: a
  `201` registration is captured with the exact COSE bytes; a `400` is
  not; a malformed object, an unknown algorithm and an id mismatch are not;
  the relayed answer is byte-identical in every case; a row whose name is
  absent from the stub's list, or whose `registered` is out of window, is
  not returned; an unreadable rauthy makes the read an error.
- **AC-2.** `RAHI_TEST_RAUTHY=1 cargo test -p rahi-cli --locked --test
  passkey_credentials` passes against the pinned rauthy: a software
  authenticator registers a credential through the cell's origin, the read
  returns its id and a COSE key that verifies an assertion the
  authenticator signs; a second user's sub does not return it; after the
  passkey is deleted through rauthy, the read no longer returns it.
  `live.yml` runs it with gated skips refused (037).
- **AC-3.** Platform 009's V-2 suite confirms a granting act with
  `assurance: passkey` on a cell on the release that carries this spec,
  and refuses a credential of another sub `credential-unknown`. This is a
  consumer criterion, recorded when run.

## 6. Out of scope

- Verifying an assertion, the act challenge and the signature counter:
  platform 009's.
- Registering or deleting a passkey: rauthy's, through its own pages.
- Backfilling passkeys registered before the seam (B-7).
- An upstream rauthy change that would expose the key; if one lands, a
  later spec may read it instead and retire the capture.

## 7. Resolved decisions

- **D-1 (2026-12-07, drafting; the mechanism).** Rejected: opening
  rauthy's hiqlite (the two-store invariant, spec 002); a `rauthy-patched`
  route (053 retired the patched era); an upstream pull request (outside
  rahi's authority, and no release date). Chosen: capture at the proxy on
  rauthy's acceptance, confirmed live at every read (B-1, B-4), which keeps
  rauthy the authority on which passkeys exist.
- **D-2 (2026-12-07, drafting; no CBOR dependency).** spec 037's software
  authenticator already writes the subset by hand; reading it is of the same
  size, and a new crate in `Cargo.toml` beside code is refused by the
  policy-isolation guard.
- **D-3 (2026-12-08, owner ratification).** On the owner's instruction
  "I owner approve it all, proceed with all the rahi related side of
  thing", given after reviewing this spec against platform 009 M-1, this
  spec moves from `draft` to `approved`. The approval itself is the
  owner's `statecraft-review-exception` approval on this change's run;
  this entry records the instruction, it does not substitute for that
  approval.
- **D-4 (2026-12-08, ratification check; every registration path).**
  Upstream rauthy `v0.38.2` (`20f0c20`) registers a passkey only through
  `POST /users/{id}/webauthn/register/finish` (`src/api/src/users.rs`):
  the signed-in path calls `reg_finish` and answers `201 Created`, and the
  magic-link path for a new account or a reset
  (`password_reset::handle_put_user_passkey_finish`) calls the same
  `reg_finish` and also answers `201`. `webauthn_finish` and
  `webauthn/auth/finish` authenticate and register nothing. B-1's one
  route therefore sees every registration rauthy accepts.
- **D-5 (2026-12-08, what the counter cannot see).** FR-004 leaves the
  signature counter to the cell (009 B-5 step 5 keeps
  `{ tenant, sub, credential_id, last_counter }`). That counter sees only
  the assertions made for the cell's own acts: a cloned authenticator used
  only for logins at rauthy is not detected by it, rauthy's own counter is
  not readable, and synced passkeys report zero, which 009 B-5 skips.
  This is a limit of the consumer's design, recorded here so it is not
  read as a guarantee of this seam.

- **D-6 (2026-12-08, build; how the body is bounded).** B-1 bounds the
  read at 64 KiB and relays a larger body unread. A body can only be
  relayed unchanged if it was not consumed finding out its size, so the
  bound is the declared `Content-Length`: a body that declares no length
  (chunked) or one above 64 KiB streams to rauthy exactly as before, and
  the capture counts it `unread`. A browser's `fetch` of a JSON string
  declares its length. When a declared body does not arrive whole (the
  client went away), there is nothing whole to forward and the proxy
  answers `400`; the client is gone and the request never reached rauthy.
- **D-7 (2026-12-08, build; where the table and its SQL live).** Section 2
  places the `passkey_credentials` table in `rahi-idp/src/passkey.rs`.
  Spec 022 is `complete`, and its FR-004 test
  (`the_crate_writes_no_account_row_anywhere`, AC-1) asserts that the
  rahi-idp crate carries no `INSERT INTO` and no `CREATE TABLE` at all.
  Both are honoured by a different mechanism, the one spec 043 used for
  the revocation tables: the table and its two statements live in
  rahi-store (`PASSKEY_CREDENTIALS_TABLE_SQL`, created by
  `ensure_chassis_tables` at every store open, which is FR-002 exactly;
  `StoreHandle::record_passkey_credential` and
  `StoreHandle::passkey_credential_rows`), on additive edges to 011's
  `store.rs` and `lib.rs`. `passkey.rs` keeps the reader, the capture and
  the read, and calls them. 022's text and test are untouched. Rejected:
  widening 022's test to admit this file (weakening a complete spec's
  acceptance), and creating the table at composition (a second place a
  chassis table is born).
- **D-8 (2026-12-08, build; how the cell reaches the read).** B-5's Rust
  API is an `AppState` extension: `state.extension::<PasskeyCredentials>()`
  in `Cell::routes`, present when the cell runs with an identity provider
  (`RAHI_RAUTHY_MODE` not `none`) and the key set holds the custodied API
  key. The rows are read through the leader (`query_consistent`, inside
  `passkey_credential_rows`): a
  just-registered credential must not be hidden by a lagging replica, and
  hiqlite's local read reports a failing statement as no rows, which would
  read as "no passkey" rather than as the error B-4 requires. rauthy's
  `404` for the list (the user is gone) reads as an empty list; any other
  non-success is an error.
- **D-9 (2026-12-08, build; where the counter lives).** B-3's
  `rahi_passkey_capture_total{outcome}` is registered with the edge's
  metrics (an additive edge on 023's `metrics.rs`), and the composer hands
  the capture an observer that increments it. rahi-idp does not depend on
  rahi-edge, and a metrics crate in its manifest would be a policy-path
  change of its own (D-2's reason). The outcomes are `captured`,
  `not_accepted`, `unread`, `malformed`, `unsupported`, `mismatch` and
  `write_failed`, each published at zero from the composition. The
  capture hands its observer the whole event (sub, name, outcome, reason),
  and the edge logs B-3's warning through `tracing` (target
  `rahi.passkey`) beside the count, since rahi-idp carries no logging
  dependency either; it names the sub, the name and the outcome, never key
  or id bytes. (The first cut printed to stderr; the review of #207 found
  it outside the structured log, and the labels absent until their first
  event.)
- **D-10 (2026-12-08, build; the AC-1 fixtures).** FR-003 asks for
  recorded attestation objects. The ones under `testdata/passkey/` are
  built by `make_fixtures.py` in the exact shape WebAuthn fixes (a `none`
  ES256 and a `packed` EdDSA whose statement carries an `x5c` array to
  skip), not captured from hardware: the capture verifies no signature, so
  only the shape and the exact key bytes matter there. The
  real-authenticator proof is AC-2, where the key the read returns
  verifies the assertion spec 037's software authenticator signs.
- **D-11 (2026-12-08, build; what AC-2 needed from 037).** The live proof
  signs an ordinary password user in through the cell's origin and
  registers a software authenticator for that user. 037's
  `rauthy_session` gains `Passkey::generate_for` (a credential for any
  login name; `generate` is that for the backup admin) and
  `AdminSession::login_password`, the password login 037's provisioning
  already performed inline, which that provisioning now calls (an
  amending edge; its requests and refusals are unchanged except that the
  login refusal names the account). The fixture cell's one route reports
  the read so the test can see it; it is the fixture's own route, as a
  product's would be, and no chassis route answers the read (B-5). The
  deletion AC-2 makes is an administrator's, by the cell's passkey-only
  backup admin through the origin: rauthy 0.38.2 asks a user who holds a
  passkey for that passkey's assertion (`mfa_code`) before deleting one
  of their own, and an admin deletion is the "any path" B-4 exists for.
- **D-12 (2026-12-08, build; B-7's notices).** The consumer contract
  (`docs/design/01-consumer-contract.md` section 8) states the read and
  B-7's re-registration in this change. The CHANGELOG entry is written by
  the release that carries this spec, as every entry is (039 B-2).
- **D-13 (2026-12-08, build; 025's no-minting guard).** The read and
  its tests present the API key spec 031 custodies; they mint nothing.
  025's `no_credential_is_minted_anywhere_in_this_workspace` flags the
  identifier, so the four files join its allowlist with that reason (an
  additive edge on 025's test), as 037 and 038 did for theirs.
- **D-14 (2026-12-08, review of #207; the table's name).** FR-002 names
  the table `passkey_credentials`. The automated review of #207 found that
  name open to collision with an app migration that declares the same
  table, since nothing reserves chassis table names and the chassis
  creates it with `IF NOT EXISTS` at every store open. The table is
  created as `rahi_passkey_credentials`, in the namespace spec 043's
  chassis tables use (`rahi_revocation_jti`, `rahi_revocation_sub`,
  `rahi_revocation_floor`, `rahi_upgrade_transition`); its columns, key
  and statements are FR-002's unchanged. FR-002's text is left as it was
  approved, so the record shows the name asked for beside the name
  built. No consumer reads the table by name (B-5), so the name is not
  part of the consumer contract.
- **D-15 (2026-12-08, CI of #207; the secret scan).** The secret scan's
  `generic-api-key` rule reads the fixtures' expected `credential_id` and
  `cose_key` values (url-safe base64 under a name containing "key" or
  "credential") as credentials. They are deterministic filler public-key
  bytes (D-10). `.gitleaks.toml` gains one allowlist entry on the
  mechanism 001 D-28 and 053 D-25 use: all three of the rule, exactly
  `crates/rahi-idp/testdata/passkey/expected.json`, and a secret of
  16 to 128 url-safe base64 characters. Renaming the fields to slip the
  rule was rejected: it hides the scan rather than answering it.
- **D-16 (2026-12-30, maintenance; reads no B-n: a test-support defect).**
  The test port allocator in `crates/rahi-idp/tests/passkey.rs` probes a
  port with a bind and drops the listener. On macOS a socket is marked
  close-on-exec in a second step, so a child that another thread spawns
  between the two steps keeps a listening copy, and the port stays taken for
  that child's life although the probe is closed. The cell or store given
  the port then fails to bind it with `Address already in use`. The
  allocator now also connects to the port after the probe is dropped, and
  goes on to the next port if anything answers. Every copy of the allocator
  in the workspace has the same check. Only test ports are affected; no
  requirement changes.

## 8. Status

- **2026-12-08 (build session).** B-1 to B-7 and FR-001 to FR-004 are
  built. AC-1 passes (`tests/passkey.rs`, three tests). AC-2 passes
  against Rauthy 0.38.2 (a local build of the tree whose `src/` equals tag
  `v0.38.2`, `20f0c20`), and `spec-spine verify` passes both declared
  commands; `live.yml` runs it on the pinned image with skips refused.
  `implementation` stays `in-progress` for AC-3 alone: platform 009's V-2
  suite needs a cell on a release that carries this spec, so it can only
  run after that release. It flips to `complete` when the platform records
  AC-3.
- **2026-12-12 (maintenance session; AC-3 recorded by the platform).**
  Both halves of AC-3 are recorded in statecrafting/statecraft.
  (a) The live granting act: on 2026-12-12 the cell
  `https://cell.statecraft.ing`, running
  `ghcr.io/statecrafting/statecraft-platform@sha256:3546e7a6db73ac7ba1be0eb8ec76976cc449f6a10a89572fa3b289adcca463f7`
  (statecraft source `bcc15a6`, rahi `=0.10.0`, the first release carrying
  this spec), read the owner's passkey through
  `rahi_idp::PasskeyCredentials`. A `role.grant` act answered `201` in
  mode `passkey` at `POST /api/acts`. After one browser WebAuthn
  assertion, `POST /api/acts/6f0c2a6634ec1d549734e71348b862771968a6bfe795584a90b101276dc80d71/assertion`
  answered `201` with assurance `passkey` and attestation
  `d0cd64e18867790ed1b744a5ab1bed8d2af3f430b1ec3b4018fdf410797aec20`.
  The record is section 7 of
  `docs/acceptance/2026-12-12-rahi-0.10.0-roll.md`, statecraft PR #162,
  squash commit `10d3269654ddde34e7abe16a2e21b16b649cbc77` on statecraft
  main. (b) The refusal: the V-2 test
  `rahis_credential_read_is_the_passkey_source` in
  `crates/statecraft-platform/tests/human_act_routes.rs` (added in
  `0f08e7b`, #148; unchanged on statecraft main `2996c92`) runs over the
  real `PasskeyCredentials` and a stand-in for rauthy's list route. It
  refuses an act by one sub confirmed with another sub's credential
  `credential-unknown` at the assertion route, and refuses a passkey
  rauthy no longer lists the same way (B-4). It runs in the platform's CI
  on every PR. It was not run live on the cell, which would need a second
  person's passkey; AC-3 names the suite, so the suite is the evidence.
  With both halves recorded, `implementation` flips to `complete`.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test passkey
cargo test -p rahi-cli --locked --test passkey_credentials
```
