---
id: "075-running-schema-check"
title: "A running process serves only a schema it knows"
status: approved
kind: feature
domain: store
created: "2026-12-29"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "011-store-hiqlite"
  - "020-edge-server"
  - "026-streaming-responses"
  - "030-operational-verbs"
  - "032-cluster-topology"
  - "036-manifest-and-schema-evolution"
  - "043-patched-dependency-adoption"
  - "046-named-migration-sets"
  - "047-managed-service-lifecycle"
extends:
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/error.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/lib.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/migrate.rs", nature: additive }
  - { spec: "046-named-migration-sets", unit: "crates/rahi-store/src/migration_set.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/router.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/migrate.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
establishes:
  - "crates/rahi-store/src/schema_guard.rs"
  - "crates/rahi-store/tests/running_schema.rs"
  - "crates/rahi-cli/tests/running_schema.rs"
summary: >
  A binary serves a store ahead of it only across migrations declared additive
  (036 B-8, 046 B-10), and `serve` asks this when it starts. This spec makes
  the same rule hold for as long as the process runs. A process whose store
  moves past it across a migration that is not additive stops serving: its
  writes are refused, it answers 503, and it stays a member of the store until
  it is replaced.
---

# 075: A running process serves only a schema it knows

## 1. Purpose

Spec 036 B-8 and spec 046 B-10 say which schemas a binary may serve: its own,
and a newer one reached only through migrations declared additive. `serve` asks
the question when it starts. This spec makes the answer hold while the process
runs.

## 2. Territory

The write calls of `StoreHandle` (011), the readiness answer and the router's
outermost layer (020), and `serve`'s watch over its store (030, 043 B-7), with
one new test file in `rahi-store` and one in `rahi-cli`. The check itself is
`crates/rahi-store/src/schema_guard.rs`. `deploy/README.md` describes the
rollout.

## 3. Behavior

- **B-1 (the rule).** A process MUST NOT serve a store whose recorded history,
  in any migration set, holds a version above the last one the process carries
  that is not recorded additive. This is the question of 036 B-8 and 046 B-10,
  unchanged: a set the process does not carry is ahead from version 1, and a
  row that does not say it is additive is not.
- **B-2 (writes).** While `serve` runs, every write made through a handle the
  cell or its services received MUST ask B-1 inside the same transaction, on
  the state the write applies to. When the answer is no, the transaction is
  rolled back and the call returns `Error::Stale` naming the set and the first
  such version. The results of a write that is admitted are the caller's
  statements' only.
- **B-3 (the watch).** `serve` also asks B-1 once a second on its own replica,
  so a process that writes nothing notices too. The first refusal under B-2
  counts as the same notice. A read that fails, or that answers without the
  baseline row every migrated store holds, is no answer: it neither gives the
  notice nor withdraws it.
- **B-4 (what stops).** On the first notice, once and for the life of the
  process:
  - `/readyz` answers 503 with `"status": "schema_ahead"`;
  - every route except `/healthz`, `/startupz`, `/readyz` and `/metrics`
    answers 503;
  - open streams are drained as in a stop (026 B-7), and the managed services
    receive the stop broadcast (047 B-4);
  - the log names the set, the version found and the version the process
    carries. No public answer does.
- **B-5 (what stays).** The process does not exit, its store node keeps voting
  and replicating, and `/healthz` stays 200. With three nodes the store runs
  inside the processes that serve, so a node that left at the notice could take
  the quorum from the migration that is still running. The process ends when it
  is stopped or replaced.
- **B-6 (the chassis's own records).** The ledger, the denial queue and the
  chassis's own tables are not written through a handle B-2 describes. A denial
  recorded before the notice still reaches the chain.
- **B-7 (additive migrations).** A migration declared additive gives no notice
  and changes nothing for a running process.
- **B-8 (the verbs).** `migrate`, `backup`, `restore` and the `ledger` verbs
  keep the checks they have.

## 4. Functional requirements

- **FR-001.** The judgement is `rahi_ops::migrate`'s for a start, a write and
  the watch: one function decides, tested over histories without a store.
- **FR-002.** A store test commits a migration that is not additive between two
  writes of an older handle, and asserts that the second is refused and leaves
  no row, for `execute` and for `txn`, in the set `app`, in a named set, and in
  a set the handle does not carry.
- **FR-003.** The cost of B-2 is measured for one write on one node and
  recorded here as a dated decision before this spec is complete.

## 5. Acceptance criteria

- **AC-1.** With `serve` running, a newer binary applies a migration that is
  not additive. The older process refuses its next write, answers `/readyz`
  503 `schema_ahead` within two seconds, answers a cell route 503, keeps
  `/healthz` 200, and is still running.
- **AC-2.** The same run with an additive migration changes no answer.
- **AC-3.** On three nodes, a run of `migrate --adopt-manifest` with two
  migrations, the first not additive, completes while every older process is
  running, and the processes that replace them become ready one at a time.
- **AC-4.** A process that has given the notice stops on SIGTERM within 043
  B-9's bound and exits as an ordinary stop does.

## 6. What this changes in spec 036

036 B-10 says that replicas on the old image keep serving after the migration
Job. Once this spec is approved that holds for a deploy whose migrations are
all additive. Across any other migration they stop serving at the notice, and
the cell answers again when the first replaced replica is ready. The manifest
half of B-10 is unchanged. `deploy/README.md` says the same.

## 7. Out of scope

- **`migrate` refusing while an older process is a member.** The store's
  membership names nodes and addresses, not the schema each process carries, so
  this would need a record every process keeps current. The shipped rollout
  also runs the migration Job before the image changes, when every member is
  the older one.
- The cache group, which holds nothing durable, and the identity provider's own
  store.
- A process built before this spec.

## 8. Resolved decisions

- **D-1 (2026-12-29, owner decision).** The process stops serving and stays up
  (B-5). Rejected: exiting as on a terminal store failure (043 B-7), which
  could cost a migration its quorum.
- **D-2 (2026-12-29, owner decision).** Both the check in each write and the
  watch. Rejected: the watch alone, which leaves the time between two reads;
  and the check alone, which a process that only reads never meets.
- **D-3 (2026-12-29, owner decision).** A deploy with a migration that is not
  additive answers 503 from that migration until the first replaced replica is
  ready, and 036 B-10 is narrowed as section 6 says.

- **D-4 (2026-12-29, build decision).** The check in a write (B-2) is one
  statement, first in the transaction, that fails unless the version tables
  hold as many rows as when they were last judged. Recorded versions are only
  added, so an equal count is the same history. A failure rolls the
  transaction back; the history is then read through the leader and judged,
  and the write is submitted again or refused. The rule therefore stays in
  `rahi_ops::migrate` alone (FR-001) and the store does not know it. Rejected:
  a statement that states the rule in SQL, which would be a second judgement,
  and would fail to prepare on a store without the tables or their columns.
- **D-5 (2026-12-29, build decision).** The statement fails by offering NULL to
  the one column of `rahi_schema_guard`, a table that never holds a row,
  created when a node opens like the chassis's other tables. Its constraint
  message is its own, so no failure of a caller's statement is mistaken for
  it. A version table that did not exist is checked for still not existing.
  After eight attempts with the history still moving, the write is not made and
  the call returns `Error::Upstream`.
- **D-6 (2026-12-29, build decision).** The writes covered are
  `StoreHandle::execute` and `StoreHandle::txn`, the only two that submit SQL.
  The outbox, leases and fenced transactions, receipts, work claims, the
  governed facade and a migration run by the cell all go through them. A
  governed lease writes through the kernel's handle, so the kernel is given the
  guarded one; it writes nothing else with it. The ledger, identity, the
  passkey record and the terminal watch keep the plain handle (B-6). The cache
  group holds nothing durable and is not covered. Because
  `execute` now runs in a transaction for a cell, a statement SQLite refuses
  inside one, `VACUUM` for example, cannot be run through a cell's handle.
- **D-7 (2026-12-29, build decision).** The refusal B-2 returns names the
  schema, and a handler may put it in its answer, which B-4 forbids. The
  outermost layer therefore asks for the notice again when a handler returns,
  and replaces a server error (5xx) with its own 503. The layer is outside
  the session and bearer layers, so a refused request reaches neither.
- **D-8 (2026-12-29, build decision).** A managed service that fails after the
  notice and before a stop is logged and is no reason of the later stop, nor is
  one that outlasts the join bound then; 047 B-7's stop of the process does
  not apply, because B-5 keeps the process up. During a stop, only a service
  whose error is the refusal itself is excused; every other failure is
  recorded as 047 says.
- **D-9 (2026-12-29, build decision).** The streams are drained again once a
  second after the notice, because a request admitted just before it can open a
  stream after the first drain ended.
- **D-10 (2026-12-29, build decision).** FR-003, measured: the check adds 9 to
  16 microseconds to the median of one write. Three runs on one node of an
  Apple M1 Max, release build, 2,000 single-row inserts each through a plain
  and a guarded handle in turn, over a history of 60 `app` versions and 20 of
  a named set: medians 202, 216 and 253 microseconds plain against 210, 232
  and 266 guarded; means 324, 336 and 320 against 327, 349 and 354. The
  machine carried other work (load average about 21), so the 95th percentiles
  (0.7 to 0.9 ms both ways) show no difference to rely on. A slower disk adds
  to both alike, because the check adds no log entry of its own. To repeat it:
  `cargo test --release -p rahi-store --test running_schema -- --ignored
  --nocapture`.
- **D-11 (2026-12-29, owner decision).** A cell may lose `VACUUM` through its
  store handle, as D-6 describes. Rejected: an exception for it, which would
  leave one kind of write unchecked. The release note names it, because a cell
  that runs `VACUUM` this way gets an error.

## Verification

```verify:cli
cargo test -p rahi-store --locked --test running_schema
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked --test running_schema
```
