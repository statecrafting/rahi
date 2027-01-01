# Changelog

Every change to the consumer contract, under the version that carries it
(spec 039 B-2). The consumer contract is the `Cell` trait, the manifest
schema, the environment surface, the exit codes, the archive format, the
chain record format, and the chassis's HTTP surfaces (`/auth`, `/session`,
`/.well-known`, `/operator`, and the probes).

Every chassis crate carries one version, and a release is an annotated tag
`vX.Y.Z` on a `main` commit whose `make ci` passed. Pre-1.0, a minor bump may
change the consumer contract and a patch bump may not.

## 0.16.0, release candidate 2027-01-01

Every change since `v0.15.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 because the consumer contract gains a reader. No
migration, manifest schema, setting, archive, key or chain record format
changes, the Rauthy pin stays 0.38.4 and the hiqlite pin stays 0.17.0. Coming
from 0.14.0 or earlier, everything under the versions below applies first.

**An operator who comes from 0.15.0 does two things:**

1. **Apply the manifests of `deploy/k8s` or `deploy/n3` again,** not only the new
   image: the Service, the startup probe and the start script inside `deploy/n3`
   changed (below). The new image alone brings none of them. A cell with
   manifests of its own changes its own.
2. **A cell with an entry script of its own changes that script** (below). The
   image's own script comes with the image.

- **A stop during a start is honoured (031 D-11).** A stop that arrived during
  `first-boot` or `migrate` was lost: the shell that runs them is PID 1, and the
  kernel drops a SIGTERM that PID 1 does not handle. The cell went on to serve,
  was killed when its grace ran out, and its next start refused with exit `3`
  until the store was repaired by hand. Now `first-boot` finishes, `migrate`
  closes its store, and nothing starts after the stop. In `deploy/n3`, a
  `migrate` that fails for another reason than being a follower now ends the
  container with its own exit code, where it was always `1`.
  - **`deploy/n3` starts with a script in its manifest,** so it takes this by
    applying the manifests, not with the image.
  - **A cell with its own entry script has the same fault and is not fixed by
    the image.** Copy the handling from `docker/entrypoint.sh`.
  - Still open: a stop in the moment between the script's last step and
    `supervise` is lost as before, and a SIGKILL during `first-boot` can cut a
    key set off.
- **A start has ten minutes instead of ninety seconds (032 D-8).** The startup
  probe of `deploy/k8s` and `deploy/n3` counted only the two elections, but a
  start also migrates and verifies the ledger. One that needed longer was killed
  while it was still working. **This is a change of the manifests, not of the
  image or the crates.** A start that exits is restarted at once, as before; one
  that hangs is restarted after ten minutes. `deploy/n3-split` keeps its own 180
  seconds. `scripts/k8s-validate.sh` now refuses less than ten minutes in both,
  and in an overlay of your own that is built on either.
- **`/metrics` is scraped in `deploy/k8s` and `deploy/n3` (032 D-7).** The
  ServiceMonitor selected a label that the Service did not carry, so Prometheus
  found nothing and reported no error. **There is no scraped history from before
  the new Service is applied.**
- **A verb that is stopped waits until its store has closed (048 D-10).**
  `migrate`, `backup`, `backup rekey` and the `ledger` verbs gave up about thirty
  seconds after a stop, and one long SQL statement then left a store that refused
  its next start. They now wait as long as the store needs and say so on standard
  error. **A person who stops one by hand can wait longer than before.** In a
  cluster the pod's grace is the limit: split a statement that is longer, or
  raise the grace for that rollout.
- **A cell can ask for the name a client registered with (spec 078).**

  ```rust
  // `extension` answers None only where `serve` did not build the state.
  if let Some(names) = state.extension::<rahi_idp::ClientNames>() {
      let name = names.name_of(client_id).await; // Name(text), NoName or CouldNotAsk
  }
  ```

  - It answers within 500 ms and is never an error. `serve` registers it in every
    cell; without an identity provider or an API key it answers `CouldNotAsk`.
  - **The name is the client's own claim:** not verified, not unique. Show the id
    beside it, escape it, and decide nothing by it.
  - A name is kept for ten minutes, so a changed one can show that much later.

**To upgrade,** move all nine crate versions and the runtime image together, and
apply the manifests.

**Going back to 0.15.0** needs no step on the volume. A volume created on
0.15.0 was served by this release, by 0.15.0 and by this release again: sessions,
sign-in, data and the chain carried over each time, and an archive of either
release was restored by the other. That was run on one node with a real Rauthy,
not with the published images, on Kubernetes or with three nodes. A cell that
uses `ClientNames` takes it out first, because 0.15.0 does not have it. Going
back to 0.15.0's image or manifests brings back what this release repairs there.

None of the changes to the manifests was tried on a cluster.

To verify, as for 0.15.0, every crate and each of the three images (039 D-47's
condition), with `0.16.0` and `refs/tags/v0.16.0` in the commands under
[0.12.0](#0120-release-candidate-2026-12-19).

## 0.15.0, release candidate 2026-12-31

Every change since `v0.14.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 because the consumer contract gains a declaration and
`serve` a refusal. **It asks nothing of an operator who comes from 0.14.0:** no
migration, manifest schema, setting, archive, key or chain record format
changes, the Rauthy pin stays 0.38.4 and the hiqlite pin stays 0.17.0. Coming
from 0.13.0 or earlier, everything under 0.14.0 below applies first.

- **One route with an id in its path can be declared service-callable (spec
  077).** `BearerRoutes::service_route_pattern` admits a client credentials
  token on one method and one route, and opens nothing around it:

  ```rust
  BearerRoutes::new()
      .route("/api")
      .service_route_pattern(Method::POST, "/api/things/{id}/parts")
  ```

  - It decides only for a request the router matched to that very route. Another
    method, a fixed route beside it such as `/api/things/special/parts`, and the
    routes above and below it stay closed to a service.
  - A pattern has exactly one id. The id in a request is one or more letters,
    digits, `-`, `.`, `_` or `~`, and not `.` or `..`. A percent-encoded id is
    not admitted by the pattern, although the router would accept it.
  - An exact path is asked first, then the pattern, then the longest prefix.
    `route`, `service_route` and `service_route_exact` keep their meaning.
  - **`serve` refuses to start on an invalid pattern,** with exit `3` and a
    message that names it. **A composition that does not use `serve` calls
    `BearerRoutes::check` itself;** without that call an invalid pattern matches
    nothing and nothing says so.
  - **A valid pattern that no mounted route has is never used, and nothing
    reports it.** Check the spelling against the route.
- **A node that waits for its cluster says so (spec 076).** When the store takes
  more than ten seconds to open, standard error names the other configured
  nodes, again every thirty seconds, and says when the wait is over. The wait
  itself is unchanged: it has no limit, and no setting is added.
- **Documentation.** `rahi-harness` no longer recommends keeping the booted cell
  in a `static`, because Rust never drops one and the cell's process outlived the
  test run (033); let one test own it. `deploy/README.md` describes the snapshot
  hiqlite takes by itself at 02:30.
- **Dependencies.** tokio 1.55.1, async-trait 0.1.95 and rustix 1.1.7.

**To upgrade,** move all nine crate versions and the runtime image together.

**Going back to 0.14.0** needs no step on the volume. A volume created on
0.14.0 was served by this release, by 0.14.0 and by this release again: sessions,
sign-in, data and the chain carried over each time, and an archive of either
release was restored by the other. That was run on one node with a real Rauthy,
not with the published images, on Kubernetes or with three nodes. A cell that
uses `service_route_pattern` takes it out first, because 0.14.0 does not have it.

To verify, as for 0.14.0, every crate and each of the three images (039 D-45's
condition), with `0.15.0` and `refs/tags/v0.15.0` in the commands under
[0.12.0](#0120-release-candidate-2026-12-19).

## 0.14.0, release candidate 2026-12-30

Every change since `v0.13.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 because the consumer contract changes. **It asks an
operator to act:** read the first four entries before upgrading a cell. The
Rauthy pin stays 0.38.4, the hiqlite pin stays 0.17.0, the chain record format
does not change, and a manifest hashes as before. The archive layout does not
change, but the key an archive is sealed to does (below).

- **A backup to a bucket needs a grant in the manifest (spec 072).** `rahi
  backup --to s3://` asks the manifest's egress ceiling for the host it will
  contact before it takes a snapshot. **A cell that backs up to a bucket must
  add the grant and run its deploy step, or its bucket backups stop with exit
  `1`.** For the endpoint `https://fsn1.your-objectstorage.com` with
  `RAHI_BACKUP_S3_PATH_STYLE=true`:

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

  Without path-style addressing the host is `<bucket>.<endpoint host>`. The
  grant changes the manifest's hash, so the deploy step must run (`rahi migrate
  --adopt-manifest`); until it has, a backup to a bucket exits `2` and names
  that command. A refusal is in the ledger. A backup to a directory is
  unchanged. `rahi preflight` gains the check `backup_egress`, which warns when
  the grant is missing. A program that calls `rahi_ops::backup::run` with a
  bucket calls `rahi_ops::backup_egress::authorize` first.
- **A cell can no longer run `VACUUM` through its store handle (spec 075).**
  Every write a cell makes through its handle is now a transaction, and SQLite
  refuses `VACUUM` in one, so the call returns an error.
- **During a migration that is not declared additive, older processes answer
  `503` (spec 075).** A running process serves only a schema it knows. When
  such a migration lands, a process of this release that does not carry it
  refuses its next write with `Error::Stale`, answers `503` on every route
  except the probes and `/metrics`, says `schema_ahead` on `/readyz`, closes
  its streams and stops its managed services. It stays up and keeps voting
  until it is stopped or replaced. **Plan such a deploy for a quiet hour:** the
  cell answers again when the first replaced replica is ready. An additive
  migration changes nothing for a running process.
- **Backups are sealed to a post-quantum key, and a classic key is refused
  (specs 056 and 063).** A cell first booted on 0.13.0 or earlier holds a
  classic `keys/backup.key`, which starts with `AGE-SECRET-KEY-1`. **Such a
  cell still starts, but `backup` refuses and `preflight` fails until the
  operator runs `rahi backup rekey` once, inside the running container.** The
  verb installs a new key, keeps the classic one as
  `keys/backup.key.classic-pre-056`, takes a backup into `<data>/backups` and
  opens it with the new key. When the keys are a mounted Secret the operator
  replaces `backup.key` there; `deploy/README.md` has the steps. **An archive
  taken before the re-key is not converted: only 0.13.0 or earlier restores it,
  with the classic key. Keep that key offline for as long as you keep those
  archives,** and take a bucket backup right after the re-key. `rahi_cli::VERBS`
  gains `backup rekey`. In `rahi_ops`, `KeySet::backup_identity`,
  `KeySet::backup_recipient` and `parse_backup_identity` return `age::pq` types
  and `archive::open` takes a `&dyn age::Identity`.
- **The backup CronJob reports a failed backup and names another image (032
  D-5, D-6).** The job in `deploy/k8s` could end with success when no backup was
  taken. It is now one `kubectl exec` into `rahi-0` that ends with the backup's
  own exit code, with the Kubernetes project's `kubectl` pinned by digest; the
  image it named before is no longer served under that tag. **Apply the CronJob
  and its Role together, and check the bucket for a recent archive.** With three
  replicas `deploy/n3` patches the job into a loop that finds the leader, on a
  community image that is pinned but not audited here.
- **A client that sends the origin with a trailing slash can sign in (052 D-20,
  025 D-15).** `https://cell.example.com` and `https://cell.example.com/` are
  one resource: Rauthy's allow-list holds both, and a bearer token whose `aud`
  is either is admitted. Any other path, port, host or scheme is still refused,
  and the published metadata keeps the form without the slash.
- **A service client's token reaches the routes declared service-callable (spec
  074).** Rauthy is given `CLIENT_CREDENTIALS_MAP_SUB=true`, so a client
  credentials token names its client. On every other route the answer to such a
  token changes from `401` to `403`, and the refusal is in the ledger. A client
  that registered itself cannot act as a service: its client credentials token
  is refused `401`. People who sign in through such a client are not affected.
  `client_credentials_map_sub = false` in Rauthy's `config.toml` is overridden
  without a message; to keep `false`, put `CLIENT_CREDENTIALS_MAP_SUB=false` in
  the cell's Rauthy environment file.
