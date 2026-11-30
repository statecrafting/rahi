---
id: "053-upstream-dependency-return"
title: "Upstream dependency return: the cell builds on the registry release of upstream hiqlite 0.17.0 and runs the upstream Rauthy 0.38.0 image, with no fork, patch section or vendored copy left in the tree, and crosses from a patched-dependency volume through one fenced, consented, backed-up step"
status: draft
kind: feature
domain: ops
created: "2026-11-30"
authors: ["Bartek Kus"]
implementation: pending
risk: critical
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "011-store-hiqlite"
  - "012-store-coordination"
  - "020-edge-server"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "037-identity-recovery-and-live-proof"
  - "039-release-and-out-of-tree-packaging"
  - "040-runtime-identity-and-binding-surface"
  - "043-patched-dependency-adoption"
  - "044-n3-split-composition"
  - "045-store-receipts-and-work-claims"
  - "048-store-clean-shutdown"
amends: ["043-patched-dependency-adoption", "011-store-hiqlite", "012-store-coordination", "045-store-receipts-and-work-claims"]
summary: >
  Spec 043 D-1 suspended 011 B-6 ("the released crate from the registry,
  never a fork or a patch") for two downstream artifacts, hiqlite-patched
  0.15.0-patched.3 and rauthy-patched 0.36.2-patched.3, because the repairs
  rahi needed were unreleased upstream. On 2026-11-30 upstream published
  hiqlite 0.17.0 to crates.io and Rauthy v0.38.0 (built on it), carrying
  the lock-handler fix, the startup-replay gate and the replay-done probes
  the forks existed for. This spec ends the exception: it pins exactly those
  two upstream releases, removes every fork reference, patch section and
  vendored copy, adapts the chassis to the upstream APIs that changed, and
  defines the one-way crossing from a volume the patched builds wrote. It
  also states what upstream changed underneath the chassis: a node that
  stops without a shutdown is refused until an operator recovers it (B-14),
  and a lease now lives as long as its holder rather than ten seconds
  (B-15).
establishes:
  - "crates/rahi-cli/tests/upstream_crossing.rs"
  - "crates/rahi-cli/tests/unclean_stop.rs"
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
  - { spec: "043-patched-dependency-adoption", unit: "docker/upgrade-live.sh", nature: amending }
  - { spec: "044-n3-split-composition", unit: "deploy/n3-split/", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: amending }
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
| Rauthy built on the repaired hiqlite | Rauthy v0.38.0, built on hiqlite 0.17.0 |

The return is not a version bump. hiqlite 0.17.0 and Rauthy 0.38.0 are
one-way upgrades with no downgrade and no rolling upgrade, and both name a
minimum version a volume must have been started on first. This spec says
what the chassis changes, what it removes, and how a volume a patched
release wrote crosses to this one.

## 2. Territory

The workspace dependency declaration and supply-chain policy (010,
amending); the store's node configuration, error mapping, row mapping,
health and notify (011, 012, amending); the readiness probe the CLI and the
supervisor send to Rauthy and the environment they render for it (030, 031,
amending); both Dockerfiles' Rauthy pin and the N=3 split's image (031,
039, 044, amending); the binding surface's dependency identity list (040,
amending); 043's dependency-identity test, cell lock, transition verb and
live upgrade leg (043, amending); the operator README (032, amending); the
lease's documented contract and its tests (012, 045, amending); the
unclean-stop refusal at open and its tests (048, 043, amending); two new
tests, the crossing (`crates/rahi-cli/tests/upstream_crossing.rs`) and the
unclean stop (`crates/rahi-cli/tests/unclean_stop.rs`). The probes behind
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
  `ghcr.io/sebadob/rauthy:0.38.0@sha256:decf4815b13a253221000ad640e80ed2ccdecae6168e1a4a33666f37d0b9f2e5`
  (the multi-architecture index digest, read 2026-11-30). The image build
  asserts `rauthy --version` prints `rauthy 0.38.0` and that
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
  `HEALTH_CHECK_DELAY` as the smallest value Rauthy 0.38.0 accepts, so
  `/health` does not answer 200 by default during its first thirty
  seconds; the value is measured and recorded at build.
