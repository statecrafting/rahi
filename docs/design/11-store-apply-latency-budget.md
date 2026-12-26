# Store apply-latency budget (consumer guidance)

Governing spec: `specs/069-store-apply-latency-budget`. This note is the
consumer-facing summary; the spec carries the full statement, the verified
source facts and the one coupling path.

A consumer that writes through the chassis store decides how long each
committed statement takes to apply to the embedded SQLite state machine.

- **Budget.** Keep any single committed statement's apply well within the Raft
  election timeout (hiqlite defaults: heartbeat 100 ms, election timeout 250 to
  500 ms), and target under 100 ms. An apply that approaches the election
  timeout is a statement to split or redesign.
- **Why a slow apply does not cost leadership.** In openraft 0.10.2 the apply
  runs off the Raft core task in a separate state-machine worker, heartbeats
  come from independent workers, and hiqlite runs the SQLite apply on a
  dedicated OS thread, so a single slow apply does not delay heartbeats or
  their responses and will not start an election on its own.
- **The one overload path.** The core-to-worker command channel is bounded
  (default 1024). Only a sustained backlog of about that many un-drained
  applies against a near-frozen writer could park the core and let an election
  start. The budget keeps a consumer far from it.
- **What the chassis enforces.** Not apply time: nothing in the store times out
  or cancels a slow apply. This budget is guidance a consumer designs to, not a
  limit the store checks.
