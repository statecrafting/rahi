---
id: "062-configurable-registration-interval"
title: "Configurable dynamic-client registration interval: the rate limit rauthy applies to the open registration endpoint becomes a cell setting with a one-hour default, instead of a value pinned in the chassis"
status: draft
kind: feature
domain: identity
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: pending
risk: medium
wave: 3
depends_on:
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "052-self-registered-client-tokens"
summary: >
  Spec 052 pins the dynamic-client registration rate limit rauthy applies to
  the open endpoint (`dynamic_clients.rate_limit_reg`, the variable
  `DYN_CLIENT_RATE_LIMIT_REG`) to one registration per address per hour, in
  the chassis constant `RAUTHY_RATE_LIMIT_REG = "1h"`, so neither the rendered
  environment nor rauthy's file can change it (052 D-8, D-13). The owner asked
  (2026-12-22) that this interval be configurable as its own rahi change. This
  spec makes the interval a cell setting carried on the same `DynamicClients`
  settings 052 already validates, defaulting to `1h` so an unset cell renders
  exactly what 0.12.0 does. The value is validated to a duration rauthy renders
  exactly; an interval below one hour is allowed, and `preflight` reports it so
  an operator weakening the limit on a public origin sees it named. The
  interval still binds only to the open endpoint, which is the only place
  rauthy applies it (052 D-13).
# extends (territory), held as a comment while draft so the ratification check
# freezes no approved file (the 056 D-2 precedent); restored on approval:
# extends:
#   - { spec: "052-self-registered-client-tokens", unit: "crates/rahi-idp/src/registration.rs", nature: amending }
#   - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
establishes:
  - "crates/rahi-idp/tests/registration_interval.rs"
---

# 062: Configurable dynamic-client registration interval

## 1. Purpose

Spec 052 lets a cell self-register OAuth clients and, when registration is
`open` (no token required), relies on rauthy's per-address rate limit so one
address cannot register clients without bound. 052 pinned that limit to
rauthy's own default of one registration per address per hour in the chassis
constant `RAUTHY_RATE_LIMIT_REG = "1h"`, rendered into
`DYN_CLIENT_RATE_LIMIT_REG` for every cell that enables registration, so that
neither the rendered environment nor rauthy's configuration file can move it
(052 D-8, D-13).

That is the right default but the wrong place to fix the value: a deployment
may need a tighter interval on a public origin, or a looser one behind its own
front door, and today changing it means editing the chassis. The owner asked
on 2026-12-22 that the registration interval be a cell setting, as its own
rahi change. This spec makes it one, keeping `1h` as the default so no existing
cell changes, validating the value the way 052 validates its other rendered
durations, and having `preflight` report an interval below one hour rather than
refuse it.

## 2. Territory

The dynamic-client settings and their rendering in
`crates/rahi-idp/src/registration.rs`: the `DynamicClients` settings type
gains the interval, `Registration::rauthy_env` renders it in place of the
chassis constant, and the constant becomes the default. One `preflight` check
in `crates/rahi-ops/src/preflight.rs` reports a sub-hour interval. It
establishes one test file. It renders no new variable (it changes the value of
`DYN_CLIENT_RATE_LIMIT_REG`, which 052 already renders) and adds no dependency.

## 3. Behavior

- **B-1 (the interval is a cell setting with a one-hour default).** The
  registration interval is carried on the `DynamicClients` settings 052
  already constructs and validates. When a cell does not set it, the value is
  `1h`, so `DYN_CLIENT_RATE_LIMIT_REG` renders exactly as 0.12.0 renders it
  and no unset cell changes. The chassis constant 052 pinned becomes this
  default, not a hard value.
