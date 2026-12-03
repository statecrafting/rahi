---
id: "010-workspace-and-core-types"
title: "Cargo workspace and the core types: Error, Principal, Revision, FenceToken, Config"
status: approved
kind: "kernel"
domain: "types"
created: "2026-09-03"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 1
depends_on:
  - "002-chassis-thesis"
establishes:
  - "Cargo.toml"
  - "rust-toolchain.toml"
  - "deny.toml"
  - "crates/rahi-types/Cargo.toml"
  - "crates/rahi-types/src/lib.rs"
  - "crates/rahi-types/src/error.rs"
  - "crates/rahi-types/src/principal.rs"
  - "crates/rahi-types/src/revision.rs"
  - "crates/rahi-types/src/config.rs"
  - "crates/rahi-types/src/version.rs"
  - "crates/rahi-types/tests/"
summary: >
  The first build: a virtual Cargo workspace with the toolchain pinned,
  unsafe denied, one shared dependency table, and a supply-chain policy; plus
  rahi-types, the plain-data substrate every other crate depends on and that
  depends on nothing in the workspace. It fixes the Error enum with the four
  exit codes, the Principal as the IdP's subject plus claims, the Revision
  and FenceToken newtypes the store's invariants are written against, the
  Config tree derived from one public URL, and the schema version constants.
---

# 010: Cargo workspace and the core types

## 1. Purpose

Every crate shares a handful of value types, and two of them (`Revision`,
`FenceToken`) are the vocabulary of the store's invariants (constitution
IX). If they are defined twice they drift. This spec creates the workspace
and pins those types in one dependency-free crate, together with the
`Principal` whose only identifier is rauthy's `sub` (constitution VII) and
the `Config` that derives everything from one public URL (thesis §3).

## 2. Territory

The workspace root (`Cargo.toml`, `rust-toolchain.toml`, `deny.toml`) and
the whole of `crates/rahi-types`. Later specs that add a third-party
dependency declare an `extends` edge on this spec's `Cargo.toml` section
`workspace.dependencies`.

## 3. Behavior

- **B-1 (workspace).** The root `Cargo.toml` is a virtual workspace with
  `members = ["crates/*", "apps/*"]`, `resolver = "3"`, a
  `[workspace.package]` table (edition 2024, `rust-version`, license
  `Apache-2.0`, repository URL), `[workspace.lints.rust]` with
  `unsafe_code = "deny"`, `[workspace.lints.clippy]` denying `unwrap_used`,
  `expect_used`, and `indexing_slicing` in library code, and a single
  `[workspace.dependencies]` table where every third-party version lives.
  Crate manifests reference `workspace = true` for everything they inherit.
- **B-2 (toolchain).** `rust-toolchain.toml` pins a stable channel by exact
  version with `components = ["rustfmt", "clippy"]`. `Cargo.lock` is
  committed and every gate passes `--locked`.
- **B-3 (supply chain).** `deny.toml` allows `MIT`, `Apache-2.0`,
  `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`, `Zlib`, `MPL-2.0`,
  and `MIT-0`; denies unknown registries and git sources; warns on
  duplicate versions; denies advisories with a known fix.
- **B-4 (`Error`).** One `Error` enum for the workspace's library crates
  with variants `Validation(String)`, `NotFound(String)`, `Conflict(String)`,
  `Integrity(String)`, `Denied(String)`, `Unauthorized(String)`,
  `Stale(String)`, `Io(String)`, `Config(String)`, and `Upstream(String)`,
  each carrying an owned message, plus `fn exit_code(&self) -> i32`
  mapping to `1` (validation, not found, conflict, integrity, denied,
  unauthorized), `2` (stale), and `3` (io, config, upstream). Binaries map
  exit codes in exactly one place through this function.
- **B-5 (`Principal`).** `Principal { sub: Sub, email: Option<Email>,
  email_verified: bool, roles: BTreeSet<Role>, issued_at: UnixSeconds }`.
  `Sub` is an opaque newtype over `String` with no constructor from any
  other identifier. `email_verified` defaults to `false` when absent; there
  is no accessor that returns an email for an unverified principal without
  the caller naming it (`email_unverified()`).
- **B-6 (`Revision` and `FenceToken`).** `Revision(u64)` and
  `FenceToken(u64)` are `#[repr(transparent)]` newtypes with `Ord`, no
  arithmetic, and a single `next()` on `Revision`. They are never
  constructed from a clock.
