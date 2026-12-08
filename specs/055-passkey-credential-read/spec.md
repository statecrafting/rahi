---
id: "055-passkey-credential-read"
title: "Passkey credential read: the identity proxy records each passkey rauthy accepts, and the cell reads a principal's credential ids and COSE public keys, each confirmed live against rauthy at the read"
status: approved
kind: feature
domain: identity
created: "2026-12-07"
authors: ["Bartek Kus"]
implementation: in-progress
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
references:
  - { unit: { kind: file, path: "crates/rahi-ops/src/rauthy_session.rs" }, role: context }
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

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test passkey
cargo test -p rahi-cli --locked --test passkey_credentials
```
