---
id: "064-transaction-size-bound"
title: "Bound a transaction's encoded size so one write cannot exceed the replication log file"
status: approved
kind: kernel
domain: store
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: in-progress
risk: high
wave: 3
depends_on:
  - "011-store-hiqlite"
extends:
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/lib.rs", nature: amending }
establishes:
  - "crates/rahi-store/src/txn_size.rs"
  - "crates/rahi-store/tests/txn_size.rs"
summary: >
  The engine serialises a write batch into one replication log entry, and that
  entry must fit the log file whose size is `wal_size`. An entry larger than
  the file cannot be written and the write path does not recover from the
  attempt: the node stops serving writes until it is restarted. The
  per-parameter ceiling (spec 016 `MAX_VALUE_BYTES`) bounds one value but not
  the batch, so a batch of many values each under that ceiling can still
  exceed the file. This spec sets `wal_size` explicitly and refuses a batch
  whose encoded entry would exceed a stated bound well below it, before the
  batch reaches the engine, with a stable error, so the store keeps serving.
---

## Purpose

`rahi_store::Store::txn` and `execute` submit a batch the engine turns into a
single replication log entry. The entry has to fit the log file. rahi already
bounds a single parameter (spec 016), but not the batch as a whole, so a
caller that assembles a large enough batch of in-bound values can produce an
entry larger than the file. The engine cannot write it and does not degrade
gracefully; the store stops serving writes. This spec adds the missing
whole-transaction bound at the write boundary.

## Territory

`crates/rahi-store/src/txn_size.rs` (new), the `txn` and `execute` methods and
the node configuration in `crates/rahi-store/src/store.rs`, and the module's
exports in `crates/rahi-store/src/lib.rs`. No other crate. The engine's log
file size and its write path are upstream and unchanged.

What a caller sees: a transaction whose encoded entry approaches `WAL_SIZE`
(about 8 MiB) is now refused with `Error::Validation` naming the size and the
limit, instead of being submitted. Such a transaction was never safe to submit
(it could stop the store), so the refusal surfaces a condition that previously
produced an outage, not a working path that is being taken away. A caller with
its own transaction-size ceiling well below the bound sees no change.

## Behavior

- **B-1 (explicit log file size).** The store sets the engine's `wal_size`
  explicitly rather than inheriting a default, so the bound in B-2 is stable
  and does not move with an upstream default. The value is `WAL_SIZE`.
- **B-2 (whole-transaction bound).** `txn` and `execute` compute an upper
  bound on the encoded entry the batch would produce and refuse, before
  submitting anything to the engine, a batch whose bound exceeds
  `MAX_TRANSACTION_BYTES`, which is held a wide margin below `WAL_SIZE`. The
  refusal is `Error::Validation` and names the measured size and the limit.
- **B-3 (the estimate never undercounts).** The size estimate counts each
  statement's full SQL byte length and each parameter's full byte length, and
  rounds up a fixed allowance for the encoding's own bookkeeping. The data
  bytes are exact; the allowances only ever make the estimate larger. A value
  inlined into SQL is counted whole as part of the SQL length, so escaping
  that enlarges the text cannot make the estimate too small.
- **B-4 (the store keeps serving).** Because the refusal submits nothing, a
  refused transaction leaves the store able to serve the next request. This
  is the difference from letting the oversized entry reach the engine.

## Functional requirements

- **FR-001.** `txn_size::WAL_SIZE` is the `wal_size` the store passes in its
  node configuration (B-1).
- **FR-002.** `txn_size::MAX_TRANSACTION_BYTES` is strictly less than
  `WAL_SIZE`, by a margin that covers the engine's per-entry framing that the
  estimate does not model (B-2).
- **FR-003.** `txn_size::encoded_size` returns, for a batch of statements, a
  value greater than or equal to the bytes the engine encodes for that batch
  (B-3).
- **FR-004.** `Store::txn` calls the batch check and `Store::execute` calls
  the single-statement check after the per-parameter check and before the
  engine call; a batch over the bound returns `Error::Validation` and submits
  nothing (B-2, B-4).

## Acceptance criteria

- **AC-1.** `cargo test -p rahi-store --locked --test txn_size` passes.
- **AC-2.** The test shows a batch at the bound committing (so the bound sits
  below the file-size cliff, not at it), a batch one step over the bound
  refused with `Error::Validation` and nothing written, and a normal write and
  read succeeding after the refusal.
- **AC-3.** `cargo clippy -p rahi-store --all-targets --locked -- -D warnings`
  is clean.

## Out of scope

- The engine's own behavior on an entry that does exceed the file, and the
  engine feature that turns its write-path abort into an error: that is a
  second line and does not keep the node serving (the error is fatal to the
  replication core), so the chassis-side refusal here is the primary bound.
- Recovery of a store that has already stopped, and the restart path.
- Any change to the per-parameter ceiling (spec 016).

## Resolved decisions

- **D-1 (2026-12-22, build decision).** The bound is a conservative upper
  estimate plus a wide margin rather than the exact encoded size, because the
  exact encoding is the engine's and modelling it would couple this crate to
  an upstream format. The estimate counts the data bytes exactly and rounds
  the bookkeeping up, so it never undercounts; the margin (`WAL_SIZE` minus
  `MAX_TRANSACTION_BYTES`) covers the framing it does not model. A refused
  batch that would in fact have fit is acceptable; an accepted batch that
  would not have fit is not, and cannot occur.
- **D-2 (2026-12-22, build decision).** The refusal reuses `Error::Validation`
  rather than a new error kind: the condition is caller input that is too
  large, which is what `Validation` already means across the write path (an
  empty batch and an over-ceiling parameter are both `Validation`). The
  message names the size and the limit so a caller can act.

## Verification

```verify:cli
cargo test -p rahi-store --locked --test txn_size
cargo clippy -p rahi-store --all-targets --locked -- -D warnings
```
