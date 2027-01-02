---
id: "044-n3-split-composition"
title: "N=3 split composition: two StatefulSets, rahi and rauthy, one hiqlite node per pod, rahi reaching rauthy only through an encrypted internal Service and losing readiness, never liveness, without it"
status: approved
kind: feature
domain: ops
created: "2026-09-23"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "020-edge-server"
  - "021-idp-proxy-and-discovery"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "032-cluster-topology"
  - "036-manifest-and-schema-evolution"
  - "037-identity-recovery-and-live-proof"
establishes:
  - "deploy/n3-split/"
  - "crates/rahi-cli/tests/split.rs"
  - "crates/rahi-idp/src/back_channel.rs"
extends:
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/config.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/discovery.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/backup.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/rauthy_api.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "scripts/k8s-validate.sh", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: amending }
  # The back channel's TLS, at every client that reaches Rauthy (B-1, B-2).
  - { spec: "010-workspace-and-core-types", unit: "Cargo.toml", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/jwks.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/proxy.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/bootstrap.rs", nature: amending }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/src/session.rs", nature: amending }
  - { spec: "038-native-clients-and-bearer-revocation", unit: "crates/rahi-idp/src/revoke.rs", nature: amending }
  - { spec: "038-native-clients-and-bearer-revocation", unit: "crates/rahi-idp/src/native.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: "crates/rahi-ops/src/rauthy_session.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/first_boot.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: additive }
  # The startup probe and the in-place router (B-5).
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/router.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/lib.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/Cargo.toml", nature: additive }
  - { spec: "024-hardening", unit: "crates/rahi-edge/src/exposure.rs", nature: additive }
  - { spec: "023-observability", unit: "crates/rahi-edge/src/obs/layer.rs", nature: additive }
  - { spec: "023-observability", unit: "crates/rahi-edge/src/obs/metrics.rs", nature: additive }
  # The raft log's sync policy in a cluster (D-11).
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/src/store.rs", nature: additive }
references:
  - { unit: { kind: file, path: "docs/design/01-consumer-contract.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/02-operational-prerequisites.md" }, role: context }
summary: >
  The owner decided on 2026-09-23 (hiqlite proposal D-14, recorded at
  bartekus/hiqlite@da4c910) that an N=3 cell is one namespace holding two
  StatefulSets, rahi and rauthy, three replicas each, one hiqlite node per
  pod, and that the single-container supervised composition of spec 031
  stays the N=1 profile. This spec is rahi's share of that decision. It
  amends 031 and 032 for N=3 only: rahi starts without rauthy, reaches it
  only through the internal ClusterIP Service
  rauthy-internal.<namespace>.svc.cluster.local over Rauthy's TLS or a
  mesh's mTLS, fails readiness and never liveness while rauthy is
  unavailable, and keeps peer discovery independent of readiness. It
  carries the proposal's routing, NetworkPolicy, per-StatefulSet
  disruption and storage requirements, and backup obligations. It changes
  no dependency and claims no N=3 support: that follows only from recorded
  qualification on a named release.
---

# 044: N=3 split composition

## 1. Purpose

Spec 031 made the cell one container: `rahi supervise` starts Rauthy,
reaches it on loopback, and dies with it. Spec 032 multiplied that
container into a three-replica StatefulSet (`deploy/n3`), which puts four
raft groups in every pod, two sequential hiqlite shutdowns inside one
grace, and a Rauthy fault behind every loss of a Rahi voter. That overlay
has never run on three pods. The owner has decided (D-14, fixed input to
this spec) that N=3 is two StatefulSets instead. The single-container
design gave four properties for free (loopback routing, die-together, one
volume cut for backup, one shutdown); this spec states what replaces each
at N=3 so no guarantee is lost silently, and leaves N=1 exactly as 031 and
043 define it.

## 2. Territory

A new overlay `deploy/n3-split/` (two StatefulSets, their headless and
client-facing Services, the `rauthy-internal` Service, NetworkPolicies,
PodDisruptionBudgets, the migrate Job reference); the validation script's
checks for it (032, amending); `serve`'s startup and readiness when
identity is remote (030, 020, 021, amending); the backup verb's Rauthy
address (030, amending); rendering Rauthy's environment for a standalone
StatefulSet (031, additive); the operator README (032, amending).

## 3. Behavior

### Proposed amendments to complete specs (N=3 only)

