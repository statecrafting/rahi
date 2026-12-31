---
id: "042-ledger-lifetime-identity"
title: "Lifetime identity: one id names one decision for the life of the chain, and absence is proven rather than assumed"
status: approved
kind: kernel
domain: ledger
created: "2026-09-17"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "013-ledger-decision-chain"
  - "014-ledger-sealing-and-archive"
  - "030-operational-verbs"
establishes:
  - "crates/rahi-ledger/src/identity.rs"
  - "crates/rahi-ledger/tests/identity.rs"
extends:
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/src/append.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/src/chain.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/src/record.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/src/verify.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/src/lib.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/Cargo.toml", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/tests/append.rs", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/tests/common/", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/testdata/chains/", nature: additive }
  - { spec: "014-ledger-sealing-and-archive", unit: "crates/rahi-ledger/src/seal.rs", nature: additive }
  - { spec: "014-ledger-sealing-and-archive", unit: "crates/rahi-ledger/src/segment.rs", nature: additive }
  - { spec: "014-ledger-sealing-and-archive", unit: "crates/rahi-ledger/tests/seal.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/verbs.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/tests/cli.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "036-manifest-and-schema-evolution", unit: "crates/rahi-ledger/src/transition.rs", nature: additive }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "CHANGELOG.md", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
constrains:
  - { flavor: invariant-freeze, unit: "crates/rahi-ledger/src/identity.rs", note: "one id names one decision for the life of the chain; absence is never inferred from unavailable history" }
references:
  - { unit: { kind: file, path: "docs/design/01-consumer-contract.md" }, role: context }
summary: >
  The chain can say what happened but not whether a given decision ever
  happened, because spec 013 D-5 tells a lost compare-and-swap from a
  duplicate id by asking whether the id is resident and spec 014 deletes the
  row when its segment is sealed. Past the hot window a retried append
  therefore writes a second record under the same id, and full verification
  passes because a duplicate id is not a broken link. This spec gives every
  decision a narrow resident identity row that survives sealing, makes that
  row's primary key the arbitration inside the append transaction rather than
  a read before it, stamps the row in the seal transaction, and answers
  presence, proven absence, unproven history and proven ambiguity as four
  different answers. A chain sealed before this spec has no rows for its
  archived ids, so a cell refuses to serve until `rahi ledger reindex` has
  rebuilt them: the upgrade costs a stop, and the alternative is a cell that
  serves while its audit proof is silently wrong. The refusal, the reindex's
  behavior on damaged or ambiguous history, the cutover from a binary that
  does not stamp, and the permanent resident cost are all stated here rather
  than discovered in production.
---

# 042: Lifetime identity

## 1. Purpose

A governed cell's exactly-once story rests on being able to ask the chain one
question: has this decision already been recorded? Spec 013 D-5 answers it by
re-reading the chain after a failed insert, because hiqlite reports every
statement error in a transaction as one error and the variant carries no
signal. Spec 014 then makes that answer expire: when a segment is sealed the
rows leave `kernel_decisions`, so past the hot window "never appended" and
"appended and archived" are the same answer, and an appender that lost its
acknowledgement and retried appends a second record with the same id, the
same content, and a different parent. `verify_chain` still passes at both
depths, because the chain is linear and every link is intact; only the id is
used twice.

The defect is reproduced, not theorized, and the reproductions are the
consumer's, running against the published 0.1.0 chassis. A consumer appended
a decision, lost the receipt acknowledgement, sealed genesis and that
decision through `Ledger::seal_if_needed` into `FsArchive`, reopened the same
durable node and retried: two lifetime copies, identical in every field but
the assigned parent. A second reproduction defeats every pre-read repair.
Pause a retry after a complete and verified negative lookup, append and seal
the same decision in another task, then resume the retry: both appends
succeed at different hashes, so an archive scan or a segment count taken
before the insert closes nothing. A third records what a damaged archive
does: missing, corrupt and unreadable bodies answer `NotFound`, `Integrity`
and `Io`, and a resident-only lookup reports absence in all three, which is
the conflation this spec exists to remove. A process-local lock cannot cover
another node, and an application attempt marker can refuse a recovery it is
unsure of but cannot make the chassis's own append atomic with sealing.
Section 2.0 of the consumer contract records the limitation and says atomic
lifetime idempotence and its migration need a separately governed design.
This spec is that design.

Those three reproductions are load-bearing and this spec inherits them rather
than restating them: they are the consumer's `pinned_archived_retry_
duplicates_after_reopen`, `pinned_verified_lookup_does_not_fence_concurrent_
append_and_seal` and `pinned_archive_failure_is_not_proven_absence`, which
pass today because they assert the defect. FR-001, FR-002 and FR-004 are the
chassis-side transcriptions of the same three scenarios with the assertions
inverted, and they are red until this spec is implemented. The consumer's
diagnostics stay as they are until a chassis release carries this behavior;
flipping them to positive assertions is the consumer's work on the consumer's
own corpus, not this spec's, and nothing here asks for them to be deleted.

It serves constitution XI without amending it. The append stays a
compare-and-swap on a unique parent index inside one transaction, sealed
segments stay immutable, and every answer this spec gives is computed from
resident state alone, so a chain still verifies without archived history
resident. What it does not do quietly is pretend that a chain sealed under
spec 014 already carries the state this spec needs. It does not, the missing
state cannot be reconstructed without the archive, and B-10 makes that an
operator's stop rather than a silently wrong answer.

## 2. Territory

One new module in `crates/rahi-ledger`, `identity.rs`, and its integration
test. The module owns the identity table, the collision table, the per
segment coverage counters, the identity digest, the lifetime lookup, the
coverage accounting, and the reindex walk.

Additive extends on spec 013's `append.rs` (the insert transaction gains the
identity statement and classification reads the identity row), `chain.rs`
(the baseline DDL, the open-time backfill, the boot coverage gate, and the
repair open of B-15), `record.rs` (canonical bytes of a decision with its
parent omitted), `verify.rs` (the per-segment verification seam reindex
needs), `lib.rs` (the exports), `tests/append.rs`, `tests/common/`, and
`testdata/chains/` (the 0.1.0 fixture AC-3 is proved against); on spec 014's
`seal.rs` (the seal transaction stamps the rows it archives), `segment.rs`
(reading and verifying one archived body on its own) and `tests/seal.rs`;
and on spec 030's `rahi-cli` for the `ledger reindex` verb and the coverage
lines `ledger verify` prints.

The consumer contract's limitation paragraph is rewritten by the session that
lands this spec. `docs/` is in the coupling gate's bypass floor, so that edit
needs no edge; the `references` edge above records the dependency in the
other direction.

Two things this spec's Territory still does not contain, because they belong
to owners it may not amend: spec 030 B-1's verb list and spec 014's rationale
that the replicated store holds no history that grows without bound. Both now
carry an amendment for this spec, and neither is this spec's work: the owner
took them as D-1 and D-2, each edit is recorded as a dated decision in the
spec that owns it, and the change that lands them is the same change that
records the decisions here. A build session implementing 042 amends neither
further.

## 3. Behavior

- **B-1 (the resident state).** Three tables, created idempotently by
  `Ledger::open` as the chassis's own baseline rather than an application
  migration, for the reason spec 013 D-4 gives for `kernel_decisions`: the
  shape is fixed here, no app versions it, and a boot that found no table
  could not tell an empty chain from a deleted one. D-6 settles this against
  the non-additive-migration alternative and B-13 states exactly what the
  choice does and does not fence.
  - `kernel_decision_identity (id TEXT PRIMARY KEY, identity_digest TEXT NOT
    NULL, record_hash TEXT NOT NULL, segment_hash TEXT NULL)`, with
    `INDEX kernel_decision_identity_segment (segment_hash)`, which every
    coverage repair and every per-segment count reads.
  - `kernel_decision_collisions (id TEXT, record_hash TEXT, segment_hash TEXT
    NULL, identity_digest TEXT NOT NULL, PRIMARY KEY (id, record_hash))`,
    with `INDEX kernel_decision_collisions_segment (segment_hash)`, which the
    coverage recomputation reads beside the identity index (B-12).
  - `kernel_decision_coverage (segment_hash TEXT PRIMARY KEY, stamped INTEGER
    NOT NULL)`: how many of that segment's records are **accounted for**,
    which is the number of identity rows carrying its hash plus the number of
    collision rows carrying its hash (B-7). It is never incremented: it is
    written only by being recomputed from those two tables inside the
    transaction that wrote them, so it cannot drift from them. It is a cache
    of a count, never of a fact: every value in it is recomputable from the
    two tables, and FR-018 asserts that.

  Hashes are stored as the lowercase hex text `Hash::as_str` yields, the
  encoding `kernel_decisions.hash` and `kernel_segments.segment_hash` already
  use; B-9 prices that choice against a 32-byte blob and says why the crate's
  existing convention wins.
- **B-2 (the identity digest).** `identity_digest` is sha256 over the
  canonical bytes of the `Decision` with `prev_hash` omitted. Every other
  field is covered: id, kind, actor, capability, outcome, reason, payload,
  and `at`. The parent is excluded because a retry re-chains onto whatever
  head it finds, so the parent is the one field an honest retry is expected
  to change. No hashed byte of a record, a segment, or an export changes:
  the digest lives in a resident table and enters no envelope.
- **B-3 (one transaction writes both).** The record insert and its identity
  insert commit in one `txn`, the genesis record spec 013 B-4 writes
  included. `StoreHandle::txn` is one Raft log operation inside one SQLite
  transaction, so the pair is atomic and is ordered against every other
  write in this crate by the Raft log itself. The identity table's primary
  key MUST be the arbitration for a duplicate id, exactly as the unique
  parent index is the arbitration for a lost compare-and-swap: `append`
  never gates on a read, because a read before a write is not atomic against
  another node's append or another task's seal, which is what the second
  reproduction above demonstrates. Constitution IX and XI both hold
  unchanged.
- **B-4 (classification is lifetime-scoped).** After a failed insert,
  classification reads the identity row rather than `kernel_decisions`. A row
  whose `identity_digest` equals this decision's means the decision is
  already in the chain: return the stored `record_hash`, whether the record
  is resident or sealed. A row with a different digest is `Error::Conflict`
  naming the stored hash, as spec 013's contract already promises for a
  reused id. Classification reads that id's collision rows in the same
  query, and an id carrying any collision row is `Error::Conflict` naming
  every copy whatever the surviving identity row's digest says (B-12): on a
  twice-spent id, a digest that matches one copy proves nothing about which
  copy a retry meant. No row of either kind means either the insert failed
  for the reason spec 013 B-3 handles, which the head question decides, or that coverage is
  incomplete, which B-11 decides first. `Ledger::append` keeps its signature
  and becomes lifetime idempotent on a covered chain.
- **B-5 (sealing stamps, never deletes, and never redirects).** The
  transaction that inserts a segment header and deletes the archived rows
  (spec 014 B-2) additionally accounts for every record it archives. It
  cannot decide anything by reading first: `StoreHandle::txn` takes a batch
  of statements and offers no read between them, so each record's accounting
  is two self-arbitrating statements, in the same spirit as B-3's insert.

  The first is a **conditional** upsert, which may create a row but may
  never redirect one:

  ```sql
  INSERT INTO kernel_decision_identity (id, identity_digest, record_hash,
                                        segment_hash)
  VALUES (?id, ?digest, ?record_hash, ?segment_hash)
  ON CONFLICT(id) DO UPDATE SET segment_hash = excluded.segment_hash
    WHERE kernel_decision_identity.record_hash = excluded.record_hash
      AND kernel_decision_identity.segment_hash IS NULL
  ```

  An insert rather than a plain update, because a record appended by a
  binary that does not stamp has no row to update, and a seal that failed on
  it would make the first post-upgrade seal a hard stop; the insert instead
  closes that record's coverage from the body it is archiving, and the
  number of rows it had to create that way is B-13's detector for a writer
  that does not stamp. The `WHERE` is what makes the upsert safe on a chain
  that already spent an id twice. An existing row whose `record_hash` names
  a *different* record is B-12's collision, and stamping it would point that
  identity row at a segment which does not contain the record it names:
  `lookup` would then answer `Sealed { record_hash, segment_hash }` with a
  pair no body satisfies, `recover` would fetch the wrong segment and report
  `Integrity` on a healthy archive, and the segment that does hold the named
  record would silently lose a row from its count. The `WHERE` makes that
  statement a no-op instead. An already-stamped row is left alone for the
  same reason, which also makes a repeated seal idempotent.

  The second statement accounts for whatever the first one declined, and
  writes nothing when the first one accounted for the record:

  ```sql
  INSERT INTO kernel_decision_collisions (id, record_hash, segment_hash,
                                          identity_digest)
  SELECT ?id, ?record_hash, ?segment_hash, ?digest
  WHERE NOT EXISTS (SELECT 1 FROM kernel_decision_identity
                    WHERE id = ?id AND record_hash = ?record_hash
                      AND segment_hash = ?segment_hash)
  ON CONFLICT(id, record_hash) DO NOTHING
  ```

  Statements run in order inside one transaction, so this one sees the
  first one's effect: a record the upsert inserted or stamped is already
  accounted for and no collision row is written; a record it declined gets
  one. Every archived record therefore ends accounted for exactly once,
  in one table or the other, which is the invariant B-7 counts and AC-12
  asserts.

  The transaction's last statement recomputes the segment's counter from
  those two tables rather than incrementing anything:

  ```sql
  INSERT INTO kernel_decision_coverage (segment_hash, stamped)
  VALUES (?segment_hash,
          (SELECT COUNT(*) FROM kernel_decision_identity
            WHERE segment_hash = ?segment_hash)
        + (SELECT COUNT(*) FROM kernel_decision_collisions
            WHERE segment_hash = ?segment_hash))
  ON CONFLICT(segment_hash) DO UPDATE SET stamped = excluded.stamped
  ```

  so the counter cannot drift from the rows it counts, however the
  statements above resolved, and seal and reindex (B-8) reach the same
  number for the same rows because they run the same statement. The seal
  then asserts the written `stamped` equals the header's `count` and is
  `Error::Integrity` naming the segment otherwise, in the same form as the
  existing deletion-count assertion: that assertion is a **post-commit
  detection**, not a rollback, because `txn` commits the batch before any
  result is inspected. What the error reports is that the segment is not
  fully accounted for, which is exactly the uncovered state B-7 reports and
  B-8 repairs, so the detection hands the operator a repairable condition
  rather than a half-written one. This spec claims no rollback it cannot
  perform.

  No path in this crate deletes an identity row or a collision row: an id is
  spent for the life of the chain, and those two tables are the only place
  that remembers it once the record is archived.
- **B-6 (lookup and recovery).** `Ledger::lookup(id) -> Presence` with
  `Presence::Resident { record_hash }`, `Sealed { record_hash, segment_hash
  }`, `Absent`, `Unproven { segment_hash: Option<Hash> }`, and `Ambiguous {
  copies: Vec<Copy> }` (B-12). `Ledger::recover(id, &dyn Archive)` fetches
  exactly the one segment body the row names, verifies it the way spec 014
  B-4 verifies a body at full depth, and returns the `SignedRecord`. A body
  that is missing, corrupt, or unreadable is `Error::NotFound`,
  `Error::Integrity`, and `Error::Io` respectively. None of the five answers
  is ever produced from unavailable evidence: `Absent` requires complete
  coverage, `Ambiguous` requires two recorded copies, and an archive failure
  is an error rather than any of them. Conflating unavailable evidence with
  proven absence is how a duplicate gets written, and it is what the
  consumer's third reproduction records the current chassis doing.
- **B-7 (coverage is proven from resident state, and is cheap to prove).**
  Coverage is an accounting over **records**, not over ids, because an id can
  name more than one record on a chain written before this spec. A record is
  *accounted for* when the resident state holds exactly one row naming it: an
  identity row whose `id` and `record_hash` are its own, or a collision row
  under that same `(id, record_hash)` key (B-12). Coverage is complete when
  every resident record is accounted for and, for every row of
  `kernel_segments`, `kernel_decision_coverage` holds a `stamped` equal to
  that header's `count`, where `stamped` is the recomputed number of identity
  *and* collision rows carrying that segment's hash (B-1, B-5). Counting
  records rather than ids is what lets a segment holding a twice-spent id
  still reach its header's `count`, which is what B-12 relies on when it lets
  an ambiguous chain serve: the surviving copy is an identity row, every
  further copy is a collision row, and all of them are counted. The two rules
  are one rule, and AC-12 asserts it directly. Both halves are answerable
  without the archive and without scanning the identity table: the resident
  half is bounded by the hot window (spec 014 B-1, default 10,000 rows) and
  the sealed half is one row per segment. A segment with no counter row, or
  a counter below its header's `count`, is uncovered: it was sealed by a
  binary that does not stamp, or a reindex over it has not finished.
  - `Ledger::coverage() -> Coverage` reports the verdict and only the
    verdict: the uncovered segment hashes, and the count of resident records
    that are not accounted for (no identity row and no collision row naming
    them). Both are answerable from the hot window and one metadata row per
    segment, so the verdict costs nothing that grows with the identity table,
    and it reads through the leader (`query_consistent`, spec 011 B-3)
    because it is the input to a refusal.
  - The identity row total and the collision total are deliberately **not**
    part of that verdict. Counting either is a lifetime aggregate over a
    table that grows one row per decision, and the boot path may not pay it
    (AC-10). `Ledger::identity_totals()` answers them separately, and only
    `rahi ledger verify` and `rahi preflight` call it: they are operator
    commands run on demand, where an aggregate proportional to the chain is
    the honest price of the number the operator asked for. Nothing on the
    boot path or the append path calls it.
  - The verdict is evaluated at `open`, by `Ledger::recheck_coverage()`, and
    by `rahi ledger verify` and `rahi preflight`. It is **not** evaluated per
    append: a leader round trip inside every append would make the audit
    path the slowest path in the cell. `append` reads a cached verdict that
    `open` and `recheck_coverage` set, and that only this node's own
    observations can move (B-11).
  - `rahi ledger verify` prints all four numbers at both depths, the two
    verdict numbers and the two totals, and nothing consults the archive to
    compute any of them.
- **B-8 (reindex closes a chain sealed before this spec, or says why it
  cannot).** `Ledger::reindex(&dyn Archive) -> ReindexReport` walks the
  uncovered segments from the newest backwards. For each one it fetches the
  body, verifies it at full depth, and only then writes, in one transaction
  per segment: the accounting for every record in the body, by exactly
  the three statements B-5 uses and in the same order, so seal and reindex
  are one accounting rather than two that must be kept agreeing. The
  conditional upsert stamps a row that names the same record and was not yet
  stamped, inserts one where none exists, and declines to redirect one that
  names a different record; the collision statement catches whatever the
  upsert declined; and the counter for that segment is recomputed from both
  tables. Reindex is therefore idempotent, is resumable after an
  interruption, converges under two reindexers on the same segment, and
  never overwrites, redirects, or deletes a row another transaction wrote.
  The unstamped-row case is why reindex needs the upsert rather than a plain
  insert-or-ignore: a record backfilled while resident (FR-008) and then
  sealed by a replica that does not stamp leaves a row that exists but
  carries no segment, and an insert-or-ignore would skip it and leave that
  segment permanently one short of its `count`.

  What it does with damaged or contradictory history is the point of this
  behavior, and in every case it is to fail visibly and continue rather than
  to choose:
  - A body that is **missing**, **unreadable**, or **fails verification** is
    never used as a source of identity rows. The segment stays uncovered,
    the report records it under its cause (`NotFound`, `Io`, `Integrity`),
    the walk continues to the remaining segments, and the verb exits with
    the most severe of the causes it collected. Coverage is not complete and
    is never reported as complete.
  - A body whose record count disagrees with its header's `count`, or whose
    recomputed `segment_hash` differs from the header's, is `Integrity` for
    that segment by the same rule. This spec adds no repair for a segment
    header and a body that disagree.
  - A body that names an id already carried by an identity row, or twice
    within itself, is B-12: recorded as a collision, never resolved.
  - A **partially covered** segment (some rows present from an earlier run,
    some missing) is completed, because the writes are insert-or-ignore and
    the counter is recomputed rather than incremented.
  - A segment whose counter already equals its header's `count` is skipped
    without an archive fetch.

  `ReindexReport` carries, per segment, whether it is now covered and why not
  when it is not, plus the totals: segments walked, rows written, collisions
  recorded, segments left uncovered by cause. `rahi ledger reindex` prints
  it, exits 0 only when every segment ended covered and no collision was
  recorded, and otherwise exits on the most severe error it collected
  (`Error::exit_code`, spec 030 B-1). A report that reaches the operator
  saying "complete" while a body was unreadable is the one outcome this
  behavior exists to make impossible.

  `serve` never runs reindex: it needs the archive, and B-10 makes the cell
  refuse to start rather than run an archive-dependent repair on a boot path
  (spec 014 D-3). Reindex opens the ledger through B-15's repair open, so it
  is not blocked by the gate it exists to clear.
- **B-9 (the cost, declared and priced).** This buys lifetime uniqueness with
  one narrow resident row per decision, forever, which is the growth spec 014
  exists to keep out of the replicated store. The trade is deliberate and the
  arithmetic belongs in the spec rather than in a surprise.

  *Per row.* An id, two hex hashes, and a nullable third. Hashes are hex text
  rather than 32-byte blobs (B-1): a blob would save 32 bytes per hash but
  would make this the only table in the crate whose hash column does not
  round-trip through `Hash::parse`, and the saving does not change the order
  of magnitude. `DecisionId` is a caller-supplied string, so the id's length
  is the consumer's choice; the figures below take 36 bytes, the shape a UUID
  or a prefixed ULID has, and a longer id costs proportionally more. Three
  B-trees carry each row, not one: the table (about 240 bytes of payload plus
  per-row header), the `TEXT PRIMARY KEY` index, which stores the id a second
  time (about 50 bytes), and the `segment_hash` index (about 75 bytes). With
  B-tree page slack the total is about **400 bytes per decision**, roughly a
  third of which is index rather than data. The `kernel_decision_coverage`
  table is one row per segment, about 100 bytes, which at spec 014's default
  `segment_size` of 1,000 is 0.1 bytes per decision and rounds away.

  *Per cluster, and everywhere the store is copied.* The figures below are
  estimates derived from the per-row arithmetic above, not measurements of an
  implementation that does not exist yet. AC-9 is what turns them into a
  measurement, and is written so that the spec can only be wrong about this
  cost in a way the suite catches.

  | decisions | identity state, one replica (estimated) | at spec 032's N=3 (estimated) |
  |---|---|---|
  | 100,000 | about 40 MB | about 120 MB |
  | 1,000,000 | about 400 MB | about 1.2 GB |
  | 10,000,000 | about 4 GB | about 12 GB |
  | 100,000,000 | about 40 GB | about 120 GB |

  hiqlite replicates the whole database, so the per-replica column is paid
  on every node, and the state is additionally carried in every store
  snapshot, in every `rahi backup` artifact (spec 030 B-5), in every restore,
  and over the network by any node joining the cluster before it can serve.
  Hex text compresses well, so the backup artifact grows by materially less
  than the table does, but the disk, the snapshot and the join transfer grow
  by the full figure.

  *Expected growth, and the regime these estimates were sized against.* The
  rate is one row per appended decision and nothing ever removes one, and
  **every** append to the chain takes a row, not only the ones a consuming
  application initiates. A cell's lifetime row count is the sum of its kernel
  denials (spec 015 B-5, and spec 035, which makes a denial survive a
  shutdown rather than be dropped), its manifest transitions (spec 036 B-2),
  its deployment epochs (spec 041), its genesis record, and the application's
  own governed acts. A sizing that counts only the application's decisions
  undercounts, and on a cell under attack or misconfiguration the denial
  stream is the term that dominates: denials are driven by traffic the
  operator does not control, so the row count is not bounded by the
  application's own act rate. A cell appending one decision per second
  reaches about 31.5 million rows and about 12.6 GB per replica per year on
  the estimates above. A cell whose chain records governed acts rather than a
  row per request lands in the 10^5 to 10^7 range over its life, and that is
  the range these estimates were aimed at.

  *No ceiling is declared, and D-2 says why.* A supported limit needs a
  measurement and a defined boundary behavior, and this spec has neither yet.
  AC-9 supplies the measurement. What a cell does as it approaches or passes
  whatever figure that measurement supports (refuse, warn, evict, compact,
  or nothing) is undefined here and is not decided by this spec. So 10^7 is
  where the arithmetic was aimed and never a tested limit: nothing in this
  spec makes 10^7 + 1 behave differently from 10^7, and no acceptance
  criterion asserts a ceiling. A consumer sizing a cell reads the table as
  arithmetic to check against its own total append rate, including denials,
  not as a capacity the chassis has verified.

  *Lookup and coverage cost.* The append path gains one row insert and two
  index insertions inside the transaction it already runs: no extra Raft
  operation, no extra leader round trip, and no read. Classification reads
  one row by primary key, and only on the failure path it already takes.
  `lookup` is one primary-key read. Coverage is the reason
  `kernel_decision_coverage` exists: without it, proving coverage would mean
  a `GROUP BY segment_hash` over every row in the identity table at every
  boot, which at 10^7 rows is a multi-second scan on the boot path; with it,
  coverage is one bounded scan of the hot window plus one row per segment,
  and it is read at `open` and on explicit re-check only, never per append
  (B-7).

  *Rejected alternatives.* A constraint over a bounded window, which cannot
  refuse an id whose record has been archived; consulting the archive inside
  the insert, which is not atomic and reintroduces the reproduced defect; a
  monotonic-id watermark, which bounds the state but cannot return the
  original record hash or compare content, two of the four things a retry
  needs; dropping `record_hash` and recomputing it from the archived body,
  which halves the row but makes answering a retry require the archive and so
  destroys B-6's promise that `Sealed` is answerable from resident state; and
  a probabilistic filter over spent ids, which cannot return a hash and whose
  false positives would refuse ids that were never used. `rahi ledger verify`
  reports the row count so the growth is visible to the operator who is
  paying for it. Whether that growth is compatible with spec 014's stated
  reason for existing was an owner's question and is now answered: D-2
  accepts permanent resident identity and collision evidence while the
  decision bodies themselves stay archived, and spec 014 carries the narrow
  clarification that records the carve-out.
- **B-10 (a chain this spec cannot vouch for does not append, and says so at
  the boot).** `Ledger::open` computes coverage after its backfill.
  Incomplete coverage is `Error::Stale` (exit 2) naming the uncovered segment
  count and the command `rahi ledger reindex`, never `Error::Integrity`: an
  unreindexed chain is a missing upgrade step, not tampering, the same
  distinction spec 036 B-4 draws for an unadopted manifest.

  The refusal is scoped to the paths that can append, and the read-only
  paths keep working, because an operator diagnosing this needs them most:
  - `serve` refuses to start (exit 2, the reindex command in its output).
  - Every verb that appends refuses for the same reason and by the same
    code, because each of them opens the ledger first. Today that is `serve`
    alone; spec 036 B-3's `migrate --adopt-manifest` and spec 041's deploy
    step are the boot-time appends that join it when they land, which fixes
    the deploy order stated in B-13: reindex runs before the adopt step, not
    after it.
  - `preflight` reports coverage as a named check and fails on it (exit 1),
    and mutates nothing (spec 030 B-3).
  - `ledger verify`, `ledger export` and `ledger reindex` open through B-15
    and work on an uncovered chain, each printing the uncovered count so no
    reader mistakes the output for a proof about a chain that has none.
  - The genesis append of spec 013 B-4 is never blocked: it runs only when
    nothing is resident and nothing is sealed, and such a chain has no
    uncovered segment by construction.

  The enforcement point is the boot rather than the append because a denial
  whose append fails is counted as a lost denial (spec 035 B-3,
  `Cause::Failed`) and the cell keeps serving: an append-only gate would turn
  a visible refusal into a cell that serves while its audit proof silently
  stops recording, which constitution XI calls worse than a cell that is
  down.

  The cost of this refusal has a floor, and D-3 accepts it deliberately: a
  chain whose archive has permanently lost a body can never be covered, so
  it never serves again under this spec. Reindex keeps reporting that segment
  uncovered by cause `NotFound`, which is honest and is also unrecoverable
  here. This spec ships no `serve --allow-uncovered` and no other override:
  normal service refuses incomplete historical coverage, because starting a
  cell whose new audit entries cannot be proven unique is not a substitute
  for recovering the evidence that is missing. What stays available on such a
  chain is diagnosis, export and repair: `ledger verify`, `ledger export` and
  `ledger reindex` all open through B-15, all work, and all print the
  uncovered count. Recovering a chain whose legacy archive evidence is
  permanently gone is a separate recovery decision the owner has reserved
  (section 8), not a flag this spec adds.
- **B-11 (the append backstop).** Coverage can still degrade under a running
  cell, because a replica on a binary that does not stamp can append an
  unstamped record after this node booted. So `append` keeps a backstop
  driven by the cached verdict of B-7 plus this node's own observations:
  when the verdict is incomplete, an id with no identity row is
  `Error::Conflict` naming the uncovered segments and the reindex command,
  because the chain cannot prove that id is free; an id whose row's digest
  matches is still the verified retry of B-4 and returns the stored hash;
  and an id whose row's digest differs is still `Error::Conflict`.

  The cached verdict moves to incomplete without a leader read when this node
  observes the evidence itself: a seal that had to create an identity row
  rather than update one (B-5), or a resident record met without a row. It
  moves back to complete only through `recheck_coverage`, which the reindex
  verb runs and `serve` does not, so a degraded cell never talks itself back
  into confidence. Refusing the unknown and admitting the verified is what
  keeps a recovery working through an incident that a full refusal would
  strand. The backstop is a second line, not the first: on a cluster upgraded
  the way B-13 requires it is never reached. It is reached only on a handle
  that opened successfully and then observed degradation, which is the
  scenario FR-010 tests it through. A repair handle is not that path: it
  refuses every append unconditionally (B-15), so the backstop's admitting
  branch does not exist on one, and no test may establish this behavior
  there.
- **B-12 (an id already spent twice is reported, never resolved).** Reindex
  and backfill can meet an id that history already spent more than once,
  which is the defect on a chain written before this spec. The two cases are
  both recorded and neither is decided. When a body or a resident record
  names an id that already has an identity row, B-5's two statements
  compare for it: an equal `record_hash` is the same record met twice and
  writes no collision row, though the upsert still stamps that row if it was
  unstamped; anything else is a collision, and every copy beyond the first is
  written to `kernel_decision_collisions` under the segment it was found
  in. No archived body is read
  for anything but comparison, no archived byte is written, and no identity
  row is overwritten, so immutable history is preserved exactly as spec 014
  B-5 requires. The identity row that happens to stand is the one the walk
  reached first and is not a winner: `lookup` of a colliding id answers
  `Ambiguous` carrying every copy and never `Resident`, `Sealed` or
  `Absent`; `append` of a colliding id is `Error::Conflict` naming every
  copy, because no retry can be verified against a history that spent the id
  twice; `identity_totals()` counts the collisions and `rahi ledger verify`
  prints them and exits 1 (`Error::Conflict`, spec 030 B-1's mapping); and
  `reindex` exits non-zero when it recorded one, so no operator is told the
  repair succeeded on a chain that contradicts itself (B-8).

  Coverage and ambiguity are two different questions and this spec keeps them
  apart. A collision does not make a segment uncovered, and B-7's accounting
  is what makes that true rather than a wish: coverage counts records, every
  copy beyond the first is a collision row carrying its segment's hash, and
  the counter recomputed by B-5's last statement counts identity and
  collision rows together, so a segment holding a twice-spent id reaches its
  header's `count` exactly. So an ambiguous chain reaches complete coverage,
  `serve` starts on it (D-4), and the containment is per id: every colliding
  id refuses its own appends and answers `Ambiguous`, while the rest of the
  chain works.

  Indexing a duplicate is evidence, not repair, and D-4 binds the vocabulary
  as well as the mechanism. Writing a collision row records that history
  spent an id twice; it does not repair, resolve, correct, deduplicate, or
  reconcile anything, and no verb, report field, log line, or crate
  documentation in this spec may say that it does. Nothing here selects a
  winner: the identity row that stands is whichever the walk reached first,
  it is never reported as the decision, `lookup` refuses to answer with it,
  and no code path prefers one copy of a colliding id over another. Nothing
  here rewrites history either: no archived byte is written, no identity row
  is redirected, and no row of either table is ever deleted. The duplicate
  survives every reindex, every restart, and every later binary, because it
  is what the chain actually contains. AC-6 asserts both halves. `verify_chain` at either depth still passes: a
  duplicated id is not a broken link, and this spec does not change what spec
  013 and 014 mean by an intact chain. Resolving a collision is an owner's
  act on the consuming application's own terms and is out of scope here.
- **B-13 (the upgrade is controlled, what enforces it, and what that costs).**
  A cluster is upgraded to a binary that stamps by stopping every replica
  before starting any replica on the new binary, then running `rahi ledger
  reindex` against the archive while nothing appends, then starting the
  cluster.

  *What enforces the cutover, honestly.* Nothing in the store can fence a
  binary that is already published, and this spec does not pretend otherwise.
  An old binary checks what it was built to check: spec 030 B-2 refuses a
  store whose `schema_version` is *behind* the binary's migrations and says
  nothing about a store that is ahead, and the identity tables are chassis
  baseline DDL (B-1) that an old binary neither creates nor reads. So the
  one-time cutover from a pre-042 binary is **operationally guaranteed, not
  enforced**: the operator stops every writer, and the deployment mechanism
  is what makes that true (spec 032's migration Job and rollout, or a
  compose stack brought fully down). A claim of mixed-version safety would be
  a claim about a binary that cannot be changed, so none is offered.

  Three things make that operational guarantee less fragile than it sounds.
  First, reindex's own correctness does not depend on quiescence: its writes
  are insert-or-ignore in per-segment transactions, so a concurrent appender
  cannot corrupt it. The stop is needed so that coverage *converges*, not so
  that the repair is safe. Second, the new binary detects an old writer
  rather than trusting the procedure: a seal that has to create an identity
  row instead of updating one (B-5) and a resident record with no row are
  both counted, both move the cached verdict to incomplete (B-11), both are
  printed by `ledger verify` and `preflight`, and each is logged at `warn`
  naming the id. An old replica that survives the stop therefore shows up as
  a falling coverage number rather than as a silent duplicate. Third, a chain
  the new binary cannot vouch for *at open* does not serve (B-10), and an id
  it cannot prove free is not appended once this node's verdict has moved
  (B-11).

  *What that detection does not establish.* It is after the fact and
  eventual, never preventive, and this spec states the limit rather than
  rounding it up to a guarantee. B-11's verdict is a cache that only this
  node's own observations move, and both observations are late ones: a seal
  that had to create a row, and a resident record met without a row. Neither
  is synchronous with an old replica's append. So in the window between an
  old binary's unstamped append and this node's next observation of it, the
  cached verdict still says complete, an append of that same id finds no
  identity row, and the insert succeeds: a second record under one id, which
  is the defect this spec exists to close. A cached `complete` therefore
  means "this node has seen no evidence of incompleteness", never "the chain
  is proven complete now". The stronger reading holds only where coverage is
  computed through the leader: at `open`, at `recheck_coverage`, and in
  `ledger verify` and `preflight` (B-7).

  What the detection does buy is that such a duplicate is discovered rather
  than silent: it becomes a B-12 collision that `reindex` records, that
  `lookup` answers `Ambiguous` for, that `append` refuses from then on, and
  that `ledger verify` prints and exits non-zero on. That is a strictly
  smaller claim than "a refusal rather than a wrong answer", and it is the
  one the mechanism supports. A mixed-version cluster is out of scope
  (section 6) and no guarantee is offered across one. The ambiguity such a
  violation writes is neither bounded nor repairable, and this spec claims
  neither word: its size is however many ids the old writer duplicates before
  it is stopped, which nothing in the store limits, and no reindex, no verb,
  and no later binary removes a duplicate that is already history. What the
  violation costs is permanent per-id containment (B-12) on every id it
  touched. Detection is worth having because the alternative is the same
  damage unseen, not because it undoes any of it.

  *The DDL mechanism, chosen and priced (D-6).* The identity tables ship as
  chassis baseline DDL created by `Ledger::open` (B-1), not as a migration
  declared non-additive. The alternative was rejected on mechanism rather
  than taste: `schema_version` carries one numbered list and spec 030 B-4
  fills it from `Cell::migrations()`, which is the application's, so putting
  chassis ledger DDL there would make every app version a table B-1 says no
  app versions; and the corpus establishes no chassis-owned numbered
  migration lane to put it in instead. Creating one is a change to spec 011's
  and spec 036's territory, which this spec may not make.

  *What that choice protects against, stated exactly.* Baseline DDL writes no
  `schema_version` row, so **no store version check fences this spec in
  either direction**. Spec 030 B-2 refuses a store *behind* the binary and
  says nothing about one ahead; spec 036 B-8 refuses a store ahead across a
  non-additive migration, but the identity tables are not a migration, so 036
  B-8 never sees them. The protection that exists is entirely inside a binary
  that already carries this spec: B-10's gate at open, B-11's backstop on
  append, and this behavior's detection. A binary without this spec has none
  of it and can be given none.

  Two consequences, stated rather than left for a reader to infer comfort
  from. Implementing 036 fences nothing here: 036 B-8's check runs in the
  *new* binary, so it cannot stop a pre-036 binary, which has no such check
  at all, and it cannot stop a replica already running on an old image, which
  re-evaluates nothing after it has booted. D-5 orders 036 before 042 for
  reconciliation reasons (the two recoverable startup refusals reading as one
  boot path, in the order D-8 states, and building reindex against 036 B-5's
  final segment header shape), never for a fencing claim. And if the owner
  later
  wants a real version fence across this spec, it is a separate governed
  change that must first establish a chassis-owned migration lane; section 6
  puts it out of scope here.

  *What it costs.* Downtime is one full cluster stop plus one reindex: one
  archive fetch and one full-depth verification per uncovered segment, so it
  scales with archived history divided by `segment_size` and is bounded by
  archive latency rather than by the store. A chain with no sealed segments
  needs no reindex and its downtime is the restart alone. Rolling back to a
  binary that does not stamp is a one-way door in the other direction: the
  old binary appends unstamped records, coverage breaks again, and returning
  to the new binary requires another stop and another reindex.
- **B-14 (what `append_once` knows, and what it cannot).** `Ledger::
  append_once(decision) -> Landing` with `Landing { hash, appended_now:
  bool, sealed_in: Option<Hash> }`. The three fields answer different
  questions and only the first is a total guarantee.
  - `hash` is **durable presence**: after any successful return the decision
    is in the chain exactly once and `hash` names it. This holds across lost
    acknowledgements, retries, process restarts, and replicas, and it is the
    whole of what this spec guarantees to a caller.
  - `appended_now` is **knowledge about this invocation**, not about the
    decision. `true` MUST be returned only when this invocation's own
    transaction was acknowledged as committed to this invocation. When the
    commit outcome is ambiguous, which is every timeout, dropped connection,
    leader change, or shutdown between the send and the acknowledgement, the
    invocation MUST NOT return `true`: it returns an error, or, if it
    re-reads and finds the decision present, it returns `appended_now =
    false`. So the field is sound and deliberately incomplete: `false` means
    only that the decision was already present when this invocation looked,
    and an earlier invocation *by the same caller* whose acknowledgement was
    lost is one of the ways that happens. `Landing` carries no author, no
    attempt count and no "probably yours" hint, because the evidence to
    populate one does not exist: a lost acknowledgement destroys the
    knowledge of who appended permanently, and no interface can return what
    was never recorded. After an error return the caller knows nothing at
    all: the transaction may or may not have committed, and the only way to
    find out is to ask again, whereupon the answer is presence and never
    authorship.
  - `sealed_in` names the segment when the decision is already archived.
  This is exactly-once **append**, not exactly-once **delivery**. A caller
  that fires a side effect on `appended_now == true` will skip that side
  effect after a lost acknowledgement, because its retry sees `false`.
  `appended_now` is therefore a diagnostic and MUST NOT be a delivery
  trigger; a caller that needs a side effect to happen exactly once records
  its intent in its own transaction and drives the effect from that durable
  row, which is the pattern the consumer contract already documents. This
  spec claims nothing about what happens downstream of the chain.
- **B-15 (the repair open).** `Ledger::open_for_repair` opens a ledger
  without B-10's coverage gate and with appending disabled: `append` and
  `append_once` on such a handle are `Error::Conflict` naming the gate,
  whatever coverage says. It exists because the repair cannot be gated on the
  state it repairs, and it is narrow so that it cannot become a way to serve
  an unproven chain: only `ledger reindex`, `ledger verify` and `ledger
  export` construct one, `serve` has no flag that reaches it, and the type
  makes the refusal to append a property of the handle rather than a check
  someone can forget. Backfill (FR-008) still runs on it, and every read it
  offers reports coverage alongside its answer.

## 4. Functional requirements

- **FR-001.** The reproduced case closes. Append a decision, discard the
  result as a lost acknowledgement, seal it into `FsArchive`, reopen the
  ledger against the same store, and retry the identical decision:
  `append` returns the original record hash, `append_once` reports
  `appended_now = false` and the segment it was sealed into, the chain holds
  one copy of the id, and `verify_chain(Depth::Full)` passes. This is the
  consumer's `pinned_archived_retry_duplicates_after_reopen` with its
  assertion inverted.
- **FR-002.** The concurrent case closes. A retry paused at the seam after
  a completed lookup, while another task appends and seals the same
  decision, resumes and reports the original hash; the chain holds one copy.
  The pause is injected at a test seam, not waited out on a clock. This is
  the consumer's `pinned_verified_lookup_does_not_fence_concurrent_append_
  and_seal` with its assertion inverted.
- **FR-003.** A decision whose id is spent under different content is
  `Error::Conflict` naming the stored hash, whether that record is resident
  or sealed, and no record is written.
- **FR-004.** With a corrupt archived body, `lookup` of a stamped id still
  answers `Sealed` from resident state, `recover` answers
  `Error::Integrity` naming the segment, a removed body answers
  `Error::NotFound`, and an unreadable one answers `Error::Io`. No input
  makes any of them answer `Absent`. This is the consumer's
  `pinned_archive_failure_is_not_proven_absence` with its resident-only
  absence assertion inverted.
- **FR-005.** A chain written under specs 013 and 014 with two sealed
  segments and no identity rows reports both segments uncovered; `lookup` of
  an archived id answers `Unproven`; `reindex` over a healthy archive makes
  coverage complete; `lookup` then answers `Sealed` for that id and `Absent`
  for an id never used. Interrupting `reindex` between segments and running
  it again converges to the same coverage.
- **FR-006.** `recover` fetches exactly one segment body, asserted by an
  `Archive` that counts its gets.
- **FR-007.** Nothing hashed moves. Spec 013's `testdata/chains/` fixtures
  verify unchanged, and an export of a chain appended under this spec is
  byte-identical to an export of the same decisions appended under spec 013
  with the same signing key, so `attest-ledger verify` accepts it (skipped
  with a message when that binary is absent).
- **FR-008.** A store restored from a snapshot taken before this spec opens
  clean when nothing was sealed: `open` creates the tables and backfills an
  identity row for every resident record before the first append, the
  backfill is bounded by the hot window, is idempotent across reopens, and
  inserts nothing on conflict so that a concurrent append on another replica
  and the backfill converge.
- **FR-009 (the boot gate, B-10).** The FR-005 fixture makes `Ledger::open`
  return `Error::Stale` naming the uncovered segment count and the reindex
  command; the same fixture drives `rahi serve` to exit 2 with that command
  in its output and `rahi preflight` to exit 1 with coverage named as the
  failing check, while `rahi ledger verify` and `rahi ledger export` both
  succeed on it and print the uncovered count. After `reindex`, all of them
  start or pass. A chain with no sealed segments and no identity rows
  backfills and opens without an archive.
- **FR-010 (the append backstop, B-11).** The backstop is exercised on a
  normal appending handle, because that is the only handle that can reach
  it: a repair handle refuses every append unconditionally (B-15, FR-019),
  so the admitting branch does not exist there and no successful retry can
  be observed through one. The supported scenario is the degradation B-11
  exists for. Open a covered chain normally, so `open`'s gate passes and the
  cached verdict is complete; write an unstamped record behind this binary's
  back as FR-020 does; then drive one of the two observations that move the
  verdict to incomplete (a seal that has to create an identity row, or a
  resident record met without a row), asserting that no leader read was
  issued to move it. On that same running handle: an append of an id with no
  identity row is `Error::Conflict` naming the evidence that moved the
  verdict and the reindex command, and writes no record; an append of an id
  whose row's digest matches returns the stored hash; an append of an id
  whose row's digest differs is `Error::Conflict`. Only `recheck_coverage`
  moves the verdict back, and `serve` never calls it. The same three
  outcomes are asserted on a chain whose verdict went incomplete from an
  uncovered segment, where the refusal names the uncovered segments
  instead.
- **FR-011 (transaction-level enforcement, B-3 and B-5).** A test asserts
  that the append transaction carries both statements and that neither lands
  alone: an injected failure of the identity insert leaves no
  `kernel_decisions` row, and an injected failure of the record insert
  leaves no identity row. A test asserts the seal transaction accounts for
  exactly `count` records, including for records that had no row, writes the
  recomputed `kernel_decision_coverage` row in the same transaction, and that
  a `stamped` below the header's `count` is `Error::Integrity` naming the
  segment. A test asserts the seal never redirects: with an identity row
  already naming a *different* record under the same id, the seal leaves that
  row's `segment_hash` and `record_hash` untouched, writes the archived copy
  to `kernel_decision_collisions` under this segment's hash, and the segment
  still reaches its header's `count`; `lookup` of that id then answers
  `Ambiguous`, and `recover` of the copy the identity row names still fetches
  the segment that actually contains it. A test asserts the unstamped-row
  case of B-8: a record backfilled while resident and then archived leaves a
  stamped row, not a skipped one. A test runs a backfill and an
  append concurrently and asserts one identity row per id and no error from
  either.
- **FR-012 (reindex meets a reused id, B-12).** A fixture archive holding
  two segments that each contain a record with the same id reindexes without
  error, writes one identity row and one collision row, leaves both archived
  bodies byte-identical, reports one collision, and exits non-zero.
  `lookup` of that id answers `Ambiguous` carrying both copies; `append` of
  it is `Error::Conflict` naming both; `append` of every other id on the
  same chain still succeeds; `verify_chain` passes at both depths; `rahi
  ledger verify` prints one collision and exits 1; and `serve` starts,
  because ambiguity is not incomplete coverage (B-12). The same fixture with
  identical content under one id (same `identity_digest`, different
  `record_hash`) produces the same outcome, a body that repeats an id within
  itself produces the same outcome, and a genuine idempotent repeat (same
  digest and same record hash, reached twice by an interrupted reindex)
  produces no collision row. Coverage over that fixture is **complete**, and
  the test asserts why: `kernel_decision_coverage` holds, for each segment, a
  `stamped` equal to its header's `count`, counting the collision row as the
  copy it is. A chain can be fully accounted for and ambiguous at the same
  time, and that is precisely what lets `serve` start on it while every
  colliding id refuses its own appends.
- **FR-013 (`append_once` under a lost acknowledgement, B-14).** A first
  `append_once` whose return value is discarded, followed by a second
  `append_once` of the identical decision, yields the same `hash`,
  `appended_now = false` on the second, and one copy in the chain. The test
  asserts durable presence and asserts that the crate documents
  `appended_now` as knowledge about the invocation; it asserts nothing about
  authorship, which is not recoverable.
- **FR-014 (the published-0.1.0 proof is reproducible).** A committed
  fixture under `crates/rahi-ledger/testdata/chains/v0.1.0-sealed/` holds a
  chain written by the published 0.1.0 crates: its signing key, its genesis
  parent, its resident rows as a store fixture, its archived segment bodies,
  and `version.txt` recording the exact `rahi-ledger` version resolved when
  it was written. A sibling `write.sh` in the same directory rebuilds it in
  a temporary workspace that depends on `rahi-ledger = "=0.1.0"` from
  crates.io, in the spirit of spec 013 D-7's `RAHI_LEDGER_FIXTURES=write`,
  so the fixture is auditable beside the chains it joins. The tests that
  consume it live in `crates/rahi-ledger/tests/identity.rs` and
  `crates/rahi-cli/tests/cli.rs`, both of which the Verification block runs,
  so AC-3 is exercised by the declared commands and not by an operator's
  word. They never skip. An absent fixture directory is a **failure** naming the
  directory and `write.sh`, because the fixture is committed and its absence
  is a broken checkout rather than a missing optional tool; a skip there
  would let AC-3, the whole migration proof, pass on a tree that proves
  nothing. crates.io being unreachable is likewise no reason to skip: the
  fixture is committed and the script is only how it was made. The one skip
  this spec permits anywhere is FR-007's, for an external binary the
  repository does not vendor.
- **FR-015 (reindex over a damaged archive, B-8).** Over a three-segment
  fixture in which one body is removed, one is corrupted, and one is
  readable and valid, `reindex` covers the valid segment, leaves the other
  two uncovered with causes `NotFound` and `Integrity`, writes no identity
  row sourced from either damaged body, returns a report naming each
  segment and its cause, and exits non-zero. `coverage()` afterwards still
  reports two uncovered segments, `open` still refuses, and no output of any
  verb describes the chain as complete. A body whose record count disagrees
  with its header's `count`, and a body whose recomputed `segment_hash`
  differs from its header's, are each `Integrity` for that segment alone and
  leave the other segments' repair unaffected.
- **FR-016 (interruption and restart, B-8).** A reindex killed between
  segments, and a reindex killed inside a segment's transaction, both leave
  the chain in a state a second run converges from: no segment is left
  half-written (per-segment transaction), the counter never exceeds the rows
  it counts, and the second run reaches the same coverage, the same identity
  rows and the same collision rows as an uninterrupted run over the same
  fixture, asserted by comparing both tables. Running `reindex` twice with
  no interruption writes nothing the second time and fetches no body for an
  already covered segment.
- **FR-017 (concurrent append, seal and reindex, B-8 and B-11).** Against
  one chain with an uncovered segment, an appender, a sealer and a reindexer
  run concurrently at a test seam: every append either succeeds or is the
  backstop's `Error::Conflict` and never writes a duplicate id, the seal
  succeeds and stamps its rows, the reindex converges, the chain ends with
  exactly one identity row per id, `verify_chain` passes at both depths, and
  the counters equal the row counts they claim. Two reindexers over the same
  uncovered segment converge to the same rows and neither errors.
- **FR-018 (coverage adds no per-append leader read, B-7).** The quantity
  under test is the *coverage-related* leader read, not every leader read.
  `append` already reads the head consistently (spec 013 B-3) and this spec
  neither adds to nor removes from that, so a test asserting that total
  leader reads do not grow with N would assert something false about the
  pre-existing append path and would fail for a reason this spec did not
  cause. A test therefore counts, across N appends on a covered chain, only
  the leader reads attributable to coverage (the reads `coverage()` issues
  against `kernel_decision_coverage`, `kernel_decision_identity`,
  `kernel_decision_collisions` and `kernel_segments`) and asserts that count
  is zero for every N: `append` consults the cached verdict of B-7 and
  nothing else, while the head read it already performed is unchanged in
  count and in kind, which the same test asserts by comparing against a
  baseline measured on the same fixture without this spec's tables in play.
  A second test asserts every `kernel_decision_coverage` value equals the
  number of identity rows plus collision rows carrying that segment hash,
  after a seal, after a reindex, after an interrupted reindex, and over a
  segment holding a twice-spent id.
- **FR-019 (the repair open, B-15).** `append` and `append_once` on a handle
  from `open_for_repair` are `Error::Conflict` naming the gate, on a covered
  chain as well as an uncovered one, and no argument or environment variable
  reaches `serve` through it.
- **FR-020 (the cutover is detected, B-13).** After an unstamped record is
  written to a covered chain behind this binary's back, simulating a replica
  on an old image, `coverage()` reports one unstamped resident record,
  `ledger verify` prints it, `preflight` fails on it, and the next seal that
  archives that record creates its identity row, counts the creation, and
  logs at `warn` naming the id. The cached verdict moves to incomplete on
  that observation without a leader read.
- **FR-021 (`appended_now` under an ambiguous commit, B-14).** With the
  commit acknowledgement dropped after the transaction committed, the
  invocation does not return `appended_now = true`: it returns an error, or
  a `false` reached by re-reading. With the transaction failing before
  commit and the acknowledgement also dropped, the retry appends once and
  the chain holds one copy. No path returns `true` for an invocation whose
  commit this process did not observe.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-ledger --locked` passes, including the
  existing append, verify, and seal tests unmodified in their assertions.
- **AC-2.** `cargo test -p rahi-cli --locked` passes. `rahi ledger reindex`
  over FR-005's fixture exits 0 and reports complete coverage, and `rahi
  ledger verify` prints the uncovered segment count, the unstamped resident
  count, the identity row count, and the collision count at both depths.
  `rahi --help` lists `ledger reindex <archive>` among the verbs of spec 030
  B-1, which D-1 amended for it, and its one-line description names it as
  mutating so no operator mistakes it for the read-only `ledger verify`.
- **AC-3.** The committed `v0.1.0-sealed` fixture of FR-014, opened under
  this spec, reproduces the whole migration in one test run: `open` returns
  `Error::Stale` naming the reindex command; `verify_chain` passes at both
  depths before and after; `rahi ledger verify` reports the sealed segments
  uncovered; `rahi ledger reindex` exits 0; `open` then succeeds; `lookup`
  of an archived id answers `Sealed`; and every archived body is
  byte-identical to the committed fixture afterwards. The run is the proof;
  no step is an operator check taken on faith.
- **AC-4.** The boot gate, the verb matrix and the backstop hold: FR-009,
  FR-010 and FR-019 pass, `rahi serve` against an uncovered chain exits 2
  with the reindex command in its output, and `ledger verify` and `ledger
  export` succeed against the same chain while naming its uncovered count.
  The refusal has no override (D-3): a test asserts that no argument, flag,
  or environment variable starts `serve` on a chain with incomplete coverage,
  that `serve --help` offers none, and that `open_for_repair` is unreachable
  from `serve`'s code path.
- **AC-5.** The guarantee survives concurrency: FR-002, FR-011 and FR-017
  pass, and no test in this spec's suite establishes its result with a
  process-local lock or a pre-read.
- **AC-6.** Ambiguity is reported and never resolved: FR-012 passes, and the
  archived bodies of its fixture are byte-identical before and after
  `reindex`, asserted by digest. FR-012's coverage assertion is part of this
  criterion: the ambiguous chain is fully accounted for, which is what lets
  `serve` start on it (D-4), and no seal or reindex over it redirects an
  identity row to a record or a segment other than the one it names (FR-011).
  The vocabulary is part of the criterion too: no verb's output, no
  `ReindexReport` field, no log line, and no crate documentation describes a
  recorded collision as repaired, resolved, corrected, deduplicated, or
  reconciled, and no code path selects among the copies of a colliding id. A
  test asserts the `reindex` and `ledger verify` output for FR-012's fixture
  against that vocabulary and asserts that `lookup` of the colliding id never
  returns a single copy.
- **AC-7.** `append_once`'s contract is documented as B-14 states it, FR-013
  and FR-021 pass, and neither the crate documentation nor the consumer
  contract claims exactly-once delivery or any form of authorship.
- **AC-8.** Damaged history fails visibly: FR-015 and FR-016 pass, and no
  command in this spec prints or returns a complete-coverage result for a
  chain with an unreadable, missing, corrupt or self-contradictory segment
  body. `rahi ledger reindex` exits non-zero in every such case and in every
  case where it recorded a collision.
- **AC-9.** The cutover is detectable and priced: FR-020 passes, and B-9's
  per-decision figure is checked against the implementation by a measurement
  whose fixture, isolation, and tolerance are all fixed here rather than
  chosen once results are in. D-7 records the tolerance and derives it.

  *The fixture.* A single-node store (spec 032's N=1, so the figure is the
  per-replica one and B-9's cluster column is that figure times N), freshly
  migrated, on a temporary directory. Append **100,000** decisions, the first
  row of B-9's table, each with a **distinct** id of exactly **36 ASCII
  bytes**, the UUID shape B-9 prices. Ids are generated deterministically
  from a fixed seed and appended in an order uncorrelated with their sort
  order, which is the page-fill-pessimistic one of the two shapes B-9 names
  (a prefixed ULID appends in key order and packs better; a UUID does not).
  Distinct ids keep `kernel_decision_collisions` empty, so the figure is the
  clean-path cost. Seal so that exactly **10,000** records stay resident, the
  default `hot_window` of spec 014 B-1, and the other **90,000** are archived
  across **90** sealed segments at 014's default `segment_size` of 1,000;
  `kernel_decision_coverage` therefore holds 90 rows. The 90 percent sealed
  share is the point of the measurement: identity rows outlive the bodies,
  so the cost being priced is the one a sealed chain pays.

  *What is measured, and the baseline that is subtracted.* Exactly the
  storage this spec adds: `kernel_decision_identity` with its `TEXT PRIMARY
  KEY` index and `kernel_decision_identity_segment`,
  `kernel_decision_collisions` with its primary-key index and
  `kernel_decision_collisions_segment`, and `kernel_decision_coverage` with
  its primary-key index. Nothing else: `kernel_decisions`, `kernel_segments`
  and every table another spec owns are outside the figure. The isolation is
  a drop-and-difference on a copy of the fixture database, not a file-size
  comparison against an empty store, because a store baseline would also
  subtract the ledger's own growth and an empty-store baseline would
  subtract none of it:

  1. Fully checkpoint the write-ahead log (`PRAGMA wal_checkpoint(TRUNCATE)`)
     so every page lives in the main database file, and assert
     `PRAGMA auto_vacuum` is `0` so a later drop frees pages to the freelist
     rather than reclaiming them mid-measurement.
  2. Record `used_before = (page_count - freelist_count) * page_size`.
  3. `DROP TABLE` the three tables above, which drops their five indexes with
     them, then checkpoint again and record `used_after` the same way.
  4. The identity cost is `used_before - used_after`, and the measured
     per-decision figure is that difference divided by 100,000.

  The database is **never** `VACUUM`ed at any point in the procedure. VACUUM
  repacks B-tree pages to near-full and would report less than a live cell
  pays between two nightly backups (D-21), while B-9's estimate is explicitly
  inclusive of page slack; the
  page-count difference preserves the slack that is being priced.

  *The tolerance.* The measured per-decision figure must not exceed B-9's
  400 bytes by more than a factor of **2.0**, that is, it must be at most 800
  bytes per decision. D-7 derives that factor from the arithmetic and from
  SQLite's B-tree split invariant, records it before any implementation
  exists to measure, and states what it does and does not certify. The
  tolerance may be tightened by a later change that cites a measurement; it
  may not be widened, and it may not be revisited because a measurement came
  in above it. A measurement above 800 bytes per decision is a failure of
  this criterion, and the answer is either an implementation that costs less
  or an owner decision that re-prices B-9, never a larger factor chosen to
  accommodate the result.

  *What the measurement establishes.* The test prints the measured figure so
  a later change can replace B-9's estimates with measured ones. Until such a
  change lands, every figure in B-9's table stays labelled an estimate. The
  measurement establishes a per-row figure and nothing more: no criterion in
  this section asserts a supported lifetime-decision ceiling, because D-2
  declines to declare one without both a measurement and a defined boundary
  behavior.
- **AC-10.** Coverage stays cheap, and this criterion says which cost is
  permitted rather than forbidding the design it accepts. FR-018 passes, and
  the boot path's coverage evaluation reads exactly two things: the hot
  window, bounded by spec 014 B-1's `hot_window` (default 10,000 resident
  records), and one metadata row per sealed segment, joining
  `kernel_segments` to `kernel_decision_coverage`. That per-segment read
  grows with the number of *segments*, which is archived decisions divided by
  `segment_size`, and it is explicitly allowed. What is prohibited is a scan
  or aggregate over `kernel_decision_identity` or
  `kernel_decision_collisions` whose cost grows with the number of rows those
  tables hold: no `GROUP BY segment_hash` over the identity table, no
  lifetime row count, no unindexed predicate over either table. This binds
  the boot and append paths, and nothing else: `Ledger::identity_totals()`
  does pay a lifetime aggregate, which is why B-7 keeps it out of the
  verdict and why only `ledger verify` and `preflight` call it, and AC-12's
  accounting assertions are made by the test suite over fixtures rather than
  by any shipped boot path. A test asserts the boot path issues no prohibited
  statement, and asserts the boot path's row-read count against a fixture
  whose hot window and segment count are fixed while its identity-table size
  grows, where that count must not move.
- **AC-11.** The three consumer reproductions named in section 1 are
  transcribed as FR-001, FR-002 and FR-004 with their assertions inverted,
  each test naming the reproduction it descends from in a comment, so a
  reader can follow a red diagnostic in the consumer's corpus to the green
  regression that closes it here.

- **AC-12 (the accounting is consistent, B-5, B-7 and B-12).** Across the
  fixtures this spec builds, including FR-012's twice-spent id, FR-015's
  damaged archive and FR-016's interrupted reindex, a test asserts the
  accounting invariant directly rather than inferring it from the verbs:
  every resident record and every record in every readable archived body is
  named by exactly one row across `kernel_decision_identity` and
  `kernel_decision_collisions`; no record is named by both; every identity
  row's `segment_hash`, when set, names a segment whose body contains the
  record that row's `record_hash` names; every `kernel_decision_coverage`
  value equals the identity rows plus collision rows counted for its
  segment; and a segment reports covered if and only if that value equals
  its header's `count`. A segment whose body is unreadable is excluded from
  the archived half and reported uncovered, never assumed accounted for.
  This is the criterion that makes B-7's counting rule and B-12's
  serve-while-ambiguous rule one rule rather than two that contradict. Its
  assertions are the test suite's, taken over fixtures of a known size; they
  are not statements a shipped boot path makes, and AC-10's prohibition on
  lifetime aggregates binds that path and not this criterion.
## 6. Out of scope

The hiqlite 0.14.0 stale lease release after TTL takeover, and the
unverified full-node restart with a second lease: independent limitations,
neither caused nor fixed by this spec. The application migration history,
restore compatibility, and the ledgered manifest transition (036). Bounding
the identity index below one row per decision, which B-9 prices and a later
spec may revisit if the resident cost proves material. Resolving a collision
B-12 reports: which copy of a twice-spent id is the real decision is a
question about the consuming application's semantics, not about the chain.
Any guarantee across a mixed-version cluster, which B-13 declines to offer.
A `serve --allow-uncovered` escape hatch, or any other flag, argument or
environment variable that starts normal service on incomplete historical
coverage: D-3 declines it. Recovering a chain whose legacy archive evidence
is permanently gone, which D-3 reserves as a separate recovery decision. A
chassis-owned numbered migration lane and any store version fence across
this spec, which D-6 declines to invent in spec 011's and spec 036's
territory.
A Prometheus series for coverage or for unstamped writers: `/metrics` is spec
023's territory and this spec does not extend it, so the detection of B-13
reaches an operator through `ledger verify`, `preflight` and logs. Flipping
the consumer's three `pinned_` diagnostics to positive assertions, which is
the consumer's corpus's work after a chassis release carries this behavior.
What a consumer does with an idempotent append: aicortex's erasure receipts
and their delivery are its own corpus's business, and B-14 is explicit that
this spec claims no requirement there.

## 7. Resolved decisions

D-1 to D-7 are the owner's, taken on the draft and recorded as the condition
of approval; they answer section 8's four questions and carry the corrections
that came with them. The build session records further D-n entries here for
choices this spec is still silent on (date, provenance, the decision, the
alternative rejected). The owner's approval covers D-1 to D-7 and the text
they fix; it authorizes no implementation, and this spec holds at
`implementation: pending` until a build session takes it in the order D-5
sets.

- **D-1 (2026-09-18, owner decision; resolves D-required-1, amends spec
  030).** `rahi ledger reindex <archive>` stays an explicit mutating command
  rather than becoming a `ledger verify --reindex` flag. B-8's reason is
  accepted: a repair that writes must not share a verb with a read-only
  check, because an operator reaching for a diagnostic must not be able to
  mutate the store by mistyping a flag. The cost is an amendment to a
  `complete` spec, and the owner authorized it narrowly and transparently in
  the same change: spec 030 B-1's argv list gains `ledger reindex <archive>`
  annotated `(042)`, the convention that spec's own `supervise (031)` and
  `first-boot (031)` entries already use for a verb a later spec establishes;
  spec 030 AC-2 is amended to judge `--help` against a required verb set
  derived from B-1's list and each annotated spec's `implementation` field
  rather than from the binary, so a verb B-1 attributes to a later spec joins
  the list in the change that implements that spec and a verb that ought to
  be present and is not is a failure; and spec 030 carries its own dated
  decision recording both edits. Nothing else in 030 changes, and 030's `complete`
  status and its other acceptance criteria are untouched. This spec may not
  make either edit on its own authority and did not: the amendment is the
  owner's, recorded here and in 030.
- **D-2 (2026-09-18, owner decision; resolves D-required-2, clarifies spec
  014).** The owner accepts the permanent resident cost: one narrow identity
  row per decision, plus a collision row per duplicate copy, held forever in
  the replicated store, while the decision bodies themselves stay archived
  under spec 014. What 014 keeps out of the replicated store is unbounded
  *history*; what 042 adds is bounded-per-decision *identity evidence*, and
  the owner records that distinction in spec 014 as a narrow clarification
  rather than leaving 042 in tension with 014's stated reason for existing.
  Spec 014's B-n, FR-n and AC-n are untouched; the clarification is a dated
  decision entry in 014 alone.

  Three limits come with the acceptance. Every storage figure in B-9 stays
  explicitly an estimate until AC-9's test measures it; the table is labelled
  so. Ten million lifetime decisions is **not** established as a supported
  limit: a limit needs a measurement and a defined boundary behavior, this
  spec has neither, and 10^5 to 10^7 is now stated as the range the
  arithmetic was aimed at rather than as a capacity the chassis carries.
  Nothing here says what a cell does at or past any figure, and no acceptance
  criterion asserts a ceiling. And consumer growth is accounted over *all*
  ledger decisions: kernel denials (015 B-5, 035), manifest transitions (036
  B-2), deployment epochs (041) and the genesis record take rows exactly as
  an application's own governed acts do. B-9 says so, and says that a denial
  stream is driven by traffic the operator does not control, so a sizing that
  counts only application decisions undercounts.
- **D-3 (2026-09-18, owner decision; resolves D-required-3(a)).** No
  `serve --allow-uncovered` is added in 042, and no other flag, argument or
  environment variable starts normal service on incomplete historical
  coverage. Normal service refuses, as B-10 writes it. The draft recommended
  the escape hatch and the owner declines it: a cell that starts while it
  cannot prove its new audit entries unique is not a recovery, it is the
  silent-wrong-answer outcome constitution XI ranks below being down.
  Diagnostic, export and repair access stay available on an uncovered chain
  through B-15, which is what an operator working the incident actually
  needs. The floor B-10 names is accepted with open eyes: a chain whose
  archive evidence is permanently gone does not serve under this spec.
  Recovering from that state is a separate recovery decision the owner
  reserves, out of scope here (section 6) and not substituted for by starting
  service. AC-4 asserts the absence of the override.
- **D-4 (2026-09-18, owner decision; resolves D-required-3(b), confirms
  B-12).** Service is permitted on a chain that is fully accounted for and
  contains known duplicate ids, with containment per affected id: `lookup`
  of such an id answers `Ambiguous` carrying every copy, `append` of it is
  `Error::Conflict`, every copy's evidence is preserved, and the condition is
  visible in `identity_totals()`, `ledger verify`, the reindex report and the
  logs. It is deliberately not visible in `coverage()`: a collision does not
  make a segment uncovered (B-7 counts records, and every copy beyond the
  first is a counted collision row), which is exactly what lets `serve` start
  on such a chain.
  Refusing the whole cell was the alternative and is rejected: the duplicate
  is unrepairable history, so the refusal would be permanent and would punish
  every other id for two records written years earlier. Two constraints ride
  with the permission. A collision that has been indexed is **not** repaired,
  resolved, corrected, deduplicated or reconciled, and no output, report
  field, log line or crate documentation may describe it that way; indexing
  records evidence. And there is no silent winner selection and no historical
  rewriting: the identity row that stands is whichever the walk reached
  first, it is never reported as the decision, no code path prefers a copy,
  no archived byte is written, no identity row is redirected, and no row of
  either table is ever deleted. B-12 carries both constraints and AC-6
  asserts them.
- **D-5 (2026-09-18, owner decision; resolves D-required-4).** Once 042 is
  approved, implementation is prioritized **036, then 042, then 038**. This
  is an explicit scheduling exception to the corpus's ordinal build order,
  taken because 042 blocks aicortex's spec 014 and 038 does not block
  anything: 038 has no declared territory overlap with 042 and touches the
  edge and identity surfaces rather than the ledger, so deferring it costs
  no reconciliation. 036 keeps its place ahead of 042 for the two
  reconciliation reasons B-13 and D-required-4 give (the recoverable startup
  refusal this spec adds has to read as one boot path beside the one 036
  adds, which D-8 states exactly, and reindex should be built against 036
  B-5's final segment header shape) and for no fencing reason: D-6 records
  that 036 fences nothing about this spec. This session neither implements
  any spec nor changes any spec's approval state, and it alters neither 040
  nor 041.
- **D-6 (2026-09-18, owner-directed correction; settles B-1 against B-13's
  alternative).** The identity, collision and coverage tables ship as chassis
  baseline DDL created by `Ledger::open`, not as a migration declared
  non-additive. The alternative is rejected on mechanism: `schema_version`
  carries one numbered list that spec 030 B-4 fills from `Cell::migrations()`,
  which is the application's, and the corpus establishes no chassis-owned
  numbered migration lane; putting chassis ledger DDL in the application's
  list would make every app version a table B-1 says no app versions, and
  creating a chassis lane is a change to spec 011's and spec 036's territory
  that this spec may not make.

  The downgrade protection that choice actually provides is stated rather
  than implied: **none from any store version check**, in either direction.
  Baseline DDL writes no `schema_version` row, spec 030 B-2 refuses only a
  store *behind* the binary, and spec 036 B-8 refuses a store ahead across a
  non-additive migration, which these tables are not. The protection that
  exists lives entirely in a binary that already carries 042: B-10's gate at
  open, B-11's backstop, B-13's detection. Implementing 036 fences nothing
  here, and the spec must not imply otherwise: 036 B-8's check runs in the
  new binary, so it stops neither a pre-036 binary, which has no such check,
  nor a replica already running on an old image, which re-evaluates nothing
  after boot. A real version fence across this spec would require a
  chassis-owned migration lane first; section 6 puts it out of scope.

  The same correction removes the claim B-13 used to make that a violated
  cutover leaves a *bounded, repairable* ambiguity. Neither word is
  justified and neither is claimed: the size of the ambiguity is however many
  ids an old writer duplicates before it is stopped, which nothing in the
  store limits, and nothing removes a duplicate that is already history. What
  detection buys is that the damage is seen, not that it is undone.

- **D-7 (2026-09-18, owner-directed correction; fixes AC-9's tolerance
  before any measurement exists).** AC-9's tolerance is a factor of **2.0**
  over B-9's 400 bytes per decision, that is, a ceiling of 800 bytes, and it
  is recorded here, in the specification session, before there is an
  implementation to measure. The reason it is recorded now is the failure
  mode it forecloses: a tolerance chosen after the first run is not a
  criterion, it is a description of whatever the implementation happened to
  cost, and it would make AC-9 unable to fail.

  *The derivation, from the arithmetic and from SQLite rather than from a
  measurement.* B-9's per-row content at a 36-byte id is 36 for the id, 64
  for each of `identity_digest` and `record_hash`, and 64 for a stamped
  `segment_hash`, which with the row header is about 240 bytes in the table
  B-tree; the `TEXT PRIMARY KEY` index carries the id and the rowid again at
  about 50 bytes; the `segment_hash` index carries a 64-character hash and
  the rowid at about 75. That is about 365 bytes of content, and B-9 rounds
  to 400 to allow for page slack. The remaining unknown is therefore page
  occupancy, not content, and SQLite bounds it: a B-tree page split leaves
  its pages at least half full, so occupancy asymptotically cannot fall below
  50 percent, and insertion in random key order (which AC-9's fixture forces)
  settles nearer 65 to 70 percent in practice. The pessimistic bound is
  365 / 0.5, about 730 bytes, or 1.83 times B-9's figure. A factor of 2.0 is
  that bound with a little headroom for the per-table fixed pages and the
  coverage table's 90 rows.

  *What it certifies, and what it does not.* It certifies the order of
  magnitude and the shape: an extra wide index, a hash stored with unexpected
  overhead, an id that is not the length B-9 prices, or a second row per
  decision would all breach it. It does **not** certify B-9's 400 to any
  precision the underlying model supports, and a measurement of, say, 520
  bytes per decision passes while still meaning B-9's table understates the
  bill by 30 percent. That is the honest reach of a threshold derived from
  arithmetic rather than from evidence, and AC-9 says so by requiring the
  measured figure to be printed: replacing B-9's estimates with measured
  figures, and tightening this factor to what the measurement supports, is
  the follow-up change that turns the estimate into a number. Widening the
  factor is not available to that change or to any build session; it is an
  owner decision that re-prices B-9 in the open.

  *The alternative rejected.* Stating AC-9 with "a stated factor" and leaving
  the number to the implementing session, which is what the draft did. It was
  rejected for the reason above: the session that chooses the tolerance is
  the session that knows the result, and a criterion written that way cannot
  constrain the thing it exists to constrain.

- **D-8 (2026-09-18, owner-directed correction; what "reconciliation with
  036" means, exactly).** Earlier wording in B-13 and D-5 described the
  sequencing against spec 036 as `Ledger::open` gaining "two `Error::Stale`
  refusals that must compose into one message and one exit code". That
  reading is wrong twice and is corrected here. It is corrected without
  changing a single requirement: B-10 keeps the refusal it states, where it
  states it, and 036 keeps B-4 and B-7 as written.

  *The two refusals are not in one function.* Spec 036 B-4 moves the manifest
  comparison **out** of the chain's open and into `Kernel::boot`, where an
  unadopted manifest is `Error::Stale` naming `rahi migrate
  --adopt-manifest`. This spec's B-10 adds a different `Error::Stale`
  **inside** `Ledger::open`, naming `rahi ledger reindex`. They sit at two
  points of one boot sequence, in that order, and neither relocates into the
  other. What has to read as one path is the operator's experience of a
  startup that stops on a missing prerequisite: each refusal names the one
  command that clears it, exit 2 either way, and a boot that owes both
  reports the chain's own prerequisite first, because `Ledger::open` runs
  before `Kernel::boot` and reindex is the step that has to precede the
  adopt step (B-10, B-13). The extension point this spec lands against is
  therefore ordinary: one more recoverable check before the ledger returns,
  not a rearrangement of 036's.

  *An integrity failure is never a stale failure, and is never masked by
  one.* Nothing here converts an `Error::Integrity` into an `Error::Stale`
  or lets a recoverable diagnostic stand in for one. A broken link, a bad
  signature, a fork, or a segment whose body does not match its header stays
  `Error::Integrity`, stays exit 1, and stays fatal at boot (constitution
  XI); spec 036 B-7's migration checksum mismatch is `Error::Integrity` for
  the same reason and is not reclassified by this spec or by 036. The
  ordering above is an ordering of *recoverable* checks only, and it never
  outranks an integrity verdict: when the chain does not verify,
  `Ledger::open` fails with integrity and says so, whether or not coverage
  is also incomplete, so the operator is never told to run `ledger reindex`
  on a chain whose real problem is that it has been tampered with. Where
  both answers are available, integrity is the one reported.

- **D-9 (2026-09-19, build session; how B-13's creation counter is
  observed).** B-5 prescribes three statements per archived record and B-8
  requires a seal and a reindex to run exactly those three, in that order.
  B-13 and FR-020 additionally require this node to tell a row it had to
  **create** from a row it merely stamped, *without a leader read*, because
  that is the observation that moves the cached verdict. The prescribed
  upsert cannot supply it: `rows_affected` is 1 whether the `ON CONFLICT`
  branch inserted or updated, and hiqlite's `ExecuteResult` carries nothing
  else.

  The accounting therefore runs the three prescribed statements preceded, per
  record, by a stamp-only `UPDATE` whose `WHERE` is the upsert's own
  `DO UPDATE` guard (`record_hash` matches and `segment_hash IS NULL`). Its
  effect is a strict subset of the upsert's, so the committed state is
  identical whether it runs or not, and no redirect becomes possible; what it
  buys is that the upsert that follows it can only ever insert, so its
  `rows_affected` *is* the creation counter. Seal and reindex run the same
  four statements in the same order, so B-8's "one accounting rather than
  two" is preserved, and B-5's prescribed SQL is unchanged.

  Two alternatives were rejected. A read before the accounting, which is what
  B-5 forbids in terms ("it cannot decide anything by reading first") and
  which would not be atomic against another node. And a post-commit read,
  which can tell a covered segment from an uncovered one but cannot tell a
  created row from a stamped one at all, and which FR-020 rules out by
  requiring the observation without a leader read.
- **D-10 (2026-09-19, build session; the name of B-6's copy type).** B-6
  sketches `Ambiguous { copies: Vec<Copy> }`. The type ships as
  `DecisionCopy`. A public type named `Copy` exported from this crate
  occupies the type namespace, so any module that glob-imports `rahi_ledger`
  loses the `Copy` marker trait: `T: Copy` bounds and `impl Copy for _` stop
  resolving there. Nothing else about the type differs from B-6's sketch, and
  the rename changes no behavior, no answer and no field. The alternative,
  shipping the name as written, was rejected because it would make a
  consuming crate's unrelated code fail to compile for a reason no reader
  would connect to this spec.
- **D-11 (2026-09-19, build session; where `preflight` reads coverage).**
  B-10 requires `preflight` to report coverage as a named check and fail on
  it, and B-7 has it call `identity_totals()`. B-15 lists the three verbs
  that construct a repair handle and `preflight` is deliberately not among
  them. `preflight` therefore opens the chain the ordinary way and reads
  B-10's refusal for what it is: because that refusal is raised only after
  verification has already passed, an `Error::Stale` from `Ledger::open` is
  itself the evidence that the chain verified, so the `ledger` check reports
  that it verified and the new `coverage` check carries the refusal, its
  count and the reindex command. On a covered chain both checks pass and
  `coverage` prints all four numbers. A recorded collision is reported and
  not failed on, because `serve` starts on a fully accounted-for ambiguous
  chain (D-4) and `preflight` answers whether `serve` would start.

  The alternative, giving `preflight` a repair handle, was rejected as
  widening B-15's deliberately narrow list for a verb that never appends and
  does not need one.
- **D-12 (2026-09-19, build session; what "100,000 decisions" counts in
  AC-9).** AC-9 fixes four numbers that must hold together: 100,000
  decisions appended, exactly 10,000 records resident, 90,000 archived, and
  90 sealed segments at `segment_size` 1,000. A chain also holds its genesis
  record, which B-9 counts explicitly among the rows a cell pays for. The
  measurement therefore builds a chain of exactly 100,000 decisions **of
  which the genesis record is one**: it is the only reading under which all
  four of AC-9's numbers are simultaneously true. The genesis id is longer
  than the 36 bytes B-9 prices, so its row costs more than the figure and the
  measurement is conservative by that much. The fixture is not otherwise
  reduced, and D-7's ceiling of 800 bytes per decision is applied to the
  100,000 denominator unchanged.

- **D-13 (2026-09-19, build session; the fixture archive and `cargo
  package`).** FR-014's fixture is a chain the published 0.1.0 crates wrote,
  and spec 014 B-3 derives each archived body's key from the ids it holds, so
  the first segment's body is the file
  `ledger/segments/genesis:sha256:<hash>-d-0001.json`. `cargo package`
  refuses a colon in a packaged filename, which spec 039's release job runs
  on every pull request, so the fixture as written cannot ship inside the
  `rahi-ledger` crate.

  `rahi-ledger`'s manifest therefore excludes
  `testdata/chains/v0.1.0-sealed/archive/**` from the package. The fixture
  itself is unchanged and stays committed, where it is auditable beside the
  chains it joins and where the tests that consume it run; what is dropped is
  its presence inside a published artifact that never runs an integration
  test. FR-014's "absence is a failure, never a skip" is unaffected: it binds
  a checkout of this repository, which always has the directory.

  Two alternatives were rejected. Renaming the bodies and mapping keys to
  sanitized filenames behind a test-only `Archive`, which would put a layer
  between the test and `FsArchive` that AC-3 does not ask for and would make
  the committed archive no longer the thing 0.1.0 wrote. And regenerating the
  fixture without a colon, which is not available: the genesis id is
  `genesis:<hash>` by spec 013's construction, so any faithful 0.1.0 chain
  has this key.

- **D-14 (2026-09-19, build session; a negative coverage observation
  degrades the verdict where it is computed).** B-11 says the cached verdict
  "moves to incomplete without a leader read when this node observes the
  evidence itself: a seal that had to create an identity row rather than
  update one (B-5), or a resident record met without a row". The merged
  implementation wired only the first of the two. `Ledger::coverage()`
  computed `unstamped_resident` and the uncovered segment list and returned
  them without touching the verdict, so on a handle whose `open` gate had
  passed, a `coverage()` call that reported one unstamped resident record
  and `is_complete() == false` left `lookup` answering `Presence::Absent`
  for that record and the backstop admitting an id it could no longer prove
  free. Reproduced against `9b38b34`: `lookup` answered `Absent` and the
  append of a new id returned `Ok`.

  That is after detection, not the pre-detection window B-13 accepts. The
  window B-13 accepts is the one between an old writer's append and this
  node noticing; once this node has computed the evidence, a cached
  `complete` beside it is a wrong answer, not an eventual one. So
  `coverage()` degrades the verdict it just computed, through a
  `degrade_verdict` that is asymmetric on purpose: a negative observation is
  adopted, a positive one is not. Only `recheck_coverage` restores
  confidence, and `serve` still never calls it, so nothing about B-11's "a
  degraded cell never talks itself back into confidence" is weakened; the
  degrade consumes evidence already in hand and issues no read, so FR-018's
  zero coverage reads on the ordinary append path are untouched.

  The safety explanation in `CachedCoverage`'s documentation is corrected in
  the same change: "this node has seen no evidence of incompleteness" was
  describing a property the code did not have, because the one call that
  computes that evidence discarded it.

  Rejected: leaving `coverage()` pure and degrading only at its call sites.
  It puts the obligation on every future caller of a read whose whole
  purpose is to answer a refusal, and the merged code is the proof that the
  obligation gets missed.
- **D-15 (2026-09-19, build session; recovery across a legitimate seal).**
  `Ledger::recover` reads the identity row first and the resident chain
  second. A seal committing between the two archives the record and stamps
  the same row, so the resident scan finds nothing and the merged code
  returned `Error::Integrity` saying the record "is not in the resident
  chain" for a record that was healthy, archived, and immediately
  recoverable. Reproduced against `9b38b34` with a deterministic hook at that
  crossing: `recover` returned `Integrity`, `lookup` then answered `Sealed`,
  and an uninstrumented `recover` returned the original record with the
  original hash.

  Sealing is the only thing that legitimately moves a record out of the
  resident chain, and it moves it *into* the row that was already read: an
  identity row is never deleted and never redirected (B-12), so the row is
  itself the coherent evidence about where the record went. The crossing is
  therefore settled by asking the row once more. `recover_resident` performs
  exactly one revalidation, which cannot re-enter that branch: a row that
  still says resident is the genuine integrity failure and is reported as
  one, a row that now says sealed under the **same** record hash takes the
  archived path and is fetched and verified exactly as it would have been
  had the lookup happened a moment later, an ambiguous row is the
  `Error::Conflict` of B-12, and anything else is an error and never an
  absence. Nothing retries an integrity failure, no error is converted into
  absence, and no answer is produced from unavailable evidence, which is
  what B-6 forbids.

  The seam the regression drives is the `ReadInterleave` of spec 036 D-15,
  reused at the one instant this read is vulnerable, so the crossing is
  controlled rather than waited out on a clock (AC-5).

  Rejected: a process-local lock between the row read and the record read.
  It would be a lock on one replica of a replicated chain, so it would buy
  nothing against a seal on another node while suggesting it had. Also
  rejected: folding the row and the record into one statement, which
  `recover` cannot do because the archived half is not in the store.

  **Corrected 2026-09-19 (build session), see D-17.** This entry said "the
  resident scan finds nothing", which named only the outer crossing and
  treated `self.records()` as an operation a seal either precedes or
  follows. It is not: the chain read was itself two statements, and a seal
  landing between them made `records` fail rather than answer, so
  `recover_resident` never reached the revalidation described above. The
  revalidation is correct and unchanged; what was wrong here was the
  premise that the resident read is atomic. D-17 makes it so, and the bound
  stated above (exactly one revalidation, never re-entering that branch)
  holds unchanged because the inner crossing consumes none of it.
- **D-16 (2026-09-19, build session; a retry asks the backstop again).**
  B-11's backstop decides an append before its first compare-and-swap. An
  invocation that loses the compare-and-swap retries, and this node's
  verdict can go incomplete in between, on this handle or on a clone sharing
  it. A later attempt is a new write, so `append_loop` re-consults the
  backstop before every attempt after the first: once this node has observed
  that it cannot prove the id free, writing it anyway would spend an id over
  history the chain has just said it cannot vouch for. The verified retry is
  still admitted by the same branch that admits it before the first attempt,
  so nothing a recovery depends on is stranded.

  This adds no read on a covered chain: the backstop reads the cached
  verdict and returns without touching the store, which is what FR-018
  measures. The genesis append of B-10 is explicitly ungated and reaches the
  loop through the same call with the gate off.
- **D-17 (2026-09-19, build session; the resident read is one snapshot).**
  D-15 settled the crossing between the identity row and the chain read and
  left a second crossing inside the chain read itself. `Ledger::records`
  took the resident records in one statement and `Ledger::resident_root` in
  another, and a seal is one transaction that deletes the sealed records and
  writes the segment that becomes the new root. A seal committing between
  those two statements therefore left records from before it ordered against
  a root from after it, which `order_chain` reports as records "unreachable
  from the genesis parent": an integrity failure over an intact chain.
  `recover_resident` propagated it out of `self.records().await?` before
  reaching D-15's revalidation. Reproduced against `718d3dc` with a
  deterministic hook at that crossing, no clock involved: `recover` returned
  `Integrity`, and an uninstrumented `recover` immediately afterwards
  returned the original record with the original hash from the archive.

  The mechanism is coherent evidence, not a second revalidation. The
  resident records, the census that witnesses their completeness (spec 036
  D-11), and the unclaimed segments the root is decided from are read in one
  statement, so they come from one snapshot and a seal can only land wholly
  before it or wholly after it. `Ledger::resident_root` takes its unclaimed
  segments and the archive's size in one statement for the same reason: read
  separately, a seal between them turns an empty archive into a reported
  cycle. Both then decide the root through one shared function, so the two
  call sites cannot drift apart in what they call a fork, a cycle, or an
  empty archive.

  Nothing about genuine damage changes. The census is still exact, so a read
  that did not answer or that dropped rows is still refused and is never
  read as an empty chain; `order_chain` still verifies every link and every
  signature over whatever the snapshot carried; a broken link, a tampered
  payload, a forged signature, a fork at the root and a missing record are
  the same errors they were, and the boot tests over the committed fixtures
  assert them through this same read. No error is matched on its message, no
  `Integrity` is retried, and D-15's bound is untouched: the inner crossing
  consumes no revalidation because there is no longer a crossing to consume
  one.

  Rejected: revalidating inside `records`, which would retry an integrity
  failure without being able to tell legitimate movement from corruption
  except by its message. Rejected: a process-local lock, for the reason
  D-15 already gives, which a replicated chain does not stop being here.
  Rejected: ordering against the root read *first*, which only moves the
  crossing rather than removing it.

  The seam the regression drives is a `SnapshotInterleave` of its own rather
  than a second call of spec 036 D-15's `ReadInterleave`, so the two
  crossings can be driven one at a time and each test states which one it
  covers (AC-5).

  **Corrected 2026-09-20 (build session), see D-18.** The paragraph above
  beginning "Nothing about genuine damage changes" said that `order_chain`
  "still verifies every link and every signature over whatever the snapshot
  carried". `order_chain` verifies no signature and recomputes no content
  hash: it walks the links and refuses a fork or an unreachable record, and
  `SignedRecord::hash` parses the stored hash string rather than computing
  it. What that sentence described is `verify_chain`, which the boot path
  runs over the same snapshot and which the fixture tests named there do
  exercise; the claim is true of boot and was never true of `order_chain`
  alone. The distinction was not academic: `recover_resident` read the chain
  through `records` and returned a matching record without ever calling
  `verify_chain`, so a forged signature on a resident record was returned as
  a recovered decision. D-18 records the defect and its correction. Nothing
  else in this entry changes: the crossing D-17 removed was real, the
  mechanism is unaltered, and the snapshot it established is what D-18
  verifies over.
- **D-18 (2026-09-20, build session; recovery verifies what it returns, and
  verification reads one snapshot).** Two defects, both older than D-17,
  found by review against the merged `50f3ef2` and each reproduced through
  the production path before anything was changed.

  **Resident recovery returned unverified evidence.** On a healthy,
  already-open chain, a resident record's signature was replaced with one
  produced by another key, its stored hash and its identity row left
  untouched. `recover` returned that record as `Ok`; `verify` on the same
  ledger a moment later returned `Integrity` naming it. `recover_resident`
  matched the identity row's `record_hash` against `SignedRecord::hash`,
  which parses the stored hash string rather than recomputing it, and the
  only other check the resident path ran was `order_chain`, which checks
  linkage and neither signatures nor content digests. So the resident half
  of B-6 was answering from a label three places agreed on, while the
  archived half had verified its evidence at full depth since it was
  written. The boot tests did not cover it: they prove that a damaged chain
  fails to *open*, not that recovery on an open chain refuses damage found
  afterwards.

  The correction is to verify the evidence rather than to re-read it.
  `recover_resident` takes one chain snapshot, runs `verify::verify_chain`
  over it, and returns the matching record **out of that same verified
  snapshot**: content hashes recomputed, every signature checked against the
  key this cell holds, every payload checked against the envelope it travels
  in, the whole ordered against the root the snapshot itself names.
  Verifying one read and returning a record from a second would put a seal
  back between them, which is the crossing D-17 removed. Ordinary resident
  recovery still fetches no archived body, and the archived path is
  unchanged.

  **Verification still crossed snapshots.** `verify_chain_witnessed` read
  `segments()`, `resident_root()` and `records()` as three statements. A real
  seal committing between the root read and the record read left records
  from before it ordered against a root from after it, and verification
  returned `Integrity` saying the genesis record links one hash while the
  cell booted the chain rooted at another, over a chain that verified
  cleanly immediately afterwards. Reproduced with one deterministic hook
  after the root read, no clock involved. D-17 made `records` coherent and
  left verification, whose evidence is all three answers, reading three
  moments.

  The mechanism is the one D-17 established, raised to the altitude the
  evidence actually lives at. `Ledger::chain_snapshot` is now the one read
  of the chain: the resident records, every segment header, and a census of
  each relation, in one statement and therefore one snapshot. It decides the
  root through `root_of_segment_heads`, the same function `resident_root`
  uses, from the headers no other header claims as a predecessor, and orders
  the headers through `order_segments` independently, so neither is derived
  from the other and the two cannot disagree about a fork, a cycle or an
  empty archive. `records`, `export_jsonl`, the manifest read of spec 036
  D-15, resident recovery and verification at both depths all read it, so
  there is no longer a second shape of this read to drift. At `Depth::Full`
  the bodies fetched are the ones that snapshot's own headers name; a seal
  committing after it is history that verification did not cover, and a
  header in the snapshot always has a durable body because a seal writes the
  body before it commits the header (spec 014 B-2).

  Every completeness witness is preserved and one is gained: both relations
  carry their own census from that single snapshot, so a read that did not
  answer or that dropped rows is refused rather than read as an empty chain
  or an empty archive (spec 036 D-11), and what `open` established is still
  carried forward on top of it, in the order spec 036 D-15 established, with
  the segment guard first (D-15). Genuine damage is unchanged and is
  asserted directly: a forged signature and a tampered payload are refused
  at resident depth and at full depth, a corrupt archived body is refused at
  full depth and is invisible at resident depth as it must be, and a missing
  record, a broken link, a fork, an ambiguous id and the three archive
  failures answer what they answered before.

  Nothing retries an `Integrity`, nothing matches an error message, and
  nothing takes a lock, for the reasons D-15 and D-17 already give. D-15's
  bound is untouched: exactly one revalidation in `recover_resident`, and
  the verification added to it consumes none of it, because it runs over the
  snapshot that branch already read.

  The regression asserts the mechanism rather than the symptom. The instant
  the defect needed, between the root read and the record read, is an instant
  the correction removes, so no seam can be placed there afterwards and a
  test that tried would be asserting the absence of an error it could no
  longer provoke. What is asserted instead is what replaced it: a real seal
  committed at the seam, at both depths, changes nothing about the answer,
  and `Ledger::read_counts()` gains a `chain` counter showing that one
  verification is one read of the chain. Three reads is what the defect was,
  and the count states that more squarely than a message or a timing could.
  The counter is in the shipped code for the same reason FR-018's three are:
  the quantity under test is a property of the call sites.

  Rejected: verifying after `records` returns, by re-reading the chain,
  which reintroduces D-17's crossing between the verified read and the
  returned one. Rejected: verifying only the one record the row names, which
  cannot check that it links the chain it claims to be in and is the weaker
  check the archived half was deliberately never given. Rejected: keeping
  `segments`, `resident_root` and `records` as three reads and comparing
  their answers, which is a consistency check over incoherent evidence
  rather than coherent evidence.

  Both defects predate PR #67, which is kept whole: its snapshot correction
  is the mechanism this entry extends rather than replaces. D-17's
  explanation of what `order_chain` proves is corrected in place, dated, with
  its mechanism left standing.

- **D-19 (2026-10-01, remediation session; AC-9 persists its NONE header
  before opening the store).** PR #77's Linux CI reproduced an AC-9 fixture
  defect: after the 100,000-decision run, `auto_vacuum` was INCREMENTAL rather
  than the NONE that the measurement requires. Setting NONE on an otherwise
  empty SQLite file does not persist its database header, so hiqlite's
  asynchronous connection setup could choose INCREMENTAL before the first
  table was created. A deterministic regression reproduces this by reopening
  the prepared file, requesting INCREMENTAL, and creating an application table.

  The fixture now creates and drops a temporary table after selecting NONE,
  before `Store::open`, so the header is committed and subsequent connections
  cannot change that choice without rebuilding the database. No fixture table
  remains, no application table is rewritten, and no VACUUM runs. AC-9's exact
  decision count, sealing policy, drop-and-freelist procedure and D-7's ceiling
  of 800 bytes per decision are unchanged. This is test initialization only;
  runtime store configuration is unchanged.

  Rejected: rerunning the same race, accepting INCREMENTAL in the assertion,
  or widening the tolerance, none of which measures the fixture AC-9 fixes.
- **D-20 (2026-12-31, maintenance; reads AC-9, corrects D-19).** D-19 is right
  that the header has to be committed before the store opens, but the failures
  it answered had a second cause that it did not find. hiqlite starts a backup
  every night at 02:30 local time in every store, and runs `VACUUM` first. The
  writer asked for INCREMENTAL when it opened, which has no effect on a file
  whose header says NONE until a `VACUUM` rebuilds it. A measurement in
  progress at 02:30 is therefore converted, and D-19's "no VACUUM runs" did
  not hold. The CI runs whose times are known fit: those that failed were in
  progress at 02:30 UTC, and those that began after it passed.

  The measurement now runs in a process of its own whose `TZ` puts the nightly
  backup 23 hours away. A second test puts it 30 seconds away and shows the
  conversion in a real store. The assertion, the count, the procedure and the
  tolerance are unchanged, and no crate source changes.

  Rejected: a setting in `rahi-store` that turns the nightly backup off, which
  every cell would then carry for the sake of one test; and not starting the
  test near 02:30, which hides the cause and fails again.
- **D-21 (2026-12-31, proposed amendment of AC-9; the owner's signature and
  the merge adopt it).** AC-9 said that VACUUM "would report a figure no live
  cell ever pays". A cell that runs at 02:30 local time is vacuumed by the
  backup D-20 describes, so for a while it does pay that figure. AC-9 now says
  that VACUUM would report less than a live cell pays between two nightly
  backups. The measured figure stays the larger one, so the 800-byte ceiling
  holds as before; the procedure and the tolerance do not change.
  `deploy/README.md` now tells an operator what that backup does.

## 8. Owner decisions, answered

The four questions this draft raised are answered. Each named a requirement
owned by another spec that this design needed changed or carved out, and the
coherence guard forbade a build session resolving any of them; none was a
waiver and none is one now. The answers are the owner's, dated 2026-09-18,
and they live as D-1 to D-5 in section 7 with their reasoning and their
constraints. This section keeps the questions on the record beside the
answers so a later reader sees what was asked as well as what was decided.

- **D-required-1 (spec 030 B-1's verb list).** Answered by **D-1**: the verb
  stays, and 030 B-1 and AC-2 are amended narrowly in this change, with 030
  carrying its own dated entry. The `ledger verify --reindex` flag form is
  rejected.
- **D-required-2 (spec 014's reason for existing, and the ceiling B-9
  implies).** Answered by **D-2**: the permanent per-decision identity and
  collision evidence is accepted while bodies stay archived, spec 014 carries
  a narrow clarification recording the carve-out, every storage figure stays
  explicitly an estimate until AC-9 measures it, ten million decisions is not
  established as a supported limit, and growth is accounted over all ledger
  decisions including kernel denials.
- **D-required-3 (availability).** Answered by **D-3** and **D-4**: (a) no
  `--allow-uncovered` and no other override, with diagnosis, export and
  repair still available; (b) service on a fully accounted-for ambiguous
  chain is permitted with per-id containment, no repair language, no winner
  selection, and no historical rewriting.
- **D-required-4 (sequencing against 036).** Answered by **D-5**: 036, then
  042, then 038, as an explicit scheduling exception because 042 blocks
  aicortex 014.

The DDL question B-13 left open beside them is settled by **D-6**: baseline
DDL, with the downgrade protection stated exactly as none from any store
version check, and the withdrawn claim that a violated cutover leaves a
bounded, repairable ambiguity.

The two corrections the owner attached to the approval are landed in the same
change: AC-2 of spec 030 now derives its expected verb set from B-1's text and
the corpus lifecycle rather than from the binary (D-1, and spec 030's D-9),
and AC-9's measurement procedure and tolerance are fixed here rather than left
to the session that would see the result (D-7).

### What is reserved, and what it does not block

One item is reserved rather than resolved, and it does not block this spec:

- **A recovery path for permanently missing legacy archive evidence.** D-3
  accepts that a chain whose archived body is permanently gone never serves
  again under this spec, and reserves the recovery decision for a separate
  governed change. That change is not 042's to write, 042 does not depend on
  it, and starting service while new audit entries cannot be proven unique is
  explicitly not an acceptable substitute for it. A cell that reaches this
  state today is diagnosable, exportable and repairable; what it is not is
  servable.

One item is deliberately deferred to the implementing change and is named
rather than hidden:

- **Replacing B-9's estimated table with measured figures.** AC-9's tolerance
  is derived from arithmetic and from SQLite's page-split invariant, which is
  evidence available without an implementation, so acceptance is specified and
  falsifiable today. What that derivation cannot do is certify B-9's 400 bytes
  to better than the factor of 2.0 it bounds. D-7 states that reach exactly,
  requires the measured figure to be printed, and allows a later change to
  tighten the factor on the strength of a measurement while forbidding any
  change from widening it. No approval decision waits on this.

Nothing else is outstanding, and the owner's approval flip is taken in this
change. Implementation stays `pending`.

## Verification

```verify:cli
cargo test -p rahi-ledger --locked --test identity
cargo test -p rahi-ledger --locked --test append
cargo test -p rahi-ledger --locked --test seal
cargo test -p rahi-ledger --locked --test verify
cargo test -p rahi-cli --locked --test cli
```
