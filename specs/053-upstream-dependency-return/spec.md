---
id: "053-upstream-dependency-return"
title: "Upstream dependency return: the cell builds on the registry release of upstream hiqlite 0.17.0 and runs the upstream Rauthy 0.38.2 image, with no fork, patch section or vendored copy left in the tree, and refuses a volume a patched-dependency release wrote instead of crossing it"
status: approved
kind: feature
domain: ops
created: "2026-11-30"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "011-store-hiqlite"
  - "012-store-coordination"
  - "020-edge-server"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "032-cluster-topology"
  - "037-identity-recovery-and-live-proof"
  - "039-release-and-out-of-tree-packaging"
  - "040-runtime-identity-and-binding-surface"
  - "043-patched-dependency-adoption"
  - "044-n3-split-composition"
  - "045-store-receipts-and-work-claims"
  - "048-store-clean-shutdown"
amends: ["010-workspace-and-core-types", "011-store-hiqlite", "012-store-coordination", "030-operational-verbs", "031-single-container-packaging", "032-cluster-topology", "039-release-and-out-of-tree-packaging", "040-runtime-identity-and-binding-surface", "043-patched-dependency-adoption", "044-n3-split-composition", "045-store-receipts-and-work-claims", "048-store-clean-shutdown"]
summary: >
  Spec 043 D-1 suspended 011 B-6 ("the released crate from the registry,
  never a fork or a patch") for two downstream artifacts, hiqlite-patched
  0.15.0-patched.3 and rauthy-patched 0.36.2-patched.3, because the repairs
  rahi needed were unreleased upstream. On 2026-11-30 upstream published
  hiqlite 0.17.0 to crates.io and Rauthy v0.38.0 (built on it), carrying
  the lock-handler fix, the startup-replay gate and the replay-done probes
  the forks existed for; Rauthy v0.38.2 (2026-12-06), still on hiqlite
  0.17.0, is the patch level this spec pins (D-15). This spec ends the
  exception: it pins exactly hiqlite 0.17.0 and Rauthy 0.38.2, removes every fork reference, patch section and
  vendored copy, and adapts the chassis to the upstream APIs that changed.
  It carries no crossing: the owner retired compatibility with the volumes
  the patched builds wrote (D-13), so this release starts only on a fresh
  volume or one it wrote itself, and refuses a patched-era volume before it
  opens any store or starts Rauthy. It also states what upstream changed underneath the chassis: a node that
  stops without a shutdown is refused until an operator recovers it (B-14),
  a lease's server-side expiry now follows its holder's heartbeat, which
  rahi bounds with a holder-side deadline (B-15), and every acknowledged
  write's log entry is on disk before the answer, in both stores (B-16).
establishes:
  - "crates/rahi-cli/tests/patched_volume_refused.rs"
  - "crates/rahi-cli/tests/unclean_stop.rs"
  - "crates/rahi-store/tests/replay.rs"
extends:
  - { spec: "010-workspace-and-core-types", unit: "Cargo.toml", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "deny.toml", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/error.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/query.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/Cargo.toml", nature: amending }
  - { spec: "012-store-coordination", unit: "crates/rahi-store/src/notify.rs", nature: amending }
  - { spec: "012-store-coordination", unit: "crates/rahi-store/src/lock.rs", nature: amending }
  - { spec: "012-store-coordination", unit: "crates/rahi-store/tests/lock.rs", nature: amending }
  - { spec: "045-store-receipts-and-work-claims", unit: "crates/rahi-store/tests/receipt_recovery.rs", nature: amending }
  - { spec: "048-store-clean-shutdown", unit: "crates/rahi-store/src/lifecycle.rs", nature: amending }
  - { spec: "048-store-clean-shutdown", unit: "crates/rahi-store/tests/lifecycle.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-cli/tests/stop_outcome.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-cli/tests/terminal.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-cli/tests/stop_fixture/mod.rs", nature: amending }
  - { spec: "047-managed-service-lifecycle", unit: "crates/rahi-cli/tests/stop_budget.rs", nature: amending }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/tests/blob.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/rauthy_api.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "docker/Dockerfile", nature: amending }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "docker/runtime.Dockerfile", nature: amending }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "CHANGELOG.md", nature: additive }
  - { spec: "040-runtime-identity-and-binding-surface", unit: "crates/rahi-ops/src/binding.rs", nature: amending }
  - { spec: "040-runtime-identity-and-binding-surface", unit: "crates/rahi-cli/tests/binding.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-ops/src/cell_lock.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-ops/src/upgrade.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-ops/tests/upgrade.rs", nature: amending }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-store/tests/dependency_identity.rs", nature: amending }
  - { spec: "037-identity-recovery-and-live-proof", unit: ".github/workflows/live.yml", nature: amending }
  - { spec: "044-n3-split-composition", unit: "deploy/n3-split/", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: amending }
  - { spec: "047-managed-service-lifecycle", unit: "crates/rahi-cli/tests/service_fixture/mod.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/rauthy.env.template", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/common/mod.rs", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: "crates/rahi-ops/src/rauthy_session.rs", nature: amending }
references:
  - { unit: { kind: file, path: "specs/043-patched-dependency-adoption/spec.md" }, role: context }
  - { unit: { kind: directory, path: "docs/design/evidence/053-probes" }, role: context }
---

# 053: Upstream dependency return

## 1. Purpose

011 B-6 and 037 section 6 say rahi consumes the released hiqlite from the
registry and released Rauthy, never a fork or a patch. 043 D-1 suspended
that rule for exactly two downstream artifacts and said "a later version
is its own governed adoption". This spec is that adoption, and its target
is upstream itself: the exception closes, and the rule 011 B-6 states holds
again without qualification.

What made the forks necessary is now released upstream:

| Fork repair rahi depended on | Upstream release that carries it |
|---|---|
| lock-handler panic after a TTL takeover (upstream #352, 011 D-12) | hiqlite 0.17.0, and distributed locks change state only through the Raft log (#446) |
| readiness after crash recovery, `Error::Recovering` (043 D-15) | hiqlite 0.17.0: the startup replay gate, `Client::is_startup_replay_done_db/cache()` (#458), `Error::Unavailable` |
| terminal node failure, `Error::NodeFailed` (043 B-7) | hiqlite 0.17.0: `Error::RaftErrorFatalDb` / `RaftErrorFatalCache` |
| the 0.14 cache move-aside (`HQL_CACHE_LEGACY_MOVE_ASIDE`, 043 B-3) | no longer needed: 0.17.0 drops incompatible cache data itself on first start |
| Rauthy built on the repaired hiqlite | Rauthy v0.38.0, built on hiqlite 0.17.0; pinned at its patch release v0.38.2 (D-15) |

The return is not a version bump. hiqlite 0.17.0 and Rauthy 0.38.0 are
one-way upgrades with no downgrade and no rolling upgrade, and both name a
minimum version a volume must have been started on first. This spec says
what the chassis changes and what it removes. It does not carry a volume a
patched release wrote across: the patched releases were the proof of
concept rahi now leaves, and the owner retired compatibility with their
volumes (D-13). Such a volume is refused, whole, before anything opens it.

## 2. Territory

The workspace dependency declaration and supply-chain policy (010,
amending); the store's node configuration, error mapping, row mapping,
health and notify (011, 012, amending); the readiness probe the CLI and the
supervisor send to Rauthy and the environment they render for it (030, 031,
amending); both Dockerfiles' Rauthy pin and the N=3 split's image (031,
039, 044, amending); the binding surface's dependency identity list (040,
amending); 043's dependency-identity test, cell lock, transition verb and
live upgrade leg, and the live workflow's upgrade job (043, 037, amending); the operator README (032, amending); the
lease's documented contract and its tests (012, 045, amending); the
unclean-stop refusal at open and its tests (048, 043, amending); the log
sync mode of both stores (044, amending; B-16); two new
tests, the patched-era refusal
(`crates/rahi-cli/tests/patched_volume_refused.rs`) and the unclean stop
(`crates/rahi-cli/tests/unclean_stop.rs`). The probes behind
B-5, B-14, B-15 and D-4 are in `docs/design/evidence/053-probes/`.

## 3. Behavior

### Identities

- **B-1 (hiqlite).** The workspace declares `hiqlite = { version =
  "=0.17.0", default-features = false, features = ["sqlite", "cache",
  "counters", "dlock", "macros", "ring", "backup", "s3"] }`. `Cargo.lock`
  resolves `hiqlite`, `hiqlite-wal` and `hiqlite-derive` at exactly
  `0.17.0` from crates.io with the checksums D-n records at build, for
  `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` alike. No
  package whose name ends in `-patched` and no git source for any hiqlite
  crate appears in the lock file. The version stays exact until a later
  governed change moves it.
- **B-2 (Rauthy).** Both Dockerfiles, `deploy/n3-split/rauthy.yaml` and
  the binding surface carry the identical reference
  `ghcr.io/sebadob/rauthy:0.38.2@sha256:a26b74e0df2d2f0c831f4c2e206dfc60071fec73deeff1e66d8759569e87d62d`
  (the multi-architecture index digest, read 2026-12-06; D-15). The image
  build asserts `rauthy --version` prints `rauthy 0.38.2` and that
  `/usr/local/bin/rauthy` hashes to the per-platform value recorded at
  build.
- **B-3 (no fork, no patch, no vendored copy).** After this spec the tree
  holds no `[patch]` section naming any dependency, no `deny.toml`
  allow-git entry for hiqlite or Rauthy, no vendored source of either, and
  no reference to `hiqlite-patched`, `hiqlite-wal-patched`,
  `hiqlite-derive-patched`, `bartekus/hiqlite`, `bartekus/rauthy` or
  `rauthy-patched` outside history (specs, `CHANGELOG.md` entries for past
  releases, `docs/design/`). A test enforces it over the manifest, the lock
  file and the packaging and deploy trees (FR-003).

### Adapting to the upstream APIs

- **B-4 (error mapping).** `rahi-store` maps `RaftErrorFatalDb` and
  `RaftErrorFatalCache` to the terminal error 043 B-7 defines, and
  `Error::Unavailable` to the retryable "recovering" error 043 D-15
  defines. 043 B-7's consequences (`/readyz` fails, ordinary stop, stop
  reason `storage_terminal`, exit `3`) are unchanged.
- **B-5 (recovering is read, not inferred).** 043 D-15's contract holds
  with a new source. Store health reads `is_startup_replay_done_db()` and
  `is_startup_replay_done_cache()` first: `Ok(false)` from either answers
  "recovering" whatever `is_healthy_*` says, because a replaying node can
  already know its leader. Otherwise `is_healthy_db()` and
  `is_healthy_cache()` decide between healthy and down. An attached
  remote client, which has no local replay, answers `Err` and the health
  checks decide alone. The cell accepts no work before replay completes
  (FR-005).
- **B-6 (the rest of the surface).** `query_consistent` names
  `ReadPolicy::ReadIndex`, the strong path 011 already required; the cache
  enum derives `CacheVariants` (identified by variant name, so `Cache::Kv`
  is never renamed); owned rows deserialize from upstream's
  column-name-keyed shape; the local backup retention is a `Duration`;
  `S3Config` construction is awaited; and the CLI's verb futures are boxed
  so no binary that calls `rahi_cli::run` needs a `recursion_limit`.
- **B-7 (notify stays local).** Upstream has no `listen_notify_local`; its
  `listen_notify` delivers through the cache group and adds a `/listen`
  WebSocket route to hiqlite's API port. 012 B-3 requires local delivery and
  011 B-6 forbids a second egress path. rahi-store therefore builds hiqlite
  without `listen_notify` and implements 012 B-3's `notify`/`listen` over an
  in-process broadcast owned by the store handle, with `Envelope`
  unchanged. Proposal P-1 is the alternative.
- **B-8 (Rauthy readiness).** Upstream defines `/auth/v1/ready` as "the API
  is up" and `/auth/v1/health` as the storage-aware answer, and declined a
  storage-aware `/ready`. Every readiness read rahi makes of Rauthy (the
  supervisor's wait, `serve`'s dependency in 044 B-6, the ops client)
  probes `GET /auth/v1/health`, unauthenticated. The supervisor renders
  `HEALTH_CHECK_DELAY` as the smallest value Rauthy 0.38.2 accepts, so
  `/health` does not answer 200 by default during its first thirty
  seconds; the value is measured and recorded at build.
- **B-9 (Rauthy's environment).** Every variable the supervisor and
  `first-boot` render is checked against Rauthy 0.38.2's configuration
  reference. `DEVICE_GRANT_REFRESH_TOKEN_LIFETIME` is rendered with its
  unit (`"{h}h"`): Rauthy 0.37.2 and 0.38.0 read a duration from the
  environment by its last character and panic on a bare number ("Invalid
  unit for Duration value"), which is what rahi 0.7.1's rendering makes
  them do on any cell that declares a native client (D-4).
  `HQL_CACHE_LEGACY_MOVE_ASIDE` is never rendered for Rauthy, and its
  presence in rahi's own environment stays a startup error, now naming
  this spec. 043 B-3's refusal of `HQL_DANGER_RAFT_STATE_RESET` and
  `HQL_BACKUP_RESTORE` in rahi's own environment stands.

### A patched-era volume

- **B-10 (a patched-era volume is refused).** A volume a rahi release
  before this one wrote (rahi 0.7.x and older, on `hiqlite-patched` and
  Rauthy `0.36.2-patched.3` or earlier) is not supported (D-13). Every
  store-opening verb, `serve`, `supervise` and `first-boot` included,
  refuses it with exit `2` before it opens either store or starts Rauthy,
  with a message that names this spec, says the volume was written by a
  patched-dependency release, and says this release starts only on a
  fresh volume. The volume is left exactly as found. A patched-era volume is
  one that holds an app store, a Rauthy store, 043's fence or 043's
  transition record and was not first started by this release or a later
  one; the durable mark this release leaves on a volume it creates, and
  the exact test, are recorded as D-n at build. The refusal is required,
  not a courtesy: Rauthy 0.38.0 started on a store the patched build wrote
  does not refuse it, it aborts on an impossible allocation (D-4).
- **B-11 (no crossing).** This release carries no crossing verb, no
  bundled Rauthy 0.37.2 and no migration of either store. An operator who
  needs a patched-era volume's data keeps running the release that wrote
  it; moving that data elsewhere is outside rahi. The production
  `statecraft` cell (D-8) is not crossed: moving it to this release is the
  owner's act, on a fresh volume.
- **B-12 (043's 0.14 transition).** `rahi upgrade-cache` crossed 0.14 to
  0.15 and its step T3 opens the node with the running binary, which is now
  0.17.0, the direct jump hiqlite forbids. It is retired from this release:
  the verb parses and answers exit `2` naming the last release that carries
  it (P-4). `docker/upgrade-live.sh` and the live workflow's upgrade job,
  which start a v0.2.0 cell and cross it with the change under test, are
  removed with it; nothing they exercised exists in this release.
- **B-13 (N=3).** hiqlite 0.17.0 and Rauthy 0.38.x allow no rolling
  upgrade, and B-10 refuses a patched-era volume in every pod. A split cell
  (044) on this release starts on fresh volumes; `deploy/README.md` states
  it. Rauthy's
  learner marker moves from `HQL_LEARNER_ONLY` to the node line, and
  `HQL_INIT_REQUIRE_PEERS` is left at its default unless D-n records
  otherwise. Qualification scope is both topologies (D-1).

### Unclean stop

- **B-14 (a stop no handler sees).** 048 removes every cause of hiqlite's
  unclean-stop marker (`<store>/state_machine/lock`) that a process can
  handle; a `kill -9`, an out-of-memory kill or a power loss still leaves
  it. What happens next, on hiqlite 0.17.0 as this spec builds it
  (`auto-heal` off, 048 D-3), reproduced by D-2:
  - **It does not recover unattended.** hiqlite 0.17.0 without `auto-heal`
    panics inside `start_node*` on the marker ("Node did not shut down
    gracefully - needs manual interaction"). `Store::open` therefore checks
    for the marker before it starts the node and refuses with exit `3`, a
    message naming the store, the marker and 048 B-8, and the marker left
    in place. Every store-opening verb inherits the refusal; `serve` and
    `supervise` record it as the boot's stop reason (043 B-10).
  - **The operator procedure is 048 B-8, unchanged.** With no process on
    the volume (the container stopped; for N=3 the one pod's StatefulSet
    scaled so that pod is gone): move `<data>/app-store/state_machine/db`
    and `<data>/app-store/state_machine/lock` aside, keeping both as
    evidence, and start the cell. hiqlite restores the latest snapshot and
    replays its own committed log into a new database. Restoring a backup
    (030) remains the alternative. `deploy/README.md` carries the procedure
    for the container and the split topology.
  - **What it preserves.** Every write acknowledged before a `kill -9`
    survives the procedure (D-2: five kills during committing writes, none
    lost; the hiqlite probe: every acknowledged write at a snapshot
    boundary, mid-interval and before any snapshot). A denial is not an
    acknowledged write: 035 B-4 answers `403` before the append and its
    promise excludes SIGKILL, and that is unchanged.
  - **Readiness during the replay.** The rebuilt node reports
    `is_healthy_db` before its startup replay has applied the log: an
    ungated read held 21 to 29 of 30 acknowledged rows in six of seven
    pre-snapshot runs (D-2). B-5's replay latch is what keeps `/readyz` at
    503 `recovering` and the store refusing work through that window; it is
    required, not defensive.
  - **Power loss is not reproduced.** A `kill -9` leaves the page cache
    intact, so it cannot show what a power loss loses. B-16 is what bounds
    that loss: every acknowledged write's log entry is on disk before the
    answer. Nothing here is tested beyond `kill -9`.
  - The edge's per-client rate counters live in the cache group, which the
    procedure does not touch, so a burst counted before the kill still
    counts for up to its window after recovery.

### Leases

- **B-15 (a lease is bounded by its holder, not by the server).**
  hiqlite 0.17.0 routes locks through the Raft log (#446) and keeps a held
  lock alive with a heartbeat its client sends every 3 seconds (500 ms in a
  build with `debug_assertions`). The server no longer expires a live
  holder: a holder whose runtime heartbeats keeps the key however long it
  runs, including a holder whose own task has hung (D-3, D-7). The server
  expires a lease only when its heartbeat stops (the process died, or it
  lost the leader): after `LOCK_VALID_SECONDS` (10 s; 2 s with
  `debug_assertions`) plus the leader's one-second sweep, and a waiter
  already queued for the key is then woken. The defect 045 D-22 measured, a
  queued waiter never woken after a restart, is gone. Fencing (012 B-2) is
  unchanged and still the safety mechanism: a holder that lost its lease
  has its later writes refused by `fenced_txn`. What rahi does over it:
  - **The holder-side deadline.** Every `Lease` releases its key at a
    deadline of `LEASE_TTL_SECONDS` (10 s) after it was acquired, whether
    or not its holder is finished, hung or still heartbeating. A watchdog
    task owned by the `Lease` takes hiqlite's `Lock` out of the handle and
    drops it at the deadline; hiqlite's `Drop` stops the heartbeat and then
    releases, so a waiter queued for the key is granted it at once (D-7: 4.00
    s for a 4 s deadline, debug and release) and mints a strictly greater
    token, and the hung holder's next `fenced_txn` is refused with
    `Conflict`. `Lease::release` and `Drop` before the deadline cancel the
    watchdog. The deadline is a constant, not a parameter, and a lease is
    not renewed (D-7 says why).
  - **What that keeps true.** 012 B-1's bound ("ten seconds, not
    configurable, not renewable") holds for every live holder, now enforced
    by the holder rather than the server, and 045 D-5's reason a work claim
    is an application row ("a ten-second, non-renewable lease") holds
    unchanged; work.rs's critical sections were written to fit it. What
    changes is the dead-holder bound: a holder whose process died frees the
    key after `LOCK_VALID_SECONDS` plus the sweep (D-3: 10.99 s release,
    2.99 s debug), and 045 D-22's wait after a restart becomes that window.
    012 and 045 are amended only there.
  - `Lease::is_held()` is added, answering hiqlite's `Lock::is_locked()`
    and false once the deadline has passed, so a long-running holder stops
    early rather than learning it only from a `Conflict`.
  - **An abandoned ask.** A `lock()` future dropped while it is queued (a
    caller's timeout, or an HTTP request whose client went away, through
    015's `Governed::lease`) leaves its claim in hiqlite's queue; when the
    key is next released that claim is granted, nobody heartbeats it, and
    the next real waiter waits one full lease window (D-7: 11.78 s release,
    2.78 s debug, against 0.65 ms with no abandoned ask). `StoreHandle::lease`
    therefore acquires on a task of its own, so dropping the caller's
    future does not abandon the ask, and a lock that task is granted after
    its caller has gone is released at once.

### Log durability

- **B-16 (an acknowledged write is on disk).** hiqlite 0.17.0 offers three
  log sync modes (`hiqlite_wal::LogSync`): `Immediate` flushes the WAL with
  a blocking `msync(MS_SYNC)` before it calls back openraft, and openraft
  commits, so answers the client, only on that callback; `ImmediateAsync`
  calls back after starting the writeback, and `IntervalMillis(n)` before
  any flush, leaving it to a ticker. Only `Immediate` acknowledges after
  the entry is on disk (D-6). rahi uses `Immediate` for both stores at every
  topology:
  - `rahi-store` sets `wal_sync` to `LogSync::Immediate` for a single voter
    as well as a cluster, which amends 044 D-11's single-voter
    `ImmediateAsync`.
  - The supervisor and `first-boot` render `HQL_LOG_SYNC=immediate` for
    Rauthy. hiqlite 0.17.0 reads that variable (Rauthy 0.38.2 through its
    config's `log_sync`/`HQL_LOG_SYNC`), which closes 044's recorded limit
    that Rauthy's cluster kept `ImmediateAsync` because no release read the
    setting. Without it Rauthy 0.38.2 would run hiqlite's default,
    `IntervalMillis(200)`, weaker than the patched build's.
  - Why: rahi's promise is the acknowledged write: a ledgered decision, a
    receipt, a claim. A power loss under `ImmediateAsync` can lose what the
    caller was told is recorded; 048 B-8's replay then rebuilds a smaller
    truth and nothing says so. The price is real on the target volume
    class (D-6): on an `hcloud-volumes` claim a sequential write's median
    rises from about 0.4 ms to 4.3 ms and its mean from 1.2 ms to 6 to
    8 ms, so a single writer drops from about 800 to about 150 writes a
    second. rahi pays it: a write rate that needs more is a sizing
    question, and a lost acknowledged decision is not one an operator can
    see or repair.
  - What it does not claim: a device or hypervisor that acknowledges a
    flush it has not persisted is outside rahi's reach, and the SQLite
    state machine is rebuilt from snapshot and log (B-14), not synced per
    write.

## 4. Functional requirements

- **FR-001.** The workspace manifest and lock file satisfy B-1; the
  `deny.toml` exceptions that existed only for the patched or git-pinned
  hiqlite are removed, and `cargo deny check` passes.
- **FR-002.** Every image reference, version assertion and binary hash of
  B-2 is identical across `docker/Dockerfile`, `docker/runtime.Dockerfile`,
  `deploy/n3-split/rauthy.yaml`, `crates/rahi-ops/src/binding.rs` and
  `crates/rahi-cli/tests/binding.rs`. No Rauthy other than B-2's appears
  in any of them.
- **FR-003.** `crates/rahi-store/tests/dependency_identity.rs` asserts B-1
  (names, versions, checksums, registry source, both targets) and B-3 (no
  `[patch]`, no fork name in the manifest, lock file, `docker/` and
  `deploy/`).
- **FR-004.** Unit tests pin B-4's classification: a fatal Raft error is
  terminal and not recovering; `Unavailable` is recovering and not
  terminal; both exit `3`.
- **FR-005.** A store test opens a node over a log with committed but
  unapplied entries and observes "recovering" from health, and no accepted
  write, until replay completes; `/readyz` answers 503 `recovering` over
  the same window.
- **FR-006.** 012's notify tests pass over the in-process implementation,
  and no hiqlite route named `/listen` is reachable on the store's API
  port.
- **FR-007.** The supervisor and the ops client probe `/auth/v1/health`;
  a test with a stub Rauthy that answers 200 on `/ready` and 503 on
  `/health` holds the cell unready.
- **FR-008.** `patched_volume_refused.rs` drives B-10 against volume
  fixtures shaped as rahi 0.7.x leaves them (an app store, a Rauthy store,
  043's fence and its transition record, each alone and together): `serve`,
  `supervise`, `first-boot` and every other store-opening verb exit `2`
  with B-10's message, no store is opened, no Rauthy process starts (a
  stub Rauthy records whether it was ever executed), and the volume's tree
  and file contents are unchanged; a fresh volume, and one this release
  created and stopped, start.
- **FR-009.** `docker/upgrade-live.sh` and the live workflow's upgrade job
  are removed (B-12); the live workflow's suite runs against B-2's Rauthy.
- **FR-010.** `crates/rahi-cli/tests/unclean_stop.rs` SIGKILLs `serve`
  while acknowledged writes commit, in at least five runs at different
  points, and asserts: the next boot exits `3`, names the unclean stop and
  048 B-8, and leaves the marker; after B-8's procedure the next boot is
  ready and holds every acknowledged write; `ledger verify` passes.
  048's lifecycle tests and 043's `stop_outcome.rs` expect this refusal in
  place of the fork's error.
- **FR-011.** `crates/rahi-store/tests/lock.rs` replaces the TTL takeover
  with B-15's cases: a holder whose task hangs while its runtime heartbeats
  loses the key at the deadline, a waiter queued before it is granted the
  key within one second of the deadline with a strictly greater token,
  the hung holder's `is_held()` is false and its next `fenced_txn` returns
  `Conflict`; a holder that releases before the deadline hands over at
  once and its watchdog does not fire later; a holder whose process is
  killed is superseded within `LOCK_VALID_SECONDS` plus the sweep plus one
  second; a `lease` future dropped while queued does not delay the next
  waiter past one second after the release. `receipt_recovery.rs` waits
  the debug-build window, not `LEASE_TTL_SECONDS`.
- **FR-012.** A `rahi-store` unit test asserts `wal_sync` is
  `LogSync::Immediate` for one, two and three peers; a `rahi-ops` test
  asserts the rendered Rauthy environment carries `HQL_LOG_SYNC=immediate`.

## 5. Acceptance criteria

- **AC-1.** `cargo test --workspace --locked` passes on the pinned
  toolchain with B-1's dependency set.
- **AC-2.** `cargo test -p rahi-store --locked --test dependency_identity`
  passes, and `grep -rn -E 'hiqlite-patched|rauthy-patched|bartekus/(hiqlite|rauthy)'
  Cargo.toml Cargo.lock deny.toml docker deploy crates` finds nothing.
- **AC-3.** `cargo test -p rahi-cli --locked --test patched_volume_refused`
  passes.
- **AC-4.** The live workflow, without its upgrade job (FR-009), is green
  against B-2's Rauthy on the PR that flips this spec `complete`.
- **AC-5.** `make ci` passes and `cargo deny check` reports no hiqlite or
  Rauthy exception.
- **AC-6.** `cargo test -p rahi-cli --locked --test unclean_stop` passes.
- **AC-7.** `cargo test -p rahi-store --locked --test lock` passes with
  FR-011's cases.
- **AC-8.** FR-012's tests pass.

## 6. Out of scope

- Any change to hiqlite or Rauthy themselves. rahi authors no change to
  either and maintains no fork; a defect found upstream is reported
  upstream and waited for, or the move is held, never patched locally.
- The Rust toolchain pin. hiqlite 0.17.0 declares `rust-version = 1.95.0`
  and the workspace builds on the pinned 1.96.0; the move to 1.100.1 is a
  separate 010 change.
- Re-validating spec 052's premises (Rauthy's handling of a dynamic
  client's RFC 8707 `resource`) on Rauthy 0.38.2; P-6 orders the two.
- Telling downstream projects; consumers move with the release notes (039).
- Carrying any existing volume's data to this release, the production
  `statecraft` cell's included (B-11, D-13).

## 7. Resolved decisions

- **D-1 (2026-11-30, owner decisions on 7.1).** P-1 (a): notify stays
  local, in-process, and hiqlite is built without `listen_notify`. P-2
  (a): the crossing is an explicit, consented verb. P-4: `upgrade-cache` is
  retired. P-5: N=1 and the 044 split are both qualified. P-6: 052 is
  built after this spec. The Rust toolchain move to 1.100.1 waits for the
  `rust:1.100.1-bookworm` image and is not part of this spec. P-3 is (b),
  an intermediate release carrying Rauthy 0.37.2, on the condition that
  the owner confirms no volume outside the qualification cluster needs an
  in-place crossing; until that confirmation P-3 stays open and B-11 (c)
  is written for either branch. D-5 records the second round; D-10
  changes P-3 to (a).
- **D-2 (2026-11-30, evidence for B-14).** Two reproductions on hiqlite
  0.17.0. (i) `docs/design/evidence/053-probes/unclean-stop/tests/rebuild.rs`,
  a single voter shaped like rahi's (`ImmediateAsync`, a snapshot every 50
  entries), SIGKILLed and restarted, macOS arm64, rustc 1.96.0, debug and
  `--features heal`:

  | restart | after 600 writes, purged | 5 kills mid-write (425 acked) | 30 writes, no snapshot (7 runs) |
  |---|---|---|---|
  | untouched, no `auto-heal` | panics: "needs manual interaction", marker kept | same | same |
  | 048 B-8 procedure | 600 of 600, consistent | 425 of 425, 5/5 | 30 of 30, 7/7, read after the replay latch |
  | `auto-heal` | 600 of 600 | 425 of 425, 5/5 | 30 of 30, 7/7, read after the replay latch |

  The replay latch was still false when `start_node` returned in 8 of 26
  B-8 starts; a read that waited only for `is_healthy_db` held 21, 25, 27
  or 29 of 30 rows in six of the seven pre-snapshot runs (B-8) and 20 to
  25 in five of seven (`auto-heal`), and, once, 423 of 425 mid-write (B-8).
  (ii) the rahi-level test of FR-010, on the spike branch with the
  pre-open check: five SIGKILLs of `serve` 30 to 70 ms into a burst of
  committing writes (110, 130, 167, 209 and 227 acknowledged), each next
  boot refused with exit `3`, and after B-8 every acknowledged write was
  held (one more row than acknowledged once: committed, answer cut by the
  kill) and `ledger verify` passed. 048 D-3's reason to keep `auto-heal`
  off that upstream answered (health before replay) is now answered by the
  latch; its other reasons (a compile-time switch for every consumer, a
  rebuild that hides the defect, cost growing with the store, no
  multi-voter evidence) stand, so `auto-heal` stays off.
- **D-3 (2026-11-30, evidence for B-15).** The lease takeover test failed
  on hiqlite 0.17.0 with its five-second wait elapsed, and the cause is
  semantic, not timing. `docs/design/evidence/053-probes/unclean-stop/tests/lease.rs`:
  a live holder kept the key for 12 s with `is_locked()` true, debug and
  release; a holder whose process was SIGKILLed, on a node restarted by
  B-8, was superseded and the queued waiter woken after 2.99 s (debug) and
  10.99 s (release). Source: `dlock_handler.rs` (`LOCK_VALID_SECONDS`,
  `LOCK_ALIVE_INTERVAL`, `SWEEP_INTERVAL`) and `client/dlock.rs`
  (`spawn_alive_ticker`). Specs whose text the change touches: 012 (B-1,
  FR-001's TTL half, D-10), 045 (its section 3 citation of 012 B-1, D-5's
  rationale, D-22's measured restart behavior), and through them the
  consumer contract's lease paragraph; 015's `Governed::lease` passes the
  lease through and its text is unchanged.
- **D-4 (2026-11-30, evidence for P-3; not yet on a real volume).**
  `docs/design/evidence/053-probes/rauthy-hop/p3-hop.sh` on a volume the
  released `rahi-hello-cell:0.7.1` and its Rauthy `0.36.2-patched.3` wrote
  on a fresh first boot (4 signing keys, 3 clients, 2 users), each upstream
  Rauthy run by the 0.7.1 supervisor through `RAHI_RAUTHY_BIN` on a copy:
  upstream 0.37.2 started (its 0.15 cache migration cleaned `logs_cache`
  and `state_machine_cache`), served, and stopped with exit 0 with keys,
  clients and users unchanged; 0.38.0 then started on what 0.37.2 left,
  unchanged again; 0.38.0 started directly on another copy aborted
  ("memory allocation of 6989586621679009792 bytes failed" after loading
  the membership from the log). Both upstream versions first panicked on
  the bare device-grant lifetime (B-9); the run used a shim that appends
  the unit, as B-9 requires, and changes nothing else. It is a fresh
  volume, not the copy of a real one the owner asked for: the only volume
  on the qualification cluster written by a patched release is the
  production `statecraft` cell's, in the namespace rahi sessions must not
  touch, and copying it is the owner's call.

- **D-5 (2026-11-30, owner decisions, second round).** (1) Nothing is
  built until this spec is ratified, and ratification follows the
  real-volume result of P-3. (2) That result comes from a copy of the
  production `statecraft` cell's volume restored into the qualification
  namespace `rahi-qual-053`; the owner takes and restores the copy, a
  session never touches the `statecraft` namespace or its Flux
  kustomization, and the session runs the hop there with
  `docs/design/evidence/053-probes/rauthy-hop/p3-hop-k8s.sh`. (3) Whether a
  volume outside the qualification cluster needs an in-place crossing is
  not yet answered; D-8 records what a session could see. (4) B-15 is
  accepted with a holder-side deadline, recorded in B-15 and D-7. The log
  sync mode is B-16 and D-6. The build starts from a fresh branch off
  `main` through the commit gate once this spec is ratified; the spike
  branch `spike/upstream-hiqlite` (ff1db8a) bypassed the hook and is
  reference only, nothing from it merges as is. The Rust toolchain pin is
  untouched (section 6).
- **D-6 (2026-11-30, evidence for B-16).** Source, hiqlite-wal 0.17.0
  `writer.rs`: on `Action::Append` the writer answers its owner, then by
  mode: `Immediate` runs `flush_blocking` (the WAL's `mmap.flush()`, an
  `msync(MS_SYNC)`) and only then the openraft callback; `ImmediateAsync`
  starts writeback (`sync_file_range(SYNC_FILE_RANGE_WRITE)` on Linux,
  "not a durability barrier") and calls back; `IntervalMillis` calls back
  and leaves the flush to a ticker. Its own comment: openraft takes the
  callback as "these entries are on disk", and only `Immediate` upholds
  it. hiqlite 0.17.0 reads `HQL_LOG_SYNC` (`immediate`,
  `immediate_async`, `interval_<ms>`) in both `NodeConfig::from_env` and
  the TOML loader Rauthy uses, defaulting to `IntervalMillis(200)`. Cost,
  `docs/design/evidence/053-probes/unclean-stop/tests/sync_cost.rs`, a
  single voter, 1000 sequential two-statement transactions, release
  build, mean (p50, p99):

  | where | `ImmediateAsync` | `Immediate` | `IntervalMillis(200)` |
  |---|---|---|---|
  | macOS 26 arm64, APFS (its `msync` does not force the device cache) | 0.73 ms (0.11, 17.4) | 0.82 ms (0.16, 19.0) | 0.69 ms (0.10, 15.8) |
  | Linux container, Docker Desktop's VM disk | 0.34 ms (0.24, 2.93) | 0.58 ms (0.46, 2.93) | 0.34 ms (0.23, 3.57) |
  | `hcloud-volumes` 10 Gi claim, `statecraft` cluster (CX23, amd64), run 1 | 1.30 ms (0.48, 22.8) | 8.35 ms (4.38, 46.2) | 1.56 ms (0.33, 24.2) |
  | same claim, run 2 | 1.35 ms (0.41, 22.7) | 6.40 ms (4.31, 21.9) | 1.44 ms (0.39, 25.5) |
  | same pod, node-local disk | 0.54 ms (0.33, 5.48) | 1.06 ms (0.92, 4.48) | 0.44 ms (0.24, 4.97) |

  The `hcloud-volumes` rows are the decision figures; the probe ran in
  `rahi-qual-053`, its maximum single `Immediate` write was 634 ms in both
  runs. A repeated `ImmediateAsync` run in each place differed by under
  15 %, so the gap is the flush, not warm-up. Sequential writes are the
  worst case: concurrent writers share an append batch and its flush,
  which this probe does not measure.
- **D-7 (2026-11-30, evidence for B-15's additions).**
  `docs/design/evidence/053-probes/unclean-stop/tests/lease.rs`, hiqlite
  0.17.0, debug and release: (i) a holder whose task awaits a future that
  never completes, its runtime alive, with a watchdog that owns the `Lock`
  and drops it at a 4 s deadline: a waiter queued at 1 s is not granted
  the key at 3.5 s (past the 2 s debug window, so the heartbeat holds it)
  and is granted it 4.00 s after acquisition in both profiles. (ii) the
  same holder released normally with a waiter queued: granted 6.5 ms
  (debug) and 0.65 ms (release) after the release; with one `lock()` call
  abandoned by a 200 ms timeout before the waiter queued: 2.78 s and
  11.78 s, one full window, because the abandoned claim is granted first
  and nobody heartbeats it. Why the deadline is the old TTL and fixed: it
  keeps 012 B-1 and 045 D-5 true as written, every current caller
  (work.rs's claim, complete and sweep, 015's `Governed::lease`) was
  written against it, and a caller-chosen or renewable deadline would
  re-open the liveness question the deadline closes; a caller that needs
  longer chunks its work, as 012 B-1 already says. A longer or
  configurable deadline is a later governed change, not this one.
- **D-8 (2026-11-30, for owner decision 3; a session's view only).** On
  the `statecraft` cluster, a cluster-scoped read of persistent volumes
  finds two claims: `statecraft/data-statecraft-cell-0` (the production
  cell; the `statecraft` repository pins rahi `=0.6.0`, so
  `hiqlite-patched 0.15.0-patched.3` and Rauthy `0.36.2-patched.3`) and
  `seat-hub/seat-hub-data` (statecraft-seat's hub, which does not depend
  on rahi). Of the sibling consumers, aicortex pins rahi `=0.7.1` and has
  no deployment manifest that exists (its 044 reference deployment is
  unbuilt); hqgit declares no rahi crate. The legacy application in
  `statecraft-system` (another host) is not a rahi cell. A session cannot
  see other clusters, other machines or operators' laptops. The
  production cell is itself a volume that needs an in-place crossing,
  inside the qualification cluster: under P-3 (a) (D-10) it crosses in
  place with this release. D-10 does not answer this decision; the owner
  answers it in person, and until then it stays open.
- **D-9 (2026-11-30, what P-3 (b) requires beyond Rauthy 0.37.2).** Rauthy
  0.38.0 does not refuse a patched-era store, it aborts (D-4), and rahi
  0.3.0 to 0.7.x record no Rauthy identity anywhere on the volume: 043's
  transition record holds a phase, an archive digest and a move plan, and
  043 B-10's stop record holds an outcome. So this release cannot tell a
  volume that ran 0.37.2 from one that did not unless something wrote it
  down. Under (b) the intermediate release therefore carries three
  changes, not one: Rauthy 0.37.2, B-9's device-grant unit (0.37.2 panics
  without it on a cell with a native client), and B-11 (c)'s record,
  written after its Rauthy has served and stopped cleanly. Under (a) this
  release's crossing writes the record itself after running its bundled
  0.37.2. FR-008 tests the refusal either way: it is a property of this
  release and can only be shown once it is built.
- **D-10 (2026-11-30, owner decisions, third round; relayed by the
  owner's coordinating session, the owner to confirm in person before
  ratification).** (1) P-3 is (a): one release carries the hop, bundling
  Rauthy 0.37.2 beside 0.38.0 and writing B-11 (c)'s record itself (D-9),
  on the condition that the real-copy run of `p3-hop-k8s.sh` passes. The
  production cell crosses in place; no intermediate release is cut. This
  replaces D-1's choice of (b). (2) B-15's fixed holder-side deadline of
  `LEASE_TTL_SECONDS` is accepted, and the build includes the spawned-task
  acquisition so an abandoned `lease` call does not cost the next waiter
  a window (D-7). (3) B-16 is accepted: `LogSync::Immediate` for both
  stores at every N, and `HQL_LOG_SYNC=immediate` rendered for Rauthy, at
  D-6's measured cost. Not decided here: owner decision 3 (D-8) stays
  open. Nothing is ratified or built by this entry; ratification stays the
  owner's act after the hop result. The owner also required that no pod in
  `rahi-qual-053` can reach outside the namespace while it serves a copy
  of production identity and configuration: D-11 records it.
- **D-11 (2026-11-30, evidence: the qualification namespace has no
  egress).** `rahi-qual-053` carries the NetworkPolicy `p3-deny-egress`
  (every pod, `policyTypes: [Egress]`, no egress rule); the cluster's k3s
  runs its embedded network-policy controller (no
  `--disable-network-policy` on either server). A probe pod in the
  namespace tried TCP connections to the internet (1.1.1.1:443), the
  object-store endpoint (`nbg1.your-objectstorage.com`, 88.198.120.0:443),
  cluster DNS (10.43.0.10:53), the API server (10.43.0.1:443) and the
  production cell's pod (10.244.3.13:8443), and a name lookup of
  `example.com`. Without the policy all six reached; with it, all six were
  blocked, both in the pod that existed before the policy and in a fresh
  one. `p3-hop-k8s.sh` applies the same policy and repeats the probe
  before it copies or serves anything, and stops with exit `2` if any
  target is reached. Image pulls are the node's and port-forward enters
  through the kubelet, so neither needs a rule. After the hop the owner
  deletes the namespace and the local tar of the production volume.
- **D-12 (2026-12-01, owner confirmation of D-10).** The owner confirmed
  D-10 in person: P-3 is (a), on the same condition that the real-copy run
  of `p3-hop-k8s.sh` passes; B-15 with its fixed holder-side deadline and
  the spawned-task acquisition; B-16 with `LogSync::Immediate` in both
  stores. Owner decision 3 (D-8) is not answered by this entry and stays
  open. The real-copy run waits on the owner's copy of the production
  volume (D-5 (2)). Nothing is ratified or built by this entry. The same
  revision orders FR-009 between FR-008 and FR-010 and declares 032 in
  `depends_on` and `amends`, which the `deploy/README.md` edge already
  implied; the probes moved to their own change, with run-time secrets and
  an address and port format check in `p3-hop-k8s.sh`.

- **D-13 (2026-12-02, owner decisions; the crossing is retired).** The
  owner answered decision 3 (D-8), verbatim: "no", and added: "Actually I
  honestly think these are inconsequential, rahi is Rauthy and hiqlite
  based. We don't care about backward compatibility with a POC that we now
  transition out of", then chose to amend this spec before ratifying it.
  Consequences: B-10 refuses a patched-era volume instead of crossing it;
  B-11 states there is no crossing; P-2 and P-3 are withdrawn, so D-1's
  P-2 (a), D-10 (1) and D-12's P-3 confirmation no longer bind, and the
  real-copy run of `p3-hop-k8s.sh` (D-5 (2)) is no longer a condition of
  ratification; D-4, D-9 and D-11 stay as the record of why a patched-era
  store must be refused rather than opened. B-12's retirement of
  `upgrade-cache` stands and takes 043's live upgrade leg with it. B-14 to
  B-16, and D-10 (2) and (3), are unchanged. Ratification stays the
  owner's act, in its own change.
- **D-14 (2026-12-02; a draft claims no unit).** The `extends` edges this
  spec was born with made it an owner of every unit section 2 names while
  `draft`, and the ratification gate refuses any change to a unit a draft
  spec owns: it refused 010's toolchain pin, whose `ARG RUST_VERSION` lives
  in `docker/Dockerfile`, which is not this spec's work. As with 050 D-2,
  they are `references` edges until approval; the approving change turns
  them back into the `extends` edges section 2 describes, with the
  natures they had (every edge amending, except 039's `CHANGELOG.md`,
  additive). No requirement text changes.

- **D-15 (2026-12-06, owner decision; the pin moves to Rauthy 0.38.2).**
  The owner, 2026-12-06, verbatim: "yes, re-check 053 against Rauthy
  0.38.2; I approve everything needed to move us from our patched version
  to Target upstream hiqlite 0.17.0 and Rauthy 0.38.2 and do a new release
  based on these." B-2's reference becomes
  `ghcr.io/sebadob/rauthy:0.38.2@sha256:a26b74e0df2d2f0c831f4c2e206dfc60071fec73deeff1e66d8759569e87d62d`
  (index digest, read 2026-12-06 with `docker buildx imagetools inspect`;
  per-platform manifests `linux/amd64` `sha256:f2c181dc...b399` and
  `linux/arm64` `sha256:1f551796...de874`). The re-check, against upstream
  `v0.38.0...v0.38.2` and its release notes:
  - **hiqlite.** Rauthy 0.38.2's `Cargo.lock` resolves `hiqlite`,
    `hiqlite-wal` and `hiqlite-derive` at `0.17.0`, so B-1 is unchanged
    and the two stores still run one hiqlite.
  - **Configuration (B-8, B-9, B-16).** `config.toml` at `v0.38.2` still
    reads `HEALTH_CHECK_DELAY` (default `30s`), `HQL_LOG_SYNC` and
    `DEVICE_GRANT_REFRESH_TOKEN_LIFETIME` as a duration. The new
    `REFRESH_NBF_SKEW_DURATION` and `REFRESH_NBF_SKEW_PERCENT` and
    `PQC_SIGNATURES_ENABLED` are not rendered; their defaults hold.
  - **Refresh `nbf` (0.38.1, #2054).** The refresh token's `nbf` moves
    earlier, to the earlier of `exp - 150s` and `iat + 70%`. rahi renews
    only once the assertion it minted for the access token's `expires_in`
    has lapsed (022 B-5, `refresh::renew`), which is after either bound, so
    no renewal becomes early. The harness's lifetime note (038 D-13) states
    the old rule and is corrected when the build touches it.
  - **`invalid_grant` (0.38.1, #2052, #2056).** Rejected refresh and
    authorization-code grants answer RFC 6749 `invalid_grant`. rahi maps
    any refused grant to `Error::Unauthorized`, which ends the session
    (`refresh::ends_the_session`), and parses no error code.
  - **`email_verified` (0.38.1, #2058).** The claim is set only when the
    `email` scope is requested or default. Every rahi client requests
    `openid profile email` (`session::SCOPES`, `native::BASE_SCOPES`), and
    rahi reads an absent claim as false, so nothing a cell sees changes.
  - **ML-DSA keys (0.38.1, #2053).** Off by default and never enabled by
    rahi, so the JWKS carries no `AKP` key rahi's verifier would meet.
  - **0.38.2 (#2064)** fixes a sponsor-reminder scheduler that sent mail
    every ten minutes; rahi renders no SMTP, so it changed nothing rahi
    observes beyond log noise.
  D-2, D-3, D-6 and D-7 were measured on hiqlite 0.17.0, which 0.38.2
  still uses, and stand. D-4's hop evidence named 0.38.0 and is history
  under D-13. The image's binary hash per platform is recorded at build
  (B-2), as for 0.38.0. Spec 054's page policy rests on what Rauthy sends
  (054 D-1); 054 AC-2's live page check runs against this pin on the
  building pull request.

- **D-16 (2026-12-06, owner ratification).** On the same instruction
  (D-15) and the owner's "I authorize you to proceed with whatever is
  required to release version 0.9.0 as soon as possible and for it to be
  completly based on Rauthy 0.38.2, built on hiqlite 0.17.0", this spec
  moves from `draft` to `approved`. As D-14 required, the approving change
  turns its `references` edges back into the `extends` edges section 2
  describes, with their natures (every edge amending, except 039's
  `CHANGELOG.md`, additive). The approval itself is the owner's
  `statecraft-review-exception` approval on this change's run; this entry
  records the instruction, it does not substitute for that approval.

- **D-17 (2026-12-06, build; B-10's mark and test).** B-10 asked for the
  durable mark and the exact test as decisions at build. The mark is the
  file `<data>/upstream-era`, written whole (temporary, `fsync`, rename,
  directory `fsync`) by the first entry point of this release to pass
  043's gate on a volume that holds no evidence. The test: a volume that
  holds any of `<data>/app-store`, `<data>/rauthy`, `<data>/hiqlite` (043's
  legacy fence), `<data>/rauthy/rauthy.env` (the supervisor fence) or
  `<data>/upgrade-cache.json`, and no mark, is refused with `Error::Stale`
  (exit `2`). B-10's "rahi 0.7.x and older" includes 0.8.0, which shipped
  on the same patched builds (039 D-24); the message says "0.8.x or
  older". Two requirements meet here: 043 B-4a takes the locks before
  anything on the volume is inspected, and B-10 leaves a refused volume
  exactly as found. Both hold: the refusal runs inside the gate after the
  locks, and removes the lock files this process created on the way.
  Refusing before the locks (rejected) would inspect the volume before
  043's locks; leaving created lock files (rejected) would change a
  refused volume. An archive is refused by the same rule at restore: its
  manifest's `versions.rahi` below 0.9 is a patched-era archive, refused
  with exit `2` after it verifies and before the volume is touched.
  `preflight` reports the refusal on its `cell` line like any gate
  refusal, and then answers it as `Error::Stale` (exit `2`) rather than
  the exit `1` of a failed check, so every entry point refuses alike.
- **D-18 (2026-12-06, build; the TLS provider of a process that attaches).**
  hiqlite 0.17.0 installs rustls's process-wide crypto provider only in
  `start_node`, so a process that only attaches to a running node (044's
  attached verbs, B-15's lease test child) panicked on its first call.
  `StoreHandle`'s remote client installs hiqlite's default provider first,
  ignoring an already-installed one.
- **D-19 (2026-12-06, build; Rauthy's health delay).** Rauthy 0.38.2's
  `/auth/v1/health` answers `200` without checking storage for
  `HEALTH_CHECK_DELAY` after start (default 30 s), which would make B-8's
  probe vacuous at exactly the start it guards. The rendered environment
  sets `HEALTH_CHECK_DELAY=0s`. The route is unauthenticated, so a remote
  cell's readiness no longer presents the admin token; the token stays
  required at start, because composition provisions with it.
- **D-20 (2026-12-07, build; FR-005's two halves).** hiqlite 0.17.0
  completes the startup replay before `start_node` returns ("the replay
  finishes before any node binds its router", hiqlite `store/mod.rs`), so a
  single node never gives out a handle inside the window and no rahi health
  read can answer recovering there: the closed port is the gate, and B-5's
  latch is the backstop for a cluster node. `rahi-store/tests/replay.rs`
  therefore pins the stronger property over a log made unapplied by 048
  B-8's procedure: the first handle after `Store::open` answers healthy,
  already sees every replayed row, and a write it issues lands after them.
  A test-only door into the window (a handle handed out before the open's
  own writes) was built and rejected: it observed no recovering either,
  because the window ends inside `start_node`. `/readyz` and `/startupz`
  answer 503 `recovering` on B-5's predicate (`rahi_store::is_recovering`),
  pinned by a unit test in rahi-edge's `probes.rs`, rather than by booting
  a ledger and kernel over a store whose SQL group is being rebuilt.
- **D-21 (2026-12-06, build; what "released" means upstream).** The
  service and stop-budget tests waited for `hiqlite-owner.lock`, a file
  only the patched build held. Upstream 0.17.0 holds no owner lock; its
  `state_machine/lock` marker exists while a node runs and is removed at
  the end of a clean shutdown, so those tests now read a store as
  released when no marker remains and rahi's `cell.lock` is free.
- **D-22 (2026-12-06, build; B-13 and FR-001 as found).** rahi never sets
  `HQL_LEARNER_ONLY`, so B-13's learner marker has nothing to move;
  `HQL_INIT_REQUIRE_PEERS` stays at its default. `deny.toml` loses the
  libsqlite3-sys exception; the two quick-xml exceptions stay, reached now
  only through rahi-ledger's `s3-simple` 0.8 (hiqlite 0.17.0 resolves the
  fixed quick-xml 0.42), so no hiqlite or Rauthy exception remains (AC-5).
- **D-23 (2026-12-06, build; FR-009's file and 043's claim).** FR-009
  removes `docker/upgrade-live.sh`, which complete spec 043 `establishes`.
  spec-spine 0.32.0 refuses a complete spec's claim on a file that does
  not exist (`I-004`), and neither `extends` nor `supersedes` releases it,
  so no mechanism inside this spec honors both. The one-line removal of
  that path from 043's `establishes` is made in the change that deletes
  the file, under the owner's instruction of 2026-12-06 ("I approve
  everything needed to move us from our patched version to Target
  upstream hiqlite 0.17.0 and Rauthy 0.38.2"); 043's text, which records
  what the script did, is left as it was, and the change passes the
  owner's `statecraft-review-exception` approval. This spec's own
  `extends` edge to that unit goes at the flip to `complete` for the same
  reason (`I-004` judges this spec's claims once it is complete): the edge
  named the file so FR-009 could remove it, and FR-009 has.
- **D-24 (2026-12-06, build; 043 AC-7a's fault under upstream).** 043's
  `stop_outcome.rs` makes a store shutdown overrun by stopping one member
  of three while the other two are frozen. Under hiqlite 0.17.0 that
  shutdown completes inside `Client::shutdown`'s wait and the stop is
  confirmed (observed 2026-12-06), so the fault no longer produces
  `store_timeout`. The test now holds the record to the truth either way:
  a completed stop is confirmed, exits `0` and leaves no marker; an
  overrun is `store_timeout`, exits `3`, and keeps 043's assertions. The
  mapping of hiqlite's `Timeout` to `store_timeout` stays pinned by
  `rahi-store`'s `a_shutdown_timeout_is_told_apart`. 043's text is left
  as it was.
- **D-25 (2026-12-07, build; a secret-scan false positive on B-2's hashes).**
  gitleaks 8.30.1's `generic-api-key` reads `RAUTHY_SHA256_AMD64=<hex>` and
  `RAUTHY_SHA256_ARM64=<hex>` in `docker/Dockerfile` and
  `docker/runtime.Dockerfile` as credentials, because the names contain
  "auth"; they are the sha256 hashes of the Rauthy binary B-2 pins. 001
  D-28 makes `.gitleaks.toml` the only allowlist mechanism, so it gains a
  second entry of D-28's shape: all three of the rule, exactly those two
  paths, and a secret of exactly 64 lowercase hex characters. Any other
  finding in those files still fails. Rejected: renaming the arguments
  (every name of the binary contains "auth"), a fingerprint file (bound to
  commit ids a squash rewrites), and a path-only allowlist (gitleaks skips
  an allowlisted path whole).
- **D-26 (2026-12-07, owner decision; the dependency move and its code are
  one change).** Statecraft's policy-isolation guard (profile revision 31)
  refuses a pull request that changes `Cargo.toml`, `Cargo.lock` or
  `deny.toml` beside any other path. B-1's move to hiqlite 0.17.0 has no
  form that passes it: a manifest-and-lock change alone does not compile
  against the unported store, and the port does not compile against the
  patched lock. On 2026-12-07 the owner chose to merge the build's second
  pull request with an administrator override of that one refusal, every
  other check green, and to ask for a profile-level answer
  (statecrafting/statecraft-cli#628). The serde_json advisory move, which
  could stand alone, went in its own pull request (#203). Rejected: a
  manifest-and-lock pull request with a red `code` job, which would leave
  `main` unbuildable between the two merges.
- **D-27 (2026-12-07, build; the backup admin's login under Rauthy 0.38).**
  The live workflow's first run against Rauthy 0.38.2 refused every backup
  (037 B-1): a login that awaits MFA now answers a JSON array with one
  entry per method the account holds (`[{"code": ..., "exp": 60}]` for
  WebAuthn, Rauthy `src/api/src/lib.rs`, `AuthStep::AwaitMfa`), where the
  patched 0.36 build answered one object carrying `code`. The session reads
  the code from the entry that carries `exp` (the WebAuthn entry), and
  still reads the single-object shape; an answer with no WebAuthn entry
  asks for no assertion and is refused as before. `webauthn_start` and
  `webauthn_finish` keep their routes and bodies in 0.38.2.

### 7.1 Proposals for the owner (2026-11-30)

D-1 records the answers; D-10 set P-3 to (a); D-13 withdraws P-2 and P-3.


- **P-1 (notify).** (a) In-process broadcast in rahi-store, hiqlite built
  without `listen_notify` (B-7 as written). (b) Adopt upstream
  `listen_notify`, accept cluster-wide delivery and the `/listen` route on
  hiqlite's API port behind `secret_api`, and amend 011 B-6 and 012 B-3.
  Recommended: (a); it keeps both specs' text true and removes a route.
- **P-2 (shape of the crossing; withdrawn, D-13).** (a) An explicit verb, `rahi
  upgrade-store --backup <archive>`, consented and resumable like 043's
  B-4, with `serve` and `supervise` refusing a patched-era volume until it
  has run. (b) Automatic on first boot, with the backup taken
  unconditionally. Recommended: (a); a one-way step with no downgrade
  should be an operator act.
- **P-3 (Rauthy's 0.37 hop; withdrawn, D-13).** Rauthy 0.38.0 refuses a database older than
  0.37.0. (a) The image carries Rauthy 0.37.2 (upstream, on hiqlite 0.15.0)
  alongside 0.38.0, and the crossing runs 0.37.2 once to migrate Rauthy's
  store before 0.38.0 starts. (b) An intermediate rahi release carrying
  Rauthy 0.37.2, B-9's unit and B-11 (c)'s record (D-9), which every
  volume must run before this one.
  Either way, Rauthy 0.37.2 is pinned exactly as B-2 pins 0.38.0, since
  the step that runs it opens the cell's identity store:
  `ghcr.io/sebadob/rauthy:0.37.2@sha256:d733b7580f53c1601c286b5504853b2774e70245f5f9427d9bcda32496b753ee`
  (the multi-architecture index digest, read 2026-12-02), a build-time
  assertion that the binary prints `rauthy 0.37.2`, and its per-platform
  binary hash recorded at build, identical everywhere it is referenced
  (FR-002's rule). A tag alone never names it.
  Recommended: (b) if no volume outside the qualification cluster needs an
  in-place crossing; otherwise (a). Both need evidence that upstream 0.37.2
  opens a store `0.36.2-patched.3` wrote.
- **P-4 (retiring `upgrade-cache`).** Retire it (B-12), or keep it working
  by bundling a 0.15 binary. Recommended: retire; 043 D-32 already declared
  v0.1.0 unsupported, and a v0.2.0 volume can take any 0.3.0 to 0.7.x
  release first.
- **P-5 (scope).** Qualify N=1 only, as 043 D-2 did, or N=1 and the 044
  split together. Recommended: both; 044 is complete and its cluster exists.
- **P-6 (order with 052).** Build 052 after this spec, on Rauthy 0.38.0's
  facts, or before it on the patched build's. Recommended: after.

### 7.2 Maintenance decisions after the proposals

- **D-28 (2026-12-08, maintenance; the terminal test's fill time).** B-13's
  `LogSync::Immediate` syncs every write, and 043 AC-8's test
  (`terminal.rs`) reaches its fault by appending denials until hiqlite's
  log writer must roll into a new segment under a read-only directory.
  With 0.17's 8 MiB segment and about 466 bytes per denial, that took
  about 18,000 appends: on CI the test's run went from 184 to 194 s before
  #202 to 925 to 1008 s on every `main` run after it, against the loop's
  900 s deadline, so a run passed or failed on which side of it the fault
  landed, and the merge queue refused #208 and #210 on it. The CI log of a
  failure shows the fault fired (`RaftErrorFatalDb: when Write Logs`) at
  decision 17,987, then the exit lost the race. The test's mechanism is
  kept and the deadline is not raised: the stop fixture's deny route takes
  `?pad=N` (at most 16 KiB, inside the manifest's `max_record_bytes`) and
  lengthens the denial's actor by that much, so each ledgered denial and
  its log entry are larger and the segment fills in a few hundred
  appends. The fault, the exit code, the readiness window and the
  every-denial-is-accounted-for check are unchanged; locally the test
  passes in 69 s. A store knob for the segment size was rejected: it would
  add to the environment surface to serve a test.

- **D-29 (2026-12-09, maintenance; three timing tests under Immediate
  sync).** With every write synced (D-28's cause), three tests whose
  oracles leaned on fixed timings failed intermittently in CI, none of them
  from a product defect. `unclean_stop.rs` killed `serve` 30 ms into the
  write burst and then required an acknowledged write; a synced first ack
  can take longer, so the kill now waits for the first acknowledgement
  (bounded at 30 s) and keeps the per-run jitter after it. `lock.rs`
  timed the deadline from after `lease()` returned, while hiqlite starts it
  inside that call, so a grant 0.5 ms short of ten seconds failed; the lower
  bound is now measured from before the call and the upper bound from after
  it. `terminal.rs` judged B-9's readiness window only by the span between
  the first and last `stopping` answers its poller saw, which shrinks when
  an answer is slow to arrive (1.6 s seen against 2 s); it now allows for
  the slowest answer at either end and also asserts the stop record's own
  `readiness_window` phase, which `serve` measures, is at least B-9's
  window. No product code changes and no bound is loosened beyond the
  measurement's own error.

- **D-30 (2026-12-17, maintenance; owner direction in 052 D-3 and D-12;
  the Rauthy pin moves to 0.38.4).** Spec 052 D-3 (b), decided by the
  owner, adopts a dynamic client's default token algorithm only from an
  upstream Rauthy release, and D-12 sets the wait. sebadob/rauthy#2094 was
  closed as completed by pull request #2097, and `v0.38.4` (released
  2026-12-15) carries it as `dynamic_clients.default_token_alg`
  (`DYN_CLIENT_DEFAULT_TOKEN_ALG`, `config.toml` at the tag). Both
  Dockerfiles, `deploy/n3-split/rauthy.yaml` and the binding test now carry
  `ghcr.io/sebadob/rauthy:0.38.4@sha256:59681c630b6665947a28561fd25267741c6163663eb5ec7acd048bb2846fe51c`
  (the multi-architecture index digest, read 2026-12-17 with
  `docker buildx imagetools inspect`), `RAUTHY_VERSION` is `rauthy 0.38.4`
  (what the binary prints), and the per-platform hashes are those of
  `/app/rauthy` in that index (amd64
  `d1fd51f48ef580487218e180789f4381ce6d6a797135ebe3f8815d4dd7fbe724`,
  arm64
  `f8e774db1fefbb1cab7ceab09e3882de9571b1a9ee896699aae65463a9752df3`),
  measured the way the 0.38.2 amd64 hash was re-measured to check the
  method. B-2's text is left as written: it records the reference this
  spec built on, and its rule (one identical reference in every site,
  pinned by index digest, the version and per-platform hash asserted at
  build) holds for the new one. Rauthy's hiqlite stays `0.17.0` from
  `v0.38.2` to `v0.38.4`, so B-11's store crossing is not reached: a 0.38.2
  volume opens on 0.38.4. The 0.38.3 and 0.38.4 changelog entries were read
  at the tag against rahi's surfaces: access tokens gain `auth_time` and
  `amr` (extra claims the bearer validator ignores), `atproto.auto_link` is
  removed (rahi sets no atproto option), `idp_hint` and RFC 8252
  private-use redirect URIs widen nothing rahi configures, and the UNIX
  socket default is unchanged. Setting the new value for dynamic clients is
  052's change, not this one; this pin alone changes no rendered
  environment. `live.yml` reads the pin from `docker/Dockerfile`, so the
  live suite runs against 0.38.4 on this change. Rejected: carrying the
  move inside 052's build, whose section 2 names the image move as its own
  adoption and its own pull request.

- **D-31 (2026-12-22, maintenance; the deploy README's pin reference
  catches up to D-30).** D-30 moved every pinned site to
  `ghcr.io/sebadob/rauthy:0.38.4` but did not touch the prose in
  `deploy/README.md`'s "Upgrading to 0.9.0" section, which still named
  `ghcr.io/sebadob/rauthy:0.38.2` in a present-tense parenthetical claiming
  that reference is the one pinned "in both Dockerfiles and in
  `n3-split/rauthy.yaml`". Since 0.11.0 those files pin `0.38.4` (D-30), so
  the parenthetical was stale. The sentence now keeps the historical fact
  that 0.9.0 ran `0.38.2` and records that 0.11.0 moved the pin to `0.38.4`
  (D-30), pinned by digest in both Dockerfiles and in `n3-split/rauthy.yaml`.
  Documentation only: no requirement, rendered environment or pinned digest
  changes; this entry records the correction so the touched unit has an
  authoring edit to its owning spec.

- **D-32 (2026-12-24, maintenance; the terminal test's readiness check,
  replacing D-29's allowance).** `terminal.rs` kept failing in CI with
  `stopping` seen for 1.3 to 1.6 s. In a failure reproduced on Linux the
  product was not at fault: the test saw 1.18 s while the stop recorded
  2,002 ms. The test released 200 connections at once, more than the
  listener queues, and Linux drops the excess. A dropped connect is retried
  after about a second, so a readiness probe dropped late in the window was
  answered only after the listener had closed. D-29's allowance hid this in
  some runs and, growing with the slowest answer, could have passed a window
  far too short. The test now works as follows. (a) The stop's own recorded
  `readiness_window` is asserted first and is the exact check. (b) The check
  from outside is an upper bound: it runs from asking the last probe before
  the stop to the answer of the first probe after it. It cannot fail a stop
  that held the window, and it can pass one short by a probe interval plus
  the latency of the probes. With the product's window cut to 1.5 s and (a)
  disabled, it read 1.59 s and failed, so the slack measured there was about
  0.1 s. (c) A probe that takes 900 ms or longer fails the test by name;
  that cap is what keeps (b) meaningful. (d) Batches are smaller than the
  listener's queue. (e) Denials during the stop are now real ones. The
  filling traffic used to spend this client's whole rate-limit ceiling, and
  in the runs inspected no request sent during the stop was denied. The
  filler now leaves part of each window's ceiling, a small batch per probe
  interval arrives during the stop, and the test requires at least one to be
  denied and every one to be ledgered or counted. Evidence: over six Linux
  runs beside six of the old test under the same load, the new test passed
  all six with no dropped connects, and the old one dropped 451 to 1,754 per
  run and failed once with this symptom. Six runs do not prove the failure
  is gone; the evidence is that the drops which cause it are. No product
  code, and no bound of B-9 or of spec 035, changes.
- **D-33 (2026-12-30, maintenance; reads no B-n: a test-support defect).**
  The test port allocator in
  `crates/rahi-cli/tests/patched_volume_refused.rs` probes a port with a
  bind and drops the listener. On macOS a socket is marked close-on-exec in
  a second step, so a child that another thread spawns between the two steps
  keeps a listening copy, and the port stays taken for that child's life
  although the probe is closed. The cell or store given the port then fails
  to bind it with `Address already in use`. The allocator now also connects
  to the port after the probe is dropped, and goes on to the next port if
  anything answers. Every copy of the allocator in the workspace has the
  same check. Only test ports are affected; no requirement changes.
- **D-34 (2026-12-30, maintenance; the shutdown timeout's text under
  0.17.0, completing D-24).** hiqlite 0.17.0's `Client::shutdown` reports
  its elapsed wait as a plain `Error::Error` with the text `Timeout reached
  while shutting down Raft`, not as `Error::Timeout`. `is_timeout` knew only
  the second, so a store shutdown that overran was recorded as a store error
  instead of 043's `store_timeout`; the exit code was `3` either way.
  `is_timeout` now accepts that exact text too, and
  `a_shutdown_timeout_is_told_apart` pins both forms. A change of the
  hiqlite pin checks this text again. No requirement changes.

## Verification

These commands are the acceptance gate. AC-4 is the live workflow
(FR-009), observable only in CI on the pull request that flips
this spec `complete`, and is not run here.

```verify:cli
cargo test -p rahi-store --locked --test dependency_identity
cargo test -p rahi-store --locked --test lock
cargo test -p rahi-cli --locked --test unclean_stop
cargo test -p rahi-store --locked
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked --test binding
cargo test -p rahi-cli --locked --test patched_volume_refused
cargo deny check
```