- **B-2 (the value is validated to a duration rauthy renders exactly).** The
  setting is rejected at construction, with `Error::Config` naming the value,
  unless it is a duration rauthy reads exactly: a positive integer followed by
  one of rauthy's duration units, the same shape `DynamicClients` already
  enforces for the token lifetime (052's "refuses a value it cannot render
  exactly"). A zero, an empty value, a bare number, or an unknown unit is
  refused.
- **B-3 (the interval binds only to the open endpoint).** `rauthy_env` renders
  the configured interval into `DYN_CLIENT_RATE_LIMIT_REG` whenever
  registration is enabled (`token` or `open`), unchanged from 052; rauthy
  applies it only to the open endpoint (052 D-13), so the setting has effect
  only when registration is `open`. When registration is `off` the setting is
  not rendered and is inert.
- **B-4 (preflight reports a sub-hour interval, does not refuse it).** An
  interval below one hour is allowed. `preflight` reports, as an observation
  not a failure, when the configured interval is below one hour and
  registration is `open`, naming the interval and the origin, so an operator
  who weakens the limit on a public origin sees it. An interval of one hour or
  more, or registration not `open`, reports nothing.

## 4. Functional requirements

- **FR-001.** `DynamicClients` carries the interval as a validated, exactly
  renderable string (or a type that renders to one), with a constructor that
  refuses an unrenderable value (B-2) and a default of `1h` (B-1). The default
  is the one place the one-hour value lives after this spec.
- **FR-002.** `Registration::rauthy_env` reads the interval from the settings,
  not from a constant, and emits the same `DYN_CLIENT_RATE_LIMIT_REG` for an
  unset cell as 052 does today.
- **FR-003.** The `preflight` check (B-4) is a pure function of the configured
  interval, the registration mode, and whether the origin is public, so the
  test drives it without a container.
- **FR-004.** Tests cover: the default renders `1h`; a valid sub-hour interval
  renders and is reported by preflight; a valid interval of one hour or more
  renders and preflight is silent; an unrenderable value is refused at
  construction with a message naming it; and the setting is inert when
  registration is `off`.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-idp --locked --test registration_interval`
  passes (FR-004).
- **AC-2.** `cargo test -p rahi-idp --locked` and `cargo test -p rahi-ops
  --locked` pass.
- **AC-3.** A cell manifest that sets no interval renders
  `DYN_CLIENT_RATE_LIMIT_REG=1h`, byte for byte what 0.12.0 renders; a cell
  that sets `10m` renders `DYN_CLIENT_RATE_LIMIT_REG=10m` and preflight reports
  it on a public origin.
- **AC-4.** `cargo clippy --workspace --all-targets --locked -- -D warnings`
  passes.

## 6. Out of scope

- Where in the manifest or environment the operator sets the interval beyond
  the `DynamicClients` settings surface 052 established: if a new manifest
  field is chosen over an environment variable, its schema version bump is a
  036 concern and is decided when this spec is built (D-1).
- The registration mode itself (`off`, `token`, `open`), which 052 owns.
- rauthy's failed-login rate limit and blacklist, which are unrelated to
  dynamic-client registration.

## 7. Resolved decisions

- **D-1 (2026-12-22, draft; the setting rides the existing DynamicClients
  surface).** The interval is carried on `DynamicClients`, the settings 052
  already validates and renders, rather than a new standalone variable, so one
  type owns every rendered dynamic-client value and one validation path
  covers them. Whether the operator sets it through a new manifest field (a
  036 schema minor bump, the 059 precedent) or an environment variable is left
  to the build, because it does not change this spec's behavior or defaults;
  the recommendation is a manifest field for parity with the other
  registration settings. This entry records the choice of surface; the exact
  operator-facing name is settled in the build.
- **D-2 (2026-12-22, draft; a sub-hour interval is reported, not refused).**
  The owner's direction left open whether an interval below one hour should be
  allowed on a public origin; the recommendation, recorded here for the
  owner's confirmation, is to allow it and have preflight name it (B-4),
  because a deployment behind its own authenticated front door may legitimately
  want a looser or tighter limit, and a refusal would make the setting useless
  for the case it exists to serve. If the owner prefers a floor, B-4 becomes a
  refusal below that floor; that is an owner decision, not taken here.
  Owner, in one line: reply `062: allow sub-hour` to keep the recommendation
  (any interval; preflight names a sub-hour one), or `062: floor <duration>`
  (for example `062: floor 1h`) to make B-4 refuse anything below that floor.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test registration_interval
cargo test -p rahi-idp --locked
cargo test -p rahi-ops --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