These restate, for N=3 only, what 031 and 032 require. At ratification each
becomes a dated decision in the amended spec; 031's and 032's existing text
stays as written and governs N=1 unchanged.

- **A-031 (supervision).** 031 B-3 (supervise, die-together, loopback
  health poll, client bootstrap before serve) does not apply at N=3. At N=3
  there is no supervisor: the rahi pod runs `rahi serve` with identity in
  remote mode (B-5 below), and the rauthy pod runs the patched Rauthy image
  directly. 031 B-1's one-volume layout is per StatefulSet: `/data/hiqlite`
  and `/data/keys` in rahi's claim, Rauthy's data in rauthy's claim.
- **A-032 (topology).** 032 B-1's "one container per pod (the supervisor)"
  and "rauthy's `HQL_NODES` rendered the same way with its own ports" are
  replaced at N=3 by two StatefulSets, each rendering its own peers from its
  own ordinal and headless Service. 032 B-4's startup probe on `/readyz`
  becomes a probe that does not depend on Rauthy (B-5). 032 B-6's statement
  that "the cache group is per node" is replaced for N=3: the cache is a
  replicated raft group and holds the leases behind rahi's fencing tokens
  (proposal R-f). This draft leaves 032's N=1 text unchanged. `deploy/n3` stays as the co-located
  overlay and is labelled unqualified (043 section 6).

### Routing and trust (replaces loopback)

- **B-1 (one address).** At N=3 rahi addresses Rauthy only through
  `https://rauthy-internal.<namespace>.svc.cluster.local:<port>`, a ClusterIP
  Service with no ingress, `LoadBalancer` or `NodePort`. Never a pod address,
  never the public ingress. The back channel (discovery, JWKS, token,
  admin API) and the backup verb's `POST /backup` with the admin token use
  it and no other address.
- **B-2 (encryption).** That path is encrypted by Rauthy's native TLS, with
  rahi verifying the certificate against a mounted CA, or by a service
  mesh's mTLS. A mesh qualifies only with a shutdown order that keeps its
  proxy up until each application's hiqlite shutdown has finished. The
  chosen mechanism is P-1. Plaintext on this path is a validation failure.
- **B-3 (NetworkPolicy).** Ingress to Rauthy's HTTP port is admitted only
  from pods carrying rahi's workload labels, plus the public path if Rauthy
  serves users directly (P-2). Rauthy's hiqlite ports (8100, 8200) admit
  only Rauthy's pods; rahi's (8300, 8400) only rahi's pods. No hiqlite port
  is reachable through ingress. NetworkPolicy is access control, not
  encryption; hiqlite's own raft and API encryption inside each StatefulSet
  is proposal D-5 and stays open.

### Readiness and liveness (replaces die-together)

- **B-4 (liveness).** Rahi's liveness never depends on Rauthy. An
  unreachable or unready Rauthy never restarts a rahi pod and never makes
  rahi exit. Rahi's own terminal store failure is a separate matter:
  approved 043 B-7 defines an exit for it, and this spec neither depends
  on nor changes that behavior.
- **B-5 (startup).** `serve` in remote identity mode starts, opens its
  store, and serves its probes without Rauthy. Discovery is retried in the
  background; the startup probe checks liveness and the store, never
  Rauthy. (Today `serve` fetches discovery before serving and fails the
  boot without it, `serve.rs` near line 379; this spec changes that for
  remote mode only.)
- **B-6 (readiness).** `/readyz` fails while rahi cannot complete an
  authenticated request to Rauthy's `/auth/v1/ready` through B-1's address,
  and names `identity` as the failed component; it recovers when Rauthy
  answers again. A transient failure and a terminal one look the same here
  and are treated the same: not ready, still live.
- **B-7 (discovery independent of readiness).** Each StatefulSet's headless
  Service sets `publishNotReadyAddresses: true`, so a pod not ready because
  Rauthy is away stays addressable to its raft peers, and a bootstrapping
  pod is addressable before it is ready. The client-facing Service is a
  separate object that honors readiness.

### Disruption and storage

