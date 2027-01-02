---
id: "043-patched-dependency-adoption"
title: "Patched dependency adoption: the N=1 cell runs the published, provenance-pinned hiqlite and Rauthy builds, crosses their cache boundary only through a fenced, resumable, backed-up transition, keeps every accepted revocation through it, and stops within a validated budget with an honest outcome"
status: approved
kind: feature
domain: ops
created: "2026-09-23"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "011-store-hiqlite"
  - "012-store-coordination"
  - "016-store-binary-values-and-extensions"
  - "021-idp-proxy-and-discovery"
  - "025-api-tokens-and-resource-server"
  - "026-streaming-responses"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "032-cluster-topology"
  - "035-denials-survive-shutdown"
  - "037-identity-recovery-and-live-proof"
  - "038-native-clients-and-bearer-revocation"
  - "039-release-and-out-of-tree-packaging"
establishes:
  - "crates/rahi-ops/src/upgrade.rs"
  - "crates/rahi-ops/src/cell_lock.rs"
  - "crates/rahi-ops/src/stop.rs"
  - "crates/rahi-ops/tests/upgrade.rs"
  - "crates/rahi-ops/tests/cell_lock.rs"
  - "crates/rahi-cli/tests/terminal.rs"
  - "crates/rahi-cli/tests/stop_budget.rs"
  - "crates/rahi-cli/tests/stop_outcome.rs"
  - "crates/rahi-cli/tests/stop_fixture/mod.rs"
  - "crates/rahi-idp/tests/revocation_durable.rs"
  - "crates/rahi-store/tests/dependency_identity.rs"
