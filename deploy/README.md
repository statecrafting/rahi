# Deploying a cell on Kubernetes

The manifests under `deploy/k8s/` are the operator's runbook made
executable (spec 032). They deploy one cell: a StatefulSet whose every pod
runs the supervisor of spec 031 (rauthy and the app in one container), owns
one volume, and carries both Raft clusters. `deploy/n3/` is the documented
patch that sets three replicas. `scripts/k8s-validate.sh` renders both and
holds them to the chassis's port and volume contract; CI runs it.

The first target is a Hetzner Kubernetes cluster with Hetzner object
storage as the S3 endpoint. Kubernetes 1.28 or later: the pod ordinal
reaches the container through the `apps.kubernetes.io/pod-index` label.

No image is published yet. The manifests name
`ghcr.io/statecrafting/rahi:0.1.0`, which is what `image.yml` pushes when
the `v0.1.0` tag is pushed (spec 039 B-3): the version only, both
architectures, and never `latest`. Until that tag exists, build the image
from `docker/Dockerfile`, push it where your cluster can pull it, and
substitute its name and tag (`kustomize edit set image`).

A cell in another repository does not copy this recipe. It builds on
`ghcr.io/statecrafting/rahi-runtime:<version>`, which carries the pinned
rauthy, the non-root user, `/data`, and the entrypoint, and adds its own
binary at `/usr/local/bin/rahi` and its page at
`/usr/local/share/rahi/static` (spec 039 B-4). `scripts/k8s-validate.sh`
refuses a render that names `:latest` or a cell image outside
`ghcr.io/statecrafting/`.

## What is in the tree

| File | What it declares |
|---|---|
| `k8s/configmap.yaml` | the cell's environment: `RAHI_PUBLIC_URL`, the trusted hop, the listeners, the peer lists |
| `k8s/statefulset.yaml` | one container per pod, `volumeClaimTemplates` for `/data`, the keys mounted read-only at `/data/keys`, the probes |
| `k8s/service.yaml` | the headless Service that names the pods (`rahi-<n>.rahi-hl`) and the ClusterIP Service the Ingress reaches |
| `k8s/ingress.yaml` | TLS termination, `/metrics` and `/binding` closed at the edge |
| `k8s/migrate-job.yaml` | the Job that runs a new image's `migrate --adopt-manifest` before a rollout (spec 036 B-3) |
| `k8s/backup-cronjob.yaml` | the nightly `rahi backup --to s3://` inside the one replica, with the RBAC it needs |
| `k8s/servicemonitor.yaml` | the in-cluster scrape of `/metrics` |
| `k8s/secret.example.yaml` | the shape of `rahi-keys` and `rahi-s3`, which the operator custodies and applies by hand |
| `n3/` | the three-replica patch: peers, replicas, anti-affinity, the entrypoint wrapper, and the backup job that finds the leader (co-located, unqualified) |
| `n3-split/` | the split N=3 layout of spec 044: rahi and rauthy as two StatefulSets, `rauthy-internal`, NetworkPolicies, PodDisruptionBudgets, the migration Job (unqualified) |

## Choose N before the first rollout

At N=1 nothing about the chassis changes: one pod, one volume, both
clusters single-voter, the image's own entrypoint. At N=3 every replica is
identical and each knows its two peers by stable pod DNS. The peer lists
are Raft membership, and hiqlite reads them at the node's first start, so
choose the topology before the first rollout: `deploy/k8s` for one
replica, `deploy/n3-split` for three (spec 044; `deploy/n3`, the co-located
overlay, is kept and unqualified). Growing a running N=1 cell to three is
not a procedure this repository has recorded.

### The split N=3 layout (spec 044)

`deploy/n3-split` is one namespace with two StatefulSets of three replicas
each, `rahi` and `rauthy`, one hiqlite node per pod. **It is not
qualified.** N=3 support follows only from recorded operator evidence on a
named release (044 AC-3, AC-4), which has not been taken. What replaces
each property the single container gave for free:

- **Routing (B-1, B-2).** Rahi reaches Rauthy only at
  `https://rauthy-internal.<namespace>.svc.cluster.local:8443`, a ClusterIP
  Service, over Rauthy's native TLS. Rahi verifies the certificate against
  the CA mounted from the `rauthy-ca` Secret and trusts nothing else on that
  path. `RAHI_RAUTHY_MODE=remote`, `RAHI_RAUTHY_URL` and `RAHI_RAUTHY_CA` say
  so; an `http` URL or a missing CA refuses the start. Users reach Rauthy
  only through rahi's `/auth` proxy, on rahi's origin (P-2), so the public
  URL is `https`.
- **Access (B-3).** NetworkPolicies admit Rauthy's HTTPS port from rahi's
  pods only, each hiqlite cluster's ports (rauthy 8100/8200, rahi
  8300/8400) from its own pods only, and rahi's HTTP port from anywhere in
  the cluster. NetworkPolicy is access control, not encryption: hiqlite's
  traffic inside each StatefulSet is not encrypted by this layout
  (proposal D-5, open).