- **B-8 (per StatefulSet).** Each StatefulSet has a PodDisruptionBudget
  `maxUnavailable: 1`, required pod anti-affinity across nodes within the
  application, zone spread when the cluster has zones, one `ReadWriteOnce`
  claim per replica on storage not shared between replicas and not a
  network filesystem, `node_id` equal to its own ordinal plus one, peers
  fixed before first start, and `cache_storage_disk = true` (proposal D-3).
  `terminationGracePeriodSeconds` is set per StatefulSet from a measured
  single-node stop at N=3 plus margin (043 B-9's method), never below the
  measured maximum; the hiqlite pre-shutdown delay (9.5 s at N>1) is inside
  that measurement.
- **B-9 (the migrate Job).** 036's manifest adoption and migration cutover
  run once per cell as a Job before the rahi StatefulSet rolls, as 032's
  migrate Job does today, restoring the `--adopt-manifest` flag the
  co-located overlay drops (proposal R-d).

### Backup (replaces the single-volume cut)

- **B-10 (hot archive).** The scheduled backup remains 030 B-5's verb run
  against the rahi leader, reaching Rauthy's backup through B-1. Under the
  split it is two images taken at two instants; the README states the
  skew between the clusters as part of the DR recovery point, not hidden.
- **B-11 (coherent export).** An export that must be coherent across both
  clusters (a migration from a split cell, an offline DR archive) scales
  both StatefulSets to 0, waits until every pod of both has terminated and
  released its `hiqlite-owner.lock`, and only then exports both volumes
  offline. The offline export entry point is defined by B-2 of the external
  hiqlite proposal 034 in `bartekus/hiqlite`, not by rahi spec 034. It
  does not exist in any published release; B-11 is therefore an
  obligation this spec records and cannot satisfy until that release is
  adopted. Moved to spec 050 by D-15.
- **B-12 (archive identity).** The cell archive names both images, both
  applied log ids and both digests in one manifest (proposal D-7, R-g).
  Moved to spec 050 by D-15.

## 4. Functional requirements

- **FR-001.** `scripts/k8s-validate.sh` renders `deploy/n3-split` and
  asserts: two StatefulSets; one container per pod in each; the
  `rauthy-internal` Service is ClusterIP with no ingress path, no
  `LoadBalancer`, no `NodePort`; NetworkPolicies as B-3; a PDB
  `maxUnavailable: 1` per StatefulSet; required anti-affinity; no
  `ReadWriteMany`; headless Services with `publishNotReadyAddresses: true`;
  rahi's liveness and startup probes not on a path that consults Rauthy;
  and refuses a fixture violating each, generated by the script the way
  032's `ReadWriteMany` fixture is.
- **FR-002.** Remote identity mode is testable without a cluster: a real
  rahi `serve` and a real patched Rauthy on separate addresses with TLS.

## 5. Acceptance criteria

- **AC-1.** FR-001 passes and refuses each negative fixture.
- **AC-2.** With the real patched Rauthy stopped: `serve` in remote mode
  starts, `/healthz` is `200`, `/readyz` is `503` naming `identity`; with
  Rauthy started, `/readyz` becomes `200` without a rahi restart; stopping
  Rauthy again returns `/readyz` to `503` and the process stays up.
- **AC-3 (operator check, never `verify:cli`).** On the named release
  and real three-node layout used for AC-4, capture the rahi-to-Rauthy
  path while exercising B-1's discovery, JWKS, token, admin and backup
  requests. Record the capture points, chosen TLS or mTLS mechanism,
  release identity and capture artifact with the qualification evidence.
  The capture shows no plaintext HTTP on that path. Recording this
  procedure does not satisfy the criterion; running it does.
- **AC-4 (operator check, never `verify:cli`).** On a real three-node
  cluster, per proposal stage 8: both StatefulSets up; a Rauthy outage
  makes rahi pods unready and restarts none; a PDB-respecting drain of each
  node; the measured per-pod stop within grace with margin. Recording the
  procedure does not satisfy this criterion; running it on a named release
  does.

## 6. Out of scope

Any dependency version change (043 adopts N=1 artifacts; an N=3-qualified
release is its own later adoption, and no version changes inside a
migration window, proposal D-10); the N=1-to-N=3 migration protocol
(proposal section 7; its own spec); hiqlite transport encryption inside a
StatefulSet (proposal D-5); Statecraft's cross-replica serialization.

**Obligations of other specs that this spec does not close:**

- **040** (draft): `/binding` is per pod and reports the epoch the pod
  booted under; its exposure beside `/metrics` must be verified on this
  layout's paths. Not evidenced by N=1 runs.
- **041** (draft): the epoch append at the deploy step, concurrent deploy
  arbitration and fencing, the interruption between migration, manifest
  transition and epoch append, and its own N=3 acceptance; under this
  layout the deploy step is B-9's Job. Deployment authority stays outside
  the chassis (041 B-10a).
- **042** (complete at N=1): ledger lifetime identity, sealing and
  archived-identity recovery across a three-voter chain; owed, not
  re-evidenced here.
- **032 AC-2's rollout check** was written for the co-located overlay and is
  not satisfied for this one by anything above.

N=3 support is not claimed by this spec, by its acceptance, or by any N=1
evidence.

## 7. Resolved decisions

None. D-14 is an owner decision recorded in the hiqlite repository and is
this spec's fixed input, not one of its decisions.

**Blocking governance conflict (found 2026-09-23).** Spec 000 freezes the
`one-deployment-unit` anchor as `unamendable`: "A governed cell is one
container, one volume, one public origin; rauthy is inside it and reached
only through the app's origin", restated as constitution principle VI. The
constitution's amendment clause allows ordinary specs to amend it only
where the amendment "does not contradict a `specs/000` `unamendable`
anchor". An N=3 cell of two StatefulSets with Rauthy outside rahi's
container and volume contradicts that anchor as written, and nothing in
this spec's mechanism can honor both. This spec therefore cannot be
approved through the ordinary flow. What would unblock it is an owner act
at the bootstrap tier that scopes the anchor to the N=1 profile (for
example: the anchor governs the N=1 cell; an N=3 cell is one namespace and
one public origin, with Rauthy reached only through the app's origin by
users and only through an internal, encrypted, policy-restricted Service
by rahi). Whether spec 000's freeze surface can be changed at all, and by
what instrument, is the owner's to decide; this draft proposes no text for
spec 000 and changes nothing there. The rest of this spec is drafted so it
is ready once that question is answered.

Still open before approval:

- the bootstrap-tier question above (blocking);

- P-1 to P-4 below;
- whether B-11's coherent export waits for a hiqlite release carrying the
  offline export, or this spec is approved with B-11 held (recommended).

### Proposals (2026-09-23)

- **P-1 (encryption mechanism).** Rauthy native TLS with a CA mounted into
  rahi (recommended: no extra process in the shutdown path); a mesh only
  with a qualified shutdown order.
- **P-2 (public path).** Rauthy serves users only through rahi's origin, as
  at N=1, so its HTTP port admits rahi's pods only (recommended; keeps 000's
  one-origin invariant).
