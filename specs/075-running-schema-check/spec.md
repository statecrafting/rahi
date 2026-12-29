---
id: "075-running-schema-check"
title: "A running process serves only a schema it knows"
status: draft
kind: feature
domain: store
created: "2026-12-29"
authors: ["Bartek Kus"]
implementation: pending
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
establishes:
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
one new test file in `rahi-store` and one in `rahi-cli`. `deploy/README.md`
describes the rollout. This draft claims only its two test files; the
change that builds it declares the units it extends.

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

## Verification

```verify:cli
cargo test -p rahi-store --locked --test running_schema
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked --test running_schema
```