- **B-7 (`Config`).** `Config::from_env(reader: &dyn EnvReader) ->
  Result<Config, Error>` builds the whole tree from `RAHI_PUBLIC_URL` plus
  optional overrides: `public_url`, `data_dir` (default `/data`), the
  hiqlite bind addresses (defaults `127.0.0.1:8300` and `:8400`, leaving
  `8100`/`8200` to rauthy), the rauthy loopback base (`127.0.0.1:8080`),
  the cookie scheme (`Secure` iff the public URL is `https`),
  `trusted_proxy_hops` (default `0`), and the OTLP endpoint (`None` by
  default). `EnvReader` is a trait so tests inject a map.
- **B-8 (versions).** `version.rs` holds `pub const` schema versions as
  `&str` in `MAJOR.MINOR.PATCH`: `STORE_SCHEMA_VERSION`,
  `LEDGER_SCHEMA_VERSION`, `MANIFEST_SCHEMA_VERSION`, all `"1.0.0"`.
  Bumping a MAJOR is a spec amendment.
- **B-9 (plain data).** Every public type is owned, `Clone`, `Debug`,
  `PartialEq`, `Eq`, and serde-derived; no lifetimes, generics, or trait
  objects appear in a public field. Nothing in this crate reads
  `std::time` or `std::env` directly; `BTreeMap` and `BTreeSet` are the
  only collections.

## 4. Functional requirements

- **FR-001.** `cargo build --workspace --locked` and `cargo clippy
  --workspace --all-targets --locked -- -D warnings` pass with
  `rahi-types` as the sole member; `cargo tree -p rahi-types` shows no
  workspace crate.
- **FR-002.** Tests cover every `Error` variant's exit code, `Principal`
  serde round-trip and the `email_verified` default, `Revision::next`,
  `FenceToken` ordering, and `Config::from_env` for `http` and `https`
  public URLs and for each override.
- **FR-003.** A test reads the crate's own sources and asserts none
  contains `std::time`, `std::env`, `HashMap`, or `HashSet` outside a
  comment.