- **P-3 (bootstrap ordering).** `OrderedReady` for first bootstrap until
  hiqlite F-118 (node-1 replacement) is repaired, `Parallel` afterwards
  (proposal section 10).
- **P-4 (Statecraft coordination).** Statecraft's rule that Rauthy is never
  a separate workload holds for N=1 and must be amended by a Statecraft spec
  adopting D-14; this spec does not do it and does not depend on it.

### Bootstrap blocker disposition (2026-10-02)

The historical conflict and open-question list above describe the
2026-09-23 state. The owner's explicit bootstrap act approved the
instrument at commit `9bbe773f52b004cea882226760f92a76148aee08`, blob
`5e010c1effabbb78cdc2cbba270c6a7c0e597893`. Its application replaces spec
000's named anchor and aligns Constitution VI together. That disposes of
the bootstrap-tier prohibition on split N=3, subject to the approved
re-verification before reliance. The approval and application evidence are
recorded in spec 000's Amendments received and
`docs/design/08-owner-instrument-one-deployment-unit.md`.

This spec remains `draft` and `pending`. P-1 through P-4 and the coherent
export disposition remain open; no implementation choice or operator
qualification is approved here. The anchor requires one public origin and
an encrypted internal identity Service restricted to the app's pods. Any
remaining alternative must satisfy it; a mesh requiring sidecars is
excluded by the approved anchor. The obligations of 040, 041, 042 and
032 AC-2 remain owed. Neither this disposition nor passing N=1 checks
establishes N=3 support.

### Owner approval (2026-10-05)