- **B-9 (Rauthy's environment).** Every variable the supervisor and
  `first-boot` render is checked against Rauthy 0.38.0's configuration
  reference. `DEVICE_GRANT_REFRESH_TOKEN_LIFETIME` is rendered with its
  unit (`"{h}h"`): Rauthy 0.37.2 and 0.38.0 read a duration from the
  environment by its last character and panic on a bare number ("Invalid
  unit for Duration value"), which is what rahi 0.7.1's rendering makes
  them do on any cell that declares a native client (D-4).
  `HQL_CACHE_LEGACY_MOVE_ASIDE` is never rendered for Rauthy, and its
  presence in rahi's own environment stays a startup error, now naming
  this spec. 043 B-3's refusal of `HQL_DANGER_RAFT_STATE_RESET` and
  `HQL_BACKUP_RESTORE` in rahi's own environment stands.

### Crossing from a patched volume

- **B-10 (who may cross).** A volume whose app store was last opened by a
  rahi release on `hiqlite-patched 0.15.0-patched.3` with its Rauthy on
  `0.36.2-patched.3` (rahi 0.3.0 to 0.7.x) may cross, once, to this
  release. A volume an older release wrote (a 0.14 cache, the legacy
  `<data>/hiqlite` path still a store rather than 043's fence) is refused
  with exit `2` and a message naming the release it must first be started
  on, because hiqlite 0.17.0 states that a direct upgrade from below 0.15
  breaks the cluster and rahi adds nothing that bypasses it.
- **B-11 (the crossing is consented, backed up and fenced).** No
  store-opening verb of this release opens a patched-era volume until the
  crossing has completed. The crossing (P-2 decides its shape) MUST:
  (a) refuse unless the previous release's clean-shutdown record (048) is
  present, since hiqlite requires the 0.15 node to have been started and
  stopped cleanly; (b) take and verify one backup archive of both stores
  under the previous identities before anything is written, since neither
  upstream release can be downgraded; (c) carry Rauthy's store across
  0.37 first: Rauthy 0.38.0 started on a store the patched build wrote does
  not refuse it, it aborts on an impossible allocation while loading the
  Raft membership from the log (D-4), so the crossing, not Rauthy, enforces
  the order (P-3); (d) record completion durably, so a second run is a no-op and an
  interrupted run resumes; and (e) leave the cache groups to hiqlite, which
  drops incompatible cache data once on first start (nothing durable lives
  there, constitution IX; 043 B-6's revocations are SQL rows and survive).
- **B-12 (043's 0.14 transition).** `rahi upgrade-cache` crossed 0.14 to
  0.15 and its step T3 opens the node with the running binary, which is now
  0.17.0, the direct jump hiqlite forbids. It is retired from this release:
  the verb parses and answers exit `2` naming the last release that carries
  it (P-4).
- **B-13 (N=3).** hiqlite 0.17.0 and Rauthy 0.38.0 allow no rolling
  upgrade. A split cell (044) crosses with every pod stopped and is started
  pod by pod on the new release; `deploy/README.md` states it. Rauthy's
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
  - **Power loss is not reproduced.** A single voter syncs its log with
    `LogSync::ImmediateAsync` (044 D-11), which acknowledges before the
    fsync completes. A power loss can therefore lose writes acknowledged in
    the last fsync interval, which a `kill -9` (the page cache survives)
    does not show. This spec changes nothing there and claims nothing
    beyond `kill -9`.
  - The edge's per-client rate counters live in the cache group, which the
    procedure does not touch, so a burst counted before the kill still
    counts for up to its window after recovery.

### Leases

- **B-15 (a lease lives as long as its holder).** hiqlite 0.17.0 routes
  locks through the Raft log (#446) and keeps a held lock alive with a
  heartbeat its client sends every 3 seconds (500 ms in a build with
  `debug_assertions`). A holder that is alive and connected keeps the lease
  however long it runs; there is no fixed ten-second TTL any more. A lease
  expires when its holder stops heartbeating (its process died, or it lost
  the leader): after `LOCK_VALID_SECONDS` (10 s; 2 s with
  `debug_assertions`) plus the leader's one-second sweep, and a waiter
  already queued for the key is then woken (D-3). The defect 045 D-22
  measured, a queued waiter never woken after a restart, is gone. rahi
  adopts these semantics; it does not emulate the old TTL. Fencing (012
  B-2) is unchanged and still the safety mechanism: a holder that lost its
  lease while partitioned has its writes refused by `fenced_txn`. What
  changes in rahi:
  - `rahi_store::LEASE_TTL_SECONDS` keeps its name and value for
    compatibility and is documented as the expiry after a holder's
    heartbeat stops, in a release build; `Lease` documents that a live
    holder is never superseded and that the window is 2 s under
    `debug_assertions`.
  - `Lease::is_held()` is added, answering hiqlite's `Lock::is_locked()`,
    so a long-running holder can stop early when its lease was lost rather
    than learn it only from a `Conflict`.
  - 012 B-1's "ten seconds and not configurable, and a lease cannot be
    renewed" and FR-001's TTL half become this behavior; 012 D-10 and 045
    (its section 3 citation of 012 B-1, D-22) read "ten-second,
    non-renewable lease" as the reason a work claim is an application row.
    The claim row stays (045 D-5): it is still the only claim that
    survives its holder's process, but its stated reason changes, and 045
    D-22's wait of one TTL after a restart becomes one
    `LOCK_VALID_SECONDS` plus the sweep.
  - A live holder that hangs while its runtime keeps heartbeating now
    holds the key until the process ends. That is the liveness price of
    upstream's design; a holder bounds its own work, and the 045 claim
    row's `expires_at` is how a work claim is taken over without its
    holder dying.

## 4. Functional requirements

- **FR-001.** The workspace manifest and lock file satisfy B-1; the
  `deny.toml` exceptions that existed only for the patched or git-pinned
  hiqlite are removed, and `cargo deny check` passes.
- **FR-002.** Every image reference, version assertion and binary hash of
  B-2 is identical across `docker/Dockerfile`, `docker/runtime.Dockerfile`,
  `deploy/n3-split/rauthy.yaml`, `crates/rahi-ops/src/binding.rs` and
  `crates/rahi-cli/tests/binding.rs`.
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
- **FR-008.** `upstream_crossing.rs` drives B-10 and B-11 against a volume
  fixture written by the last patched release: refusal without the clean
  shutdown record; refusal without consent; a crossing interrupted at each
  recorded step resumes to the same end state; the crossed volume serves
  every row, chain record and revocation it held; a 0.14-era volume is
  refused with exit `2`.
- **FR-010.** `crates/rahi-cli/tests/unclean_stop.rs` SIGKILLs `serve`
  while acknowledged writes commit, in at least five runs at different
  points, and asserts: the next boot exits `3`, names the unclean stop and
  048 B-8, and leaves the marker; after B-8's procedure the next boot is
  ready and holds every acknowledged write; `ledger verify` passes.
  048's lifecycle tests and 043's `stop_outcome.rs` expect this refusal in
  place of the fork's error.
- **FR-011.** `crates/rahi-store/tests/lock.rs` replaces the TTL takeover
  with B-15's three cases: a live holder keeps the key past
  `LEASE_TTL_SECONDS` and `is_held()` stays true; a holder whose process is
  killed is superseded, with a strictly greater token, within
  `LOCK_VALID_SECONDS` plus the sweep plus one second; a waiter queued
  before the expiry is woken. `receipt_recovery.rs` waits the debug-build
  window, not `LEASE_TTL_SECONDS`.
- **FR-009.** The live workflow's upgrade leg (037, 043 `upgrade-live.sh`)
  starts the last patched release image on a fresh volume, writes state,
  stops it cleanly, crosses with this release's image, and asserts the
  state and a full login against Rauthy 0.38.0.

## 5. Acceptance criteria

- **AC-1.** `cargo test --workspace --locked` passes on the pinned
  toolchain with B-1's dependency set.
- **AC-2.** `cargo test -p rahi-store --locked --test dependency_identity`
  passes, and `grep -rn -E 'hiqlite-patched|rauthy-patched|bartekus/(hiqlite|rauthy)'
  Cargo.toml Cargo.lock deny.toml docker deploy crates` finds nothing.
- **AC-3.** `cargo test -p rahi-cli --locked --test upstream_crossing`
  passes.
- **AC-4.** The live workflow's upgrade leg (FR-009) is green on the PR
  that flips this spec `complete`.
- **AC-5.** `make ci` passes and `cargo deny check` reports no hiqlite or
  Rauthy exception.
- **AC-6.** `cargo test -p rahi-cli --locked --test unclean_stop` passes.
- **AC-7.** `cargo test -p rahi-store --locked --test lock` passes with
  FR-011's cases.

## 6. Out of scope

- Any change to hiqlite or Rauthy themselves. rahi authors no change to
  either and maintains no fork; a defect found upstream is reported
  upstream and waited for, or the move is held, never patched locally.
- The Rust toolchain pin. hiqlite 0.17.0 declares `rust-version = 1.95.0`
  and the workspace builds on the pinned 1.96.0; the move to 1.100.1 is a
  separate 010 change.
- Re-validating spec 052's premises (Rauthy's handling of a dynamic
  client's RFC 8707 `resource`) on Rauthy 0.38.0; P-6 orders the two.
- Telling downstream projects; consumers move with the release notes (039).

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
  is written for either branch.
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

### 7.1 Proposals for the owner (2026-11-30)

D-1 records the answers; P-3 awaits its condition.


- **P-1 (notify).** (a) In-process broadcast in rahi-store, hiqlite built
  without `listen_notify` (B-7 as written). (b) Adopt upstream
  `listen_notify`, accept cluster-wide delivery and the `/listen` route on
  hiqlite's API port behind `secret_api`, and amend 011 B-6 and 012 B-3.
  Recommended: (a); it keeps both specs' text true and removes a route.
- **P-2 (shape of the crossing).** (a) An explicit verb, `rahi
  upgrade-store --backup <archive>`, consented and resumable like 043's
  B-4, with `serve` and `supervise` refusing a patched-era volume until it
  has run. (b) Automatic on first boot, with the backup taken
  unconditionally. Recommended: (a); a one-way step with no downgrade
  should be an operator act.
- **P-3 (Rauthy's 0.37 hop).** Rauthy 0.38.0 refuses a database older than
  0.37.0. (a) The image carries Rauthy 0.37.2 (upstream, on hiqlite 0.15.0)
  alongside 0.38.0, and the crossing runs 0.37.2 once to migrate Rauthy's
  store before 0.38.0 starts. (b) An intermediate rahi release whose only
  change is Rauthy 0.37.2, which every volume must run before this one.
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

## Verification

```verify:cli
cargo test -p rahi-store --locked --test dependency_identity
cargo test -p rahi-store --locked --test lock
cargo test -p rahi-cli --locked --test unclean_stop
cargo test -p rahi-store --locked
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked --test binding
cargo test -p rahi-cli --locked --test upstream_crossing
cargo deny check
```
