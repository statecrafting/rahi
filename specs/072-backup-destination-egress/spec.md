---
id: "072-backup-destination-egress"
title: "A backup to a bucket asks the manifest's egress ceiling first"
status: draft
kind: feature
domain: ops
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: pending
risk: medium
wave: 3
depends_on:
  - "015-kernel-manifest-and-adjudication"
  - "030-operational-verbs"
  - "032-cluster-topology"
  - "036-manifest-and-schema-evolution"
extends:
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

The S3 destination in `crates/rahi-ops/src/backup.rs`, the `backup` verb in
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

## 7. Open question for ratification

On upgrade, a cell that uploads and does not declare the host stops producing
off-site backups until it adds the grant. The owner chooses:

- **(a) Refuse from the first release.** B-1 as written. The nightly job fails
  and the release note leads with it. Recommended if every deployed cell can
  be given its grant before it upgrades.
- **(b) Warn for one release.** The verb uploads, prints the missing grant and
  records it, and the next release refuses.

Approval of this draft unchanged selects (a).

## 8. Resolved decisions

None yet.

## Verification

```verify:cli
cargo test -p rahi-ops --locked --test backup
cargo test -p rahi-ops --locked --lib
cargo test -p rahi-cli --locked --test cli
```