- **Die-together, replaced (B-4 to B-6).** Rahi starts without Rauthy. Its
  liveness probe is `/healthz` and its startup probe is `/startupz` (the
  store and the chain), and neither consults Rauthy. `/readyz` is `503`
  with `component: identity` until an authenticated
  `GET /auth/v1/ready` through `rauthy-internal` answers and identity is
  composed, and again whenever Rauthy goes away. A Rauthy outage makes rahi
  unready and restarts nothing. Identity is composed in the background,
  with the OIDC client registered and its secret custodied on rahi's data
  volume, and replaces the probes-only router without a restart.
- **Peer discovery (B-7).** `rahi-hl` and `rauthy-hl` publish not-ready
  addresses, so an unready pod stays addressable to its raft peers. The
  client-facing `rahi` and `rauthy-internal` Services honor readiness.
- **Disruption and storage (B-8).** One PodDisruptionBudget of
  `maxUnavailable: 1` per StatefulSet, required anti-affinity across nodes,
  zone spread when the cluster has zones, one `ReadWriteOnce` claim per
  replica, node id equal to the ordinal plus one (Rauthy reads it as
  `HQL_NODE_ID_FROM=k8s`), and Rauthy's cache on disk.
  `podManagementPolicy: Parallel` on both from the first boot (D-14): under
  `OrderedReady` a full stop of either set never recovered, because pod 0
  waits for a Raft quorum its peers are never created to give it, and the
  policy cannot be changed on a live StatefulSet. Only node 1 provisions
  the backup admin, so parallel starts never provision it twice.
  `terminationGracePeriodSeconds` is 60 on both, set from AC-4's measured
  single-node stop at N=3 (rahi 12 s, Rauthy 20 s) plus margin.
- **Migrations (B-9).** The `rahi-migrate` Job runs `rahi migrate
  --adopt-manifest` (manifest adoption, migrations and the epoch) before the
  rahi StatefulSet rolls, as in the co-located layout.

Before the first rollout, render the two Secrets from one key set and
create the TLS pair:

```sh
RAHI_RAUTHY_MODE=remote RAHI_PUBLIC_URL=https://cell.example.com \
RAHI_RAUTHY_HQL_NODES="1 rauthy-0.rauthy-hl:8100 rauthy-0.rauthy-hl:8200;2 rauthy-1.rauthy-hl:8100 rauthy-1.rauthy-hl:8200;3 rauthy-2.rauthy-hl:8100 rauthy-2.rauthy-hl:8200" \
RAHI_RAUTHY_TRUSTED_PROXIES=<the pod network CIDR> \
rahi first-boot --export > secrets.yaml   # rahi-keys and rauthy-env
kubectl -n rahi apply -f secrets.yaml
kubectl -n rahi create secret tls rauthy-tls --cert=rauthy.crt --key=rauthy.key
kubectl -n rahi create secret generic rauthy-ca --from-file=ca.pem
```

The certificate in `rauthy-tls` names
`rauthy-internal.rahi.svc.cluster.local` and is signed by the CA in
`rauthy-ca`.

The namespace `rahi` appears in three places that kustomize does not keep
in step: the kustomization's `namespace:`, `RAHI_RAUTHY_URL` in
`configmap.yaml`, and that certificate's name. A cell in another namespace
changes all three together; changing only the first leaves rahi unready,
because its back channel names a Service that does not exist.

**Backups (B-10 to B-12).** The scheduled backup is the same verb against
the rahi leader. It reaches Rauthy's backup through `rauthy-internal`.
Under the split it is two snapshots taken at two instants, one per cluster,
and the skew between them is part of the recovery point: a restore can hold
Rauthy state up to that skew older or newer than the app's. A backup that
must be coherent across both clusters (a migration out of a split cell, an
offline DR archive) needs both StatefulSets scaled to 0 and an offline
export of both volumes. That entry point is not in any published hiqlite
release, so B-11 is held until one is adopted. The cell archive does not
yet name both images and both clusters' applied log ids (B-12); that is
owed.

## Keys: one Secret, custodied once

All key material is one Secret mounted read-only at `/data/keys` on every
replica. First boot detects the mounted keys and generates nothing, which
is how three pods share one ledger key, one session key, one backup key,
and one rauthy admin. Mint the set once, anywhere the image runs:

```sh
docker run --rm --entrypoint rahi -e RAHI_PUBLIC_URL=https://cell.example.com \
  ghcr.io/statecrafting/rahi:0.1.0 first-boot --export > rahi-keys.yaml
```

