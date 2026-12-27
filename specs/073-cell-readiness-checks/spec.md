---
id: "073-cell-readiness-checks"
title: "A cell registers its own readiness checks"
status: draft
kind: feature
domain: edge
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: pending
risk: medium
wave: 3
depends_on:
  - "020-edge-server"
  - "030-operational-verbs"
  - "032-cluster-topology"
  - "043-patched-dependency-adoption"
  - "044-n3-split-composition"
  - "049-cell-preflight-checks"
extends:
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/probes.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "032-cluster-topology", unit: "deploy/k8s/statefulset.yaml", nature: amending }
  - { spec: "032-cluster-topology", unit: "deploy/README.md", nature: additive }
summary: >
  `/readyz` answers for the store, the ledger and the identity provider, and
  an application cannot add to it. This spec adds a default-empty
  `Cell::readiness_checks`. A check is `reported`, which names a degraded
  application in the answer and leaves it 200, or `required`, which makes the
  cell not ready. Application checks run after the chassis's own, each under a
  deadline, and cannot hide a chassis failure.
---

# 073: A cell registers its own readiness checks

## 1. Purpose

A cell can say before it serves whether its application state is sound (spec
049). While it serves it cannot: `/readyz` reads the store, the ledger and one
chassis check, and `Cell` has no place to add another. An application whose
schema is behind, whose active model is missing or whose dead letters pile up
looks healthy to everything that watches the probe.

The first consumer is aicortex. It needs degraded state reported, not hidden,
and does not need it to take the cell out of service.

## 2. Territory

`crates/rahi-edge/src/probes.rs` (the check types and the answer),
`Cell::readiness_checks` in `crates/rahi-cli/src/cell.rs`, its registration in
`serve.rs`, and the startup probe in `deploy/k8s/statefulset.yaml`.

## 3. Behavior

- **B-1 (the declaration).** `Cell` MUST expose
  `readiness_checks(state: AppState) -> Vec<CellReadiness>`, empty by default.
  Each check has a name, a kind and a function that reads the real dependency
  when called.
- **B-2 (reported).** When a `reported` check fails, `/readyz` stays 200 with
  `"status": "ready"`, and its body lists the check's name under `degraded`.
- **B-3 (required).** When a `required` check fails, `/readyz` answers 503
  `not_ready` with the check's name as `component`.
- **B-4 (the chassis first).** Application checks run only after `stopping`,
  the store, the ledger and the chassis's own check have passed. They live in
  their own list; the chassis's `ReadinessCheck` slot is not shared, because
  that slot holds one check and a second would replace it.
- **B-5 (bounds).** Application checks run side by side, each within one
  second. A check that runs out of time or panics has failed.
- **B-6 (names).** At most 16 checks. A name matches `[a-z][a-z0-9_]{0,47}`, is
  unique, and is none of `store`, `ledger`, `rauthy` or `identity`. `serve`
  refuses to boot on any other declaration and says which name is wrong.
- **B-7 (what the public sees).** The shipped Ingress routes `/readyz`, so the
  body carries a check's name and nothing else from the application. The
  check's message goes to the log, when its result changes, and a gauge
  `rahi_cell_readiness{check}` is 1 when the last run passed and 0 otherwise.
- **B-8 (startup).** `/startupz` MUST NOT ask an application check. The
  startup probe in `deploy/k8s/statefulset.yaml` moves from `/readyz` to
  `/startupz`, as `deploy/n3-split` has it, so a failing required check makes a
  pod unready and never restarts it.
- **B-9 (absence).** A cell that declares no check gets the same `/readyz`
  answers, byte for byte, as before.

## 4. Functional requirements

- **FR-001.** The answer is built by a function over check results, tested
  without a server for every case in B-2 to B-6.
- **FR-002.** `scripts/k8s-validate.sh` passes on the changed manifest.
- **FR-003.** The release note tells an adopter with their own copy of the
  manifest to move the startup probe before they declare a required check.

## 5. Acceptance criteria

- **AC-1.** A cell with one failing `reported` check answers `/readyz` 200 and
  names it; the body does not contain the check's message.
- **AC-2.** A cell with one failing `required` check answers `/readyz` 503 and
  names it, while `/startupz` and `/healthz` answer 200.
- **AC-3.** With the store down and a required check failing, `/readyz` names
  the store.
- **AC-4.** A check that never returns does not hold the answer past B-5's
  bound.

## 6. Out of scope

- Any effect of an application check on liveness.
- History or alerting: the gauge is for the operator's own monitoring.
- Checks for a cell composed without `serve`.

## 7. Open question for ratification

**Keep the `required` kind?** It has no caller yet. Its cost is real: a check
over shared state, such as a backlog in the store, fails on every node at once
and takes the whole application offline. While one fails, spec 043's upgrade
also does not record its last step, since it waits for `/readyz` to answer
200. The owner chooses:

- **(a) Keep both kinds**, documented with that warning.
- **(b) Ship `reported` only.** B-3 and AC-2 go. B-8 is then no longer needed
  and is dropped too. `required` can be added later without a breaking change
  if the kind is a `#[non_exhaustive]` enum from the start.

Approval of this draft unchanged selects (a).

B-8 changes spec 032 B-4, which names `/readyz` for the startup probe. The
approval of (a) covers that change.

## 8. Resolved decisions

None yet.

## Verification

```verify:cli
cargo test -p rahi-edge --locked
cargo test -p rahi-cli --locked --lib
scripts/k8s-validate.sh
```
