---
id: "065-rauthy-picture-storage-disabled"
title: "Disable rauthy's self-service profile pictures by default in the rendered environment"
status: approved
kind: feature
domain: identity
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: in-progress
risk: medium
wave: 3
depends_on:
  - "031-single-container-packaging"
extends:
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/rauthy.env.template", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: amending }
summary: >
  rauthy offers self-service profile pictures and stores them in the identity
  database by default. A cell renders rauthy's whole environment (spec 031
  B-2) from one template and an adopter cannot reach rauthy's own
  configuration, so a default the cell does not set is the default the cell
  ships. This spec sets `PICTURE_STORAGE_TYPE=disabled` in that template, so
  profile pictures are an explicit choice and the identity store holds
  identity data only. An operator setting that stores pictures outside the
  database is an open decision (D-2), not built here.
---

## Purpose

A cell controls the environment rauthy runs with and an adopter does not: the
container renders rauthy's environment from `crates/rahi-ops/rauthy.env.template`
(spec 031 B-2), clears the rest, and rauthy reads an environment value over its
own config default. So a rauthy default the template leaves unset is, in
effect, the cell's default. rauthy's default stores self-service profile
pictures in the identity database. The chassis keeps that store for identity
data, so this spec renders the environment that turns the feature off by
default.

Release note (for the version that ships this): this is a behaviour change for
an adopter who uses rauthy's user pictures. The upload control is no longer
available, because the cell now disables it by default. An operator setting to
store pictures in a file or an object store follows under its own ordinal
(D-2).

## Territory

The one line `PICTURE_STORAGE_TYPE=disabled` in `crates/rahi-ops/rauthy.env.template`
and a unit test in `crates/rahi-ops/src/rauthy_env.rs`. No crate's behavior
changes; the template gains one rendered value.

## Behavior

- **B-1 (pictures off by default).** The rendered rauthy environment carries
  `PICTURE_STORAGE_TYPE=disabled`. rauthy reads this value in preference to its
  config default and does not accept profile pictures.

## Functional requirements

- **FR-001.** `crates/rahi-ops/rauthy.env.template` contains the line
  `PICTURE_STORAGE_TYPE=disabled`, so `supervise` renders it into the
  environment rauthy is started with (spec 031 B-2 path: template to file to
  `prepare_rauthy`'s `envs`) (B-1).

## Acceptance criteria

- **AC-1.** `cargo test -p rahi-ops --locked rauthy_env` passes, including a
  test that the template disables profile pictures.
- **AC-2.** `cargo clippy -p rahi-ops --all-targets --locked -- -D warnings`
  is clean.

## Out of scope

- The operator setting that would store pictures outside the database (D-2).
- rauthy's own picture handling.

## Resolved decisions

- **D-1 (2026-12-23, build decision).** The value is the literal string
  `disabled`. rauthy accepts exactly `db`, `file`, `s3`, or `disabled`, and its
  config reader takes the environment value over the config-file default.
  Checked live against rauthy 0.38.2, whose code on this path is identical to
  0.38.4: the upload is refused and the control is hidden in the user response.
- **D-2 (2026-12-22, open: owner decision).** An operator who needs pictures
  should be able to choose a location outside the database (a file path or an
  object store), with the database (`db`) refused at configuration time. This
  is not built here; which mechanism to take is a design choice for the owner,
  and the default in B-1 holds regardless. The setting follows under its own
  ordinal.
- **D-3 (2026-12-23, build decision).** The line goes in the ops template, not
  in `rahi_idp::IdpConfig::rauthy_env`. That method renders a pair that looks
  like rauthy environment, but nothing launches rauthy with it (its only
  callers are its own tests); the environment rauthy actually reads is the
  template `supervise` renders. A line placed in `IdpConfig::rauthy_env` would
  pass its unit test and change nothing in a running cell.

## Verification

```verify:cli
cargo test -p rahi-ops --locked rauthy_env
cargo clippy -p rahi-ops --all-targets --locked -- -D warnings
```
