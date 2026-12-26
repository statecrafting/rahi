---
id: "062-configurable-registration-interval"
title: "Configurable dynamic-client registration interval: the rate limit rauthy applies to the open registration endpoint becomes a cell setting with a one-hour default, instead of a value pinned in the chassis"
status: approved
kind: feature
domain: identity
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: complete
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
extends:
  - { spec: "052-self-registered-client-tokens", unit: "crates/rahi-idp/src/registration.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "052-self-registered-client-tokens", unit: "crates/rahi-ops/tests/preflight_registration.rs", nature: additive }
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
chassis constant, and the constant becomes the default. A cell sets the
interval through one environment variable, `RAHI_IDP_REGISTRATION_INTERVAL`,
read beside `RAHI_IDP_REGISTRATION` in `crates/rahi-ops/src/rauthy_env.rs`'s
`dynamic_clients` (D-3). One `preflight` check in
`crates/rahi-ops/src/preflight.rs` reports a sub-hour interval. It establishes
one test file. It renders no new rauthy variable (it changes the value of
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

- **D-1 (drafted 2026-12-22; approved with this spec on 2026-12-24; the
  setting rides the existing DynamicClients surface).** The interval is carried on `DynamicClients`, the
  settings 052 already validates and renders, rather than a new standalone
  variable, so one type owns every rendered dynamic-client value and one
  validation path covers them. Whether the operator sets it through a new
  manifest field (a 036 schema minor bump, the 059 precedent) or an
  environment variable is left to the build, because it does not change this
  spec's behavior or defaults; the recommendation is a manifest field for
  parity with the other registration settings. This entry records the choice
  of surface; the exact operator-facing name is settled in the build.
- **D-2 (2026-12-23, owner decision, confirmed 2026-12-24; a sub-hour interval
  is reported, not refused).** The owner's direction left open whether an
  interval below one hour should be allowed on a public origin. The owner
  decided "allow sub-hour": any interval is accepted, and preflight names one
  below an hour (B-4). The reason is that a deployment behind its own
  authenticated front door may legitimately want a looser or tighter limit,
  and a refusal would make the setting useless for the case it exists to
  serve. Alternative rejected: a floor, with B-4 refusing any interval below
  it.
- **D-3 (2026-12-25, the build's own choice under D-1, not the owner's; the
  surface is an environment variable).** D-1 left the operator surface to the
  build and leaned toward a manifest field. The build chose an environment
  variable, `RAHI_IDP_REGISTRATION_INTERVAL`, read in `rauthy_env.rs`'s
  `dynamic_clients` beside `RAHI_IDP_REGISTRATION`, the registration mode it
  pairs with, which is already read the same way. Reasons: it is the real
  parity (the mode is an environment variable, not a manifest field; only
  `access_token_lifetime_secs` pulled toward a field), and it avoids a 036
  manifest-schema minor bump inside the 0.13.0 release window. A manifest
  field can be added later without breaking any cell, whereas a field shipped
  now could not be withdrawn, so the reversible choice is taken first.
  Alternative (a), D-1's stated leaning: a manifest field on the cell manifest
  (036 schema minor bump, the 059 precedent), rejected for the window and the
  irreversibility above; the owner can reverse this at ratification of the
  completion and have the field added. Unset or empty keeps the one-hour
  default; a set value rauthy cannot read is a boot-time refusal that names
  the variable (B-2), as `with_reg_interval` names the value.
- **D-4 (2026-12-25, the build; B-4 fires on an open sub-hour interval, FR-003's public input names the origin, neither is narrowed).** B-4 reports when registration is `open` and the interval is below one hour, naming the interval and the origin; it does not gate firing on a public origin. FR-003 lists `whether the origin is public` as an input to the check. The build honors both: the notice function takes the public flag as an input and uses it in the wording (the public origin, or the origin), but fires on `open` and a sub-hour interval regardless of it, so B-4's firing condition is not narrowed and FR-003's input is still read. Gating the observation on a public origin, so a loopback `http` dev cell stays silent per D-2's looser-limit rationale, was considered and is left to the owner as a possible amendment to B-4 and FR-003; the build does not adopt it, because the observation is a non-fatal note and an open registration with a weakened limit is worth surfacing whatever the origin, which the message already names.
- **D-5 (2026-12-26, review follow-up; the refusal names both letter cases).** rauthy `v0.38.4`'s `parse_duration` accepts each unit in lower or upper case, so the validator accepts both, as B-2 asks. The two refusal messages named only the lower-case units; they now say either case is accepted. No accepted or refused value changes.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test registration_interval
cargo test -p rahi-idp --locked
cargo test -p rahi-ops --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