`--entrypoint rahi` is load bearing. The image's entry point is
`entrypoint.sh`, which takes no arguments and runs `first-boot`,
`migrate --adopt-manifest`, `exec supervise`; without the override the arguments are discarded and the
command starts a cell instead of rendering a Secret (spec 037 D-6).
`RAHI_PUBLIC_URL` is load bearing too: the backup admin's passkey in the set
is minted for that origin's WebAuthn relying party, and a Secret minted for
one origin does not authenticate against another.

The document is a complete `Secret` named `rahi-keys` (the shape is in
`k8s/secret.example.yaml`). It holds every key of the deployment,
including rauthy's bootstrap admin password: custody it as you would a
root credential, and keep it where a restore can find it. Apply it before
the StatefulSet.

The S3 credentials are a second Secret, `rahi-s3`, whose keys are the
`RAHI_BACKUP_S3_*` variables of `rahi backup`. The StatefulSet loads it
when present, because the backup verb runs inside the pod.

**The cell's manifest must grant the bucket's host** (spec 072). `rahi backup
--to s3://` asks the egress ceiling before it takes a snapshot, and without
the grant it exits 1, uploads nothing and records the refusal in the ledger.
For the endpoint `https://fsn1.your-objectstorage.com` with
`RAHI_BACKUP_S3_PATH_STYLE=true`, add:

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

If the manifest already has a `[resources]` table, add the host to its
`egress` list. The port is not part of the host. Without path-style addressing
the host is `<bucket>.<endpoint host>`: grant that name, or
`*.<endpoint host>`. The grant changes the manifest's hash, so the deploy step
must run (`rahi migrate --adopt-manifest`); until it has, a backup to a bucket
exits 2 and names that command, and a backup to a directory still runs.
`rahi preflight` warns under `backup_egress` when the grant is missing.

## Rollout

```sh
kubectl create namespace rahi
kubectl -n rahi apply -f rahi-keys.yaml
kubectl -n rahi apply -f rahi-s3.yaml            # your copy of the example
kubectl apply -k deploy/k8s                      # or deploy/n3
kubectl -n rahi rollout status statefulset/rahi
```

Set `RAHI_PUBLIC_URL` and the Ingress host to your origin first (a
kustomize patch on the ConfigMap and the Ingress, or edit the files in a
copy). TLS terminates at the Ingress; the cell sees one trusted hop
(`RAHI_TRUSTED_PROXY_HOPS=1`) and derives its issuer from the `https`
public URL.

The pods start in parallel, because a Raft cluster needs its peers up to
elect. The startup probe allows ten minutes on `/readyz` for a whole start:
the migrations, the ledger's verification, and the two elections (rauthy's
cluster and the app's). A start that exits is restarted without waiting for
it. Readiness stays on `/readyz` and liveness on `/healthz`.

A pod whose store cannot open yet says so in its log, after ten seconds and
then every thirty (spec 076):

```
rahi-store: after 10 s node 2 is still starting: it replays its own log or waits for the other nodes. The other nodes configured: node 1 (raft ..., api ...), node 3 (raft ..., api ...)
```

It lists the peers as configured and does not know which one is missing. Check
that the other pods run, that these addresses are theirs, and that no
NetworkPolicy closes the two ports between them. A cluster that has
formed needs a majority of its pods; one that forms for the first time can need
all of them. The line `waits no longer` ends the wait.
A pod that waits longer than its startup probe allows is restarted and waits
again.

## Migrations are a Job, run once, before the rollout

At N=1 a container start is the deployment and the image's entrypoint runs
`rahi migrate --adopt-manifest` before `supervise`. At N=3 the entrypoint's
migrate step is wrapped so a follower's refusal (exit 2) does not stop the
pod: on a fresh cluster the leader applies the migrations and the followers
carry on.

A stop that arrives during `first-boot` or `migrate` is honoured (spec 031
D-11): first boot finishes, `migrate` closes its store, and nothing starts
after it. A deployment that runs an entry script of its own, instead of the
image's, needs the same lines: a shell that is PID 1 drops a SIGTERM it does
not handle, and the kill that follows leaves a store the next start refuses.

`--adopt-manifest` is spec 036 B-3: the same step that moves the schema
moves the ceiling. When the image's manifest differs from the one the chain
currently names, the step appends a `manifest.transition` record and prints
the grants added and removed; when they are the same it appends nothing and
says so. Without it a changed manifest meets `serve` as exit 2 naming this
command, because `Kernel::boot` checks the booted manifest against the
chain's current one (036 B-4).

A stop during `migrate` keeps the migrations that are done and leaves the rest
to the next start. It cannot interrupt one SQL statement: `migrate` waits for
it and says `stop: the store is still closing` (spec 048 D-10). A statement
that outlasts the pod's `terminationGracePeriodSeconds` ends in a kill, and the
next start then refuses the store until it is repaired (spec 048 B-8). Split
such a migration, or raise the grace for that rollout.

For every rollout after the first, run the migrations before rolling the
image, with the image that carries them:

```sh
kustomize edit set image ghcr.io/statecrafting/rahi=ghcr.io/statecrafting/rahi:<new version>
kubectl -n rahi delete job rahi-migrate --ignore-not-found
kubectl apply -k deploy/n3 --selector app.kubernetes.io/name=rahi-migrate
kubectl -n rahi wait --for=condition=complete job/rahi-migrate --timeout=300s
kubectl apply -k deploy/n3
kubectl -n rahi rollout status statefulset/rahi
```

The Job runs `rahi migrate --adopt-manifest` with
`RAHI_STORE_CLIENT=true`: a pure client of the peers in `RAHI_HIQ_NODES`, no
volume, no node of its own. hiqlite routes the migration to the leader and
Raft replicates it to every replica, so a new pod finds the store current
when its `serve` checks.

One transition per deploy, appended here, before the rollout (036 B-10).
When every migration of the deploy is declared additive, replicas still
running the old image keep serving and keep stamping the old manifest hash on
their decisions. Across any other migration they stop serving as soon as it is
applied (spec 075): each answers 503 on every route except `/healthz`,
`/startupz`, `/readyz` and `/metrics`, `/readyz` says `schema_ahead`, and the
log names the migration. They stay up and keep voting, so the Job can finish,
and the cell answers again when the first replaced replica is ready. Plan that
deploy for a quiet hour, and run `kubectl apply -k deploy/n3` as soon as the
Job completes. In both cases a replica that **restarts** on the old
image after the Job has run refuses to boot (exit 2) rather than adjudicate
under a ceiling the chain no longer names. Rolling back the image is the
same command run with the old image: migration 2 stays applied, and an older
binary may serve a store ahead of it only across migrations the cell
declared additive (036 B-8). None of this reaches a binary built before spec
036, which carries no such check; and one built before spec 075 asks only
when it starts, so while it runs it keeps serving across any migration.

### The deployment epoch (spec 041)

After its migrations and any transition, the same step records which
deployment the chain now serves under: a `deployment.epoch` record naming
the current manifest, the binary it measured (its own executable, which is
the image being deployed), the image it was told (`RAHI_ARTIFACT_IMAGE`),
and the rollout's references (`RAHI_DEPLOYMENT_REFS`, one JSON object with
optional `build`, `deployment` and `authority` members, each `{type,
digest, id?}`). It appends one epoch only when one of those changed, and
prints `epoch: appended epoch n (deploy) as <hash>` or `epoch: the chain is
at epoch n (<hash>); nothing appended`. A malformed `RAHI_DEPLOYMENT_REFS` stops the
step before it appends anything; a missing reference never does. Nothing
the references name is fetched or judged: an epoch is an observation, not a
permission.

Each replica reads its epoch once at boot and reports it on `/binding`
(`epoch.ref`, `epoch.match`), on `rahi_binding_epoch`, and on
`rahi_binding_mismatch{kind}` for `binary`, `image` and `manifest`. A
replica that differs from its epoch boots anyway and logs one warning line
naming both values. Every denial it writes names `epoch`, `epoch_number`
and `instance`.

After a restore, the next deploy step appends an epoch with `cause:
restore`, so the head moves before any replica mints an id. At N=1 the
entrypoint guarantees that ordering. **At N=3 run the Job before starting
the replicas on a restored volume**; a replica that starts first serves
under the archived epoch and can re-mint ids the discarded timeline used.

`rahi ledger verify` and `rahi ledger export <path>` run beside a serving
replica (`kubectl exec`), or from a Job as store clients, without stopping
anything. The export writes `<path>.coverage.json` stating what it does not
contain.

## Backups go to S3 from the leader

`k8s/backup-cronjob.yaml` runs nightly. With one replica the job is a single
`kubectl exec` that runs `rahi backup --to s3://<bucket>/<app>/` inside
`rahi-0`, and it ends with that command's own exit code. The verb attaches to
the pod's running node (it never starts a second one against the locked
volume), builds one archive from that replica's snapshot, its rauthy, and
its keys, and uploads it.

With three replicas only the leader can make the backup, so `deploy/n3`
patches the job into a loop that asks the pods in ordinal order. On a follower
the verb exits 2 and the job moves to the next pod; the leader's run exits 0
and ends the job.

**The job's image may run commands inside the cell's pods, so choose one you
trust.** With one replica it is the Kubernetes project's own `kubectl`, pinned
by digest. The loop needs a shell, which that image does not have, so
`deploy/n3` names a community image, `alpine/kubectl`, pinned by digest and not
audited here; put your own in `n3/backup-cronjob.yaml` if you prefer. Keep the
minor version of either within one of your cluster's. The job's Role reaches
only the cell's own pods; replace the Role together with the CronJob.

Judge a backup by the bucket, not by the job's status: check that a recent
archive is there. A CronJob applied from a copy of this file older than spec
032 D-5 can report success without a backup, so apply the current one.

