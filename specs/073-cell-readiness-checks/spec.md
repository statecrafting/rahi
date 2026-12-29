---
id: "073-cell-readiness-checks"
title: "A cell reports its own readiness checks"
status: approved
kind: feature
domain: edge
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: complete
risk: low
wave: 3
depends_on:
  - "020-edge-server"
  - "030-operational-verbs"
  - "043-patched-dependency-adoption"
  - "044-n3-split-composition"
  - "049-cell-preflight-checks"
extends:
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/tests/probes.rs", nature: additive }
establishes:
  - "crates/rahi-cli/tests/readiness.rs"
summary: >
  `/readyz` answers for the store, the ledger and the identity provider, and
  an application cannot add to it. This spec adds a default-empty
  `Cell::readiness_checks`. A failing check is named in the answer, in the log
  and in a gauge, and leaves the cell ready: it reports a degraded
  application and never takes the cell out of service. Checks run after the
  chassis's own, all under one deadline, and cannot hide a chassis failure.
---

# 073: A cell reports its own readiness checks

## 1. Purpose

A cell can say before it serves whether its application state is sound (spec
049). While it serves it cannot: `/readyz` reads the store, the ledger and one
chassis check, and `Cell` has no place to add another. An application whose
schema is behind, whose active model is missing or whose dead letters pile up
looks healthy to everything that watches the probe.

The first consumer is aicortex. It needs degraded state reported, not hidden,
and does not need it to take the cell out of service.

## 2. Territory

`crates/rahi-edge/src/probes.rs` (the check type and the answer),
`Cell::readiness_checks` in `crates/rahi-cli/src/cell.rs`, and its
registration in `serve.rs`, with the tests in `crates/rahi-edge/tests/probes.rs`
and `crates/rahi-cli/tests/readiness.rs`. No manifest under `deploy/` changes.

## 3. Behavior

- **B-1 (the declaration).** `Cell` MUST expose
  `readiness_checks(state: AppState) -> Vec<CellReadiness>`, empty by default.
  Each check has a name and a function that reads the real dependency when
  called.
- **B-2 (reported).** When a check fails, `/readyz` still answers 200 with
  `"status": "ready"`, and its body lists the check's name under `degraded`.
  No application check can change the status code.
- **B-3 (the chassis first).** Application checks run only after `stopping`,
  the store, the ledger and the chassis's own check have passed. They live in
  their own list; the chassis's `ReadinessCheck` slot is not shared, because
  that slot holds one check and a second would replace it.
- **B-4 (bounds).** Application checks run side by side under one deadline of
  500 milliseconds. A check that runs out of time or panics has failed, and one
  that runs out of time is dropped (D-2).
- **B-5 (names).** At most 16 checks. A name matches `[a-z][a-z0-9_]{0,47}`, is
  unique, and is none of `store`, `ledger`, `rauthy` or `identity`. `serve`
  refuses to boot on any other declaration and says which name is wrong.
- **B-6 (what the public sees).** The shipped Ingress routes `/readyz`, so the
  body carries a check's name and nothing else from the application. The
  check's message goes to the log, when its result changes, and a gauge
  `rahi_cell_readiness{check}` is 1 when the last run passed and 0 otherwise.
- **B-7 (the other probes).** `/healthz` and `/startupz` MUST NOT ask an
  application check.
- **B-8 (absence).** A cell that declares no check gets the same `/readyz`
  answers, byte for byte, as before.

## 4. Functional requirements

- **FR-001.** The answer is built by a function over check results, tested
  without a server for every case in B-2 to B-5.
- **FR-002.** `CellReadiness` is built through a constructor and has no public
  field, so a second kind can be added later without breaking a cell.

## 5. Acceptance criteria

- **AC-1.** A cell with one failing check answers `/readyz` 200 and names it;
  the body does not contain the check's message, and the gauge is 0.
- **AC-2.** With the store down and an application check failing, `/readyz`
  answers 503 and names the store only.
- **AC-3.** A check that never returns does not hold the answer past B-4's
  bound, and is named under `degraded`.

## 6. Out of scope

- **A check that makes the cell not ready.** Nothing needs one yet (D-1). A
  spec that adds it must settle three things. `deploy/k8s/statefulset.yaml`
  uses `/readyz` as its startup probe (032 B-4), so a check failing at boot
  would have the container killed and restarted again and again: the probe has
  to move to `/startupz` first, there and in every adopter's copy. A check
  over shared state fails on every node at once and takes the whole
  application offline. And spec 043's upgrade waits for `/readyz` to answer
  200 before it records its last step.
- History or alerting: the gauge is for the operator's own monitoring.

## 7. Resolved decisions

- **D-1 (2026-12-27, owner decision).** Only reported checks are built. The
  kind that answers 503 waits until something needs it. Rejected: shipping
  both kinds with a warning.
- **D-2 (2026-12-28, build decision).** The deadline is 500 milliseconds for all
  checks together. The draft said one second for each. The shipped readiness
  probes name no `timeoutSeconds`, so Kubernetes waits one second for the whole
  answer: a check that used its full second would have failed the probe and
  taken the cell out of service, which B-2 forbids. The chassis's own reads come
  out of the same second, so a chassis that needs more than half of it can still
  fail the probe. Rejected: a longer `timeoutSeconds` in the shipped manifests,
  because an adopter's own copy would not have it.
- **D-3 (2026-12-28, build decision).** Every `/readyz` runs the checks, so
  anyone who reaches the route can cause them. The type's documentation asks for
  a cheap read that does not block its thread. Rejected: a remembered verdict,
  because B-1 asks the real dependency.

## Verification

```verify:cli
cargo test -p rahi-edge --locked
cargo test -p rahi-cli --locked --lib
cargo test -p rahi-cli --locked --test readiness
```
