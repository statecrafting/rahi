# The consumer contract, as built

**Current release candidate, 2026-12-06:** 0.8.0 under approved spec 039.
It carries spec **044** complete (the split N=3 overlay, evidenced on
v0.7.1, with both StatefulSets started in `Parallel`), spec **051**'s
anonymous bearer challenge and spec **054**'s identity provider page
policy, both built and awaiting their release-time consumer checks, on top
of 0.7.1. Section
2.0 is the current consumer guidance; the dated readings below remain
historical evidence. The release identity is the annotated `v0.8.0` tag
once created: it names the tested squash merge
on `main` (039 B-2, D-18), and
this document is updated to that commit. A version declaration is not
publication or downstream adoption: registry availability is proven only by
the tag's `consumer-registry` job, and is recorded in the release notes.

Version 0, 2026-09-11, for review; revised the same day with the runtime
binding of section 11. This note is a consumer's view of the chassis: how
to depend on it today, what it guarantees, what it does not, and which of
the gaps are proposed for change. The design truth stays the corpus;
nothing here amends a spec. The behavior changes this note asks for are
the draft specs 035 to 041, which a human approves or rejects.

Revised 2026-09-12: `02-operational-prerequisites.md` re-ran the gaps below
against `c13cc70` (whose crate sources equal `444bcf8`) and the pinned
rauthy release, answered the consumers' questions, and proposed the open
decisions. Statements it supersedes are marked in place.

Revised 2026-09-16 for the `v0.1.0` release (spec 039 B-2): section 2 now
names the tag rather than a commit. Everything below section 2 was last
checked against `444bcf8`, whose crate sources the tag carries forward
through `39f778b`; where a statement has since changed, the release's
entry in `CHANGELOG.md` is the one that governs.

Revised 2026-09-17 with a status reconciliation in section 12, taken during
the spec-spine 0.20.0 upgrade. It adds a dated reading and supersedes no
statement above: sections 2.1 and 2.2 are re-measured there, not rewritten.

Every statement carries one of three tags.

- **Verified**: checked against commit `444bcf8` (`main`) by reading the
  code or running it, and the note names where.
- **Recommendation**: this note's proposal. Not yet adopted anywhere.
- **Unresolved**: a decision a named owner has to make.

## 1. What a consumer gets, and what stays theirs

**Verified** (`crates/rahi-cli/src/cell.rs`, spec 030 B-1 and D-5). A cell
is a Rust binary whose `main` is `rahi_cli::run(MyCell)` over one
implementation of `rahi_cli::Cell`:

| Method | What it declares |
|---|---|
| `manifest() -> &'static str` | the capability ceiling, TOML (spec 015 B-1), usually `include_str!` |
| `migrations() -> &'static [Migration]` | versioned DDL in ascending order (spec 011 B-5); apply `rahi_store::coordination_migration(n)` first if the cell uses the outbox or fenced leases (spec 034 D-3) |
| `routes(AppState) -> Router` | merged at the root, classified authenticated |
| `operator_routes(AppState) -> Router` | mounted under `/operator` behind `auth.operator_role` (spec 024 B-2); empty by default |
| `exposed() -> Vec<Route>` | routes inside the root merge that are public (spec 024 B-3) |
| `static_dir() -> Option<PathBuf>` | the directory the static slot serves (spec 020 B-7) |

The composer supplies `serve` and the verbs `preflight`, `migrate`,
`backup`, `restore`, `ledger verify`, `ledger export`, `supervise`, and
`first-boot`, with four exit codes: `0` ok, `1` failure, `2` stale, `3`
infrastructure.

What the chassis supplies: identity through a co-deployed rauthy on the
cell's own origin, replicated operational state in hiqlite, capability
facades adjudicated by the kernel, the decision chain, the edge with
probes, metrics, tracing, and server-sent events, the operational verbs,
one container image, and the Kubernetes topology.

What stays the consumer's (thesis §2 and §6, spec 034 §6): tenancy,
business authorization and approvals, billing, fleet operations, external
integrations such as GitHub installations, customer-facing and operator
dashboards, any scheduler or job system, and any application SDK. **Verified**
(spec 032, `deploy/`): three replicas are three identical copies of one
cell, each a member of the app's Raft group and rauthy's; they replicate
the cell's state and serve its traffic. They do not schedule work, and
nothing in the chassis distributes jobs to workers.

## 2. Consuming today

### 2.0 The 0.16.0 release and its compatibility boundary

All nine inherited chassis versions and internal requirements are 0.16.0.
It is a minor bump under 039 B-1 because the contract changes:

- **Client names:** `rahi_idp::ClientNames`, which `serve` registers in every
  cell, answers the name Rauthy holds for a client (078; section 8's "client
  names" row).

Nothing else in the contract changes. The manifest schema, the environment, the
archive, the keys and the chain record format are those of 0.15.0, and the
Rauthy pin stays 0.38.4. Two things outside the crates do change, and a cell
that has its own copy changes it itself: the startup probe and the Service's
label in `deploy/` (032 D-7, D-8), and the handling of a stop in
`docker/entrypoint.sh` and in `deploy/n3`'s start script (031 D-11). Crates and images carry the same provenance as
0.15.0 (039 D-29, D-32) and verify the same way, with `0.16.0` and
`refs/tags/v0.16.0`. The full list, with how to go back, is in
[CHANGELOG.md](../../CHANGELOG.md#0160-release-candidate-2027-01-01).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.16.0"
rahi-edge   = "=0.16.0"
rahi-idp    = "=0.16.0"
rahi-kernel = "=0.16.0"
rahi-ledger = "=0.16.0"
rahi-ops    = "=0.16.0"
rahi-store  = "=0.16.0"
rahi-types  = "=0.16.0"

[dev-dependencies]
rahi-harness = "=0.16.0"
```

The limits that sections 2.0-0.15.0, 2.0-0.14.0, 2.0-0.13.0, 2.0-0.12.0,
2.0-0.11.0, 2.0-0.10.2 and 2.0-0.10.0 further down this document name hold
unchanged, apart from what this section names.

### 2.0-0.15.0 The 0.15.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.15.0.
It is a minor bump under 039 B-1 because the contract changes:

- **Bearer declarations:** `BearerRoutes::service_route_pattern` declares one
  method and one route with an id in its path for a client credentials token.
  `BearerRoutes::check` judges every pattern; `serve` calls it and exits `3` on
  an invalid one. A composition of its own calls it itself. A valid pattern that
  no mounted route has is never used, and nothing reports it (077).

Nothing else in the contract changes. A store that waits for its cluster says so
on standard error (076), which is not part of it. The manifest schema, the
environment, the archive, the keys and the chain record format are those of
0.14.0, and the Rauthy pin stays 0.38.4. Crates and images carry the same
provenance as 0.14.0 (039 D-29, D-32) and verify the same way, with `0.15.0` and
`refs/tags/v0.15.0`. The full list, with how to go back, is in
[CHANGELOG.md](../../CHANGELOG.md#0150-release-candidate-2026-12-31).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.15.0"
rahi-edge   = "=0.15.0"
rahi-idp    = "=0.15.0"
rahi-kernel = "=0.15.0"
rahi-ledger = "=0.15.0"
rahi-ops    = "=0.15.0"
rahi-store  = "=0.15.0"
rahi-types  = "=0.15.0"

[dev-dependencies]
rahi-harness = "=0.15.0"
```

The limits that sections 2.0-0.14.0, 2.0-0.13.0, 2.0-0.12.0, 2.0-0.11.0,
2.0-0.10.2 and 2.0-0.10.0 further down this document name hold unchanged, apart
from what this section names.

### 2.0-0.14.0 The 0.14.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.14.0.
It is a minor bump under 039 B-1 because the contract changes:

- **Backup to a bucket:** `rahi backup --to s3://` needs an `http.egress` grant
  for the host it contacts, under the service `rahi-backup`. Without it the verb
  exits `1`; before the grant is adopted it exits `2` (072).
- **Store writes:** every write through a cell's handle is a transaction, so
  `VACUUM` through it returns an error (075).
- **Schema:** a running process whose store moves past it across a migration
  that is not declared additive refuses writes with `Error::Stale`, answers
  `503`, and says `schema_ahead` on `/readyz` (075).
- **Backup key:** `keys/backup.key` is a post-quantum age identity. A classic
  key or an archive sealed only to one is refused by name (056), and
  `rahi backup rekey` replaces the key in place (063). `KeySet::backup_identity`,
  `KeySet::backup_recipient`, `parse_backup_identity` and `archive::open` in
  `rahi_ops` change type with it.
- **Tokens:** a bearer token whose `aud` is the origin or the origin plus `/` is
  admitted (052 D-20). A client credentials token of a client an administrator
  created is admitted on a service-callable route and refused `403` elsewhere;
  one of a client that registered itself is refused `401` (074).
  `BearerRoutes::service_route_exact` declares one path (025 D-14).
- **`Cell` trait:** `Cell::readiness_checks`, empty by default, reports up to 16
  named checks under `degraded` on `/readyz` without changing its status (073).
- **Environment:** `RAHI_IDP_REGISTRATION_INTERVAL` (062). Rauthy's fixed
  settings apply at every start (071).
- **Verb set and checks:** `rahi_cli::VERBS` gains `backup rekey`, and
  `rahi_ops::preflight::CHECKS` has 14 elements, with `backup_egress`.

The chain record format and the archive layout do not change, and the Rauthy
pin stays 0.38.4. Crates and images carry the same provenance as 0.13.0 (039
D-29, D-32) and verify the same way, with `0.14.0` and `refs/tags/v0.14.0`. The
full list, with what an operator must do and how to go back, is in
[CHANGELOG.md](../../CHANGELOG.md#0140-release-candidate-2026-12-30).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.14.0"
rahi-edge   = "=0.14.0"
rahi-idp    = "=0.14.0"
rahi-kernel = "=0.14.0"
rahi-ledger = "=0.14.0"
rahi-ops    = "=0.14.0"
rahi-store  = "=0.14.0"
rahi-types  = "=0.14.0"

[dev-dependencies]
rahi-harness = "=0.14.0"
```

The limits that sections 2.0-0.13.0, 2.0-0.12.0, 2.0-0.11.0, 2.0-0.10.2 and
2.0-0.10.0 further down this document name hold unchanged, apart from what this
section names.

### 2.0-0.13.0 The 0.13.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.13.0.
It is a minor bump under 039 B-1 because the contract changes:

- **Verb set:** the operator verbs `rahi idp blocks`, `rahi idp unblock` and
  `rahi idp delete-user` list blacklisted addresses with their expiry, lift one
  block, and remove a user; they run inside the container against Rauthy with a
  second, narrowly scoped operator API key `serve` provisions (058).
  `rahi_cli::VERBS` gains these three.
- **`rahi_cli::Verb` and `rahi_cli::VERBS`:** `Verb` is now `#[non_exhaustive]`
  and `VERBS` is a `&[&str]` slice, not a fixed-length array (030 D-12). A
  consumer that matches `Verb` exhaustively needs a wildcard arm, and one that
  bound `VERBS` as `[&str; N]` now binds `&[&str]`. The verb names are
  unchanged.
- **KV cache:** each self-describing cache value is stored under a reserved key
  prefix, so a build with this form and one before it never read each other's
  bytes for the same caller key, and a caller key that itself carries the
  prefix is refused (012 D-12). A downgrade across this change is not supported;
  restore from a backup taken before the upgrade.
- **`rahi_idp::IdpConfig`:** it gains the public field `trusted_proxy_hops`, so
  a consumer that builds the struct literally names it (061). The `/auth/*`
  proxy sends Rauthy the one client address the cell observed under
  `RAHI_TRUSTED_PROXY_HOPS` and drops the client's own `X-Real-IP` and
  `X-Forwarded-For`.
- **Store writes:** a transaction whose encoded size exceeds
  `rahi_store::MAX_TRANSACTION_BYTES` is refused with `Error::Validation`
  naming the size and the limit (064).
- **Profile pictures:** Rauthy's self-service profile pictures are disabled by
  default (065).

Nothing in the app store, the archive format or the chain record format
changes, and the Rauthy pin stays 0.38.4. Crates and images carry the same
provenance as 0.12.0 (039 D-29, D-32) and verify the same way, with `0.13.0`
and `refs/tags/v0.13.0`. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#0130-release-candidate-2026-12-25).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.13.0"
rahi-edge   = "=0.13.0"
rahi-idp    = "=0.13.0"
rahi-kernel = "=0.13.0"
rahi-ledger = "=0.13.0"
rahi-ops    = "=0.13.0"
rahi-store  = "=0.13.0"
rahi-types  = "=0.13.0"

[dev-dependencies]
rahi-harness = "=0.13.0"
```

The limits that sections 2.0-0.12.0, 2.0-0.11.0, 2.0-0.10.2 and 2.0-0.10.0
further down this document name hold unchanged, apart from what this section
names.

### 2.0-0.12.0 The 0.12.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.12.0.
It is a minor bump under 039 B-1 because the contract changes:

- **Rauthy's environment:** under `RAHI_IDP_REGISTRATION` `token` (the
  default) and `open`, the chassis sets
  `DYN_CLIENT_DEFAULT_TOKEN_ALG=RS256` for Rauthy, in the supervised start
  and in a standalone Rauthy's Secret (052 B-3, D-18). A client that
  registers itself and requests no algorithm is signed `RS256` and its
  token is admitted. A client that asks for `EdDSA` still gets it and is
  still refused: the resource server verifies `RS256` only.
- **`preflight`:** while registration is advertised, the `registration`
  check fails a Rauthy, answering or pinned, older than 0.38.4 (052 D-19).
  A split cell's standalone Rauthy must be on 0.38.4 or later, or the cell
  must set `RAHI_IDP_REGISTRATION=off`.
- **`Principal::issued_at` on a bearer principal** is the token's `iat`,
  not the instant the cell validated it (025 D-13). A cookie session's is
  unchanged.
- **Verb set:** `rahi idp registration-token` prints the registration
  token derived from the key set, on stdout only, read-only, and refuses
  under `open` and `off` (060). `rahi_cli::VERBS` and
  `rahi_idp::registration::RAUTHY_DYNAMIC_CLIENT_VARS` each gain one
  element.

Nothing in the app store, the archive format or the chain record format
changes, and the Rauthy pin stays 0.38.4. Crates and images carry the same
provenance as 0.11.0 (039 D-29, D-32) and verify the same way, with
`0.12.0` and `refs/tags/v0.12.0`. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#0120-release-candidate-2026-12-19).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.12.0"
rahi-edge   = "=0.12.0"
rahi-idp    = "=0.12.0"
rahi-kernel = "=0.12.0"
rahi-ledger = "=0.12.0"
rahi-ops    = "=0.12.0"
rahi-store  = "=0.12.0"
rahi-types  = "=0.12.0"

[dev-dependencies]
rahi-harness = "=0.12.0"
```

The limits that sections 2.0-0.11.0, 2.0-0.10.2 and 2.0-0.10.0 further
down this document name hold unchanged, apart from what this section
names.

### 2.0-0.11.0 The 0.11.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.11.0.
It is a minor bump under 039 B-1 because the contract grows:

- **`Cell` trait:** `Cell::landing()` (default `/`) names where a completed
  sign-in lands (057). A cell that does not override it lands on `/`.
- **`/session`:** `GET /session/login` takes an optional `return_to`, a
  same-origin path judged by `rahi_idp::login::same_origin_path`; the
  callback's `Location` is `<origin><return_to>` or `<origin><landing>`,
  and the default is now `<origin>/` rather than `<origin>` (057 D-7).
- **Manifest schema `1.1.0`:** the `net.connect` egress kind (059), a
  governed TLS socket with a pinned address and a verified name. A manifest
  that names `1.0.0` is unchanged and hashes as before.
- **Rauthy's registration endpoint:** `RAHI_IDP_REGISTRATION` now reaches
  Rauthy, so under the default `token` it serves `/auth/v1/clients_dyn`,
  gated by a token derived from the key set (052 D-6, D-8). A client
  registers whatever algorithm it asks for, but the resource server admits
  its token only if it is signed `RS256`: a client that asks for none is
  signed `EdDSA` and its token is refused. Setting Rauthy's default to
  `RS256` is 052 B-3, not in this release.
- **Native client scopes** may contain `.` and uppercase letters (038
  D-15).
- **Upstream Rauthy 0.38.4** (053 D-30) in place of 0.38.2.

A 0.10.2 volume opens on 0.11.0 unchanged. Crates and images carry the same
provenance as 0.10.2 (039 D-29, D-32) and verify the same way, with
`0.11.0` and `refs/tags/v0.11.0`. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#0110-release-candidate-2026-12-17).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.11.0"
rahi-edge   = "=0.11.0"
rahi-idp    = "=0.11.0"
rahi-kernel = "=0.11.0"
rahi-ledger = "=0.11.0"
rahi-ops    = "=0.11.0"
rahi-store  = "=0.11.0"
rahi-types  = "=0.11.0"

[dev-dependencies]
rahi-harness = "=0.11.0"
```

The limits that sections 2.0-0.10.2 and 2.0-0.10.0 further down this
document name hold unchanged, apart from what this section names.

### 2.0-0.10.2 The 0.10.2 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.10.2.
It is a patch bump under 039 B-1: the consumer contract and the code are
0.10.1's, unchanged. 0.10.2 is the first rahi release whose images carry
both provenance attestations (039 D-29, D-32): SLSA build provenance on each
multi-architecture index and a CycloneDX SBOM on each platform digest the
tag lists, attested through Sigstore. Every crate is published through
crates.io trusted publishing, with the repository, run and commit recorded
as its `trustpub_data`. A consumer pins 0.10.2 and can verify what it pins:

```sh
# a crate: crates.io names this repository as its trusted publisher
curl -s https://crates.io/api/v1/crates/rahi-cli/0.10.2 | jq .version.trustpub_data
# an image: provenance on the multi-architecture index
gh attestation verify oci://ghcr.io/statecrafting/rahi:0.10.2 \
  --repo statecrafting/rahi \
  --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
  --source-ref refs/tags/v0.10.2
# the CycloneDX SBOM on each platform digest the tag lists
docker buildx imagetools inspect ghcr.io/statecrafting/rahi:0.10.2 --raw \
  | jq -r '.manifests[] | select(.platform.os == "linux") | .digest' \
  | while read -r digest; do
      gh attestation verify "oci://ghcr.io/statecrafting/rahi@${digest}" \
        --repo statecrafting/rahi --predicate-type https://cyclonedx.org/bom \
        --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
        --source-ref refs/tags/v0.10.2
    done
```

The full list is in
[CHANGELOG.md](../../CHANGELOG.md#0102-release-candidate-2026-12-10).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.10.2"
rahi-edge   = "=0.10.2"
rahi-idp    = "=0.10.2"
rahi-kernel = "=0.10.2"
rahi-ledger = "=0.10.2"
rahi-ops    = "=0.10.2"
rahi-store  = "=0.10.2"
rahi-types  = "=0.10.2"

[dev-dependencies]
rahi-harness = "=0.10.2"
```

Everything section 2.0-0.10.0 below says about behavior and limits holds
unchanged.

### 2.0-0.10.1 The 0.10.1 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.10.1.
It is a patch bump under 039 B-1: the consumer contract and the code are
0.10.0's, unchanged; the lock file, and so the images, move serde from the
yanked 1.0.229 to 1.0.230 (#213), and a consumer's own lock file resolves
serde for the crates. 0.10.1 is the first rahi release published with
provenance (039 D-29): every crate through crates.io trusted publishing,
with the repository, run and commit recorded as its `trustpub_data`, and
every image with SLSA build provenance on its multi-architecture index,
attested through Sigstore. 0.10.1's images have no usable SBOM: it was
attested to a per-architecture digest the tag does not list (039 D-32,
D-33), and 0.10.2 is the first release whose images carry a CycloneDX SBOM
on each platform digest. A consumer pins 0.10.1 or later and can verify
what it pins:

```sh
# a crate: crates.io names this repository as its trusted publisher
curl -s https://crates.io/api/v1/crates/rahi-cli/0.10.1 | jq .version.trustpub_data
# an image: provenance on the multi-architecture index
gh attestation verify oci://ghcr.io/statecrafting/rahi:0.10.1 \
  --repo statecrafting/rahi \
  --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
  --source-ref refs/tags/v0.10.1
```

From 0.10.2, the CycloneDX SBOM on each platform digest also verifies:

```sh
gh attestation verify oci://ghcr.io/statecrafting/rahi@<platform-digest> \
  --repo statecrafting/rahi --predicate-type https://cyclonedx.org/bom \
  --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
  --source-ref refs/tags/v0.10.2
```

Versions 0.1.0 to 0.10.0 carry no provenance and cannot gain it. The full
list is in
[CHANGELOG.md](../../CHANGELOG.md#0101-release-candidate-2026-12-08).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.10.1"
rahi-edge   = "=0.10.1"
rahi-idp    = "=0.10.1"
rahi-kernel = "=0.10.1"
rahi-ledger = "=0.10.1"
rahi-ops    = "=0.10.1"
rahi-store  = "=0.10.1"
rahi-types  = "=0.10.1"

[dev-dependencies]
rahi-harness = "=0.10.1"
```

Everything section 2.0-0.10.0 below says about behavior and limits holds
unchanged.

### 2.0-0.10.0 The 0.10.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements were 0.10.0.
It is a minor bump under 039 B-1 because it adds to the contract: spec
055's passkey credential read (section 8's "passkey credentials" row). The
identity proxy records each passkey Rauthy accepts, and a cell reads a
sub's credential ids and COSE keys in process through
`state.extension::<rahi_idp::PasskeyCredentials>()`, each confirmed live
against Rauthy. A passkey registered before 0.10.0 is not returned until
the person registers it again (055 B-7). Nothing else changes for a
consumer, and a cell that calls only `rahi_cli::run` needs no code change.
A 0.9.0 volume opens on 0.10.0, which creates the chassis table
`rahi_passkey_credentials` at its first open; that crossing was exercised
once by hand (the CHANGELOG names how), not by a test. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#0100-release-candidate-2026-12-08).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.10.0"
rahi-edge   = "=0.10.0"
rahi-idp    = "=0.10.0"
rahi-kernel = "=0.10.0"
rahi-ledger = "=0.10.0"
rahi-ops    = "=0.10.0"
rahi-store  = "=0.10.0"
rahi-types  = "=0.10.0"

[dev-dependencies]
rahi-harness = "=0.10.0"
```

The limits of section 2.0-0.9.0 below hold unchanged.

### 2.0-0.9.0 The 0.9.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements were 0.9.0.
It is a minor bump under 039 B-1, and it ends the patched-dependency era
(spec 053). rahi depends on upstream `hiqlite =0.17.0` from crates.io and
runs upstream Rauthy 0.38.2 pinned by digest; `hiqlite-patched` and every
hiqlite `[patch.crates-io]` are gone, so a consumer drops both from its own
workspace, and section 2.0.1 below is history. `cargo tree -i hiqlite`
shows `0.17.0` from crates.io.

**0.9.0 starts on a fresh volume only.** A volume or archive written by any
earlier release is refused with exit `2` by every store-opening verb,
`restore` and `preflight` (053 B-10, B-11); there is no in-place crossing,
and `upgrade-cache` now answers exit `2` (053 B-12). An app store left with
hiqlite's unclean-stop marker after a `kill -9`, an out-of-memory kill or
a power loss is refused with exit `3`; the recovery is 048 B-8's
procedure, in `deploy/README.md`. Store errors gain the `storage-fatal:`
and `unavailable:` classes, every write syncs the log before it is
acknowledged, and `/readyz` and `/startupz` answer `503` while startup
replay runs. A cell that calls only `rahi_cli::run` needs no code change.
Rauthy 0.38's visible changes (an earlier refresh `nbf`, `invalid_grant`,
`email_verified` only with the `email` scope) need none either (053 D-15).
The full list is in
[CHANGELOG.md](../../CHANGELOG.md#090-release-candidate-2026-12-07).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.9.0"
rahi-edge   = "=0.9.0"
rahi-idp    = "=0.9.0"
rahi-kernel = "=0.9.0"
rahi-ledger = "=0.9.0"
rahi-ops    = "=0.9.0"
rahi-store  = "=0.9.0"
rahi-types  = "=0.9.0"

[dev-dependencies]
rahi-harness = "=0.9.0"
```

The limits of the historical sections below hold except where they name
the patched hiqlite, `upgrade-cache`, or a crossing from an earlier
volume.

### 2.0-0.8.0 The 0.8.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements were 0.8.0.
It is a minor bump under 039 B-1. Two HTTP answers change. An unsafe
request on a declared bearer route with no session cookie is no longer
refused `403 {"error":"csrf"}`: it reaches authentication and, without a
token, is answered `401` with the RFC 9728 challenge (spec 051), which is
how an MCP client bootstraps. A Rauthy page under `/auth/*` keeps its own
`Content-Security-Policy`, with the edge's `frame-ancestors 'none'` added
as a further policy (spec 054); every other answer keeps the fixed floor.
New public items: `rahi_idp::bearer::csrf_exempt`,
`rahi_edge::EdgeBuilder::mount_identity_provider`,
`rahi_edge::middleware::security_headers::PROVIDER_FRAME_POLICY`,
`rahi_cli::serve::csrf_exemption` and
`rahi_cli::serve::with_identity_layers`. A cell that calls only
`rahi_cli::run` needs no code change. On Kubernetes, both overlays close
`/metrics` and `/binding` with a second Ingress instead of a
`server-snippet` (403 where it was 404, 040 D-8), and the split overlay
starts both StatefulSets in `Parallel` with only node 1 provisioning the
backup admin (044 D-14). The toolchain pin is Rust 1.100.1;
`rust-version` stays 1.96. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#080-release-candidate-2026-12-06).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.8.0"
rahi-edge   = "=0.8.0"
rahi-idp    = "=0.8.0"
rahi-kernel = "=0.8.0"
rahi-ledger = "=0.8.0"
rahi-ops    = "=0.8.0"
rahi-store  = "=0.8.0"
rahi-types  = "=0.8.0"

[dev-dependencies]
rahi-harness = "=0.8.0"
```

The hiqlite pin and the limits of sections 2.0-0.7.1, 2.0-0.6.0 and
2.0-0.5.0 below were unchanged.

### 2.0-0.7.1 The 0.7.1 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.7.1.
0.7.1 is a patch on 0.7.0 and changes no part of the consumer contract: a
remote cell now provisions spec 037's backup admin, so `rahi backup` takes
Rauthy's half on a split cell (044 D-13). 0.7.0 is a minor bump under
039 B-1: `rahi_kernel::KernelOptions` gains the
public `binding` field (a struct literal must name it, `None` keeps the
previous decisions), `rahi_ledger` gains the `epoch` module and
`Ledger::current_epoch`, `rahi_idp` gains `back_channel`, and `rahi_edge`
gains `router::switching` and the `/startupz` probe. The archive manifest
gains an optional `epoch`; the format number is unchanged. A cell that
calls only `rahi_cli::run` needs no code change; its replicas name their
deployment epoch on `/binding` and in every decision once `migrate
--adopt-manifest` has appended one (section 11). `RAHI_RAUTHY_MODE=remote`
selects spec 044's remote identity; without it every Rauthy client is the
N=1 loopback client, unchanged. N=3 is not qualified by this release (044
AC-3, AC-4). The full list is in
[CHANGELOG.md](../../CHANGELOG.md#071-release-candidate-2026-10-16).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.7.1"
rahi-edge   = "=0.7.1"
rahi-idp    = "=0.7.1"
rahi-kernel = "=0.7.1"
rahi-ledger = "=0.7.1"
rahi-ops    = "=0.7.1"
rahi-store  = "=0.7.1"
rahi-types  = "=0.7.1"

[dev-dependencies]
rahi-harness = "=0.7.1"
```

The hiqlite pin and the limits of sections 2.0-0.6.0 and 2.0-0.5.0 below
are unchanged.

### 2.0-0.6.0 The 0.6.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.6.0.
It is a minor bump under 039 B-1. The `Cell` trait gains three methods,
each with a default that keeps a cell's previous behavior:
`services(state, shutdown)` (spec 047), `preflight_checks()` (spec 049)
and `app_revision()` (spec 040). `rahi_cli::serve::Composed` gains a public
`state` field, and `rahi_ops::stop::Reason` gains four service variants. A
cell that calls only `rahi_cli::run` needs no code change. A worker the
application used to detach from route construction now belongs in
`Cell::services`: there `serve` cancels it on every stop and joins it
before the store shuts down. The full list is in
[CHANGELOG.md](../../CHANGELOG.md#060-release-candidate-2026-10-08).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.6.0"
rahi-edge   = "=0.6.0"
rahi-idp    = "=0.6.0"
rahi-kernel = "=0.6.0"
rahi-ledger = "=0.6.0"
rahi-ops    = "=0.6.0"
rahi-store  = "=0.6.0"
rahi-types  = "=0.6.0"

[dev-dependencies]
rahi-harness = "=0.6.0"
```

The hiqlite pin and the limits of section 2.0-0.5.0 below were unchanged.

### 2.0-0.5.0 The 0.5.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.5.0.
It is a minor bump under 039 B-1: `rahi-ops`'s fencing functions changed
(`create_fences` replaces `create_legacy_fence` and
`create_supervisor_fence`; `build_supervisor_fence` returns a `FenceTemp`),
and `serve` and the verbs arm SIGTERM and SIGINT and stop the node in order
(spec 048). A cell that calls only `rahi_cli::run` needs no code change. A
program that opens the node itself should use `rahi_store::Store::run` in
place of `Store::open` ... `shutdown`. The full list and declared limits are
[CHANGELOG.md](../../CHANGELOG.md#050-release-candidate-2026-10-06).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.5.0"
rahi-edge   = "=0.5.0"
rahi-idp    = "=0.5.0"
rahi-kernel = "=0.5.0"
rahi-ledger = "=0.5.0"
rahi-ops    = "=0.5.0"
rahi-store  = "=0.5.0"
rahi-types  = "=0.5.0"

[dev-dependencies]
rahi-harness = "=0.5.0"
```

The hiqlite pin and the guidance of section 2.0-0.4.0 below are unchanged;
its limits stand except that 048 removes every unclean-marker exit but a
SIGKILL or a shutdown timeout before the app store's shutdown returns, and
a v0.1.0 volume has no supported crossing (043 D-32).

### 2.0-0.4.0 The 0.4.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.4.0.
It is a minor bump under 039 B-1. Spec 043 moves the app store from
`<data>/hiqlite` to `<data>/app-store`, adds the guarded `upgrade-cache`
transition, durable revocations and their permanent floor, bounded stop
records, restore fencing, and recovery-aware readiness. The full list and
declared limits are [CHANGELOG.md](../../CHANGELOG.md#040-release-candidate-2026-09-26).

Once `consumer-registry` passes for the tag, the registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.4.0"
rahi-edge   = "=0.4.0"
rahi-idp    = "=0.4.0"
rahi-kernel = "=0.4.0"
rahi-ledger = "=0.4.0"
rahi-ops    = "=0.4.0"
rahi-store  = "=0.4.0"
rahi-types  = "=0.4.0"

[dev-dependencies]
rahi-harness = "=0.4.0"
```

Use the same release for every chassis dependency. The registry-only stanza
resolves `hiqlite-patched =0.15.0-patched.3`; do not add a patch section and
do not adopt patched.4 in this release. After restart, an expired lease is
reconsidered only when a fresh request arrives after TTL+1. The transition's
backward-clock gap, stale-restore refresh-credential revival, unclean-marker
refusal after an early kill or shutdown timeout, and the three unexecuted
live legs are the limits recorded in the changelog.

SQL sent through `rahi_store` must use numbered `?NNN` placeholders in any
statement that reuses or reorders parameters: SQLite numbers `$n` by first
appearance while hiqlite binds by position, so a reordered `$n` binds the
wrong values silently (045 D-23).

### 2.0a The 0.2.0 release and its compatibility boundary (historical)

All nine inherited chassis versions and internal requirements are 0.2.0.
Spec 039 B-1 permits a consumer-contract change only at a minor bump before
1.0. This release carries the key-set, backup authentication, restore, and
export API changes of 037; it is not a compatible patch to 0.1.0. The
complete release proposal is [CHANGELOG.md](../../CHANGELOG.md#020-release-candidate-not-published).

After all nine crates are published and `consumer-registry` passes for the
new tag, the intended registry stanza is:

```toml
[dependencies]
rahi-cli    = "=0.2.0"
rahi-edge   = "=0.2.0"
rahi-idp    = "=0.2.0"
rahi-kernel = "=0.2.0"
rahi-ledger = "=0.2.0"
rahi-ops    = "=0.2.0"
rahi-store  = "=0.2.0"
rahi-types  = "=0.2.0"

[dev-dependencies]
rahi-harness = "=0.2.0"
```

This is a prospective stanza, not a claim that crates.io resolves it now.
Use the same release for every chassis dependency. Before publication, a
consumer can pin the actual preparation commit over git or test locally
staged `.crate` artifacts. Neither route passes published-only acceptance.
Third-party dependencies stay registry-sourced in every **published** crate,
and every published crate still declares `hiqlite = "0.14"`, which resolves
to 0.14.0. rahi's own workspace now carries a temporary `[patch.crates-io]`
for the hiqlite lock-handler fix, which publication does not carry and a
consumer does not inherit: see 2.0.1. Consumer lockfiles resolve
independently and need their own checks.

The upgrade boundary is explicit:

- New first boots and exported key sets include `backup_passkey.json`, bound
  to the intended public origin. `first-boot --export` requires
  `RAHI_PUBLIC_URL`; Rust callers pass an `EnvReader` to `first_boot::export`.
  A container export uses `--entrypoint /usr/local/bin/rahi` to reach that
  verb. The backup account is passkey-only and satisfies rauthy's MFA.
- Old key sets are not silently upgraded. They can start with a supervisor
  warning, but `backup` refuses without a usable backup passkey. Re-running
  first boot on existing keys does not add it. There is no automatic key-set
  migration, cross-origin re-enrollment, or safe replacement-key procedure
  in this release. An old archive does not gain a missing credential.
- N=1 recovery is proven at the same origin and ports with matching keys
  and rauthy registration. Restoring at another origin is not covered.
  The restore marker records application of the exact snapshot after child
  health; missing pending files fail closed. Old markers without the applied
  field are pending, not proof that their contents are usable.
- Each store's backup has its own bounded freshness guarantee, with a
  120-second default deadline. A rapid second backup may wait about a minute.
  The two snapshots do not establish one cross-store evidence head. The
  archive envelope and chain format are unchanged, but the key payload and
  restore behavior have changed. No rollback or old-binary compatibility
  across these changes has been established.
- The `Cell` trait, schema version `1.0.0`, exit codes, and production bearer
  audience validation are unchanged. Corrected 2026-09-20: manifest
  evolution is **spec 036, complete and carried by this release**, and its
  `Cell`-surface and archive-format changes are in this document's 036
  notes and in the CHANGELOG; lifetime ledger identity is **spec 042,
  complete and carried**. Native-client changes are spec 038, approved and
  `implementation: pending`, not in this release. Runtime identity and
  deployment epochs remain drafts 040 and 041, with no approval implied.

Two independent limitations constrain adoption. Published hiqlite 0.14.0
has the stale lease release defect after TTL takeover; full-node restart
followed by a second lease is unverified. Ledger ID/content classification
looked only at resident records, so retry after sealing could append a
duplicate ID even when chain verification passed (013 D-5, 014 sealing).
Neither limitation was fixed by 037 or by 0.2.0 as that release was prepared,
and section 5.1's journal recommendation does not establish either guarantee.

The second of those limitations is now **implemented in the repository and
published in no release.** Spec 042 is `implementation: complete` on `main`:
every decision carries a resident identity row that survives sealing, the
identity table's primary key arbitrates a duplicate id inside the append
transaction, lookup answers presence, proven absence, unproven history and
proven ambiguity as four different answers, and `rahi ledger reindex` rebuilds
the accounting of a chain sealed before it. **Every published version still
behaves as the limitation describes: 0.1.0 does, and so does any artifact
built from a commit before 042 landed.** A consumer must keep treating
lifetime ID uniqueness across sealed history as absent until it is consuming
a release that carries 042, and the version numbers and lock stanzas in this
section are unchanged by that landing: implementation is not publication, and
publication is not consumer integration.

The owner's decisions were taken on 2026-09-18 and are recorded in the spec as
D-1 to D-7, with the build session's own choices as D-9 to D-12; the approval
flip was taken in the governed change that recorded them. The build followed
the order D-5 sets (036, then 042, then 038); 038 is unimplemented and this
landing implies nothing about it.

Five properties of the implemented design matter to a consumer, and every one
of them is a property of a binary that carries 042, never of one that does
not:

- Adopting it is a **stop-the-world upgrade**, not a rolling one,
  because a chain sealed before it carries none of the state it needs. The
  cutover is operationally guaranteed and not enforced: no store version
  check fences it in either direction, and implementing spec 036 does not
  change that, because 036's check runs in the new binary and so stops
  neither an older binary nor a replica already running.
- A cell whose sealed history has not been reindexed **refuses to
  start** (`Error::Stale`, exit 2, naming `rahi ledger reindex <archive>`),
  and the owner has declined an override: there is no
  `--allow-uncovered` and no other flag or environment variable that starts
  normal service on incomplete historical coverage. Diagnosis, export and
  repair stay available on such a chain. A chain whose archive has
  permanently lost a segment body cannot be proven covered and therefore
  cannot serve; recovering from that state is reserved as a separate decision
  and is explicitly not solved by starting the cell anyway.
- The guarantee is exactly-once **append**, never exactly-once **delivery**.
  A consumer's own side effects still need the consumer's own idempotency
  record and cannot be driven from the chassis's return value.
- It adds one **permanent resident row per decision**, estimated at
  about 400 bytes per decision on every replica and carried in every
  snapshot, backup, restore and cluster join. B-9's table stays labelled an
  estimate: what the spec's acceptance binds is a ceiling of 800 bytes per
  decision, twice the estimate, and the implementation's own measurement over
  AC-9's 100,000-decision fixture is reported in the spec's acceptance run
  rather than substituted for B-9's table here. A consumer sizing
  conservatively should size against 800 rather than 400. No supported lifetime-decision
  ceiling is declared: 10^5 to 10^7 is the range the arithmetic was aimed at,
  not a capacity the chassis has verified, and nothing states what a cell
  does at or past any figure. A consumer sizing a cell must count **every**
  append to the chain, kernel denials included, not only its own governed
  acts; a denial stream is driven by traffic the operator does not control.
- A chain that already contains duplicate IDs is **served with per-ID
  containment**: lookup of an affected ID answers ambiguous with every copy,
  appends under it are refused, the evidence is preserved and reported, and
  the rest of the chain works. Indexing a duplicate records evidence and does
  not repair, resolve or deduplicate it; no copy is selected as the winner
  and no history is rewritten. A consumer must not read a covered chain as a
  clean one.

Publication still requires the annotated tag on tested main, all nine
crates, the tag and registry consumer jobs, both architecture images,
anonymous pulls, and the published-image walkthrough. The earlier merged
037 checks cited in the changelog are inherited evidence, not new-release
acceptance. The existing Kubernetes target remains 0.1.0; neither this PR
nor artifact publication changes that target or proves a consumer rollout.

### 2.0.1 The hiqlite lock-handler patch, and what a consumer must configure (historical)

**Superseded by spec 053 in 0.9.0.** rahi depends on upstream hiqlite
0.17.0 from crates.io; no patched crate and no `[patch.crates-io]` remain,
and a consumer removes any it carried (section 2.0). The rest of this
section is the 0.4.0 to 0.8.0 reading.

**Superseded on `main` by spec 043 (the next release after 0.3.0).** The
workspace no longer carries a `[patch.crates-io]`: it depends on the
published `hiqlite-patched`, `hiqlite-wal-patched` and
`hiqlite-derive-patched` at exactly `=0.15.0-patched.3` from crates.io,
aliased as `hiqlite` (043 B-1, D-15), which carry the lock-handler fix and
hiqlite's durability, startup and recovery repairs. A consumer of that
release resolves them through the registry stanza alone and must **drop**
its copy of the patch below; `cargo tree -i hiqlite-patched` shows
`0.15.0-patched.3` from crates.io, and no `hiqlite 0.14.0` appears. The
app store moves from `<data>/hiqlite` to `<data>/app-store` and a volume
from 0.2.0 or 0.3.x crosses once with `rahi upgrade-cache --backup
<archive>` (`deploy/README.md`, "Upgrading from 0.3.x or earlier"); a
v0.1.0 volume is unsupported for the crossing (043 D-32).
`Config::hiqlite_dir()` answers the new path; `<data>/hiqlite` is a
permanent fence. The rest of this section is the 0.3.0 reading.

Releasing a stale lease after another holder has taken it over on TTL can
panic hiqlite 0.14.0's lock handler and take unrelated locks down with it.
Upstream fixed it in PR #352, merged 2026-08-11. **No published hiqlite
contains that fix**: the newest release is 0.14.0 of 2026-07-06, which
predates the merge (verified 2026-09-17). The upstream release request is
[sebadob/hiqlite#366](https://github.com/sebadob/hiqlite/issues/366).

rahi's workspace root therefore carries a temporary, scoped
`[patch.crates-io]` pinned to that PR's merge commit, recorded as spec 011
D-12, a deliberate exception to 011 B-6 and D-10:

```toml
[patch.crates-io]
hiqlite = { git = "https://github.com/sebadob/hiqlite", rev = "8f3b9bde9454d563d604f49c527e1527e193c4ab" }
hiqlite-wal = { git = "https://github.com/sebadob/hiqlite", rev = "8f3b9bde9454d563d604f49c527e1527e193c4ab" }
```

**A consumer does not inherit this.** `[patch]` is workspace-root metadata.
It binds the workspace that declares it and is carried neither by
`cargo publish` nor by a dependency edge, so:

| How you consume rahi | Which hiqlite you get |
|---|---|
| crates.io stanza (`rahi-store = "=0.2.0"`) | **0.14.0, without the fix** |
| git stanza pinned to a rahi tag or sha | **0.14.0, without the fix**, unless you add the patch yourself |
| building inside this repository | the patched commit |

The second row is the one that surprises people: depending on rahi over git
gives you rahi's source, not rahi's dependency resolution. Cargo honors
`[patch]` only from the root of the workspace being built, and yours is the
root.

**What aicortex, hqgit, or any other consumer must do** to get the fix
before upstream publishes: copy the two lines above into **your own
workspace root** `Cargo.toml`, then confirm resolution rather than assuming
it. `cargo tree -i hiqlite` must show the `git+…#8f3b9bde` source, and
`Cargo.lock` must carry `source = "git+https://github.com/sebadob/hiqlite?rev=8f3b9bde…"`
with no `checksum` line for it. A consumer that skips this runs the
unfixed lock handler no matter which rahi it pins.

Two consequences worth stating plainly, because they are easy to get
backwards:

- Tests passing in rahi's patched workspace are evidence about **rahi's
  workspace**. They say nothing about what a registry consumer runs, and
  must never be cited as proof that a published crate contains the fix.
- The exception ends when upstream publishes a release containing #352. At
  that point the patch is removed, the dependency moves to the published
  version, and the lease regression is re-run against it. Consumers should
  drop their copy of the patch at the same time.

### 2.1 What was published at 0.1.0 (historical)

**Verified** on 2026-09-16 (`git ls-remote`, `gh run view`, crates.io API),
revising the 2026-09-11 reading that found nothing published:

| Artifact | State |
|---|---|
| source | public at `github.com/statecrafting/rahi`, Apache-2.0, clonable without credentials |
| crates on crates.io | the nine chassis crates at `0.1.0`, published by the `v0.1.0` tag and proven by `consumer-registry` (spec 039 AC-4) |
| git tags, GitHub releases | `v0.1.0`, annotated and signed |
| container image | `ghcr.io/statecrafting/rahi:0.1.0` and `ghcr.io/statecrafting/rahi-runtime:0.1.0` exist, both architectures, but the GHCR packages are **private**: an anonymous manifest fetch answers `403`, so AC-2 is not met until the owner makes them public (spec 039 D-12) |
| deploy manifests | name `ghcr.io/statecrafting/rahi` and a version, never `latest` (spec 039 B-3) |
| rauthy | the image pins `ghcr.io/sebadob/rauthy:0.36.2` by digest; a Cargo consumer gets no rauthy from rahi |

The workspace version is no longer only a declaration: `0.1.0` is a tag, a
set of crates on crates.io, and a pair of images that name one release.
Pin the version. The images are the one part still gated on an owner step,
so a consumer building a cell from the crates is unblocked and a consumer
pulling the runtime image is not.

### 2.2 The 0.1.0 dependency stanza (historical proof)

**Verified** on 2026-09-16 by `consumer-registry` in the `v0.1.0` run: a
consumer cell outside this workspace, with its own manifest and one
migration, resolved this stanza from crates.io, then ran `first-boot`,
`migrate`, and `serve`, answered `/readyz`, performed one governed write,
was denied one ungranted operation with a decision id, and passed
`ledger verify` with the denial as the chain's last record (`2 resident
record(s)`). The tag runs that proof twice through the same
`.github/consumer-cell/prove.sh`: `consumer` against the git stanza and
`consumer-registry` against the registry stanza (spec 039 AC-4, D-11).

```toml
[dependencies]
rahi-cli    = "=0.1.0"
rahi-edge   = "=0.1.0"
rahi-idp    = "=0.1.0"
rahi-kernel = "=0.1.0"
rahi-store  = "=0.1.0"
rahi-types  = "=0.1.0"
axum = "0.8"

[dev-dependencies]
rahi-harness = "=0.1.0"
```

The `=` is deliberate. The nine crates move as one version (spec 039 B-1),
and pre-1.0 a minor bump may change the consumer contract, so a caret range
would let `cargo update` cross a contract change on its own.

To track an unreleased change, the same stanza over git still works, and is
what the `consumer` job proves on every tag:

```toml
rahi-cli = { git = "https://github.com/statecrafting/rahi", tag = "v0.1.0" }
```

`rahi-cli` is the crate that exports `Cell` and `run`; a consumer that
lists the other chassis crates and not this one cannot compose a cell.
`rahi-idp` is needed only for `Authenticated`, `RequireScope`, and the
bearer layers.

Historical constraints **verified on 2026-09-11**, before publication;
the no-tag and packaging blockers below were superseded by 039:

- rustc 1.96 or newer and edition 2024 (`rust-version = "1.96"`; 1.95
  refuses).
- Only a full sha can be pinned, since no tag exists.
- The consumer's `Cargo.lock` re-resolves: at this rev it differs from
  rahi's lock on 20 packages (for example `reqwest 0.13.4` becomes
  `0.13.5`). rahi's `--locked` determinism does not carry over.
- The registry route is blocked twice: nothing is published, and
  `cargo package` fails on `rahi-ops` because
  `crates/rahi-ops/src/rauthy_env.rs:19` includes
  `docker/rauthy.env.template` from outside the crate. `rahi-cli` depends
  on `rahi-ops`, so the crate carrying `Cell` cannot be published until the
  template moves. Git checkouts contain the whole repository, which is why
  the git route works.

**Recommendation** (draft spec 039): tag releases, move the template into
`rahi-ops`, publish the images a tag builds, and decide whether crates go
to crates.io.

### 2.3 The smallest cell

**Verified**: this exact code compiles out of tree against the stanza of
2.2 with no warning, boots, and refuses an unauthenticated `POST
/api/items`. The CSRF layer answers first (`403`, `"error":"csrf"`), since
every unsafe method outside `/auth/*` needs a matching `csrf` cookie and
`X-CSRF-Token` header. The governed write and the ledgered denial of 2.2
ran in a variant with public routes, because no rauthy was booted.

```rust
use std::sync::LazyLock;
use axum::{Router, extract::State, routing::post};
use rahi_cli::Cell;
use rahi_edge::AppState;
use rahi_idp::Authenticated;
use rahi_kernel::{CapabilityKind, Governed};
use rahi_store::{Migration, StoreHandle, Value};

struct MyCell;

static MIGRATIONS: LazyLock<Vec<Migration>> = LazyLock::new(|| vec![
    Migration::new(1, "items", "CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY, sub TEXT NOT NULL, body TEXT NOT NULL)"),
]);

impl Cell for MyCell {
    fn manifest() -> &'static str { include_str!("../manifest.toml") }
    fn migrations() -> &'static [Migration] { &MIGRATIONS }
    fn routes(state: AppState) -> Router {
        let write = Governed::new(state.kernel(), "items", CapabilityKind::DbWrite, "items", state.store().clone())
            .unwrap_or_else(|e| panic!("{e}"));
        Router::new().route("/api/items", post(create)).with_state(write)
    }
}

async fn create(State(write): State<Governed<StoreHandle>>, Authenticated(p): Authenticated) -> String {
    match write.execute(&p.sub, "INSERT INTO items (sub, body) VALUES ($1, $2)",
                        vec![Value::from(p.sub.as_str()), Value::from("hello")]).await {
        Ok(r) => format!("{}", r.rows_affected),
        Err(e) => e.to_string(),
    }
}

fn main() { rahi_cli::run(MyCell); }
```

```toml
# manifest.toml
schema_version = "1.0.0"

[app]
name = "my-cell"
org = "example"

[resources]
tables = ["items"]

[[capabilities]]
id = "items-write"
kind = "db.write"
resource = "items"

[services.items]
capabilities = ["items-write"]

[ledger]
schema_version = "1.0.0"
max_record_bytes = 65536

[observability]
metrics_path = "/metrics"
otel = false

[auth]
operator_role = "my_operator"

[contract]
version = "1.0.0"
```

The run, at N=1:

```sh
export RAHI_PUBLIC_URL=https://cell.example.com RAHI_DATA_DIR=/data
my-cell first-boot    # mints the key set and renders rauthy's environment, once
my-cell migrate       # a deploy step; serve refuses a store behind the migrations
my-cell supervise     # rauthy (RAHI_RAUTHY_BIN) and serve as one unit
```

`RAHI_RAUTHY_MODE=none my-cell serve` serves without identity, which is
what a test without rauthy uses. `apps/hello-cell` is the complete example:
an outbox row and a revision stamp in the same `txn`, an operator surface,
a page, and the end-to-end test.

### 2.4 The build check is opt-in

**Verified** (`crates/rahi-kernel/src/verify.rs`, spec 034 D-6). The
ceiling is held at build only by a cell that calls `rahi_kernel::verify!`
from a test, as `apps/hello-cell/tests/verify.rs` does; nothing in the
composer or in `cargo build` calls it. It reads source text: literal
`Governed::new` triples and `#[governed(...)]` comment markers within five
lines of an opaque call. **Recommendation**: every consumer adds the same
test and runs it in CI.

### 2.5 Packaging an out-of-tree cell

**Current:** spec 039 supplies `rahi-runtime` with the pinned rauthy,
entrypoint, non-root user, and static directory. A consumer adds its binary
at `/usr/local/bin/rahi` and assets at `/usr/local/share/rahi/static`.
`RAHI_STATIC_DIR` selects that directory. Use 0.2.0 only after publication
and verification of its image digest and anonymous availability. The
following is the pre-039 observation, preserved as historical evidence.

**Verified** (`docker/Dockerfile`). The image recipe builds a package of
*this* workspace (`COPY . .`, `cargo build -p $RAHI_PACKAGE`), so a cell
in another repository writes its own Dockerfile today. It needs three
things, all in rahi's: rauthy's binary from the pinned image by digest at
`/usr/local/bin/rauthy` (`RAHI_RAUTHY_BIN`), the cell binary, and the
entrypoint's three lines (`first-boot`, `migrate`, `exec supervise`).

**Verified** (`docker/Dockerfile`, `apps/hello-cell/src/cell.rs:47`, and
by running the image). A `static_dir()` under `env!("CARGO_MANIFEST_DIR")`
names the build machine's source tree, and the runtime stage copies only
the two binaries. The hello-cell image, built from this Dockerfile with
`RAHI_PACKAGE=hello-cell`, came up with the pinned rauthy 0.36.2 and
answered `/readyz` in 14 seconds; discovery through the proxy named the
issuer with its trailing slash; and `/`, `/index.html`, and `/app.js`
answered `404`, because `/src/apps/hello-cell/web` does not exist in the
image. Spec 034's compose procedure (AC-2), which says "see the page", was
recorded and never run (034 D-1); it fails at that step.
**Recommendation**: until spec 039 settles it, copy the assets into the
image and return that runtime path from `static_dir()`.

## 3. What is proven, and against which identity provider

**Updated 2026-09-17 (spec 037); the pin moved to upstream Rauthy 0.38.2
in 0.9.0 (spec 053, AC-4 observed on #201 and #202) and to 0.38.4 in 0.11.0
(053 D-30, observed on #258).** The ordinary cargo
gate runs without rauthy. The separate `live.yml` workflow extracts the
binary from the rauthy 0.38.4 image pinned by digest in
`docker/Dockerfile`, provisions the
live fixture, and runs the whole workspace with `RAHI_REQUIRE_RAUTHY=1`:
a missing live fixture fails instead of skipping. Spec 037's Status records
the passing run and revision. This workflow remains advisory by the
owner's decision. `docker/smoke.sh` separately covers readiness, discovery
through the proxy, and clean SIGTERM inside the built image.

| Property | Proven in CI (no rauthy) | Proven against a real rauthy |
|---|---|---|
| browser login through the cell's origin | stub OIDC (`crates/rahi-idp/tests/session.rs`) | `apps/hello-cell/tests/e2e.rs`, `crates/rahi-harness/tests/boot.rs`, when `RAHI_TEST_RAUTHY` is set |
| bearer resource server | stub key set (`crates/rahi-idp/tests/bearer.rs`) | `bearer.rs` live test: administered audience, scoped admission, insufficient-scope refusal, and real-token wrong/missing-audience controls |
| governed write with its outbox row | the pieces separately (`rahi-store/tests/outbox.rs`, `rahi-kernel/tests/adjudicate.rs`) | whole, as an authenticated user, in the e2e only |
| a ledgered denial | `rahi-kernel/tests/adjudicate.rs`, `rahi-edge/tests/stream.rs` | the e2e (`db.migrate` refused, the denial is the chain's last record) |
| streaming | `rahi-edge/tests/stream.rs`, ten tests | not exercised with identity |
| migration | `rahi-cli/tests/cli.rs`, `rahi-store/tests/migrate.rs` | the e2e |
| backup | stub rauthy backup routes in the verb tests (`rahi-ops/tests/backup.rs`, `rahi-cli/tests/cli.rs`) | against a real rauthy since 2026-09-17: `apps/hello-cell/tests/e2e.rs` and `rahi-ops/tests/rauthy_backup_admin.rs` (spec 037 B-1, B-6) |
| restore | archive validation and actual supervised restore handoff (`rahi-ops/tests/{restore,rauthy_restore}.rs`, `rahi-cli/tests/cli.rs`) | the e2e restores identity, logs in with the original password and `sub`, reads the original note, and verifies the original ledger head |
| restart with the chain verified | `rahi-ledger/tests/verify.rs`, `rahi-store/tests/cache.rs` (in process) | the e2e's reboot on the restored volume |

**Historical evidence through 2026-09-12** (spec 034 §8, and the
maintainer's local rauthy checkout):
the "driven green against a native rauthy 0.36.0" run used a debug build
of an unreleased rauthy branch (`feat/rfc9068-at-jwt`), not a release;
rahi does not depend on that branch's `at+jwt` header. The same run
passed again at `444bcf8` on 2026-09-11 (76 seconds, with the exported
chain verified by the independent `attest-ledger` CLI). The pinned
release, 0.36.2, has met the chassis in `docker/smoke.sh` and in the image
run of 2.5, never in a login. *Superseded 2026-09-12:* by hand, in a Linux
container, the pinned 0.36.2 binary drove hello-cell's end-to-end test and
the harness's login test green, and a restore with identity was
demonstrated, then still not in CI (note 02 sections 1 and 4). Spec 037
supersedes that CI limitation and removes the empty rauthy-gated discovery
test; the image smoke test carries that discovery proof (037 B-4).

**Implemented by spec 037:** the live CI job, bearer proof, restart
without restore, and recovery with identity. Streaming with real identity
remains outside this proof; its coverage above is unchanged.

## 4. What the kernel enforces, and what it does not

**Verified**:

- Every call through a `Governed` facade is adjudicated against the
  manifest's grants before it runs (spec 015 B-4, B-5). An ungranted
  `(service, kind, resource)` is refused with `Error::Denied` carrying a
  decision id, which the edge renders as `403` with the id in the body.
- `AppState::store()` returns the raw `StoreHandle` to every route
  (`crates/rahi-edge/src/state.rs:82`); a cell needs it to build its
  facades. A write through the raw handle is neither adjudicated nor seen
  by `verify!`. Deny by default holds for governed call sites, not for the
  process.
- The verifier is text over `src/`, not whole-program effect analysis, and
  it is opt-in (2.4). The kernel is not a sandbox: a cell's code runs with
  the process's privileges.
- HTTP authorization is the edge's: routes are authenticated by default,
  public only when named, operator routes behind one role, bearer routes
  behind scopes (specs 024, 025).

**Unresolved** (owner: the rahi maintainer): whether to close the raw
handle, by giving routes a facade factory instead of `StoreHandle` and
teaching `verify!` to flag raw use. It is a breaking change to `AppState`
and to every cell, so it waits for a release line (spec 039).

## 5. What the chain records, and when a record can be lost

**Current qualification:** the shutdown and replica-ID findings below
predate 035 and were corrected in 0.1.0: shutdown drains within a bound,
loss counters distinguish causes, and IDs include the replica node.
This does not provide lifetime ID uniqueness across sealed history.
The independent archived-retry limitation in section 2.0 is closed in the
repository by spec 042 and remains present in every released version,
0.1.0 included: a consumer gains it only from a release built after 042
landed.
The following dated findings preserve the evidence that motivated 035.

**Verified** (`crates/rahi-kernel/src/lib.rs`, `adjudicate.rs`,
`crates/rahi-edge/src/obs/mod.rs`, spec 015 B-6, D-5, D-7):

| Event | Recorded? |
|---|---|
| an ordinary allow | never (015 D-5: the chain is not the request log) |
| a deny or a degrade | queued, then appended by one background task |
| genesis | once, at the first open of an empty chain |
| anything a cell does outside a facade | never |

A deny or degrade is answered before its record is durable. The record
is lost in four ways:

1. **The queue is full.** 1024 records by default; `try_send` fails and
   the record is dropped. Counted.
2. **The append fails** after its three CAS attempts, or on a store error.
   Counted.
3. **The process stops.** `serve` never calls `Kernel::flush` on shutdown,
   so whatever is still queued when the runtime ends is gone. **Not
   counted and not logged.** Reproduced: fifty concurrent denials, every
   one answered `403` with a decision id, then SIGTERM; in two runs 40 and
   33 of the 50 reached the chain, and nothing in the log or the metrics
   said so.
4. **Two replicas mint the same id.** A decision id is
   `kernel:<last 16 hex of the chain head at boot>:<counter>` (spec 015
   D-8), with no replica in it. Replicas that boot on the same head, which
   spec 032's `podManagementPolicy: Parallel` makes the usual case, share
   the id sequence; the second append of an id is refused
   `Error::Conflict` (`crates/rahi-ledger/src/append.rs`, `classify`), so
   that denial is lost, and two callers hold one id for two denials.
   Counted, as a ledger failure. **Verified** in process: two kernels
   booted over one store and one chain, as two replicas reading the head
   through the leader are, each denied one request; both answered
   `kernel:0910ee4a5d5baaf1:000000000000`, one record landed, and the
   observer reported one `conflict`. Not reproduced on a live three-node
   cluster. *Superseded 2026-09-12:* reproduced with three independent
   processes forming one three-node cluster on loopback (not Kubernetes):
   30 denials answered, 10 distinct ids, 10 records, 20 lost; and the
   shutdown loss re-measured at 142 to 196 of 200 (note 02 sections 2, 3).

Counted means one `kernel_ledger_failures_total` increment and one error
line at target `rahi.decision`. `/metrics` does not separate a dropped
record from a failed append; only the log line's text does.

A decision id is therefore unique within a single replica's life, not
across replicas, and not across a restore, which rewinds the head the ids
are minted from.

Constitution X says the kernel "ledgers every denial". Under a graceful
shutdown it does not, and at N=3 it does not for colliding ids.
**Recommendation** (draft spec 035): drain the queue on shutdown within a
bound, count what the bound abandons, expose a separate dropped counter,
and put the replica's node id in every decision id.

What is guaranteed durable, **Verified**: any `txn` is one Raft entry and
one SQLite transaction, replicated before it returns; an outbox row and
the write it describes commit together; a fenced write under a superseded
lease is refused whole; a chain append that returns is CAS-protected
against forks and verified at every later boot.

### 5.1 A critical action journal for a consumer

A consumer that must record an intent before an external side effect, and
its outcome after, can build that journal today from `txn`, the outbox,
fenced leases, and the watermark, as ordinary tables in its own
migrations. **Verified** that each piece exists and behaves as below
(specs 011, 012).

```
1. txn { INSERT action (id, idempotency_key UNIQUE, state='intended', target, request_digest, actor_sub, fence)
         Watermark::next(action)
         Outbox::stage(envelope for the worker) }
2. the worker holds a Lease on the action's key and performs the side effect
   with the idempotency key the external system honours
3. fenced_txn(lease) { UPDATE action SET state='done' | 'failed', outcome_digest = ... }
4. on restart, a controller reads Watermark::since and every 'intended' row,
   and reconciles each against the external system before retrying
```

What that gives: durability before the side effect, atomicity with the
business row, replication, fencing against a stale worker, and recovery by
reconciliation. What it does not give: tamper evidence. App rows are not
hash-linked, not signed, and not verified at boot; only
`kernel_decisions` is. `Ledger::append` is public and reachable through
`AppState::ledger()`, but it is its own `txn`, never atomic with a
business write, and its handle is documented as the kernel's.

**Recommendation**: the journal needs no new chassis primitive unless the
consumer needs its action records to be tamper-evident in the cell's own
chain. **Unresolved** (owner: Statecraft): whether it does. If it does,
the chassis change is an app record that commits in the same `txn` as the
business write: read the head, build and sign the record, submit both, and
retry the whole `txn` when the parent index refuses. That would be its own
spec; this note does not draft it until a consumer asks.

`Outbox::drain` has no caller in the chassis or in hello-cell: a cell that
stages envelopes also runs the drain loop (spec 012 §6).

## 6. Replication and recovery

**Verified** (specs 030 to 032, `crates/rahi-ops/src/{backup,restore,supervise}.rs`):

- Two state systems per replica: the app's hiqlite (`/data/hiqlite`
  through 0.3.0, `/data/app-store` from spec 043 on, the chain inside it)
  and rauthy's (`/data/rauthy`), separate Raft clusters, one key set for
  both.
- `rahi backup` builds one archive of the app snapshot, rauthy's snapshot
  fetched over its HTTP API, and the keys, sealed to the backup key. A
  missing part is an error. *Resolved 2026-09-17 (spec 037 B-1):* rauthy
  accepts only an admin session with MFA satisfied on its backup routes, so
  the deployment carries a dedicated rauthy admin of its own whose only
  credential is a passkey custodied in the key set. `first-boot` mints the
  private key, `supervise` registers its public half and converts the
  account to passkey only (no password, so nothing behind the verb
  expires), and `rahi backup` completes rauthy's WebAuthn assertion from
  the custodied key with `ADMIN_FORCE_MFA` left on. Measured against the
  pinned `0.36.2`: `POST /auth/v1/backup` answers `204` and the snapshot
  downloads. A key set minted before this holds no `backup_passkey.json`,
  and both verbs say so by name.
- The app half of the verb no longer races, and "newer" is not file age.
  *Resolved 2026-09-17 (spec 037 B-2):* hiqlite ignores a backup request
  within sixty seconds of the one before **and acknowledges it as success**,
  so reporting the newest file on disk reports somebody else's snapshot.
  Both stores now serialise their own requests, wait the window out before
  triggering, accept only a snapshot whose name carries a second at or after
  their own trigger, and refuse under one deadline (120 seconds by default)
  rather than sealing a stale file. A backup taken soon after another
  therefore takes about a minute.
- The two halves are each fresh as of their own trigger and are **not** a
  coordinated instant. Nothing supports a claim of one evidence head across
  the app store and rauthy.
- `rahi restore` runs on a stopped volume, checks every part's hash,
  resets the app node, restores the keys, and places rauthy's snapshot
  under `/data/restore/rauthy/`. *Resolved 2026-09-17 (spec 037 B-3):* the
  next supervised start hands that file to rauthy's own hiqlite restore,
  waits for rauthy's health, and records the application in the marker;
  every later start passes nothing, and the app still never opens rauthy's
  directory. A restored cell comes back with its users.
- Every principal id in app rows is rauthy's `sub` (constitution VII), and a
  restored cell hands back the same one: `apps/hello-cell/tests/e2e.rs`
  asserts the original `sub`, the note readable behind that principal's
  session on the restored cell, and the same ledger head, against the pinned
  rauthy and with nothing stubbed. All of it is N=1; restore at N=3 is
  deferred (spec 037 D-2).
- Restore does not compare the archive's manifest hash or schema versions
  with the running binary; the next `serve` finds out (section 7).
- Sealed chain segments live in the ledger archive, not in the backup
  (spec 014 B-6).
- A restored volume must reopen on the ports it was written under
  (spec 034 D-5).

*Spec 037 implements the recovery recommendation. Its D-7 correction
resolves the live bearer fixture failure on pinned rauthy 0.36.2: the
dynamically registered client receives an administered `default_aud`,
which the fixture reads back before PKCE without `resource` parameters.
The production audience validator remains unchanged. Real signed tokens
with missing or wrong cell audiences are refused.*

## 7. Manifest evolution

**Implemented** by spec 036 (`crates/rahi-ledger/src/transition.rs`,
`chain.rs`, `segment.rs`, `seal.rs`; `crates/rahi-kernel/src/lib.rs`,
`manifest.rs`; `crates/rahi-store/src/migrate.rs`;
`crates/rahi-ops/src/migrate.rs`, `restore.rs`, `archive.rs`). What follows
is the procedure, not a recommendation: it replaces the note that stood here
while a deployed cell's manifest was frozen at its first boot.

### What changed

- The manifest hash is unchanged: sha256 over the canonical JSON of the
  whole parsed model and the gate's config hash. Reordering keys or editing
  comments does not move it; any semantic change does, including `otel`,
  `contract.version`, and `operator_role`.
- A manifest change is now a record. `rahi migrate --adopt-manifest` appends
  a `manifest.transition` decision carrying the manifest it moved from, the
  one it moved to, the adopted manifest's canonical JSON, the store's schema
  version, the binary, and the actor. It is an ordinary signed record,
  compare-and-swap protected like every other.
- The chain's **current manifest** is its genesis parent until the first
  transition, then the `to` of the latest one. `Kernel::boot` compares the
  booted manifest against that, and a mismatch is `Error::Stale`, exit 2,
  naming both hashes and `rahi migrate --adopt-manifest`. An unadopted
  manifest is a missing deploy step, and the message says so.
- Verification is anchored on the chain's own stored genesis record rather
  than on the manifest the process is holding. A broken link, a bad
  signature, or a fork is still `Error::Integrity`, exit 1, and still fatal
  at boot.
- `schema_version` records a `checksum` (sha256 over the migration's SQL)
  and an `additive` flag per version. A recorded version whose SQL changed
  is `Error::Integrity` naming the version, rather than being skipped as
  applied. A migration declares itself additive with `Migration::additive()`;
  one that does not declare it is not additive.
- `serve` accepts a store ahead of the binary only when every applied
  version above the binary's last is recorded additive, and otherwise exits
  2 naming the first that is not.
- A recorded version whose SQL changed is reported before the binary
  complains that the store is behind, so a store that is both reports the
  altered version rather than routine work to do.
- `restore` reads the archive's `manifest.json`, whose `manifest_hash` is
  the chain's current manifest at backup time and whose `schema` is the
  store's migration history. It refuses, writing nothing, an archive whose
  schema is ahead across a non-additive migration, and one whose manifest
  differs from the binary's unless `--adopt` is given. Schema compatibility
  is established before the destination is replaced or the restore refuses:
  an archive written before spec 036 records no `schema`, and its history is
  read out of the archived database itself (the app snapshot is the
  destination's database byte for byte). An archive that yields no such
  evidence is refused with exit 2, untouched destination. `--adopt`
  authorizes a manifest difference and nothing else.
- The chain's current manifest is never answered from a read that did not
  answer. A replica that restarts on the old image after a transition
  refuses to boot, and that holds whether the evidence is a resident
  transition record, a sealed segment header, or a read that came back
  empty: the last of those is an integrity failure, not an older manifest.

### The procedure

The deploy step is the same command in every topology; `docker/entrypoint.sh`
and `deploy/k8s/migrate-job.yaml` both pass the flag, so an ordinary
deployment adopts its manifest in the step that migrates it.

A cell ships v1 with manifest H1. v2 adds a grant and an additive migration
2.

```sh
# Upgrade, N=1 (the entrypoint) or N=3 (the Job, then the rollout):
rahi migrate --adopt-manifest   # applies 2, appends H1 -> H2, exit 0
rahi supervise                  # boots: current manifest H2 == booted H2

# Rollback to v1, run with the v1 image. Migration 2 is additive, so v1 may
# serve a store at schema 2, and the ceiling returns through the same step:
rahi migrate --adopt-manifest   # nothing to apply; appends H2 -> H1
rahi supervise                  # boots on H1

# Restore a v1 archive into a v2 deployment:
rahi restore <archive>          # exit 2: the archive's chain names H1
rahi restore <archive> --adopt  # restores
rahi migrate --adopt-manifest   # applies 2 and appends H1 -> H2
```

Had migration 2 not been additive, v1's `serve` would refuse with exit 2
naming version 2. The rollback is then a forward fix; there are no down
migrations.

### What to hold to

- **Declare `additive()` honestly.** It is the whole of what lets an older
  binary serve a newer store, and nothing infers it. A migration that
  rewrites or narrows anything is not additive.
- **Keep the manifest inside `ledger.max_record_bytes`.** The transition
  retains the manifest whole or adoption is refused with `Error::Validation`
  naming the measured size and the bound, having applied no migration and
  appended nothing. A cell that outgrows the bound raises it in its
  manifest, which is itself a manifest change and is adopted the same way.
- **One transition per deploy, on the leader.** At N=3 the migration Job
  runs before the rollout. Replicas still on the old image keep serving and
  keep stamping the old manifest hash on their decisions; one that restarts
  on the old image after the transition refuses to boot rather than
  adjudicate under a ceiling the chain no longer names. This is about
  restarts, not about replicas already running: an old replica that stays up
  finishes the rollout under the manifest its own decisions record.
- **An older binary is not a pre-036 binary.** Everything above is enforced
  by the binary that carries spec 036. A binary built before it has none of
  these checks and cannot be given them from outside.

## 8. The identity contract for a hosted control plane and a CLI

rauthy supplies the grants; the chassis validates what rauthy issued; a
command-line client implements its own client flow. **Verified**
(`crates/rahi-idp/src/{config,discovery,jwks,bearer,scope,session,refresh,registration,resource}.rs`,
specs 021, 022, 025; rauthy source at the pinned tag):

| Item | As built |
|---|---|
| issuer | `<RAHI_PUBLIC_URL>/auth/v1/`, trailing slash included (021 D-10) |
| discovery | `<origin>/auth/v1/.well-known/openid-configuration`, rauthy's own document through the raw proxy |
| key set | the document's `jwks_uri`; the cell fetches it over loopback, keeps the current and the previous set, refreshes hourly and once on an unknown `kid` |
| protected resource metadata | `<origin>/.well-known/oauth-protected-resource` (RFC 9728), served by the cell |
| audience | mandatory, exactly the cell's origin (025 D-2); rahi reads no `resource` parameter itself |
| algorithm | RS256 only |
| token type | access tokens on bearer routes; id tokens only inside the login flow |
| scopes | exact, space-delimited; a route declares one with `RequireScope` inside `with_bearer` |
| bearer declarations | a `route` or `service_route` declaration covers the paths below it, and the longest one that matches decides; `service_route_exact` declares one path for a client credentials token and covers nothing below it (025 D-14); `service_route_pattern` declares one method and one route with an id in its path, and comes between the two (077) |
| clock leeway | 60 seconds on `exp` and `nbf` |
| principal | `sub` verbatim; roles from the `roles` claim; for a bearer, rebuilt from the token on every request |
| browser session | `__Host-session` (`session` over http), no `Max-Age`; a cached assertion for 900 seconds, then a renewal round trip that re-reads roles |
| bearer lifetime | `[auth] access_token_lifetime_secs` in the manifest, default 600, applied to the cell's own client and to every native client at boot (038 B-4); `preflight`'s `tokens` check reads it back from rauthy and fails if rauthy is applying a longer one |
| revocation, browser | at the next renewal, so within 900 seconds of a user being disabled |
| revocation, bearer | two deny-lists in the cache group (038 B-5). By `jti`: `POST /session/token/revoke` with the token itself, or `POST /operator/tokens/revoke` with `{"jti": ...}`. By subject: `POST /operator/tokens/revoke` with `{"sub": ...}`, which refuses every access token that subject was issued *before* the instant and also ends the grant at rauthy (`DELETE /auth/v1/sessions/{user_id}`, 038 D-8), so a refresh presented afterwards is refused too. Entries are remembered for `lifetime + 120` seconds, which is the whole window a token can still validate in (038 D-7): 720 seconds at the default lifetime. The answer states `grant_ended`, which is `false` when the cell holds no admin credential and only the access tokens were bounded. |
| introspection | rauthy has `/auth/v1/oidc/introspect`; the cell never calls it (025 D-1) |
| the cell's own client | one confidential client bootstrapped at first boot through rauthy's admin API; redirect `<origin>/session/callback` |
| native clients | `[[auth.native_clients]]` in the manifest declares `id`, `flows` (`device_code`, `authorization_code`, `refresh_token` beside either), `scopes`, and loopback `redirect_uris` for the code flow (038 B-2). Each is upserted at every boot as a **public** client with PKCE `S256`, RS256 access tokens, `default_aud` the cell's origin, and the manifest's lifetime (038 B-3). Declaring one moves the manifest hash, so spec 036 governs the change. The declared settings replace what rauthy holds rather than widening it (038 D-12); a client the manifest never declared is never deleted. A scope no bearer route of the cell requires is refused at boot. |
| refresh window | a refresh token carries `nbf = issued_at + access_token_lifetime - 60`, and an early use invalidates it and every linked session; rahi keeps rauthy's control and does not set `DISABLE_REFRESH_TOKEN_NBF` (038 D-13) |
| native refresh lifetime | `[auth] native_refresh_lifetime_secs`, default 86,400. rauthy takes this as whole **hours** in its own configuration (`DEVICE_GRANT_REFRESH_TOKEN_LIFETIME`), not as a client field, so it is cell-wide and applied to rauthy's environment at every start (038 D-11). |
| dynamic registration | rauthy's `/auth/v1/clients_dyn` through the proxy, advertised in the resource metadata; `RAHI_IDP_REGISTRATION` defaults to `token` |
| device authorization | rauthy's `POST /auth/v1/oidc/device` and the page `GET /auth/v1/device` are reachable through the proxy; the chassis implements no leg of it (025 B-8) and issues, stores, and refreshes nothing for a bearer client (038 D-1). A native client renews with the `refresh_token` grant at rauthy's own token endpoint and presents each new access token; the browser session's renewal (022 B-5) is a different mechanism and is not offered to it. |
| client credentials | validated when a token arrives (`sub == azp` marks a service principal, 025 D-4); nothing provisions such a client, and the chassis never mints a key (025 B-1) |
| CSRF on a bearer route | wired (038 B-1). The check exempts a request on a route the cell declared bearer that carries an `Authorization` header and **no** session cookie, so a bearer `POST`, `PUT`, or `DELETE` needs no pair. A request carrying both credentials is not exempt and is refused `400` by the bearer layer before the check is reached (025 B-10). Nothing else changed: a cookie-authenticated unsafe method still needs the pair. |
| passkey credentials | spec 055. The proxy records each passkey rauthy accepts at `POST /auth/v1/users/{id}/webauthn/register/finish` (a `201` only): the raw credential id, the COSE_Key bytes as the authenticator sent them, and the algorithm (`-7`, `-8`, `-37`, `-257`), under the sub. A cell reads them in process, `state.extension::<rahi_idp::PasskeyCredentials>()` then `for_sub(sub)`, and every read is confirmed against rauthy's current list, so a passkey deleted by any path is not returned and an unreadable rauthy is an error. No HTTP route answers it. There is no signature counter; the consumer keeps its own. **A passkey registered before the release that carries 055 has no record and is never returned: the person deletes it and adds it again on rauthy's account page.** |
| client names | spec 078. `state.extension::<rahi_idp::ClientNames>()`, then `name_of(client_id)`, answers the name Rauthy holds for a client as `Name`, `NoName` or `CouldNotAsk`, within 500 ms and never as an error. Kept in the process: a name 10 minutes, `NoName` 1 minute, `CouldNotAsk` 30 seconds. The name is the client's own claim, not verified and not unique: a label beside the id, never a ground for a decision. No HTTP route answers it. |

What a CLI device-code login needs, and where it now comes from. Each of
the five was missing at 0.2.0 and is supplied by spec 038; the first four
are **Verified** against rauthy 0.36.2's source and the fifth by
hello-cell's end-to-end test on the rauthy path:

1. A public client with `device_code` in its enabled flows. Declared in the
   cell's manifest as `[[auth.native_clients]]` and upserted at every boot
   (038 B-2, B-3). It has no secret, which is what rauthy's device endpoint
   requires of a client that is not confidential.
2. RS256 and the audience. Both written onto the client at boot:
   `access_token_alg` and `id_token_alg` `RS256`, and `default_aud` the
   cell's origin, which is the only way the origin reaches `aud` when the
   device grant carries no `resource` parameter. A dynamically registered
   client still needs the same admin call (025 D-12); `RAHI_IDP_REGISTRATION`
   keeps its `token` default (038 D-5).
3. Revocation before expiry. `POST /session/token/revoke` with the token, or
   `POST /operator/tokens/revoke` by `jti` or by `sub`; a subject revocation
   also ends the refresh grant at rauthy (038 B-5, D-8).
4. Writes without a CSRF pair. Wired: a declared bearer route with an
   `Authorization` header and no session cookie is exempt (038 B-1). The
   equal-pair workaround is not the way a bearer client writes and nothing
   in the chassis relies on it (038 D-2).
5. A worked example. hello-cell declares `hello-cli` and mounts
   `POST /api/v1/notes` behind scope `notes:write`; its end-to-end test runs
   the device grant against rauthy through the cell's origin, approves it,
   writes with the token and no pair, renews with the refresh grant at the
   issuer, writes again, revokes, and is refused.

**Unresolved** (owners: Statecraft and the CLI): the scopes the control
plane's API declares and the client id the CLI presents, both of which are
now *stated in that cell's manifest* rather than negotiated. Refresh tokens
are held by the CLI and their lifetime is the manifest's
`native_refresh_lifetime_secs` (038 D-1); a runner authenticates as an
enrolled person's device-grant session renewed by refresh token, and
service-principal enrolment is deferred (038 D-3). The chassis never mints one (025 B-1), so the last option is
a consumer design outside the chassis. *Added 2026-09-12:* note 02 section
6.1 answers Statecraft R-1 and CLI D72, separates today's validation from
the proposed renewal, and recommends a client-credentials principal per
runner; 025 B-5's "fifteen minutes" is the revocation lag (900 s), not a
lifetime the chassis enforces, and it is shorter than rauthy's default
token lifetime.

## 9. Requests to other repositories

These are requests, not decisions made for those repositories.

**Statecraft**:

1. Decide whether the action journal must be tamper-evident in the cell's
   chain (5.1). If not, build it on `txn`, the outbox, and fenced leases
   and say so; if so, ask for the spec 5.1 sketches.
2. Review draft spec 036 before committing to a first manifest, and state
   how often the control plane expects its ceiling to change.
3. Name the control plane's API scopes and whether runners are users,
   service principals, or holders of a control-plane credential (8).
4. Treat rauthy's database as tier-one state: until spec 037 lands, a
   restore does not bring users back.
5. Pin a commit per 2.2 and say which release line you need; spec 039
   proposes the tags.

**statecraft-cli**:

1. Implement the device authorization grant (RFC 8628) against the
   discovery document at the cell's issuer: polling interval 5 seconds
   and code lifetime 300 seconds by rauthy's defaults, both from the
   response.
2. Present the public client id the cell's manifest declares under
   `[[auth.native_clients]]`; request only the scopes that manifest lists
   for it, which are the ones the control plane's bearer routes require;
   expect RS256 tokens whose `aud` is the cell's origin.
3. Treat `401` with `WWW-Authenticate: Bearer resource_metadata=...` as the
   bootstrap (025 B-6) and `403 insufficient_scope` as final.
4. Never send a session cookie with an `Authorization` header (`400`,
   025 B-10). Send **no** CSRF pair: a bearer write on a declared bearer
   route is exempt (038 B-1), and a pair of your own choosing is not a
   mechanism the chassis supports (038 D-2).
5. Renew at the issuer, on the `expires_in` the token response carries and
   never on a number read from the cell's manifest (038 D-1). The chassis
   issues, stores, and refreshes nothing for you. **Renew late, not early.**
   rauthy gives a refresh token `nbf = issued_at + access_token_lifetime -
   60`, and presenting it before that invalidates the refresh token *and
   every session and token linked to that user*: an early refresh logs the
   person out rather than renewing them. At the default 600 second lifetime
   the window opens 540 seconds after the grant. rahi keeps that control and
   does not set `DISABLE_REFRESH_TOKEN_NBF` (038 D-13). A client that lost
   its access token and holds only a refresh token must wait for the window
   or log in again.
6. Assume a stolen access token stays valid until `exp` plus 60 seconds
   unless it is revoked: the cell does not introspect (025 D-1). With the
   default lifetime that is at most 660 seconds. Revoke it with
   `POST /session/token/revoke`, and keep tokens out of logs and receipts.

**hqgit**:

1. Keep the repository evidence DAG out of the cell's store; the chassis
   gives an hqgit cell its own hiqlite and chain, nothing shared.
2. hqgit spec 003 B-2 lists the chassis crates without `rahi-cli`, the one
   that exports `Cell` and `run`; add it.
3. Note that the chain records denials, not allows, and loses queued
   denials at shutdown and colliding denials at N=3 until spec 035 lands;
   evidence that must be complete belongs in hqgit's own records.
4. Reference a rahi deployment epoch by its record hash, never by its
   number alone, which a restore can reuse (section 11, 041 B-7).

The runtime binding of section 11 adds these, which are requests for
agreement before either side implements, not decisions made here. They
continue the numbered lists above.

**Statecraft**, continued from item 5:

6. Name the deployment record's type URI and schema version and publish
   one fixture. The epoch record (041 B-3) stores `{type, digest,
   id}` for it and never parses it.
7. Decide whether the composing envelope wraps a replica's `/binding`
   document or references a digest of retained original bytes, and name
   the schema you will accept. 040 section 3.1 fixes Rahi's
   proposed producer document as `rahi.binding/v0`: one path per value,
   wrapped bases, closed absence reasons, named store sets and declared
   component identities. Consumer acceptance and the envelope remain
   consumer-owned.
8. Key runtime observations by `service.instance.id` and the epoch's
   record hash. Do not ask the chassis for a digest, an instance id, or a
   deployment id as a metric label (040 B-11).
9. When you deploy a cell, set `RAHI_ARTIFACT_IMAGE` to the digest you
   pinned and `RAHI_DEPLOYMENT_REFS` on the migration Job, and after a
   restore run the Job before the replicas start (041 B-12).
10. Keep effect-time revalidation in the broker: compare the epoch a
    permit was issued against with the cell's current one. The chassis
    reports the epoch; it evaluates no validity predicate.

**statecraft-cli**, continued from item 5 (as the proposed home of the
neutral verifier):

6. Agree the in-toto Statement and SLSA provenance versions and how a
   provenance names a cell's binary (its sha256, one subject per
   platform), which the verifier checks against the epoch record's
   `artifact.binary`.

**spec-spine**:

1. Name the authority snapshot's type URI and digest rules, so that a
   build provenance can list the snapshot as a material and the epoch
   record's `refs.authority` can carry it without rahi interpreting it.

**aicortex** (not in the assignment, surfaced because it is a consumer):
its spec 010 D-1 requires rahi from a registry by exact version, which
cannot be met until spec 039 publishes; its B-2 also omits `rahi-cli`.

## 10. Open decisions for the rahi maintainer

*Updated 2026-09-12:* note 02 section 8 carries these with a proposal and
the evidence for each, plus the decisions owned by Statecraft and hqgit.

| Decision | Options | Where |
|---|---|---|
| ~~backup against a real rauthy~~ | closed 2026-09-17: a dedicated passkey-only backup admin the verb logs in as | 037 B-1, D-3 |
| manifest transitions | the shape in draft 036, or a new volume per ceiling change | draft 036 |
| a store ahead of the binary | refuse by default, or accept as today | draft 036 |
| release channel | git tags only, or tags plus crates.io | draft 039 |
| image for out-of-tree cells | a published base image carrying rauthy and the entrypoint, or a documented Dockerfile each consumer copies | draft 039 |
| the raw store handle | keep, or replace with a facade factory in a release line | section 4 |
| a decision id across replicas | a node segment in the id (proposed), the node folded into the nonce, or a counter offset per node; each changes the shape 015 D-8 records | draft 035 B-6 |
| where `/binding` is exposed | beside `/metrics`, kept off the ingress (proposed), behind the operator role, or behind a bearer scope | 040 (resolved by D-3: beside `/metrics`, off the ingress) |
| manifest transition and deployment epoch | two record kinds (proposed, so 036 is not held by the cross-repository agreement 041 needs) or one | drafts 036, 041 |
| a binding mismatch at boot | a signal only (proposed) or refusable under a manifest option | 041 B-8 |
| the sequencing plan | the drafts sit outside thesis §5's waves; adding them there is a thesis change | spec 002 |

## 11. Runtime binding

The family's evidence chain (the September 11 realignment) wants a
control plane to correlate an immutable artifact, the authority snapshot
it was built under, a deployment and its epoch, and a running replica,
without a hash cycle. rahi's share is identity and metadata a replica
reports reliably (spec 040), and a record in its own chain of each
deployment it serves under (spec 041). Evaluating any of it is the
consumer's. This section is the procedure as built; the readings it
replaces are in git history.

### 11.1 The binding document (spec 040, with 041's epoch members)

A replica states what it is in one document, `rahi.binding/v0`, at
`GET /binding` and, outside a cell, from `rahi version --binding`. Spec 040
section 3.1 is its normative shape: every identity value is a wrapper
carrying its basis, `measured` (the executable's sha256 read by path, the
manifest hash, the store's schema and named-set versions, the boot's wall
time, and the epoch members below), `declared` (the chassis version, the
application revision the composer supplies, the deployer's
`RAHI_ARTIFACT_IMAGE`, the pod name, the packaged hiqlite and Rauthy
identities), `minted` (the per-boot `instance.id`), or `absent` with a
reason from a closed set. The OTel resource carries the present values;
`rahi_build_info{rahi_version, contract_version}`,
`rahi_binding_epoch` (the booted epoch's number) and
`rahi_binding_mismatch{kind}` (0 or 1 for `binary`, `image`, `manifest`)
are the metrics, labelled by versions and that closed set only.

From spec 041, a served document's two epoch members are present:

- `epoch.ref` is `{type: "rahi.epoch-ref/v0", chain, epoch, number}`:
  `chain` is the genesis record's hash, `epoch` the booted epoch's record
  hash, and `number` orders it and never identifies it (a restore can
  reuse a number). A chain no deploy step has written an epoch to is
  present at `number: 0`, naming the genesis record; `absent` with reason
  `not_implemented` now means only a process outside a cell
  (`rahi version --binding`).
- `epoch.match` is `{state, differs, kinds}`. `kinds` gives `binary`,
  `image` and `manifest` each as `equal`, `differs`, `unknown` (an input
  is absent, or the binary was built for another platform) or
  `not_declared` (an image one side does not declare, which is not
  compared). `state` is `bound` when the binary and the manifest are equal
  and the image is equal or undeclared, `mismatch` (with `differs`) when
  any kind differs, `unknown` otherwise, and `unbound` at epoch 0. A
  mismatch never stops the boot; it is one warning line naming both
  values of each differing kind (041 B-8, D-12).

What a consumer must hold to:

- **Boot-bound.** The document is assembled once, before the listener
  binds, and is byte-identical for the life of the process. It names what
  the process booted under, not the newest deployment, so it is never a
  freshness source and polling it authorizes nothing (040 B-8).
- **An observation, not an attestation, and not a permission.** The
  executable digest is a file read by pathname; a compromised process can
  falsify it. `bound` says the replica runs what its epoch names, not that
  the epoch was permitted (041 B-10a).
- **Absent is not passed.** A replica whose `build.binary.sha256` is
  absent is unidentified, and its `epoch.match` is never `bound`.
- **Off the ingress.** `/binding` is unguarded, like `/metrics`, and the
  deployment keeps it off every public path (`deploy/README.md`).

### 11.2 A record order with no cycle

Each record names only records that exist before it (041 B-4):

```
authority snapshot   spec-spine                over source
build provenance     the build platform        in-toto Statement, SLSA predicate;
                                                subjects: image digest, cell binary sha256 per platform;
                                                materials: source revision, authority snapshot
deployment record    Statecraft or operator    names the provenance and the image
epoch record         rahi chain (041)          names deployment, provenance, snapshot,
                                                measured binary, declared image, current manifest
replica binding      rahi /binding (040, 041)  names the epoch it booted under, its binary,
                                                manifest and instance; boot-bound, never newest
decisions            rahi chain (041 B-9)      name their epoch, epoch_number, instance, manifest
observations         the consumer's collector  name instance, epoch, interval, coverage
```

The image contains none of these, and the chassis writes no deployment id,
epoch, or snapshot into a built file. The genesis and every record
already in a chain stay byte for byte; epoch 0 is the genesis and needs
no backfill. `crates/rahi-cli/testdata/binding/` holds the producers'
templates and `tests/epochs.rs` composes and joins them in this order on
every run. The reference type URIs there are rahi's provisional
counterproposal until the producers answer (041 D-1, D-6).

### 11.3 The deploy step, as built

`rahi migrate --adopt-manifest` is the deploy step: the entrypoint runs it
at N=1 and the migration Job at N=3. After its migrations and any 036
transition, it reads:

- `RAHI_DEPLOYMENT_REFS`: one JSON object with optional members `build`,
  `deployment` and `authority`, each `{type, digest, id?}`, `digest`
  `sha256:<64 hex>` over the record's original bytes. An unknown member, a
  malformed digest or a member over 4 KiB is a configuration error, and the
  step exits non-zero having appended nothing; a missing or unknown reference never refuses the step, and nothing
  it names is fetched.
- `RAHI_ARTIFACT_IMAGE`: the digest-pinned image being deployed.
- its own executable, measured, with the platform it was built for.

When the manifest, binary, image and references equal the current
epoch's, it appends nothing and prints `epoch: the chain is at epoch n
(<hash>); nothing appended`. Otherwise it appends `epoch:<n+1>`, a
`deployment.epoch` record with `cause: deploy`, and prints it.

- **Upgrade.** One step, one transition when the manifest changed, one
  epoch naming it. Until the rollout ends, old replicas report the
  previous epoch and their decisions say so.
- **Rollback.** Deploying an older image is a new epoch whose artifact
  equals an earlier epoch's.
- **Restore.** A backup's archive manifest names the epoch it was taken
  under (`epoch {number, hash}`). After a restore, the next deploy step
  reads the marker and appends `cause: restore`, naming the archive and its
  sha256, whose `previous` is the archived epoch. Records appended after
  the backup are not in the restored chain. At N=3 that ordering holds only
  when the Job runs before the replicas start.
- **N=3, multiple architectures.** The Job measures one platform's
  binary; a replica on another platform reports its binary as `unknown`,
  and the consumer resolves it against the provenance's subjects.

### 11.4 Reading a live chain

`ledger verify` and `ledger export` attach to a running replica's node, or
run as a pure store client under `RAHI_STORE_CLIENT`, as `migrate` and
`backup` do. An export taken while replicas append is a prefix of the
chain ending at the head it read. Beside `<path>` it writes
`<path>.coverage.json`: the depth exported, the resident range, the
sealed segments referenced and not included, the verifying public key,
the current epoch's reference, and the standing gaps (allows are never
recorded; a denial can be lost under spec 035 B-4's causes, whose counters
are per process and not in the export). Every denial written since 041
names `epoch`, `epoch_number` and `instance`; records written before it
do not.

### 11.5 Trust windows and audit bundles

For a validity predicate revalidated at effect time, the chassis supplies
the current epoch's record hash from the chain as a freshness input,
through a live `ledger export` or a store client's read; the broker
evaluates the predicate. `/binding` is not that input: it is boot-bound,
so a replica that has not restarted since the newest deployment reports
the older epoch correctly. The chassis evaluates no trust window. For an
independent audit bundle, the chassis supplies the `ledger export` lines
as the original bytes, the verifying public key, the segment references,
and the coverage file. The bundle's envelope is the consumer's.

## 12. Status reconciliation, 2026-09-17

**Verified** on 2026-09-17, during the spec-spine 0.20.0 governance upgrade.
This section reports state; it approves no draft and amends no spec. The
dated readings above are left as the record of their own days.

### 12.1 The corpus

| Item | State on `main` at `7c86771` |
|---|---|
| Specs | 29 total: 24 `approved`, 5 `draft` |
| Implemented since note 02 | 035 (`#46`) and 039 (`#47`, `#48`, `#49`), both `approved` and `implementation: complete` |
| Drafts remaining | 036, 037, 038, 040, 041, all `status: draft` and `implementation: pending` |
| Schedulable | `registry plan` calls 036, 037, 038 and 040 dependency-ready and 041 blocked on 036 and 040. Ready is not approved: `/next` subtracts every draft, so the approved-ready set is empty and no spec is buildable until a human flips one |
| Governance | `spec-spine 0.20.0 check`: registry fresh, index fresh, 142 unwitnessed claims, 142 allowed |

Note 02 section 0 recorded the drafts as living on unpushed local branches.
That is superseded by fact rather than by decision: 035 to 041 are on `main`
since `#45`, and 035 and 039 have since been built.

### 12.2 Spec 039's acceptance, re-measured

| Criterion | State |
|---|---|
| **AC-1** `make ci`, `cargo package --workspace --locked`, `scripts/k8s-validate.sh` | passes locally |
| **AC-2** a `v*` tag publishes both images and they pull anonymously | **not met.** Both images exist and both architectures were pushed, but the GHCR packages are private. Re-measured 2026-09-17 by anonymous registry token: `ghcr.io/statecrafting/rahi:0.1.0` and `ghcr.io/statecrafting/rahi-runtime:0.1.0` each answer `403`, against a `200` control on `ghcr.io/sebadob/rauthy:0.36.2` taken the same minute with the same method |
| **AC-3** spec 034's AC-2 procedure end to end against the published image | **not met, and blocked by AC-2.** The procedure cannot begin while an anonymous pull is refused, so this is unproven rather than failing |
| **AC-4** the nine crates resolve from crates.io at the tag's version, and `release.yml` proves the registry stanza | **met.** Re-measured 2026-09-17: all nine answer `0.1.0` from the crates.io API, and the `consumer-registry` job proved the stanza in the `v0.1.0` run |

AC-2 rests on one action no workflow can take: a package's visibility is a
GitHub package setting, not a property of the push, and GHCR creates a
package private. Until an owner makes both packages public, a consumer
building a cell from the crates is unblocked and a consumer pulling an image
is not. AC-4's passing does not carry AC-2 or AC-3, and spec 039 is not
release-ready on implementation status or on a local `make ci` alone.