Change the target in the CronJob's `RAHI_BACKUP_TARGET`. Retention is the
bucket's lifecycle rule, not the chassis's. A restore is spec 030's
`rahi restore <archive>` on a fresh volume before the first start, and it
is single-shot: the archive's keys are the cell's keys, so `rahi-keys`
must be the same set the archive carries.

Both halves of an archive are now taken through the systems that own them,
and both gaps that stood here are closed (spec 037).

**rauthy's half.** Its backup routes take an admin session with MFA
satisfied and refuse an API key, and `ADMIN_FORCE_MFA` is one instance-wide
setting this chassis never turns off. So the deployment carries a dedicated
rauthy admin of its own whose only credential is a passkey: the private key
is minted into the key set at first boot, `supervise` registers its public
half with rauthy on the first start and converts the account to passkey
only, and `rahi backup` completes rauthy's WebAuthn assertion from that
custodied key. The account holds no password, so nothing behind the verb
can expire. A key set minted before this existed holds no
`backup_passkey.json`, and both `supervise` and `backup` say so by name.

**The restore hand-off.** `rahi restore` still places rauthy's snapshot
under `/data/restore/rauthy/` and names it in the marker. The next
supervised start hands that file to rauthy's own hiqlite restore, waits for
rauthy's health, and records the application in the marker; every later
start passes nothing. The app never opens rauthy's directory. A restored
cell therefore comes back with its users, and every `sub` in the app's rows
resolves to the person it did before.

**What a backup is, and is not.** Each snapshot is taken for the backup
that asked for it. hiqlite ignores a backup request within sixty seconds of
the one before and answers it as success anyway, so both halves wait that
window out before triggering and accept only a snapshot stamped at or after
their own trigger; a deadline that cannot outlast the window is an error,
never a stale file reported as fresh. The default deadline is 120 seconds
per store, which is why a backup taken soon after another can take a minute.

The two stores are still two stores. Each half is fresh as of its own
trigger, and nothing makes the pair a coordinated instant: the app's
snapshot and rauthy's are taken seconds apart, and no claim of a common
evidence head across them is supported by this mechanism.

**hiqlite's own backup at 02:30.** Apart from `rahi backup`, hiqlite takes a
snapshot of the app's store every night at 02:30 local time (UTC in the
image) and keeps it on the volume. It is in the clear, without keys and
without Rauthy's half, so it does not replace an archive. It rebuilds the
database file with `VACUUM` first, on every replica at the same log entry, and
until that ends writes and `query_consistent` wait; local reads go on. On a
large store the wait can be long: hiqlite answers a write with a timeout after
30 seconds on the leader, and such a write may still be applied. The volume
needs free space for the rebuild and for the snapshot. This is read from
hiqlite 0.17.0's source; it has not been measured on a large store.

**What has been exercised, and where.** `apps/hello-cell/tests/e2e.rs` backs
a live cell up against a real rauthy, restores into a fresh volume, boots it
with identity on the same ports, and asserts the original `sub`, the note
behind that principal's session, and the same ledger head; it also restarts
a cell without a restore and asserts the session renews and the head is
unchanged. `.github/workflows/live.yml` runs it against the rauthy release
`docker/Dockerfile` pins, with `RAHI_REQUIRE_RAUTHY=1` so a missing rauthy
fails the run rather than skipping it. That workflow is advisory today and
is not a required check.

All of it is N=1. Restore at N=3 is deferred (spec 037 D-2): hiqlite
restores on node 1 and makes the other nodes delete their data and rejoin,
and that path has not been exercised. Do not promise unattended recovery of
a three-replica cell.

## Upgrading to 0.9.0: a fresh volume (spec 053)

0.9.0 runs upstream hiqlite 0.17.0 and upstream Rauthy
`ghcr.io/sebadob/rauthy:0.38.2`, in place of the patched builds 0.4.0 to
0.8.x carried; 0.11.0 moved the pin to `0.38.4` (053 D-30), pinned by digest
in both Dockerfiles and in `n3-split/rauthy.yaml`. hiqlite 0.17.0 and Rauthy 0.38 cannot read the stores those
releases wrote, and no crossing exists (spec 053 B-11, D-13). So:

- **0.9.0 starts only on a fresh volume.** Every entry point (`supervise`,
  `serve`, `first-boot`, `migrate`, `backup`, `restore`, `ledger`) refuses a
  volume an earlier release wrote, with exit `2` and a message naming spec
  053, before it opens either store or starts Rauthy, and leaves the volume
  exactly as found. The first 0.9.0 start writes `<data>/upstream-era`; a
  volume holding an app store, a Rauthy store, 043's fence or 043's
  transition record without that mark is the refused one (053 B-10).
- **An archive an earlier release wrote is refused** by `restore` with exit
  `2`, before the volume is touched.
