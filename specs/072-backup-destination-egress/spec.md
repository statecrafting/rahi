---
id: "072-backup-destination-egress"
title: "A backup to a bucket asks the manifest's egress ceiling first"
status: approved
kind: feature
domain: ops
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: complete
risk: medium
wave: 3
depends_on:
  - "015-kernel-manifest-and-adjudication"
  - "030-operational-verbs"
  - "032-cluster-topology"
  - "036-manifest-and-schema-evolution"
establishes:
  - "crates/rahi-ops/src/backup_egress.rs"
  - "crates/rahi-cli/tests/backup_egress.rs"
extends:
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/backup.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/backup.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
summary: >
  `rahi backup --to s3://` uploads to the endpoint its environment names and
  asks nothing of the manifest, so a cell can send its archive to a host its
  declared egress ceiling does not list. This spec makes the verb ask the
  kernel for the exact host it will contact, under the service `rahi-backup`,
  before it takes any snapshot. A refusal is a decision in the ledger and
  exit 1. Preflight reports the missing grant beforehand.
---

# 072: A backup to a bucket asks the egress ceiling first

## 1. Purpose

The manifest declares which hosts a cell may reach, and the kernel refuses the
rest (constitution X). `rahi backup --to s3://` is an outbound call the
chassis itself makes, and today it does not ask. The manifest is therefore not
a full list of where a cell sends data. This spec closes that difference for
the one verb that uploads.

## 2. Territory

The check itself in `crates/rahi-ops/src/backup_egress.rs`, the S3 destination
in `crates/rahi-ops/src/backup.rs`, the `backup` verb in
`crates/rahi-cli/src/lib.rs`, a preflight check, and the operator's text in
`deploy/README.md`. A directory destination is not affected. The kernel and
the manifest schema do not change: `http.egress` and `Governed<Egress>` exist.

## 3. Behavior

- **B-1 (ask before the work).** For an `s3://` destination, `rahi backup`
  MUST obtain a permit for `http.egress` on the destination host before it
  takes the app's or rauthy's snapshot. Without a permit it takes no
  snapshot, writes no archive and contacts neither rauthy nor the bucket.
- **B-2 (the host asked about is the host contacted).** With path-style
  addressing the host is the endpoint's. Without it the host is
  `<bucket>.<endpoint host>`. The port is not part of the question. One
  function MUST give the host to both the check and the message.
- **B-3 (who asks).** The request names the service `rahi-backup` and the
  actor `system:backup`. A cell grants it as it grants any service:

  ```toml
  [resources]
  egress = ["fsn1.your-objectstorage.com"]

  [[capabilities]]
  id = "backup-egress"
  kind = "http.egress"
  resource = "fsn1.your-objectstorage.com"

  [services.rahi-backup]
  capabilities = ["backup-egress"]
  ```

- **B-4 (a refusal is recorded).** A refusal MUST be in the ledger before the
  verb exits. The verb waits for the append within a bound, exits 1, and
  prints the decision's id, the host, the service and the lines to add. If the
  append does not finish in time the verb says so and still exits 1.
- **B-5 (an unadopted manifest).** When the chain's current manifest is not
  this binary's, an `s3://` backup is refused as stale (exit 2) with the
  command that adopts it, as `serve` is. A backup to a directory still runs,
  so an operator can take one before the deploy step.
  The nightly job also reads exit 2 as "this pod is a follower" (032 B-5); it
  then finds no leader and fails, and the verb's own message is in its log.
- **B-6 (told beforehand).** Preflight MUST report `backup_egress`. It passes
  when no `RAHI_BACKUP_S3_ENDPOINT` is set or the host is granted, and
  otherwise warns. Without path-style addressing the bucket is not known to
  preflight; it then warns unless a grant covers names under the endpoint
  host, and says which name the verb will ask about.

## 4. Functional requirements

- **FR-001.** The host function is pure and tested for both addressing styles,
  an endpoint with a port, and an endpoint that is an IP address.
- **FR-002.** The check runs through `Governed<Egress>::permit`; no second
  copy of the matching rule.
- **FR-003.** `deploy/README.md` shows the grant of B-3 beside the `rahi-s3`
  Secret, and says that adding it changes the manifest's hash, so the deploy
  step must run (`rahi migrate --adopt-manifest`).

## 5. Acceptance criteria

- **AC-1.** With no grant, `backup --to s3://` exits 1, a stand-in rauthy and
  a stand-in bucket receive no request, and the ledger holds one denial with
  the service, the actor and the host.
- **AC-2.** With the grant, the same command uploads one archive.
- **AC-3.** With a grant for the endpoint host only and path-style off, the
  verb is refused and names `<bucket>.<endpoint host>`.
- **AC-4.** `backup --to <dir>` gives the same result as before in each case.

## 6. Out of scope

- hiqlite's own S3 backup setting, which no verb or variable turns on today.
- Rauthy's outbound calls, which its own configuration governs.
- Whether the client follows a redirect to another host.
- The backup schedule and the bucket's retention (032).

## 7. Resolved decisions

- **D-1 (2026-12-27, owner decision).** A destination the manifest does not
  grant is refused from the first release that carries this spec. A cell that
  uploads and has no grant stops producing off-site backups on upgrade until
  it adds one, so the release note leads with B-3's lines, and preflight warns
  (B-6). Rejected: one release that only warns.
- **D-2 (2026-12-30, build session; reads B-4).** The verb's kernel mints its
  decision ids under the replica's node id plus 1,000,000. An id names the
  chain head its kernel booted on, the node and a counter (035 B-6), and the
  verb runs beside the replica's `serve`, often on the same head. Under one
  node id both would mint the same first id, and the chain keeps one record
  per id, so one of the two refusals would be lost. Two refused backups on
  one replica and one head still share an id; when they name different hosts
  the chain keeps the first, and the second verb says that its refusal could
  not be confirmed. The verb looks the refusal up in the chain before it says
  that it is there. Rejected: a random part, which 035 B-6 excludes.
- **D-3 (2026-12-30, build session; reads FR-002).** `Governed` refuses to be
  built for a service the manifest does not declare, and that failure is not
  a decision. A manifest with no `rahi-backup` service is the common case
  before the grant, and B-4 wants it in the ledger. For it the verb hands the
  same request to `Kernel::admit`, which is what `Governed<Egress>::permit`
  calls. The matching rule still has one copy, the gate's.
- **D-4 (2026-12-30, build session; reads B-2).** The host is read from the
  address the S3 client builds, `<scheme>://<bucket>.<endpoint host>`, parsed
  as the client parses it, so a bucket name that changes the address changes
  the question too. An endpoint that is an IP address cannot carry a bucket
  in front of it; the verb says that it needs path-style addressing and exits
  3. An IPv6 address is asked about without its brackets. Every setting of an
  upload is read before the node is opened, so a missing one is reported
  before any work instead of after both snapshots.
- **D-5 (2026-12-30, build session; reads B-1).** The question is the verb's.
  `rahi_ops::backup::run` keeps its signature, and a program that calls it
  with a bucket calls `rahi_ops::backup_egress::authorize` first.

## Verification

```verify:cli
cargo test -p rahi-ops --locked --test backup
cargo test -p rahi-ops --locked --lib
cargo test -p rahi-cli --locked --test backup_egress
cargo test -p rahi-cli --locked --test cli
```
