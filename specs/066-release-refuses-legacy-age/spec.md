---
id: "066-release-refuses-legacy-age"
title: "The release path refuses to cut a tag while age's legacy features are on"
status: approved
kind: tooling
domain: ops
created: "2026-12-23"
authors: ["Bartek Kus"]
implementation: complete
risk: low
wave: 3
depends_on:
  - "056-age-post-quantum-backup-key"
  - "039-release-and-out-of-tree-packaging"
  - "031-single-container-packaging"
extends:
  - { spec: "039-release-and-out-of-tree-packaging", unit: ".github/workflows/release.yml", nature: additive }
  - { spec: "001-agentic-harness", unit: ".github/workflows/release.yml", nature: additive }
  - { spec: "031-single-container-packaging", unit: ".github/workflows/image.yml", nature: additive }
establishes:
  - "scripts/no-release-with-legacy-age.sh"
summary: >
  Spec 056's age 0.13 migration lands in parts (056 D-3), and between the part
  that turns age's `legacy` / `legacy-decrypt` features on and the part that
  turns them off there is a window on `main` where a backup would seal a classic
  X25519 recipient, which 056 B-1 and B-6 forbid in a released tree. This spec
  makes "no release inside that window" a control rather than a promise: a step
  in the release path refuses to cut a `v*` tag while the workspace `age`
  dependency enables either legacy feature, so the window can exist on `main`
  without any released tree ever carrying X25519. The same step also refuses
  while spec 063, the verb that re-keys a cell's backup key in place, is not
  approved and complete (056 D-4).
---

## Purpose

The release is a tag on `main`, with no pull request on the release path (039
D-11), so nothing reviews the tagged tree before it publishes. Spec 056's
four-part age 0.13 migration (056 D-3) deliberately leaves a window on `main`
where the `legacy` and `legacy-decrypt` features are enabled, so the X25519 code
keeps compiling between the dependency bump and the code move. Spec 056 B-1 and
B-6 require that a released tree enable neither legacy feature and refuse X25519.
Nothing but discipline keeps a release from being cut inside the window. This
spec supplies the missing control: the release path itself refuses the tag while
a legacy feature is on, so the window is safe by construction.

## Territory

One script, `scripts/no-release-with-legacy-age.sh`, and two tag-only steps that
run it: in `.github/workflows/release.yml`'s `package` job and in
`.github/workflows/image.yml`'s `build` job. No crate changes.
The check reads the workspace `age` dependency in `Cargo.toml` and the front
matter of spec 063's `spec.md`; rauthy's and
hiqlite's own age usage is upstream and not in scope.

## Behavior

- **B-1 (a legacy feature stops the release).** On a `v*` tag, the release
  `package` job runs `scripts/no-release-with-legacy-age.sh`, which fails
  (non-zero) when the workspace `age` dependency in `Cargo.toml` enables
  `legacy`, `legacy-decrypt`, or `age/legacy`. `publish-crates` depends on
  `package`, so a failure here stops the crate publish. The image workflow's
  `build` job runs the same script on the same tag before it builds or pushes
  anything, and `manifest` depends on `build`, so a failure there stops the
  image publish.
- **B-2 (a clean tree releases).** When the `age` dependency enables neither
  legacy feature, the step passes and the release proceeds unchanged. The step
  runs only on a tag, so ordinary pull requests are unaffected.
- **B-3 (the word is not the feature).** The check reads the `age` dependency
  definition, single-line or inline-table, and ignores the word "legacy" in a
  comment or elsewhere in the file, so it neither misses a multi-line features
  list nor trips on prose.

- **B-4 (the re-key verb comes first; added 2026-12-28, D-6).** The same step
  refuses while spec 063's front matter does not say `status: approved` and
  `implementation: complete`, whatever `Cargo.toml` says. A spec that is
  missing or unreadable, or that gives either key twice, refuses.

## Functional requirements

- **FR-001.** `scripts/no-release-with-legacy-age.sh [CARGO_TOML]` exits 1 when
  the named `Cargo.toml` (default `Cargo.toml`) enables an age legacy feature,
  0 when it does not, and 2 on a usage error (B-1, B-2).
- **FR-002.** `.github/workflows/release.yml`'s `package` job runs the script on
  a `v*` tag, before `publish-crates` (which `needs` `package`) can run, and
  `.github/workflows/image.yml`'s `build` job runs it on a `v*` tag before any
  image is built or pushed (B-1).
- **FR-003.** `scripts/no-release-with-legacy-age.sh --self-test` builds
  `Cargo.toml` fixtures (a clean single line, a single-line legacy list, a
  multi-line legacy list, a legacy feature further down a multi-line list, and
  a clean line under a comment naming "legacy") and
  asserts the check's verdict on each; it exits 0 only when all pass (B-3).
- **FR-004 (added 2026-12-28, D-6).** The script reads
  `specs/063-operator-backup-key-rekey/spec.md` beside the named `Cargo.toml`
  and exits 1 when B-4 refuses. The self-test covers an approved and complete
  spec, and a pending, in-progress, draft, missing, empty and contradictory one.

