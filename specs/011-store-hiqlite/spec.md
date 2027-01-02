---
id: "011-store-hiqlite"
title: "The store: hiqlite in-process with txn, two read calls, migrations, and backup"
status: approved
kind: "kernel"
domain: "store"
created: "2026-09-03"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 1
depends_on:
  - "010-workspace-and-core-types"
establishes:
  - "crates/rahi-store/Cargo.toml"
  - "crates/rahi-store/src/lib.rs"
  - "crates/rahi-store/src/config.rs"
  - "crates/rahi-store/src/error.rs"
  - "crates/rahi-store/src/store.rs"
  - "crates/rahi-store/src/txn.rs"
  - "crates/rahi-store/src/query.rs"
  - "crates/rahi-store/src/migrate.rs"
  - "crates/rahi-store/src/backup.rs"
  - "crates/rahi-store/tests/store.rs"
  - "crates/rahi-store/tests/txn.rs"
  - "crates/rahi-store/tests/migrate.rs"
  - "crates/rahi-store/tests/backup.rs"
  - "crates/rahi-store/tests/common/"
extends:
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.dependencies" }, nature: additive }
  - { spec: "010-workspace-and-core-types", unit: "deny.toml", nature: additive }
constrains:
  - { flavor: invariant-freeze, unit: "crates/rahi-store/src/txn.rs", note: "one txn is the atomic unit; constitution IX" }