- **FR-004.** `cargo deny check` passes with the `deny.toml` of B-3.
- **FR-005.** Every crate manifest carries
  `[package.metadata.spec-spine] spec = "<founding spec id>"`.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-types --locked` passes.
- **AC-2.** `make ci` exits 0 on the branch (the cargo gates are now live).
- **AC-3.** `spec-spine index` discovers exactly one package, `rahi-types`,
  bound to this spec, and `spec-spine index coverage --fail-on-untraced`
  exits 0.

## 6. Out of scope

The store (011); the manifest types (015, in `rahi-kernel`); session and
token types (022); any I/O.

## 7. Resolved decisions

- **D-1 (2026-09-05, build session).** The toolchain is pinned at
  `1.96.0` and `rust-version` is `1.96`, the current stable at build time.
  Alternative rejected: a channel name (`stable`), which B-2 forbids
  because it is not reproducible.
- **D-2 (2026-09-05, build session).** `serde` (with `derive`) is the
  crate's only runtime dependency; `serde_json` is a dev-dependency for the
  round-trip tests. `Error` implements `Display` and `std::error::Error` by
  hand. Alternative rejected: `thiserror`, which adds a proc-macro
  dependency for ten variants whose messages are one shape.
- **D-3 (2026-09-05, build session).** `apps/.gitkeep` is committed so the
  `apps/*` member glob of B-1 resolves: cargo refuses a glob whose
  directory does not exist, and `apps/` is empty until spec 034.
  Alternative rejected: omitting `apps/*` until 034, which contradicts B-1.
- **D-4 (2026-09-05, build session).** The override variables are
  `RAHI_DATA_DIR`, `RAHI_HIQLITE_API_ADDR`, `RAHI_HIQLITE_RAFT_ADDR`,
  `RAHI_RAUTHY_ADDR`, `RAHI_TRUSTED_PROXY_HOPS`, and `RAHI_OTLP_ENDPOINT`.
  Addresses are `std::net::SocketAddr`; `trusted_proxy_hops` is a `u8`;
  an empty value is absent and takes the default; the cookie scheme is
  derived and has no override. `PublicUrl` is a validated newtype over
  `String` (scheme `http` or `https`, non-empty host, no userinfo, query,
  or fragment, trailing slash stripped). Alternative rejected: the `url`
  crate, which brings `idna` and friends into every crate for one field.
- **D-5 (2026-09-05, build session).** `Revision::next` saturates at
  `u64::MAX` rather than wrapping, so a revision never compares below its
  predecessor. `Revision::ZERO` names the never-written state.
- **D-6 (2026-09-05, build session).** `Error` also exposes `kind()` (a
  stable snake_case label for logs and metrics), `message()`, and the
  three public `EXIT_*` constants that `exit_code()` returns. The variant
  list is exhaustive (no `#[non_exhaustive]`): adding a variant is a spec
  amendment and every downstream match should break. The workspace lint
  table also denies `float_arithmetic` and warns on `missing_docs`.
- **D-7 (2026-09-05, human decision).** `Cargo.lock` is not claimed by
  this spec. The build session of 010 had added it to `establishes`, which
  overrode spec-spine's built-in lockfile bypass and forced every later
  spec that adds a dependency to declare an `extends` edge on the lock
  (011 did). The lock is committed and gated with `--locked` (B-2) but is
  a derived artifact of the dependency table, owned by the coupling
  floor, not by a spec. Alternative rejected: keeping the claim and the
  per-spec edges, which is friction with no governance gain.
- **D-8 (2026-10-30, maintenance session).** `deny.toml` ignores
  RUSTSEC-2026-0387 (crypto-bigint 0.5 timing variability). B-3 denies an
  advisory with a known fix; this one's fix is crypto-bigint 0.7.6, which no
  released `age` reaches, since age 0.12 pins elliptic-curve 0.13 through
  `p256`. The vulnerable code is linked but never called: rahi-ops seals
  and opens backups with `age::x25519` keys only, never a p256 recipient.
  The ignore is removed when age moves off elliptic-curve 0.13.
  Alternative rejected: dropping `p256` by feature selection, which age
  0.12 cannot do: `p256` is an unconditional dependency of the crate.
- **D-9 (2026-12-01, maintenance session; the libsqlite3-sys ignore
  confirmed by the owner 2026-12-02).** Two advisories turned `supply-chain` red on
  `main` on 2026-11-27. RUSTSEC-2026-0620 (curve25519-dalek AVX-512
  backend, patched in 5.1.0): the 5.x copy under `rahi-ledger ->
  attest-ledger-core -> ed25519-dalek 3` moves 5.0.0 to 5.1.0 in the
  lockfile and is fixed, not ignored. The 4.1.3 copy under `rahi-ops ->
  age 0.12 -> x25519-dalek 2` has no fixed 4.x; on 4.0.0 to 4.1.3 the
  backend is compiled in only on nightly, and `rust-toolchain.toml` pins
  stable (B-2), so `deny.toml` ignores the advisory, dated. A move to a
  nightly toolchain voids the ignore and removes it in the same change;
  it is removed when age reaches curve25519-dalek >= 5.1.0.
  RUSTSEC-2026-0459 (bundled SQLite before 3.54.0 can return
  uninitialized page-cache memory when a database is opened with a
  crafted sibling `-wal`): the first fixed release is libsqlite3-sys 0.39,
  reached with rusqlite 0.41, which `hiqlite-patched` 0.15's `rusqlite ^0.40` cannot reach.
  `deny.toml` ignores it, dated, on the assumption that every SQLite file
  this process opens is on the cell's own volume and written by the cell:
  restore resets `state_machine/db` and writes the archived database
  alone, and its version read opens a copy written alone into a fresh
  temporary directory, so an archive cannot supply a `-wal` sibling.
  Removal trigger: spec 053's move to hiqlite 0.17.0, which requires
  rusqlite ^0.43 (libsqlite3-sys 0.40); cargo-deny flags the ignore as
  unused once the lock no longer carries 0.38. Alternatives rejected: a
  `hiqlite-patched` release on rusqlite 0.41, which grows the fork spec
  053 removes; and linking the system SQLite, which moves the exposure to
  the image's library version and changes the build. No requirement
  changes.
- **D-10 (2026-12-02, maintenance session; owner direction).** The pin
  moves from `1.96.0` to `1.100.1`, the newest stable release, on the
  owner's direction that the family builds with the newest stable
  toolchain; the rest of the family is on 1.100.1 and
  `rust:1.100.1-bookworm` is published. B-2 is unchanged: one exact
  version, never a channel name. `rust-version` stays `1.96`: it is the
  floor a cell built on the chassis may rely on (design note 01), and
  raising it is a separate decision. D-1's "current stable at build time"
  described the day it was written, not a rule; the rule from here is that
  the pin follows the newest stable release, by a decision entry like this
  one. The move needed one source change, landed first (spec 034 D-11),
  and one packaging change (spec 031 D-10). D-9's RUSTSEC-2026-0620 ignore
  still holds: it rests on a stable pin, and 1.100.1 is stable; the
  `deny.toml` comment that names 1.96.0 is a policy path, so it is
  corrected in its own change. Alternative rejected: staying at 1.96.0
  until a dependency forces the move, which is how upstream `hiqlite` came
  to need a cargo (1.99) this workspace could not run.

## Verification

```verify:cli
cargo test -p rahi-types --locked
cargo clippy -p rahi-types --all-targets --locked -- -D warnings
```
