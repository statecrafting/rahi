---
id: "058-operator-rauthy-key"
title: "Give the operator a second, narrowly scoped rauthy API key to lift an IP block and remove a user, and the verbs that use it"
status: approved
kind: kernel
domain: ops
created: "2026-12-12"
authors: ["Bartek Kus"]
implementation: in-progress
risk: critical
wave: 3
depends_on:
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "037-identity-recovery-and-live-proof"
summary: >
  The one rauthy API key a cell custodies (031 B-2, `ADMIN_KEY_NAME`) holds
  exactly what the chassis presents it for (031 D-8): clients, the client
  secret, user creation, roles, scopes, and session deletion. It cannot read
  or lift rauthy's IP blacklist and cannot delete a user, so an operator
  whose address rauthy blocked (a block survives a restart) or who needs a
  temporary user gone has no supported path. This spec keeps the app key as
  it is and adds a second key, `rahi-operator`, holding only `Blacklist`
  read and delete and `Users` read and delete, minted through the
  passkey-only backup admin's session (037 B-1) the way 043 D-24 already
  re-applies the app key's access, custodied in the key set, never loaded
  by `serve`, and presented only by three operator verbs: list the blocked
  addresses, lift one block, delete one user.
extends:
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/verbs.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/main.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: additive }
establishes:
  - "crates/rahi-ops/src/operator_key.rs"
  - "crates/rahi-ops/tests/operator_key.rs"
references:
  - { unit: { kind: file, path: "crates/rahi-ops/src/rauthy_session.rs" }, role: context }
---

# 058: A narrowly scoped operator key for rauthy's blacklist and users

## 1. Purpose

statecraft-39 reported, from the 0.10.0 roll of `cell.statecraft.ing`, that
the custodied rauthy admin API key lacks the `Blacklist` and user-delete
permissions. Two operator tasks therefore have no supported path:

- **Lifting an IP block.** rauthy blacklists an address that probes paths
  it treats as scanning or that fails logins past its threshold, and the
  block survives a restart. An operator locked out of their own cell, or
  whose test runner tripped the threshold, waits it out.
- **Removing a temporary user.** A user created for a check, a
  demonstration, or an acceptance run stays in rauthy, holding whatever
  roles it was given, because nothing the cell custodies may delete it.

The owner's test is least privilege. The app key is presented by the
long-running `supervise` and `serve` processes on every admin call; giving
it `Users` delete would put the power to remove any principal in the
process that runs app code, for a task the app never performs. The
operator's tasks are rare, deliberate, and run from a shell inside the
container, so their authority belongs in a credential only that shell
presents.

## 2. Territory

- `crates/rahi-ops/src/operator_key.rs` (new): the operator key's name,
  its access, its custody file, provisioning through the backup admin's
  session, and the three rauthy calls the verbs make.
- `crates/rahi-ops/src/rauthy_env.rs` (031): `OPERATOR_KEY_ACCESS` beside
  `API_KEY_ACCESS`, which is left unchanged.
- `crates/rahi-ops/src/supervise.rs` (031): provisioning at start.
- `crates/rahi-ops/src/lib.rs` (030): the module and the custody file's
  name.
- `crates/rahi-cli/src/verbs.rs`, `crates/rahi-cli/src/main.rs` (030): the
  three verbs.
- `crates/rahi-ops/tests/operator_key.rs` (new): the acceptance tests.

## 3. Behavior

- **B-1 (two keys, two scopes).** The app key keeps exactly the access
  `API_KEY_ACCESS` renders today; this spec MUST NOT widen it. A second
  rauthy API key named `rahi-operator` holds exactly
  `[{"group":"Blacklist","access_rights":["read","delete"]},{"group":"Users","access_rights":["read","delete"]}]`,
  with no expiry, and nothing else: no `create` or `update` on either
  group, and no other group.
