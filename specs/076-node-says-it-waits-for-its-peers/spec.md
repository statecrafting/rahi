---
id: "076-node-says-it-waits-for-its-peers"
title: "A node that waits for its cluster says so: one line after ten seconds and every thirty after, naming the time waited, what is known of the reason and the peers it was given"
status: approved
kind: feature
domain: store
created: "2026-12-31"
authors: ["Bartek Kus"]
implementation: complete
risk: low
wave: 3
depends_on:
  - "011-store-hiqlite"
  - "032-cluster-topology"
  - "048-store-clean-shutdown"
summary: >
  `Store::open` waits until both of the node's Raft groups have a leader, with
  no limit and without a word. In a cluster whose other nodes are down or
  unreachable, the process then looks hung: it does not listen yet, so
  `/healthz` and `/readyz` do not answer, and its log says nothing. This spec
  makes an open that takes long say so on standard error, at a slow and fixed
  pace, with the other nodes it was given, and say when it is over. The wait
  itself does not change: it has no limit, and nothing exits that did not exit
  before.
extends:
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/lib.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
establishes:
  - "crates/rahi-store/src/peer_wait.rs"
  - "crates/rahi-store/tests/peer_wait.rs"
---

# 076: A node that waits for its cluster says so

## 1. Purpose

A node of a three-node cluster cannot serve before its Raft groups have a
leader, and that takes a second node. `Store::open` therefore waits, and it is
right to wait: nodes start in any order. But the wait is silent. hiqlite
reports it to its `tracing` target, and the cell installs its subscriber only
after the store is open, so those lines go nowhere. An operator sees a process
that runs, listens on nothing and says nothing, and cannot tell a missing peer
from a wrong address or a hang.

The wait is nearly always inside hiqlite's own start (0.17.0), which has not
returned a client yet: a node that never joined asks the others to let it join,
and a member that comes back waits there for each group's leader. Only then come
the two health waits `Store::open` itself makes. The start also replays the
node's own log, which can take long on a single voter too.

On Kubernetes the startup probe ends such a pod after ninety seconds (032 B-4),
and the restarted pod waits again, just as silently. Elsewhere the wait has no
end at all.

## 2. Territory

One new private module of `rahi-store`, `peer_wait.rs`, through which
`Store::open` awaits hiqlite's start and the two health waits; its tests; and a
paragraph in `deploy/README.md`. It adds no dependency, no setting and no
public item.

## 3. Behavior

- **B-1 (a long open says so).** `Store::open` writes one line to standard
  error when it has taken ten seconds since it began to start the node, and one
  every thirty seconds after that. The pace runs over the whole open, not over
  each wait. The line names this node's id, the time so far, what the open is
  at, and the Raft and API addresses of the other nodes in the configuration.
- **B-2 (it says when the wait is over).** An open that wrote a line under B-1
  writes one more when both groups are healthy, with the time it took. An open
  within ten seconds writes nothing, so an ordinary start is as quiet as
  before. An open that fails returns its error, as before.
- **B-3 (it claims only what it knows).** During hiqlite's start no reason is
  available, so the line says that the node replays its own log or waits for
  the other nodes. In a health wait the line names the group (`database` or
  `cache`) and hiqlite's reason. The peers are listed as configured: the line
  does not say which of them is down, because the node does not know. A single
  voter has no peers, and its line says so.
- **B-4 (nothing else changes).** The waits keep having no limit, and the
  process does not exit because of them. Their order, what `Store::open`
  returns, that it can run on a spawned task, and every exit code stay as they
  are. The lines hold no secret: ids, addresses, durations and hiqlite's reason.

## 4. Functional requirements

- **FR-001.** The pace and the text live in one type that takes the waits as
  futures and the output as a function, so a test drives them on tokio's paused
  clock without a store.
- **FR-002.** hiqlite is asked for its reason only when a line is due.
- **FR-003.** `deploy/README.md` shows the line, says what to check for it (the
  other pods, their addresses, a network policy between them), and says that
  the startup probe restarts a pod that waits longer than its budget.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-store --locked --lib peer_wait` passes: no
  line for an open of nine seconds; lines at ten, forty and seventy across the
  three waits; the closing line with the duration; the single voter's wording;
  no secret in any line (B-1 to B-4).
- **AC-2.** `cargo test -p rahi-store --locked --test peer_wait` passes. One
  node of a new cluster of three, started alone, writes the line and goes on
  waiting; when the other two start, all three open and it writes its closing
  line. The same node, a member by then, started alone again, writes the line;
  when a second member starts, both open.
- **AC-3.** A single voter that opens at once writes no line of this spec, and
  `cargo test -p rahi-store --locked` passes.

## 6. Out of scope

- A limit on the wait, or an exit after one (D-1).
- `Store::connect` and `Store::attach`, which start no node.
- Answering `/healthz` while the store is still opening, which would change the
  boot order.
- Rauthy's own cluster, which reports its waiting itself.

## 7. Resolved decisions

- **D-1 (2026-12-31, owner decision; no limit).** A default
  limit would turn a slow start into an exit: three nodes that are started by
  hand, or one that waits out a long repair of the others, are correct today
  and would then fail. Kubernetes already has its own limit in the startup
  probe. hiqlite offers a timeout for the two health waits but none for its
  start, where the time is spent; giving up there would leave a half-started
  node behind in the process. Rejected: a limit by default. Left open: a limit
  an operator sets, once somebody needs it.
- **D-2 (2026-12-31, drafted; standard error, not `tracing`).** No subscriber
  exists at this point of a boot, which is why hiqlite's own line is lost.
  `rahi-store` already writes its shutdown warnings to standard error.
  Rejected: installing the subscriber before the store opens, which moves a
  step of the boot order for one message.

- **D-3 (2026-12-31, the build; the start is watched too).** The first draft
  watched only the two health waits, with hiqlite's reason in every line. The
  build found that a missing peer is waited for inside hiqlite's start, so that
  draft would have stayed silent in the case it was written for. The start is
  now the first thing watched, with a line that admits it has no reason.
  Rejected: carrying hiqlite's own log lines to standard error, which needs the
  subscriber D-2 leaves where it is.

- **D-4 (2026-12-31, owner decision; a group that has stopped for good is still
  waited for).** A Raft group that has stopped, for example on a storage error,
  also has no leader, and the open then waits without end. The line shows
  hiqlite's reason only if that happens in a health wait; inside the start it
  shows only that the node still waits. Rejected here: ending the open with
  exit 3, which is a change of behavior and not of what is said. It would be a
  spec of its own.

## Verification

```verify:cli
cargo test -p rahi-store --locked --lib peer_wait
cargo test -p rahi-store --locked --test peer_wait
cargo test -p rahi-store --locked
cargo clippy -p rahi-store --all-targets --locked -- -D warnings
```