- **A service-callable route can be declared by its exact path (025 D-14).**
  `BearerRoutes::service_route_exact` admits a client credentials token on one
  path and covers nothing below it. `route` and `service_route` are unchanged.
- **A cell can report its own readiness checks (spec 073).** The new
  `Cell::readiness_checks`, empty by default, returns up to 16 named checks. A
  failed check is listed under `degraded` on `/readyz`, which still answers
  `200`, and sets the gauge `rahi_cell_readiness{check}` to 0. A cell that
  declares none answers `/readyz` as before.
- **Rauthy's fixed settings apply at every start (spec 071).** The setting
  introduced in 0.13.0 (`PICTURE_STORAGE_TYPE=disabled`) was applied only to
  new cells. The chassis's fixed settings now apply at every start, unless the
  cell's Rauthy environment file already names them. Rauthy no longer asks
  GitHub for its latest release, so its "new version available" event is no
  longer raised.
- **The registration interval is a setting (spec 062).**
  `RAHI_IDP_REGISTRATION_INTERVAL` sets how often one address may register a
  client while registration is `open`. Unset keeps one hour. `preflight` warns
  below one hour.
- **Fixes.** `rahi backup` no longer fails when another backup is being written
  at that moment (011 D-15). A store shutdown that runs out of time is recorded
  as `store_timeout` again (053 D-34).

**A split cell (`deploy/n3-split`)** runs Rauthy from a Secret, so the changes
to Rauthy's settings above reach it only when they are in the `rauthy-env`
Secret and Rauthy is restarted. `rahi first-boot --export` mints new keys, so
never apply its output over a running cell: copy only
`DYN_CLIENT_ALLOWED_RESOURCES`, `CLIENT_CREDENTIALS_MAP_SUB`,
`DISABLE_APP_VERSION_CHECK` and `PICTURE_STORAGE_TYPE` into the existing Secret.

**Going back to 0.13.0.** The app store and the chain allow it: a volume
created on 0.13.0, served by this release and served again by 0.13.0 kept its
chain and answered `/readyz`. That was run with one node and without Rauthy.
Four things limit it:

- After `rahi backup rekey`, 0.13.0 cannot back up with the new key, and its
  `preflight` does not say so. Put the kept classic key back as
  `keys/backup.key` first, and keep the new key: archives taken on this release
  open only with it, on this release or later.
- A migration that is not declared additive cannot be crossed backwards. That
  cell goes back only by restoring a backup taken before the upgrade.
- When the grant was added, 0.13.0 carries another manifest, so its own
  `rahi migrate --adopt-manifest` must run. The container's entrypoint does it.
- What this release admits, 0.13.0 refuses again: a token whose `aud` ends in
  `/`, and a service client's token.

Take a backup on 0.13.0 before you upgrade.

A release tag now refuses to build while the workspace enables age's classic
recipients (spec 066).

