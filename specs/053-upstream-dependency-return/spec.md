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
  - "048-store-clean-shutdown"
amends: ["043-patched-dependency-adoption", "011-store-hiqlite"]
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
  defines the one-way crossing from a volume the patched builds wrote.
establishes:
  - "crates/rahi-cli/tests/upstream_crossing.rs"
extends:
  - { spec: "010-workspace-and-core-types", unit: "Cargo.toml", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "deny.toml", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/error.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/query.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/Cargo.toml", nature: amending }
  - { spec: "012-store-coordination", unit: "crates/rahi-store/src/notify.rs", nature: amending }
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
live upgrade leg (043, amending); the operator README (032, amending); one
new test of the crossing (`crates/rahi-cli/tests/upstream_crossing.rs`).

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
  unit (`"{h}h"`), because since 0.37 a bare number is seconds.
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
  0.37 first, since Rauthy 0.38.0 refuses a database older than 0.37.0
  (P-3); (d) record completion durably, so a second run is a no-op and an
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
  otherwise. Qualification scope is P-5.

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

None yet. The build session records D-n entries here.

### 7.1 Proposals for the owner (2026-11-30)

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
cargo test -p rahi-store --locked
cargo test -p rahi-ops --locked
cargo test -p rahi-cli --locked --test binding
cargo test -p rahi-cli --locked --test upstream_crossing
cargo deny check
```