- **D-1 (2026-10-05, owner decision; approval and the open choices).** The
  owner approved this spec, verbatim: "Approve all; proceed with increased
  velocity development." The bootstrap-tier conflict above was disposed of
  by the owner act of 2026-10-02 (spec 000, Amendments received), which
  re-founded `one-deployment-unit` to admit the split N=3 layout; the
  anchor kept its name and stays `unamendable`. Constitution VI was aligned
  by that act, so this spec carries no further constitution amendment. The
  open choices are taken as recommended: P-1 Rauthy native TLS with a CA
  mounted into rahi, no mesh; P-2 Rauthy reached by users only through
  rahi's origin, its HTTP port admitting rahi's pods only; P-3
  `OrderedReady` for first bootstrap until hiqlite F-118 is repaired,
  `Parallel` afterwards; P-4 Statecraft's own rule is Statecraft's to
  amend and this spec does not depend on it. B-11's coherent export is
  approved held: it waits for a hiqlite release carrying the offline
  export, and its acceptance stays unexecuted until then. Not changed: no
  B-n, FR or AC text. The approval does not establish N=3 support; AC-3
  and AC-4 still need operator evidence on a named release, and the
  obligations of 040, 041, 042 and 032 AC-2 named above remain owed.

### Build decisions (2026-10-08)

- **D-2 (the back channel, B-1, B-2).** `rahi_idp::back_channel` is one
  process-wide setting, installed when a verb starts from `RAHI_RAUTHY_URL`
  (which must be `https`) and `RAHI_RAUTHY_CA` (a PEM bundle holding at
  least one certificate). With it installed, every client that reaches
  Rauthy is built from it: discovery, JWKS, the session client, the proxy,
  client bootstrap, native clients, revocation, the backup admin's session,
  `RauthyApi` (health, readiness, backup), preflight, and the secret read.
  It trusts only the mounted CA (`tls_certs_only`) and refuses plaintext
  (`https_only`). Without it, every client is the loopback client of 031,
  unchanged. Rejected: a field on `IdpConfig`, which would break the struct
  literals other specs' tests build; and `SSL_CERT_FILE`, which would
  replace the trust of every outbound call, S3 backups included.
- **D-3 (no dependency changes).** The workspace's `reqwest` now declares
  the `rustls` feature. hiqlite already enabled it through feature
  unification, so `Cargo.lock` is unchanged. `tower`, which `rahi-edge`
  already carried as a dev-dependency, is promoted to a normal dependency
  for `router::switching`; the lock lists dev-dependencies too, so it does
  not change either. No version moves, and the summary's "changes no
  dependency" holds.
- **D-4 (remote startup and readiness, B-4 to B-6).** `RAHI_RAUTHY_MODE=remote`
  binds the listener with only the chassis's own routes (the probes,
  `/metrics`, `/binding`). It then composes identity in the background:
  discovery waits up to 10 s per attempt, with backoff from 1 s to 15 s.
  When composition succeeds, the full router replaces the first one in place
  through `rahi_edge::router::switching`, with no restart. `/readyz` adds the
  check `identity`: an authenticated `GET /auth/v1/ready` through the
  internal Service must answer `200`, and the composition must be done.
  `/healthz` is unchanged and never consults Rauthy. A new startup probe,
  `/startupz`, checks the store and the chain head and nothing a readiness
  check names. A stop aborts a composition still retrying before the store
  shuts.
- **D-5 (the client bootstrap without a supervisor).** At N=1, `supervise`
  registers the cell's OIDC client and custodies its secret (021 B-5,
  038 B-3). A remote cell has no supervisor, so its background composition
  runs the same idempotent `custody_client` first. The secret falls back to
  the data volume when the key Secret is mounted read-only. `supervise`'s
  other two N=1 steps are Rauthy-side settings at N=3, carried in Rauthy's
  own StatefulSet: the API key's re-applied access (043 D-24) and the
  refresh-token lifetime (038 D-11).
- **D-6 (an https public URL).** Rauthy names its issuer with the scheme it
  listens on. A remote Rauthy listens on its native TLS, so its issuer is
  `https://<public host>/auth/v1/`. `serve` therefore refuses remote mode
  with an `http` public URL, which could never match and would retry
  forever.
- **D-7 (AC-2's evidence).** `tests/split.rs` mints a CA and a server
  certificate with `openssl`. It starts the Rauthy binary named by
  `RAHI_TEST_RAUTHY` alone, with `rauthy_env::standalone_tls`, and drives
  AC-2 against it. `live.yml` runs the whole suite with the pinned Rauthy
  and refuses skips, so AC-2 is executed there on every change. Locally it
  passed on 2026-10-08 against the patched Rauthy debug build.

- **D-8 (the split overlay and its validation, FR-001).** `deploy/n3-split`
  is its own kustomization rather than a patch of `deploy/k8s`, because
  the supervised base's shape (one StatefulSet holding both clusters,
  `Parallel` start) is what this layout replaces. `scripts/k8s-validate.sh`
  checks it as the split layout whenever the render's rahi config names
  `RAHI_RAUTHY_MODE: remote`. The run generates twelve fixtures, one per
  FR-001 rule plus B-2's plaintext URL, and each is refused by name. In
  remote mode, `rahi first-boot --export` also renders Rauthy's environment
  as the `rauthy-env` Secret from the same key set
  (`rauthy_env::standalone_secret`). The node id comes from the ordinal
  (`HQL_NODE_ID_FROM=k8s`), the peers from `RAHI_RAUTHY_HQL_NODES`, the
  trusted proxy from `RAHI_RAUTHY_TRUSTED_PROXIES`, and native TLS from
  `/tls`.