To verify, as for 0.13.0, every crate and each of the three images (039 D-43's
condition), with `0.14.0` and `refs/tags/v0.14.0` in the commands under
[0.12.0](#0120-release-candidate-2026-12-19).

## 0.13.0, release candidate 2026-12-25

Every change since `v0.12.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 because the consumer contract changes: the operational
verb surface grows, `rahi_cli::Verb` becomes `#[non_exhaustive]`,
`rahi_idp::IdpConfig` gains a public field, and the KV cache stores its values
under a reserved key prefix. It is not breaking for an operator of a packaged
cell: nothing in the app store, the archive format or
the chain record format changes, the Rauthy pin stays 0.38.4, and a manifest
hashes as before. A cell that calls only `rahi_cli::run` needs no code change,
though a consumer that matches `rahi_cli::Verb` exhaustively now needs a
wildcard arm (below).

- **The operator can lift an IP block and remove a user (spec 058).** Three
  verbs run inside the container against Rauthy, with a second, narrowly scoped
  operator API key that `serve` provisions: `rahi idp blocks` lists blacklisted
  addresses with their expiry, `rahi idp unblock` lifts one block, and
  `rahi idp delete-user` removes a user. **The operational verb surface, which
  `rahi_cli::VERBS` names, gains `idp blocks`, `idp unblock` and
  `idp delete-user`.** The operator key is held only by `serve` and the verbs
  that use it; it is never written to the rendered Rauthy environment.
- **`rahi_cli::Verb` is `#[non_exhaustive]` and `rahi_cli::VERBS` is a slice
  (030 D-12).** `Verb` was a closed enum and `VERBS` a fixed-length array; both
  changed so a later spec can add a verb without a breaking change. **A consumer
  that matches `Verb` exhaustively now needs a wildcard arm**, and one that
  bound `VERBS` as `[&str; N]` now binds `&[&str]`. The verb names and the
  binary's behavior are unchanged.
- **The KV cache stores its values under a reserved key prefix (012 D-12).**
  Each self-describing cache value is stored under a reserved prefix, so a build
  with this form and one before it never read each other's bytes for the same
  caller key, and a caller key that itself carries the prefix is refused. Within
  one build nothing changes, and the cache group holds nothing durable (the
  chassis invariants). **A downgrade across this change is not supported;
  restore from a backup taken before the upgrade.**
- **A transaction over the store's size bound is refused (spec 064).** A
  transaction whose encoded size exceeds `rahi_store::MAX_TRANSACTION_BYTES` is
  refused with `Error::Validation` naming the size and the limit. Split a larger
  batch into smaller transactions.
- **The cell forwards one observed client address to Rauthy (spec 061).** The
  `/auth/*` proxy now sends Rauthy a single `X-Real-IP`, the address rahi
  observed under `RAHI_TRUSTED_PROXY_HOPS` (the n-th `X-Forwarded-For` entry
  from the right behind n trusted proxies, or the TCP peer when none is
  declared), and drops the client's own `X-Real-IP` and `X-Forwarded-For`.
  Previously the proxy forwarded the client's address headers unchanged.
  **`rahi_idp::IdpConfig` gains a public field for the trusted-proxy hop count.**
  **An operator behind one or more proxies should set `RAHI_TRUSTED_PROXY_HOPS`
  to the number of trusted proxies so the forwarded address is the real
  client's;** the proxy in front must pass `X-Forwarded-For` to the cell.
  This takes effect on an `https` origin; on an `http` origin Rauthy does not
  read a forwarded address.
- **Rauthy self-service profile pictures are disabled by default (spec 065).**
  The rendered Rauthy environment sets `PICTURE_STORAGE_TYPE=disabled`. For an
  adopter who uses them this is a behavior change: the upload control is no
  longer available.

## 0.12.0, release candidate 2026-12-19

Every change since `v0.11.0`. All nine chassis crates move together. It is
a minor bump under 039 B-1 because the consumer contract changes: the
environment the chassis gives Rauthy, what `preflight` refuses, the value
of a bearer principal's `issued_at`, and the verb set all change below. It
is not breaking for an operator of a packaged cell: nothing in the app
store, the archive format or the chain record format changes, the Rauthy
pin stays 0.38.4, and a manifest hashes as before. A cell that calls only
`rahi_cli::run` needs no code change.

- **A self-registered client is signed `RS256` (spec 052 B-3, #259).**
  Under `RAHI_IDP_REGISTRATION` `token` (the default) and `open`, the
  environment the chassis derives for Rauthy now sets
  `DYN_CLIENT_DEFAULT_TOKEN_ALG=RS256`, and a standalone Rauthy's Secret
  from `first-boot --export` carries the same line (052 D-18). **A client
  that registers itself and requests no algorithm now receives an `RS256`
  access token, which the resource server admits**; in 0.11.0 it received
  `EdDSA` and was refused. A client that asks for `EdDSA` in
  `token_endpoint_auth_signing_alg` still gets it and is still refused: the
  resource server verifies `RS256` only (025 B-3). The variable is cleared
  and derived at every supervised start, so a line in the rendered
  environment cannot choose another algorithm.
- **`preflight` holds Rauthy to 0.38.4 while registration is advertised
  (052 D-19, #259).** The `registration` check now fails a Rauthy,
  answering or pinned, older than 0.38.4, the first release that reads the
  setting above, and names the missing setting. The packaged image has
  pinned 0.38.4 since 0.11.0. **A split cell whose standalone Rauthy runs
  an older image fails `preflight` under `token` or `open`** until that
  image moves; `RAHI_IDP_REGISTRATION=off` is not held to it.
- **A bearer principal's `issued_at` is the token's `iat` (025 D-13,
  #265).** It was the instant the cell validated the token, so it moved on
  every request. **A cell that compares `issued_at` with a cutoff now
  compares the instant Rauthy minted the token.** Which tokens are
  admitted does not change, and a cookie session's `issued_at` is
  untouched.
- **`rahi idp registration-token` (spec 060, #263, #264).** A read-only
  verb that prints the dynamic client registration token 052 D-6 derives
  from the key set: one line on stdout and nothing else, so
  `$(rahi idp registration-token)` captures it. It works against a stopped
  cell and a key set mounted read-only, takes no lock, and opens no store.
  Under `open` and `off` it prints nothing and exits nonzero, naming the
  setting. The token is valid until the rauthy API key rotates.
  `rahi_cli::VERBS` and `rahi_idp::registration::RAUTHY_DYNAMIC_CLIENT_VARS`
  each gain one element, and `rahi_ops::registration_token` is new.

Spec 052 stays `in-progress` for AC-3, a real client's run against a
released cell, which needs this release.

To verify, as for 0.11.0, every crate and each of the three images
(039 D-39's condition):

```sh
for crate in rahi-types rahi-store rahi-ledger rahi-kernel rahi-idp \
             rahi-edge rahi-ops rahi-cli rahi-harness; do
  curl -s "https://crates.io/api/v1/crates/${crate}/0.12.0" | jq .version.trustpub_data
done
for image in rahi rahi-runtime rahi-hello-cell; do
  ref="ghcr.io/statecrafting/${image}"
  gh attestation verify "oci://${ref}:0.12.0" \
    --repo statecrafting/rahi \
    --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
    --source-ref refs/tags/v0.12.0
  docker buildx imagetools inspect "${ref}:0.12.0" --raw \
    | jq -r '.manifests[] | select(.platform.os == "linux") | .digest' \
    | while read -r digest; do
        gh attestation verify "oci://${ref}@${digest}" \
          --repo statecrafting/rahi --predicate-type https://cyclonedx.org/bom \
          --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
          --source-ref refs/tags/v0.12.0
      done
done
```

## 0.11.0, release candidate 2026-12-17

Every change since `v0.10.2`. All nine chassis crates move together. It is
a minor bump under 039 B-1 because it adds to the consumer contract: the
`Cell` trait, the `/session` surface, the manifest schema, and Rauthy's
registration endpoint all change below. It is not breaking for an
operator: a 0.10.2 volume opens on 0.11.0 unchanged (no new chassis table,
and Rauthy's hiqlite stays 0.17.0), and a manifest that names
`schema_version = "1.0.0"` hashes exactly as before, so no
`migrate --adopt-manifest` is needed. A cell that calls only
`rahi_cli::run` needs no code change.

- **Post-sign-in landing (spec 057, #257).** `Cell::landing()` (default
  `/`) names where a completed sign-in lands; `serve` refuses an off-origin
  value before anything boots. `GET /session/login` takes an optional
  `return_to`, judged as a same-origin path by
  `rahi_idp::login::same_origin_path` and sealed in the login cookie; the
  callback answers `303` to `<origin><return_to>`, else
  `<origin><landing>`, never to a target from its own query. **The
  default `Location` is now `<origin>/`, not `<origin>`** (057 D-7). A
  login cookie sealed by 0.10.2 still completes.
- **Governed TLS connections (spec 059, #251, #252).** A second egress
  kind, `net.connect`: `Governed<Egress>::connect(actor, host, port,
  protocol)` checks the grant, resolves once, refuses the whole connection
  if any answer is in a refused range, dials the pinned address, and
  verifies the name with the platform verifier. Refusals are ledgered as
  `no-grant`, `address-refused` or `tls-verification`. **The manifest
  schema moves to `1.1.0`**: a `net.connect` grant declares `port` and
  `protocol` and names a DNS name, and a manifest using it must name
  `schema_version = "1.1.0"` or later.
- **Dynamic client registration reaches Rauthy (spec 052, #233, #238,
  #245).** `RAHI_IDP_REGISTRATION` (default `token`) is now passed to
  Rauthy at every supervised start, and to a standalone Rauthy's Secret by
  `first-boot --export`. **Under the default, Rauthy now serves
  `/auth/v1/clients_dyn`**, gated by a registration token derived from the
  key set (052 D-6), where it answered `404` before. Rauthy's allow-list is
  this cell's resource and nothing else, a self-registered client's scopes
  are `openid` plus the manifest's native client scopes, and its token
  lifetime is the cell's. `preflight` gains a `registration` check that
  fails when the endpoint advertised and the endpoint served disagree. Not
  in this release: a self-registered client that requests no algorithm is
  still signed `EdDSA`, which the resource server refuses (052 B-3); a
  client may ask for `RS256` in `token_endpoint_auth_signing_alg`.
- **Native client scopes follow Rauthy's rule (038 D-15, #250).** A
  native client's scope may contain `.` and uppercase letters
  (`memory.read`), as Rauthy accepts; a comma is still refused.
- **Upstream Rauthy 0.38.4 (053 D-30, #258)**, pinned by digest in both
  Dockerfiles and the split overlay, in place of 0.38.2. It carries 0.38.3's
  JSON deserialization DoS fix. Access tokens now also carry `auth_time`
  and `amr`.
- **hello-cell's page runs under the edge policy (034 D-12, #232).** Its
  styles are a same-origin stylesheet; the edge policy is unchanged.
- **Dependencies.** `action-gate-core` 0.3.1 (015 D-13, #224); tokio
  1.54.2, rustls-platform-verifier 0.7.1, rcgen 0.14.12, tokio-rustls
  0.26.6 in the lock file.

To verify, as for 0.10.2, every crate and each of the three images
(039 D-37's condition):

```sh
for crate in rahi-types rahi-store rahi-ledger rahi-kernel rahi-idp \
             rahi-edge rahi-ops rahi-cli rahi-harness; do
  curl -s "https://crates.io/api/v1/crates/${crate}/0.11.0" | jq .version.trustpub_data
done
for image in rahi rahi-runtime rahi-hello-cell; do
  ref="ghcr.io/statecrafting/${image}"
  gh attestation verify "oci://${ref}:0.11.0" \
    --repo statecrafting/rahi \
    --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
    --source-ref refs/tags/v0.11.0
  docker buildx imagetools inspect "${ref}:0.11.0" --raw \
    | jq -r '.manifests[] | select(.platform.os == "linux") | .digest' \
    | while read -r digest; do
        gh attestation verify "oci://${ref}@${digest}" \
          --repo statecrafting/rahi --predicate-type https://cyclonedx.org/bom \
          --signer-workflow statecrafting/rahi/.github/workflows/image.yml \
          --source-ref refs/tags/v0.11.0
      done
done
```

## 0.10.2, release candidate 2026-12-10

Every change since `v0.10.1`. All nine chassis crates move together. It is
a patch bump under 039 B-1: the consumer contract and the shipped code are
0.10.1's, unchanged, so a consumer on 0.10.1 moves to 0.10.2 with no code
change.

- **Images carry an SBOM on each platform digest (039 D-32, #215).**
  `ghcr.io/statecrafting/rahi`, `rahi-runtime` and `rahi-hello-cell` carry
  SLSA build provenance on each multi-architecture index, as 0.10.1's do,
  and now a CycloneDX SBOM on each platform digest the tag lists, signed
  keyless through Sigstore. The push steps no longer add buildx's own
  unsigned attestation manifests, so each platform digest is the image a
  consumer pulls. The tag's `image.yml` run verifies every attestation
  before it ends.
- **Crates by trusted publishing (039 D-29)**, as for 0.10.1: each records
  this repository, the run and the commit as its `trustpub_data`.
- **0.10.1's record corrected (039 D-33, #221)**: its images carry
  provenance and no usable SBOM.
- **Tests only (053 D-29, #216).** Three timing tests wait on what they
  measure instead of a fixed delay; no shipped code changes.

To verify:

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

## 0.10.1, release candidate 2026-12-08

Every change since `v0.10.0`. All nine chassis crates move together. It is
a patch bump under 039 B-1: the consumer contract is unchanged, and the
crates and images are 0.10.0's code apart from the serde patch below. What changes is how they are
published, so a consumer on 0.10.0 moves to 0.10.1 with no code change and
should, because 0.10.1 is the first rahi release that carries provenance.

- **Crates published by trusted publishing (039 D-29).** The nine crates
  are published from the tag's `release.yml` run through crates.io trusted
  publishing: a short-lived token from the run's OIDC identity, with no
  stored token and no fallback to one. crates.io records the repository,
  the run and the commit as each version's `trustpub_data`, and the
  release job fails unless every crate carries it.
- **Images attested (039 D-29), provenance only.** `ghcr.io/statecrafting/rahi`,
  `rahi-runtime` and `rahi-hello-cell` carry SLSA build provenance on each
  multi-architecture index, signed keyless through Sigstore and stored
  beside the image. **0.10.1's images have no usable SBOM:** the SBOMs
  were attested to a per-architecture digest the tag does not list, so
  the tag's `verify-attestations` job failed and no SBOM verifies against
  a platform digest (039 D-32, D-33). 0.10.2 is the first release whose
  images carry both.
- **Versions 0.1.0 to 0.10.0 have no provenance**, and cannot gain it after
  publication. Pin 0.10.1 or later.
- **serde 1.0.230 (#213).** serde, serde_core and serde_derive 1.0.229
  were yanked from crates.io; the lock file, and so the images, move to
  1.0.230. A consumer's own lock file resolves serde for the crates.
- **Tests only (053 D-28, #212).** The terminal-failure test reaches its
  fault in about half a minute instead of fifteen; no shipped code changes.

To verify:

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

## 0.10.0, release candidate 2026-12-08

Every change since `v0.9.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 because it adds to the consumer contract, and it
is not breaking: a 0.9.0 volume opens on 0.10.0, which creates its one new
chassis table at the first open. A cell that calls only `rahi_cli::run`
needs no code change.

- **Passkey credential read (spec 055).** The identity proxy now reads one
  route, `POST /auth/v1/users/{id}/webauthn/register/finish`, forwards the
  body unchanged, and when Rauthy answers `201` records the raw credential
  id, the COSE_Key bytes exactly as the authenticator sent them, and the
  algorithm (`-7`, `-8`, `-37` or `-257`) under the sub, in the chassis
  table `rahi_passkey_credentials`. Any other answer, a malformed
  attestation, another algorithm, or a `rawId` that is not the attested
  id records nothing, and the answer relayed to the browser never changes.
  A body with no declared length, or one above 64 KiB, is relayed unread.
- **Reading them (055 B-4, B-5).** A cell composed with an identity
  provider reads a sub's credentials in process:
  `state.extension::<rahi_idp::PasskeyCredentials>()` in `Cell::routes`,
  then `for_sub(sub)`. Each row is returned only while Rauthy's current
  passkey list (`GET /auth/v1/users/{sub}/webauthn`, with the custodied
  API key) names it with a `registered` time within 120 seconds of the
  capture, so a passkey deleted by any path is never returned, and an
  unreadable Rauthy is an error, never the stored rows. No HTTP route
  answers the read, and it carries no signature counter: the consumer
  keeps its own. This is what platform spec 009 requested as M-1.
- **Passkeys registered before 0.10.0 are not returned (055 B-7).** They
  have no record. The person deletes the passkey and adds it again on
  Rauthy's account page, through the cell's origin.
- **Observability (055 B-3).** `rahi_passkey_capture_total{outcome}`
  counts every registration the proxy saw (`captured`, `not_accepted`,
  `unread`, `malformed`, `unsupported`, `mismatch`, `write_failed`; each
  published at zero), and a registration that was not recorded is logged
  at `warn` on target `rahi.passkey` with the sub and the name, never key
  or id bytes.
- **For a test or an operator tool (055 D-11).**
  `rahi_ops::rauthy_session::Passkey::generate_for(config, email)` mints a
  software authenticator for any login name, and
  `AdminSession::login_password` signs a password account in.
- **Live proof.** `cargo test -p rahi-cli --locked --test
  passkey_credentials` registers a software authenticator through the
  cell's origin against Rauthy 0.38.2, verifies an assertion under the
  COSE key the read returns, and sees nothing after the passkey is
  deleted; `live.yml` runs it on the pinned image with skips refused.

A 0.9.0 volume reopened by 0.10.0 was exercised once by hand, not by a
test: a volume `v0.9.0`'s binary first-booted and migrated answered
`migrate` (`schema_version 1 -> 1, applied: none`) and `ledger verify`
(the same head) on the 0.10.0 build, and gained `rahi_passkey_credentials`
beside 043's chassis tables. No test in the suite runs that crossing.

## 0.9.0, release candidate 2026-12-07

Every change since `v0.8.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1 and a **breaking** one for an operator: rahi now
runs upstream hiqlite 0.17.0 from crates.io and upstream Rauthy 0.38.2
pinned by digest (spec 053), and **a volume or archive any earlier release
wrote is refused**. 0.9.0 starts on a fresh volume only. A cell that calls
only `rahi_cli::run` needs no code change.

- **Upstream hiqlite 0.17.0 (spec 053 B-1, B-3, B-13).** `hiqlite-patched
  =0.15.0-patched.3` is gone: the workspace depends on `hiqlite =0.17.0`
  and `rusqlite 0.43`, with no fork name, `[patch]` section or vendored
  copy anywhere in the manifest, lock file, `docker/` or `deploy/`
  (`dependency_identity.rs`). A consumer drops any `hiqlite-patched` line
  and any hiqlite `[patch.crates-io]` it carried. Rauthy 0.38.2 resolves
  the same hiqlite, so both stores run one version.
- **Upstream Rauthy 0.38.2 (spec 053 B-2, B-8, B-9).** Both Dockerfiles
  pin `ghcr.io/sebadob/rauthy:0.38.2` by digest with per-arch binary
  hashes. Readiness reads Rauthy's unauthenticated, storage-aware
  `/auth/v1/health`, also in `deploy/n3-split/rauthy.yaml`'s probes; the
  device-grant refresh lifetime renders as hours; `HQL_LOG_SYNC=immediate`
  and `HEALTH_CHECK_DELAY=0s` are rendered (053 D-19). What Rauthy 0.38
  changes that a cell can see (053 D-15): a refresh token's `nbf` moves
  earlier (rahi renews only after the access assertion lapses, so no
  renewal becomes early); refused refresh and code grants answer RFC 6749
  `invalid_grant` (rahi already ends the session on any refusal); and
  `email_verified` is set only with the `email` scope, which every rahi
  client requests.
- **A patched-era volume or archive is refused with exit `2` (spec 053
  B-10, B-11, D-17).** Every store-opening verb checks, inside 043's gate
  and after the locks, whether the volume was written by a release before
  0.9.0, removes the lock files it created, and answers `Error::Stale`
  (exit `2`); a volume 0.9.0 starts is marked `upstream-era`. `restore`
  refuses an archive whose manifest names rahi before 0.9. `preflight`
  prints its report and then answers the refusal as exit `2`, not the exit
  `1` of a failed check. There is no in-place crossing: start 0.9.0 on a
  fresh volume (`deploy/README.md`).
- **`upgrade-cache` is retired (spec 053 B-12, FR-009).** The verb answers
  exit `2`. The live workflow's upgrade job and `docker/upgrade-live.sh`
  are removed.
- **An unclean stop is refused with exit `3` (spec 053 B-14, FR-010).** A
  `kill -9`, an out-of-memory kill or a power loss can still leave
  hiqlite's unclean-stop marker (`<store>/state_machine/lock`); 048
  removed every other cause. hiqlite 0.17.0 without `auto-heal` cannot
  start over it, so `Store::open` refuses before starting the node, with
  exit `3`, a message naming the store, the marker and 048 B-8, and the
  marker left in place. The recovery is 048 B-8's procedure, unchanged:
  with no process on the volume, move `state_machine/db` and
  `state_machine/lock` aside and start the cell; hiqlite rebuilds from its
  snapshot and log. `deploy/README.md` has it for both topologies.
- **Store behavior on hiqlite 0.17.0 (rahi-store).** Errors gain the
  `storage-fatal:` and `unavailable:` classes (FR-004); every topology
  syncs its log before acknowledging (`LogSync::Immediate`, B-16, about
  4 ms per write on network-attached disks); startup replay completes
  before the store answers, and `/readyz` and `/startupz` answer `503`
  while `recovering` (FR-005, D-20); in-process notify rides a tokio
  broadcast (B-7); a lease carries a holder-side deadline and is acquired
  on a spawned task (B-15).
- **The backup admin's login under Rauthy 0.38 (spec 053 D-27).** A login
  awaiting MFA now answers a JSON array with one entry per method; the
  session reads the WebAuthn entry's code and still reads the old single
  object. Without it every backup was refused (037 B-1).
- **Dependencies and advisories.** `serde_json` 1.0.157 for
  RUSTSEC-2026-0649 (#203). `deny.toml` drops the RUSTSEC-2026-0459 ignore
  (bundled SQLite under the patched rusqlite 0.40): hiqlite 0.17.0 reaches
  the fixed `libsqlite3-sys`. RUSTSEC-2026-0194 and -0195 stay ignored, now
  justified through rahi-ledger's `s3-simple` (spec 014's sealed-segment
  store) alone, since hiqlite 0.17.0 reaches the fixed quick-xml (053
  D-22). The secret scan allowlists exactly the two pinned Rauthy binary
  hashes in the two Dockerfiles (053 D-25).
- **Known limitations.** Those of 0.8.0, less the patched-dependency ones.
  Volumes and archives from 0.8.x and earlier are refused, not migrated.
  An unclean stop needs 048 B-8's manual procedure. The two 044 follow-ups
  (#168), spec 050 (still a draft) and the principal-without-email cache
  defect (051 D-8) stay open. Specs 051 and 054 stay `in-progress` until
  their AC-3 runs against a deployed cell.

## 0.8.0, release candidate 2026-12-06

Every change since `v0.7.1`. All nine chassis crates move together. It is a
minor bump under 039 B-1: two HTTP answers change (an anonymous write on a
bearer route, and the policy of a Rauthy page), and `rahi_idp`,
`rahi_edge` and `rahi_cli` gain public items. A cell that calls only
`rahi_cli::run` needs no code change. The hiqlite pin is unchanged,
`0.15.0-patched.3`, and the pinned Rauthy is unchanged.

- **An anonymous bearer-route write is challenged, not refused (spec
  051).** An unsafe request on a declared bearer route that carries no
  session cookie is now exempt from the CSRF check, so it reaches the
  authentication layers and is answered `401` with the RFC 9728
  `WWW-Authenticate` challenge instead of `403 {"error":"csrf"}`. This is
  the first request of every MCP client. A request with a session cookie
  is checked as before. New public items: `rahi_idp::bearer::csrf_exempt`,
  `rahi_cli::serve::csrf_exemption` and
  `rahi_cli::serve::with_identity_layers`. AC-3, an MCP client's run
  against a cell on this release, is still to be recorded.
- **Rauthy's pages keep their own policy (spec 054).** The edge's header
  layer replaced Rauthy's `Content-Security-Policy` with `default-src
  'self'; frame-ancestors 'none'`, which refuses the inline script every
  Rauthy page carries, so the login, admin, account and device pages
  rendered blank in a browser and no person could sign in on a deployed
  cell. The composer now mounts the proxy with
  `rahi_edge::EdgeBuilder::mount_identity_provider`: an answer from that
  mount that brings a policy keeps it, and the edge appends
  `frame-ancestors 'none'`
  (`rahi_edge::middleware::security_headers::PROVIDER_FRAME_POLICY`) as a
  further policy. Every other answer keeps the fixed floor, and an app
  route cannot bring its own policy. AC-3, a browser login on a deployed
  cell on this release, is still to be recorded.
- **The split N=3 overlay starts both StatefulSets in `Parallel` (spec
  044 D-14).** Under `OrderedReady` neither StatefulSet recovered from a
  full stop. `scripts/k8s-validate.sh` refuses any other policy, and only
  node 1 provisions spec 037's backup admin, so two replicas cannot
  interleave it. 044 was flipped to `complete` on `main` by #167 after
  v0.7.1 was tagged, on AC-3 and AC-4 evidence from v0.7.1 (044 D-16,
  `docs/design/evidence/044-qualification/`).
- **`/metrics` and `/binding` are closed without a `server-snippet` (spec
  040 D-8).** ingress-nginx 1.9 and later refuse snippet annotations, so
  both `deploy/k8s` and `deploy/n3-split` now carry a second Ingress,
  `rahi-edge-closed`, that denies both paths as `Exact`. They answer `403`
  from outside the cluster where they answered `404`.
- **Toolchain.** The pinned toolchain and the image's build toolchain move
  to Rust 1.100.1 (spec 010 D-10). `rust-version` stays 1.96.
- **Dependencies and advisories.** `nix` 0.32; lockfile moves for
  `rustls-webpki`, `webpki-root-certs`, `tokio`, `url`, `quinn-udp`,
  `rustix`, `curve25519-dalek` 5.1.0, `opentelemetry_sdk` and
  `opentelemetry-otlp` 0.33.1, and `pin-project-lite` off a yanked
  release. RUSTSEC-2026-0382, -0383, -0386, -0538, -0592 and the 5.x copy
  of -0620 are fixed. Three are dated ignores in `deny.toml`:
  RUSTSEC-2026-0387 and the 4.x copy of -0620, reached only through
  `age` paths rahi does not use (spec 010 D-8, D-9), and -0459, the
  bundled SQLite under `hiqlite-patched`'s rusqlite 0.40, which opens only
  files the cell wrote on its own volume (010 D-9; removed when spec 053
  moves to hiqlite 0.17.0).
- **Known limitations.** Those of 0.7.1, with N=3 now evidenced by 044
  AC-3 and AC-4. Two items stay open from 044 (#168): one replica's
  terminal store exit after a full stop is undiagnosed, and the node-1
  provisioning gate has not run on a cluster. A split cell's coherent
  export and archive identity are spec 050, still a draft. A principal with
  no email cannot be read back from the session cache (found in 051 D-8,
  unfixed).

## 0.7.1, release candidate 2026-10-16

A patch release on 0.7.0. The consumer contract is unchanged: no public
item, environment variable, exit code, archive or record format moves. All
nine chassis crates move together, and the hiqlite pin is unchanged.

- **A remote cell provisions the backup admin (spec 044 D-13).** Under
  `RAHI_RAUTHY_MODE=remote`, `serve`'s background composition now
  provisions spec 037 B-1's passkey-only backup admin through the back
  channel right after the client bootstrap, as `supervise` does at N=1.
  In 0.7.0 nothing provisioned it on a split cell, so `rahi backup` on the
  leader was refused at `/auth/v1/oidc/authorize` and could not take
  Rauthy's half. A failure is reported on stderr and never holds the cell
  unready. Found by running 044 AC-3's procedure on the 0.7.0 image.
- **Dependencies.** Lockfile-only: `opentelemetry` 0.33.1, `serde_json`
  1.0.154 and `canonical-keysort-json` 0.1.1.
- **Known limitations.** Those of 0.7.0, unchanged. N=3 is not supported
  until 044's AC-3 and AC-4 run on a named release.

## 0.7.0, release candidate 2026-10-15

Every change since `v0.6.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1: `rahi_ledger` gains the `epoch` module and
`Ledger::current_epoch`, `rahi_kernel::KernelOptions` gains a `binding`
field, the archive manifest gains an optional `epoch`, `rahi_idp` gains
`back_channel`, and `rahi_edge` gains `router::switching` and the
`/startupz` probe. A cell that calls only `rahi_cli::run` needs no code
change. The N=1 supervised composition is unchanged and stays the only
qualified topology; the split N=3 overlay ships for qualification, not as a
supported layout. The hiqlite pin is unchanged, `0.15.0-patched.3`.

- **Deployment epochs (spec 041).** `migrate --adopt-manifest` appends a
  `deployment.epoch` record (`epoch:<n>`) when the manifest, the measured
  binary, `RAHI_ARTIFACT_IMAGE` or `RAHI_DEPLOYMENT_REFS` changed, and after
  a restore whose archive no restore epoch names. `serve` reads its epoch
  before the kernel boots; `/binding` gains `epoch.ref`
  (`rahi.epoch-ref/v0`) and `epoch.match` (`bound`, `mismatch`, `unknown`,
  `unbound`), a mismatch is a warning and never refuses the boot, and two
  metrics, `rahi_binding_epoch` and `rahi_binding_mismatch{kind}`, carry no
  digest labels. Every decision names `epoch`, `epoch_number` and
  `instance`. Each seal stamps `kernel_segments.current_epoch`, a column
  added at open. The archive manifest records `epoch {number, hash}`
  (absent from older archives; the format is unchanged). Malformed
  `RAHI_DEPLOYMENT_REFS` or a malformed image is refused before anything
  moves.
- **`ledger verify` and `ledger export` beside a serving replica (spec
  041 B-13, B-14).** Both open through `Booted::open_or_attach`, so they run
  attached to `serve` or as a store client. `export` writes
  `<path>.coverage.json` stating what the export does not contain; the
  JSONL bytes are unchanged.
- **Remote identity, readiness never liveness (spec 044).**
  `RAHI_RAUTHY_MODE=remote` starts `serve` without Rauthy: it binds with
  only the probes, `/metrics` and `/binding`, composes identity in the
  background (including the idempotent client custody), and swaps the full
  router in place. `/readyz` names `identity` until an authenticated
  `GET /auth/v1/ready` through `rauthy-internal` answers; `/healthz` never
  consults Rauthy; the new `/startupz` checks the store and the chain head.
  Every client that reaches Rauthy is built from one back channel,
  `RAHI_RAUTHY_URL` (https only) trusting only `RAHI_RAUTHY_CA`. Remote mode
  refuses an http public URL. Without `RAHI_RAUTHY_MODE=remote` every client
  is the N=1 loopback client, unchanged.
- **The split N=3 overlay (spec 044, `deploy/n3-split`).** Two
  three-replica StatefulSets (rahi and Rauthy), headless peer Services with
  `publishNotReadyAddresses`, the ClusterIP-only `rauthy-internal`,
  NetworkPolicies, a PDB `maxUnavailable: 1` and required anti-affinity per
  StatefulSet, and the migrate Job with `--adopt-manifest`.
  `scripts/k8s-validate.sh` checks it and refuses fifteen negative fixtures.
  `first-boot --export` in remote mode also renders Rauthy's environment as
  the `rauthy-env` Secret.
- **A cluster syncs its raft log before acknowledging (spec 044 D-11).**
  With more than one peer, `rahi-store` sets hiqlite's `wal_sync` to
  `Immediate`; a single voter keeps `ImmediateAsync`, so N=1 append cost
  does not move.
- **attest-ledger primitives 0.2 (spec 013 D-11).** Record envelopes,
  canonical hashes and signer verification are unchanged against the
  committed fixtures.
- **Dependencies.** `action-gate-core` `=0.3.0` (additive; an open gate's
  config hash and the manifest hash are unchanged, 015 D-12);
  `quinn-proto` 0.11.19 and `rustls` 0.23.46 for RUSTSEC-2026-0338,
  -0340, -0343, -0346 and -0347.
- **Known limitations.** N=3 is not supported by this release: spec 044's
  AC-3 (no plaintext on the rahi-to-Rauthy path) and AC-4 (outage, drain
  and stop on three nodes) are operator checks that qualify a named
  release, B-8's 60 s grace is provisional until AC-4 measures a stop,
  B-11's coherent offline export waits on a hiqlite release that carries
  it, and B-12's archive identity waits on a hiqlite change that records
  Rauthy's applied log id (044 D-12). Rauthy's own cluster keeps hiqlite's
  `ImmediateAsync` until a hiqlite release reads the setting from its
  environment. The 0.6.0 limits below are unchanged.

## 0.6.0, release candidate 2026-10-08

Every change since `v0.5.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1: the `Cell` trait gains three default methods,
`rahi_cli::serve::Composed` gains a public field, and
`rahi_ops::stop::Reason` gains variants. A cell that calls only
`rahi_cli::run` and overrides none of the new methods needs no code change
and keeps its lifecycle. Spec 043 is now `implementation: complete` with
the owner's waivers below. The hiqlite pin is unchanged,
`0.15.0-patched.3`.

- **Managed services (spec 047).** `Cell::services(state, shutdown)`
  declares named background services (`rahi_cli::ManagedService`) whose
  lifetime is `serve`'s. Each is declared once after composition and
  spawned once after the listener binds. All of them hear one
  cancellation broadcast through the receive-only
  `rahi_cli::ServiceShutdown` at the first stop cause. Any service still
  running ten seconds after that broadcast is aborted, and every service
  is joined before the denial drain and the store's shutdown. An early
  `Ok(())`, an `Err` or a panic stops the process with exit `3` and is
  named in the stop record: `service_unexpected_exit{name}`,
  `service_error{name}`, `service_panic{name}` or
  `service_join_timeout{name}`. Nothing is restarted in-process. The record
  gains a `service_join` phase when a service ran. A name must be
  `[A-Za-z0-9._-]`, non-empty and unique, or `serve` refuses to start. The
  join overlaps the HTTP drains (`rahi_ops::stop::SERVICE_JOIN`), so the
  graces stay at 40 s and 50 s. A service that blocks a runtime thread
  cannot be aborted (047 D-13).
- **Cell-contributed preflight checks (spec 049).**
  `Cell::preflight_checks()` declares named `AppCheck`s that `rahi
  preflight` runs after the chassis's own checks, against a read-only
  store view, the manifest and the environment. Each check is bounded by
  `CHECK_BOUND` (5 s) within `PHASE_BOUND` (30 s) and reported as
  `app.<name>`. A failing check fails preflight with exit `1`, and no app
  check can mask or replace a chassis check.
- **The binding document (spec 040).** Each replica reports what it is on
  `GET /binding`, kept off the ingress like `/metrics`, under schema
  `rahi.binding/v0`: its measured executable digest, booted manifest hash,
  declared image (`RAHI_ARTIFACT_IMAGE`, `RAHI_RAUTHY_IMAGE`), pod
  (`RAHI_POD_NAME`), application revision (`Cell::app_revision()`), and a
  per-boot instance id. Each value carries its basis: measured, declared,
  minted, or absent with a reason. The same facts go on the OTel resource
  and in `rahi_build_info`, whose labels are versions only. `rahi version
  --binding` prints the document a binary can state without booting. The
  image is labelled with the commit it built. The document is boot-bound:
  it is never a freshness proof or an authorization.
- **A stop holds `/readyz` at 503 for a readiness window before the
  listener closes (spec 043 B-9, D-36).** On SIGTERM and on a terminal
  store failure, `/readyz` answers 503 `{"status":"stopping"}` from the
  first moment of the stop and the listener keeps accepting for at least
  `READINESS_WINDOW` (2 s), alongside the stream drain. The probe body's
  `status` gains the value `stopping`; the stop record gains the phase
  `readiness_window`. The graces are unchanged (40 s and 50 s).
- **The verb accepts a `-wal` left by a cut-short close (spec 043 D-36).**
  At T1, a `-wal` with no `-shm` beside the legacy database, and no
  process holding a SQLite lock on it (an `F_GETLK` probe that locks,
  writes and creates nothing), is a last close an exit cut short: the
  verb proceeds and the next open recovers the WAL. A `-shm`, or a held
  lock, still refuses, now naming the holding process.
- **Known limitations, waived by the owner for spec 043 (D-36).** These
  remain and are not tested as closed: a crash between Rauthy's two cache
  renames can leave a 0.14 cache snapshot its next start restores
  (AC-4 (g), hiqlite F-130; do not interrupt the first start after the
  verb); a SIGKILL or a `store_timeout` before the app store's shutdown
  returns leaves hiqlite's unclean-stop marker, and the next start refuses
  it until an operator clears it (AC-7a's "every next boot succeeds with
  no manual step", D-20 (c)); a wall clock stepped backwards across the
  transition can admit a token whose revocation lived only in the old
  cache (RHI-007, D-12 (a)); and a stale Rauthy restore revives sessions,
  refresh credentials and other state removed after its archive
  (RHI-008, D-12 (b)). `deploy/README.md` gives each one's mitigation.

- **A refused v0.2.0 start no longer strands the cache transition (spec
  043 D-33).** A v0.2.0 node started on a volume the verb had guarded but
  not yet relocated could leave the legacy `logs/meta.hql` absent or cut
  short as it died on the guard, after which `upgrade-cache` failed at T3
  with `WAL: FileCorrupted: invalid metadata file length` on every rerun
  and `--abort` returned a store v0.2.0 could not start. The verb now
  records both WAL metadata files before it writes the guard and puts
  either back before T3 and at `--abort` when a refused start cut it
  short. The state file gains an optional `wal_meta` field.
- **The verb's unclean-stop refusal names a cut-short close and its remedy
  (spec 043 D-35).** When the legacy database holds a `-wal` with no
  `-shm` (a v0.2.0 process whose exit cut its last SQLite close short),
  `upgrade-cache` still refuses at T1, now saying so and naming the
  remedy: `rahi upgrade-cache --abort`, one clean start and stop of the
  old cell, then the verb again. No refusal was removed.

## 0.5.0, release candidate 2026-10-06

Every change since `v0.4.0`. All nine chassis crates move together. It is a
minor bump under 039 B-1: `rahi-ops`'s public fencing functions changed
(below), and `serve` and the verbs change their exit behavior on a signal
(spec 048). The hiqlite pin is unchanged, `0.15.0-patched.3`.

- **The backup admin logs in on a public URL with no port (spec 037
  D-11).** On `RAHI_PUBLIC_URL=https://<host>`, `rahi backup` could not log
  its backup admin in to rauthy ("Invalid redirect uri"), so the archive
  left out rauthy's half. The login sent the passkey's origin, which names
  the default port (`:443`), while rauthy registers its callback under its
  issuer, which does not. The login now reads the issuer from rauthy's
  discovery document and sends the callback rauthy registered. The
  backup admin's provisioning, which logs in the same way, is fixed with it
  and resumes from where it stopped at the next boot. A 0.2.0 to 0.4.0
  cell on a public URL with no port is affected: upgrade, let it boot, and
  take a fresh backup.
- **`rahi-ops` fencing API (spec 043 D-28, D-29).** `create_legacy_fence`
  and `create_supervisor_fence` are removed in favour of
  `create_fences(config, sweep, faults)`, and `build_supervisor_fence`
  returns a `FenceTemp` instead of a `PathBuf`. A consumer that calls only
  `rahi_cli::run` is unaffected.
- **v0.1.0 is unsupported for the cache crossing (spec 043 D-32).** The
  owner declared it so: a v0.1.0 cell can take no backup Rauthy accepts, so
  `upgrade-cache` can never verify an archive of it; move a v0.1.0
  deployment by starting a fresh cell and recreating its data. The live
  v0.1.0 leg reports its transition legs as not required; v0.1.0's
  exclusion from a fenced volume is still run.
- **An empty abandoned fence reads as absent (spec 043 D-32, spec 048
  D-6).** A volume a build before D-28 left with an empty
  `<data>/hiqlite/state_machine/` and nothing else, by a kill while it
  fenced a fresh volume, is now fenced at the next start instead of refused
  as pre-043. Anything in or beside that directory is refused as before.
- **The live upgrade legs race a real v0.2.0 cell against T1 (spec 043
  D-31).** The `upgrade` job stops and starts the v0.2.0 node at offsets
  around the verb's first step, held there by the new test seam
  `RAHI_TEST_UPGRADE_HOLD_AT`. In no run did the verb place its guard over
  an open database, and in no run did the old node survive a guard.
- **The live upgrade legs run a v0.1.0 leg (spec 043 D-30).** The
  `upgrade` job also builds the bare chassis and checks that the published
  v0.1.0 image serves nothing on a volume this version fenced. A v0.1.0
  volume cannot take the crossing itself: `upgrade-cache` needs a verifying
  archive, and v0.1.0's backup is refused by Rauthy (D-32 above).
- **Fresh-volume fencing survives a crash (spec 043 D-28).** A first boot
  killed while it fenced a new volume could leave `<data>/hiqlite/state_machine/`
  without its marker, which every later start refused as a pre-043 volume
  (spec 048 D-6), or the legacy fence without the supervisor fence. The
  supervisor fence is now placed first and the legacy fence is built in
  `<data>/.rahi-fence-<id>/` and renamed into place whole, so the next start
  finishes fencing and removes what the crash left, sparing a temporary
  another live process is still building (spec 043 D-29). A volume an
  earlier build already left in that state is fenced too, since D-32.
- **The node's lifetime as one scope (spec 048).** hiqlite leaves its
  unclean-stop marker, `state_machine/lock`, on every exit that skips
  `Store::shutdown`, and the next open then refuses. `rahi_store::Store::run`
  (and `run_until`, `close_after`) opens the node, arms SIGTERM and SIGINT
  first, and shuts the node down whether the body returns `Ok`, returns
  `Err`, panics, or outlives a stop by `STOP_GRACE` (ten seconds).
  `stop_on_signal`, `Stopping` and `is_stopped` are public for programs that
  need the armed signal elsewhere. Dropping a node-owning `Store` that was
  never shut down now prints a warning. **Consumers:** replace
  `Store::open(..)?` ... `store.shutdown()` with `Store::run`, and stop
  arming only Ctrl-C: SIGTERM is what an orchestrator sends. The crate docs
  of `rahi-store` give the pattern and the single-voter recovery.
- `rahi serve` arms both signals before it opens the node, so a SIGTERM
  during boot is held until the listener is up and then stops serve in order
  with exit `0`, instead of killing the process. `migrate`, `backup` and the
  `ledger` verbs arm them too and give their work `STOP_GRACE` before
  abandoning it; an abandoned verb exits `3`. `preflight` and
  `upgrade-cache` hold a stop until they end.
- Three paths that returned with the node open now stop it first:
  `Store::open` when creating the chassis tables fails, `preflight` when the
  opened node is not healthy, and `backup --to` with a destination that does
  not parse (now refused before the node opens).
- hiqlite's `auto-heal` stays off. Its rebuild was verified complete for a
  single voter after snapshots and log purges (spec 048 D-3), but a Cargo
  feature cannot be enabled for one cell without being enabled for every
  consumer, and an automatic rebuild would hide the unclean stop this
  release removes the causes of.

Spec 043 remains `implementation: in-progress`. The transition retains a
backward-clock revocation gap, and restoring stale identity state can revive
refresh credentials. A SIGKILL or a shutdown timeout before the app store
finishes its shutdown may still leave hiqlite's unclean marker, and the next
boot then refuses, because automatic healing is not enabled; spec 048 removes
every other exit that left it. The live suite does not execute Rauthy's
mid-cache-rename interruption (AC-4 (g)), and a v0.1.0 volume has no
supported crossing to this version (043 D-32). These are declared gaps, not
passed acceptance.

The tested revision is the commit the annotated `v0.5.0` tag names: the
squash merge of this release pull request after its full PR checks and the
post-merge `main` CI pass. Registry publication, anonymous image access,
image digests, and the registry-only consumer are tag-time evidence.

## 0.4.0, release candidate 2026-09-26

Every change since `v0.3.0`. All nine chassis crates move together. This
release adopts the three registry-published patched hiqlite crates at exactly
`0.15.0-patched.3`; a registry-only consumer uses no path, Git, or
`[patch.crates-io]` override. Patched.4 is not part of this release.

- `upgrade-cache --backup <archive>` performs the fenced, resumable move from
  `<data>/hiqlite` to `<data>/app-store`; the legacy path becomes a permanent
  fence and repeated debris is preserved as evidence by identity.
- Revocations are durable SQL checked at every admission and retained without
  pruning. They are not ledger events: spec 015 ledgers denials, and adding a
  revocation append remains a future spec 013 change.
- A permanent revocation floor, recovery-aware readiness, bounded and
  classified stop records, terminal-store handling, restore fencing, and
  image identity checks are included.
- After restart, an expired lease is reconsidered only by a fresh request
  after TTL+1. Restart alone does not wake a waiter.

Spec 043 remains `implementation: in-progress` under owner decision D-22.
The transition retains a backward-clock revocation gap, and restoring stale
identity state can revive refresh credentials. A kill or shutdown timeout
before the app store finishes shutdown may leave hiqlite's unclean marker;
the next boot then refuses, because automatic healing is not enabled. The
live suite does not execute Rauthy's mid-cache-rename interruption, the real
v0.2 stop/start race offsets, or a v0.1 upgrade leg. These are declared gaps,
not passed acceptance.

The tested revision is the commit the annotated `v0.4.0` tag names: the
squash merge of this release pull request after its full PR checks and the
post-merge `main` CI pass. Registry publication, checksums, anonymous image
access, image digests, and the registry-only consumer are tag-time evidence.
No GitHub Release object is created for this release.

## 0.3.0, released 2026-09-25

Every change since `v0.2.0`. All nine chassis crates move together. It
carries spec 038 (native clients, token lifetimes, and bearer revocation),
spec 045 (receipts and work claims) and spec 046 (named migration sets).
The minor bump follows spec 039 B-1: the `Cell` trait, the manifest schema,
the archive format and the chassis's HTTP surfaces all gain additions, and
two public structs gain fields.

The tested revision is the commit the annotated `v0.3.0` tag names: the
squash merge of this release's pull request on `main` (039 D-18). Its tree
is the tree that pull request's checks ran on (governance, `cargo gate`,
cargo-deny, the packaging proof, and the whole suite against the pinned
rauthy), and the `ci` run on `main` for that commit passed before the tag
was created.

What the tag has not yet proven when this record was written: registry
availability, anonymous image access and consumer deployment. The nine
crates reach crates.io at 0.3.0 only when the tag's `release` run publishes
them and its registry consumer stanza passes. Those outcomes are recorded
in the release notes, not here.

Still true of every published crate, as at 0.2.0: `[patch.crates-io]`
substitutes hiqlite for rahi's own builds only (011 D-12). A consumer
resolving rahi 0.3.0 from crates.io gets hiqlite 0.14.0 without that fix
unless it declares the same section. The move to the patched hiqlite 0.15
line is spec 043, which is not in this release.

- **Native clients (038 B-2, B-3).** The manifest's `[auth]` gains
  `access_token_lifetime_secs` (default 600), `native_refresh_lifetime_secs`
  (default 86,400, applied to rauthy in whole hours) and
  `[[auth.native_clients]]` (`id`, `flows`, `scopes`, `redirect_uris`).
  Each declared client is upserted at every boot as a public PKCE `S256`
  client with RS256 tokens and `default_aud` the cell's origin. Declaring
  one moves the manifest hash, so spec 036 governs the change. A consumer
  that builds `rahi_kernel::manifest::Auth` with a struct literal must add
  the new fields; `Manifest::parse` callers are unaffected, and manifest
  schema stays `1.0.0`.
- **Bearer revocation (038 B-5).** `POST /session/token/revoke` (by the
  token) and `POST /operator/tokens/revoke` (by `jti`, or by `sub`, which
  also ends the grant at rauthy). Entries live `lifetime + 120` seconds in
  the cache group.
- **CSRF on a bearer route (038 B-1).** A request on a declared bearer route
  with an `Authorization` header and no session cookie is exempt from the
  CSRF pair. A request carrying both credentials is refused `400` as
  before.
- **`preflight` (038 B-4).** A `tokens` check reads the access-token
  lifetime back from rauthy and fails when rauthy applies a longer one.

- **`Cell` trait (046 B-1, B-17).** New defaulted method
  `fn migration_sets() -> Vec<MigrationSet>`: the chassis's sets
  (`rahi_store::coordination_set()`, `rahi_store::receipt_set()`) and each
  linked library's. `Cell::migrations()` stays the set `app`, recorded in
  `schema_version` exactly as before. A cell that declares no set behaves as
  it did under 0.2.0.
- **Archive format 2 (046 B-14, B-15).** A backup of a store that records a
  named set is written as format 2, with every set's history under
  `schema.sets`; a 0.2.x binary refuses it. A backup with no named set is
  still format 1 and carries no `sets` key. This binary reads both.
- **Schema (046 B-4).** The `migrate` baseline creates
  `schema_set_version`; no existing `schema_version` row changes.
- **`migrate --plan` (046 B-7).** Prints the cross-set plan and applies
  nothing.
- **`rahi_store::Migration` (046 B-6).** Gains a public `requires` field and
  `Migration::requires(set, min_version)`. A consumer that builds a
  `Migration` with a struct literal must add the field; `Migration::new`
  callers are unaffected.
- **Receipts and work claims (045).** New `rahi_store` surface: `Receipts`,
  `ReceiptKey`, `ContentDigest`, `Work`, `Claim`, `RetryPolicy` and their
  companions, shipped as the set `rahi.receipts` (046 B-11; there is no
  `receipt_migration`). `/metrics` gains the gauge
  `rahi_work_items{processor, state}`, labelled by processor and state only.

## 0.2.0, released 2026-09-20

Every change since `v0.1.0` (`6e06c042df4e9f5b47dc86ee8d40167c2e668b5e`).
All nine chassis crates move together. The minor bump follows spec 039 B-1
because key-set, backup authentication, recovery, and the export API change
compatibility.

The final tested main revision is
`8d686bdf7b10d4ee24357a31b4de25ae87cc5b2a`. On that revision the `ci` run
(governance, `cargo gate`, cargo-deny) and the `image` run (build and smoke
on native amd64 and arm64 runners) both passed, and the whole suite against
the pinned rauthy passed on the identical tree as pull request #71. This
commit adds only that record on top of it, and the annotated `v0.2.0` tag
names this commit.

What the tag has not yet proven at the moment this record was written:
neither registry availability nor anonymous image access nor consumer
deployment. The nine crates reach crates.io at 0.2.0 only when the tag's
`release` run publishes them and its registry consumer stanza passes; the
three images become anonymously pullable only when an owner makes the
packages public in GitHub's package settings, which no workflow can do.
Those outcomes are recorded in the release notes, not here.

**Provenance, reconciled 2026-09-20.** This section was first prepared on
2026-09-17 from the spec 037 merge
`ea6d0da125aaafe0927570410a8a1b0ee9d1286e` and described a tree that no
longer matches `main`. The candidate now carries, in the order they
landed: **037** identity recovery and the live proof; **036** manifest and
schema evolution, with the four fail-open repairs of PR #62 and the
one-snapshot manifest read of PR #64; **042** lifetime identity for
decisions, with the coverage, recovery, single-snapshot and
resident-verification corrections of PRs #66, #67 and #68; and the two
corrections of 2026-09-20, **026**'s stream gauge pairing and **033**'s
boot-budget measurement. The 2026-09-17 preparation text is kept where it
records what was decided then; where it described the release's contents,
it is corrected here.

### Recovery and authentication (spec 037)

- Fresh key sets now carry `backup_passkey.json`, including an ES256 private
  key bound to the public origin and relying party. `supervise` provisions
  a dedicated passkey-only rauthy backup administrator. Backups authenticate
  with its MFA session; rauthy's admin API key alone cannot take a backup.
  `ADMIN_FORCE_MFA` stays enabled and no persistent backup password is kept.
- `first-boot --export` now requires `RAHI_PUBLIC_URL` so the exported key
  set is bound to the intended origin. The Rust API is now
  `rahi_ops::first_boot::export(&dyn EnvReader)`, replacing `export()`.
  Container export instructions use `--entrypoint /usr/local/bin/rahi`.
- App and rauthy backups each serialize local requests, wait out hiqlite's
  sixty-second suppression window, and accept only a new snapshot at or
  after their own trigger second. Existing and future-dated files cannot
  stand in for a fresh backup. One deadline per store covers queueing,
  suppression, trigger, and polling, plus rauthy's login and download:
  120 seconds by default, with `backup_within` for an explicit budget.
  Accepted work retains serialization until it settles after cancellation
  or timeout. Exhaustion returns `Error::Upstream`, not a stale archive.
  A rapid second backup can take about a minute. The two store snapshots
  remain separate instants, not a coordinated cross-store snapshot.
- Restore now hands the pending rauthy snapshot to rauthy's own hiqlite
  restore on the next supervised start. The marker gains optional
  `rauthy_snapshot_applied`; old markers deserialize as pending. A missing
  or unreadable pending source fails closed. Only health of the child given
  that exact source advances the marker, so a later start does not reapply
  it. Application code never opens rauthy's store.
- Additive library surfaces support passkey custody and admin sessions,
  bounded backups, and the prepared restore handoff. `RauthyApi` callers
  taking backups must supply `with_passkey(keys.backup_passkey()?)`.
  The `Cell` trait, manifest schema `1.0.0`, exit-code mapping, archive
  envelope, and chain record format do not change in this release; archive
  key payloads and restore-marker semantics do.

### Upgrade limits

- A pre-037 key set has no `backup_passkey.json`. Restart does not mint one
  into an existing key set. Supervised serving can continue with a named
  warning, but backup refuses until a usable credential is provisioned.
  Neither this release nor 037 supplies an automatic old-key-set migration.
  An old archive is not made recovery-compatible merely by changing the
  binary version. Do not replace an existing deployment's keys with a fresh
  export or delete a data volume as an upgrade procedure.
- Passkeys are origin-bound. The proven restore uses the original origin
  and ports and carries both the private key and its rauthy registration.
  Changing `RAHI_PUBLIC_URL` does not rebind an existing credential.
  Cross-origin recovery, key rotation, and N=3 restore are not delivered
  here. Manifest and schema evolution is now delivered, by spec 036 below.
  Specs 038, 040, and 041 remain unimplemented.

### Manifest and schema evolution (spec 036)

- A manifest change is a chain record. `rahi migrate --adopt-manifest`
  applies the cell's migrations and then, on the leader, appends a
  `manifest.transition` decision carrying `from`, `to`, the adopted
  manifest's canonical JSON, the store's schema version, the binary, and the
  actor. When the booted manifest already is the chain's current one it
  appends nothing and says so. `docker/entrypoint.sh` and
  `deploy/k8s/migrate-job.yaml` pass the flag, so an ordinary deployment
  adopts its manifest in the step that migrates it.
- The boot check moved. `Kernel::boot` compares the booted manifest against
  the chain's **current** manifest (its genesis parent until the first
  transition, then the `to` of the latest one) and a mismatch is
  `Error::Stale`, exit 2, naming both hashes and the command that clears it.
  Before this release a changed manifest was reported as an integrity
  failure and a deployed cell's manifest was frozen at its first boot.
- Verification is re-anchored, not relaxed. `Ledger::open` reads the genesis
  parent from the chain's own stored records rather than from the booted
  manifest, with the cell's ledger key's signatures as the anchor. A broken
  link, a bad signature, or a fork is still `Error::Integrity`, exit 1, and
  still fatal at boot.
- **Chain record format**: a new decision kind, `manifest.transition`. No
  existing record gained a field, and a chain with no transition verifies
  byte for byte as before.
- **Archive format**: `manifest.json` gains `schema`, the store's migration
  history at backup time, and its `manifest_hash` is now the chain's current
  manifest rather than the booted one. An archive written before this
  release carries no `schema`, and its compatibility is established from the
  archived database itself: `restore` reads `schema_version` out of the app
  snapshot (which is the destination's database byte for byte) and judges it
  exactly as it judges a recorded history. There is no restore that was not
  judged. An archive whose payload yields no such evidence is refused with
  `Error::Stale`, exit 2, and the destination is untouched. `--adopt`
  authorizes a manifest difference only; it never bypasses the schema check
  or an integrity check.
- **`Cell` surface**: `Migration` gains `additive` and the builder
  `Migration::additive()`. A migration that does not declare itself additive
  is not additive. `serve` accepts a store ahead of the binary only when
  every applied version above the binary's last is recorded additive, and
  otherwise exits 2 naming the first that is not. Before this release a
  store ahead was served in silence.
- `schema_version` gains `checksum` and `additive` columns, added to an
  existing store in place. A recorded version whose SQL differs from the
  binary's is `Error::Integrity` naming the version, rather than being
  skipped as applied. A row written before this release carries no checksum;
  the first `migrate` under it records the binary's.
- Legacy archives are supported exactly this far: an archived database with
  no `schema_version` table restores on the baseline it proves, and one
  whose `schema_version` table predates this release's `checksum` and
  `additive` columns is refused with `Error::Stale`, exit 2, nothing
  written. A pre-036 archive taken from a store that had applied a migration
  is therefore refused rather than restored.
- `restore` gains `--adopt` and refuses, writing nothing, an archive whose
  schema is ahead across a non-additive migration or whose chain names a
  manifest this binary does not. The Rust API is now
  `rahi_ops::restore::run(&config, &archive, &key, &Compatibility)`;
  `restore::Outcome::Restored` carries a `restore::SchemaEvidence` naming
  what the restore was judged on, `restore::check_compatible` takes the
  archive's parts and returns that evidence, and `restore::schema_checked`
  is gone because a restore that was not checked no longer happens.
- `serve` reports an applied migration whose SQL differs from this binary's
  as `Error::Integrity`, exit 1, naming that version, even when the store is
  also behind the binary. Earlier in this release cycle such a store was
  reported only as stale, and running the named command would have applied
  the pending migration on top of a history the binary cannot vouch for.
- `Ledger::current_manifest` refuses rather than answering an older manifest
  from a read that did not answer. The sealed headers and the resident
  records are read in one statement, each carrying its own row count from
  that snapshot, and neither falls back past what `Ledger::open` verified,
  so a replica cannot boot on a superseded ceiling because a read came back
  empty or because a seal committed while the chain was being read. The
  resident chain is ordered against the root the same snapshot names, so
  evidence taken from two moments is `Error::Integrity` rather than an
  answer. `Ledger::current_manifest_model` is the supported way to recover
  the previous ceiling's text; `migrate --adopt-manifest` reports the grant
  diff as unavailable only when the chain genuinely holds no earlier
  manifest text, never because a read failed.
- A transition retains the adopted manifest whole or adoption is refused:
  a record that would exceed the cell's `ledger.max_record_bytes` is
  `Error::Validation` (exit 1) naming the measured size and the bound, with
  no migration applied and no record appended. Nothing is truncated, moved
  to another field, or reduced to hash-only evidence.

### Upgrade limits (spec 036)

- Everything above is enforced by a binary that carries spec 036. A binary
  built before it has none of these checks and cannot be given them from
  outside; an older binary that *does* carry 036 is a different thing from a
  pre-036 one, and only the former honors the additive rule.
- At N=3 one transition is appended per deploy, by the migration Job, before
  the rollout. Replicas already running the old image keep serving and keep
  stamping the old manifest hash on their decisions: this release offers no
  protection against a replica that is already up, and claims none. A
  replica that **restarts** on the old image after the transition refuses to
  boot.
- `preflight` is unchanged and does not report an unadopted manifest; `serve`
  and `migrate --adopt-manifest` are where that is answered.

### Lifetime identity for decisions (spec 042)

- Every decision now carries a narrow resident identity row that **survives
  sealing**: `(id, identity_digest, record_hash, segment_hash)` in
  `kernel_decision_identity`, written in the same `txn` as the record. The
  identity table's primary key is the arbitration for a duplicate id, the way
  the unique parent index is the arbitration for a lost compare-and-swap.
  Nothing decides a duplicate by reading first.
- The defect this closes: classification used to ask whether the id was
  *resident*, and sealing deletes the row, so past the hot window an appender
  that lost its acknowledgement and retried wrote a **second record under one
  id** while full verification still passed. `Ledger::append` is now lifetime
  idempotent on a covered chain, and a retry of a sealed decision returns the
  original record hash.
- `Ledger::lookup(id)` answers `Resident`, `Sealed`, `Absent`, `Unproven` and
  `Ambiguous` as five different answers. An archive that is missing, corrupt
  or unreadable is `NotFound`, `Integrity` or `Io`, and never `Absent`:
  absence is proven from complete coverage or it is not claimed.
  `Ledger::recover(id, archive)` fetches exactly the one segment body the row
  names and verifies it at full depth before taking a record out of it.
- `Ledger::append_once` returns `Landing { hash, appended_now, sealed_in }`.
  `hash` is durable presence and holds across lost acknowledgements, retries,
  restarts and replicas. `appended_now` is knowledge about the invocation and
  is never `true` for a commit this process did not observe. This is
  exactly-once **append**, never exactly-once **delivery**: a caller that
  needs a side effect exactly once still records its intent in its own
  transaction.
- A negative coverage observation degrades this node's cached verdict where
  it is computed: `Ledger::coverage()` reporting an unstamped resident record
  or an uncovered segment moves the verdict to incomplete, so `lookup` stops
  answering `Absent` and `append` stops admitting an id the chain can no
  longer prove free, on that handle and on every clone sharing it. An append
  already in flight re-consults the backstop before each retry. Only
  `Ledger::recheck_coverage()` restores confidence, and `serve` never calls
  it.
- `Ledger::recover(id, archive)` spans a legitimate seal, wherever the seal
  lands. A record archived between the identity-row read and the
  resident-chain read is recovered from the archive under its original hash
  rather than reported as an integrity failure, by revalidating the same row
  exactly once. A seal landing *inside* the resident-chain read is settled
  differently and needs no revalidation: `Ledger::records()` now takes the
  resident records, their completeness census, and the segments its root is
  decided from in one statement, so the answer comes from one snapshot and a
  seal can only land wholly before or wholly after it. `Ledger::resident_root()`
  takes its unclaimed segments and the archive's size in the same way, and a
  read of either that carries no witness row is refused rather than read as
  an empty archive. Every reader of the resident chain gains this, so
  `ledger verify` and `ledger export` no longer fail on an intact chain that
  a concurrent seal crossed. A record no seal archived and the resident chain
  does not hold is still `Error::Integrity`, no integrity error is retried,
  and no archive failure is converted into an absence.
- `Ledger::recover(id, archive)` now **verifies the resident evidence it
  returns**, which it previously did only for the archived half. A resident
  record whose signature was forged, whose payload was tampered with, or
  whose envelope disagrees with its payload was returned as a recovered
  decision, because the resident path matched the identity row's hash against
  the hash the record *stores* and checked nothing else. Content hashes are
  now recomputed, every signature is checked against the key the cell holds,
  and every payload is checked against its envelope, over the same snapshot
  the returned record comes out of. Ordinary resident recovery still fetches
  no archived body.
- Verification takes its **whole evidence from one snapshot**. The segment
  headers, the hash the resident chain is rooted at, and the resident records
  were three separate reads, and a real seal between the last two made an
  intact chain report an integrity failure. `Ledger::verify_chain` at either
  depth, `Ledger::records`, `Ledger::export_jsonl`, the manifest read and
  resident recovery now all read one statement, with a completeness census
  for each relation from that same snapshot. Genuine damage is unchanged: a
  forged signature and a tampered payload are refused at both depths, a
  corrupt archived body at full depth, and a missing record, a broken link, a
  fork, an ambiguous id and the three archive failures answer exactly what
  they answered before.
- A chain that already spent an id more than once is recorded in
  `kernel_decision_collisions` and never resolved: lookup of such an id
  answers `Ambiguous` with every copy, appends under it are refused, no copy
  is selected, no archived byte is written, and no row of either table is
  ever deleted. Coverage counts records, so such a chain is still fully
  accounted for and `serve` starts on it with the containment per affected id.

### Upgrade limits (spec 042)

- **This is a stop-the-world upgrade.** A chain sealed before this release
  has no identity rows for its archived ids, so `Ledger::open` refuses with
  `Error::Stale` (exit 2) naming `rahi ledger reindex <archive>`, and `serve`
  and every verb that appends refuse with it. Stop every replica, run the
  reindex against the archive while nothing appends, then start the cluster.
- The cutover is **operationally guaranteed, not enforced**. Baseline DDL
  writes no `schema_version` row, so no store version check fences this
  release in either direction, and spec 036 fences nothing here. A new binary
  *detects* an old writer after the fact (a seal that had to create an
  identity row, a resident record met without one), which makes the damage
  visible rather than undone. No mixed-version guarantee is offered.
- There is **no override**: no `--allow-uncovered`, no other flag, argument or
  environment variable starts normal service on incomplete historical
  coverage. `ledger verify`, `ledger export` and `ledger reindex` keep working
  on an uncovered chain and each prints the uncovered count; `preflight`
  reports coverage as a named check and fails on it. A chain whose archive
  has permanently lost a body can never be proven covered and therefore never
  serves again under this release; recovering from that is a separate,
  reserved decision.
- **New permanent resident cost**: one row per decision, forever, on every
  replica and in every snapshot, backup, restore and cluster join. Estimated
  at about 400 bytes per decision; the acceptance ceiling is 800. No supported
  lifetime-decision limit is declared. Size against **every** append to the
  chain, kernel denials included, not only an application's own acts.
- New verb: `rahi ledger reindex <archive>`, the only mutating verb under
  `ledger`. `rahi ledger verify` additionally prints the uncovered segment
  count, the unstamped resident count, the identity row count and the
  collision count at both depths, and exits 1 when a collision is recorded.
- Rolling back to a binary without this release is a one-way door in the
  other direction: it appends unstamped records, coverage breaks again, and
  returning requires another stop and another reindex.

### Streaming metrics (spec 026)

- `rahi_streams_open` is paired with the stream's attachment rather than
  with the process-global observability context. A stream that opened
  before `rahi_edge::obs::init` installed that context and closed after it
  decremented a gauge it had never incremented, so the gauge could go
  negative and `rahi_streams_closed_total` could count a close whose open
  was never counted. A stream is now counted open and counted closed, or
  neither. No metric name, label, or type changed, and the composer, which
  installs observability before the listener accepts, was never exposed to
  the ordering; a library consumer that serves an `Edge` before calling
  `obs::init` was.

### Test and packaging corrections (specs 033, 039)

- The harness's boot-budget test measured a compilation against a boot
  deadline: it opened its measured window before `binary()`, which shells
  out to `cargo build -p rahi-cli`. The budget, the refused configuration
  and the stderr assertion are unchanged; the window now opens after the
  binary is built (033 D-6). No chassis behaviour changes, and no consumer
  surface is affected.
- A tag now publishes `ghcr.io/statecrafting/rahi-hello-cell:X.Y.Z`
  alongside the cell and runtime images, both architectures, never
  `latest`, and smokes the pushed digest rather than a second local build
  (039 D-14). The hello-cell **crate** stays `publish = false`; this is the
  reference app's image, which 039 AC-3 runs spec 034's AC-2 procedure
  against and which no release had ever published.

### Evidence and release tooling since 0.1.0

- The digest-pinned rauthy 0.36.2 live suite refuses missing fixtures with
  `RAHI_REQUIRE_RAUTHY=1`. It proves login, an administered cell audience,
  scoped bearer admission, insufficient-scope refusal, real signed-token
  wrong/missing-audience refusal, restart, and N=1 restore with the original
  user, password, `sub`, note, and ledger head. The production audience
  validator is unchanged. The empty discovery test was removed; image
  smoke tests carry that proof. Live CI remains advisory.
- Prior merged evidence is for `ea6d0da`, not for a published 0.2.0:
  [required CI](https://github.com/statecrafting/rahi/actions/runs/35285071910),
  [amd64/arm64 image builds and smoke tests](https://github.com/statecrafting/rahi/actions/runs/35285071745),
  and the matching implementation's
  [pinned-rauthy suite](https://github.com/statecrafting/rahi/actions/runs/35283741716).
  Tag-based consumer proof, registry consumer acceptance, anonymous image
  pulls, and the published-image walkthrough still require the new release.
- The publisher handles crates.io new-name rate limits with bounded retries.
  The prior 0.1.0 registry proof passed; its recorded GHCR visibility failure
  remains historical evidence, not a claim about new artifacts.
- Governance now pins spec-spine 0.20.0 and checks freshness, staging, and
  coupling at the commit boundary. The consumer status and decision handoff
  documents distinguish implementation, publication, and operational proof.

### Independent limitations, not fixed by this release

- **Lease release:** published hiqlite 0.14.0 can fail after a stale lease
  is released following TTL takeover, and this release does not repair it
  for a consumer. Corrected 2026-09-20: the sentence that stood here said
  "no git, vendor, or patch substitute is introduced", which was true when
  written on 2026-09-17 and was falsified the same day. rahi's workspace
  root now carries a temporary, scoped `[patch.crates-io]` pinning
  `hiqlite` and `hiqlite-wal` to the merge commit of upstream PR #352
  (spec 011 D-12), and `Cargo.lock` resolves them from that git source.
  **A consumer does not inherit it.** `[patch]` is root-workspace metadata,
  carried neither by `cargo publish` nor along a dependency edge, so every
  published crate still declares `hiqlite = "0.14"` and a registry or git
  consumer resolves 0.14.0 without the fix; a consumer that wants it
  declares the same patch in its own workspace root. Rahi's own green test
  runs are therefore evidence about rahi's builds and about nothing a
  downstream consumer executes. Re-checked 2026-09-20: the newest published
  hiqlite is still 0.14.0 of 2026-07-06 and the release request
  [#366](https://github.com/sebadob/hiqlite/issues/366) is still open, so
  011 D-12's removal condition is unmet and the exception stands. See the
  upstream [repair](https://github.com/sebadob/hiqlite/pull/352) for
  context, not as proof that any published package contains it.
- **Full-node restart and a second lease:** stopping a whole node while a
  lease is held, restarting it, and acquiring on that key again within a
  bounded time is **unverified**. No approved spec carries that acceptance.
  It is a different property from the restart 037 proves, which is a reboot
  on a restored volume with the chain verified, and passing that does not
  establish this.
- **Ledger retry identity: closed by spec 042, and carried by this
  release.** Corrected 2026-09-20. This entry previously said lifetime
  idempotence "require[s] a separately governed design", contradicting the
  042 section above, and it predated 042 landing on `main`. The governed
  design exists and shipped: every decision carries a resident identity row
  that survives sealing, the identity table's primary key arbitrates a
  duplicate id inside the append transaction, `lookup` answers presence,
  proven absence, unproven history and proven ambiguity as different
  answers, and `rahi ledger reindex` rebuilds the accounting of a chain
  sealed before it. The limitation as written remains true of **0.1.0 and
  of any artifact built before 042 landed**, and the upgrade is not free:
  see "Upgrade limits (spec 042)" above for the stop-the-world reindex, the
  absence of a mixed-version guarantee, and the permanent per-decision
  resident cost.

Statecraft can evaluate 037's N=1 recovery once 0.2.0 is published, at N=1
only: this release establishes nothing about Kubernetes N=3, which has never
run. Aicortex gains the ledger identity repair from this release and does
**not** gain the hiqlite lease repair or full-node second-lease evidence
from it. Publishing new artifacts changes no consumer dependency or rollout
target.

## 0.1.0, 2026-09-16

The first release: the seven responsibilities of spec 002, carried by nine
crates at one version. A tag publishes the crates to crates.io and the
images to ghcr.io (spec 039 D-11), so a consumer pins `= "0.1.0"` rather
than a commit.

### The contract

- **`Cell`** declares a manifest, migrations, routes, optional operator
  routes, an exposure table, and an optional static directory. `rahi_cli::run`
  turns it into a binary with `serve`, `preflight`, `migrate`, `backup`,
  `restore`, `first-boot`, `supervise`, and `ledger verify | export`.
- **Exit codes**: `0` ok, `1` failure, `2` stale, `3` infrastructure.
- **The manifest names its schema.** `schema_version = "1.0.0"` is required
  at the top of the document, and a manifest naming another major is refused
  (spec 039 B-8). The value is part of what the decision chain is rooted at,
  so a volume whose chain predates this key must be recreated until spec 036
  lands (039 D-4).
- **Decision ids** are `kernel:<nonce>:<node>:<counter>`: the chain head at
  boot, the replica's hiqlite node id, and a counter, so two replicas of one
  chain never mint one id (spec 035 B-6).
- **The environment** gained `RAHI_STATIC_DIR` (the directory the static slot
  serves, spec 039 B-5) and `RAHI_DENIAL_DRAIN_TIMEOUT_SECS` (how long a stop
  drains queued denials, spec 035 B-1).
- **`/metrics`** gained `kernel_decisions_dropped_total` and
  `kernel_decisions_abandoned_total`; `kernel_ledger_failures_total` now
  counts failed appends only (spec 035 B-3).

### Packaging

- All nine chassis crates package: `rahi-types`, `rahi-store`, `rahi-ledger`,
  `rahi-kernel`, `rahi-idp`, `rahi-edge`, `rahi-ops`, `rahi-cli`, and
  `rahi-harness`. The rauthy environment template moved inside `rahi-ops` to
  make that true (spec 039 B-6).
- A tag publishes `ghcr.io/statecrafting/rahi:X.Y.Z` and
  `ghcr.io/statecrafting/rahi-runtime:X.Y.Z`, both architectures, never
  `latest` (spec 039 B-3, D-3).
- An out-of-tree cell builds on the runtime image: its binary at
  `/usr/local/bin/rahi`, its page at `/usr/local/share/rahi/static`
  (spec 039 B-4).