## Acceptance criteria

- **AC-1.** `sh scripts/no-release-with-legacy-age.sh --self-test` exits 0.
- **AC-2.** `sh scripts/no-release-with-legacy-age.sh Cargo.toml` exits 0 on
  this workspace (the released tree carries no legacy feature, and spec 063 is
  complete). Until both hold it exits 1, and so does this spec's verification
  (D-6).
- **AC-3.** `.github/workflows/release.yml` runs the script in the `package`
  job and `.github/workflows/image.yml` in the `build` job, both guarded by
  `startsWith(github.ref, 'refs/tags/v')`.

## Out of scope

- rauthy's and hiqlite's own age usage (upstream, not the workspace dependency).
- The age 0.13 migration itself (spec 056 and its four parts).
- Whether the window on `main` is taken at all: that is the owner's decision on
  spec 056 ("window on main, no release inside it" versus "one PR"). This spec
  is the control the first option needs; it is inert and harmless under the
  second (the tree never carries a legacy feature, so the step always passes).

## Resolved decisions

- **D-1 (2026-12-23, build decision).** The check reads `Cargo.toml` text rather
  than running `cargo tree`, because the release `package` job already has the
  tree checked out and a text read is fast and needs no build; 056's own
  verification keeps the `cargo tree -e features` check for the resolved graph.
  The two agree on this workspace, where `age` is a direct workspace dependency.
- **D-2 (2026-12-23, build decision).** The step lives in the `package` job,
  which `publish-crates` and `consumer-registry` both `need`, rather than in a
  job of its own, so no release job can run while it fails and the gate costs no
  extra runner. It is guarded on the tag ref, so it never runs on an ordinary
  pull request (where the window is legitimate).
- **D-3 (2026-12-23, contingent).** This spec exists for spec 056's "window on
  `main`, no release inside it" option. It takes no position on that choice and
  changes no 056 text; if the owner takes "one PR" instead, the control is inert
  (it always passes) and can be dropped or kept as defence in depth. Editing
  `release.yml` parks a `statecraft-review-exception` on a protected environment
  at merge; that approval is the owner's, not a build session's.
- **D-4 (2026-12-26, build decision, before ratification).** Two gaps closed.
  The script stopped reading an inline table at the first line without an
  opening brace, so a legacy feature on the third line or later of a list was
  allowed; it now reads until the braces balance, and the self-test has that
  case. And a tag publishes the images from `image.yml`, which does not wait
  for `release.yml`, so refusing in `release.yml` alone would have stopped the
  crates and still published the images; the `build` job there now refuses
  too. Main-branch image builds are not releases and stay unaffected.
- **D-5 (2026-12-26, follow-up after ratification; the check also covers
  members and default features).** The ratified check read one `age` entry in
  the root `Cargo.toml` for the two feature names. Two ways past it are
  closed. A workspace member can add a feature to the dependency it inherits,
  so every member manifest is read too, in each form Cargo accepts (an inline
  entry, a `dependencies.age` table, a dotted key, or a crate feature naming
  `age/legacy`). And both legacy features are in age's default set, so a root
  entry without `default-features = false`, or a member that turns defaults
  back on, is refused. B-1 to B-3 hold unchanged; the check refuses more, never
  less. Rejected: resolved features from `cargo tree`, for D-1's reason and
  because the image job would then need a cargo step.
- **D-6 (2026-12-28, owner decision; the guard waits for the re-key verb).**
  Spec 056 D-4 allows no release before the re-key verb exists, and only the
  first half of that was enforced: once 056's last part removes the legacy
  features, this guard would have passed. It now also waits for spec 063.
  `approved` alone says nothing here, because 063 was approved before it was
  built; `complete` is what says the verb exists. The check trusts the spec's
  recorded state and does not run the verb, which 063's own verification does.
  It reads the spec's source and not the derived artifacts, which are read only
  through `spec-spine`, a tool the image job does not have. The script keeps its
  name, because two workflows call it. Until 063 completes, this spec's own
  verification fails at AC-2. That is the hold, not a defect, and this spec is
  `in-progress` until then (Status).

## Status

- **2026-12-28 (in-progress; AC-2 open).** B-4 and FR-004 are built, and AC-1
  and AC-3 hold. AC-2 waits for two changes: 056's last part, which removes the
  legacy features, and spec 063, which builds the re-key verb. When both have
  landed, the script exits 0 here and this spec can be `complete` again.
- **2026-12-30 (complete).** Both have landed: 056's last part in #323 and spec
  063 in #327. The script exits 0 on this workspace, so AC-2 holds, and all four
  verification commands pass.

## Verification

```verify:cli
sh scripts/no-release-with-legacy-age.sh --self-test
sh scripts/no-release-with-legacy-age.sh Cargo.toml
sh -c 'grep -q "no-release-with-legacy-age.sh" .github/workflows/release.yml'
sh -c 'grep -q "no-release-with-legacy-age.sh" .github/workflows/image.yml'
```