- **`rahi upgrade-cache` is retired** (053 B-12): it answers exit `2`.
  Run 0.3.x-to-0.4.0 crossings with 0.8.0, the last release that carries
  it.
- **The split N=3 cell (spec 044) starts on fresh claims** in both
  StatefulSets; neither hiqlite 0.17.0 nor Rauthy 0.38 supports a rolling
  upgrade from the patched builds (053 B-13).

To move a deployment, start a 0.9.0 cell on a new volume (or new claims)
and recreate its data there; keep the old release running on the old
volume until you have. Rauthy's users, clients and passkeys are not
carried: they are re-created on the new cell.

### Rauthy 0.38 and an unclean stop

Rauthy's readiness is its storage-aware `/auth/v1/health`, rendered with
`HEALTH_CHECK_DELAY=0s` so every answer is a real check (053 B-8); its
log syncs every write before acknowledging it (`HQL_LOG_SYNC=immediate`,
B-16). A refresh token renewed before its `nbf` (the earlier of `exp`
minus 150 s and 70 % of its lifetime) is answered `invalid_grant`.

hiqlite 0.17.0 leaves `<store>/state_machine/lock` when a process stops
without running its shutdown (`kill -9`, an out-of-memory kill, a power
loss). The next start refuses with exit `3`, naming the marker and spec 048
B-8 (053 B-14). With no process on the volume, move
`state_machine/db` and `state_machine/lock` aside and start again: the node
rebuilds its state machine from its own log. Or restore a backup.

## Upgrading a classic backup key (specs 056 and 063)

Backups are sealed to a post-quantum age key. A cell first booted before that
change holds a classic one: its `keys/backup.key` starts with
`AGE-SECRET-KEY-1`. The cell still starts, but `preflight` fails and `backup`
refuses until the key is replaced, so replace it right after the upgrade.

**Before you start, know what happens to older archives.** Every archive taken
before the re-key is sealed to the classic key. It can be restored only by a
pre-056 release that is given that key. The new key does not open it, and
nothing converts it. Keep the classic key for as long as you keep those
archives.

**When the key directory is on the volume,** run this once inside the running
container:

```sh
rahi backup rekey
```

It refuses while a backup is running, and changes nothing if Rauthy does not
answer. Otherwise it installs a new post-quantum key, moves the classic one to
`keys/backup.key.classic-pre-056`, takes a backup into `<data>/backups` and
opens that backup with the new key. Exit `0` means all of that worked. If it
was interrupted, or says that the backup failed, run it again.

Then copy `backup.key.classic-pre-056` offline and remove it from the volume.
Archives never carry it. Take the next `rahi backup --to s3://...` at once: the
bucket holds nothing sealed to the new key until then.

**When the keys are a mounted Secret,** the verb refuses, because it cannot
write there. Replace the key in the Secret:

1. Save the Secret's current `backup.key` offline.
2. Mint a new one: `rahi first-boot --export` prints a complete new key set.
   Take only its `backup.key` value, and discard the rest.
3. Put that value into the cell's Secret as `backup.key`. Change no other key.
4. Restart the pod, run `rahi preflight`, then take a backup and check that it
   is in the bucket.

## Token lifetimes and revocation

Spec 025 B-5, spec 038 and spec 043 B-6. As built:

- A browser session holds a cached assertion for fifteen minutes and then
  renews through rauthy, re-reading the user's roles. A user disabled in
  rauthy loses the session at the next renewal, so within fifteen minutes.
- A bearer access token is validated locally against rauthy's key set,
  never introspected. Its lifetime is the manifest's (038 B-4), at most
  86,400 seconds. The check refuses a token with no `iat`, with `exp`
  before `iat`, with `exp - iat` above 86,400 or above the manifest's
  lifetime, with an `iat` more than sixty seconds in the future, or with
  an `iat` at or before the revocation floor, and otherwise accepts it
  until `exp` plus sixty seconds of leeway.
- A revocation (a client revoking its own token, or an operator revoking a
  `jti` or a subject, 038 B-5) is a row in SQL, durable before the route
  answers and read on every bearer check. No row is ever deleted (043
  D-10): a revoked token is refused for the life of the volume, whatever
  the clock does afterwards, and the rows grow without bound, one per
  `jti` revocation and at most one per subject. The growth has not been
  measured; `rahi_revocation_rows{kind}` reports it at every boot.

## Denials at a stop

Spec 035 B-4 asks the deployment documentation to state what a decision id
in a `403` promises. As built:

- A denial answered with a decision id is in the chain unless one of four
  things happened. Three are counted by name on `/metrics`, and each writes
  one `ERROR rahi.decision` line to stderr naming the id and the cause:
  - the denial queue was full: `kernel_decisions_dropped_total`;
  - the append failed: `kernel_ledger_failures_total`;
  - the stop's drain bound expired first:
    `kernel_decisions_abandoned_total`, plus one `WARN rahi.decision` line
    naming how many were abandoned.
