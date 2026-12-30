---
id: "071-rauthy-fixed-settings-every-start"
title: "Rauthy's fixed settings apply at every start, and rauthy does not look for its own releases"
status: approved
kind: feature
domain: identity
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: complete
risk: medium
wave: 3
depends_on:
  - "031-single-container-packaging"
extends:
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: amending }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "crates/rahi-ops/rauthy.env.template", nature: additive }
summary: >
  `rahi first-boot` renders rauthy's environment file once per volume, so a
  fixed setting the template gains later is in new cells only. This spec makes
  `rahi supervise` add, at every start, each fixed template line the file does
  not name, and keeps every line the file does name. It also adds one such
  line, `DISABLE_APP_VERSION_CHECK=true`: the chassis pins rauthy's version,
  so rauthy has no reason to ask GitHub for its latest release.
---

# 071: Rauthy's fixed settings apply at every start

## 1. Purpose

A cell renders rauthy's whole environment from one template (spec 031 B-2),
once, on the first boot of a volume. Most values are derived from the cell or
minted for it and must not change. Some lines are the same in every cell: the
chassis's own choice, such as `HQL_LOG_SYNC=immediate`. A cell created before
such a line was added does not have it, so two cells on one release can run
rauthy with different settings.

One more setting belongs among them. Rauthy asks `api.github.com` for its
latest release shortly after each start and then about every eight hours. The
chassis pins the rauthy version a cell runs, so the answer changes nothing the
operator can act on alone, and a cell meant to make no outbound call by default
makes one.

Release note (for the version that ships this): the rauthy setting introduced
in 0.13.0 (`PICTURE_STORAGE_TYPE=disabled`, spec 065) was applied only to new
cells. The chassis's fixed settings now apply at every start, unless the
cell's rauthy environment file already names them.
Rauthy's "new version available" event is no longer raised.

## 2. Territory

`crates/rahi-ops/rauthy.env.template`, `rauthy_env.rs` and the one place in
`supervise.rs` that builds the child's environment.

## 3. Behavior

- **B-1 (every start).** A fixed line is a template line whose value holds no
  placeholder. At every start, `rahi supervise` gives rauthy each fixed line
  that the volume's environment file does not name.
- **B-2 (the file wins).** A line the file names is passed as it is, whatever
  its value, and once. The file itself is not rewritten.
- **B-3 (no release lookup).** `DISABLE_APP_VERSION_CHECK=true` is a fixed line.

## 4. Functional requirements

- **FR-001.** `rauthy_env::fixed_lines` reads the lines from the template, so a
  fixed line added there later needs no second list (B-1).
- **FR-002.** `supervise::prepare_rauthy` builds the child's environment through
  `rauthy_env::with_fixed_lines` (B-1, B-2).

## 5. Acceptance criteria

- **AC-1.** Unit tests show that a file without a fixed line gets it, that a
  line the file names keeps its value and is not repeated, and that no
  placeholder reaches rauthy.
- **AC-2.** A test builds the child from an older environment file and reads the
  added lines from the command's environment.

## 6. Out of scope

- A cell setting that turns the release lookup back on. The environment file's
  own line does that (B-2).
- Derived and minted values. A changed public URL is still a new first boot.
- A standalone rauthy (spec 044): its Secret is rendered from the template on
  each export, so a new export carries every fixed line.

## 7. Resolved decisions

- **D-1 (2026-12-27, build decision).** The lines are added to the child's
  environment, not written to the file: the file stays what first boot
  rendered, and an older release reads it unchanged. Rejected: rendering the
  file again, which would touch minted values.
- **D-2 (2026-12-27, build decision).** Unlike the dynamic client settings
  (spec 052 D-8), a line in the file is not replaced. Those settings decide who
  may register a client and follow the manifest; these are defaults, and an
  operator who wrote a different value keeps it.

## Verification

```verify:cli
cargo test -p rahi-ops --locked --lib
cargo clippy -p rahi-ops --all-targets --locked -- -D warnings
```
