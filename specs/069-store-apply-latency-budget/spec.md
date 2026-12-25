---
id: "069-store-apply-latency-budget"
title: "Store apply-latency budget: a consumer-facing liveness guidance for one state-machine apply, not a limit the chassis enforces"
status: approved
kind: "thesis"
domain: "store"
created: "2026-12-23"
authors: ["Bartek Kus"]
implementation: n-a
risk: low
wave: 3
depends_on:
  - "011-store-hiqlite"
  - "012-store-coordination"
summary: >
  A consumer that writes through the chassis store controls how long one
  committed statement takes to apply to the embedded SQLite state machine.
  This spec records, from the pinned hiqlite and openraft source, why a slow
  single apply does not by itself delay Raft heartbeats or trigger an election,
  names the one overload path that could, and states a latency and liveness
  budget consumers design against. It owns one consumer-facing design note,
  claims no crate source, and the chassis enforces no apply wall-time: the
  budget is guidance a consumer designs to, not a limit the store checks.
establishes:
  - "docs/design/11-store-apply-latency-budget.md"
references:
  - { unit: { kind: file, path: "crates/rahi-store/src/txn.rs" }, role: context }
  - { unit: { kind: file, path: "crates/rahi-store/src/store.rs" }, role: context }
# This spec owns one artifact, the design note
# docs/design/11-store-apply-latency-budget.md. It owns no crate source and
# freezes nothing; the two references are context pointers to the store write
# units whose applies this guidance is about. It depends only on the store
# specs 011 and 012.
---

# 069: Store apply-latency budget

## 1. Purpose

A consumer (an app on the chassis, or a co-deployed service) decides what each
write does when it is applied to the embedded SQLite state machine. A
pathological statement can take far longer to apply than a healthy one:
hundreds of milliseconds, or seconds, against a healthy apply of well under a
millisecond. The natural worry is that a long apply stalls the node's Raft
heartbeats so that, with more than one voter, a follower times out and starts
an election, costing the cluster its leader.

This spec answers that worry from the source of the pinned dependencies, so
consumers have a number to design against and the chassis records what it does
and does not promise about apply time.

## 2. Territory

This spec owns one artifact, the consumer-facing design note
`docs/design/11-store-apply-latency-budget.md`, and claims no crate source. It
records an operating characteristic of the store's Raft apply path (specs 011
and 012) and a consumer-facing budget. Its content is verified against the
dependency versions the workspace pins at the time of writing: `openraft`
0.10.2 and `hiqlite` 0.17.0 (with `hiqlite-wal` 0.17.0). A bump of either is
the trigger to re-verify section 5 and section 6 (see `## Verification`).

## 3. Behavior

- **B-1 (the budget).** One committed statement's apply to the state machine
  should complete well within the Raft election timeout, and should target
  under 100 ms. The configured timers this budget sits inside are hiqlite's
  defaults as deployed: heartbeat interval 100 ms, election timeout 250 to
  500 ms. An apply whose duration approaches the election timeout is a design
  smell in the consumer's statement, not a safe steady state. This is a
  latency and liveness budget a consumer designs against; it is not a limit the
  chassis checks or rejects against.
- **B-2 (the chassis does not enforce apply time).** The chassis does not
  measure, bound, cancel, or time out a state-machine apply. Nothing in the
  store rejects a slow apply. B-1 is therefore guidance a consumer designs to,
  not a contract the store enforces; a consumer that needs the property has
  only its own discipline under B-1.

## 4. Functional requirements

- **FR-001.** A consumer SHOULD keep any single committed statement's apply
  under the B-1 budget (target under 100 ms, and in all cases well inside the
  election timeout), and SHOULD treat a statement that cannot meet it as a
  statement to split or redesign, not as a tuning problem for the cluster.
- **FR-002.** The chassis MUST NOT be read as enforcing an apply-time limit.
  Nothing in the store rejects, cancels, or times out a slow apply; a consumer
  that needs the property has only its own discipline under FR-001.
- **FR-003.** This guidance MUST be re-verified against section 5 and section 6
  whenever the workspace bumps `openraft` or `hiqlite`, because it rests on
  where those crates run the apply and on their default channel sizing.

## 5. Verified source facts (openraft 0.10.2, hiqlite 0.17.0)

Each item here is VERIFIED by reading the pinned source at the cited location.