- **D-9 (2026-10-10, one key per `rauthy-env` entry).** `standalone_env`
  drops from the N=1 template every key an override sets, derived from the
  overrides themselves, plus `HQL_NODE_ID` and `COOKIE_MODE`, which are
  dropped with no replacement. The first build filtered a fixed list that
  missed the five keys `standalone_tls` sets, so the Secret carried the
  template's `LISTEN_SCHEME=http` beside the override's `https`; a
  duplicate mapping key leaves Rauthy's listener to the parser. The export
  test now asserts every key appears once. A fixed list was rejected
  because it fails silently the next time an override is added.

- **D-10 (2026-10-10, the migration client's policy, B-3, B-9).** The
  migrate Job is a rahi workload with the distinct `rahi-migrate` label.
  As 032 D-3 defines, `RAHI_STORE_CLIENT=true` selects `Store::connect`
  through `Booted::open_or_attach`; it contacts the peers' API addresses
  on 8300 and starts no Raft node. The split policy admits that label to
  rahi's API port only, keeping 8400 for rahi's replicas and both Rauthy
  hiqlite ports for Rauthy's pods. Relabelling the Job as `rahi` was
  rejected because it would also select it for replica Services and admit
  it to the Raft port. FR-001's validator requires the client's API rule
  and refuses fixtures removing it, opening its Raft access, or adding a
  foreign client beside an allowed selector. It enumerates every selector
  in a rule so a later allowed selector cannot hide an earlier foreign one.

### Decisions (2026-10-15)

- **D-11 (2026-10-15, the raft log's sync policy at N>1, B-8).** B-8 is
  silent on how a replica's raft log reaches its disk. hiqlite's owner
  decision D-4, adopted for the production cluster on 2026-10-11
  (Statecraft adoption register P-26 item 3) beside D-3, which B-8
  already carries, takes `LogSync::Immediate` for the SQLite groups. The
  pinned `0.15.0-patched.3` defaults to `ImmediateAsync`, under which a
  follower can acknowledge an entry it has not synced, count toward a
  quorum, and lose that entry in a crash. `rahi-store` now sets
  `wal_sync` to `Immediate` when its effective peer set has more than one
  node and leaves `ImmediateAsync` for a single voter, so 011's and 043's
  measured N=1 behavior does not move (a unit test pins both). Rauthy's
  StatefulSet is not covered: patched.3's `NodeConfig::from_env`, which
  Rauthy uses, hard-codes `ImmediateAsync` and reads no environment
  variable for it, so the Rauthy cluster gets D-4 only with a hiqlite
  release that reads one, a dependency move this spec's section 6 puts
  out of scope. Rejected: an environment switch on rahi's side, which
  would let a cluster run without D-4 by omission; and `Immediate` at
  N=1 too, which changes a complete spec's measured append cost for no
  quorum to protect.
- **D-12 (2026-10-15, the source of Rauthy's applied log id, B-12).** The
  Status entry below left B-12 waiting on "a decision on its source".
  Measured against the pinned sources, there is none rahi can read: (a)
  the file Rauthy's `POST /backup` produces is hiqlite's `create_backup`
  output, which writes `StateMachineData::default()` into the copy's
  `_metadata` before naming it, so the archived snapshot carries no
  applied log id; (b) the pinned patched Rauthy exposes no route that
  returns its raft metrics; and (c) Rauthy's hiqlite API port, where
  hiqlite serves its metrics, admits only Rauthy's pods under B-3. B-12
  therefore needs a hiqlite fork change that records the applied log id
  with each backup, which no hiqlite spec in `bartekus/hiqlite` yet
  specifies, and then a release carrying it. B-12 stays owed; nothing here writes a partial
  identity into the archive, because a manifest naming one cluster's log
  id beside nothing for the other reads as coherent when it is not.

### Decisions (2026-10-16)

- **D-13 (2026-10-16, the backup admin without a supervisor, B-10).**
  D-5 carried `supervise`'s client bootstrap into the remote composition
  and placed its two Rauthy-side settings in Rauthy's StatefulSet, but
  missed the step `supervise` runs before both: 037 B-1's passkey-only
  backup admin, which `ready_after_health` provisions. Running AC-3's
  procedure on the 0.7.0 image found it: on a fresh split cell, `rahi
  backup` on the leader was refused at `/auth/v1/oidc/authorize` because
  Rauthy held no such account, so B-10 could not take Rauthy's half. The
  remote composition now calls the same idempotent `ensure_backup_admin`
  through the back channel right after `custody_client`, and, as under
  `supervise`, an account that cannot be provisioned is reported on
  stderr rather than failing the composition, so readiness keeps meaning
  identity (B-6). Concurrent provisioning is not arbitrated: the
  StatefulSet's `OrderedReady` policy starts a replica only after the
  previous one is ready, which is after its composition, and every later
  start finds the account already passkey only. `split.rs` gains a test
  that composes a remote cell against a real Rauthy and takes a backup.
  Rejected: provisioning only on the store leader, which adds a
  leadership read to the composition for a race `OrderedReady` already
  excludes; and failing the composition, which would hold a cell unready
  over an account an operator can repair only through Rauthy's admin UI.

### Decisions (2026-10-31)

- **D-14 (2026-10-31, owner decision; `Parallel` from the first boot,
  P-3).** P-3 chose `OrderedReady` for first bootstrap until hiqlite F-118
  is repaired, and `Parallel` afterwards. AC-4's run on v0.7.1 found that
  under `OrderedReady` neither StatefulSet recovers from a full stop:
  scaled to 0 and back to 3, pod 0 starts alone, its hiqlite waits for a
  Raft leader that needs a quorum, pods 1 and 2 are never created because
  pod 0 never becomes ready, and the startup probe kills pod 0 every
  180 s. Rauthy and rahi both showed it. "Afterwards" also had no
  mechanism: Kubernetes refuses a change of `podManagementPolicy` on a
  live StatefulSet, and the only way across is deleting it with
  `--cascade=orphan` and applying it again, which is how the cell was
  recovered. Any full-cell restart reaches this state, including B-11's
  scale-to-0 export. The owner decided on 2026-10-31 to ship `Parallel` on
  both StatefulSets from the first boot. `scripts/k8s-validate.sh` refuses
  a split render where either is not `Parallel`, and a fixture setting
  Rauthy's back to `OrderedReady` must be refused.
  D-13 relied on `OrderedReady` to keep two replicas from provisioning the
  backup admin at once. Under `Parallel` that holds no longer, and an
  interleaving of two `ensure_backup_admin` runs can leave the account
  password-typed with a passkey this key set did not finish converting,
  which `ensure_backup_admin` then refuses as a conflict that only
  Rauthy's admin UI repairs. The remote composition now provisions it on
  node 1 only (`provisions_backup_admin`, unit-tested), and every other
  node says on stderr that it leaves it. The StatefulSet always recreates
  ordinal 0, which is node 1, so the account is provisioned once that node
  composes. The client registration and secret custody of D-5 stay on
  every node: a replica that loses the creation race fails that attempt,
  the composition retries it, and the retry reads the existing secret.
  Rejected: a store lease around provisioning, which needs the
  coordination tables a cell need not link (`Cell::migration_sets` is
  empty by default, 046 B-13); and keeping
  `OrderedReady` with a recovery runbook, which turns every full restart
  into an operator procedure.
- **D-15 (2026-10-31, owner decision; B-11 and B-12 move to spec 050).**
  B-11 waits on hiqlite's offline export entry point and B-12 on an
  applied log id recorded with each backup (D-12), and no hiqlite release
  carries either. The owner decided on 2026-10-31 to move both into a
  follow-up spec, so that this spec completes on what it can evidence.
  Spec 050 carries them as its B-1 and B-2 without change of requirement.
  B-11's and B-12's text stays here, marked moved, so the record shows
  what was asked.

- **D-16 (2026-11-01, AC-3, AC-4 and B-8's grace, evidenced).** Both
  operator checks ran on release v0.7.1 (rahi
  `sha256:cbbceea4e3f27fcc9422af48b1a09725d0f7deabf65d89ffd777e4321b77c3ac`,
  Rauthy `0.36.2-patched.3`) on the five-node
  Statecraft cluster; `docs/design/evidence/044-qualification/` holds the
  captures, timings and procedure. AC-3: every stream on Rauthy's port,
  captured at the rahi leader and at all three Rauthy pods through
  discovery, JWKS, token, admin and backup requests, is TLS 1.3 under
  Rauthy's native TLS with the mounted CA (P-1), and no capture holds
  plaintext HTTP. AC-4: a Rauthy outage made every rahi pod unready on
  `identity` and restarted none; each node was drained in turn with no PDB
  refusal; and both StatefulSets recovered from a full stop once D-14's
  `Parallel` applied. The drain was emulated per namespace (cordon, then
  eviction of this cell's pods only), because the cluster is shared; the
  eviction path is the one `kubectl drain` uses, so PDBs bound. The
  cluster has one zone, so zone spread went unexercised. B-8's grace: the
  measured single-node stop is 12 s for rahi and 20 s for Rauthy, every
  exit clean, so `terminationGracePeriodSeconds` stays 60 on both, which
  is above the measured maximum with 40 s of margin, and is no longer a
  placeholder. One observation is recorded, not resolved: in the `Parallel`
  rerun, one rahi replica took 043 B-7's terminal store exit (`raft
  stopped`) 11 s into its first boot after a full stop and was ready 15 s
  after the kubelet restarted it. B-4 is not at stake, since the exit is
  the store's and not Rauthy's, and this spec does not change 043 B-7. Its
  cause is undiagnosed.
- **D-17 (2027-01-01, correctness fix; the back channel's limits, B-1).**
  Every client toward Rauthy comes from one builder, and that builder set no
  limit, so a Rauthy that accepted a connection and sent nothing held the
  request for good. The builder now gives a connection 5 seconds to open
  (`CONNECT_LIMIT`) and ends a call when Rauthy is silent for 90 seconds
  (`IDLE_LIMIT`), before its answer or between two parts of it. It applies to
  the loopback and to the remote back channel. There is no limit on a whole
  answer, because the proxy relays bodies of any length and Rauthy's event
  stream, which stays open; that stream sends a keep-alive every 30 seconds
  by default, so 90 seconds is three of them. Three consequences: a
  deployment that raises Rauthy's `see_keep_alive` to 90 seconds or more has
  its event stream ended and opened again by the browser; a request body
  that takes longer than 90 seconds to send through the proxy is ended; and a
  reader that pauses for more than 90 seconds and then goes on has its answer
  ended, because the silence is counted while nobody reads.
  Clients that already set a limit of their own keep it. Spec 021 B-2's
  relay is otherwise unchanged.

### Status (2026-11-01)

Complete. AC-1 and AC-2 were verified with the overlay and the remote
identity (status of 2026-10-10 below), AC-3 and AC-4 by D-16 on v0.7.1,
and B-8's grace is measured. B-11 and B-12 moved to spec 050 (D-15). The
obligations of 040, 041, 042 and 032 AC-2 that D-1 names stay with those
specs.

### Status (2026-10-10)

The remote identity landed first (#136, with D-9's fix in #137); the
overlay and its validation land after it, in their own change.

Built and verified here: B-1, B-2 (D-2, D-6), B-3 and B-7 to B-9 in the
overlay with FR-001's validation and negative fixtures (AC-1), B-4 to B-6
(D-4, D-5), and AC-2 against a real patched Rauthy over native TLS (D-7).
B-10's backup reaches Rauthy through `rauthy-internal`, and the README
states the two-instant skew. This spec stays `in-progress` for what no
session can close here:

- **AC-3 and AC-4** are operator checks on a named release and a real
  three-node cluster. Neither has run.
- **B-8's grace** is a placeholder of 60 s on both StatefulSets until AC-4
  measures a single-node stop at N=3.
- **B-11** is held by D-1 until a hiqlite release carries the offline
  export.
- **B-12** is owed. The cell archive does not yet name both images and both
  clusters' applied log ids. Rauthy's applied log id is not exposed to rahi
  by any route its backup uses, so this needs a decision on its source.

## Verification

These commands are the acceptance gate. AC-3 and AC-4 are operator
evidence on a named release, recorded by D-16, and are not run here.

```verify:cli
scripts/k8s-validate.sh
cargo test -p rahi-cli --locked --test split
cargo test -p rahi-idp --locked --lib back_channel
```