- The fourth cannot be counted. A process killed without a stop signal
  (SIGKILL, an out-of-memory kill, power loss) loses whatever its queue
  held, and nothing reports it.
- The drain is bounded. It is not a guarantee against process death or
  storage failure. On SIGTERM, `serve` lets in-flight requests finish, then
  gives the queue `RAHI_DENIAL_DRAIN_TIMEOUT_SECS` (default 5) before it
  shuts the store; what the store has not taken by then is abandoned and
  counted. If the supervisor stops waiting for `serve` first (forty
  seconds since spec 043, `SERVE_GRACE`, which open streams and slow
  connections can use up), the records still owed are counted as abandoned
  as the process ends, and the stop is recorded as unconfirmed.
- An id names one denial across replicas. It is
  `kernel:<nonce>:<node>:<counter>`, where the node is the replica's
  `RAHI_HIQ_NODE_ID` (the pod ordinal plus one). One residual remains (spec
  035 D-3): a replica whose denials were all lost, and which restarts before
  any replica appends, boots on the same head as the same node and can mint
  again the ids its lost denials' callers hold. Every boot writes one
  `INFO rahi.decision` line naming its nonce and node, so a re-mint shows as
  two boot lines of one node on one nonce.

## Stopping: the budget and the recorded outcome

Spec 043 B-9 and B-10. A stop first turns `/readyz` to 503
`{"status":"stopping"}` and keeps the listener accepting for the readiness
window W (2 s), so a load balancer or probe watching readiness sees the
cell leave before its port closes; W runs beside the stream drain, so it
adds nothing while it is below S. This holds for a SIGTERM and for a
terminal store failure alike. The stop then runs five bounded phases, in
order: the stream drain S (`RAHI_STREAM_DRAIN_TIMEOUT_SECS`, default 10 s), the
connection drain C (10 s), the denial drain D
(`RAHI_DENIAL_DRAIN_TIMEOUT_SECS`, default 5 s), the store's shutdown H
(hiqlite's own 15 s wait, never shortened) and, under `supervise`, Rauthy's
stop R (10 s, then SIGKILL). `supervise` gives `serve` `SERVE_GRACE` =
max(W, S) + C + D + H = 40 s, and the orchestrator must give the container
SERVE_GRACE + R = **50 s**: the StatefulSet sets
`terminationGracePeriodSeconds: 50`, and a hand-run container is stopped
with `docker stop -t 50`. Raising a drain above its default raises both
sums; the composition test (`crates/rahi-cli/tests/stop_budget.rs`) holds
the shipped values to them.

Every `serve` or `supervise` process keeps `<data>/stop.json`: written
whole at boot as `{boot, started_at}`, given `received_at` on SIGTERM, and
given the outcome, each phase's duration and the exit status on exit.

- **confirmed**, exit `0`: every phase inside its bound, no stream or
  connection cut, every queued denial ledgered, the store's shutdown
  answered `Ok`, and Rauthy exited `0` inside its grace.
- **unconfirmed**, exit `3`, with every reason that applies:
  `store_timeout`, `store_error`, `stream_drain_overrun`,
  `connection_drain_overrun`, `denials_abandoned{n}`,
  `serve_grace_overrun`, `rauthy_nonzero{code}`, `rauthy_killed`,
  `storage_terminal`, and `serve_error` for a run that ended on an error of
  its own (its own exit code stands).

The next boot logs how the previous one stopped and exports it as
`rahi_previous_stop{outcome, cause}`: an outcome as written (cause
`recorded`); **stopped without a recorded signal**; **incomplete after
SIGTERM**; or **no record for the previous boot**. The last three name no
cause, because a SIGKILL, a crash, a power loss and an interrupted write
leave the same record; the cause is `witnessed_kill` only when a witness
record (`<data>/stop-witness.json`, written by the process that sent the
SIGKILL) names that boot, and `unknown` otherwise.

A stop that did not finish the store's shutdown (`store_timeout`, or a kill
before the store shut) leaves hiqlite's unclean-stop marker,
`<data>/app-store/state_machine/lock`, and the next start refuses it:
this release does not enable hiqlite's `auto-heal`. hiqlite's refusal says
what to establish before the marker is removed (no process uses the
directory, and the database is consistent with the Raft log), or restore a
backup. A kill that lands after the store has shut (under `supervise`,
during Rauthy's stop) leaves no marker, and the next boot needs no step.

## What does not span replicas

- **The cache group is per node.** Nothing durable lives in it. Until
  0.4.0 the bearer revocation deny-list did live there, and a cache loss
  forgot revocations; since spec 043 every revocation is a SQL row.
- **Rate limiting is per node.** N replicas admit N times the ceiling the
  manifest declares. Size the ceiling for one node and multiply.
- **Migrations are a Job**, run once, before the rollout, as above.
- **`/metrics` is per pod.** The ServiceMonitor scrapes every pod through
  the ClusterIP Service; aggregate in Prometheus, never at the Ingress,
  where the path is closed.
- **`/binding` is per pod, and in-cluster only** (spec 040 B-6). Each
  replica serves its own boot-bound identity document beside `/metrics`:
  unguarded, unobserved, and never routed publicly. The Ingress closes it
  as it closes `/metrics`; the StatefulSet sets `RAHI_POD_NAME` from the
  pod's name, and a deployment that pins the image by digest may declare
  the same reference as `RAHI_ARTIFACT_IMAGE`, which the validation script
  holds to the pinned image.
- **A volume is per pod.** `ReadWriteOnce`, from the claim template. Two
  Raft members on one volume is corruption by construction, and the
  validation script refuses any `ReadWriteMany` claim in the render.

## Validation

```sh
scripts/k8s-validate.sh
```

Renders `deploy/k8s` and `deploy/n3` and asserts: no `ReadWriteMany`
volume, one container per pod, the claim mounted at `/data`, the keys
mounted read-only at `/data/keys`, `/metrics` absent from the Ingress,
both probe paths present, the peer list sized to the replicas and carrying
the app's ports (8400, 8300) and none of rauthy's (8100, 8200), and
`kubeconform` when installed. It ends with the fixture of spec 032 FR-001:
a kustomization that adds a `ReadWriteMany` claim must be refused.

Spec 040 FR-009 adds: `/binding` is neither routed by the Ingress nor
carried by a `/` prefix the edge does not close, a declared
`RAHI_ARTIFACT_IMAGE` names the same repository and digest as any
container image pinned by digest, and `docker/compose.yml` publishes its
port on the loopback only. Two more fixtures must be refused: a render
that routes `/binding`, and one whose artifact image disagrees.

The edge closes `/metrics` and `/binding` with a second Ingress,
`rahi-edge-closed`, that names both as `Exact` paths and denies every
source address (`denylist-source-range: 0.0.0.0/0,::/0`), so both answer
`403` (spec 040 D-8). It replaces a `server-snippet`, which ingress-nginx
1.9 and later refuse at admission. The script refuses an Ingress that
names either path without that deny, a closure on a non-`Exact` path, and
a `/` prefix with no closure; a fixture that drops the deny must be
refused. Another ingress class needs its own equivalent.

**Every other path.** `/binding` and `/metrics` carry no secret, but they
are unguarded by design, so the deployment boundary is their only
protection. On any path this repository does not ship (a container port
published with `docker run -p`, another ingress class, a load balancer in
front of the Service), publish neither: bind a published port to the
loopback or an internal network, or close both paths at the edge, and
check it with `curl -sI <public origin>/binding`, which must be `404`.

## The rollout check (AC-2)

This is the operator's check on the reference cluster. Recording it here
satisfies the criterion (spec 032 D-1); running it needs the cluster and
its bucket.

1. Apply `rahi-keys` and `rahi-s3`, then `kubectl apply -k deploy/n3`, and
   wait: `kubectl -n rahi rollout status statefulset/rahi` reports three
   ready replicas within the startup budget.
2. Confirm `/readyz` on every pod, through the pod itself and not the
   Service. The readiness probe is `/readyz`, so the pod's ready condition
   is that answer; to see the body, forward to one pod at a time:

   ```sh
   kubectl -n rahi get pods -l app.kubernetes.io/name=rahi \
     -o custom-columns=NAME:.metadata.name,READY:.status.containerStatuses[0].ready
   for i in 0 1 2; do
     kubectl -n rahi port-forward pod/rahi-$i 18443:8443 >/dev/null 2>&1 &
     sleep 1; curl -s http://127.0.0.1:18443/readyz; echo " rahi-$i"; kill %1; wait
   done
   ```

3. Trigger the backup once and watch it walk to the leader:

   ```sh
   kubectl -n rahi create job --from=cronjob/rahi-backup rahi-backup-check
   kubectl -n rahi wait --for=condition=complete job/rahi-backup-check --timeout=300s
   kubectl -n rahi logs job/rahi-backup-check
   ```

   The log names each pod tried; followers say `exit 2`, the leader's line
   ends with `is the leader; done`.

4. Confirm one archive in the bucket:

   ```sh
   aws --endpoint-url https://fsn1.your-objectstorage.com \
     s3 ls s3://rahi-backups/cell/
   ```

   One `rahi-backup-<utc>.tar.age` object, newer than the job.

5. Confirm the origin end to end: `curl -sI https://cell.example.com/healthz`
   is `200`, and `curl -sI https://cell.example.com/metrics` and
   `curl -sI https://cell.example.com/binding` are both `404`.

A failure at any step is a defect report against spec 032.