- **V-1 (apply is off the Raft core task).** `RaftCore::apply_to_state_machine`
  builds an `sm::Command::apply` and `run_state_machine` forwards it to a
  separate state-machine worker task, then returns; the apply's completion
  comes back later as a `Notification::StateMachine` handled in the main loop.
  RaftCore does not await the apply.
  (`openraft-0.10.2/src/core/raft_core.rs:1224-1256`, `:2973-3001`;
  `openraft-0.10.2/src/core/sm/worker.rs:65-100`.)
- **V-2 (heartbeats are independent).** Heartbeats are emitted by dedicated
  heartbeat worker tasks under `openraft-0.10.2/src/core/heartbeat/`,
  independent of both the apply submission and the state-machine worker, so on
  a leader the apply duration does not delay heartbeat emission.
- **V-3 (hiqlite applies on a dedicated OS thread).** hiqlite runs the SQLite
  apply on a dedicated thread: `spawn_external_writer` does `thread::spawn`
  with `ThreadPriority::Max`, fed by a `flume::bounded(1)` request channel; the
  async worker sends `WriterRequest::Apply` and awaits the ack. The heavy
  SQLite work therefore executes off the tokio runtime and cannot starve the
  executor that runs RaftCore and the network and heartbeat tasks.
  (`hiqlite-0.17.0/src/external_state_machine.rs:1590-1620`.)

INFERRED from V-1 to V-3: a single slow apply (a few hundred milliseconds, or
a multi-second apply) does not delay the node's heartbeats or its responses to
them, and on its own will not start an election. A follower keeps resetting its
election timer on incoming `AppendEntries`; the leader keeps heart-beating. The
visible cost of a slow apply is read-visibility and commit latency and
replication lag, not loss of leadership.

## 6. The one coupling path

VERIFIED: the RaftCore-to-worker command channel is bounded by default.
openraft's `Config.state_machine_channel_size` defaults to 1024, and
`enable_unbounded_state_machine_buffer` defaults to false; hiqlite uses the
default `raft_config` with no override. When that channel fills,
`send_sm_command` applies backpressure to RaftCore, and during that await
RaftCore keeps draining notifications and watches shutdown but does NOT service
new inbound `AppendEntries` or `Vote`.
(`openraft-0.10.2/src/config/config.rs:367-390`;
`openraft-0.10.2/src/core/raft_core.rs:3005-3041`.)

INFERRED: to reach that state, about 1024 apply commands must queue un-drained
while the writer thread is effectively frozen, and the worker merges queued
applies before this bound bites. That is a sustained, massive write backlog
against a near-stalled writer, not one slow apply. Only in that pathological
overload could RaftCore be parked long enough to miss RPCs and let an election
start. The B-1 budget keeps a consumer far from it.

## 7. Acceptance criteria

- **AC-1.** This spec enforces no runtime acceptance. It is advisory: there is
  no command the chassis runs that passes or fails on apply time (see B-2,
  FR-002, and `## Verification`).

## 8. Out of scope

- Any enforced apply-time limit, cancellation, or timeout in the store: the
  chassis has none and this spec adds none.
- How a write's size is bounded: a separate concern in the store domain, not
  this spec. This spec is only about apply time and liveness.
- hiqlite or openraft tuning knobs (heartbeat interval, election timeout,
  channel sizes): named here only as the context B-1 sits inside, not changed.
- Any multi-apply or snapshot-install latency question; this spec is about one
  committed statement's apply.

## 9. Resolved decisions

- **D-1 (2026-12-23, build decision; its own spec).** Recorded as its own
  short spec rather than folded into an existing store spec, for two reasons:
  apply TIME and liveness guidance is a distinct concern from how a write's
  size is bounded, and this is release-neutral guidance that owns a design note
  rather than code and enforces nothing. It reads as a `thesis`-kind doc with
  `implementation: n-a`, depends only on the two store specs whose apply path
  it describes, and owns one consumer-facing note.
- **D-2 (2026-12-23, build decision; verified versus inferred).** Section 5 and
  section 6 separate what was read from the pinned source (file and line cited)
  from what is inferred from it. The inference is only that an off-core,
  dedicated-thread apply with a 1024-deep bounded submit channel cannot, for a
  single slow apply, delay heartbeats or elections; the overload regime in
  section 6 is the stated exception.
- **D-3 (2026-12-23, build decision; release-neutral).** No release waits on
  this spec: it adds no code and no acceptance the chassis enforces, so it can
  land on its own at any time.

## Verification

This spec has no observable command. It is advisory guidance (B-1, AC-1) and
the chassis enforces no apply wall-time (B-2, FR-002). Its verifiable content
is the source reading in section 5 and section 6, which is re-verified against
the cited `openraft` and `hiqlite` locations whenever the workspace bumps
either crate (FR-003).