extends:
  - { spec: "010-workspace-and-core-types", unit: "Cargo.toml", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "deny.toml", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "crates/rahi-types/src/config.rs", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: "crates/rahi-types/tests/config.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/Cargo.toml", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/Cargo.toml", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/error.rs", nature: amending }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/lib.rs", nature: additive }
  - { spec: "016-store-binary-values-and-extensions", unit: "crates/rahi-store/tests/blob.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/bearer.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: amending }
  - { spec: "038-native-clients-and-bearer-revocation", unit: "crates/rahi-idp/tests/native.rs", nature: amending }
  - { spec: "042-ledger-lifetime-identity", unit: "crates/rahi-ledger/tests/identity.rs", nature: additive }
  - { spec: "038-native-clients-and-bearer-revocation", unit: "crates/rahi-idp/src/revoke.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/restore.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/restore.rs", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: "crates/rahi-ops/tests/rauthy_restore.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/verbs.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/tests/cli.rs", nature: amending }
  - { spec: "035-denials-survive-shutdown", unit: "crates/rahi-cli/tests/shutdown.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/first_boot.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "docker/Dockerfile", nature: amending }
  - { spec: "031-single-container-packaging", unit: ".github/workflows/image.yml", nature: additive }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "docker/runtime.Dockerfile", nature: amending }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "CHANGELOG.md", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/statefulset.yaml", nature: amending }
  - { spec: "037-identity-recovery-and-live-proof", unit: ".github/workflows/live.yml", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: amending }
  - { spec: "023-observability", unit: "crates/rahi-edge/src/obs/metrics.rs", nature: additive }
  - { spec: "036-manifest-and-schema-evolution", unit: "crates/rahi-cli/tests/evolution.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "docker/smoke.sh", nature: amending }
references:
  - { unit: { kind: file, path: "docs/design/01-consumer-contract.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/02-operational-prerequisites.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/04-patched-adoption-producer-requests.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/05-patched-adoption-delivery-plan.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/06-owner-decision-packet-2026-09-23.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/07-owner-decision-packet-rev3-2026-09-23.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/09-owner-decision-packet-rev4-2026-09-23.md" }, role: context }
summary: >
  rahi's application store runs hiqlite 0.14.0 through a root git patch that
  registry consumers never inherit, and its co-deployed identity provider
  runs upstream Rauthy 0.36.2. Published downstream builds exist for both,
  hiqlite-patched 0.15.0-patched.1 and rauthy-patched 0.36.2-patched.2, each
  qualified by its producer at N=1. This spec adopts exactly those two
  artifacts for the N=1 cell under a narrow recorded exception to 011's
  no-fork rule. It crosses the one incompatible on-disk boundary (the cache
  raft log) by relocating the app store behind a permanent fence that every
  pre-043 binary refuses at its old path, installed whole and verified
  quiescent before anything moves, and a second fence at rahi's rendered
  Rauthy environment that makes every published pre-043 supervisor that
  reads it afterwards exit before it spawns Rauthy; it names what neither
  fence can stop
  (an old process already past its read or its lock-free start phase, and
  the two destructive hiqlite variables in an old process's environment) as
  preconditions the operator establishes by stopping and removing every old
  process first. Every new-binary entry point takes its locks before it
  reads the state file; Rauthy moves its own cache under consent, and the
  resumable upgrade is released only on a Rauthy build whose interrupted
  move is repaired. It keeps every revocation accepted before the upgrade
  refused by a permanent issued-at floor that needs no historical lifetime,
  bounds every admitted token by an enforced lifetime ceiling and a hard
  86,400-second maximum, keeps durable revocations against a backward clock
  step after any prune (retained, or pruned under a persisted watermark, by
  owner choice), states the restore boundary, including what a stale Rauthy
  restore revives, turns a proven terminal storage failure into a
  bounded exit, and reports every stop's observed outcome with a non-zero
  exit when completion is not confirmed. It changes no topology and claims
  no N=3 support.
---

# 043: Patched dependency adoption

## 1. Purpose

Constitution IX puts nothing durable in the cache group, and 011 B-6
requires the released hiqlite from the registry, never a fork or a patch.
The lock-handler fix rahi needs (upstream #352) is still unreleased
upstream, so 011 D-12 carries it as a root `[patch.crates-io]` that no
registry consumer inherits. A downstream line, `bartekus/hiqlite`, has
published `hiqlite-patched 0.15.0-patched.1` with that fix plus durability,
startup and restore repairs, and `bartekus/rauthy` has published a Rauthy
0.36.2 build on it. Both producers qualify N=1 only.

This spec is the governed route to those artifacts for the N=1 cell: which
identities are admitted (B-1, B-2); how the incompatible cache boundary is
crossed, fenced, resumed and abandoned (B-3 to B-5a); how every
new-binary entry point is excluded and gated (B-4a); which revocations
survive it and every other cache loss, and where that stops (B-6 to B-6c);
what a terminal storage failure does (B-7, B-8); and how long a stop may
take and how its outcome is observed and reported (B-9, B-10). An N=3
composition (spec 044, draft) is separate and consumes whatever release is
later qualified at N=3.

This is revision 4 of the draft; section 7.5 records what changed from
revision 3 (`abd66fd`) and why. Revision 1 (`5707f60`, draft PR #75)
held hiqlite's own lock files in the transition verb and armed an
old-version guard only after the cache move; section 7.3 records why both
were wrong. Revision 2 (`95622f1`) could proceed while a stopping pre-043
node still had its database open, trusted a destination's existence as
proof of a move, read its state before taking its lock, pruned revocations
by a lifetime a later deploy could raise, and left a directly started
pre-043 supervisor free to spawn Rauthy; section 7.4 records those and what
replaced them. Revision 3 claimed the supervisor fence excluded every
pre-043 supervisor, left the two hiqlite variables that act before any
lock or marker unstated, and pruned revocations in a way a backward clock
step after the prune undoes.

## 2. Territory

The workspace dependency declaration and supply-chain policy (010,
amending); the app store's directory in the core configuration type (010,
amending: `Config::hiqlite_dir` moves, B-4); the store's error mapping and
the SQL tables this spec adds (011, amending and additive); one 016 test
that encoded the old engine's error swallowing (amending); the bearer check
and the revocation store (025, 038, amending; 021's crate root, additive);
the new transition verb, the cell lock and the stop record in `rahi-ops`
(`src/upgrade.rs`, `src/cell_lock.rs`, `src/stop.rs`, new) with CLI wiring,
the rendered Rauthy environment's path (031, amending, B-5),
including the new verb in 030's argv parser (`verbs.rs`, amending: per 030
D-9, extending `VERBS` belongs to the spec that adds the verb, and 030
AC-2's required set is derived from it) and the one gate every store-opening
verb passes through (`rahi-cli/src/lib.rs`, `serve.rs`, amending);
`rahi-ops/src/lib.rs`'s lock and directory helpers (030, amending);
preflight's reported bound and restore's floor and fence (030, amending);
`serve`'s gating, terminal exit, stop record and exit status (030, 035,
amending); the supervisor's cell lock, Rauthy consent, stop recording and
exit status, and `first-boot`'s fence on a fresh volume (031, amending); both Dockerfiles' Rauthy pin (031, 039,
amending); the operator README and StatefulSet grace (032, amending); the
live workflow's upgrade and old-version legs (037, additive).

## 3. Behavior

Terms.

- **L** is the access-token lifetime ceiling the manifest declares
  (`access_token_lifetime_secs`, 038 B-6). 038's preflight reads each
  declared client's lifetime back from Rauthy and fails when one exceeds
  L; B-6 below makes the bearer check enforce it too, so L bounds every
  token the cell admits, whatever Rauthy is configured to issue.
- **V**, the accepted validity, is `denylist_ttl(L)` = `L + 2 *
  LEEWAY_SECONDS` = `L + 120` seconds (038 D-7). With the manifest default
  `L = 600`, `V = 720`. `denylist_ttl` is the only implementation of V
  (FR-006).
- **L_max** is `MAX_ACCESS_TOKEN_LIFETIME_SECS` (86,400), the upper bound
  the manifest's validation enforces on L (`rahi-kernel` `manifest.rs`,
  rauthy's own client limit). The bearer check refuses a token whose `exp
  - iat` exceeds it as a separate, hard-coded check that does not read the
  manifest (B-6), so no build of this version admits one whatever L a
  manifest declares. **The prune horizon**, used only under P-9 option
  (ii) (B-6), is `V(L_max)` = 86,520 seconds, kept in SQL and raised (never
  lowered) at each boot to the running build's value.
- **The legacy path** is `<data>/hiqlite`, where every pre-043 binary
  (v0.1.0, v0.2.0) opens the app store. **The app store** is
  `<data>/app-store`, where this version opens it. **The fence** is the
  legacy path reduced to one file, `<data>/hiqlite/state_machine/lock`,
  whose content names why it exists (`rahi-upgrade-cache <id>` or
  `rahi-fence <version>`). **Debris** is anything else a refused pre-043
  start leaves under the legacy path (D-P14: directories, `lock.hql`, and
  non-empty WAL and `meta.hql` files).
- **The supervisor fence** is `<data>/rauthy/rauthy.env`, the path where
  every pre-043 `supervise` reads the Rauthy environment `first-boot`
  rendered (031 B-1), turned into a directory holding one file, `FENCE`.
  This version renders that environment at `<data>/rauthy-env/rauthy.env`
  instead (B-5, P-10).
- **Identity** of a file or directory is its `(st_dev, st_ino)` pair.
- **The aside directory** is `<data>/upgrade-cache/aside/<id>/`, where
  T2 puts the app store's two 0.14 caches. It is outside the app store,
  so no hiqlite version inspects it (hiqlite reserves `pre-upgrade-*`
  names inside its own data directory, D-P20).
- **An evidence name** is `<data>/upgrade-cache/evidence/<id>/<seq>-<step>/<path>`:
  `seq` is a six-digit counter kept in `upgrade-cache.json`, allocated in
  the intent record of the move that uses it and never reused, `step` names
  the step (`t1e`, `t2`, `t3`, `abort`), and `<path>` is the entry's path
  relative to the directory it left. Every entry this version moves to
  evidence gets a fresh name, so a second occurrence of the same debris
  never meets the first (D-P19).
- **An old process** is any process running a pre-043 rahi binary, and any
  Rauthy such a process spawned, on this volume: a container, a `docker
  exec` or `docker run --entrypoint rahi` invocation, a supervisor started
  directly, and a restart policy that brings any of them back.

### Identities

- **B-1 (hiqlite).** The workspace declares `hiqlite = { package =
  "hiqlite-patched", version = "=0.15.0-patched.1", default-features =
  false, features = [the 011 B-6 set] }`. No `[patch]` section names a
  hiqlite package; `deny.toml` has no hiqlite allow-git entry; `Cargo.lock`
  resolves `hiqlite-patched` and `hiqlite-wal-patched` from crates.io with
  D-P1's checksums, no package named `hiqlite` or `hiqlite-wal`, and no git
  source, identically for `x86_64-unknown-linux-gnu` and
  `aarch64-unknown-linux-gnu`. `hiqlite-derive-patched` is absent while
  `macros` is off. The version stays exact until an owner decision relaxes
  it.
- **B-2 (Rauthy).** Both Dockerfiles carry the identical
  `ARG RAUTHY_IMAGE=ghcr.io/bartekus/rauthy-patched:0.36.2-patched.2@sha256:ea114a8bb743d578dea6d7800916ee43550939c749a2cf586f9abdc0d0c52478`
  with a comment naming the downstream build, upstream base `v0.36.2`
  (`dd61ac3c`), source `17132b94` and N=1. `0.36.2-patched.1` is never
  pinned. The image build asserts `rauthy --version` prints
  `rauthy 0.36.2-patched.2` and that `/usr/local/bin/rauthy` hashes to the
  platform binary in D-P1.

### Crossing the cache boundary

- **B-3 (refusal is the default).** A boot over a 0.14 cache log is refused
  by hiqlite, and rahi adds nothing that bypasses it.
  `HQL_CACHE_LEGACY_MOVE_ASIDE` present in rahi's own environment is a
  startup error naming B-4's verb; the supervisor never forwards an
  operator's value to Rauthy. `HQL_DANGER_RAFT_STATE_RESET` and
  `HQL_BACKUP_RESTORE` present in rahi's own environment are startup errors
  too (B-4a step (1)): hiqlite 0.15 reads both from the process
  environment when rahi opens the app store in process (`init.rs:29`,
  `backup.rs:74` of `0.15.0-patched.1`), and the first would delete the
  raft logs and snapshots of the store T3 or `serve` is opening. This check
  covers the process that makes it and says nothing about any other process
  (B-4's preconditions). This version never opens a store at the
  legacy path: a volume whose legacy path holds anything other than the
  fence and debris is refused by every entry point with an error naming
  B-4's verb, before anything is opened, written or spawned.
- **B-4 (the transition).** `rahi upgrade-cache --backup <archive>` is the
  only supported crossing. It is a state machine persisted in
  `<data>/upgrade-cache.json`, written by write-to-temporary, fsync, rename,
  fsync of `<data>`. Each step records its **intent** before acting and its
  **completion** after; recovery reads the last record. The verb never
  holds a hiqlite lock file through its own descriptor while it opens
  hiqlite in the same process (D-P6: hiqlite's advisory locks are per open
  file description, so the verb would contend with itself). No step
  replaces an existing path: every rename is a no-replace rename
  (`renameat2(RENAME_NOREPLACE)` on Linux, `renamex_np(RENAME_EXCL)` on
  macOS; `rustix` 1.x, already in the graph, exposes both), and a
  filesystem that refuses the flag refuses the step; there is no fallback
  to a plain `rename` (FR-011). The data directory is a mounted volume
  (031, 032), never the container's overlay layer.

  **Preconditions the verb cannot establish.** The operator establishes
  them before T0, the verb prints them before T1, and the README states
  them (D-P18, D-P20):

  1. Every old process is stopped, and the old container is removed with
     every restart source that could bring it back disabled (a restart
     policy, a unit file, a controller). This includes a pre-043
     supervisor started directly and every Rauthy it spawned.
  2. No old process on the volume, in any state, has
     `HQL_DANGER_RAFT_STATE_RESET` or `HQL_BACKUP_RESTORE` in its
     environment. hiqlite 0.14 acts on both before it takes any lock or
     meets the marker: the first sleeps ten seconds holding nothing and
     then deletes `logs/`, `logs_cache/` and both snapshot directories; the
     second removes the database, the snapshots and `logs/` (and on a node
     id other than 1 the whole data directory, the fence with it) (hiqlite
     H-7 answer, Q1 and Q2). In that phase the process holds no lock, has
     no marker and no SQLite file open, so T1 (c) sees nothing. Every
     published pre-043 rahi entry point refuses `HQL_BACKUP_RESTORE` before
     it opens the app store (`refuse_env_restore`, v0.1.0 and v0.2.0
     source) and none refuses `HQL_DANGER_RAFT_STATE_RESET`; a pre-043
     supervisor passes `HQL_BACKUP_RESTORE` to the Rauthy it spawns when a
     restore is pending (v0.2.0, 037 B-3), where it acts on Rauthy's
     directory. B-3's check of the new process's own environment cannot
     prove any of this about another process.

  T1 (c)'s quiescence check proves that no hiqlite 0.14 node that has
  reached its log store's start, running or stopping, has the legacy path
  open (hiqlite's H-7 answer calls this sufficient for a stopping node).
  It does not see an old process before that point, and the two fences
  stop only an old process whose read of the fenced path comes after the
  fence exists (B-5). The preconditions cover the rest; nothing in this
  version detects a violation of them, and no public hiqlite exclusion
  interface is required for them.

  | step | intent recorded | action | completion recorded | recovery if interrupted after the intent |
  |---|---|---|---|---|
  | T0 locks | none | B-4a's gate: take `<data>/cell.lock` and `<data>/transition.lock` exclusively, non-blocking, and hold both until exit; only then read the state file and inspect the layout | none | a held lock: refuse, change nothing |
  | T1 guard | `begin{id}`, `id` 128 random bits | (a) refuse if `upgrade-cache.json` names another unfinished transition. (b) Write `rahi-upgrade-cache <id>` to `<legacy>/state_machine/.rahi-guard-<id>`, fsync it, and `link(2)` it to `<legacy>/state_machine/lock`, then fsync the directory and unlink the temporary: the marker appears whole or not at all. `EEXIST` refuses: a pre-043 node is live or stopped uncleanly (the message says which from (c)'s probe); the existing marker is never modified. (c) **Quiescence**, after the marker is durable: `<legacy>/logs/lock.hql` and `<legacy>/logs_cache/lock.hql` are not held (a non-blocking probe that opens existing files only and creates none; an absent file reads as not held), and `<legacy>/state_machine/db/` holds no `-wal` and no `-shm` file (a pre-043 node closes SQLite after it releases both WAL locks and removes its marker, D-P12; SQLite removes them only when the last connection closes, the writer's and every connection of hiqlite's read pool, `state_machine.rs:117,317-330`, so their absence covers the whole pool), except that a `-wal` with no `-shm` is accepted when no process holds a POSIX lock on `hiqlite.db` (a non-mutating `F_GETLK` probe for a write lock over the whole file; every WAL-mode connection holds such a lock from its first read until its close has finished, so a `-wal` alone with no lock held is a last close an exit cut short, which the new store's first open recovers; D-36). (d) The marker still has the identity `link` gave it and its content is this `id` (a pre-043 start truncates the marker path in place with `File::create`, and a pre-043 clean stop unlinks it, D-P11). A failure of (c) or (d) refuses and **leaves the marker where it is**: while it carries this `id` a pre-043 start panics on it, and a marker a pre-043 node has truncated is that node's own. (e) Install the supervisor fence (B-5); the old rendered file goes to a fresh evidence name (step `t1e`). (f) Read `instant` from the wall clock | `guarded{instant, marker identity}` | a marker with this `id`: resume at (c) (the content proves provenance; `link` never publishes a partial file); no marker: redo (b); a marker with other content, including empty: refuse as in (b), and name the state as interrupted by a pre-043 node |
  | T1a verify | `verifying` | verify the archive with 030's read-only verification | `verified{digest}` | rerun; nothing on disk changed |
  | T2 relocate | `relocating{target, plan}` with `target` = the aside directory `<data>/upgrade-cache/aside/<id>/` and `plan` = every entry to move with its source path, destination path and identity, listed once | refuse, before recording the intent, when: the app store exists and is not an empty directory (`first-boot`'s layout creates it empty); `target` exists; any planned entry, or `<legacy>`, `<legacy>/state_machine`, `<data>` or `<data>/upgrade-cache`, is a symbolic link; any planned entry's `st_dev` differs from `<legacy>`'s; or `<legacy>`, `<data>/upgrade-cache` and `<data>` are not all on one device. Then move every child of `<legacy>` except `state_machine`, and every child of `<legacy>/state_machine` except `lock`, into the app store at the same relative path, except `logs_cache` and `state_machine_cache`, which go into `target`. The deterministic plan order is `logs` first, the other durable entries in path order, then `state_machine_cache` before `logs_cache` (hiqlite F-130). Moving `logs` first matters because D-P11 establishes that a pre-043 start opens and may truncate the WAL log before it checks the state-machine guard; after the move such a start can create only a new debris occurrence at the source. Fsync both parents after each rename. Debris that appears under `<legacy>` after the plan was recorded is moved once every planned entry has moved, each entry to a fresh evidence name recorded, with its identity, in an intent before its rename | `relocated`; `<legacy>` is now the fence | per planned entry, by identity and never by existence: the planned identity at the source means not moved (move it); at the destination means moved; a source path holding another identity beside a moved destination is debris (to a fresh evidence name, never deleted, never merged); a destination holding an identity the plan does not name, or a planned identity found at neither path, refuses and changes nothing (the volume was modified outside this verb). Per evidence move, the same rule on its recorded intent: its identity at the evidence name means moved, at the source means move it, at neither, or another identity at the evidence name, refuses |
  | T3 floor | `flooring` | open the app store in-process with 0.15, which binds its configured loopback addresses since hiqlite has no start mode without listeners (the verb holds no hiqlite lock of its own; `transition.lock` keeps every attaching verb away, B-4a); in one `txn` upsert the transition row, raise the floor (B-6b) to `before = floor(instant)` in whole seconds, and, under B-6 (ii) only, raise the prune horizon; shut the store down and require `Ok` | `floored` | an empty `<app store>/state_machine/lock` is this step's own unclean stop, because only a process holding `cell.lock` and `transition.lock` while the state is `flooring` can have opened the app store (B-4a): the verb requires the app store's `hiqlite-owner.lock` to be free, moves the marker to a fresh evidence name (step `t3`) and reruns T3; a marker with any other content is refused as foreign (a defensive branch: hiqlite writes only empty markers and T2 never relocates the guard, so only AC-5's synthetic case reaches it) |
  | T4 Rauthy | written by `supervise` | while the state is `floored`, `supervise` adds `HQL_CACHE_LEGACY_MOVE_ASIDE=true` to the Rauthy child's environment and Rauthy moves its own cache | `rauthy-done`, once Rauthy answers ready | a boot while still `floored` passes the consent again; once Rauthy's own format marker exists the variable is a no-op. An interruption inside Rauthy's own two renames is on this transition's normal crash path: with `hiqlite-patched 0.15.0-patched.1`, which renames `logs_cache` before `state_machine_cache`, it can leave a 0.14 cache snapshot that the next start restores without refusal (hiqlite F-130, committed at `8e4ec4b`; repair contract hiqlite 035 B-5). This spec does not repair it; it gates the release on it (B-4b) |
  | T5 serve | written by `serve` | at `floored` or `rauthy-done`, `serve` starts normally | `done`, after the first `/readyz` 200; the file is kept as history | none needed; `serve` is idempotent here |

  The fence and the supervisor fence are never removed by this version
  except by `--abort` before `flooring` (B-5a). A second run of the verb
  after `floored` changes nothing and exits `0` naming the state. The verb
  never opens, locks, renames, reads, copies or writes Rauthy's storage
  (its `logs`, `logs_cache`, `state_machine`, `state_machine_cache` and
  every other entry hiqlite or Rauthy writes under `<data>/rauthy`); the
  only path under `<data>/rauthy` it touches is the file `first-boot`
  renders there, `rauthy.env` (031 B-1, B-5). Rauthy's own transition is
  the producer's (its leg J).
- **B-4a (entry points, locks and gating).** Every entry point of this
  version that can open, attach to or reset the app store, or spawn Rauthy,
  passes one gate in this order, before it opens, writes or spawns
  anything: (1) refuse `HQL_CACHE_LEGACY_MOVE_ASIDE`,
  `HQL_DANGER_RAFT_STATE_RESET` and `HQL_BACKUP_RESTORE` in its own
  environment (B-3);
  (2) take its locks as the table says, non-blocking; (3) only then read
  `upgrade-cache.json` and inspect the legacy path, the supervisor fence
  and the app store, so every decision is made on a layout no other
  entry point of this version can change until the process exits; (4) when
  the legacy path is absent and there is no state file, create both fences
  (each by `link(2)` of a whole temporary, B-4 T1 (b)) before anything
  creates or opens the app store. Locks are taken once per process through
  one descriptor each, opened close-on-exec so Rauthy never inherits them,
  and held for the process's life; ownership passes inward and nothing in
  the same process opens them a second time.

  Every lock is taken non-blocking and a process that cannot take one
  refuses rather than waits, so no two entry points can deadlock. Two
  locks, because two questions: `cell.lock` says who owns the app
  store's node, and `transition.lock` says whether the layout may change.
  Only `upgrade-cache`, `--abort` and `restore` change the layout and take
  `transition.lock` exclusively; every other entry point takes it shared,
  so it cannot overlap them, and several may hold it together.

  | entry point | cell.lock | transition.lock | transition state it accepts | legacy path it accepts | notes |
  |---|---|---|---|---|---|
  | `upgrade-cache` | exclusive, to exit | exclusive, to exit | any; resumes | legacy store, partial, or fence | the only writer of T0 to T3 |
  | `upgrade-cache --abort` | exclusive, to exit | exclusive, to exit | `begin` to `relocated` only | legacy store, partial, or fence | B-5a; refused from `flooring` on |
  | `supervise` (and so the image) | exclusive, for its life; its in-process `serve` uses that ownership | shared, for its life | `floored`, `rauthy-done`, `done`, or no file | fence with debris, or absent (the gate creates both fences) | refuses before spawning Rauthy otherwise; reads Rauthy's environment only at the new path |
  | `serve` alone | exclusive, for its life | shared, for its life | as `supervise` | as `supervise` | Rauthy's consent is then the operator's |
  | `first-boot` | exclusive, to exit | shared, to exit | any | any | on a volume whose legacy path is absent and which has no state file, creates both fences before its layout creates the app store; otherwise writes only keys, rendered files and directories that are absent (031 B-1, B-2) and opens neither store. It takes the locks because it creates the fences and the app store's directory, and a concurrent `restore` or `upgrade-cache` must not see a half-built layout; in the image it runs alone, so the locks cost nothing |
  | `migrate`, `preflight`, `backup`, `ledger`, and every other verb that opens the store | exclusive when free; when another process holds it and the verb supports attaching, attaches without it | shared, for its whole attached life | `floored`, `rauthy-done`, `done`, or no file (D-22) | fence with debris, or absent (the gate creates both fences) | refuses at every other state, before attaching; since the lock is shared for the verb's life, no transition or restore begins while it is attached |
  | `restore` | exclusive, to exit | exclusive, to exit | `done` or no file | fence with debris, or absent | creates both fences before it resets the app store; refuses a volume whose legacy path holds a store |
  | a second instance of any of these | refused at a lock it cannot take (or attaches, as above) | | | | concurrent-start refusal, AC-5 |

  **The legacy path at a normal start.** An entry point that accepts the
  fence accepts debris beside it and changes none of it: removing files
  under a path a pre-043 process may be refusing on right now is its own
  race, and debris holds nothing this version reads. It reports each
  entry at start and exports `rahi_legacy_path_debris{entries}`. It
  refuses, naming B-4's verb and the path, when the marker is absent (except
  the empty abandoned fence D-32 reads as absent) or
  its content is not one of the fence contents, or when
  `<legacy>/state_machine/db/` holds any file (a store was placed at the
  legacy path, for instance by a pre-043 `restore` after an operator
  removed the fence). `upgrade-cache` moves debris to evidence at T2 and at
  no later step.

  Hiqlite's own locks are hiqlite's: the app store's `hiqlite-owner.lock`
  and WAL locks are held by the node that has it open and by nothing else.
  The ownership handoff inside the verb is therefore: `cell.lock` and
  `transition.lock` held from T0 to exit; no hiqlite lock held by the
  verb's own descriptors at any time; at T3 hiqlite takes its own locks at
  open and releases them at `Ok` shutdown. Between T2 and T3 nothing
  excludes pre-043 binaries except the two fences, and nothing needs to:
  they never look at the app store's path, at the legacy path they meet
  the guard, and their supervisor meets the supervisor fence (D-P7, D-P8,
  D-P14). A new `logs_cache` created at T3 is created inside the app store
  by the node that owns it; no lock on the old `logs_cache` inode is relied
  on for it.
- **B-4b (the release gate, P-12).** AC-4 requires every interruption of
  the transition, T4 included, to resume to AC-3's end state. The pinned
  Rauthy build cannot meet that at the interruption inside its own cache
  move (T4, hiqlite F-130). Implementation of this spec proceeds on the
  pins of B-1 and B-2. This spec is not flipped `complete`, and no release
  carrying it is qualified, until a hiqlite-patched release carrying
  hiqlite 035 B-5's move order (or an equivalent refusal of a snapshot
  without its log) is published, a Rauthy image built on it is published
  with its own provenance, and an owner decision amends B-1 and B-2 to
  those exact artifacts with the evidence of D-P1's kind. Nothing here
  selects those versions; the owner direction to adopt patched builds is
  not that decision. The N=3 work (spec 044) is not part of this gate. The
  state on 2026-09-23 (D-P20, D-P21): hiqlite's repair exists as an
  unreleased candidate (`048fcec`, pull request #37 at `26e2fa0`), no
  `hiqlite-patched` release carries it, and no Rauthy image is built on it;
  the gate is unchanged by a candidate.
- **B-5 (exclusion).** Four populations, four mechanisms.
  *Pre-043 binaries against the app store:* the guard written at T1, whole
  and verified quiescent before any change, and kept as the fence. A
  pre-043 hiqlite panics on it, never removes it (its clean stop removes
  only the marker it created itself, and B-4 T1 (d) refuses any T1 that
  overlapped one), and never reaches the app store, which is not at its
  path (D-P7, D-P14); its racing WAL task can leave debris under the fence
  path. Every published pre-043 verb that opens the store was run against
  a fenced volume from the v0.2.0 image: `serve` and `ledger verify` panic
  on the marker, `restore` and `preflight` refuse on it, and the default
  entrypoint's `migrate` waits in attach (D-P8, D-P14).
  *Pre-043 supervisors against Rauthy's directory:* the supervisor fence,
  for every supervisor whose read comes after it exists. Every published
  pre-043 `supervise` (v0.1.0, v0.2.0) reads `<data>/rauthy/rauthy.env`
  with `read_to_string` before it spawns Rauthy and exits when the read
  fails; a directory at that path fails it. **It is not a universal
  exclusion.** The read and the spawn are separate: `prepare_rauthy`
  (v0.1.0: `rauthy_command`) reads the file into an in-memory `Command`,
  and `supervise_with` spawns that `Command` later without reading the
  volume again (v0.2.0 `rahi-cli/src/lib.rs` `supervise`). A supervisor that
  read the file before T1 (e) and is delayed, paused or descheduled before
  its spawn can spawn upstream Rauthy after T1, after T4, or at any later
  point, and the fence cannot invalidate a command already built (D-P18).
  B-4's first precondition covers it: every old supervisor and child is
  stopped before T0. The residual guarantee is exactly this: **a pre-043
  `supervise` whose read of `<data>/rauthy/rauthy.env` opens that path at
  or after T1 (e)'s move of the old file to evidence fails that read
  (the path is absent, then a directory) and exits before it spawns
  Rauthy.** A read that opened the file before that move completes on the
  already open descriptor and is not stopped. This
  does not replace, and is not evidence against, the stopped-and-removed
  procedure; it narrows what a mistake in it can do.
  A pre-043 `first-boot` whose keys already exist skips a path that exists
  (executed on v0.2.0, D-P14); one that generates keys (`force`, an empty
  key directory, which an upgraded volume never has) tries to write the
  file over the directory and fails, so its entrypoint stops before
  `supervise` (source, not executed). T1 (e) installs
  it after the guard and before anything moves: write the rendered
  environment to `<data>/rauthy-env/rauthy.env` (temporary, fsync,
  rename), build `FENCE` in a temporary directory beside it, move the old
  file to a fresh evidence name (step `t1e`), and no-replace rename the
  directory into place; a crash between the last two leaves the
  path absent, which a pre-043 `supervise` also refuses, and the resume
  completes it. The v0.2.0 image's `supervise` run directly on such a
  volume exits `3` before spawning Rauthy and leaves Rauthy's directory
  unchanged (D-P14); v0.1.0's is established from source only.
  *This version against itself:* `cell.lock`, `transition.lock` and the
  state file (B-4a).
  *What rahi does not exclude:* an old process already past its read of
  the fenced path or inside hiqlite 0.14's lock-free start phase (B-4's
  preconditions); either hiqlite variable of B-4's second precondition in
  an old process's environment; a pre-043 Rauthy started outside any rahi
  binary (a bare `ghcr.io/sebadob/rauthy:0.36.2` container or binary
  pointed at the volume); and a new Rauthy given T4's consent while such a
  process is live (D-P3). From T4 on, Rauthy's directory is in 0.15 format
  and a hiqlite 0.14 process over it can destroy its raft metadata (D-P2).
  The README states B-4's preconditions and, for the last two cases, that
  no Rauthy outside the cell is started on the volume. The producer requests H-1, H-5 and
  R-4 (`docs/design/04-patched-adoption-producer-requests.md`) ask for
  mechanisms the producer can demonstrate against the old binary.
- **B-5a (abandoning and rolling back).** Before `flooring`,
  `upgrade-cache --abort` restores the pre-043 layout's **operational
  data**: every planned entry is returned to its original path, verified by
  identity, so its content is untouched; debris a refused old start created
  is moved into evidence first; the supervisor fence is replaced by the
  original rendered file from evidence; the guard is removed only when it
  still has the identity T1 recorded and this `id` as content; and an
  empty app-store directory is removed. The old image then starts as
  before. It is not a byte-identical volume. What remains, and is named in
  the verb's output and the README: `upgrade-cache.json` (state `aborted`,
  kept as history), `<data>/upgrade-cache/` with its evidence,
  `cell.lock`, `transition.lock`, `<data>/rauthy-env/` (read by nothing
  pre-043), and changed directory timestamps; the emptied aside directory
  stays under `<data>/upgrade-cache/`. From `flooring` on, the
  app store has been opened by 0.15, and the supported rollback is B-4's
  verified pre-upgrade archive restored into a fresh volume with the old
  image (030 restore, single-shot). The README states that an old binary
  started over a 0.15 store without the fence can destroy the SQLite raft
  metadata (D-P2), after which the volume is not trusted and the archive is
  the recovery; that removing the fence to satisfy a pre-043 `restore`'s
  "clear an unclean shutdown" message is unsupported; and that an archive
  written by this version restored by a pre-043 image is unsupported (030's
  restore compares migrations, not these chassis tables; not established
  by a probe).

### Revocation across cache loss

- **B-6 (durable revocation, bounded by construction).** Revocations taken
  by this version are written to SQL (a `jti` table and a subject table,
  each row carrying `revoked_at`) in the same `txn` as the revocation's
  ledger decision, and read on every bearer check. An in-process lookaside
  may accelerate reads; a miss falls through to SQL and never admits.
  **Admission.** Besides 025's and 038's refusals, the bearer check refuses
  a token: with no `iat`, or an `iat` or `exp` that is not an integer in
  `0..=u64::MAX`; with `exp < iat`, computed as a checked subtraction (no
  wrapping, no saturation); with `exp - iat > L_max`, a hard-coded check
  of the constant 86,400 that reads no manifest; with `exp - iat > L`; and
  with `iat > now + LEEWAY_SECONDS` (a token from the future, the same
  leeway 025 grants `nbf`). Every sum on the claims and the clock is a
  checked addition, and an overflow refuses. Of these, today's validator
  enforces none: it checks `exp + LEEWAY_SECONDS > now` (saturating), `nbf`
  when present, and reads `iat` only for the subject deny-list, which
  treats a missing `iat` as issued before a revocation (D-P16). So every
  admitted token satisfies `iat <= now + LEEWAY_SECONDS` and `exp - iat <=
  min(L, L_max)`, and validates at most until `iat + L + LEEWAY_SECONDS`.
  **Why a revocation row stops mattering.** A revoked token has `iat <=
  revoked_at + LEEWAY_SECONDS` (a self-revocation presents a token the
  check just admitted; an operator names a `jti` of a token that existed,
  and a subject row is by definition about tokens issued before
  `revoked_at`), and `exp - iat <= L_max`, so at a clock reading at or
  after `revoked_at + V(L_max)` = `revoked_at + L_max + 2 *
  LEEWAY_SECONDS` it is refused as expired, whatever L a later deploy
  declares. Revision 2 pruned at `V(L*)`, the largest L declared so far,
  which fails when L rises after a prune (7.4 item 4). **That argument
  holds only while the clock does not go back.** Revision 3 pruned at
  `revoked_at + V(L_max)`, and a backward step after the prune brings the
  token back: with no floor, a token `iat = 100`, `exp = 700`, L = 600,
  revoked at 200, its row pruned at 86,721, and the clock then set to 300,
  is admitted until 760, because its deny row is gone and nothing else
  refuses it (D-P17; 7.5 item 3). The floor does not help: a floor
  protects only tokens issued at or before it, and P-11 acts once, at the
  transition, so neither covers a token issued and revoked afterwards.
  **Retention or pruning (P-9, the owner chooses one of two exact
  texts).**
  - **(i) Retain (recommended).** This version never deletes a revocation
    row and stores no prune horizon. A revoked `jti` is refused for the
    life of the volume, whatever the clock does after the revocation.
    Cost: storage grows without bound, one row per `jti` revocation
    (each `POST /session/token/revoke` and each operator revocation by
    `jti`, 038 B-5) and at most one row per subject (operator revocations
    by `sub` and browser logouts under `logout_revokes_bearer`),
    each holding the key, `revoked_at` and SQLite's per-row overhead;
    lookups stay keyed reads on the primary key. The growth was not
    measured; the README states it and the metric
    `rahi_revocation_rows{kind}` reports it. Introducing pruning later is
    its own governed change and needs (ii)'s guard or an equivalent.
  - **(ii) Prune under a watermark.** A prune, at clock reading `P`,
    deletes the rows with `revoked_at + V(L_max) <= P` and, in the same
    `txn`, raises a durable `prune_watermark` to `P`; the watermark only
    rises and lives in SQL, so a restart, a cache loss and a lifetime change
    keep it, and a restore returns it together with the rows it describes.
    While `now < prune_watermark` the bearer check refuses every token
    `401` with 025 B-6's challenge and the process logs the gap and
    exports `rahi_clock_behind_prune_watermark_seconds`. Why it is enough:
    a token whose row was pruned at `P` is refused as expired at every
    `now >= P` (the argument above), and every token is refused at `now <
    P`. Cost: a clock that ran ahead and was then corrected refuses every
    bearer token until it catches up with the watermark, and the operator
    has no lever but waiting or restoring; the horizon of the Terms is kept
    and raised as they say, and a later build that raises `L_max` raises it
    at its first boot and, in the same `txn`, raises the floor (B-6b) to
    that boot's instant, since rows pruned under the old horizon cannot be
    recovered.

  Under either, a cache loss of any cause (this upgrade, a lost cache
  directory, a restart) removes nothing a check relies on.
  **The clock, what remains.** A subject row covers tokens with `iat <=
  revoked_at`; a backward step between a token's issue and its subject's
  revocation leaves that token admitted until its own expiry, at most `L +
  LEEWAY_SECONDS` after its `iat`, and a subject revocation fails safe
  under a backward step after it (tokens issued afterwards carry a smaller
  `iat` and are refused). A `jti` row does not depend on the clock under
  (i), and under (ii) only through the fail-closed watermark.
- **B-6a (revocations that exist only in the old cache).** They cannot be
  carried: the 0.14 cache is unreadable by 0.15 by design, no backup holds
  it, and 0.2.0 has no export. B-6b replaces them conservatively.
- **B-6b (the floor).** The store keeps one durable floor, `before`, in
  whole seconds, which only rises. Every bearer token whose `iat` is at or
  before `before` is refused `401` with 025 B-6's challenge (inclusive:
  `iat == before` is refused, `iat == before + 1` is admitted); a token with
  no `iat` is refused (B-6). T3 raises it to `floor(instant)`. It never
  lifts: it needs no claim about any token's lifetime, historical or
  current, because a token at or before `before` is refused whatever its
  `exp`, and one that has expired would be refused anyway. It lives in SQL,
  so a restart, a cache loss and a lifetime change keep it. **Why
  `instant` covers every lost revocation:** every revocation in the old
  cache was recorded by a pre-043 `serve` before T1 found every pre-043
  node gone and put the guard in place, so its `revoked_at < instant`; it
  named tokens Rauthy had already issued, and in the N=1 cell Rauthy and
  rahi read one host clock, so their `iat <= revoked_at < instant`. A token issued by a pre-043
  cell has `iat <= instant` unless the clock stepped backwards, since the
  old cell stopped before T1. The assumption is that the wall clock did not
  step backwards between the last pre-043 issue or revocation and
  `instant`. **If it did**, by Δ seconds: a token issued or revoked by the
  old cell can carry an `iat` up to Δ after `before`, so a revocation that
  lived only in the old cache stops protecting a token whose `iat` falls in
  that gap, and that token is admitted until its own `exp +
  LEEWAY_SECONDS`: at most Δ + L + 60 seconds of clock time after the
  upgrade. The README states the assumption and the consequence. P-11 is
  the conservative, clock-independent alternative, offered for the owner's
  choice and not part of this text unless accepted. Retaining revocation
  rows (B-6 (i)) does not narrow this gap: the revocations it concerns were
  in the old cache and never in SQL, so no row exists to retain.
  Consequence, stated in the README and the release notes: every bearer
  access token issued before the upgrade is refused from the transition on;
  a native client must refresh; a refresh presented before the refresh
  token's own `nbf` (Rauthy sets it to `issued_at + L - 60`) makes Rauthy end
  that user's sessions and tokens, so the user logs in again; browser
  sessions keep their Rauthy session and pay 022's renewal round trip.
  Revocations Rauthy enforces itself (038 D-8's session end) are in
  Rauthy's database and survive the move-aside: sessions, refresh tokens
  (browser and device) and `issued_tokens.revoked` are SQL-backed, with the
  session's cache entry only a copy (D-P21).
  **What Rauthy's cache move loses, stated in the README and the release
  notes (D-P21, the producer's inventory, read from source).** Rauthy's
  cache is disk-backed by default, and a normal restart of a release build
  keeps everything in it except its HTML and application caches; so these
  are new losses at the upgrade, not losses the cell already has at every
  restart. The list below omits the producer's ATProto and PAM entries,
  which rahi's rendered configuration does not name; if either is in use,
  its cache-only state is lost too: authorization and ToS-await codes,
  device codes, WebAuthn and
  MFA-modification challenges, proof-of-work challenges, DPoP nonces, every
  IP ban, manual and automatic alike (Rauthy records no difference),
  failed-login counters, credential-stuffing windows, rate-limit windows,
  upstream-provider callback state, and a client's previous secret during
  its rotation window. Logins and challenges in progress restart. Bans can
  be carried by the operator: list them with `GET /auth/v1/blacklist`
  before the upgrade and re-apply each with `POST /auth/v1/blacklist` and
  the same expiry after it; failed-login counters cannot be carried.
- **B-6c (the restore boundary).** A restore returns both databases to the
  archive's instant, so revocations taken after that instant are absent
  from the restored SQL and from Rauthy's restored database. Always: a
  restore of an archive written by a pre-043 version raises the floor to the
  restore instant, because that archive's revocations lived in a cache it
  does not carry (B-6a's case, not P-7's). Proposed (P-7): every restore
  raises the floor to the restore instant, so every access token issued
  before the restore is refused, which covers every access-token revocation
  taken after the archive instant. In both cases `restore` records the
  pending floor in its marker, and the first open after the restore raises
  it in one `txn` before `/readyz` can succeed. What no floor covers, stated
  as the boundary: a Rauthy-side revocation (a session or refresh token
  ended after the archive instant) comes back with Rauthy's restore, and
  that refresh token can mint new access tokens, issued after the floor and
  admitted, until it expires or is revoked again.
  **What a restore forgets, and what compensates.** The floor, the
  revocation rows and, under B-6 (ii), the prune horizon and the watermark
  return to the archive's values. Lost with
  the archive: revocation rows written after its instant, and any floor
  raise after it (only a restore raises the floor after T3). The pending
  floor compensates for both when it is raised (always for a pre-043
  archive; for every archive if P-7 is accepted), because the restore
  instant is later than every lost raise and every lost revocation; under
  B-6 (ii) the first boot then raises the horizon to the running build's
  value. Without
  P-7 a token revoked after the archive instant, or covered only by a lost
  raise, is admitted until its own expiry, at most L + 60 seconds after
  its `iat` (B-6). The restore instant is read after the archive is
  verified and before the first byte of the volume changes; B-6b's clock
  assumption applies to it.
  **What Rauthy's restore revives, and what no rahi floor stops (D-P21,
  the producer's reading of its source; not executed by rahi).** Rauthy's
  restored database is older than the state it replaces, so it revives
  what was removed after the archive instant: deleted or expired sessions,
  deleted refresh tokens (browser and device), `issued_tokens` revocations,
  disabled users and clients, deleted API keys and upstream providers, and
  superseded client secrets and password hashes; it forgets users, clients
  and keys created after the archive. A revived refresh credential can mint
  a new access token at Rauthy; that token's `iat` is after the floor, so
  rahi's floor and deny rows admit it, and no other relying party is
  covered by either. When the volume already holds Rauthy's cache (a
  restore in place rather than into a fresh volume), Rauthy applies the
  hand-off of 037 B-3 in that directory and keeps its cache, which is then
  newer than the restored SQL: a cached session copy wins over the restored
  row for up to four hours, and bans and counters survive. This
  obligation is **open**: 043 states it and does not close it. The
  producer has proposed an offline invalidation step for a restored
  instance (its `restore-invalidate`, not implemented, awaiting its own
  owner's policy decision); adopting one is a later change.

### Terminal storage failure

- **B-7 (the app store).** `rahi-store` maps hiqlite `Error::NodeFailed` to
  a distinct terminal error. On the first one, `serve` fails `/readyz`,
  runs its ordinary stop (B-9), records the stop reason `storage_terminal`
  (B-10), and exits `3`, the existing infrastructure code of the four-code
  contract (010), which is not widened.
- **B-8 (Rauthy under the N=1 supervisor).** 031 B-3 stands: Rauthy exits,
  the cell exits. A Rauthy that is up and unready, transient or not, fails
  rahi's readiness and never ends the process; this release adds no
  persistent-unready restart heuristic (D-5). A machine-readable terminal
  signal from Rauthy, when its producer ships one, is adopted by a later
  change; nothing in this spec waits for it.

### Stopping

- **B-9 (the budget, composed and measured).** A stop, on SIGTERM or on
  B-7's terminal failure, begins with the **readiness window** W
  (`READINESS_WINDOW`, 2 s): from its first moment `/readyz` answers 503
  `{"status":"stopping"}` whatever its dependencies say, and the listener
  keeps accepting for at least W, so a client watching readiness sees the
  cell leave before its port closes. W runs beside the stream drain; the
  first phase lasts `max(W, S)` (D-36). The stop phases and their
  configured bounds are: stream drain S (026 B-7, default 10 s),
  connection drain C (`DRAIN_BUDGET`, 10 s), denial drain D (035, 5 s),
  store shutdown H (hiqlite's caller-side wait, 15 s, after which
  `Client::shutdown` returns `Error::Timeout`), and Rauthy's stop R
  (`SHUTDOWN_TERM_GRACE`, 10 s). The **composition check** is a test over
  the configured values: `SERVE_GRACE >= max(W, S) + C + D + H`, and the pod's
  `terminationGracePeriodSeconds` and the documented `docker stop -t` are
  each `>= SERVE_GRACE + R`. With today's defaults the sums are 40 s and
  50 s, so both graces rise to those values (from 15 s and 30 s). The
  **workload check** is AC-7's measurement: under the declared workload,
  the largest measured time from SIGTERM to process exit, multiplied by 1.5
  (D-6), must not exceed the configured grace. Both checks must hold;
  neither alone is a bound, and a measured maximum is evidence about the
  declared workload only. The chassis never wraps `Client::shutdown` in a
  shorter timeout and then treats the node as stopped.
- **B-10 (observed outcome, inferred cause, exit status).** At boot the
  process rewrites `<data>/stop.json` as `{boot, started_at}`; on SIGTERM it
  adds `received_at`; on exit it adds the **outcome** and each phase's
  duration. Every write is write-to-temporary, fsync, rename, fsync of
  `<data>`, so a reader sees one whole record or the previous one. The
  process reports only what it observed:
  - **confirmed**: every phase finished inside its bound, no stream or
    connection was cut, every queued denial was ledgered,
    `Client::shutdown` returned `Ok`, and (under `supervise`) Rauthy exited
    `0` inside its grace. Exit `0`.
  - **unconfirmed**, with every reason that applies: `store_timeout`,
    `store_error`, `stream_drain_overrun`, `connection_drain_overrun`,
    `denials_abandoned{n}`, `serve_grace_overrun`, `rauthy_nonzero{code}`,
    `rauthy_killed` (the supervisor sent SIGKILL; witnessed by the process
    that sent it), `storage_terminal`. Exit `3`.

  The next boot classifies the previous one from the record it left:
  an outcome is taken as written; `started_at` with no `received_at` is
  **stopped without a recorded signal**; `received_at` with no outcome is
  **incomplete after SIGTERM**; a record for an older boot, or none, is
  **no record for the previous boot**. None of the last three names a
  cause: a SIGKILL, a crash, a power loss and an interrupted write all
  produce them. A cause is labelled **forced kill, witnessed** only when a
  witness record names that boot: the supervisor writes one for the Rauthy
  child it kills, and a test harness writes one for the process it kills.
  The next boot logs the classification and exports it as
  `rahi_previous_stop{outcome, cause}` with `cause` one of `recorded`,
  `witnessed_kill` or `unknown`.

## 4. Functional requirements

- **FR-001.** `tests/dependency_identity.rs` reads `cargo metadata --locked`
  for both Linux targets and fails on any hiqlite package other than B-1's
  two, any git source, or a checksum different from D-P1.
- **FR-002.** The image build fails when the two `RAUTHY_IMAGE` values
  differ, when `rauthy --version` differs, or when the binary hash differs.
- **FR-003.** The transition is a library function with an injectable fault
  point after every intent and every action of B-4, including after each
  single rename of T2, after the guard's temporary write, its fsync, the
  `link`, the directory fsync and the `guarded` record, after each of
  the supervisor fence's four steps, and after the intent and after the
  rename of every move to an evidence name, run against real stores in
  temporary directories.
- **FR-004.** The bearer check reads revocation state and the floor through
  the store handle, so a test can delete the cache directories and observe
  refusals hold.
- **FR-005.** `NodeFailed` is produced in tests by a real storage fault
  (the data directory made unwritable under a running node, or a torn WAL
  record), never by a mocked client.
- **FR-006.** V has one implementation (`denylist_ttl`), used by preflight
  and every test, and by pruning under B-6 (ii), which reads it only as
  `V(L_max)`; no floor reads V. Under B-6 (i) no code path deletes a
  revocation row, and a test asserts the tables only grow across a
  simulated day of revocations, a restart and a backward clock step.
- **FR-007.** The composition check of B-9 is a unit test over the
  constants and the shipped manifests, with the first phase taken as
  `max(W, S)`.
- **FR-008.** B-4a's gate is one function in `rahi-ops`, called by every
  entry point in its table before anything else touches the volume, and it
  takes its locks before it reads the state file or inspects the layout; a
  test enumerates the CLI's verbs (030 D-9's `VERBS`) plus `first-boot`
  and fails on one that reads the state file, opens the store, or spawns
  Rauthy without it, or that reads before locking. A test asserts
  `first-boot` opens neither store.
- **FR-009.** Every exit path of `serve` and `supervise` carries B-10's
  outcome into its exit status: `Booted::shutdown` returns the store's
  shutdown result, the drains report overruns, and the supervisor's
  SIGTERM path returns non-zero on a serve overrun, a serve error, a Rauthy
  kill or a Rauthy non-zero exit (today all four return `0`, D-P9).
- **FR-010.** The old-version legs of AC-4 and AC-5 run the real v0.2.0
  image by digest, `ghcr.io/statecrafting/rahi-hello-cell:0.2.0@sha256:494a566d1ea97aa348a0ccbe0adda4a87522f0b67a87518a46f980d68b66f06b`,
  and the real v0.2.0 `rahi` binary from it, in the live workflow; the
  workspace takes no dependency on hiqlite 0.14 to test against it.
- **FR-011.** Every rename this spec adds is a no-replace rename through one
  helper; on a filesystem that rejects the flag the helper returns an error
  and no caller falls back to a plain rename. A test proves a no-replace
  rename onto an existing file or non-empty directory fails and changes
  neither.
- **FR-012.** A pre-043 node's interleavings with T1 are reproduced
  deterministically in the library tests by a helper that performs exactly
  the pre-043 operations in each order that matters: holding
  `logs/lock.hql` across the marker check; truncating the marker path with
  `File::create`; unlinking it; leaving `-wal` and `-shm` beside the
  database after releasing both WAL locks (D-P11, D-P12). The live
  workflow repeats the real-binary interleavings of D-P12 and D-P13.
- **FR-013.** Every move to evidence goes through one helper that
  allocates `seq` in the intent it records, creates the evidence name's
  step directory, and renames through FR-011's helper. A test repeats the
  same debris three times with interruptions after the intent and after
  the rename (D-P19's sequence) and asserts three distinct names, each
  holding its own bytes, recovery by identity, a refusal when the evidence
  name holds an identity the intent does not name, and that nothing is
  ever replaced.
- **FR-014.** A deterministic clock test drives the bearer check and the
  revocation store (not a model) through D-P17's timelines: the post-prune
  rollback counterexample, 7.4 item 4's lifetime increase, the future-`iat`
  and overflow boundaries, and, under B-6 (ii), a restart between the prune
  and the backward step. The same test run against revision 3's pruning
  rule must fail on the counterexample.

## 5. Acceptance criteria

Every criterion runs against the real hiqlite and, where named, the real
patched Rauthy image and the real v0.2.0 image; none substitutes a mock for
storage or identity. A required leg that did not execute fails its job.

- **AC-1 (graph).** FR-001 passes; `cargo deny check` passes with no
  hiqlite allow-git entry and no new duplicate; `cargo test --workspace
  --locked` passes, with 016's extension test asserting the refusal as an
  error.
- **AC-2 (image).** FR-002 passes on `linux/amd64` and `linux/arm64`.
- **AC-3 (transition).** On a volume and an archive produced by the v0.2.0
  image: the new image without the verb refuses before spawning Rauthy and
  changes nothing; the verb without a verifying archive refuses and changes
  nothing; with it the state reaches `floored`, the next `supervise` reaches
  `done`, both caches are aside (the app store's by the verb, Rauthy's by
  Rauthy), the legacy path is the fence, and a second boot needs nothing;
  app rows, a logged-in principal's `sub`, `ledger verify --full` and the
  key set are unchanged.
- **AC-3a (fresh volume).** On an empty volume the new image's first boot
  creates both fences before the app store, reaches ready without the verb,
  and a v0.2.0 image started afterwards on that volume, with its default
  entrypoint and with `rahi supervise` and `rahi serve` run directly,
  serves nothing, spawns no Rauthy, and changes no path under the app
  store or under Rauthy's storage.
- **AC-4 (interruption, resumption, repetition).** For every fault point of
  FR-003, and for each persistent state `begin`, `guarded`, `verifying`, `verified`,
  `relocating` (after each single rename), `relocated`, `flooring` (with
  the node killed while open), `floored`, `rauthy-done` and `done`:
  (a) a rerun of the verb, or the next new-image boot for T4 and T5,
  reaches AC-3's end state; (b) a rerun after each **completed** state
  changes nothing; (c) at no point does `serve` answer a request before
  `floored`, and `supervise` spawns no Rauthy before `floored`; (d) the real
  v0.2.0 image started with its default entrypoint on the volume, and the
  real v0.2.0 `rahi serve`, each fail to serve, spawn no Rauthy from
  `guarded` on, and leave the app store's tree (paths and content hashes)
  and the fence unchanged; at `begin` without a guard they may serve on the
  untouched legacy store, after which a rerun of the verb completes with an
  `instant` read after that run; the same holds for the real v0.2.0
  `rahi supervise` run directly, which also spawns no Rauthy from `guarded`
  on; (e) `--abort` from every state it accepts returns every planned entry
  to its path with its identity, leaves exactly B-5a's named side effects,
  and yields a tree the v0.2.0 image serves with its rows; it is refused
  from `flooring` on; (f) at T2, each of these refuses before its intent
  is recorded, or at recovery, and changes nothing: a non-empty app store,
  a symbolic link among the planned entries, an entry on another device, a
  destination that holds an identity the plan does not name, and a planned
  identity found at neither path; a duplicate source with content beside a
  moved destination goes to evidence with its bytes intact, and the same
  debris recreated by two further refused v0.2.0 starts goes to two further
  evidence names, nothing replaced (FR-013); after T2 the app store holds
  no entry named `pre-upgrade-*` and the app store's two 0.14 caches are in
  the aside directory. (g) With the
  pinned Rauthy build, a crash injected between Rauthy's two cache renames
  is run and its outcome recorded; the criterion passes only on a build
  that meets B-4b. *(g) is waived by the owner on 2026-10-08 (D-36); the
  gap is a documented limitation.*
- **AC-5 (exclusion and concurrency).** With a live v0.2.0 cell the verb
  refuses at T1 and changes nothing but the guard's temporary, naming a
  live node; with a v0.2.0 cell stopped uncleanly (its marker left), it
  refuses naming an unclean stop and leaves the marker in place; FR-012's
  interleavings each refuse at T1 (c) or (d) and leave the marker as B-4
  says; a real v0.2.0 node stopped cleanly while T1 runs, at offsets
  covering its WAL-lock release, marker removal and SQLite close (D-P12),
  never yields a `guarded` record while its database is open, and no path
  under the legacy store changes after a `guarded` record; a real v0.2.0
  node started at offsets around T1 (D-P13) never serves after a `guarded`
  record. Two new-image processes of any two entry points of B-4a started
  together, including `first-boot` with `upgrade-cache`, `restore` with
  `first-boot`, and an attaching verb with `upgrade-cache` and with
  `restore`: exactly one proceeds and the other refuses at a lock or
  attaches as B-4a allows; no entry point acts on a state file it read
  before its locks. A marker in the app store with foreign content refuses
  T3. A normal start over a fence with debris starts, reports the debris
  and changes none of it; over a legacy path with a database file it
  refuses. Every entry point of B-4a with `HQL_CACHE_LEGACY_MOVE_ASIDE`,
  `HQL_DANGER_RAFT_STATE_RESET` or `HQL_BACKUP_RESTORE` in its own
  environment refuses before it takes a lock and changes nothing. The
  verb's output and the README carry B-4's preconditions word for word.
  B-4's preconditions themselves are not tested as enforced: no test
  claims to detect an old process past its read or in its lock-free start
  phase.
- **AC-6 (revocation, not weakened).** A token revoked by `jti` and one by
  subject: (a) revoked before the upgrade, in the 0.14 cache, are refused
  after it, and still refused at `instant + V`, `instant + 2V` and after a
  restart; (b) revoked after the upgrade, are refused across a restart,
  across deletion of both cache directories, and until its own expiry,
  including after a deploy that lowers L and after one that raises it (7.4
  item 4's timeline: L = 600, a token with `exp - iat = 3600` revoked at
  `r`, L raised to 3600 at `r + 1000`: refused until its expiry), and after
  a backward clock step that follows the point at which revision 3 would
  have pruned its row (D-P17's counterexample, FR-014): under B-6 (i) by
  its retained row, under B-6 (ii) by the watermark, including across a
  restart between the prune and the step; (c) the boundaries hold: `iat ==
  before` refused, `iat == before + 1` accepted, no `iat` refused, `exp <
  iat` refused, a token with `exp - iat == L` accepted and `L + 1` refused,
  `exp - iat == 86,401` refused with L at its maximum, `iat == now + 60`
  accepted and `now + 61` refused, and claims near `u64::MAX` refused
  without overflow;
  (d) a restore of
  a v0.2.0 archive by the new image refuses a token issued before the
  restore; (e) if P-7 is accepted, a token revoked after a backup point is
  refused after restoring that backup, and the floor after any restore is
  at least the archive's; (f) if P-11 is accepted, a token signed under a
  key published before the transition is refused whatever its `iat`.
  B-6c's Rauthy-side boundary (including a revived refresh credential and
  an in-place restore's surviving cache) and B-6b's backward-step
  consequence are documented, not tested as closed.
- **AC-7 (stop, graceful).** FR-007 passes. Then a bounded series under the
  declared workload (streams open up to 026's per-identity limit, a
  200-denial backlog in flight, Rauthy running) records per run each
  phase's duration, the outcome, time to exit, and time to both owner
  locks' release. **Every run of this series must be confirmed**; a series
  with any unconfirmed run, or one whose measured maximum times 1.5 exceeds
  the configured grace, fails this criterion. A graceful stop records the
  `readiness_window` phase, and `/readyz` asked after SIGTERM answers 503
  `stopping` for at least W before the listener closes.
- **AC-7a (stop, unconfirmed and unrecorded).** Separately, each exits `3`
  with its reason recorded: the store's shutdown made to overrun
  (`store_timeout`); a phase made to overrun (`stream_drain_overrun` or
  `connection_drain_overrun`); Rauthy made to ignore SIGTERM
  (`rauthy_killed`, with the supervisor's witness). The harness SIGKILLs a
  process after SIGTERM and the next boot classifies **incomplete after
  SIGTERM** with cause `witnessed_kill`; the same state without the
  harness's witness classifies with cause `unknown`. Every next boot
  succeeds with no manual step. These runs never count toward AC-7.
  *Waived by the owner on 2026-10-08 (D-36): "every next boot succeeds
  with no manual step" for a kill or `store_timeout` before the app
  store's shutdown returned (D-20 (c)); the rest of AC-7a stands.*
- **AC-8 (terminal).** FR-005's fault makes `serve` fail `/readyz`
  (answering 503 `stopping` for at least B-9's W before its listener
  closes), record `storage_terminal`, and exit `3` within B-9's bound; denials queued at the
  fault are ledgered or counted abandoned; a boot after the fault is
  cleared is ready. A Rauthy held unready does not end the process.
- **AC-9 (live).** The live workflow (037) passes with
  `RAHI_REQUIRE_RAUTHY=1` against the image built from this change on both
  architectures it builds, runs AC-3, AC-3a, AC-4 (d) and (g) and AC-5's
  v0.2.0 legs, and reports zero skipped required legs. *AC-4 (g)'s leg is
  waived by the owner on 2026-10-08 (D-36) and is not a required leg; the
  v0.1.0 transition legs are not required since D-32.* A v0.1.0 leg runs
  when a v0.1.0 image is still published; if it is not, the leg is
  reported unexecuted with the reason, and v0.1.0's exclusion stays
  source-established.

## 6. Out of scope

N=3 in any layout (spec 044, and a later adoption of an N=3-qualified
release); any change to hiqlite or Rauthy source; choosing the repaired
versions B-4b waits for (a later owner decision); enabling hiqlite's
`auto-heal`; S3 upload outcome reporting; replacing 030 D-2's file-level
restore with hiqlite's repaired restore; a Rauthy terminal-storage signal
and a producer-side downgrade fence, which are producer requests and not
prerequisites; an in-place rollback after `flooring`; detecting an old
process before its first read or lock (B-4's preconditions), and a public
hiqlite exclusion interface for it (hiqlite D-17); invalidating Rauthy
sessions and refresh credentials after a stale restore (B-6c).

## 7. Resolved decisions

- **D-1 (2026-09-23, owner direction; the dependency exception).** Adopt
  exactly the two published, provenance-pinned artifacts of B-1 and B-2
  through a narrow recorded exception to the existing dependency
  restrictions. 011 B-6, 011 D-10 and 037 section 6 stand as written and are
  suspended for these two artifacts only; at approval the same entry is
  recorded in 011 (D-13) and cross-referenced in 037. Rahi authors no
  change to either and maintains no fork; a later version is its own
  governed adoption; 011 D-12's patch and allow-git entry end here.
- **D-2 (2026-09-23, owner direction; scope).** Deliver and qualify N=1
  first, with no N=3 support claim. `deploy/n3`, 032's co-located overlay,
  never run on three pods, is labelled unqualified in `deploy/README.md`,
  the consumer contract and the release notes.
- **D-3 (2026-09-23, owner direction; revocation).** Durable SQL revocation
  for future revocations, retaining the full accepted-token validity window
  V. B-6 and B-6b are the mechanism.
- **D-4 (2026-09-23, owner direction; consent).** Explicit, resumable
  upgrade consent and a verified pre-upgrade backup, preserving store
  separation. B-4, B-4a and B-5 are the mechanism.
- **D-5 (2026-09-23, owner direction; Rauthy readiness).** Transient
  unready responses stay distinct from proven terminal failure, and this
  release adds no persistent-unready restart heuristic.
- **D-6 (2026-09-23, owner direction; headroom).** The 50 percent margin is
  qualification headroom over the measured workload, alongside a validated
  composition of the configured phase budgets (B-9).

These record direction. Approval of this text, the implementation contract
that carries them out, is a separate owner act; the packet is
`docs/design/09-owner-decision-packet-rev4-2026-09-23.md`, which supersedes
06 and 07.

None remains open: D-7 to D-13 record the owner's approval and choices.

- **D-7 (2026-09-23, owner decision; the implementation contract).** The
  owner approves this spec as committed at
  `344782571d179e3f138afb0bebe04bf3c9dd197d` (git blob
  `6cf02a3363db1cd14eb68198a4a823a35666cbd0`), revision 4, as the
  implementation contract, on packet
  `docs/design/09-owner-decision-packet-rev4-2026-09-23.md`. The approval
  includes revision 4's design corrections (7.5), B-4's operational
  preconditions, B-6b's transition limitation, and B-6c's stated open
  boundary. 043 is `approved`. Recording it changes that blob only by the
  status, the line above that listed P-7 to P-12 as open, and D-7 to D-13. A separately
  authorized build records 011 D-13 and 037 D-10 with the text of packet 06
  section 1.2 at build step 1; this entry records neither.
- **D-8 (2026-09-23, owner decision; P-7 accepted).** Every restore raises
  B-6c's floor, as P-7 states, with its cost.
- **D-9 (2026-09-23, owner decision; P-8 accepted as written in revision
  4).** The app store relocates to `<data>/app-store` and `<data>/hiqlite`
  becomes a permanent fence, with B-4 T1's whole-file guard and quiescence
  check and T2's identity plan.
- **D-10 (2026-09-23, owner decision; P-9 option (i)).** B-6 (i) is the
  mechanism: every revocation row is retained and none is pruned. B-6 (ii)
  and its watermark are not built. The owner accepts unbounded storage
  growth with its rate currently unmeasured. The lifetime ceiling, the hard
  86,400-second maximum, checked arithmetic, the required `iat`, the
  future-`iat` refusal and the inclusive permanent floor stand. Any later
  pruning requires a separate governed change.
- **D-11 (2026-09-23, owner decision; P-10 accepted).** B-5's second fence
  at `<data>/rauthy/rauthy.env` is adopted. The owner reads spec 000's
  `store-separation` anchor as governing Rauthy's storage, not rahi's own
  rendered configuration beside it; spec 000 is not altered. The
  limitation stands: a pre-043 supervisor that opened the path before T1
  (e)'s move and has yet to spawn is not stopped by the fence (D-P18), and
  B-4's first precondition covers it.
- **D-12 (2026-09-23, owner decision; P-11 declined for this increment).**
  No signing-key rotation is added at T4. B-6b's backward-clock gap at the
  transition is preserved and stated; this spec establishes no
  clock-independent revocation guarantee. Before release approval is
  requested, the transition clock gap and the stale-restore
  refresh-credential revival (B-6c) are resurfaced explicitly to the owner,
  each with its evidence and a proposed disposition; neither is closed by
  D-7.
- **D-13 (2026-09-23, owner decision; P-12 option 1).** Implementation
  proceeds after D-7. Flipping 043 `complete` and qualifying 0.3.0 require
  a published repaired hiqlite-patched release and a Rauthy image rebuilt
  on it, and a separate owner approval of an exact repin naming them.
  Spec 044, the port-race repair, publication, consumer repins and
  deployment are outside this approval.
- **D-14 (2026-09-25, owner decision; the exact repin D-13 asks for).** The
  owner confirmed on 2026-09-25 that revision 4, as D-7 records it, is the
  implementation contract (the travel-memory work order's "approve revision
  2" is read as this recorded approval, whose design revision 4 keeps), and
  approved the exact repin D-13 requires: `hiqlite-patched`,
  `hiqlite-wal-patched` and `hiqlite-derive-patched` at exactly
  `=0.15.0-patched.2`, built `--locked`, and Rauthy
  `ghcr.io/bartekus/rauthy-patched:0.36.2-patched.3@sha256:d75cac0f708f3e238c458b622fea2f0b7dda9b67e9435eeafa37698d88a2a3c8`,
  the image rebuilt on it. With this entry D-13's conditions for flipping
  043 `complete` are the build's own verification; publication, consumer
  repins and deployment stay outside it, and D-12's resurfacing before a
  release approval stands.

- **D-15 (2026-09-25, owner decision; the exact repin moves to
  patched.3).** The owner's work order of 2026-09-25 PM: "043 builds
  straight onto hiqlite `=0.15.0-patched.3`, not patched.2. patched.3
  (published, verified) is the readiness-after-crash-recovery fix and
  supersedes patched.2", recorded as its own amendment "changing only the
  hiqlite pin (all three crates exact, `--locked`); the Rauthy pin stays
  `ghcr.io/bartekus/rauthy-patched:0.36.2-patched.3@sha256:d75cac0f708f3e238c458b622fea2f0b7dda9b67e9435eeafa37698d88a2a3c8`".
  D-14's repin therefore reads: `hiqlite-patched`, `hiqlite-wal-patched`
  and `hiqlite-derive-patched` at exactly `=0.15.0-patched.3`, built
  `--locked`, with the Rauthy image unchanged. Coordinates, verified
  anonymously on crates.io on 2026-09-25 (none yanked): signed tag
  `v0.15.0-patched.3` on `bartekus/hiqlite@6c8db22`; sha256
  `hiqlite-patched` `9d3586f7db4e971836ffc5982086bcfa1de0c0293492a194efd7d4ac21ff5ebf`,
  `hiqlite-wal-patched` `df82af141317c61b135d600a93c0ec2283c40f2761ab956b20568b2c23bc2746`,
  `hiqlite-derive-patched` `c024ff5b7f4accf1de88d02d478e9ed740a03e9a0bd2d582e87948dc1d58ceae`.

  What patched.3 changes for the cell, and what the same owner decision
  requires of the build: until each Raft group has applied the log it held
  at start, hiqlite answers `Error::Recovering` to `is_healthy_db`,
  `is_healthy_cache` and every client operation on that group. "The cell's
  readiness must reflect hiqlite's recovery state: under patched.3
  `is_healthy_db` waits for recovery and early calls return
  `Error::Recovering`; report 'recovering', not 'down', and accept no work
  before recovery completes (045's crash table depends on it)." Every
  other B-n, FR, AC and D-n of this spec is unchanged, and D-12's
  resurfacing before a release approval stands. Where a B-n or D-P entry
  names `0.15.0-patched.1` or `.2`, it is the record of what was measured
  then, not the pin.

- **D-16 (2026-09-25, build decision; where "recovering" is answered).**
  D-15 requires the cell's readiness to report hiqlite's recovery as
  "recovering", not "down". `Store::open` already waits in
  `wait_until_healthy_db` until the log applied at start is applied, so an
  owning process accepts no work before recovery completes; the answer
  that can still meet `Error::Recovering` is `/readyz` (020 B-6), which
  reads `StoreHandle::health` on every call and would otherwise report the
  store as a failed component. The edge maps that one error, through
  `rahi_store::is_recovering`, to a 503 whose body says `status:
  recovering` and `store: recovering`; every other store error keeps 020's
  `not_ready` body. Hence the amending edge on
  `crates/rahi-edge/src/probes.rs`: the status code and 020's contract are
  unchanged, and only the body of this one case is new. Rejected: a new
  `Error` variant (widens 010's four-code contract, which B-7 forbids); a
  readiness flag cached at open (readiness re-reads the real dependency,
  020 B-6).

- **D-17 (2026-09-25, build decisions; B-4a's gate where the text is
  silent).** (a) Attaching is decided by `cell.lock`: a verb that may
  attach attaches exactly when another process holds it, replacing 032
  B-5's probe of hiqlite's lock file, which a stale marker could satisfy.
  030's attach test now holds the lock as `serve` does. (b) `preflight`
  reports the gate as its own check, `cell`, second in its list, and skips
  the checks that touch the volume when it refuses: a preflight that
  cannot take the cell still prints every check (030 B-3) and exits `1`.
  (c) The gate creates the fences only for entry points other than
  `upgrade-cache` and `--abort`; the verb decides what a volume without a
  legacy path means. (d) A volume whose legacy path is absent while a
  transition record exists is refused, not re-fenced: B-4a step (4) creates
  fences only when both are absent, and a fence removed after a transition
  is the operator act B-5a calls unsupported. (e) Debris is reported on
  stderr at every gate; its metric waits for the step that adds B-10's
  metric (step 8), since both live in 023's registry.

- **D-18 (2026-09-25, build decisions; where B-6's rows are written and
  read).** Two requirements meet here. 022 FR-004 (complete) keeps SQL out
  of `rahi-idp` entirely, and its test refuses any `INSERT INTO` or
  `CREATE TABLE` in that crate's sources; B-6 and FR-004 of this spec
  require the bearer check to read SQL revocation rows and the floor
  through the store handle. Both hold with the SQL in `rahi-store`: the
  tables are chassis-created with `lease_fence` (step 3), the reads and
  writes are `StoreHandle` methods (`record_jti_revocation`,
  `record_subject_revocation`, `jti_revoked_at`, `subject_revoked_at`,
  `revocation_rows`, `revocation_floor`, `raise_revocation_floor`), every
  admission read goes through the leader (`query_consistent`, so a failed
  read is an error and never an empty answer that admits), and
  `rahi-idp` calls them. Rejected: an exception to 022's test (a complete
  spec's criterion outranks this text). Second, B-6 says the row is
  written "in the same `txn` as the revocation's ledger decision"; no such
  decision exists. A revocation is an admitted request, and 015 B-6
  ledgers denials only, so 038's revocation routes append nothing to the
  chain. The row is therefore written in its own statement, durable before
  the route answers; what B-6 relies on (the row outlives every cache and
  is read on every check) holds. Ledgering revocations is its own change
  to 013's append path and is not made here; this is surfaced for the
  owner. Third, the fixtures of 025's and 038's tests that encoded the old
  behavior now carry `iat <= exp`, the manifest's lifetime, and a
  retained row (the deny entry no longer lapses after V): those tests
  change under this spec's amending edges, and their assertions about
  what is refused are kept.

- **D-19 (2026-09-25, build decisions and one held item; the verb).**
  (a) **Held for the owner: the verb's place in 030's argv list.** B-4
  names `rahi upgrade-cache --backup <archive>` and step 6 of the delivery
  plan puts it in 030's `VERBS`. 030 AC-2's test derives the required
  verb set from 030 B-1's argv list and the corpus lifecycle, and requires
  `VERBS` and `--help` to equal it exactly; B-1 names no `upgrade-cache`,
  and adding an entry there is an amendment of 030's text, as 030 D-9 was
  for 042's verb (an owner decision). No mechanism satisfies both: in
  `VERBS` it fails 030 AC-2, and B-1 is not this build's to edit. So the
  parser accepts `upgrade-cache --backup <archive>` and `upgrade-cache
  --abort`, and the verb stays out of `VERBS` and the usage until an owner
  amendment adds ``upgrade-cache --backup <archive>` (043)`` to 030 B-1;
  FR-008's enumeration test runs it beside `VERBS` meanwhile. (b) T3's
  fault point follows the node's shutdown: an injected fault in the
  verb's own process cannot release hiqlite's owner lock as a real crash
  does, and the floor's `txn` is idempotent, so a rerun after either is
  the same T3. The node killed while open (AC-4's `flooring` state) is a
  live-workflow leg. (c) The library tests make the legacy store with
  this build's hiqlite at the legacy path and simulate a pre-043 clean
  stop (the WAL checkpointed, `-wal` and `-shm` removed), since in one
  process hiqlite's connections outlive `shutdown`; the real v0.2.0
  interleavings stay the live workflow's (FR-010, FR-012). (d) The gate
  reports debris only for entry points that start on the fence; for the
  verb, the legacy path's contents are the plan, not debris.

- **D-20 (2026-09-25, build decisions and one surfaced finding; the stop,
  steps 8 and 9).** (a) **Who keeps the record.** `serve` alone keeps
  `<data>/stop.json`; under `supervise` the supervisor keeps it, one record
  per container, and its in-process `serve` reports its phases to it. Each
  keeper takes its gate first (B-4a) and writes the record before the store
  opens. "A record for an older boot" needs a count the record cannot carry
  about itself, so a boot first writes `<data>/boot.seq` (the same whole-file
  write) and then the record; a record whose `boot` is not the counted one is
  **no record for the previous boot**. The witness is
  `<data>/stop-witness.json`, `{boot, by, at}`, written by the process that
  sent the SIGKILL. The supervisor's witness of its Rauthy kill is
  `rauthy_killed` in its own outcome, since Rauthy has no boot of rahi's to
  name. `rahi-harness` depends on no chassis crate and writes no witness, so
  its own SIGKILL after five seconds is classified with cause `unknown`;
  the stop tests are the harness AC-7a names and write it. (b) **A run that
  ended on its own error.** B-10's reasons are silent on a `serve` that
  failed for a reason of its own (a compose or listener failure, a store
  refusal at open). It is recorded as `serve_error`, unconfirmed, and its
  own exit code stands (010's four codes are not widened); `storage_terminal`
  is named instead when the error is the terminal store failure. Verbs other
  than `serve` and `supervise` keep their exit codes and say on stderr when
  the store's shutdown did not confirm: FR-009 names the two long-running
  entry points, and a finished backup is not made a failure by its node's
  stop. 037's `rauthy_restore.rs` asserted a supervisor exit of `0` over a
  stub Rauthy that dies on SIGTERM (143); FR-009 makes that `3`, and the
  test now asserts it under an amending edge, its restore assertions kept.
  (c) **Surfaced for the owner: AC-7a's "every next boot succeeds with
  no manual step" holds only where the kill lands after the app store's
  shutdown returned.** A SIGKILL before it, and a `store_timeout` (the
  shutdown did not finish), leave hiqlite's `<app store>/state_machine/lock`,
  and hiqlite 0.15 refuses to open a store with it unless `auto-heal` is
  enabled, which section 6 puts out of scope. No mechanism in this spec's
  territory honors both: making that boot succeed is opening a store past its
  unclean marker, which is what `auto-heal` is. So the tests assert what
  holds and state what does not: the next boot classifies the previous stop
  at every kill point (the classification is made before the store opens,
  and the refused boot records its own `serve_error` outcome), hiqlite's
  refusal is asserted where it happens, and "no manual step" is asserted for
  a kill that lands in the supervisor's Rauthy phase, after the store shut
  (live). This is not a regression: 0.3.0 and v0.2.0 refuse the same marker.
  The README states it. The criterion's clause is not met as written for
  those two cases until the owner accepts it as documented or asks for a
  recovery path in a later change. (d) **The three metrics** live in 023's
  registry (additive edge) and are set once per boot by the composer:
  `rahi_previous_stop{outcome, cause}` is `1` on the classified series;
  `rahi_revocation_rows{kind}` counts the retained rows (`jti`, `subject`);
  `rahi_legacy_path_debris` is a gauge whose value is the number of entries
  beside the fence (B-5's `{entries}` read as the value, not a label).
  (e) **B-8's readiness.** 020's `/readyz` read the store and the chain and
  nothing of Rauthy, so a Rauthy that is up and unready did not fail it. The
  composer now registers a `ReadinessCheck` extension (the amending edge on
  `probes.rs`) that asks Rauthy's health route, with a two-second wait, on
  every call, and names `rauthy` as the failed component; nothing in it ends
  the process. (f) **The phases as measured.** C runs from the end of the
  stream drain to the server's exit and overruns at `DRAIN_BUDGET`; H is
  `Store::shutdown` itself, never wrapped in a shorter wait
  (`rahi_store::SHUTDOWN_WAIT` names hiqlite's fifteen seconds, which hiqlite
  does not export, and `rahi_store::is_timeout` tells its `Timeout` apart).
  (g) **The real faults.** FR-005's is the app store's `logs/` directory made
  unwritable under a running node: its WAL writer fails at the next segment
  rollover and hiqlite takes the node out of service with `NodeFailed`;
  `serve` notices within its one-second terminal watch, fails `/readyz`
  (503), stops, records `storage_terminal` and exits `3`, and after the
  directory is restored the next boot is ready. AC-7a's `store_timeout` is
  a member of a three-node cluster stopped while its two peers are frozen
  (SIGSTOP): hiqlite's pre-shutdown delay and its wait for a cache leader
  outlast its own fifteen seconds. No fault available to a test drives a
  single node's shutdown past its wait; the classification is the same.
  (h) **Step 14's record, local.** On 2026-09-25, against a patched Rauthy
  built from the `0.36.2-patched.3` source (the pinned image's binary runs
  in the live workflow): AC-7's series, three runs of `supervise` with four
  streams open and a 200-denial burst in flight at SIGTERM, every run
  confirmed, SIGTERM to exit 844 to 1,199 ms, both owner locks free 818 to
  1,172 ms, against a 50 s grace. Without Rauthy, `serve` alone: 471 to
  624 ms against 40 s. These are evidence about the declared workload only
  (B-9).

- **D-21 (2026-09-25, build decisions and records; steps 10 to 13).**
  (a) **The restore floor (step 10).** The gate already takes both locks,
  creates both fences on a volume without a legacy path and refuses one
  whose legacy path holds a store (step 4), so the restore's own change is
  the floor: the restore instant is read after the archive verified and
  its compatibility was judged, before the first byte of the volume
  changes, and written to the marker as `pending_floor` for every restore
  (D-8), whatever version wrote the archive. The first open that owns the
  node raises the floor to it before anything serves (`Booted` in `rahi-cli`,
  which every serving and store-opening verb shares); the raise is the
  store's `MAX` upsert, so the marker is never rewritten for it, which keeps
  037 B-3's whole-marker comparison between `prepare_rauthy` and its record
  intact, and every later open is a no-op. (b) **The image (step 11).** Both
  Dockerfiles pin the image of D-14 and D-15 with its version and both
  platform binary hashes as build arguments, and each build refuses a
  binary whose sha256 or `rauthy --version` differs (FR-002); `image.yml`
  refuses the two files disagreeing on any of the four and asserts the
  version again on each architecture it builds. Identities, read
  anonymously on 2026-09-25 from release `v0.36.2-patched.3` of
  `bartekus/rauthy` (published 2026-09-24T12:57:06Z, source `da8fb522`,
  upstream base `dd61ac3c`) and from the image itself: index
  `sha256:d75cac0f708f3e238c458b622fea2f0b7dda9b67e9435eeafa37698d88a2a3c8`,
  `linux/amd64` manifest `sha256:63d3213f04db80e65fe243c441f74fbdf50353e2b23464bf1485cb2b2a60015c`,
  `linux/arm64` manifest `sha256:aa468fc4fff7b9148452ba2229117e6e73799666a791ad0649ae3176cec26a20`,
  `/app/rauthy` sha256 `809aa9eb97e7f0b331279719a37de9191fd8e66bfc051f84997221c9a303a188`
  (amd64) and `d30f38213465acd4db132d3af2d9ba85a68ff9567eaec4c371b0c9b7e23ad257`
  (arm64), equal to the release's `SHA256SUMS`, and `rauthy --version`
  prints `rauthy 0.36.2-patched.3`. B-2's text names `0.36.2-patched.2`;
  D-14 and D-15 are the pin. A local arm64 build passed on the pinned
  binary and failed at `sha256sum -c` with one hash digit changed.
  (c) **The live legs (step 12).** `docker/upgrade-live.sh` runs the real
  v0.2.0 image by digest (FR-010) against the image built from this change
  in `live.yml`'s `upgrade` job, and prints each leg as PASS, FAIL or
  UNEXECUTED with its reason. It executes AC-3, AC-3a, AC-4 (d) with (a) at
  `begin`, `guarded`, after T2's first single rename, `relocated` and
  `floored` (each followed by the v0.2.0 image's default entrypoint,
  `supervise` and `serve` run directly, except at `begin`, where v0.2.0
  may serve and does), AC-5's live-cell and unclean-stop refusals and its
  three refused variables. To stop the real binary at a persistent state
  with no cleanup, as a crash would, the verb reads
  `RAHI_TEST_UPGRADE_CRASH_AT=<fault point>` and exits `137` there (the
  library's FR-003 points; the verb is resumable from each by design, so
  the variable cannot leave a volume the verb does not already recover).
  UNEXECUTED, with the reason printed: AC-4 (g) (no seam in the pinned
  Rauthy build injects a crash between its two cache renames), the real
  v0.2.0 stop and start races at offsets around T1 (D-P12, D-P13; FR-012's
  library interleavings cover the orders), and a v0.1.0 leg. AC-9's "zero
  skipped required legs" is therefore not met as written for those three,
  and 043 stays `in-progress` on them, as the delivery plan's step 15
  allows for AC-4 (g). Neither the AC-7a clause of D-20 (c) nor these legs
  is in B-4b's gate, which D-14 and D-15 satisfy. In place of a first-boot
  "changes nothing" the AC-3 leg compares the volume without
  `<data>/rauthy-env/` and the two lock files: B-4a lets `first-boot`
  write a rendered file that is absent, and B-5a names the locks as left.
  (d) **Documentation (step 13).** `deploy/README.md` carries the upgrade
  procedure, B-4's preconditions word for word, the fences and the
  supervisor fence's exact residual guarantee, `--abort` and the rollback,
  the floor's consequence and clock assumption, retention (D-10) and its
  unmeasured cost, Rauthy's cache-only losses with the ban export and
  re-import, the restore boundary including revived refresh credentials and
  an in-place restore's surviving cache, the graces, `deploy/n3` as
  unqualified, and the cache-group correction; its revocation section,
  which still described 025's unwired deny-list, now describes what 038 and
  this spec built. The consumer contract marks its 0.3.0 hiqlite patch
  section as superseded on `main`; the release names the version.

- **D-22 (2026-09-25, owner decisions on the items this build held).**
  (a) **B-4a's store-verb row accepts `floored` and `rauthy-done`.** The
  live legs of D-21 (c), run against the real v0.2.0 image, found that the
  image could not finish a transition whenever the cell's manifest or
  schema changed across it (hello-cell's manifest did after v0.2.0): the
  entrypoint runs `rahi migrate --adopt-manifest` before `supervise` (031
  D-5, 036 B-3), `serve` refuses an unadopted manifest or a stale store
  (036 B-4, 030 B-2), and B-4a's row let `migrate` run only at `done`,
  which only `serve` can reach. No mechanism left 031, 036 and B-4a all
  true, so it was put to the owner, who chose, verbatim: "Amend B-4a's
  migrate/preflight/backup/ledger row to accept `floored` and
  `rauthy-done` as well as `done`. At floored the verb is finished with the
  store, so migrate is safe. The entrypoint and 036 stay as they are."
  The row now reads so; `restore`'s row is unchanged. Rejected: the verb
  running the cell's deploy step itself and the entrypoint skipping its own
  (it amends 031's entrypoint and adds a step to B-4), and holding the
  build. (b) **The verb joins 030 B-1.** The owner approved amending 030
  B-1's argv list with `upgrade-cache --backup <archive>` (043), as 030 D-9
  did for 042's verb, which releases D-19 (a): the verb is in `VERBS` and
  the usage. (c) **Revocations stay unledgered.** The owner accepted D-18
  as recorded: revocation rows are durable SQL read on every check and are
  not ledgered, since 015 B-6 ledgers denials only; ledgering them would be
  a later change to 013's append path. (d) **The release.** The owner
  chose to ship 0.4.0 with this spec merged at `in-progress`, with AC-4
  (g), the unexecuted live legs of D-21 (c) and D-20 (c)'s AC-7a clause
  stated as gaps in the changelog, the release notes and the README, beside
  D-12's two items; the release record carries that decision.

- **D-23 (2026-09-25, build decision; where the archive is first
  verified).** B-4's table verifies the archive at T1a, after T1 has
  written the guard, installed the supervisor fence and moved the old
  rendered file to evidence; AC-3 requires that "the verb without a
  verifying archive refuses and changes nothing". The live legs showed
  both cannot hold on T1a alone. Both hold when the verb also verifies the
  archive, with the same read-only 030 verification, before it records
  `begin` (and, on a resumed run, before it continues from `begin`,
  `guarded` or `verifying`): a missing or unverifiable archive is refused
  with nothing written but the gate's two lock files, which B-5a names as
  left. T1a is unchanged and still records `verifying` and `verified` with
  the digest. Rejected: moving T1a before T1 in the table (it is B-4's text)
  and treating the guard as "nothing" (it is the change a pre-043 node
  meets).

- **D-24 (2026-09-25, build decision; a v0.2.0 volume's API key).** The
  live legs found a v0.2.0 volume that reached `rauthy-done` and then could
  not serve hello-cell: rauthy refused the admin API key 038's native-client
  provisioning uses, because the key lacks `Scopes`. 031 D-8 says rauthy
  re-applies the rendered key's access at every start, so a later spec
  widens it by re-rendering; rauthy's source says otherwise
  (`src/data/src/migration/bootstrap/mod.rs` runs `api_key::bootstrap` only
  while it initializes a fresh database), so a key first rendered before
  038 widened `API_KEY_ACCESS` keeps its old access on every volume that
  predates 038, whether or not it crosses this spec's boundary. This build
  keeps 031 D-8's rule true by acting on it: when the custody step is
  refused `unauthorized`, `supervise` logs in as the passkey-only backup
  admin (037 B-1), sets the key's access to exactly the rendered value with
  rauthy's `PUT /auth/v1/api_keys/{name}` (the key cannot do this itself;
  rauthy asks for the `ApiKeys` group, which it is never given), and runs
  the custody step once more. The amending edge on `supervise.rs` covers
  it. Rejected: minting a broad key (031 D-8), and an operator step in the
  README, which every pre-038 volume would meet as a failed start.

- **D-25 (2026-09-25, build record; step 15 coverage).** FR-012's four
  pre-043 actions run at a deterministic point after T1 publishes and
  syncs its guard, and each refuses before `guarded`. FR-013 repeats the
  same debris occurrence three times across an interrupted intent, a
  recovered rename and a completed rename; each occurrence keeps its own
  identity and bytes, while a foreign destination refuses without either
  side being replaced. AC-5 races the entry-point pairs it names behind a
  common barrier and admits exactly one lock owner. The verification block
  also names restore's floor and fence suite and the CLI test that proves
  every verb locks before it reads, opens or spawns.

- **D-26 (2026-09-26, live-run correction; deterministic T2 order).** The
  Linux live run at signed PR head `1fe9d27` stopped after T2's first rename,
  then ran all three published v0.2.0 entry forms as AC-4 (d) requires. The
  filesystem enumeration had put a state-machine entry first, leaving the
  original `logs` directory at its old path. D-P11 establishes that an old
  start opens and can truncate that WAL log before it encounters the guard;
  the resumed transition therefore moved mutated metadata and the patched
  store refused it as `FileCorrupted: invalid metadata file length`. T2 now
  records a deterministic order with the durable `logs` directory first.
  A refused old start after that rename creates a distinct source identity,
  which FR-013 moves to evidence, while the original log at the destination
  remains unchanged. The repeated-debris test asserts this first move and
  still resumes through interrupted intent, completed rename and a third
  occurrence.

- **D-27 (2026-09-26, release-CI evidence correction; retain quorum for
  the clean-marker restart).** AC-7a's real three-node shutdown-timeout test
  has two valid schedules from D-20 (c): an unclean marker remains and the
  next boot refuses, or the background shutdown finishes and removes the
  marker so the next boot succeeds. The second branch used to stop the two
  surviving peers before asking the timed-out member to become ready. On a
  slower runner that member correctly waited for quorum until the test's
  readiness budget expired; this measured cluster availability, not the
  clean-marker recovery claim. The test now keeps the two peers alive until
  the restarted member is ready and has stopped, then stops them. The
  marker-present refusal branch is unchanged.
- **D-28 (2026-10-04, build decision; fresh-volume fencing survives a
  crash).** B-4a step (4) creates both fences on a volume with no legacy
  path and no record, before the app store, and AC-3a requires a v0.2.0
  image afterwards to serve nothing and spawn no Rauthy. Spec 048 D-6
  reported that the first build broke this under a crash: it created
  `<legacy>/state_machine/` in place and then published the marker, so a
  kill between the two left a directory with no marker, which every later
  start refuses as pre-043 (`state_machine/lock is absent`) and only an
  operator can clear. A second window had the same root: the legacy fence
  went first, and the gate fences only a volume whose legacy path is
  absent, so a kill between the two fences left the supervisor fence
  missing for good and a pre-043 `supervise` free to render and spawn
  Rauthy. Both are closed by order and by building aside, not by a new
  judgment about pre-043 volumes: (a) the supervisor fence is placed first,
  so a legacy fence in place implies both; (b) the legacy fence is built
  whole in `<data>/.rahi-fence-<id>/`, its marker published inside it by
  `link(2)` of a whole temporary as step (4) says, and put at the legacy
  path by one FR-011 no-replace rename, so the legacy path is absent or the
  whole fence; (c) a rename that finds the path taken removes its own
  temporary and accepts only a fence there; (d) the holder of `cell.lock`
  sweeps `.rahi-fence-*` temporaries in the data directory and in Rauthy's
  before fencing, and an attaching process without it does not, since the
  holder may be building one. `cell_lock::create_fences` takes the verb's
  `Faults` seam, and `tests/cell_lock.rs` crashes it at every point and
  asserts the next start completes both fences with no temporary left;
  placing the legacy fence first fails that test. Not changed: a volume a
  pre-change build already left with an empty `state_machine/` is still
  refused, because whether such a directory may be read as absent is 048
  D-6's open question for the owner. Rejected: treating an empty
  `state_machine/` as absent (that judgment), and a marker-first recovery
  in place (a pre-043 node's own unclean marker would read the same).
- **D-29 (2026-10-04, build decision; the sweep spares a live
  temporary).** D-28 (d) let only the holder of `cell.lock` sweep, so that
  an attaching process could build undisturbed, but B-4a lets an attaching
  verb take `transition.lock` shared beside the holder, so both can be in
  step (4) at once and the holder's sweep could remove a temporary the
  attacher had built and not yet placed. The attacher's rename then failed
  on a missing source, an I/O error rather than the handled conflict, and
  its start was refused. Each fence temporary is now locked by its builder:
  the directory itself, exclusively and non-blocking as B-4a requires of
  every lock, from creation until it is placed or removed, and the kernel
  releases it when the builder dies. A sweep removes only a temporary it
  can lock and that is still the directory at its path, and holds that lock
  while it removes it; a builder that finds its new directory locked or
  gone tries a fresh name. A temporary a crashed run left is still swept,
  and one a live process holds is kept. `tests/cell_lock.rs` pauses an
  attacher at each build step, runs the holder's whole fencing there, and
  requires the attacher to succeed with no temporary left; it fails
  without the lock, as the PR's AI review predicted. Rejected: a dedicated lock taken
  around step (4), which would either wait, which B-4a forbids, or refuse
  an attaching start that the gate admits today; and having the attacher
  rebuild after an I/O error, which misreads a real failure as a race.
- **D-30 (2026-10-04, build decision; the v0.1.0 leg, and what it cannot
  run).** AC-9 runs a v0.1.0 leg when a v0.1.0 image is still published.
  One is: v0.1.0 pushed only the bare chassis, as
  `ghcr.io/statecrafting/rahi:0.1.0`, and D-21 (c)'s reason for leaving the
  leg unexecuted no longer holds. `live.yml`'s `upgrade` job now builds the
  bare chassis from the change beside hello-cell, pulls v0.1.0 by digest,
  and `docker/upgrade-live.sh` runs AC-3a's leg with them: the new
  chassis fences an empty volume, and v0.1.0's entrypoint, `supervise` and
  `serve` each serve nothing, spawn no Rauthy and change no path. Run
  locally on 2026-10-04 (linux/arm64, both images), all six checks passed,
  so v0.1.0's exclusion from a fresh volume is executed, not only
  source-established. AC-3 and AC-4 (d) for v0.1.0 cannot run, and the
  script prints them UNEXECUTED with the reason: both need a verifying
  archive of a v0.1.0 volume (B-4, D-23), and none can be taken. The same
  run found that v0.1.0's `rahi backup` fails with
  `rauthy refused the admin token at .../auth/v1/backup (401)`, since
  Rauthy takes a backup only under an MFA session (037 B-1), and 0.2.0's
  backup refuses on a pre-037 key set, which has no
  `backup_passkey.json`. **For the owner:** a v0.1.0 deployment therefore
  has no supported crossing to this version, and nothing in the README or
  the changelog says so; whether to supply one, or to state v0.1.0 as
  unsupported for the crossing, is not this build's to decide. Not
  changed: no requirement text; the v0.2.0 legs; the leg's job name, which
  branch protection may cite.
- **D-31 (2026-10-04, build decision; the real v0.2.0 stop and start
  races around T1).** AC-5 requires a real v0.2.0 node stopped cleanly
  while T1 runs, at offsets covering its WAL-lock release, marker removal
  and SQLite close (D-P12), and one started at offsets around T1 (D-P13);
  D-21 (c) left both unexecuted for want of a harness that times an event
  inside T1. The harness: (a) `RAHI_TEST_UPGRADE_HOLD_AT=<point>:<dir>`, a
  test seam beside `RAHI_TEST_UPGRADE_CRASH_AT`, holds the verb at a fault
  point until `<dir>/go` exists; `upgrade::run` reads it from the
  environment it is given, so the binary's `rahi-cli/src/lib.rs`, which
  draft specs also claim, is not touched; (b) a new fault point, `t1.start`, sits
  before T1 reads anything, since `begin` is followed by a second archive
  verification that would put tens of milliseconds between the release
  and T1; (c) `docker/upgrade-live.sh` runs both nodes in one container of
  the v0.2.0 image with the new binary copied in, on clones of one
  prepared volume, so the offsets are timed by one clock, the stop offset
  from the cell's first stop event by a busy wait. The stop race brings
  the v0.2.0 `supervise` to ready and sends it SIGTERM; a standalone
  `serve` is not a clean stop, since it waits for Rauthy in boot and dies
  on the signal with its marker left. Measured on 2026-10-04 (linux/arm64,
  the v0.2.0 image by digest): the cell frees `logs_cache/lock.hql` 2 ms
  after SIGTERM, `logs/lock.hql` at 3.7 ms and the marker at 4.5 ms, and
  keeps SQLite open about 4.3 s more while it drains, so for that span only
  T1 (c)'s `-wal`/`-shm` check stands between T1 and an open database.
  Twelve stop offsets, 0 ms to 6 s: one refusal on the marker, eight at T1
  (c) with the database open (2 ms to 4.25 s), three reaching `guarded`
  after the close with no legacy path changing afterwards. Twelve start
  orders and offsets, T1 5 ms before to 8 ms after the old start: four
  passed T1 and the old node then died on the guard; eight refused, at
  each of T1's checks (the held log lock, `EEXIST` at the link, the old
  marker). In no run did the verb reach `guarded` with the database open
  or the old node run after T1 passed. The legs print their counts and
  fail on either. Not changed: no requirement text; AC-4 (g) stays
  unexecuted.
- **D-32 (2026-10-05, owner decisions on D-30 and on 048 D-6).** The
  owner disposed of the items the previous builds surfaced, verbatim:
  "Approve all; proceed with increased velocity development." Taken under
  it: (a) **v0.1.0 is unsupported for the crossing.** D-30's question is
  answered by stating it, not by supplying one: `deploy/README.md`'s
  upgrade section, the changelog and the consumer contract say so, and a
  v0.1.0 deployment moves by a fresh cell. AC-9's v0.1.0 leg keeps running
  AC-3a's exclusion; its AC-3 and AC-4 (d) are reported `NOT REQUIRED`
  with this decision, no longer as unexecuted gaps. (b) **An empty
  abandoned fence reads as absent.** 048 D-6 and D-28's "Not changed"
  left a volume a pre-D-28 build had killed mid-fencing, with
  `<legacy>/` holding only an empty `state_machine/`, refused for good.
  The owner chose the reading D-28 rejected as a build session's
  judgment: such a directory holds no marker, so no node claimed it, and
  no file, so no store was in it. An entry point that creates fences
  (B-4a step (4)), with no transition record, removes it by two `rmdir`s,
  which a concurrent writer's first file makes fail, and then fences the
  volume as fresh. An empty `<legacy>/`, which a stop between the two
  `rmdir`s leaves, is read the same way, so that interruption is not
  itself a stuck volume; anything in or beside the directory is refused exactly
  as before, and the verb and `--abort`, which create no fence, remove
  nothing. B-3's refusal of an absent marker carries the exception.
  `tests/cell_lock.rs` covers both empty cases and three non-empty ones.
  Not changed: AC-4 (g), the rest of D-20 (c) (a stale hiqlite marker
  after a kill of an open store), and the backward-clock and stale-restore
  limitations; 043 stays `in-progress` on them.
- **D-33 (2026-10-07, build decision; a refused pre-043 start cuts the
  legacy WAL metadata short).** The scheduled live runs of 2026-10-05 and
  2026-10-06, and #107's, failed AC-5's start race once each (node-first
  at 1 ms: the verb exited `3` at T3 with
  `WAL: FileCorrupted: invalid metadata file length`) and AC-4 (d) at
  `floored`, `t2.move.0` or `relocated` ("the verb did not stop there").
  Two causes. (a) **The start race.** Reproduced with the v0.2.0 image
  alone, no verb: a legacy volume stopped cleanly, a guard marker written,
  then `rahi serve`, 30 runs. hiqlite 0.14 opens its WAL before it reads
  the marker (D-P11) and, when the marker panic unwinds, its WAL writer
  rewrites `logs/meta.hql` by `remove_file`, `create_new` and four
  `write`s while the process exits; 20 runs left the refused node's empty
  `logs/lock.hql`, and one left `meta.hql` at 7 bytes (the magic alone),
  which both hiqlite versions refuse to start. So a start the guard
  refuses can damage the legacy store whenever it lands between T1 and T2,
  in the race and equally when the v0.2.0 image is started on a volume
  left at `guarded` to `relocating` (AC-4 (d)), after which no rerun could
  pass T3 and `--abort` returned a store the old image cannot start. The
  bytes the rewrite carries are the ones it read, since the guard stops it
  before raft runs, so what it leaves is `meta.hql` absent or a prefix of
  T1's bytes. The chosen mechanism: T1 reads both legacy metadata files
  before (b), when no start the guard refuses can yet have run, refuses
  before writing the guard when one is not whole (at least 14 bytes, the
  magic, version 1, which every cut-short state fails), and records them
  in the state file (`wal_meta`, an additive field; the record version is
  unchanged). T3, before it opens the app store, and `--abort`, after it
  returns the planned entries, put back a file that is absent or not
  whole and is a prefix of the recorded bytes (temporary, fsync, rename,
  directory fsync), and refuse a cut-short file that is not such a prefix;
  a whole file is left as it is, so a rerun after a T3 the new hiqlite
  already wrote keeps that write. New fault points `t3.wal-meta` and
  `abort.wal-meta` follow a restore. `tests/upgrade.rs` cuts the file to
  each shape (absent, 0, 7, 8, 12 bytes) at `guarded` and `verified` in a
  running verb, between two runs, and before `--abort`; with the restore
  disabled the first case fails with the live error. The refused node's
  `lock.hql` moves with `logs` and is left (B-5a names the locks as left).
  Rejected: holding the legacy WAL locks from T1 to T2 (a clean stop
  leaves no `lock.hql`, so it means creating one, which T1 (c)'s probe
  text excludes, and it protects nothing between runs); a mode-0 lock file
  (the same, and root bypasses it); repairing a metadata file by
  recreating it empty (hiqlite would start silently without its vote).
  (b) **AC-4 (d)'s preparation.** v0.2.0's `ledger export`, run by the
  live script on the stopped prepared volume, leaves `-wal` and `-shm`
  beside the database in about one run in ten (1 of 10 locally), the
  pre-048 exit this version fixed; T1 (c) then rightly refuses as an
  unclean stop and the leg sees exit `1`. The script now starts and stops
  the old cell once more when the export left them, which closes SQLite.
  An operator who ran a v0.2.0 ledger verb last meets the same refusal;
  its message names the unclean stop, and starting and stopping the old
  cell cleanly before the verb (or `--abort` if the guard is already
  written) clears it. Not changed: no requirement text; AC-5's start race
  still counts the verb's exit as it did.
- **D-34 (2026-10-07, build decision; two binary tests that assumed more
  than the code guarantees).** Both failed intermittently in CI on #117,
  whose change reaches neither path; neither reproduced locally (0 of 80
  `migrate` runs on macOS, idle and under load, and 0 of 100 in the 0.5.0
  image on linux/arm64 with two CPUs under load). (a) **`-wal` after a
  clean verb.** `cli.rs`'s AC-3 test makes its pre-043 volume from this
  build's store after `rahi migrate` exits `0`, and asserted no `-wal`
  beside the database; twice the `-wal` alone remained, with no `-shm`.
  hiqlite's SQLite writer (`writer.rs`, `hiqlite-patched`
  0.15.0-patched.3 and .4) is a detached thread that sends its shutdown
  acknowledgement before its connection drops, so `Client::shutdown`
  returns while the last close is still to run on that thread; the verb
  then returns, the runtime drops and the process exits. SQLite's last
  close deletes the `-shm` and only then the `-wal`, so a `-wal` without
  a `-shm` is that close cut off by the exit, after its checkpoint. On
  this layout it is harmless: the checkpoint has run, the next open reads
  the WAL, and no rahi check refuses it (T1 (c) inspects only the legacy
  path, which only a pre-043 binary writes). The test now finishes the
  close the old node would have finished, as D-19 (c)'s library tests do,
  and still asserts the fixture is a clean stop. The same ordering is the
  likelier cause of D-33 (b)'s `-wal` and `-shm` after v0.2.0's
  `ledger export` than the pre-048 exit named there; D-33's text is left
  as written. The upstream fix is to send the acknowledgement after the
  connection drops; it is the producer's to make, and rahi does not wrap
  it. (b) **`/readyz` before a terminal stop.** `terminal.rs` watches
  readiness every 50 ms and once saw no failure before `serve` exited.
  `/readyz` and the terminal watch read the same store health, and the
  stop closes the listener as soon as the watch, polling every
  `TERMINAL_POLL` (1 s), sees the fault, so the span in which a new
  connection can see the 503 runs from the fault to that poll and can be
  a few milliseconds. The watcher now asks every 2 ms, which narrows the
  span it can miss to that interval plus one request; it does not close
  it. Making the 503 observable for a fixed time before the listener
  closes would add a phase to B-9's stop, which is a requirement change
  and not this build's; it is reported. Not changed: no requirement text,
  no assertion's strength, B-9's bound.
- **D-35 (2026-10-08, build decision and one proposal for the owner; a
  `-wal` without its `-shm` at T1 (c)).** AC-4 (d)'s `relocated` leg
  failed in live run 37709856423 (PR #119) and in main's scheduled runs of
  2026-10-05 and 2026-10-06 with `.../state_machine/db holds
  hiqlite.db-wal`; the verb lists the directory sorted, so a `-shm` would
  have been named first, and the prepared volume held the `-wal` alone.
  (a) **The harness.** D-33 (b)'s re-preparation tested `ls *-wal *-shm`,
  which succeeds only when both globs match, so the `-wal`-only leftover
  D-34 (a) explains (SQLite's last close deletes the `-shm` and then the
  `-wal`, and the exit cut it between them) was never re-prepared, and the
  verb rightly refused. `docker/upgrade-live.sh` now treats either file as
  a leftover, re-prepares up to three times, and fails the preparation, not
  the leg, if one stays. (b) **The message.** T1 (c) still refuses any
  `-wal` or `-shm`, as B-4 requires; its message now tells the two apart
  (a `-shm` present: a database still open or killed while open; a `-wal`
  alone: a last close cut short, or a process killed while opening), and
  names the remedy D-33 (b) gives in prose: `rahi upgrade-cache --abort`
  (which removes the guard and leaves both files as they are), one clean
  start and stop of the old cell (whose stop closes and checkpoints the
  database, D-P12), then the verb again. (c) **Proposal, for the owner, not
  built.** An operator whose last v0.2.0 action was a ledger verb can meet
  this refusal after a stop that was in fact clean. A mechanism would let
  T1 (c) accept a `-wal` with no `-shm` when no process holds a SQLite
  lock on the database file (a non-mutating POSIX `F_GETLK` probe on the
  lock bytes SQLite holds for the whole of a WAL-mode connection,
  including while it opens and while it closes), and leave the file for
  the new store's first open to read. It would keep AC-5's exclusion, since
  an open, opening or closing connection holds that lock, but B-4's (c)
  says "holds no `-wal` and no `-shm` file", so accepting one changes
  requirement text and is the owner's. Not changed: no requirement text;
  every refusal T1 (c) made, it still makes; AC-5's legs count as before.

- **D-36 (2026-10-08, owner decisions on the gaps that held this spec
  in progress, on B-9's readiness window, and on D-35 (c)).** The owner
  wrote, verbatim: "Spec 043's remaining gaps: waive these; uarantee a 503
  window on /readyz before shutdown. That adds a phase to spec 043's stop
  sequence (B-9) I believe that fine; ... New decision for you (043 D-35
  (c), not built): thats ok, proceed with this too". (a) **Waived.** Each
  is a known limitation in the changelog and `deploy/README.md`, with its
  mitigation, and none is tested as closed: AC-4 (g) and AC-9's (g) leg
  (no seam in the pinned Rauthy build injects a crash between its two
  cache renames; hiqlite F-130); AC-7a's "every next boot succeeds with no
  manual step" where a kill or a `store_timeout` lands before the app
  store's shutdown returned (D-20 (c); hiqlite refuses its marker without
  `auto-heal`, which section 6 keeps out of scope); the backward-clock
  window of the floor (D-12 (a), RHI-007; AC-6 (b)'s retained-row and
  watermark cases are tested and unchanged); and a stale Rauthy restore's
  revived sessions and refresh credentials (B-6c, D-12 (b), RHI-008). The
  criteria's text is kept and annotated as waived; no other criterion is
  relaxed. (b) **B-9's readiness window.** Before, `/readyz` and the
  terminal watch read the same store health and the listener closed when
  the watch (1 s poll) saw the fault, so the 503 could last milliseconds
  (D-34 (b)). Now the stop sets a flag first (`rahi_edge::probes::Stopping`,
  an `AppState` extension the composer registers), `/readyz` answers 503
  `{"status":"stopping"}` while it is set, and the graceful-shutdown future
  joins the stream drain with a sleep of W, so the listener accepts for at
  least W on every stop. W = 2 s: long enough for a probe or a load
  balancer polling at 1 s, and below S's default, so the first phase is
  `max(W, S)` = 10 s and `SERVE_GRACE` (40 s) and the container grace
  (50 s) are unchanged. The stop record gains the phase
  `readiness_window`, the time from the stop's start to the listener's
  release. `tests/terminal.rs` returns to a 50 ms readiness ask and
  asserts `stopping` was answered for at least W; `tests/stop_outcome.rs`
  asserts the same after SIGTERM. Rejected: a fixed sleep after the
  listener closes (the 503 must be answered, not refused), and a W added
  to the sums (it would raise both graces for no requirement). (c) **D-35
  (c), built.** T1 (c) accepts a `-wal` with no `-shm` when `F_GETLK` on
  `hiqlite.db` reports no lock: SQLite's unix VFS takes a shared POSIX
  lock on the database file at a connection's first read and, in WAL mode,
  keeps it until the connection closes (`pager_unlock` ends only the read
  transaction in WAL mode); its close takes an exclusive lock before it
  checkpoints and deletes the `-shm` and then the `-wal`. So an open,
  opening or closing connection is always seen, and a `-wal` alone with no
  lock is a close an exit cut short, or a start killed before it mapped
  its `-shm`; the new store's first open recovers the WAL. A `-shm`, or a
  held lock (named by its pid), still refuses as before. The probe opens
  the database read-only and locks, writes and creates nothing, so 000's
  `store-separation` and B-4's "changes nothing" hold; it needs
  `rustix`'s `process` feature. `F_GETLK` reports only another process's
  locks, so `tests/upgrade.rs` holds the database in a helper process (the
  test binary re-run as `sqlite_holder`) and covers both outcomes: a
  `-wal` left by a process that exited without closing is accepted and the
  transition reaches `floored`; the same shape with the connection still
  open refuses naming its pid, and is accepted once it closes; a `-shm`
  beside the `-wal` refuses and `--abort` leaves both. Not changed: AC-5's
  exclusion and every refusal T1 (c) made for a `-shm`.

- **D-37 (2026-10-08, build decision; the flip).** With D-36's waivers,
  every criterion holds: `make verify SPEC=043` passed its ten commands on
  this change (macOS arm64), and the live workflow passed twice on the
  branch (runs 37758926628 and 37758930554: the upgrade legs against the
  real v0.2.0 image and the whole suite against the pinned Rauthy), with
  AC-4 (g) and the v0.1.0 transition legs reported as not required (D-32,
  D-36). The spec is `implementation: complete`; 047's dependency on it
  is met.
- **D-38 (2026-12-30, maintenance; reads no B-n: a test-support defect).**
  The test port allocator in `crates/rahi-cli/tests/stop_fixture/mod.rs`,
  `crates/rahi-idp/tests/revocation_durable.rs` and
  `crates/rahi-ops/tests/upgrade.rs` probes a port with a bind and drops the
  listener. On macOS a socket is marked close-on-exec in a second step, so a
  child that another thread spawns between the two steps keeps a listening
  copy, and the port stays taken for that child's life although the probe is
  closed. The cell or store given the port then fails to bind it with
  `Address already in use`. The allocator now also connects to the port
  after the probe is dropped, and goes on to the next port if anything
  answers. Every copy of the allocator in the workspace has the same check.
  Only test ports are affected; no requirement changes.

- **D-39 (2027-01-01, maintenance; a test for B-6's reads under 011 D-17).**
  A consistent read now ends with an error when no leader answers. The bearer
  check reads the floor, the token's row and the subject's row with it, and
  already passed a store error on as a refusal. A test in
  `crates/rahi-idp/tests/revocation_durable.rs` now holds that: with the node
  behind the store gone, each of the three reads is an error, a valid token
  is refused with a server error, and the handler is not reached. No
  requirement changes.

### 7.1 Proposals (2026-09-23)

- **P-6 (withdrawn 2026-09-23, after independent review).** An earlier
  draft had T0 lock Rauthy's WAL lock files, which means opening, and on a
  cleanly stopped volume creating, files under Rauthy's directory; that
  contradicts the plain words of spec 000's frozen `store-separation`
  anchor ("separate storage that app code never opens") and 011 B-7, and no
  ordinary approval can grant an exception to a frozen anchor. B-5 excludes
  without touching Rauthy's storage and states the residual case.
- **P-7 (the restore floor).** B-6c's floor is raised by every restore, so
  access-token revocations taken after the archive instant are not lost.
  Cost: every access token issued before the restore is refused from then
  on, with B-6b's refresh consequence.
- **P-8 (the relocated store and its permanent fence, revision 2).** The
  app store moves from `<data>/hiqlite` to `<data>/app-store`, and
  `<data>/hiqlite` becomes a fence that is never removed, on every volume
  this version touches, including a fresh one. Cost: `Config::hiqlite_dir`
  (010) changes its answer, which the consumer contract records; a pre-043
  image started on any volume this version has touched waits in its
  `migrate` step instead of serving. Revision 3 keeps it and adds B-4 T1's
  whole-file guard and quiescence check and T2's identity plan (7.4).
  Rejected alternatives in 7.3.
- **P-9 (the lifetime ceiling, the permanent floor, and retention or a
  pruning watermark, revision 4).** The bearer check refuses a token
  without `iat`, with a claim outside `0..=u64::MAX`, with `exp < iat`,
  with `exp - iat` above the hard 86,400 or above L, or with `iat` more
  than the leeway in the future, all by checked arithmetic; the floor
  never lifts and is inclusive. Revision 3's pruning at `revoked_at +
  V(L_max)` is withdrawn (7.5 item 3). The owner chooses one of B-6's two
  exact texts: **(i) retain** every revocation row and never prune
  (recommended; cost: unbounded growth, one row per `jti` revocation and
  at most one per subject, not measured), or **(ii) prune under a
  persisted watermark** that refuses every token while the clock is below
  the last prune (cost: a clock that ran ahead and was corrected locks
  every bearer out until it catches up). Other costs as revision 3: a
  Rauthy misconfigured above the manifest's lifetime is refused at the
  bearer instead of only failing preflight; a token without `iat` is
  always refused (Rauthy 0.36.2 always sets it, D-P10). Neither option
  narrows B-6b's backward-step gap at the transition; P-11 is the choice
  that does.
- **P-10 (the supervisor fence, revision 4).** B-5's second fence: the
  rendered Rauthy environment moves from `<data>/rauthy/rauthy.env` to
  `<data>/rauthy-env/rauthy.env`, and the old path becomes a directory
  holding `FENCE`, so every published pre-043 `supervise` whose read
  opens that path at or after T1 (e)'s move of the old file to evidence
  exits before it spawns Rauthy (D-P14 for
  v0.2.0; source for v0.1.0; D-P18 for the one it cannot stop). It touches one path
  under `<data>/rauthy`, a file rahi itself renders there (031 B-1), and
  none of Rauthy's storage; the owner decides whether that reading of
  spec 000's `store-separation` ("separate storage that app code never
  opens") holds: that the anchor governs Rauthy's storage and not rahi's
  own rendered configuration file beside it. Revision 4 narrows the claim
  (7.5 item 2): the fence stops every published pre-043 supervisor whose
  read opens the path at or after T1 (e)'s move of the old file, not one
  that opened it earlier and has yet to spawn; B-4's first precondition covers that one. Alternative: an unparseable `<data>/restore.marker`, which
  v0.2.0's `supervise` also reads before spawning (D-P14), lies wholly
  outside `<data>/rauthy`, but does not stop v0.1.0's `supervise`, which
  never reads it. Without either, a directly started pre-043 `supervise`
  spawns Rauthy on the upgraded volume (D-P14) and B-5's precondition
  covers it.
- **P-11 (a clock-independent floor, optional).** At T4, once Rauthy is
  ready, `supervise` records the key ids Rauthy's JWKS publishes, asks
  Rauthy to rotate its signing keys (`POST /auth/v1/oidc/rotate_jwk`,
  `rotate_jwk` in `src/api/src/oidc.rs` at `17132b94`, which requires an
  API key or admin session with `Secrets: Update`), and records
  `rauthy-done` only after the rotation; the bearer then refuses every
  token signed under a recorded key id, permanently. That refuses every
  pre-upgrade token whatever its `iat`, so B-6b's backward-step exposure
  closes. Cost: a Rauthy admin call on the transition's path whose failure
  holds the cell at `floored`; the cell's admin key's rights for that call
  are not yet established; another list the bearer reads. Not
  recommended unless the owner requires clock independence (07 packet).
- **P-12 (the release gate).** B-4b: implementation proceeds on the
  current pins, and completion and qualification wait for a published
  hiqlite-patched carrying 035 B-5's move order and a Rauthy image built on
  it, adopted by a later owner decision. The alternative, keeping the
  current image and narrowing AC-4 so that any interruption at T4 is
  recovered only from the verified archive into a fresh volume, needs a
  way to tell an interruption inside Rauthy's move from any other failure
  to reach `rauthy-done`, which rahi cannot observe without opening
  Rauthy's storage; every unready first Rauthy start at `floored` would
  then call for an archive restore.

### 7.2 Evidence recorded for the decisions

- **D-P1 (identities, verified 2026-09-23).** crates.io:
  `hiqlite-patched` `456c1c117e5c581f6638572f26d9ef7cd567738c578e42ff0c8e09300534e7ca`,
  `hiqlite-wal-patched` `024992a08719a870bcef79192ed392cbef758b39caf0a60167541df379a05a9b`,
  `hiqlite-derive-patched` `e2380bba9eb80f5d7ecb5a59097b91bed1a3600f9d6e659ad37362e6cb2df077`,
  source `bartekus/hiqlite@3392c120`. Rauthy: tag `v0.36.2-patched.2` at
  `17132b94`; an anonymous registry read returns index
  `sha256:ea114a8b...c52478` listing `linux/amd64`
  `sha256:6774d28c9f611777dc4ad2243a8f4cb1fa0df3d94caca1aeaf052cc10d9e5658`
  and `linux/arm64`
  `sha256:6ae9225a9243a7e660f6c407d07f81258d06f456470dfb4b6c899a6db13146f8`;
  `/app/rauthy` hashes `742b18ba3717a92577a2ae0d517546a64ef6967c86e2847b50b10a22ab8dfc59`
  (amd64) and `5e498c31ef23ebc27a6d2dbdbf73f6d6f48129f541fced92d48a53b87d61e312`
  (arm64) and prints `rauthy 0.36.2-patched.2`. The GitHub release carries
  eight assets and its provenance file agrees with every value here (D-P15;
  revision 2's "no assets" was wrong). The graph on
  `b815b18` with only B-1 changed resolves the same hiqlite packages for
  both Linux targets, single versions of rusqlite, reqwest, axum, tokio,
  ring and rustls, and the same 27 duplicate-crate warnings as `main`.
- **D-P2 (bounded trial and cache probe, 2026-09-23).** Build, clippy, fmt
  and deny pass; tests pass 605, fail 1 (016's extension test, now an error
  where 0.14 returned no rows), ignore 1 (a pre-existing doc test). On real
  hiqlite 0.14 (`8f3b9bd`) and 0.15 with rahi's features: 0.15 refuses a
  0.14 cache without moving it (it does create `hiqlite-owner.lock`);
  consent keeps SQL rows and empties the cache, including a stand-in
  revoked `jti`; later starts are idempotent. An old build over a
  0.15-written cache panicked in both of two runs, and in one left the
  SQLite raft's `logs/meta.hql` at zero bytes so that neither version could
  start the volume.
- **D-P3 (exclusion probe, 2026-09-23).** A live 0.14 node holds `flock` on
  `logs/lock.hql` and `logs_cache/lock.hql` and not on `hiqlite-owner.lock`,
  so the new lock alone does not exclude the old version. A 0.15 start with
  consent against a live 0.14 node moved the live node's cache aside
  **before** failing on the WAL lock; the 0.14 node then panicked at stop
  and the volume needed manual repair. Both versions refuse to start while
  `state_machine/lock` exists; 0.15 does so by panicking, and only after its
  consent move has run. The real upstream `ghcr.io/sebadob/rauthy:0.36.2`
  image (the 0.2.0 cell's Rauthy), probed from a second container on the
  same volume: while live it holds `flock` on `logs/lock.hql` and
  `logs_cache/lock.hql` and has no `hiqlite-owner.lock`; after `docker stop`
  (exit 0) both lock files are gone and `state_machine/lock` is removed.
- **D-P4 (stop probe, 2026-09-23).** Five runs of a real single-node
  `serve` on the patched graph, SIGTERM during a concurrent 200-denial
  burst, no stream, no Rauthy: exit `0` every run, 0.37 to 0.73 s from
  SIGTERM to exit, the owner lock free at the first check (0.46 to 1.31 s).
  `Client::shutdown`'s own result was not observed separately. This is not
  AC-7's workload and bounds nothing.
- **D-P5 (the in-place guard, 2026-09-23; corrected by D-P7).** With
  `state_machine/lock` written into a store a 0.15 transition had opened, a
  0.14 start panicked on it. Revision 1 recorded that no file changed; D-P7
  shows that holds in some runs only. `SHUTDOWN_WAIT` (15 s, B-9's H) is
  `hiqlite-patched-0.15.0-patched.1/src/client/mgmt.rs:592`, applied by
  `Client::shutdown` at `:278`, which returns an error when it elapses.
- **D-P6 (self-contention, 2026-09-23; revision 2).** Probe binary on
  `hiqlite-patched =0.15.0-patched.1` (crates.io, rahi's feature set),
  macOS arm64, `docs/design/evidence/043-probes/g1.sh`. With the probe's
  own descriptor holding `flock` on `hiqlite-owner.lock`, the in-process
  `start_node_with_cache` returned `StorageInUse` in 0.26 ms; with its own
  descriptor on `logs/lock.hql`, hiqlite-wal panicked at
  `log_store.rs:49` and start returned `WAL: Generic: task 14 panicked` in
  15 ms; with both taken and dropped before start, it started and shut down
  `Ok`. Source: `storage_lock.rs` (`fs4::try_lock`, and the test
  `a_second_node_in_the_same_process_is_refused`) and hiqlite-wal
  `lockfile.rs`. Revision 1's T0, which held those three locks until exit
  and opened the store at T3, could not have run.
- **D-P7 (old version at every intermediate state, 2026-09-23; revision
  2).** Real hiqlite 0.14 at `8f3b9bd` (v0.2.0's) against disposable
  volumes prepared by real 0.14 and 0.15 runs, a full path and content hash
  of the tree before and after each attempt
  (`docs/design/evidence/043-probes/g2.sh`). Revision 1's in-place layout:
  after a crash at `moved` and after a clean `floored`, 0.14 **started and
  served** (a fresh 0.14 cache, no floor, no guard); after a crash during
  T3, 0.14 refused on the left marker; at `armed`, 0.14 refused but created
  `logs/lock.hql` inside the live store. Revision 2's layout: with the guard
  in the intact store, with the store partly relocated, and with the fence
  alone, 0.14 refused every time, the guard was never removed, and the only
  changes were empty `logs/` WAL files and empty directories under the
  fence path (its WAL task races the state machine's panic); the relocated
  store was never touched. 0.15 opened the relocated store at its new path
  without consent, rows intact; after a SIGKILL while open, with the marker
  moved to evidence, it reopened with rows intact. Limitation: macOS
  arm64, one run per state; AC-4 repeats this on Linux with the real image.
- **D-P8 (the v0.2.0 image on a fenced volume, 2026-09-23; revision 2).**
  `ghcr.io/statecrafting/rahi-hello-cell:0.2.0` (index
  `sha256:494a566d...b66f06b`, arm64) with a disposable volume holding only
  the fence and a Rauthy sentinel: `first-boot` wrote its absent keys and
  Rauthy's rendered files, `migrate --adopt-manifest` blocked in attach, no
  Rauthy process existed, and nothing under `hiqlite/` changed; the
  container was stopped after three minutes. Source: v0.2.0
  `entrypoint.sh` (`set -eu`, `migrate` before `supervise`) and
  `Booted::open_or_attach` (attach when the marker exists). Limitation: a
  fresh volume, not an upgraded one; the image's default entrypoint only.
- **D-P9 (exit status on `main`, source, 2026-09-23; revision 2).** At
  `b815b18`: `Booted::shutdown` discards the store's result
  (`crates/rahi-cli/src/serve.rs:278-280`), so a store `Timeout` exits `0`;
  the stream and connection drains log an overrun and return `Ok`
  (`serve.rs` `serve_until`); the supervisor's SIGTERM arm maps a serve
  overrun to `0` (`_ => 0`) and discards Rauthy's termination status
  (`crates/rahi-ops/src/supervise.rs`, the `shutdown` arm of
  `supervise_with`), as does the arm taken before Rauthy is healthy.
- **D-P10 (Rauthy always sets `iat`, source, 2026-09-23; revision 2).**
  `bartekus/rauthy@17132b94` `src/jwt/src/claims.rs:15`:
  `JwtCommonClaims::iat` is an `i64`, not optional, and is always
  serialized.

- **D-P11 (the pre-043 marker lifecycle, source, 2026-09-23; revision
  3).** hiqlite 0.14 at `8f3b9bd`: `LogStore::start` takes `logs/lock.hql`
  and holds it in its writer (`hiqlite-wal/src/log_store.rs:43-51`, probe
  then `create` with `truncate(true)` then `lock`), and only afterwards
  does `StateMachineSqlite::new` run `check_set_lock_file`
  (`hiqlite/src/store/mod.rs:50-56`), which tests the marker with
  `File::open` and then creates it with `File::create`, truncating an
  existing file (`state_machine.rs:258-290`); a clean stop's SQL writer
  unlinks the marker by path with `remove_file` (`writer.rs:688`). So a
  pre-043 start that passed its check before a guard appeared truncates the
  guard in place, and a pre-043 node that created its own marker removes
  whatever file is at that path when it stops; in both cases it holds
  `logs/lock.hql` from before its check until its WAL writer stops.
- **D-P12 (a pre-043 node stopping under T1, 2026-09-23; revision 3).**
  The rebuilt probes of `evidence/043-probes/` with dynamically allocated
  ports and `race.py`, macOS arm64, real 0.14. A timeline of one clean
  stop, sampled continuously: `logs_cache/lock.hql` released and removed
  at 0.51 ms, `logs/lock.hql` at 1.27 ms, the marker removed at 1.57 ms,
  SQLite's `-shm` removed at 1.9 ms and `-wal` at 2.18 ms, the process gone
  at 3.06 ms. Two runs of T1 at ten offsets each across that stop: T1 met
  an existing marker 6 times; once, at 1.0 ms, both WAL locks were free and
  the new marker was in place while the old node still had SQLite open
  (`-wal` and `-shm` present), which revision 2's T1 would have accepted
  and revision 3's (c) refuses; 13 times it proceeded after the stop, and
  in every one of them no path under the legacy store changed afterwards
  and the new marker was untouched.
- **D-P13 (a pre-043 node starting under T1, 2026-09-23; revision 3).**
  Same setup, 15 launches with T1 0 to 30 ms after the 0.14 start, eight
  of them between 11.0 and 14.5 ms: T1 before the old node took
  `logs/lock.hql` proceeded and the old node then panicked on the guard
  (1); T1 while it held the lock and had not yet created its marker refused
  on the lock, and the old node then panicked on the guard (3); T1 after
  its marker refused on `EEXIST` (11). In no launch
  did T1 proceed and the old node serve. The microsecond window between the
  old node's check and its create (D-P11's truncation) was not hit; it is
  source-established, and FR-012 reproduces it deterministically.
- **D-P14 (published pre-043 verbs on a fenced volume, 2026-09-23;
  revision 3).** The v0.2.0 image by digest (arm64), a disposable volume
  with the guard, a populated `app-store/` and `first-boot`'s files, each
  verb run with `--entrypoint rahi`, path and hash snapshots before and
  after: `serve` panicked on the marker (exit 101) and left under the
  fence path `logs/` with a non-empty `0000000000000001.wal`, an empty
  `lock.hql` and a non-empty `meta.hql`, plus empty `state_machine/backups`
  and `state_machine/db`; `ledger verify` panicked on the marker and
  changed nothing; `restore` refused (exit 1, "the app node holds
  /data/hiqlite/state_machine/lock; stop it (or clear an unclean shutdown)
  before restoring") before reading the archive (v0.2.0 `restore.rs`
  `refuse_running`); `preflight` failed on the marker; the app store was
  unchanged every time. `rahi supervise` run directly spawned upstream
  Rauthy 0.36.2 within one second, which created `logs`, `logs_cache`,
  `state_machine` and `state_machine_cache` under `rauthy/`. With the
  supervisor fence (a directory at `rauthy/rauthy.env`): `supervise` exited
  3 ("Is a directory") before spawning, `first-boot` exited 0 writing
  nothing, and Rauthy's directory entries were unchanged. With an
  unparseable `restore.marker` instead: `supervise` exited 1 before
  spawning, twice. v0.1.0 (source at the tag): `supervise` reads the
  rendered environment with `read_to_string` before spawning and never
  reads `restore.marker`; `first-boot` skips an existing path; its
  entrypoint runs `migrate` before `supervise`. Limitation: arm64, one run
  per verb except where stated, a fresh rather than an upgraded volume.
- **D-P15 (Rauthy release assets, 2026-09-23T20:27:33Z; revision 3).**
  Authenticated and anonymous reads of release `v0.36.2-patched.2` list
  eight assets, uploaded 2026-09-23T09:14:48Z to 09:14:51Z: `image-index.txt`,
  `LICENSE`, `rauthy_amd64`, `rauthy_arm64`, `RELEASE-HANDOFF.md`,
  `RELEASE-LEDGER.md`, `RELEASE-PROVENANCE.md` and `SHA256SUMS`. The
  anonymously downloaded `SHA256SUMS`, `RELEASE-PROVENANCE.md` and
  `image-index.txt` hash to the digests the release reports, and state the
  index, both platform digests, both binary hashes, upstream base
  `dd61ac3c` and source `17132b94` exactly as D-P1 does.
- **D-P16 (today's bearer validator, source, 2026-09-23; revision 3).**
  `crates/rahi-idp/src/bearer.rs` `validate` at `b815b18`: `exp +
  LEEWAY_SECONDS <= now` refuses (saturating), an `nbf` beyond `now +
  LEEWAY_SECONDS` refuses, `iat` is optional and read only by
  `revoke::is_subject_denied`, which treats a missing `iat` as issued
  before the revocation; there is no check of `exp` against `iat`, of
  `exp - iat` against a lifetime, or of a future `iat`.
  `rahi-kernel/src/manifest.rs` validates `10 <= L <=
  MAX_ACCESS_TOKEN_LIFETIME_SECS` (86,400).

- **D-P17 (the post-prune clock rollback, model, 2026-09-23; revision
  4).** `docs/design/evidence/043-probes/clock_model.py`, a deterministic
  model of B-6's admission rules and four pruning policies (Python 3.14,
  stdlib, macOS arm64; a model, no rahi code). Revision 3's rule admits the
  counterexample (floor 0, `iat = 100`, `exp = 700`, L = 600, revoked at
  200, pruned at 86,721, clock at 300) by `jti` and by subject; retention
  and the persisted watermark refuse it, the watermark across a restart
  through a real file; a watermark kept only in memory admits it after the
  restart (the persistence control); revision 2's rule admits 7.4 item 4's
  lifetime increase and revision 3's refuses it. A bounded grid of 74,880
  cases per policy (L in {600, 3600, 86,400}, 13 instants each for issue,
  revocation, prune and admission): revision 3 admitted a revoked token in
  5,031, every one with the clock below its last prune; retention and the
  watermark in none. The boundaries of AC-6 (c), the hard maximum and the
  `u64::MAX` claims behave as B-6 says. Cost case: a prune at a clock that
  ran ahead to 1,000,000 leaves every token refused at 400. Limitation: a
  model of the rules as written here, not of the bearer code; FR-014 is
  the product test.
- **D-P18 (a pre-043 supervisor between its read and its spawn, source
  and model, 2026-09-23; revision 4).** Source: v0.2.0
  `crates/rahi-cli/src/lib.rs` `supervise` calls `sup::prepare_rauthy`,
  which reads `<data>/rauthy/rauthy.env` with `read_to_string` into a
  `Command` (`crates/rahi-ops/src/supervise.rs` `prepare_rauthy`), then
  builds the admin client and calls `sup::supervise`, whose
  `supervise_with` calls `rauthy.spawn()` with no further read of the
  volume; v0.1.0 is the same with `rauthy_command`. Model:
  `evidence/043-probes/supervisor_race.py`, one scenario in a disposable
  directory under a 60-second alarm, macOS arm64: prepare, then B-5's fence
  installation, then a stand-in for T4's 0.15 cache, then spawn: the real
  child process spawned; the control, fence then prepare, failed the read
  with `EISDIR` and spawned nothing. The published binary was not paused
  between its read and its spawn; the window in it is the time from the
  read to the spawn, which an ordinary run keeps short and a paused,
  frozen or descheduled process keeps open indefinitely.
- **D-P19 (evidence names and no-replace, 2026-09-23; revision 4).**
  `evidence/043-probes/evidence_names.py`, real `renamex_np(RENAME_EXCL)`
  calls through ctypes on macOS arm64 (the script uses
  `renameat2(RENAME_NOREPLACE)` on Linux; not run there). No-replace onto
  a file, an empty directory and a non-empty directory each failed
  `EEXIST` and changed nothing; a plain `rename` replaced the empty
  directory (the control). Revision 3's fixed name, `evidence/<id>/logs`,
  met its own first occurrence when a second refused start recreated
  `logs/`: the rename refused, the first occurrence's bytes stayed intact,
  and the second stayed at the source, so the verb could not finish T2.
  Revision 4's names, with `seq` in a durably recorded intent, took three
  occurrences to three names with their own bytes, recovered by identity
  after an interruption after the intent (redo) and after the rename
  (done), and refused, changing nothing, when the evidence name held
  another identity. Limitation: a model of the naming and recovery rules,
  not the verb.
- **D-P20 (hiqlite's answer to H-7, and its repair candidate, 2026-09-23;
  revision 4).** `bartekus/hiqlite` pull request #37 (open), head
  `26e2fa0a15b8b94dcc0ef2b733f6cec70922f9df`, branch
  `fix/035-n1-upgrade-exclusion`; code `048fcecd5bdab7d4d12b2207b69f46bf31aa9c99`
  (`3b11e4a` with its review fixes), and `8e4ec4b` is reachable from it.
  `standards/spec/n3-rahi-reconciliation-handoff.md` section 3, source
  only: revision 3's route is sound for pre-043 rahi binaries (0.14
  without `auto-heal`, node id 1) under configuration exclusions revision 3
  did not state: `HQL_DANGER_RAFT_STATE_RESET` (`init.rs:28-69`: a 10 s
  sleep holding nothing, then `logs/`, `logs_cache/` and both snapshot
  directories deleted, the marker kept) and `HQL_BACKUP_RESTORE`
  (`start.rs:52`, `backup.rs:273-287`: on node 1 the database, snapshots
  and `logs/` removed and the restored database written under the fence
  before the marker panic (the marker's survival rests on a `remove_dir_all`
  failing on a file, checked by hiqlite on macOS with rustc 1.95 only); on another node id `remove_dir_all` of the data
  directory) act before any lock or marker; T1 (c)'s evidence is
  sufficient for a stopping node and says nothing about a starting one
  before `LogStore::start`; relocation entry by entry is sound for 0.15
  with `filename_db` unchanged, `state_machine/db` moved whole and the
  marker never relocated (B-4 T2 meets all three); debris names must be
  unique per occurrence; `pre-upgrade-*` inside the data directory is
  hiqlite's namespace, and its repaired build inspects completed
  `pre-upgrade-*` directories, though only one holding `logs_cache` without
  `state_machine_cache`, so revision 3's two-cache directory never matched
  it and no corruption from it is claimed. It also records that 0.14 with
  `auto-heal` deletes the database at a marker and serves; no rahi build
  has that feature. Candidate state: H-1, H-2, H-3 and H-8 implemented and
  candidate-tested (macOS arm64 debug builds and the Linux legs its 035
  section 5.1 names), unreleased; H-5 option 2 stated; the public exclusion
  handle (D-17) and a downgrade fence (D-19) not built. hiqlite 0.15
  (`0.15.0-patched.1`) reads both variables at start (`init.rs:29`,
  `backup.rs:74`). rahi source: every pre-043 app-store open passes
  `refuse_env_restore` first (`Booted::boot`, `serve.rs:226` at v0.1.0 and
  v0.2.0; preflight), and nothing refuses `HQL_DANGER_RAFT_STATE_RESET`.
- **D-P21 (Rauthy's inventory and candidate, 2026-09-23; revision 4).**
  `bartekus/rauthy` local worktree, branch `work/0.36.2-patched.3`, commit
  `51e732802ba48133fb430303f9cc20f5e62bf133`, unpublished:
  `RELEASE-STATE-INVENTORY.md` (read from source at `513bcc98`, the tree of
  `v0.36.2-patched.2` plus documentation, nothing measured) and
  `RELEASE-PRODUCER-RESPONSES.md`. Disk-backed cache by default, TTLs kept
  as absolute expiries, a release restart clearing only the HTML and
  application caches; sessions, refresh tokens (browser and device),
  `issued_tokens.revoked`, signing keys and API keys in SQL; the cache-only
  items B-6b lists; a stale database restore reviving the credentials and
  security configuration B-6c lists; an in-place `HQL_BACKUP_RESTORE`
  keeping the cache, newer than the restored SQL; a consumer's access-token
  floor unable to stop a revived refresh credential. R-1 (a `storage` field
  on `/auth/v1/health`: `ok`, `degraded`, `terminal`, `unknown`) implemented
  and tested locally, unreleased; R-4 answered by the unsupported-downgrade
  statement (route 2); a Rauthy build on hiqlite's repair not started, since
  at the time of writing no candidate commit existed for it. None of this is
  released, and 043 relies on none of it as a mechanism.

### 7.3 Revision 2 corrections (2026-09-23)

What revision 1 (`5707f60`) got wrong, and what replaced it.

1. **T0 to T3 ownership.** Revision 1 held `hiqlite-owner.lock` and both
   legacy WAL locks until exit and opened the store at T3 in the same
   process; D-P6 shows that start fails. Releasing them before T3 would
   have left the in-place store with no exclusion of pre-043 binaries,
   which revision 1 assumed `cell.lock` provided; it does not, since no
   pre-043 binary knows `cell.lock`. And the lock revision 1 held on the old
   `logs_cache/lock.hql` inode moved with the directory, protecting nothing
   at the original name. Revision 2 holds no hiqlite lock through its own
   descriptors (B-4, B-4a) and excludes pre-043 binaries by the fence, which
   does not depend on any process being alive.
2. **Interruption before the guard.** Revision 1 armed the guard at T4, so
   every interruption from T2 to T3 left a store a pre-043 binary opens and
   serves (D-P7). Revision 2 writes the guard at T1 before anything
   changes. The rejected alternative, an in-place guard written at T1,
   would have to be removed before any in-process 0.15 open (0.15 panics on
   it, like 0.14), leaving a window with neither the guard nor hiqlite's own
   marker at every such open; relocation removes the need to ever remove
   it. A second rejected alternative, swapping directories atomically,
   needs `renameat2(RENAME_EXCHANGE)` or `renamex_np(RENAME_SWAP)`; the
   per-entry relocation needs only `rename`.
3. **Floor lifetime.** Revision 1 lifted the floor at `before + V` with V
   from the first post-upgrade read of Rauthy's lifetime. That read does not
   bound every pre-upgrade token: tokens were issued under whatever
   lifetime Rauthy applied before the upgrade, which a later read cannot
   observe (a decrease at the upgrade makes V too short); the read covers
   declared clients only, at one moment; and it can be delayed or fail.
   Revision 2's floor never lifts (P-9), so no historical lifetime is
   needed, and the bearer's lifetime ceiling bounds every admitted token.
4. **Stop outcomes.** Revision 1 read a record with `received_at` and no
   outcome as a forced exit. It proves only that the stop did not finish
   recording; B-10 now separates the observed outcome from the cause and
   labels a kill only when a witness recorded it. And revision 1 did not
   notice that `main` returns `0` on a store timeout, a phase overrun and a
   killed Rauthy (D-P9, FR-009).
5. **The old image and Rauthy.** Revision 1 said a v0.2.0 serve refuses and
   its supervisor then ends its Rauthy. v0.2.0's `supervise` spawns Rauthy
   and waits for its health before `serve` reads anything (031 B-3), so on
   a volume whose Rauthy directory is already 0.15, old Rauthy would open
   it first. D-P8 shows the default entrypoint never reaches `supervise`
   on a fenced volume; B-5 states the remaining case as an operator
   precondition and a producer request.

### 7.4 Revision 3 corrections (2026-09-23)

What revision 2 (`95622f1`) got wrong or left open, and what replaced it.

1. **A stopping pre-043 node.** Revision 2's T1 accepted a guard with both
   WAL locks free. A pre-043 node releases both before it removes its
   marker and closes SQLite (D-P12), so T1 could proceed while the old
   process was still writing its database, and T2 would then move that
   database. T1 now also requires no SQLite `-wal` or `-shm` beside it,
   and re-verifies the guard's identity and content after the probe
   (D-P11: an old start truncates the guard in place; an old clean stop
   unlinks it by path). A refusal leaves the guard rather than removing it:
   revision 2's "remove the guard when its content is this `id`" could
   unlink a marker an old node had just truncated and adopted.
2. **A partial guard.** Revision 2 created the guard with `O_EXCL` and then
   wrote its content, so a crash left an empty marker indistinguishable from
   a pre-043 node's. The guard is now published whole by `link(2)`; an
   empty or foreign marker is never this transition's, and is refused and
   left in place.
3. **Relocation provenance.** Revision 2's recovery read an existing
   destination as a completed move and a surviving source as debris. The
   plan now records identities before the first rename and recovery decides
   by identity; every rename is no-replace, since a plain `rename` silently
   replaces a file or an empty directory; symbolic links and device
   boundaries refuse before the intent. Unexpected state refuses and
   overwrites nothing.
4. **Pruning under a raised lifetime.** Revision 2 pruned at `revoked_at +
   V(L*)`. Timeline: L = 600, so L* = 600; Rauthy is misconfigured and
   issues a token with `iat = 0`, `exp = 3600`, which the ceiling refuses;
   it is revoked at `r = 100`, and its row is pruned at `820`; at `1000` a
   deploy raises L to 3600; the token now passes the ceiling and is admitted
   until `3660`. Pruning now uses `L_max`, which no deploy of this version
   can exceed. (Revision 4 withdraws this pruning too: 7.5 item 3.)
5. **Admission checks.** `exp < iat`, a future `iat`, and overflow in `exp
   - iat` were unspecified; today's validator enforces none (D-P16). They
   are now refusals.
6. **Locks before reads.** Revision 2's gate read the state and layout
   before taking `cell.lock`, and exempted `first-boot`. The gate now locks
   first; `transition.lock` keeps attaching verbs, which hold no
   `cell.lock`, out of a transition or restore for their whole attached
   life; `first-boot` takes both locks because it creates the fences and the
   app store's directory.
7. **Debris.** Revision 2 said old starts leave only empty files. The
   v0.2.0 `serve` left a non-empty WAL and `meta.hql` under the fence path
   (D-P14). Normal starts now accept debris without touching it and refuse
   only a database at the legacy path or a missing or foreign marker.
8. **Pre-043 supervisors.** Revision 2 left a directly started pre-043
   `supervise` to the operator. It spawns Rauthy before anything reads the
   fence (D-P14). P-10's supervisor fence stops every published one before
   the spawn.
9. **Abort.** "Returns the volume to the pre-043 layout exactly" is now the
   restoration of operational data by identity, with the side effects
   named (B-5a).
10. **F-130 is on the normal crash path.** Revision 2 called the
    interrupted Rauthy move the producer's and AC-4 still required its
    recovery. B-4b now gates completion and qualification on a repaired
    producer build (P-12).
11. **R-3.** The release assets exist and agree (D-P15).

### 7.5 Revision 4 corrections (2026-09-23)

What revision 3 (`abd66fd`, spec blob `d2fd7bf`) got wrong or left open,
and what replaced it. Items 1 to 3 are design corrections; items 4 and 5
are precision; item 6 is state. None reopens D-1 to D-6.

1. **Old invocations that act before any lock or marker.** Revision 3's
   T1 (c) proves that no 0.14 node past its log store's start has the
   legacy path open; revision 3 stated no precondition for an old process
   that acts before that point. A 0.14 process with `HQL_DANGER_RAFT_STATE_RESET` or
   `HQL_BACKUP_RESTORE` in its environment acts destructively before it
   takes any lock or meets the marker, where no check of the directory can
   see it (hiqlite's H-7 answer, Q1 and Q2, D-P20). B-4 now states both as
   preconditions on every old process on the volume, beside the stopped
   and removed old container with its restart sources disabled, which is
   kept. B-3 and B-4a now also refuse both variables in this version's own
   environment, since 0.15 reads them when rahi opens the app store in
   process; that check says nothing about another process's environment.
2. **The supervisor fence is not a universal exclusion.** Revision 3 said
   every published pre-043 `supervise` exits before spawning Rauthy. One
   that read `rauthy.env` before T1 (e) holds a built `Command` the fence
   cannot invalidate and spawns it whenever it resumes, after T4 included
   (D-P18). B-5 now states the exact residual guarantee (a read that opens
   the path at or after T1 (e)'s move of the old file fails before the
   spawn) and B-4's first
   precondition requires every old supervisor and child stopped, direct
   invocations included. This does not contradict the stopped-container
   procedure, which it narrows; no public hiqlite exclusion interface is
   asked for.
3. **Pruning under a backward clock step.** Revision 3 pruned at
   `revoked_at + V(L_max)`. The hard maximum fixed revision 2's
   lifetime-increase failure, but a clock set back after a prune brings a
   revoked token back with its row gone (B-6's counterexample, D-P17), and
   neither the floor nor P-11 covers tokens issued after the transition.
   Revision 3's pruning is withdrawn; P-9 now offers retention (recommended)
   or a persisted pruning watermark with fail-closed admission below it, as
   two exact texts for the owner's choice. The admission refusals stay, the
   hard maximum is now explicitly a check that reads no manifest, claims
   outside `u64` and every overflow refuse, and the floor stays inclusive
   and permanent. B-6b's transition gap under a backward step is unchanged
   by either option; P-11 remains the owner's separate choice.
4. **Evidence names, and the aside directory.** Revision 3 already forbade
   replacing anything, so a second occurrence of the same debris could not
   overwrite the first; it would have stalled T2 at a no-replace refusal
   (D-P19). Every move to evidence now gets a name unique per occurrence,
   allocated in its recorded intent, with recovery by identity. The app
   store's 0.14 caches now go to the aside directory, outside the app store,
   instead of `<app store>/pre-upgrade-<instant>/`, which is inside
   hiqlite's reserved namespace. H-7 shows no corruption from revision 3's
   complete two-cache directory; the move is namespace hygiene for later
   hiqlite versions, not a repair.
5. **Rauthy's cache and restore.** Revision 3 listed IP bans and
   failed-login counters as the upgrade's losses and stated the stale
   refresh boundary in one sentence. With the producer's inventory (D-P21),
   B-6b lists every cache-only item the move loses and notes that a normal
   restart loses none of them, and B-6c lists what a stale restore revives,
   including a refresh credential that mints tokens rahi's floor admits and
   an in-place restore that keeps a cache newer than the restored database.
   The obligation stays open.
6. **Producer state.** H-6 is done, H-7 answered with its limits, H-1, H-2,
   H-3 and H-8 implemented in an unreleased hiqlite candidate, R-1
   implemented in an unreleased Rauthy branch, R-2 answered from source,
   R-3 closed (D-P20, D-P21). No request's class changes: H-8 stays
   N1-release-blocking and B-4b's gate is unchanged.

## Verification

```verify:cli
cargo test -p rahi-store --locked --test dependency_identity
cargo test -p rahi-store --locked --test blob
cargo test -p rahi-ops --locked --test upgrade
cargo test -p rahi-ops --locked --test cell_lock
cargo test -p rahi-ops --locked --test restore
cargo test -p rahi-idp --locked --test revocation_durable
cargo test -p rahi-cli --locked --test cli every_verb_locks_before_it_reads_opens_or_spawns
cargo test -p rahi-cli --locked --test terminal
cargo test -p rahi-cli --locked --test stop_budget
cargo test -p rahi-cli --locked --test stop_outcome
```