- **B-2 (custody).** The operator key's token (`rahi-operator$<secret>`) is
  custodied in the key set as `operator_token`, mode `0600`, beside
  `rauthy_admin_token`, so a backup carries it with the other keys
  (constitution: one artifact with its keys). It is not in
  `KeySet::REQUIRED`: a key set without it is valid and gets one at the
  next start (B-3). `serve` MUST NOT read it, and no code path outside the
  B-4 verbs presents it.
- **B-3 (provisioning).** At every start, after rauthy is ready and the
  app key's custody step has run, `supervise` ensures the operator key:
  when `operator_token` is absent, when rauthy refuses it (`GET
  /auth/v1/api_keys/rahi-operator/test` answers 401 or 403), or when the
  access that route reports is not exactly B-1's, it logs in as the
  passkey-only backup admin (037 B-1). If the key does not exist it
  creates it with `POST /auth/v1/api_keys`, whose answer is the secret;
  if it exists it sets its access with `PUT
  /auth/v1/api_keys/rahi-operator` and, when the token was absent or
  refused, takes a fresh secret with `PUT
  /auth/v1/api_keys/rahi-operator/secret`. It then writes the token. The
  app key never gains the `ApiKeys` group; only the backup admin's session
  administers keys, as in 043 D-24. A key set with no backup passkey skips
  this step with one warning line naming the missing file; it is not a
  boot failure, because the operator key serves no request.
- **B-4 (verbs).** Three verbs, run inside the container, talk to rauthy
  over the loopback admin base and present the operator token:
  - `rahi idp blocks` lists blacklisted addresses with their expiry
    (`GET /auth/v1/blacklist`) and exits 0;
  - `rahi idp unblock <ip>` lifts one block (`DELETE
    /auth/v1/blacklist/{ip}`), refusing a value that does not parse as an
    IPv4 or IPv6 address before any call;
  - `rahi idp delete-user <id>` deletes one user by rauthy id (`DELETE
    /auth/v1/users/{id}`), first reading the user (`GET
    /auth/v1/users/{id}`) and printing its id and email, and refusing
    unless `--yes` is given.
  Each verb exits non-zero with the rauthy status and body when rauthy
  refuses, and with a message naming `operator_token` when the token is
  absent.
- **B-5 (no probing).** The verbs call only the routes B-4 names, read from
  rauthy's 0.38.2 source, and never discover a route by trying one: rauthy
  blacklists the caller's address for paths it treats as scanning.

## 4. Functional requirements

- **FR-001.** `OPERATOR_KEY_ACCESS` parses as JSON and a unit test asserts
  its group and right set equals B-1's exactly, so a later widening is a
  deliberate test edit.
- **FR-002.** A unit test asserts `API_KEY_ACCESS` is byte-for-byte the
  value before this spec and names neither `Blacklist`, `ApiKeys`, nor a
  `Users` `delete` right.
- **FR-003.** Provisioning and the verbs take the rauthy base and the key
  set as parameters, so the tests run them against a loopback stub that
  records each request's method, path, and `Authorization` header.
- **FR-004.** The new verbs join 030 B-1's verb set through the same
  parsing table, so 030 AC-2's derivation covers them without a test edit.

## 5. Acceptance criteria

- **AC-1.** Against the stub, a start with no `operator_token` logs in as
  the backup admin, creates `rahi-operator` with B-1's access, and writes
  the returned secret as `operator_token` at mode `0600`; a second start
  with a token the stub accepts and B-1's access makes no key
  administration call; a start whose `test` answer reports wider access
  sets the access back to B-1's.
- **AC-2.** `rahi idp unblock 203.0.113.7` sends `DELETE
  /auth/v1/blacklist/203.0.113.7` with `Authorization: API-Key
  rahi-operator$...`, and no request in any test of this spec carries the
  app key to a `Blacklist` or `Users` `delete` route.
- **AC-3.** `rahi idp delete-user <id>` without `--yes` reads the user,
  prints it, deletes nothing, and exits non-zero; with `--yes` it sends the
  `DELETE`.
