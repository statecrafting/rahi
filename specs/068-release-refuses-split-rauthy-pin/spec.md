---
id: "068-release-refuses-split-rauthy-pin"
title: "A release refuses a split rauthy pin"
status: approved
kind: tooling
domain: ops
created: "2026-12-23"
authors: ["Bartek Kus"]
implementation: in-progress
risk: low
wave: 3
depends_on:
  - "031-single-container-packaging"
  - "039-release-and-out-of-tree-packaging"
  - "053-upstream-dependency-return"
establishes:
  - "scripts/rauthy-pin-is-consistent.sh"
extends:
  - { spec: "039-release-and-out-of-tree-packaging", unit: ".github/workflows/release.yml", nature: additive }
summary: >
  A cell is one deployment unit (spec 000): the single container built from
  docker/Dockerfile and docker/runtime.Dockerfile, and the split N=3 overlay
  in deploy/n3-split/rauthy.yaml, must start the same rauthy. Spec 053 (B-11,
  D-13) says builds that pin different rauthy versions cannot read each
  other's stores. Nothing stops a bump from moving one pin and leaving the
  others behind: #271 was that drift caught by a reader, in a doc. This spec
  adds scripts/rauthy-pin-is-consistent.sh, which refuses a release whose
  three live deployment files pin different rauthy image digests, and a
  tag-only step in the release path that runs it.
---

## Purpose

The rauthy image a cell runs is pinned, by tag and sha256 digest, in three
files a running deployment reads: `docker/Dockerfile`,
`docker/runtime.Dockerfile`, and `deploy/n3-split/rauthy.yaml`. A version
bump (spec 053 D-30 was the last one, to `0.38.4`) has to move all three
together. If it moves one and not the others, the single-container cell and
the split N=3 cell run different rauthy builds, which spec 053 B-11 and D-13
say cannot read each other's stores: a silent split-brain at deploy time.

PR #271 was exactly this class of drift (a stale `0.38.2` in `deploy/README`
after the pin moved to `0.38.4`), found by a human reading the document. A
check in the release path turns the next such drift into a refused tag
rather than a shipped inconsistency. The check reads only digest-pinned
references in the live deployment files; historical references in specs and
in prose (for example "0.9.0 ran 0.38.2") are not deployment pins and are
not checked.

## Territory

A new shell script, `scripts/rauthy-pin-is-consistent.sh`, and one step in
the `package` job of `.github/workflows/release.yml` that runs it. The
`package` job runs on every pull request and on a `v*` tag, so the step
fires on both. No requirement of spec 031, 039 or 053 changes; the pins
themselves are not touched.

## Behavior

- **B-1 (one pinned rauthy).** `scripts/rauthy-pin-is-consistent.sh`
  extracts the `ghcr.io/sebadob/rauthy:TAG@sha256:DIGEST` reference from each
  of `docker/Dockerfile`, `docker/runtime.Dockerfile`, and
  `deploy/n3-split/rauthy.yaml`, and exits `0` when the three are identical,
  `1` when they differ, and `2` when a file is missing or does not carry
  exactly one digest-pinned reference.
- **B-2 (every pull request and the release run it).** The `package` job of
  `release.yml` runs the script on every pull request and on a `v*` tag. A
  pull request that makes the three pins drift fails; on a tag the step runs
  before the crates are published, in the job the publish depends on, so a
  split pin also stops the release.

## Functional requirements

- **FR-001.** The script reads only the three live deployment files named in
  B-1, and only a reference pinned by `@sha256:` digest; a bare version
  mention is ignored, so a historical aside in prose never trips it (B-1).
- **FR-002.** The script carries a `--self-test` that builds throwaway trees
  and asserts: three identical pins pass (`0`); a drift in either Dockerfile
  or in the overlay is refused (`1`); a non-digest reference and a missing
  file are parse or usage errors (`2`).
- **FR-003.** `release.yml`'s `package` job runs the script with no ref
  guard, so it fires wherever that job runs: on every pull request and on a
  `v*` tag (B-2). A pull request that drifts the pins fails that run.

## Acceptance criteria

- **AC-1.** `sh scripts/rauthy-pin-is-consistent.sh --self-test` exits `0`
  and reports every case passed.
- **AC-2.** `sh scripts/rauthy-pin-is-consistent.sh` run at the repository
  root exits `0` against the current tree, where all three files pin
  `0.38.4@sha256:59681c6...`.
- **AC-3.** Editing any one of the three files to a different digest makes
  the script exit `1`.

## Out of scope

- The value of the pin: spec 053 owns which rauthy version the cell runs.
  This spec only holds the three deployment files to one value, whatever it
  is.
- Prose and spec references to rauthy versions, which are history, not live
  pins, and are deliberately not parsed.
- Wiring the check into `make gate` or the governance workflow. It runs in
  `release.yml`'s `package` job, which fires on every pull request already,
  so a drift fails before merge without a second home for the check.

## Resolved decisions

- **D-1 (2026-12-23, digest-only by design).** The check keys on a
  `@sha256:` digest, not a bare tag, precisely so a historical mention like
  "0.9.0 ran 0.38.2" is never mistaken for a live pin. Every live deployment
  file already pins by digest (053), so nothing legitimate is missed.
- **D-2 (2026-12-23, the package job, on pull requests and tags).** The step
  lives in `release.yml`'s `package` job, which runs on every pull request
  and on a `v*` tag. On a pull request it fails the PR that drifts the pins,
  before merge; on a tag it runs in the job `publish-crates` depends on, so
  a split pin also stops the release. One step covers both because the job
  already runs in both places; no new job and no new workflow are added.
- **D-3 (2026-12-23, review-exception parked).** The step added to
  `release.yml` is a workflow edit; per the house rule it parks a
  review-exception for the owner to approve at merge. The spec and script
  are inert until that step merges.

## Verification

```verify:cli
sh scripts/rauthy-pin-is-consistent.sh --self-test
sh scripts/rauthy-pin-is-consistent.sh
```