summary: >
  The application store: hiqlite linked as a library, opened from the Config
  with its own data directory and ports (never rauthy's), exposing exactly
  the surface the interface contract decided: execute, txn as the write path
  for anything with an invariant, query on the local replica and
  query_consistent through the leader as two named calls, migrations as
  versioned DDL run by a verb and never at boot, and the leader-only
  encrypted backup surface. Carries enrahitu://032 §3.1, §3.3, §3.6, §3.8.
---

# 011: The store

## 1. Purpose

hiqlite is a library, not an API (enrahitu://002 retired its HTTP surface
for that reason). This spec is the one place the chassis opens it, and it
writes the surface down first, derived from the ten decisions enrahitu made
against hiqlite's implementation rather than its docs (enrahitu://032). The
constraints those checks found (a ten-second lease, one global notify
channel, replayed events after restart) shape spec 012; this spec holds the
atomicity boundary, read consistency, migration ownership, and backup.

## 2. Territory

The whole of `crates/rahi-store` as it stands after this spec. Coordination
(lock, notify, outbox, watermark) is spec 012's territory inside the same
crate; it `extends` this spec's `lib.rs`. The store exposes `Store` and a
`StoreHandle` clone for other crates; nothing else in the workspace names
hiqlite.

## 3. Behavior

- **B-1 (open).** `Store::open(cfg: &StoreConfig) -> Result<Store, Error>`
  starts a hiqlite node with `RaftType::Sqlite` and `RaftType::Cache`
  groups under `cfg.data_dir` (default `/data/hiqlite`), bound to
  `cfg.raft_addr` and `cfg.api_addr`, a single voter unless `cfg.nodes`
  lists peers, and encryption keys from `cfg.enc_keys`. It awaits the Raft
  election before returning. It MUST refuse a `data_dir` equal to or inside
  the rauthy data directory (`Error::Config`).
- **B-2 (execute and txn).** `execute(sql, params) -> Result<ExecuteResult>`
  is the single-statement write. `txn(statements: Vec<Statement>) ->
  Result<Vec<ExecuteResult>>` submits a batch as one Raft operation and is
  the write path for anything with an invariant. There is no API that
  commits a SQL write and a notify atomically, because there cannot be one.
- **B-3 (two read calls).** `query<T: DeserializeOwned>(sql, params) ->
  Result<Vec<T>>` reads the local replica. `query_consistent<T>(sql, params)
  -> Result<Vec<T>>` takes the leader round-trip. There is no consistency
  flag; the two names force every call site to state its requirement.
- **B-4 (migrations).** `migrate(migrations: &[Migration]) ->
  Result<MigrationReport>` reads `schema_version` with `query_consistent`,
  applies each higher-versioned `Migration { version: u32, name, sql }`
  through `txn` in order, and records each in `schema_version` inside the
  same `txn` as its DDL. It is called by the `migrate` verb (spec 030) and
  MUST NOT be called from `Store::open`. The store's own baseline migration
  (`schema_version` itself) is version 0.
- **B-5 (backup).** `backup() -> Result<BackupId>` issues hiqlite's
  `VACUUM main INTO` on the writer thread; it is leader-only and returns
  `Error::Stale` on a follower. `backup_list_local()` and
  `backup_list_s3()` list snapshots. Restore is NOT on this surface: it is a
  boot-time concern of spec 030.
- **B-6 (feature set).** hiqlite is built with `sqlite`, `cache`,
  `counters`, `dlock`, `listen_notify_local`, `backup`, and `s3`; never
  `listen_notify` (remote listeners are a second egress path). hiqlite is
  the released crate from the registry, never a fork or a patch (D-10).
  *(Amended 2026-09-12, D-11: `counters` arrived through spec 012 D-8.)*
  *(Scoped exception 2026-09-17, D-12: a temporary `[patch.crates-io]`
  pins `hiqlite` and `hiqlite-wal` to the upstream commit carrying the
  lock-handler fix, because no published release contains it. The rule
  above is suspended for that one dependency and revision, not amended,
  and returns when upstream publishes. Published crates keep the registry
  declaration, so a consumer resolving from crates.io does not receive the
  fix and must declare the same patch itself.)*
- **B-7 (rauthy's store is invisible).** No function in this crate accepts
  or derives a path under the rauthy data directory; the config type has no
  field for it.

## 4. Functional requirements

- **FR-001.** Tests run against a single-voter node in a temp directory
  (no network peers) and cover: open and health; `execute` round-trip;
  `txn` atomicity (a batch whose last statement fails leaves no row from
  its first); `query` after `execute` on the same node; `migrate` applied
  once, idempotent on re-run, refusing a lower version than recorded.
- **FR-002.** A test asserts `Store::open` refuses a `data_dir` inside the
  rauthy directory with `Error::Config`.
- **FR-003.** A test asserts `backup()` produces a file under the backup
  directory and `backup_list_local()` lists it; S3 listing is exercised only
  when `RAHI_TEST_S3` names a bucket, otherwise skipped with a message.
- **FR-004.** `StoreConfig` is built from `rahi_types::Config` by one pure
  function, tested for the port defaults that leave `8100`/`8200` free.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-store --locked` passes.
- **AC-2.** `cargo tree -p rahi-store` shows `rahi-types` as the only
  workspace dependency.

## 6. Out of scope

Locks, notify, outbox, and the revision watermark (012); the decision chain
(013); the restore verb and the first-boot marker (030, 031).

## 7. Resolved decisions

- **D-1 (2026-09-05, build session).** hiqlite `0.14` with
  `default-features = false` and exactly the B-6 set. The default
  `auto-heal` (silent WAL repair) and `toml` features are off: a chassis
  that fails closed on integrity (constitution XI) does not heal storage
  silently. `serde_json` is a runtime dependency (already in the tree
  through hiqlite) for the owned-row mapping of D-2.
- **D-2 (2026-09-05, build session).** `query_consistent<T:
  DeserializeOwned>`: hiqlite returns owned rows from the leader with no
  serde path, so the store flattens each owned row into a name-to-value
  map and deserializes it, giving both read calls the same caller types.
  Alternative rejected: a `FromRow` trait, which would have put a hiqlite
  type in every caller's signature.
- **D-3 (2026-09-05, build session).** Rauthy's territory is recognised
  structurally: `Store::open` refuses any `data_dir` with a `rauthy` path
  component, because rauthy's directory is the `rauthy` sibling on the
  same volume (thesis §3) and B-7 forbids a field naming it.
- **D-4 (2026-09-05, build session).** The chassis `Config` carries no
  secrets, so `StoreConfig::from_config(&Config, StoreSecrets)` takes them
  as a second argument and stays pure. `StoreSecrets` holds the two hiqlite
  shared secrets and the at-rest key set as raw 32-byte keys; spec 030
  custodies them under `/data/keys`. `Debug` on secret-bearing types
  redacts.
- **D-5 (2026-09-05, build session).** `schema_version` has no timestamp
  column. hiqlite panics on `unixepoch()`, `time()`, and every other
  non-deterministic SQL function on the write path, because each follower
  must apply identical bytes. Consequence for every later spec: a
  timestamp that reaches the store is a caller-supplied value, never a SQL
  default.
- **D-6 (2026-09-05, build session).** `Migration.sql` may hold several
  statements separated by `;`; the store splits and applies them inside
  the same `txn` that records the version. Trigger bodies, which contain
  `;`, are not supported by the splitter. Migrations are validated as a
  list (strictly ascending, never `0`) before anything runs; a recorded
  version is skipped regardless of its text; an unapplied version below
  the recorded one is `Error::Conflict`.
- **D-7 (2026-09-05, build session).** hiqlite's `backup()` returns
  nothing, so `BackupId` is the newest `backup_node_<id>_<ts>.sqlite` that
  appears in the local listing after the call. The follower check runs
  before the call through `is_leader_db`, so a follower gets
  `Error::Stale` without a round-trip. `backup_list_s3` without a target
  is `Error::Config` rather than hiqlite's empty list.
- **D-8 (2026-09-05, build session).** The cache group has one index,
  `Cache::Kv`; spec 012 grows the enum through an `extends` edge on
  `store.rs`. `Store` owns the lifecycle (`open`, `shutdown`) and derefs
  to the clonable `StoreHandle` that carries every operation.
- **D-9 (2026-09-05, build session; accepted 2026-09-05, human decision).**
  hiqlite's tree fails the 010 B-3 policy on two counts, and this spec
  extends `deny.toml` additively rather than weakening the policy:
  `CDLA-Permissive-2.0` is allowed for `webpki-root-certs` (the Mozilla
  root store as data), and `RUSTSEC-2026-0194` and `RUSTSEC-2026-0195`
  (quick-xml 0.39, both denial-of-service in XML parsing) are ignored with
  reasons, because the fixed quick-xml is a semver-breaking jump that no
  released `cryptr` under hiqlite 0.14's pin can reach, and the only XML
  the workspace parses is the listing of its own configured backup bucket.
  The ignores are to be removed the moment hiqlite lifts `cryptr`.
  Alternative rejected: a `[patch]` to a fork, which the constitution
  forbids. Reviewed and accepted on 2026-09-05; the exception stands until
  hiqlite moves, and no further review is pending.
- **D-10 (2026-09-12, corpus amendment; owner decision RH-06; hiqlite
  provenance).** The store keeps the actual upstream hiqlite dependency:
  the released crate from crates.io (`hiqlite 0.14.0` in `Cargo.lock` at
  `c13cc70`, a registry source with a checksum), with no `[patch]`, no git
  source, and no vendored copy. The July proposal that the family maintain
  a deliberate fork of hiqlite as its state engine, tracking upstream
  (enrahitu://001 §4.7, the architecture rewritten on 2026-07-19), is
  reversed for rahi, and this entry records the reversal. The engine
  constraint that section recorded and rahi relies on, two Raft groups
  whose SQL write and notify are never atomic, is carried by B-2; where
  rahi measured the engine differently (the cache group survives a
  restart, 012 D-6), rahi's measurement governs. D-9 rejected a `[patch]`
  to a fork and attributed the rule to the constitution, which states no
  rule about hiqlite; from this date the authority for "no fork" is this
  decision. A change that needs hiqlite to behave differently goes
  upstream or waits for a release that carries it, as D-9 already does for
  `cryptr`.
- **D-11 (2026-09-12, corpus amendment; owner decision RH-06).** B-6's
  feature list now names `counters`, which spec 012 D-8 added additively
  on 2026-09-06 and which the workspace has built with since, so the
  list matches the dependency as declared. D-1's "exactly the B-6 set" is
  true again. No code changed.
- **D-12 (2026-09-17, owner decision, explicit and scoped; a temporary
  `[patch.crates-io]` for the lock-handler fix).** This is a **narrow,
  temporary exception** to B-6's "never a fork or a patch" and to D-10's
  "no `[patch]`, no git source, and no vendored copy". D-9, D-10 and B-6's
  original text stand exactly as written and are not amended: this entry
  suspends them for one dependency, for one named revision, until one
  stated condition is met.

  **What is superseded.** For the duration of this exception only: D-10's
  prohibition on `[patch]` and a git source, as it applies to `hiqlite`
  and `hiqlite-wal` and to nothing else. D-10's reversal of the fork
  proposal is untouched, and rahi still maintains no fork: a patch to an
  upstream commit is not a fork, and no rahi-authored change to hiqlite is
  permitted under this exception.

  **The revision.** `[patch.crates-io]` pins `hiqlite` and `hiqlite-wal` to
  `https://github.com/sebadob/hiqlite` at commit
  `8f3b9bde9454d563d604f49c527e1527e193c4ab`, the merge commit of upstream
  PR #352, "fix: Make the distributed-lock handler fault-tolerant and
  deadlock-free", merged 2026-08-11. The pin is that exact commit and not a
  branch: upstream `main` has since taken eleven further commits, including
  a state-machine engine (#364) and WAL durability changes (#357, #361),
  which this exception deliberately does not adopt.

  **Why.** Releasing a stale lease after another holder has taken over on
  TTL can panic hiqlite 0.14.0's lock handler and take unrelated locks down
  with it. The fix is merged upstream and unreleased: the newest published
  hiqlite is 0.14.0 of 2026-07-06, which predates the merge, so no
  registry version carries it (verified 2026-09-17 against the crates.io
  API and the repository's releases). D-10's instruction is to go upstream
  or wait for a release. rahi went upstream: the release request is
  https://github.com/sebadob/hiqlite/issues/366, opened 2026-09-17 after
  confirming no equivalent request existed. Waiting is what this exception
  declines, because a downstream consumer is blocked on a defect whose
  repair exists.

  **What it does not reach.** A `[patch.crates-io]` binds this workspace's
  own builds: rahi's tests, its binaries, and the images a tag builds. It
  is **not** inherited by anyone who depends on rahi. A consumer resolving
  the chassis from crates.io gets published crates whose dependency
  declaration is the unchanged registry requirement `hiqlite = "0.14"`,
  which resolves to 0.14.0 **without** the fix. Passing tests in this
  patched workspace are therefore evidence about this workspace and about
  nothing a registry consumer runs. A consumer that needs the fix declares
  the identical `[patch.crates-io]` in its own workspace root; the
  consumer contract states this.

  **Preserved deliberately.** Every crate keeps its registry version
  declaration, so `cargo package` and `cargo publish` continue to work and
  spec 039's crates.io channel and AC-4 stay intact. A `[patch]` section is
  workspace-root metadata that publication does not carry.

  **The supply-chain gate.** `deny.toml` keeps `unknown-git = "deny"` and
  gains exactly one `allow-git` entry, the upstream repository, following
  D-9's practice of extending that file additively rather than weakening the
  policy. cargo-deny matches an allow-git entry by repository and not by
  revision, so the entry admits the repository while the pinned revision is
  held by the workspace root and `Cargo.lock`. The entry is removed with the
  patch.

  **Removal condition.** The moment an upstream registry release contains
  PR #352, the patch is removed, the dependency moves to that published
  version, and the lease regression tests are re-run against it. The
  exception ends there; it does not survive into the release that adopts
  the fix. Adopting that release is its own governed change, and reviews
  the whole release, not only #352.
- **D-13 (2026-09-24, correction session, owner-authorized work order; reads
  no B-n: a test-support defect).** `tests/common/mod.rs`'s `free_addr`
  bound `127.0.0.1:0`, read the port, and dropped the listener before
  hiqlite (or the spawned cell) bound it. That is a time-of-check race:
  under parallel test binaries another process could take the port in the
  gap, and hiqlite then panicked in its `start.rs` with `valid RPC socket
  address: AddrInUse`. hiqlite binds the address itself and accepts no
  listener, so holding the socket until the bind is not available. The
  allocator now hands out ports from 20000..32000, below the Linux
  (32768..60999) and macOS (49152..65535) ephemeral ranges so no outbound
  connection is given one, starting at an offset derived from the process id
  and advanced by an in-process atomic counter. Each candidate is claimed by
  an exclusive `File::try_lock` on `<temp>/rahi-test-ports/<port>.lock`,
  held until the process exits, and then probed with a bind; a held lock or
  a failed bind moves on to the next candidate. Every copy of the allocator
  in the workspace (the store, ledger, kernel, edge, idp, ops and cli tests
  and the harness) uses the same range and lock directory, so two
  concurrently running test processes, from this checkout or another, never
  hand out the same port. This applies to every store test. The helpers keep
  their signatures, so no caller changed. Rejected: a shared helper crate or
  a dev-dependency on `rahi-harness`, which would add a dependency edge from
  a lower-numbered spec to a higher one; and retrying on `AddrInUse`, which
  hiqlite reports as a panic rather than an error.
- **D-14 (2026-09-25, owner decision, recorded from 043 D-1 and D-15; the
  patched-dependency exception).** B-6's "the released crate from the
  registry, never a fork or a patch" and D-10 stand as written. They are
  suspended for exactly the published, provenance-pinned artifacts of 043
  D-15: the crates.io packages `hiqlite-patched =0.15.0-patched.3`,
  `hiqlite-wal-patched =0.15.0-patched.3` and `hiqlite-derive-patched
  =0.15.0-patched.3`, with the checksums of 043 D-15, consumed under the
  name `hiqlite` by package rename; and the Rauthy image
  `ghcr.io/bartekus/rauthy-patched:0.36.2-patched.3@sha256:d75cac0f708f3e238c458b622fea2f0b7dda9b67e9435eeafa37698d88a2a3c8`.
  D-12's `[patch.crates-io]` and the hiqlite allow-git entry end with
  043. rahi authors no change to either artifact and maintains no fork. A
  later version of either is its own governed adoption. Unlike D-12, the
  exception reaches registry consumers: the published `rahi-store`
  declares the renamed package, so a consumer resolves the same crates.
- **D-15 (2026-12-26, build session; one local listing that tolerates a
  backup being written).** `backup_list_local` had two implementations:
  hiqlite's inside the node and rahi's own for an attached handle. Both read
  an entry's metadata before checking its name, so a file renamed or removed
  between the two steps failed the whole listing with a not-found error.
  hiqlite publishes a snapshot by renaming a temporary file in that
  directory. rahi now reads the directory itself for both handles, checks
  for the exact `backup_node_<id>_<ts>.sqlite` name first, and skips a file
  that is gone by then. The attached listing no longer includes the
  unfinished `.sqlite.tmp` file. A missing directory is an empty list for
  both; any other read error is still `Error::Io`. How it was observed: a
  standalone probe with the same order of steps failed 4 of 20,000 listings
  while files were being renamed, with the directory present each time, and
  0 of 20,000 with this order. It has not been caught inside rahi. Rejected:
  retrying the listing on a not-found error, which can meet the same race
  again. No requirement text changed.
- **D-16 (2026-12-30, maintenance; reads no B-n: a test-support defect).**
  The test port allocator in `crates/rahi-store/tests/common/mod.rs` probes
  a port with a bind and drops the listener. On macOS a socket is marked
  close-on-exec in a second step, so a child that another thread spawns
  between the two steps keeps a listening copy, and the port stays taken for
  that child's life although the probe is closed. The cell or store given
  the port then fails to bind it with `Address already in use`. The
  allocator now also connects to the port after the probe is dropped, and
  goes on to the next port if anything answers. Every copy of the allocator
  in the workspace has the same check. Only test ports are affected; no
  requirement changes.

- **D-17 (2027-01-01, correctness fix; a consistent read has a limit).**
  hiqlite 0.17.0 allows the answer to a consistent read 120 seconds. Before
  that, on every node, the leading one too, the read is handed to the task
  that holds the connection to the leader, through a channel with one place,
  and that step has no limit. While no leader can be reached the task reads
  nothing, and a read waits for as long as that lasts. `query_consistent` now
  ends after 120 seconds as a whole with an `Error::Upstream` that
  `is_timeout` recognises. The limit is hiqlite's own for the answer, so a
  long read of the ledger is not cut shorter than before. It is always an
  error and never an empty result, so a caller that asks whether something
  was revoked refuses on it (043 D-39). `StoreHandle::with_wait_limit` lowers
  the limit for one handle and cannot raise it. `execute` and `txn` still
  have no limit on the same step on a node that does not lead: ending a write
  leaves its outcome unknown, and that needs a decision of its own. Rejected
  alternative: a limit only in the revocation check, which leaves the ledger,
  the outbox and the lease waiting. No requirement text changed.

## Verification

```verify:cli
cargo test -p rahi-store --locked
```