- **AC-4.** `rahi idp unblock not-an-ip` exits non-zero before any request.
- **AC-5.** FR-001 and FR-002 hold.
- **AC-6.** Against the pinned rauthy (0.38.2), a live leg blacklists an
  address with the backup admin's session, lists it with `rahi idp
  blocks`, and lifts it with `rahi idp unblock`, and a temporary user is
  removed with `rahi idp delete-user --yes`.
- **AC-7.** `cargo test -p rahi-ops --locked` and
  `cargo test -p rahi-cli --locked` pass.

## 6. Out of scope

- Ledgering operator acts. The verbs run outside `serve`, and whether an
  operator's deletion of a principal is a ledger record is a question for
  the ledger's owner (013), not for this spec.
- Other rauthy administration (roles, sessions, clients) from a verb. Each
  would widen B-1 and is its own spec.
- rauthy's blacklist thresholds and its scanner path list. This spec lifts
  a block; it does not change what causes one.

## 7. Resolved decisions

- **D-1 (2026-12-12, drafting session; least privilege).** A second key
  scoped to the operator's tasks, not a wider app key. Alternatives
  rejected: (a) adding `Blacklist` and `Users` delete to `API_KEY_ACCESS`,
  which hands a process that runs app code the power to remove any
  principal, and which on an existing volume still needs 043 D-24's
  backup-admin re-apply, so it is not even simpler; (b) verbs that act
  through the backup admin's session directly, which makes the most
  powerful credential the cell holds (a full rauthy admin) the routine
  tool for routine tasks, when 037 introduced it for backup and 043 D-24
  confines it to key administration; (c) documenting `curl` with the
  backup admin, which is (b) without the guard rails and invites route
  probing (B-5).
- **D-2 (2026-12-12, drafting session).** The key is provisioned at start
  through the backup admin rather than bootstrapped by rauthy. rauthy
  0.38.2 applies `api_keys.json` and `BOOTSTRAP_API_KEY` only while it
  initializes an empty database
  (`src/data/src/migration/bootstrap/mod.rs`, `migrate_init_prod`;
  `reconcile` does not touch keys), so a bootstrap file would reach new
  volumes only, and every existing cell, including the one that reported
  this, would still lack the key.
- **D-3 (2026-12-12, drafting session).** `Users` `read` is granted with
  `delete` because `delete-user` shows the operator whom they are about to
  remove before it acts (B-4); `Blacklist` `read` because lifting a block
  starts with seeing it. Neither group gets `create` or `update`.
- **D-4 (2026-12-14, owner ratification).** On the owner's instruction
  "Proceed with all supervisor recommendations", given after reviewing the
  morning decision table, this spec moves from `draft` to `approved`, and
  the `extends` edges held in a frontmatter comment while it was draft
  (so the ratification check froze no approved file) are restored in this
  same change, before any code is written (Constitution III). The
  approval itself is the owner's `statecraft-review-exception` approval on
  this change's run; this entry records the instruction, it does not
  substitute for that approval.
- **D-5 (2026-12-22, owner authorization; 030 B-1's argv list).** FR-004
  has the three verbs join 030 B-1's verb set, and 030 AC-2 derives that set
  from B-1's text, but D-4's approval did not add them there, as the
  approvals of 042 and 060 did for theirs. 030 is `complete` and its text is
  the owner's, so the gap was put to the owner, who authorized exactly three
  annotated entries on 2026-12-22: `idp blocks` (058), `idp unblock <ip>`
  (058), and `idp delete-user <id> [--yes]` (058). They are B-4's argv. No
  other text of 030 changes, and the entries require nothing until this
  spec's build moves it to `in-progress`.

## Verification

```verify:cli
cargo test -p rahi-ops --locked
cargo test -p rahi-ops --locked --test operator_key
cargo test -p rahi-cli --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
