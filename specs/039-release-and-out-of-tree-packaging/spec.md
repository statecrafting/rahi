---
id: "039-release-and-out-of-tree-packaging"
title: "Releases and out-of-tree packaging: a tagged version a consumer pins, images that exist under the names the manifests use, and a runtime image a cell in another repository builds on"
status: approved
kind: tooling
domain: ops
created: "2026-09-11"
authors: ["Bartek Kus"]
implementation: complete
risk: medium
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "015-kernel-manifest-and-adjudication"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "032-cluster-topology"
  - "034-hello-cell"
establishes:
  - "docker/runtime.Dockerfile"
  - ".github/workflows/release.yml"
  - ".github/publish-crate.sh"
  - "crates/rahi-ops/rauthy.env.template"
  - "CHANGELOG.md"
  - ".github/consumer-cell/"
extends:
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.package" }, nature: additive }
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.dependencies" }, nature: additive }
  - { spec: "031-single-container-packaging", unit: ".github/workflows/image.yml", nature: additive }
  - { spec: "031-single-container-packaging", unit: "docker/Dockerfile", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/kustomization.yaml", nature: additive }
  - { spec: "044-n3-split-composition", unit: "deploy/n3-split/kustomization.yaml", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/statefulset.yaml", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/migrate-job.yaml", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/src/cell.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/README.md", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/manifest.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/tests/manifest.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/testdata/manifests/", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/manifest.toml", nature: additive }
  # The manifest of every crate inherits the workspace version (B-1).
  - { spec: "010-workspace-and-core-types", unit: "crates/rahi-types/Cargo.toml", nature: additive }
  - { spec: "011-store-hiqlite", unit: "crates/rahi-store/Cargo.toml", nature: additive }
  - { spec: "013-ledger-decision-chain", unit: "crates/rahi-ledger/Cargo.toml", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/Cargo.toml", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/Cargo.toml", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/Cargo.toml", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/Cargo.toml", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/Cargo.toml", nature: additive }
  - { spec: "033-dev-substrate-and-harness", unit: "crates/rahi-harness/Cargo.toml", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/Cargo.toml", nature: additive }
  # Every manifest names the schema it was written for (B-8).
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/tests/common/mod.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/testdata/manifest.toml", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/testdata/oidc/", nature: additive }
  - { spec: "035-denials-survive-shutdown", unit: "crates/rahi-cli/tests/shutdown.rs", nature: additive }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-cli/tests/stop_outcome.rs", nature: additive }
  # The static directory, the page in the image, and the render's images.
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/tests/cli.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "docker/smoke.sh", nature: additive }
  - { spec: "032-cluster-topology", unit: "scripts/k8s-validate.sh", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/secret.example.yaml", nature: additive }
  # The template's new home is hashed where it lives (B-6).
  - { spec: "001-agentic-harness", unit: "spec-spine.toml", nature: additive }
references:
  - { unit: { kind: file, path: "docs/design/01-consumer-contract.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/00-lineage.md" }, role: context }
summary: >
  The thesis says consumers depend on published crates and pin a version
  (002 D5), and nothing is published: no tag, no release, no crate, no
  image. The one route that works is a git dependency pinned to a sha.
  cargo package fails on rahi-ops because it includes a template from
  outside the crate, which also blocks rahi-cli, the crate that carries
  Cell. The deploy manifests name ghcr.io/bartekus/rahi:latest, a
  namespace and a tag no workflow produces. The image recipe builds only
  a package of this workspace, and a cell's static directory named under
  CARGO_MANIFEST_DIR does not exist in the image (hello-cell's page answers
  404 there). This spec defines the version and the release, publishes
  the images a tag builds under the names the manifests use, adds a
  runtime image an out-of-tree cell builds on, makes static assets exist
  in the image, makes the crates packageable, and proves the consumer
  stanza on every release.
---

# 039: Releases and out-of-tree packaging

## 1. Purpose

Verified on 2026-09-11 at `444bcf8`:

- `github.com/statecrafting/rahi` is public; no tag, release, crate, or
  image exists. Every crate declares `0.1.0` on its own; the workspace
  declares no version.
- A consumer outside the repository builds, boots, writes through the
  kernel, and is denied, from `rahi-* = { git = ..., rev = <sha> }` with
  rustc 1.96. Its lockfile re-resolves 20 packages differently from
  rahi's.
- `cargo package --workspace` fails on `rahi-ops`:
  `crates/rahi-ops/src/rauthy_env.rs:19` includes
  `docker/rauthy.env.template`, which is outside the package.
- `image.yml` would push `ghcr.io/statecrafting/rahi:<tag>` on a `v*` tag
  and never `latest`; `deploy/k8s` and `deploy/README.md` name
  `ghcr.io/bartekus/rahi:latest`.
- `docker/Dockerfile` builds `-p $RAHI_PACKAGE` from this workspace. The
  hello-cell image serves `404` for its page, because
  `static_dir()` names `/src/apps/hello-cell/web`, which the runtime stage
  never copies; spec 034's AC-2 procedure fails at "see the page".
- aicortex requires rahi from a registry by exact version (its 010 D-1);
  hqgit and Statecraft will pin something. They need a name that exists.

## 2. Territory

A release workflow and a runtime image recipe, the rauthy environment
template moved inside `rahi-ops`, and additive changes to the workspace
manifest (010), the image workflow and recipe (031), the deploy manifests
(032), the serve composition (030), and hello-cell's static directory
(034).

## 3. Behavior

- **B-1 (one version).** `[workspace.package] version` is the version of
  every chassis crate, inherited. The chassis crates are the nine a
  consumer can depend on: `rahi-types`, `rahi-store`, `rahi-ledger`,
  `rahi-kernel`, `rahi-idp`, `rahi-edge`, `rahi-ops`, `rahi-cli` (which
  carries `Cell` and `run`), and `rahi-harness`. Pre-1.0, a minor bump may
  change the consumer contract and a patch bump may not. The consumer
  contract is the
  `Cell` trait, the manifest schema, the environment surface, the exit
  codes, the archive format, the chain record format, and the chassis's
  HTTP surfaces (`/auth`, `/session`, `/.well-known`, `/operator`,
  probes).
- **B-2 (a release).** A release is an annotated tag `vX.Y.Z` on a `main`
  commit whose `make ci` passed. `CHANGELOG.md` names every change to the
  consumer contract under its version, and the release updates
  `docs/design/01-consumer-contract.md` to the commit it tags. A release
  publishes all nine chassis crates to the crates.io registry at the
  tag's version, so a crate version, a tag, and the images of B-3 name one
  release (D-1). Publication is a step a human takes at the release
  checkpoint; nothing in this spec's build publishes.
- **B-3 (the images a tag builds).** On a tag, `image.yml` publishes
  `ghcr.io/statecrafting/rahi:X.Y.Z` (the empty cell) and
  `ghcr.io/statecrafting/rahi-runtime:X.Y.Z` (B-4), public, both
  architectures. `deploy/k8s` names `ghcr.io/statecrafting/rahi` and a
  version, never `latest`, and a consumer pins an image by that version
  and its digest.
- **B-4 (the runtime image).** `docker/runtime.Dockerfile` is the runtime
  stage of `docker/Dockerfile` on its own: the pinned rauthy by digest, the
  non-root user, `/data`, the entrypoint, and no cell. A cell in another
  repository builds its binary and adds it at `/usr/local/bin/rahi`, and
  its static directory at `/usr/local/share/rahi/static`. `docker/Dockerfile`
  builds this workspace's cells on the same base, so there is one runtime.
- **B-5 (static assets exist where they are served).** The composer
  serves `RAHI_STATIC_DIR` when it is set and names a directory, and the
  cell's `static_dir()` otherwise. The runtime image sets
  `RAHI_STATIC_DIR=/usr/local/share/rahi/static`, and `docker/Dockerfile`
  copies a workspace cell's static directory there. hello-cell's page
  answers `200` in its image.
- **B-6 (packageable crates).** The rauthy environment template lives in
  `crates/rahi-ops/`, and `cargo package --workspace --locked` passes in
  `release.yml` on every pull request, for all nine chassis crates, and
  locally before a release.
- **B-7 (the consumer stanza, proven).** `release.yml`, on a tag, builds a
  scratch cell outside the workspace from `rahi-* = { git = ..., tag =
  "vX.Y.Z" }`, runs `first-boot`, `migrate`, and `serve` with
  `RAHI_RAUTHY_MODE=none`, and asserts `/readyz`, one governed write, one
  ledgered denial, and `ledger verify`. The git-tag stanza is the proof
  available before publication; once a release is published, the same job
  proves the registry stanza (`rahi-* = "X.Y.Z"`), and a consumer's
  acceptance that needs a published crate is not passed before then (D-1).
- **B-8 (the manifest schema version).** `rahi_types::MANIFEST_SCHEMA_VERSION`
  is either read by `Manifest::parse` from the manifest it parses, so a
  manifest names the schema it was written for, or deleted; today it is
  declared and read by nothing. D-2 selects the first: a manifest names
  its schema version, `Manifest::parse` refuses a manifest that names none
  or names a major other than `MANIFEST_SCHEMA_VERSION`'s, and unknown
  sections stay refused at every level (015 B-1).

## 4. Functional requirements

- **FR-001.** `cargo package --workspace --locked` exits 0.
- **FR-002.** `scripts/k8s-validate.sh` refuses a render whose image is
  `:latest` or outside `ghcr.io/statecrafting/`.
- **FR-003.** A serve test asserts `RAHI_STATIC_DIR` wins over
  `static_dir()` and that a missing directory is a startup error naming
  it, not a silent `404`.
- **FR-004.** The image smoke test (031) asserts hello-cell's `/` answers
  `200` in its image.
- **FR-005.** `release.yml`'s consumer job passes on the tag that lands
  this spec.
- **FR-006 (the manifest names its schema).** Added 2026-09-12 (D-2).
  Kernel manifest tests refuse a manifest that names no schema version, one
  that names another major, and one with an unknown section, each with a
  named `Error::Validation`, and accept one that names the same major with
  another minor. hello-cell's manifest names the version.

## 5. Acceptance criteria

- **AC-1.** `make ci` exits 0, `cargo package --workspace --locked` exits
  0, and `scripts/k8s-validate.sh` passes.
- **AC-2.** A `v*` tag publishes both images and they pull anonymously.
  An operator check, since it needs the registry.
- **AC-3.** Spec 034's AC-2 procedure passes end to end against the
  published hello-cell image: the page, a login through rauthy.
- **AC-4.** Added 2026-09-12 (D-1). After a human publishes a release, all
  nine chassis crates resolve from crates.io at the tag's version and
  `release.yml` proves the registry stanza. An operator check at the
  release checkpoint; until it passes, no document in this repository
  calls a crate published, and no consumer's published-only acceptance is
  marked passed.

## 6. Out of scope

- Helm packaging (032).
- A stamp, template, or upgrade verb (thesis §6).
- Signing images or crates (a later supply-chain spec).
- Publishing `hello-cell` (`publish = false` stays).
- The act of publishing: a human publishes at the release checkpoint
  (D-1); the build implements and tests packaging locally.

## 7. Resolved decisions

The owner decided the publication question and B-8 on 2026-09-12 (decisions
RH-05 and RH-06 of the revision-3 register), and approved the spec on
2026-09-16 (D-3), closing the three questions this section had left open.

- **D-1 (2026-09-12, owner decision RH-05; registry publication).** The
  question was whether chassis crates go to crates.io at each tag, which
  aicortex's 010 D-1 needs, or consumers pin git tags only. The owner chose
  registry publication for all nine chassis crates, `rahi-cli` included
  (aicortex 010 B-2 and hqgit 003 B-2 both omit it, and a cell cannot be
  built without it), with release tags whose version matches the crates'
  and pinned images. It fits the published-dependency expectation of
  aicortex 010 and hqgit 003. This spec's build implements and tests
  packaging locally (B-6, FR-001); publication itself follows the release
  checkpoint and is a human's step (B-2, AC-4). Consumers may prepare their
  code against the planned version, but none marks an acceptance that needs
  a published crate as passed before a release exists. Publishing
  `rahi-cli` needs `rahi-ops` to package, so B-6's template move is now on
  this spec's critical path; the claim-list edit it needs still waits on
  the approval listed below.
- **D-2 (2026-09-12, owner decision RH-06; B-8).** The manifest schema
  version is wired and validated, not deleted: a manifest names the schema
  it was written for and `Manifest::parse` refuses a missing value or
  another major (FR-006). Unknown sections stay refused. The capability
  vocabulary's evolution rule is recorded where the vocabulary lives, spec
  015 D-9. Noticed for the build session and not decided here: the parsed
  model is what `Manifest::hash()` covers (015 D-1), so a new manifest
  member moves the hash of every manifest that gains it, and a volume whose
  chain was rooted before the change refuses to boot until spec 036 lands
  or the volume is recreated. The build session records which, and names
  the member and its TOML key.

- **D-3 (2026-09-16, owner decision; approval).** The owner approved this
  spec and answered the three questions this section left open, so nothing
  in it waits on a further flip.
  - **The runtime image stands (B-4).** A cell in another repository builds
    on `ghcr.io/statecrafting/rahi-runtime:X.Y.Z` rather than copying a
    Dockerfile into its own tree, so the pinned rauthy, the non-root user,
    `/data`, and the entrypoint are patched in one place. Rejected: a
    Dockerfile each consumer vendors, which drifts from the rauthy the
    chassis pins.
  - **The template moves (B-6).** `docker/rauthy.env.template` becomes
    `crates/rahi-ops/rauthy.env.template`, which removes it from spec 031's
    `establishes` and from the `docker/*.template` hashed input, the kind of
    claim-list edit spec 034 D-10 made. It is on the critical path: without
    it `cargo package` fails on `rahi-ops`, so neither it nor `rahi-cli`
    can be published, and RH-05 cannot be met.
  - **`latest` is never published.** A tag pushes `X.Y.Z` only, `deploy/k8s`
    names a version, and FR-002 makes the validation script refuse a render
    that names `:latest` or an image outside `ghcr.io/statecrafting/`.
  - The first release is `v0.1.0`: the version every crate already declares,
    and the one aicortex pins (`rahi-* = "=0.1.0"`, its 010 D-1).

- **D-4 (2026-09-16, build session; the member D-2 asked this build to
  name).** The manifest schema version is `Manifest::schema_version`, the TOML
  key `schema_version` at the document root, above the first table. It is
  `Option<String>` in the type so that a manifest naming none is refused by a
  message about the schema rather than by serde's about a missing field;
  `validate` refuses a missing value, a value that is not
  `MAJOR.MINOR.PATCH`, and a major other than
  `rahi_types::MANIFEST_SCHEMA_VERSION`'s, and reads a later minor of the
  same major. The consequence D-2 noticed holds: the member is inside
  `Manifest::hash` (015 D-1), so every manifest's hash moved, and a volume
  whose chain was rooted before this change refuses to boot with
  `Error::Integrity` until spec 036 lands or the volume is recreated. Nothing
  is deployed from this repository and no image is published, so the volumes
  that exist are development ones: `docker/.data` under the compose file and
  whatever a contributor kept. Delete them. Rejected: leaving the member out
  of the hash, which would let a cell change the schema it claims without the
  chain noticing, and the chain's whole purpose is to notice.
- **D-5 (2026-09-16, build session; reads B-4's "one runtime").** Docker has
  no include, so `docker/runtime.Dockerfile` repeats `docker/Dockerfile`'s
  runtime stage rather than either file building on the other, and
  `image.yml` refuses a build whose two `ARG RAUTHY_IMAGE` lines differ. That
  is what keeps them one runtime. Rejected: `docker/Dockerfile` building
  `FROM ghcr.io/statecrafting/rahi-runtime`, which cannot build before that
  image is published and would make a local `docker build` reach the
  registry, against spec 031's acceptance.
- **D-6 (2026-09-16, build session; reads B-5).** `RAHI_STATIC_DIR` wins over
  the cell's `static_dir()`, and a directory either of them names that does
  not exist is `Error::Config` at boot: `serve` checks it before the store is
  opened, so the failure costs nothing and names the path. An image always
  carries the directory (the recipe creates it), so a cell built without
  `RAHI_STATIC_SRC` serves `404` for its page rather than refusing to start;
  that is the empty cell's ordinary case and hello-cell's warning.
- **D-7 (2026-09-16, build session; reads B-7).** The consumer cell is three
  files in `.github/consumer-cell/`, not a heredoc inside the workflow: a
  heredoc in a YAML block scalar cannot close at column zero, and a fixture
  in the tree is reviewable, hashed, and diffable. `release.yml` copies it
  and substitutes `__REPO__`, `__KEY__` (`rev` or `tag`), and `__REV__`. The
  job runs on a tag and on `workflow_dispatch`, so the stanza can be proven
  against a commit before anyone tags it; FR-005 is the run on the tag
  itself.
- **D-8 (2026-09-16, build session; what a release still needs from a
  human).** This build publishes nothing and cannot: `cargo publish` and the
  tag push are the human's steps at the release checkpoint (D-1), in
  dependency order `rahi-types`, `rahi-store`, `rahi-ledger`, `rahi-kernel`,
  `rahi-idp`, `rahi-edge`, `rahi-ops`, `rahi-cli`, `rahi-harness`. A version
  bump edits two places, `[workspace.package] version` and the `version` of
  each `rahi-*` entry in `[workspace.dependencies]`, so `release.yml`
  refuses a tree where they disagree, and refuses a tag that does not name
  the version the crates carry.

- **D-9 (2026-09-16, build session; what this build could not run).** AC-1
  passed here: `make ci`, `cargo package --workspace --locked`, and
  `scripts/k8s-validate.sh` all exit 0, and FR-001 through FR-004 and FR-006
  have tests that run in CI. Three criteria need a release that does not
  exist yet and are recorded rather than run, the way spec 032 D-1 records
  its rollout check: AC-2 (a `v*` tag publishes both images and they pull
  anonymously), AC-3 (spec 034's AC-2 procedure against the published
  hello-cell image), and AC-4 (the nine crates resolve from crates.io and
  `release.yml` proves the registry stanza). FR-005 is the same: the consumer
  job runs on the tag. What this build could prove locally, it did: the
  runtime image builds and carries rauthy, the entrypoint, the non-root user,
  an empty `/usr/local/share/rahi/static`, and no cell; hello-cell's image
  builds with `RAHI_STATIC_SRC` and `docker/smoke.sh` with `SMOKE_PAGE=1`
  answers `200` for its page. Until a human tags and publishes, no document
  in this repository calls a crate published (D-1).

- **D-10 (2026-09-16, build session; what the consumer job had to learn).**
  Run against a local build of the fixture before it was written into the
  workflow, the cell answered `403` to its granted write. The refusal was
  spec 020 B-4's double-submit check, not the kernel: an unsafe method needs
  the CSRF cookie echoed in `X-CSRF-Token`, and `/readyz` mints no cookie
  because the probes are mounted outside that layer (020 B-2). The job now
  does what a page does: a safe request on a guarded route first, which is
  also the denial assertion, then the write with the cookie and the header.
  A consumer reading `docs/design/01-consumer-contract.md` meets the same
  rule. Proven locally against path dependencies (the code of the fixture)
  before the tag proves the git stanza: `/readyz` ready, `403` with
  `kernel:<nonce>:1:000000000000`, `200` and `wrote 1`, a clean stop, and
  `ledger verify` with two resident records.

- **D-11 (2026-09-16, owner decision; supersedes the mechanism of B-2 and
  D-8).** B-2's last sentence and D-8 made `cargo publish` a command a
  human runs locally at the release checkpoint, and the first `v0.1.0` tag
  was pushed under that reading. The owner reviewed the seven sibling
  statecrafting Rust repositories and found the opposite already
  established: `spec-spine`, `attest-ledger`, `action-gate`,
  `canonical-keysort-json`, `tenant-emit`, `tenant-tail`, and
  `trust-window` each publish from a tag-gated `publish-crates` job in
  their `release.yml`, over `secrets.CARGO_REGISTRY_TOKEN`, idempotent on
  an already-published version. This repository already carries that
  secret. The owner chose the house mechanism, so rahi publishes the way
  its siblings do rather than by a local command whose evidence lives only
  on one machine. What does not change is whose act a release is: the
  human still tags, and the tag still drives publication, exactly as B-3
  already had it drive the images. B-2's and D-8's text is left as written
  so the record shows what was asked as well as what was done; the
  mechanism they name is superseded here and nowhere else. Two
  consequences. `publish-crates` needs `package` and `consumer`, so a tag
  that cannot package or compose publishes nothing, and publication is no
  longer reversible by a human's choice not to run a command: a `v*` tag is
  the irreversible act. And AC-4 becomes provable rather than recorded:
  D-9 deferred it because `release.yml` proved only the git stanza, and
  `consumer-registry` now builds the same cell from `= X.Y.Z` on crates.io
  after `publish-crates` succeeds. The proof body both jobs run moved to
  `.github/consumer-cell/prove.sh` so the two stanzas carry one evidence
  path, and `.github/publish-crate.sh` holds the idempotent publish,
  matching `attest-ledger`'s factoring.

- **D-12 (2026-09-16, build session; what the first release found).** The
  `v0.1.0` run published all nine crates and `consumer-registry` proved the
  registry stanza, so **AC-4 passes**: a cell built outside this workspace
  from `= "0.1.0"` booted, was denied with a decision id, wrote, and
  verified a two-record chain. D-9 had recorded AC-4 as unrunnable; it is
  run now. Two things the release taught. First, crates.io rate-limits the
  creation of new crate *names* much harder than new versions, so a first
  release of nine at once meets a `429` that no later release will: six
  names went through, then `rahi-ops`, `rahi-cli`, and `rahi-harness` each
  needed their own window, costing three red runs that the idempotent skip
  made safe to retry but could not avoid. `.github/publish-crate.sh` now
  reads the moment the body names and waits for it, bounded to four
  attempts and half an hour, so the job finishes on its own. Second,
  **AC-2 does not pass**: `image.yml` built and pushed both images on the
  tag, but the GHCR packages are created private, and an anonymous
  manifest fetch answers `403` where the same fetch against
  `ghcr.io/sebadob/rauthy:0.36.2` answers `200`. B-3's "public" is a
  property of the package, not of the push, and nothing in a workflow can
  set it: making a package public is an owner action in GitHub's package
  settings. AC-2 and AC-3 (which pulls the hello-cell image) stay open
  until the owner takes it, and no document here calls the images public
  meanwhile.

- **D-13 (2026-09-17, release preparation under B-1 and B-2).** The
  coordinator selected 0.2.0 under Bart's standing build, push, PR, merge,
  and release authority for completed 037 at
  `ea6d0da125aaafe0927570410a8a1b0ee9d1286e`. Its key-set, backup
  authentication, recovery, and export API changes cross the consumer
  compatibility boundary, so B-1 requires a minor release; 0.1.1 is
  rejected. This is maintenance of the completed release mechanism, not a
  new lifecycle completion. The inherited version, nine internal version
  requirements, lockfile, changelog, README, and current consumer guidance
  move together. The added `workspace.dependencies` edge makes D-8's
  second version-edit surface explicit; no third-party pin changes.
  Existing key sets are not relabeled compatible: backup needs an
  origin-bound passkey, and neither automatic old-key-set migration nor
  cross-origin recovery is supplied. Historical records remain intact.

  This preparation commits no invented release SHA. The consumer contract
  retains B-2's in-repository release identity through a prospective
  [`v0.2.0` source link](https://github.com/statecrafting/rahi/tree/v0.2.0).
  After publication, the release revision is the tested merged `main`
  commit to which the annotated `v0.2.0` tag resolves. The link asserts no
  publication; the coordinator's exact SHA and date in forge metadata
  supplement this identity. The preparation names the real 037 merge as
  its implementation basis and labels 0.2.0 a
  candidate. AC-2 through AC-4 and FR-005 must be checked for the new tag;
  0.1.0's evidence cannot pass them for 0.2.0. Local Cargo packaging can
  stage sibling versions; an out-of-tree proof using extracted packages
  and explicit Cargo path patches for only those nine candidate crates is
  packaging evidence, never registry publication. hiqlite and all other
  dependencies remain published registry packages.

  Release and image triggers were read before editing: publication is
  gated on `v*`; main builds and smokes images without pushing them. No
  production deployment trigger is present in these workflows. Deployment
  references stay at their existing 0.1.0 target. A new artifact is not a
  consumer rollout. The changelog and consumer guidance disclose the
  independent hiqlite 0.14.0 stale-release defect after TTL takeover,
  unverified full-node second-lease restart, and resident-only ledger ID
  classification after sealing. Neither 037 nor this release fixes them;
  lifetime idempotence needs separately governed design and migration.
  Drafts 036, 038, 040, and 041 and the lease/ledger implementation remain
  untouched. This decision changes no requirement and grants no waiver.

- **D-14 (2026-09-20, correction session; reads AC-3 against B-3 and §6).**
  AC-3 runs spec 034's AC-2 procedure "against the published hello-cell
  image", and no such image had ever been published: `image.yml` builds
  `hello-cell:smoke`, smokes its page for FR-004, and pushes only
  `rahi:X.Y.Z` and `rahi-runtime:X.Y.Z`. AC-3 was therefore unsatisfiable
  by construction, for `v0.1.0` as much as for this release, and D-12's
  reading that it was waiting only on the owner's GHCR visibility action
  was incomplete: the artifact did not exist either.

  §6 excludes "Publishing `hello-cell` (`publish = false` stays)". Its
  parenthetical names the Cargo manifest key, which is at
  `apps/hello-cell/Cargo.toml:10` and governs crates.io alone, so that
  exclusion is about the **crate**. Read that way, §6 and AC-3 are both
  true as written: the crate is never published to the registry, and the
  image AC-3 names is published to GHCR. The alternative reading, that §6
  excludes the image too, would make an approved acceptance criterion
  impossible to satisfy by any means, which is not a reading an approved
  criterion can bear. No requirement text is amended here; B-3's sentence
  stays true, since publishing a third artifact does not falsify a
  statement about two.

  A tag therefore also publishes
  `ghcr.io/statecrafting/rahi-hello-cell:X.Y.Z` on the existing release
  path: the same `build` matrix, the same `docker/Dockerfile` with the
  three build args the smoke already uses, pushed by digest per
  architecture and joined by the same `manifest` job, gated on `refs/tags/v`,
  and never `latest`. The published digest is then pulled back and smoked
  with `SMOKE_PAGE=1`, so the artifact AC-3 is run against is the artifact
  that was tested rather than a second build of the same recipe; the cell
  and runtime images do not do this today and are left as they are, since
  changing them is not this correction's business. `deploy/k8s` is
  untouched and stays pinned at its existing 0.1.0 target (D-13). AC-3 also
  needs a real login through rauthy, which is an operator step 034 D-1
  already recorded as such, and both AC-2 and AC-3 still need the packages
  made public, which is an owner action in GitHub's package settings that
  no workflow can take (D-12).

- **D-15 (2026-09-20, correction session; reads AC-2 and B-3 against what
  the workflow actually tested).** The same build-versus-published gap
  D-14 closed for hello-cell was open for the cell and runtime images, and
  had been since `v0.1.0`. `image.yml` smoked `rahi:smoke`, a locally
  loaded build, and then *built again* for the push. Two builds of one
  recipe from one cache are very probably identical bytes, and "very
  probably identical" is not what AC-2 claims. Every published artifact is
  now pulled back by the digest that was pushed and exercised as itself.

  The instrument differs by artifact, because the artifacts differ. The
  cell image is a cell, so it is smoked: temp volume, `/readyz`, discovery
  through the proxy, the issuer asserted, clean exit on SIGTERM. The
  runtime image **has no cell and cannot boot alone** (B-4), so expecting
  a boot from it would be the wrong instrument and a failure there would
  mean nothing. What B-4 claims of it is its contents and that a consumer
  can build on it, so both are checked against the pushed digest: that it
  carries no `/usr/local/bin/rahi`, that the pinned rauthy, the entrypoint
  and an empty static slot are present, that it runs as uid 10001, and
  that `RAHI_DATA_DIR`, `RAHI_RAUTHY_BIN` and `RAHI_STATIC_DIR` are the
  values a consumer inherits; and then a consumer is composed on it from
  the two published digests, adding a binary at `/usr/local/bin/rahi` and
  a page at the static directory exactly as B-4 describes, and that is
  smoked. The runtime is therefore proven by use, not only by inspection.

  **Architecture.** These steps run inside the `build` matrix, whose two
  jobs are native runners (`ubuntu-latest` for amd64,
  `ubuntu-24.04-arm` for arm64), and each asserts against
  `steps.*.outputs.digest` for its own platform. The evidence is native
  execution bound to one platform digest and establishes nothing about the
  other; nothing here runs under emulation, and no claim about one
  architecture is derived from a run on the other. B-3's "both
  architectures" is a property of the manifest list rather than of either
  job, so the `manifest` job asserts that each of the three published tags
  resolves to both `linux/amd64` and `linux/arm64`. A tag that silently
  published one architecture now fails there instead of being found by a
  consumer on the other.

  What this does not reach: AC-2 also requires the images to **pull
  anonymously**, which is a package visibility setting and an owner action
  (D-12), and these checks run authenticated inside the workflow. A green
  `image` run is evidence that the published bytes are correct, never that
  they are public.

- **D-16 (2026-09-20, release coordination under B-1 and B-2).** The 0.2.0
  CHANGELOG section carried an instruction rather than a fact: the
  coordinator "must record the final tested main revision and release date
  when creating the annotated `v0.2.0` tag". Both are now known, so the
  instruction is replaced by what it asked for. The revision recorded is
  `8d686bdf7b10d4ee24357a31b4de25ae87cc5b2a`, the merge of this spec's
  reconciliation, chosen because it is the last revision on `main` whose
  `ci` and `image` runs both passed and whose tree the live suite had
  already run against as pull request #71. The release-revision commit adds
  only that record on top of it and is what the tag names, so the tagged
  tree and the tested tree differ by this paragraph alone.

  Two alternatives were rejected. Tagging `8d686bd` directly would leave
  the released tree saying "release candidate (not published)", which the
  tag falsifies. Recording the revision after the tag would put the fact in
  a commit no release artifact contains.

  The paragraph denying registry availability and consumer deployment is
  kept rather than deleted with the heading, because at the moment that
  commit is written neither is true: the nine crates reach crates.io only
  when the tag's `release` run publishes them and its registry consumer
  stanza passes (AC-4), and the three images pull anonymously only after an
  owner changes package visibility (AC-2, D-12), which no workflow can do.
  A release heading is not evidence of either; the release notes record
  those outcomes when they occur.

- **D-17 (2026-09-20, release checkpoint; AC-3 run against the published
  artifact).** AC-3 was executed against
  `ghcr.io/statecrafting/rahi-hello-cell:0.2.0`, pulled by digest
  `sha256:494a566d1ea97aa348a0ccbe0adda4a87522f0b67a87518a46f980d68b66f06b`
  with docker credentials forced off, so the artifact under test is the
  published one and the pull was anonymous. The cell answered `/readyz`,
  `/` and `/.well-known/openid-configuration` with 200; `/api/notes` was
  401 before login; a full authorization-code login with PKCE through the
  cell's own `/auth` proxy succeeded, rauthy logging `JWT Token issued
  hello-cell (authorization_code)`; `/api/notes` was then 200, and an
  authenticated `POST` returned 201 with the note stamped `revision: 1`.
  The login was driven by `rahi-harness` **0.2.0 resolved from crates.io**
  (`source = "registry+https://github.com/rust-lang/crates.io-index"`), so
  the same run is also an out-of-tree registry-consumer proof.

  Running it found a defect in the procedure D-14 added: it published
  `-p 8080:8080`, but the image exposes **8443** (`docker/Dockerfile`
  `EXPOSE 8443`, and `docker/smoke.sh` maps `${port}:8443`), so the
  documented command could not serve the page at all. Corrected to
  `-p 8080:8443`, with the reason stated in the README rather than left as
  a bare number, and the bootstrap-administrator note added because the
  login step needs an account and the container prints one only on first
  boot. This is a documentation correction; no behavior, functional
  requirement or acceptance criterion changes.

  What this does not reach: AC-2 is still unsatisfied. `rahi-hello-cell`
  became public on creation because a new package inherits the public
  repository's visibility, but `rahi` and `rahi-runtime` predate it and
  remain private: with credentials forced off both answer `unauthorized`,
  and AC-2 names those two images. That remains the owner action D-12
  records.

- **D-18 (2026-09-25, release coordination under B-1 and B-2; the 0.3.0
  release, granted by the owner's work order of 2026-09-25).** 0.3.0
  carries 038, 045 and 046. All nine versions and internal requirements
  move to 0.3.0, and `deploy/k8s/kustomization.yaml` moves its `newTag` to
  `0.3.0`: it still named `0.1.0`, which B-3's "names a version" permits
  but which pointed a fresh deployment at an image two releases old. The
  0.3.0 changelog section also records 038, which merged after `v0.2.0`
  and had been left out of the drafted section.

  Unlike 0.2.0 (D-16), the release lands as one pull request, and the tag
  names its squash merge directly. The repository allows squash merges
  only, so the tested pull-request tree becomes one `main` commit with the
  same tree, and the `ci` run on that commit passes before the tag is
  created: B-2's "a `main` commit whose `make ci` passed" is met by the
  tagged commit itself, with no record-only commit between the tested tree
  and the tag. The record therefore names the tested revision as "the
  commit the tag names" rather than by hash, because a commit cannot
  contain its own hash; the hash is stated in the annotated tag's message
  and the release notes. Rejected: D-16's second commit, which makes the
  tagged tree differ from the tested one by a paragraph and costs a second
  full CI cycle for no additional evidence; and recording the hash after
  the tag, which D-16 already rejected.

- **D-19 (2026-09-26, owner release grant; 0.4.0).** The owner explicitly
  granted preparation, merge, signed tag, publication and anonymous
  verification of 0.4.0 after PR 91 is complete and green. The release
  carries spec 043 at the `in-progress` boundary D-22 authorizes, uses
  exactly `hiqlite-patched`, `hiqlite-wal-patched` and
  `hiqlite-derive-patched` `0.15.0-patched.3`, publishes all nine chassis
  crates and all three images, and proves a registry-only consumer with no
  path, Git or patch override. Patched.4 is excluded. The release record,
  README and consumer contract state D-12's two limits, D-20 (c)'s unclean
  shutdown limit, D-21 (c)'s three unexecuted live legs and the lease-wake
  behavior. The annotated signed tag is the publication checkpoint. A
  GitHub Release object remains owner-only and is not created by this grant.

- **D-20 (2026-10-06, release coordination under B-1 and B-2; 0.5.0).**
  The owner's work order of 2026-10-05 and 2026-10-06 ("Approve all;
  proceed with increased velocity development", then a prioritized list of
  three rollout problems: the backup admin's refused login, and spec 048's
  and 043's fixes "merged but not released") is taken as the grant to
  prepare, merge, tag and publish the release that carries those fixes, as
  D-19 did for 0.4.0. The version is 0.5.0, not 0.4.1: since `v0.4.0`,
  `rahi-ops` removed `create_legacy_fence` and `create_supervisor_fence`
  and changed `build_supervisor_fence`'s return type (043 D-28, D-29), and
  spec 048 changed the verbs' exit behavior on a signal, both changes to
  public items B-1 allows only at a minor bump. The release lands as one
  pull request and the tag names its squash merge (D-18). The release
  record, README and consumer contract state 043's remaining gaps. No
  GitHub Release object is created.

- **D-21 (2026-10-08, release coordination under B-1 and B-2; 0.6.0).**
  The owner's work order of 2026-10-08 ("Build rahi spec 047, then cut
  0.6.0 (040, 043, 047, 049) and notify the aicortex session") is taken as
  the grant to prepare, merge, tag and publish 0.6.0, as D-20 did for
  0.5.0. It carries specs 040, 047 and 049 and spec 043 complete with the
  owner's D-36 waivers. The version is 0.6.0, a minor bump: the `Cell`
  trait gains three defaulted methods, `rahi_cli::serve::Composed` gains a
  public field and `rahi_ops::stop::Reason` gains variants, which B-1
  allows only at a minor bump. The release lands as one pull request and
  the tag names its squash merge (D-18). No GitHub Release object is
  created.

- **D-22 (2026-10-15, release coordination under B-1 and B-2; 0.7.0).**
  The owner's grant of 2026-10-15 ("build ship and shepherd any still
  unfinished specs followed by 0.7.0 release") is taken as the grant to
  prepare, merge, tag and publish 0.7.0, as D-21 did for 0.6.0. It carries
  spec 041 complete, spec 044's built half at `implementation:
  in-progress` (remote identity, the split overlay and its validation, and
  044 D-11's raft log sync), spec 013 D-11's attest-ledger 0.2, 015 D-12's
  `action-gate-core` `=0.3.0`, and the RUSTSEC lockfile fixes. The version
  is 0.7.0, a minor bump: `rahi_kernel::KernelOptions` gains a public
  field and `rahi_ledger`, `rahi_idp` and `rahi_edge` gain public items,
  which B-1 allows only at a minor bump. A release is what 044's AC-3 and
  AC-4 qualify on, so N=3 is stated as unqualified in the release record.
  The release lands as one pull request and the tag names its squash merge
  (D-18). No GitHub Release object is created.

- **D-23 (2026-10-16, release coordination under B-1 and B-2; 0.7.1).**
  The same grant ("0.7.0 release (and other as needed)") is taken as the
  grant to prepare, merge, tag and publish 0.7.1. Running 044 AC-3's
  procedure on the published 0.7.0 image found that a split cell never
  provisioned 037 B-1's backup admin, so `rahi backup` could not take
  Rauthy's half (044 D-13, fixed in #150); AC-3 and AC-4 must run on a
  release that carries the fix. 0.7.1 also carries the lockfile-only
  dependency bumps of #147. It is a patch bump: no public item, environment
  variable, exit code or format changes, which B-1 requires of a patch.
  `deploy/k8s` and `deploy/n3-split` move to `newTag: 0.7.1`. The release
  lands as one pull request and the tag names its squash merge (D-18). No
  GitHub Release object is created.

- **D-24 (2026-12-06, release coordination under B-1 and B-2; 0.8.0).**
  The owner's request of 2026-12-06 ("Prepare release Rahi 0.8.0 prepare
  the bump pull request") is taken as the grant to prepare the release
  pull request; the tag and publication wait on the owner's separate
  authorization once the pull request has merged green. 0.8.0 carries
  spec 044 complete (flipped on `main` by #167, `b510259`, after v0.7.1:
  044 D-14's `Parallel` start and node-1-only backup-admin provisioning,
  on 044 D-16's AC-3 and AC-4 evidence), spec 051 and spec 054 built at `implementation:
  in-progress` (each has a consumer criterion, AC-3, that only a cell on
  this release can discharge), 040 D-8's snippet-free ingress closure,
  010 D-10's toolchain 1.100.1, and the lockfile and advisory fixes since
  v0.7.1. The version is 0.8.0, a minor bump: `rahi_idp`, `rahi_edge` and
  `rahi_cli` gain public items, and two HTTP answers change (an anonymous
  bearer-route write is `401` where it was `403`, and a Rauthy page keeps
  its own policy), which B-1 allows only at a minor bump. `deploy/k8s`
  and `deploy/n3-split` move to `newTag: 0.8.0`. The release lands as one
  pull request and the tag names its squash merge (D-18). No GitHub
  Release object is created.

- **D-25 (2026-12-06, release coordination under B-1 and B-2; 0.9.0
  opens).** The owner's instruction of 2026-12-06 authorizes "whatever is
  required to release version 0.9.0 as soon as possible and for it to be
  completly [sic] based on Rauthy 0.38.2, built on hiqlite 0.17.0", the tag and
  publication included. This pull request opens the cycle on a quiet
  `main`: all nine versions and internal requirements move to 0.9.0 and
  nothing else. 0.9.0 is a minor bump under B-1: spec 053 replaces
  `hiqlite-patched` with upstream hiqlite 0.17.0 and the patched Rauthy
  with upstream 0.38.2, refuses a volume or archive a patched-dependency
  release wrote (exit `2`, 053 B-10), and retires `upgrade-cache` (053
  B-12). Spec 053 lands in its own pull requests on this version; the
  CHANGELOG, README, consumer contract and the `newTag` of both overlays
  follow in one release-notes pull request once it has, and the tag names
  that pull request's squash merge after exact-merge CI (D-18). No GitHub
  Release object is created.

- **D-26 (2026-12-07, release coordination under B-1 and B-2; 0.9.0).**
  Under D-25's authorization, this is the release-notes pull request.
  Spec 053 landed complete in two pull requests: #201 (upstream Rauthy
  0.38.2, the patched-era refusal, `upgrade-cache` retired) and #202
  (upstream hiqlite 0.17.0 and the flip), each with `live.yml` green
  (053 AC-4), and #203 moved `serde_json` for RUSTSEC-2026-0649. The
  CHANGELOG gains "0.9.0", the README status and hiqlite guidance follow,
  the consumer contract's section 2.0 becomes 0.9.0 with 0.8.0 demoted to
  2.0-0.8.0 and the patched-hiqlite section 2.0.1 marked superseded, and
  `deploy/k8s` and `deploy/n3-split` move to `newTag: 0.9.0`. The versions
  moved when the cycle opened (D-25) and do not move here. The release
  is breaking for an operator: 0.9.0 starts on a fresh volume, and a
  volume or archive an earlier release wrote is refused with exit `2`
  (053 B-10, B-11). The tag names this pull request's squash merge after
  exact-merge CI (D-18). No GitHub Release object is created.

- **D-27 (2026-12-08, release coordination under B-1 and B-2; 0.10.0
  opens).** The owner's instruction of 2026-12-08, "I owner approve it
  all, proceed with all the rahi related side of thing", given on platform
  009's request M-1, covers the release that carries spec 055, the tag and
  publication included. This pull request opens the cycle on a quiet
  `main`: all nine versions and internal requirements move to 0.10.0 and
  nothing else. 0.10.0 is a minor bump under B-1 because spec 055 adds to
  the consumer contract: the identity proxy records each passkey Rauthy
  accepts, and a cell reads a sub's credential ids and COSE keys in
  process (`rahi_idp::PasskeyCredentials`), with a new chassis table in
  the app store. Spec 055 lands in its own pull request on this version;
  the CHANGELOG, README, consumer contract and both overlays' `newTag`
  follow in one release-notes pull request once it has, and the tag names
  that pull request's squash merge after exact-merge CI (D-18). No GitHub
  Release object is created.

- **D-28 (2026-12-08, release coordination under B-1 and B-2; 0.10.0).**
  Under the owner's instruction recorded in D-27, this is the
  release-notes pull request. The versions moved to 0.10.0 when the cycle
  opened (#208) and do not move here. Spec 055 landed in #207 with AC-1
  and AC-2 passing (AC-2 against Rauthy 0.38.2) and stays
  `implementation: in-progress` for AC-3, platform 009's V-2 run, which
  needs this release. The CHANGELOG gains "0.10.0", the README status
  follows, the consumer contract's section 2.0 becomes 0.10.0 with 0.9.0
  demoted to 2.0-0.9.0, and `deploy/k8s` and `deploy/n3-split` move to
  `newTag: 0.10.0`. The release is additive and not breaking for an
  operator: a 0.9.0 volume opens on it and gains the
  `rahi_passkey_credentials` chassis table at its first open. The tag
  names this pull request's squash merge after exact-merge CI (D-18). No
  GitHub Release object is created.

- **D-29 (2026-12-08, owner decision; provenance; supersedes D-11's
  credential).** The owner's standing rule is that every package
  published to a registry carries provenance from CI, through trusted
  publishing first, and that a version public without it is a failed
  release. 0.1.0 through 0.10.0 do not meet it: D-11 publishes the crates
  over the long-lived `secrets.CARGO_REGISTRY_TOKEN`, so crates.io records
  a person as their publisher and no `trustpub_data`, and `image.yml`
  writes no attestation (`gh attestation verify` answers `404` for
  `ghcr.io/statecrafting/rahi:0.10.0`). On 2026-12-08 the owner approved
  the fix ("I approve, fix provenance and cut 0.10.1") and chose the
  pattern `rustev` already ships (its spec 058 3.3.1 and 060 3.3.4):
  - `publish-crates` exchanges the job's OIDC token for a short-lived
    crates.io token with `rust-lang/crates-io-auth-action`, pinned by
    commit, and reads no secret. There is no fallback to a stored token:
    a version a token published has no provenance, so the job fails
    instead. It then reads every crate back from crates.io and requires
    `trustpub_data.repository` to be this repository. Each of the nine
    crates must name `statecrafting/rahi` and `release.yml` as its trusted
    publisher on crates.io, which is an owner act on crates.io; after the
    first release under it the `CARGO_REGISTRY_TOKEN` secret has no
    reader and is removed.
  - `image.yml` attests SLSA build provenance on each of the three
    multi-architecture index digests (`rahi`, `rahi-runtime`,
    `rahi-hello-cell`) and a CycloneDX SBOM, made by `syft` 1.54.1 pinned
    by hash, on each platform digest, all keyless through Sigstore with
    `push-to-registry`. A `verify-attestations` job then checks each one
    with `gh attestation verify` against this workflow and the tag, as a
    consumer would.
  The rest of D-11 holds: the human tags, the tag publishes, and
  `publish-crate.sh` stays idempotent. B-2's, B-3's and D-11's text is
  left as written. The rejected alternative was spec-spine's fallback to
  the stored token when the exchange fails: it keeps a release green
  that the rule calls failed. The token lives 30 minutes, so a crates.io
  rate-limit wait (D-12) longer than that fails the job; it is
  re-runnable, since publication is idempotent. Versions already public
  stay without provenance: crates.io cannot add it after the fact, and
  attesting an existing image from a later run would describe a
  different build. 0.10.1 is the first release under this decision.

- **D-30 (2026-12-08, release coordination under B-1 and B-2; 0.10.1
  opens).** Under the owner's instruction recorded in D-29, this opens
  the 0.10.1 cycle: all nine chassis versions, their internal
  requirements, and `hello-cell`, which inherits the workspace version,
  move to 0.10.1 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. It is a patch bump under B-1: 0.10.1 carries no change to the
  consumer contract, only the provenance D-29 adds to how it is
  published, so a consumer on 0.10.0 moves to it without a code change.

- **D-31 (2026-12-08, release coordination under B-1 and B-2; 0.10.1).**
  Under the owner's instruction recorded in D-29, this is the
  release-notes pull request. The versions moved to 0.10.1 when the cycle
  opened (D-30) and do not move here. The CHANGELOG gains "0.10.1", which
  names the provenance D-29 adds and how a consumer verifies it; the
  README status follows; the consumer contract's section 2.0 becomes
  0.10.1 with 0.10.0 demoted to 2.0-0.10.0; and `deploy/k8s` and
  `deploy/n3-split` move to `newTag: 0.10.1`. The tag names this pull
  request's squash merge after exact-merge CI (D-18), and is the first to
  run D-29's trusted publishing and attestation jobs; the release is not
  reported verified until crates.io shows `trustpub_data` on all nine
  crates and `gh attestation verify` passes on all three images. No
  GitHub Release object is created.

- **D-32 (2026-12-09, release coordination; the SBOM's subject).** The
  first tag under D-29, `v0.10.1`, published its images with signed build
  provenance on each multi-architecture index, which `gh attestation
  verify` accepts for all three, but its SBOM attestations name the wrong
  digest. `docker/build-push-action` adds buildx's own provenance by
  default, so each push-by-digest produced a per-architecture index (the
  image plus an attestation manifest) and `steps.push.outputs.digest` was
  that index's digest; `imagetools create` then listed the platform
  images themselves, so the SBOM was attached to a digest no tag names
  and `verify-attestations` failed. The three push steps now set
  `provenance: false` and `sbom: false`: the pushed digest is the platform
  image, buildx's unsigned attestation manifests are dropped in favour of
  D-29's signed ones, and the SBOM's subject is what the tag lists. On the
  owner's decision of 2026-12-09, 0.10.1's crates are published from the
  existing tag once the crates.io trusted-publisher configuration is
  corrected, its images keep their verified provenance without an SBOM,
  and 0.10.2 is the first release whose images carry both.

- **D-33 (2026-12-10, release coordination; 0.10.1's record corrected).**
  D-31's notes said 0.10.1's images carry a CycloneDX SBOM on each platform
  digest; D-32 found they do not. The `CHANGELOG.md` 0.10.1 entry, the
  consumer contract's section 2.0 and the README status now say 0.10.1's
  images carry verified build provenance and no usable SBOM, and that
  0.10.2 is the first release with both. Under D-31's own condition,
  0.10.1 is reported verified for its crates (all nine record
  `trustpub_data.repository` `statecrafting/rahi`, run 48275008608, commit
  `eca0aa3`, published on the owner's correction of the crates.io
  trusted-publisher entries on 2026-12-09) and for its images' provenance
  (`gh attestation verify` on the index of `rahi`, `rahi-runtime` and
  `rahi-hello-cell`), and not for SBOMs.

- **D-34 (2026-12-10, release coordination under B-1 and B-2; 0.10.2
  opens).** On the owner's decision recorded in D-32, this opens the
  0.10.2 cycle: all nine chassis versions, their internal requirements,
  and `hello-cell`, which inherits the workspace version, move to 0.10.2
  in `Cargo.toml` and `Cargo.lock`, and nothing else changes. It is a
  patch bump under B-1: 0.10.2 carries no change to the consumer
  contract; it is the first release whose images carry a CycloneDX SBOM
  on each platform digest (D-32), so a consumer on 0.10.1 moves to it
  without a code change.

- **D-35 (2026-12-10, release coordination under B-1 and B-2; 0.10.2).**
  The release notes for the cycle D-34 opened: the `CHANGELOG.md` 0.10.2
  entry, the consumer contract's section 2.0 for 0.10.2 with the 0.10.1
  section kept as history, the README status, and `newTag: 0.10.2` in
  `deploy/k8s` and `deploy/n3-split`. 0.10.2 is not reported verified
  until all nine crates carry `trustpub_data.repository`
  `statecrafting/rahi` at 0.10.2 and, for `rahi`, `rahi-runtime` and
  `rahi-hello-cell`, `gh attestation verify` passes for the index's
  provenance and for a CycloneDX SBOM on each of its two platform digests.

- **D-36 (2026-12-17, release coordination under B-1 and B-2; 0.11.0
  opens).** The owner's instruction of 2026-12-17, to proceed on the
  recommended picks of that day's session handoff, covers this release
  (its pick R-5): consumer aicortex waits on a crates.io release carrying
  038's native client scope fix (#250) and spec 059. This pull request opens
  the cycle on a quiet `main`: all nine chassis versions, their internal
  requirements, and `hello-cell`, which inherits the workspace version,
  move to 0.11.0 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. 0.11.0 is a minor bump under B-1 because the consumer contract
  grows: spec 057 adds `Cell::landing` to the `Cell` trait (with a default)
  and an optional `return_to` on `GET /session/login`, and lands a
  completed sign-in on `<origin>/` rather than `<origin>` (057 D-7); spec
  059 adds the governed `net.connect` capability; spec 052's dynamic client
  settings reach Rauthy, so under the default `token` setting Rauthy now
  serves its registration endpoint (052 D-8); and the image runs upstream
  Rauthy 0.38.4 (053 D-30). Spec 052's B-3 is not in this release. The
  CHANGELOG, README, consumer contract and both overlays' `newTag` follow in
  one release-notes pull request, and the tag names that pull request's
  squash merge after exact-merge CI (D-18). No GitHub Release object is
  created.

- **D-37 (2026-12-17, release coordination under B-1 and B-2; 0.11.0).**
  Under the owner's instruction recorded in D-36, this is the
  release-notes pull request. The versions moved to 0.11.0 when the cycle
  opened (D-36) and do not move here. The `CHANGELOG.md` gains "0.11.0",
  naming each change to the consumer contract: 057's `Cell::landing` and
  `return_to` with the `<origin>/` default, 059's `net.connect` and
  manifest schema `1.1.0`, 052's registration setting reaching Rauthy (so
  the default `token` now serves the endpoint) without B-3, 038 D-15's
  scope rule, and Rauthy 0.38.4 (053 D-30). The README status and its live
  proof row follow, the consumer contract's section 2.0 becomes 0.11.0 with
  0.10.2 demoted to 2.0-0.10.2 and section 3 naming the 0.38.4 pin, and
  `deploy/k8s` and `deploy/n3-split` move to `newTag: 0.11.0`. The release
  is not breaking for an operator: a 0.10.2 volume opens unchanged and a
  `1.0.0` manifest hashes as before. 0.11.0 is not reported verified until
  all nine crates carry `trustpub_data.repository` `statecrafting/rahi` at
  0.11.0 and, for `rahi`, `rahi-runtime` and `rahi-hello-cell`,
  `gh attestation verify` passes for the index's provenance and for a
  CycloneDX SBOM on each platform digest (D-35's condition). The tag names
  this pull request's squash merge after exact-merge CI (D-18). No GitHub
  Release object is created.

- **D-38 (2026-12-19, release coordination under B-1 and B-2; 0.12.0
  opens).** This pull request opens the 0.12.0 cycle, and the owner opens
  it by merging it: all nine chassis versions, their internal
  requirements, and `hello-cell`, which inherits the workspace version,
  move to 0.12.0 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. Unlike D-36, what the release carries is already on `main`
  (#259, #263, #264, #265), so nothing has to land between this and the
  release notes. 0.12.0 is a minor bump under B-1 because the consumer
  contract changes. Spec 052's B-3 is built (052 D-18): under `token` and
  `open` the Rauthy environment the chassis derives gains
  `DYN_CLIENT_DEFAULT_TOKEN_ALG=RS256`, so a self-registered client that
  requests no algorithm is signed `RS256` and its token is admitted, and
  `preflight` fails a Rauthy older than 0.38.4 while registration is
  advertised (052 D-19). A bearer principal's `issued_at` is the token's
  `iat` and no longer the validation time (025 D-13). Spec 060 adds the
  verb `rahi idp registration-token`; `rahi_cli::VERBS` and
  `rahi_idp::registration::RAUTHY_DYNAMIC_CLIENT_VARS` each grow by one
  element, which changes the type of a public item, as D-20 read B-1.
  Spec 052 stays `implementation: in-progress` for AC-3, a real client's
  run against a released cell, which needs this release (as 055 did in
  D-28). The CHANGELOG, README, consumer contract and both overlays'
  `newTag` follow in one release-notes pull request, and the tag names
  that pull request's squash merge after exact-merge CI (D-18). The tag
  and the publication it starts stay the owner's act (D-11). No GitHub
  Release object is created.

- **D-39 (2026-12-19, release coordination under B-1 and B-2; 0.12.0).**
  This is the release-notes pull request for the cycle D-38 opened. The
  versions moved to 0.12.0 then and do not move here. The `CHANGELOG.md`
  gains "0.12.0", naming each change to the consumer contract: 052 B-3's
  `DYN_CLIENT_DEFAULT_TOKEN_ALG=RS256`, so a self-registered client that
  requests no algorithm is admitted (052 D-18); `preflight` holding a
  Rauthy to 0.38.4 while registration is advertised (052 D-19); a bearer
  principal's `issued_at` as the token's `iat` (025 D-13); and the verb
  `rahi idp registration-token` (060). The README status follows, the
  consumer contract's section 2.0 becomes 0.12.0 with 0.11.0 demoted to
  2.0-0.11.0, and `deploy/k8s` and `deploy/n3-split` move to
  `newTag: 0.12.0`. The release is not breaking for an operator of a
  packaged cell: no store, archive or chain format changes and the Rauthy
  pin stays 0.38.4; that is read from the changes since `v0.11.0`, which
  touch no store or ledger crate, and no 0.11.0 volume was opened on this
  build by hand. A split cell whose standalone Rauthy is older than 0.38.4
  now fails `preflight` under `token` or `open`. 0.12.0 is not reported
  verified until all nine crates carry `trustpub_data.repository`
  `statecrafting/rahi` at 0.12.0 and, for `rahi`, `rahi-runtime` and
  `rahi-hello-cell`, `gh attestation verify` passes for the index's
  provenance and for a CycloneDX SBOM on each platform digest (D-35's
  condition). The tag names this pull request's squash merge after
  exact-merge CI (D-18), and the tag stays the owner's act (D-11). No
  GitHub Release object is created.

- **D-40 (2026-12-25, release coordination under B-1 and B-2; 0.13.0
  opens).** This pull request opens the 0.13.0 cycle: all nine chassis
  versions, their internal requirements, and `hello-cell`, which inherits the
  workspace version, move to 0.13.0 in `Cargo.toml` and `Cargo.lock`, and
  nothing else changes. What the release carries is already on `main`. 0.13.0
  is a minor bump under B-1 because the consumer contract changes: the
  operational verb surface grew (the verbs spec 058 added), and `rahi_cli::Verb`
  is now `#[non_exhaustive]` with `rahi_cli::VERBS` a slice rather than a
  fixed-length array (030 D-12), so a consumer that matches `Verb` exhaustively
  needs a wildcard arm; and the KV cache stores its self-describing values under
  a reserved key prefix, so a build with this form and one before it do not read
  each other's bytes for a key (012 D-12). It is a minor, not a patch, because
  these change the public surface rather than only fixing it. The CHANGELOG,
  README, consumer contract and both overlays' `newTag` follow in one
  release-notes pull request, and the tag names that pull request's merge after
  CI (D-18). The tag and the publication it starts stay the owner's act (D-11).
  No GitHub Release object is created.

- **D-41 (2026-12-25, release coordination under B-1 and B-2; 0.13.0).** This
  is the release-notes pull request for the cycle D-40 opened. The versions
  moved to 0.13.0 then and do not move here. The `CHANGELOG.md` gains "0.13.0",
  naming each change to the consumer contract since `v0.12.0`: the operator
  verbs `rahi idp blocks`, `rahi idp unblock` and `rahi idp delete-user`, run
  with a second, narrowly scoped Rauthy key (058); `rahi_cli::Verb` as
  `#[non_exhaustive]` and `rahi_cli::VERBS` as a slice, so a later spec adds a
  verb without a breaking change (030 D-12); the KV cache storing its
  self-describing values under a reserved key prefix, so a build with this form
  and one before it do not read each other's bytes for a key (012 D-12);
  `rahi_idp::IdpConfig` gaining `trusted_proxy_hops`, with one observed client
  address forwarded to Rauthy (061); the bound on a transaction's encoded size
  (064); and Rauthy's self-service profile pictures disabled by default (065).
  The same change corrects 012 D-11's account of an older build. The
  README status follows, the consumer contract's section 2.0 becomes 0.13.0
  with 0.12.0 demoted to 2.0-0.12.0, and `deploy/k8s` and `deploy/n3-split`
  move to `newTag: 0.13.0`. The release is not breaking for an operator of a
  packaged cell: no store, archive or chain record format changes and the
  Rauthy pin stays 0.38.4. 0.13.0 is not reported verified until all nine
  crates carry `trustpub_data.repository` `statecrafting/rahi` at 0.13.0 and,
  for `rahi`, `rahi-runtime` and `rahi-hello-cell`, `gh attestation verify`
  passes for the index's provenance and for a CycloneDX SBOM on each platform
  digest (D-35's condition). The tag names this pull request's merge after CI
  (D-18), and the tag stays the owner's act (D-11). No GitHub Release object is
  created.

- **D-42 (2026-12-30, release coordination under B-1 and B-2; 0.14.0
  opens).** This pull request opens the 0.14.0 cycle: all nine chassis
  versions, their internal requirements, and `hello-cell`, which inherits the
  workspace version, move to 0.14.0 in `Cargo.toml` and `Cargo.lock`, and
  nothing else changes. What the release carries is already on `main`. 0.14.0
  is a minor bump under B-1 because the consumer contract changes. For an
  operator: a backup to a bucket needs a grant in the manifest (072); a classic
  `backup.key` is refused by `backup`, `restore` and `preflight` until
  `rahi backup rekey` replaces it, and an archive sealed to one is refused
  (056, 063); and a running process stops serving when a migration that is not
  declared additive passes it, and a cell can no longer run `VACUUM` through
  its store handle (075). For a program: `KeySet::backup_identity`,
  `KeySet::backup_recipient` and `parse_backup_identity` in `rahi_ops` return
  post-quantum types, `archive::open` takes an `age::Identity`, and
  `preflight::CHECKS` has 14 elements. The `Cell` trait gains
  `readiness_checks` with a default (073). The CHANGELOG, README, consumer
  contract and both overlays' `newTag` follow in one release-notes pull
  request, and the tag names that pull request's merge after CI (D-18). The
  tag and the publication it starts stay the owner's act (D-11). No GitHub
  Release object is created.

- **D-43 (2026-12-30, release coordination under B-1 and B-2; 0.14.0).** This
  is the release-notes pull request for the cycle D-42 opened. The versions
  moved to 0.14.0 then and do not move here. The `CHANGELOG.md` gains "0.14.0",
  naming each change to the consumer contract since `v0.13.0`, with the grant a
  bucket backup needs first (072 D-1), then the loss of `VACUUM` through a
  cell's handle (075 D-11) and the `503` of older processes during a migration
  that is not additive (075), then the backup key (056, 063). The README status
  follows, the consumer contract's section 2.0 becomes 0.14.0 with 0.13.0
  demoted to 2.0-0.13.0, and `deploy/k8s` and `deploy/n3-split` move to
  `newTag: 0.14.0`. 0.14.0 is not reported verified until all nine crates carry
  `trustpub_data.repository` `statecrafting/rahi` at 0.14.0 and, for `rahi`,
  `rahi-runtime` and `rahi-hello-cell`, `gh attestation verify` passes for the
  index's provenance and for a CycloneDX SBOM on each platform digest (D-35's
  condition). The tag names this pull request's merge after CI (D-18), and the
  tag stays the owner's act (D-11). No GitHub Release object is created.

- **D-44 (2026-12-31, release coordination under B-1 and B-2; 0.15.0 opens).** This
  pull request opens the 0.15.0 cycle: all nine chassis versions, their
  internal requirements, and `hello-cell`, which inherits the workspace
  version, move to 0.15.0 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. What the release carries is already on `main`. 0.15.0 is a minor
  bump under B-1: `BearerRoutes`, which a cell returns from
  `Cell::bearer_routes`, gains `service_route_pattern` and `check`, and `serve`
  exits `3` on an invalid pattern (077). A store that waits for its cluster
  says so on standard error (076). No migration, manifest schema, setting,
  archive, key or chain record format changes, and the Rauthy and hiqlite pins
  stay. The CHANGELOG, README, consumer contract and both overlays' `newTag`
  follow in one release-notes pull request, and the tag names that pull
  request's merge after CI (D-18). The tag and the publication it starts stay
  the owner's act (D-11). No GitHub Release object is created.

- **D-45 (2026-12-31, release coordination under B-1 and B-2; 0.15.0).** This
  is the release-notes pull request for the cycle D-44 opened. The versions
  moved to 0.15.0 then and do not move here. The `CHANGELOG.md` gains "0.15.0",
  naming each change since `v0.14.0`, with the declaration of 077 first and its
  two silent cases: a pattern no mounted route has, and a composition that does
  not call `BearerRoutes::check`. The README status follows, the consumer
  contract's section 2.0 becomes 0.15.0 with 0.14.0 demoted to 2.0-0.14.0, and
  `deploy/k8s` and `deploy/n3-split` move to `newTag: 0.15.0`. 0.15.0 is not
  reported verified until all nine crates carry `trustpub_data.repository`
  `statecrafting/rahi` at 0.15.0 and, for `rahi`, `rahi-runtime` and
  `rahi-hello-cell`, `gh attestation verify` passes for the index's provenance
  and for a CycloneDX SBOM on each platform digest (D-35's condition). The tag
  names this pull request's merge after CI (D-18), and the tag stays the
  owner's act (D-11). No GitHub Release object is created.

- **D-46 (2027-01-01, release coordination under B-1 and B-2; 0.16.0 opens).** This
  pull request opens the 0.16.0 cycle: all nine chassis versions, their
  internal requirements, and `hello-cell`, which inherits the workspace
  version, move to 0.16.0 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. What the release carries is already on `main`. 0.16.0 is a minor
  bump under B-1: a cell gains `rahi_idp::ClientNames`, which `serve` registers
  (078). A stop during `first-boot` or `migrate` is honoured (031 D-11), a
  stopped verb waits for its store to close (048 D-10), a start has ten minutes
  (032 D-8), and the ServiceMonitor finds the Service (032 D-7); the last two
  reach a cluster only when its manifests are applied again. No migration,
  manifest schema, setting, archive, key or chain record format changes, and
  the Rauthy and hiqlite pins stay. The CHANGELOG, README, consumer contract
  and both overlays' `newTag` follow in one release-notes pull request, and the
  tag names that pull request's merge after CI (D-18). The tag and the
  publication it starts stay the owner's act (D-11). No GitHub Release object
  is created.

- **D-47 (2027-01-01, release coordination under B-1 and B-2; 0.16.0).** This
  is the release-notes pull request for the cycle D-46 opened. The versions
  moved to 0.16.0 then and do not move here. The `CHANGELOG.md` gains "0.16.0",
  naming each change since `v0.15.0`, and leads with what an operator does: apply
  the manifests again, and change an entry script or manifests of their own. The
  README status follows, the consumer contract's section 2.0 becomes 0.16.0 with
  0.15.0 demoted to 2.0-0.15.0, its section 8 gains the client names of 078, and
  `deploy/k8s` and `deploy/n3-split` move to `newTag: 0.16.0`. 0.16.0 is not
  reported verified until all nine crates carry `trustpub_data.repository`
  `statecrafting/rahi` at 0.16.0 and, for `rahi`, `rahi-runtime` and
  `rahi-hello-cell`, `gh attestation verify` passes for the index's provenance
  and for a CycloneDX SBOM on each platform digest (D-35's condition). The tag
  names this pull request's merge after CI (D-18), and the tag stays the
  owner's act (D-11). No GitHub Release object is created.

- **D-48 (2027-01-02, release coordination under B-1 and B-2; 0.17.0 opens).**
  This pull request opens the 0.17.0 cycle: all nine chassis versions, their
  internal requirements, and `hello-cell`, which inherits the workspace
  version, move to 0.17.0 in `Cargo.toml` and `Cargo.lock`, and nothing else
  changes. 0.17.0 is a minor bump under B-1: `rahi-store` gains a public
  function that recognises a write whose outcome is unknown, `rahi-idp` asks
  for a newer hyper, and the request limiter counts in each node's memory. Each
  of these, and several correctness fixes, follows in a pull request of its own
  with its own decision. The CHANGELOG, README, consumer contract and both
  overlays' `newTag` follow in one release-notes pull request, and the tag
  names that pull request's merge after CI (D-18). The tag and the publication
  it starts stay the owner's act (D-11). No GitHub Release object is created.

## Verification

```verify:cli
cargo package --workspace --locked
scripts/k8s-validate.sh
cargo test -p rahi-cli --locked
cargo test -p rahi-kernel --locked --test manifest
```
