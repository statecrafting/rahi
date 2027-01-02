---
id: "001-agentic-harness"
title: "Agentic engineering harness: session protocol, skills, agents, hooks, gate"
status: approved
kind: "governance"
domain: "governance"
created: "2026-09-03"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 1
depends_on:
  - "000-rahi-bootstrap"
establishes:
  - "AGENTS.md"
  - "CLAUDE.md"
  - "Makefile"
  - "spec-spine.toml"
  - ".mcp.json"
  - "standards/spec/contract.md"
  - "standards/spec/templates/"
  - ".claude/settings.json"
  - ".claude/agents/"
  - ".claude/rules/"
  - ".claude/skills/"
  - ".claude/skills.sha256"
  - ".github/workflows/govern.yml"
  - ".github/dependabot.yml"
  - "CODEOWNERS"
  - ".gitattributes"
  - ".githooks/"
  - "scripts/check-authored-content.sh"
  - "scripts/spec-dag.sh"
extends:
  - { spec: "031-single-container-packaging", unit: ".github/workflows/image.yml", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: ".github/workflows/live.yml", nature: additive }
  - { spec: "039-release-and-out-of-tree-packaging", unit: ".github/workflows/release.yml", nature: additive }
summary: >
  The governed-development loop every human and every driven session runs
  inside: the cross-agent New Sessions protocol and the Working the backlog
  protocol in AGENTS.md, the Claude Code skills (the eight that sequence the
  backlog protocol, prime, setup, next, build, verify, spec, ship, shepherd,
  and the two it calls, commit and code-review), the four pipeline agents,
  the standing and path-scoped rules (including the chassis invariants
  checklist), the reliance on Statecraft's own hooks, the commit-boundary
  hook, the Makefile that is the one source of truth for what CI
  validates, and the CI workflow that re-runs the same gate. The harness
  is what makes the corpus buildable by claude-observatory.
---

# 001: Agentic engineering harness

## 1. Purpose

The corpus is only as buildable as the loop that builds it. This spec owns
that loop so that a change to how sessions are steered (a skill, a hook, a
rule, the CI gate) is a governed change coupled to a spec, never an
uncommitted habit. It is the hqgit harness (its spec 001) carried over with
one substitution: the two hqgit domain specialists and their rules are
replaced by one path-scoped chassis-invariants rule that the reviewer agent
and the code-review skill apply.

## 2. Territory

`AGENTS.md` (the cross-agent protocol authority), `CLAUDE.md` (what Claude
Code needs beyond it), `Makefile` (the CI composite), `spec-spine.toml`,
`.mcp.json`, the contract and template under `standards/spec/` (the
constitution itself is in the bypass floor and is amended only by a spec
that `amends` it), the whole `.claude/` harness, the two CI workflows and the
dependabot config, `CODEOWNERS`, `.gitattributes`, the `.githooks/` merge
driver and commit-boundary hook, and `scripts/spec-dag.sh`. The build session for any later spec is
granted authority to append a dated D-n note to this spec when it must
adjust a hook or a Makefile target to make its own territory buildable; it
may not change the protocol's substance without an amendment.

## 3. Behavior

- **B-1 (AGENTS.md is the protocol).** `AGENTS.md` carries a `## New
  Sessions` section that `/prime` executes verbatim, and a `## Working the
  backlog` section that the orchestrator extracts verbatim into every build
  prompt. Both are edited in `AGENTS.md`, never duplicated into a skill.
- **B-2 (the gate is one composite, and it never writes).** `make gate`
  runs `spec-spine check --fail-on-warn`, `spec-spine lint --fail-on-warn`,
  `spec-spine index coverage --fail-on-untraced`, `spec-spine couple --base
  $(BASE) --head HEAD`, and `scripts/spec-dag.sh`. Every verb is read-only:
  a gate that repairs the tree it is judging passes unconditionally, so
  staleness is reported and never fixed in place. `make refresh` is the
  separate writing half (`spec-spine compile`, `spec-spine index`) that a
  live session runs before committing the shards it regenerated. `BASE`
  resolves the default branch from the repository rather than assuming
  `origin/main`. `make ci` runs `make gate` and, whenever `Cargo.toml`
  exists, `cargo build --workspace --locked`, `cargo test --workspace
  --locked`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo fmt --all --check`, and `cargo deny check` when
  `deny.toml` exists. Every target is guarded so the composite is green on
  the specify-only tree.
- **B-3 (CI is the same gate, behind one check).**
  `.github/workflows/ci.yml` is the only workflow in the gate chain with event
  triggers (`pull_request`, `push` to the default branch, and `merge_group`); a
  release workflow that publishes no PR status check is outside this chain and
  keeps its own triggers (spec 031's `image.yml`). It runs
  the cargo gates when a workspace exists, the supply-chain gate when
  `deny.toml` exists, and calls `.github/workflows/govern.yml`, a reusable
  workflow (`on: workflow_call`) that runs `spec-spine check
  --fail-on-warn`, `lint --fail-on-warn`, `couple` with the PR body as waiver
  source and both endpoints as the event's frozen SHAs, `index coverage
  --fail-on-untraced`, `scripts/spec-dag.sh`, and `spec-spine attest
  --with-coupling` uploaded as a build artifact. `jobs.ci-gate` (`needs`
  every other job, `if: always()`) is the **single** status check branch
  protection requires: it fails when any job reports `failure` or
  `cancelled`, and counts a skipped job as a pass, so a conditional gate
  cannot leave a required check permanently unreported. Whichever gates a run
  did not exercise are announced as notices, so green never silently means
  "never ran". CI pins `spec-spine` to `SPEC_SPINE_VERSION` in the `Makefile`,
  which is the one place the pin is stated.
- **B-9 (derived-artifact merge hygiene).** `.gitattributes` normalizes text
  to LF on checkout and assigns the sharded `.derived/` globs to the
  `spec-spine-derived-regen` merge driver; `.githooks/merge-derived-index.sh`
  is that driver and `.githooks/enable-merge-driver.sh` registers it in a
  clone. Registration lives in `.git/config`, which is not committed, so the
  driver is opt-in per clone and the CI staleness gate stays the source of
  truth. `CODEOWNERS` names a reviewer for the corpus, the standards, the
  harness, and everything that runs with a token.
- **B-10 (the commit boundary).** `.githooks/pre-commit` refuses, and never
  repairs, three things at the one boundary no tool route bypasses: a stale
  committed shard tree, regenerated shards left out of the commit, and a
  change that drifts from its owning spec. Its coupling read passes
  `--include-uncommitted`, so it judges the index and working tree, which is
  the change a commit would record; CI's read stays over two committed
  revisions and its verdict does not depend on a runner's working tree.
  `.githooks/enable-hooks.sh` sets `core.hooksPath` in a clone, so the hook
  is opt-in per clone exactly as the merge driver is, and `git commit
  --no-verify` bypasses one commit. A commit-time run has no PR body, so a
  change needing a `Spec-Drift-Waiver:` is refused here and waived at the
  PR, where the gate judges the pushed commits.
- **B-4 (hooks; amended 2026-12-27, D-34).** This repository carries no
  Claude Code hooks: `.claude/settings.json` holds permissions and attribution
  only. The local hooks are Statecraft's own. `statecraft-cli home apply`
  installs them once per machine, for every repository that has
  `.statecraft/environment.json`. They report freshness at session start and
  at stop, recompile the registry after a spec edit, check freshness after a
  hashed-input edit, and refuse a `gh pr create` whose tree does not pass and
  a `git push` that would update the default branch. A machine or cloud
  session without `home apply` has no local gate but the opt-in commit
  boundary of B-10, and CI. Permissions allow the read-only git verbs,
  `cargo`, `make`, and `spec-spine`; they deny publishing and destructive `gh`
  verbs.
- **B-5 (skills).** `.claude/skills/` ships ten skills, the closed graph
  the protocol reaches: eight that sequence "Working the backlog" (`/prime`,
  `/setup`, `/next`, `/build <id>`, `/verify <id>`, `/spec`, `/ship`,
  `/shepherd`) and the two that graph calls (`/commit`, `/code-review`).
  Each is frozen at the spec-spine kit's tag v0.20.0 (the kit was removed
  upstream in 0.23.0), byte for byte, with its SHA-256 recorded in D-15 and
  in `.claude/skills.sha256`, and changes only by owner decision until
  Statecraft harness delivery is confirmed. A project fact belongs in
  `AGENTS.md` or a path-scoped rule, never in a skill.
- **B-6 (agents).** Four pipeline agents: `architect`, `explorer`,
  `implementer`, `reviewer`. The reviewer applies the chassis-invariants
  rule to any diff under the store, ledger, identity, or kernel crates.
- **B-7 (rules).** Three standing rules (orchestrator, governed artifact
  reads, adversarial prompt refusal) and three path-scoped rules
  (`chassis-invariants` on `crates/rahi-{store,ledger,idp,kernel}/**`,
  `build-commands` on `crates/**`, `apps/**`, `docker/**`, `deploy/**`, and
  `derived-artifacts-are-compiler-output` on `.derived/**`). The scoped
  reinforcement never replaces the standing rule it echoes: reaching for
  `jq` instead of a subcommand is a mistake whose whole shape is not opening
  a shard, so `governed-artifact-reads` stays unconditional.
- **B-8 (house style).** No em dash anywhere; conventional commits naming
  the spec id (`feat(011): ...`); no AI attribution; no session links in
  commits, PR bodies, or comments.

## 4. Functional requirements

- **FR-001.** `scripts/spec-dag.sh` reads `spec-spine registry list --json`
  (a typed read), refuses any `depends_on` cycle naming the path, refuses a
  dependency on a higher-numbered spec, and refuses a dependency on an
  unknown id. Exit 0 clean, 1 on a violation, 3 when spec-spine is absent.
- **FR-002.** `spec-spine verify <id>` is the one implementation of the
  verification protocol: it extracts every `verify:cli` fenced block from
  `specs/<id>/spec.md`, runs each non-comment line in order from the
  repository root, stops at the first non-zero exit, and reports
  `not-declared` as an honest zero for a spec with no `## Verification`
  section. `make verify SPEC=<id>` and `/verify <id>` both wrap that verb,
  and the orchestrator's verify stage runs the same one after merge. This
  repository ships no second implementation of it.
- **FR-003 (amended 2026-12-27, D-34).** `.githooks/pre-commit` exits 0 when
  `spec-spine` is absent, and stops after its freshness check when `jq` is,
  printing what was skipped. When engines are present and none is the version
  `spec-spine.toml` pins exactly, or it pins none, it refuses and names
  `make tools`.
- **FR-004 (amended 2026-12-27, D-34).** `make tools` installs the pinned
  engine into `.bin/`, where the commit-boundary hook and Statecraft's hooks
  look first.

## 5. Acceptance criteria

- **AC-1.** `make gate` exits 0 on the specify-only tree (zero packages,
  every owning unit `W-001`) and leaves the working tree unmodified.
- **AC-2.** `scripts/spec-dag.sh` exits 0 on this corpus.
- **AC-3.** `spec-spine verify 001-agentic-harness` runs this spec's block
  below and exits 0.
- **AC-4.** Branch protection on `main` requires exactly one check, `ci-gate`,
  and additionally sets: signed commits required, linear history required,
  enforcement for administrators, force pushes and deletions refused. This
  asserts a repository setting rather than a property of the checkout, so it is
  verified with `gh api repos/statecrafting/rahi/branches/main/protection`, not
  in the block below.
- **AC-5.** `.githooks/pre-commit` and `.githooks/enable-hooks.sh` are
  executable, the hook's coupling read passes `--include-uncommitted`, and
  no workflow passes that flag.

## 6. Out of scope

The orchestrator itself (claude-observatory owns its stages); the Rust
toolchain pins and lints (spec 010); the container image workflow (spec 031
extends `.github/workflows/`).

## 7. Resolved decisions

D-1 (2026-09-03, authoring). The observatory's build stage runs only the
spec-spine commands as its post-session gate on a Rust target (it gates bun
commands on a root `tsconfig.json`), so cargo correctness reaches the
pipeline through `make ci` inside the session and the CI workflow that
shepherd watches. This repo therefore never places a `tsconfig.json` or a
`package.json` at the root; there is no npm anywhere in it.

D-2 (2026-09-03, authoring). The constitution is in spec-spine's bypass
floor and is deliberately not claimed here: it changes only through a spec
that `amends` it.

D-3 (2026-09-03, authoring). The hqgit `ledger-guardian` and
`trust-reviewer` agents were not carried. rahi's invariants are fewer and
checkable by a rule; a specialist agent per crate would cost a subagent
spawn per review for a checklist the reviewer can hold.

D-4 (2026-09-05, first CI runs). B-3's "cargo gates when a workspace
exists" is guarded by an output of the `spine` job, not by `hashFiles` in
a job-level `if`. GitHub allows `hashFiles` only inside a step (a
job-level `if` is evaluated before any checkout), and the workflow fails
at startup with `calling function "hashFiles" is not allowed here`, which
reports as a run with no checks rather than as a failed gate; every
govern run on this repository failed that way until this fix. The `spine`
job probes for `Cargo.toml` and `deny.toml` after its checkout and
publishes `has_cargo` and `has_deny`; the `cargo` and `deny` jobs gate on
those. The guard's meaning is unchanged. The same review dropped the
dependabot `npm` entry for `/web`, which D-1 already rules out and which
failed on every scheduled run. Both were learned from hqgit's spec 001
D-3, where the identical workflow first hit the failure.

D-5 (2026-09-06, first multi-repo session). B-4's hooks resolve the repo
they act on from the action, not from the session. Both began with
`cd "${CLAUDE_PROJECT_DIR:-.}"`, which binds a hook to the session's
project: with sibling checkouts open, an edit under another repo
recompiled and staleness-checked this one, and a `git push` or `gh pr
create` aimed at a sibling was judged against this repo's branch and
coupling state. The staleness hook now derives the root from the edited
file (`git -C "$(dirname "$fp")" rev-parse --show-toplevel`); the push and
PR gate honours an explicit `cd <dir>` prefix in the command and otherwise
its own `cwd`; and both exit quietly unless `$root/specs` exists, so a
non-corpus repo is never gated. The same fix made the PR gate read-only.
It ran `spec-spine index`, a write, into the tree it was judging, then
blocked on the uncommitted `.derived/` its own write had just produced;
that is unrecoverable from inside the hook and mutates a tree another
session may be mid-build in. It now runs `index check` and reports a stale
index for the session to regenerate and commit. B-4's meaning is
unchanged.

D-6 (2026-09-06, the stall before 016). B-4's Stop hook reports a stale
codebase index; it does not regenerate one. It used to run `spec-spine
index`, a write, and then print "review git diff .derived/ and include it
in your commit" to a session that had already stopped. Nothing committed
the result, so the tree was left dirty. claude-observatory's build stage
refuses to start on an unclean tree and the refusal pauses the run. The
pause is not terminal on its own: standby re-drives a project when its
corpus signature changes (that repo's D-4), and the run resumes once the
precondition clears. What turns it into a stall is that nothing can clear
it. Only a session or a human cleans the tree, and a session only starts on
a clean tree, so the pipeline cannot recover from dirt it produced itself.
The same dirt also short-circuits the daemon's checkout normalization, so
the tree cannot heal itself back to the default branch. After spec 015
merged and verified, rahi sat paused for eleven hours with the daemon
healthy, logging "driving rahi, paused, flight slot released, idle,
rescan"; it resumed on its own within minutes of the tree being made clean
again. The hook now
runs `index check` and prints the command to run, which lets a stale index
reach CI as a gate failure fixed deliberately: the same read-only stance
D-5 gave the PR gate. It also exits quietly outside a spec corpus, so a
non-corpus project never sees the message.

D-7 (2026-09-06, pin bump). The `spec-spine` pin moves from 0.11.0 to
0.14.0 in every site that states it (`govern.yml`, `AGENTS.md`, `README.md`,
`/setup`, the architect agent). The corpus was verified byte-compatible
first: 0.14.0's `compile --check` and `index check` both report fresh
against shards written by 0.11.0. The bump matters here more than
anywhere: spec-spine 044 was written for this corpus's `approved` +
`in-progress` state, which 0.11.0 treats as not in flight, so every
not-yet-written unit of the spec under build was a hard error for the
whole build window. Also gained: `registry plan` (038, which `/next`
reimplemented in Python), `--json` verdicts (037), `layout.state_dir`
(039, the declared home for `data/` instead of `resolver_exclusions`),
and the 046 kit hooks, which are the D-5/D-6 fixes ported upstream.
`spec-spine index` now prints the `W-001` warnings it always recorded; on
a pending spec that is one line per not-yet-written unit and is expected.
Follow-ons (`registry plan` in the init reads, `state_dir`, retiring the
Python in `/next`) are their own change.

D-8 (2026-09-06, kit adoption). The fifteen skills under `.claude/skills/`
are the spec-spine kit's own (spec-spine spec 048), taken byte for byte,
and the three standing rules are the kit's spec 047 text. The kit's hooks
are the ones this repository wrote under D-5 and D-6, ported upstream as
spec-spine spec 046 and returned here with two additions: the `specs`
guard on `SessionStart`, and the "a waiver is a human instrument"
sentence in the PR gate's refusal. B-4's meaning is unchanged. The kit
moved every project fact out of the skills into `AGENTS.md` and the
path-scoped rules, which this repository already held (`make spine`,
`make ci`, the 0.14.0 pin, `chassis-invariants`), so nothing was lost in
the swap and a future kit update is a copy. In substance: `/next` wraps
`spec-spine registry plan` and drops the Python readiness script (the D-7
follow-on), `/spec` derives the ordinal from the registry and the enums
from `spec-spine.toml`, `/code-review` uses `compile --check` so a review
never writes, `/commit` carries the session-link and em-dash bans, and
`scripts/verify-spec.sh` is the kit's copy, which also accepts a numbered
`## N. Verification` heading.

D-9 (2026-09-07, pin bump). The `spec-spine` pin moves from 0.14.0 to
0.15.0 in every site that states it (`govern.yml`, `AGENTS.md`,
`README.md`, the architect agent); `/setup` states the pin as `<pin>`
since D-8 and needs no edit. The corpus was verified byte-compatible
first: under 0.15.0 `compile --check`, `index check`, `lint
--fail-on-warn`, `index coverage --fail-on-untraced`, and `couple` all
pass against shards written by 0.14.0, with no shard rewritten. The
fifteen kit skills, the three standing rules, and `scripts/verify-spec.sh`
were diffed against the v0.15.0 kit and are byte-identical, so D-8's "a
future kit update is a copy" held with nothing to copy; the four agent
files differ only where this repository localized the kit's placeholders,
which is what D-8 intended. Gained: `spec-spine verify <id>` (spec-spine
spec 049), the verb that retires the `verify-spec.sh` three adopters each
wrote, and `index diagnostics` with `index check --fail-on-unresolved`
(spec 050), which gives the `W-001` counts a reader and a gate. The 78
`W-001` this corpus records all belong to pending specs claiming units
not yet written, which is what a specify-first corpus is; none belong to
a spec in flight.

This change also closes the `state_dir` follow-on D-7 deferred:
`layout.state_dir = "data"` replaces `"data"` in `resolver_exclusions`,
which declares what the directory *is* (claude-observatory's state root
for this project) rather than hiding it from the resolver alone.
spec-spine's own adopter audit names this repository's `"data"` entry as
the case the knob was added for.

Not adopted here: `spec-spine verify <id>` does not yet replace
`scripts/verify-spec.sh`. The v0.15.0 kit still ships the script, FR-002
and AC-3 of this spec require it by name, and changing what a spec
requires is not a bump's business. Retiring it is its own change, and it
waits on the kit retiring its copy.

D-9 (2026-09-07, sibling parity audit). The gate chain ran on every PR and
was never binding. Branch protection on `main` required **no** status check
at all (`required_status_checks.contexts` was empty), so GitHub would merge
a PR whose CI was red; the only thing enforcing green was the `/shepherd`
skill, which is the agent that wants to merge. A corpus whose thesis is
that done is never self-authored cannot leave its merge gate to the
merger's own discretion.

It could not be fixed in the settings alone. `govern.yml` published four
separately-named checks, two of them conditional on `has_cargo` and
`has_deny`, and a skipped required check never reports a conclusion, so an
enumerated required-context list would have blocked every PR forever the
first time a guard closed. This is butler-ai's D-2 with different names:
there, two checks both literally called `gate` made a required-context list
unable to distinguish them, and branch protection was consequently never
configured at all.

B-3 now takes spec-spine's and butler-ai's shape. `ci.yml` is the only
workflow with event triggers and holds the language gates; `govern.yml`
becomes `on: workflow_call` and is called as `jobs.govern`, publishing no
check of its own; `jobs.ci-gate` aggregates every job into the one required
context, counting a skip as a pass and any `failure` or `cancelled` as a
refusal. `merge_group` is added and is inert until the merge queue is
enabled. Nothing about *what* the chain runs moved; only how many checks it
publishes and whether GitHub is willing to merge without them.

Three defects surfaced in the same audit and are fixed here rather than
filed:

- The coupling gate diffed `--base <base.sha> --head HEAD`. On a
  `pull_request` the checkout is `refs/pull/N/merge`, which re-resolves
  against the current base on every run, so the diff folded in commits
  merged after this PR opened and reported them as this PR's drift, or
  silently widened a waiver's scope. Both endpoints are now the event's
  frozen SHAs, which is what spec-spine's own CI documents.
- `.gitattributes` carried no merge driver for the sharded `.derived/`
  trees. PR #22 conflicted on exactly three of those shards, resolved by
  hand. B-9 ports spec-spine spec 020's driver, opt-in per clone.
- The `spec-spine` pin was hardcoded in `govern.yml` and restated in prose
  in `AGENTS.md` and `README.md`, which is the hand sweep D-7 had to
  perform. `SPEC_SPINE_VERSION` now lives in the `Makefile` and CI reads
  that literal, so the pin moves in one place; a `make setup` target
  consumes it too. The prose sites still name the version for a human
  reader and are no longer what CI installs.

`CODEOWNERS` is added with the same reading: the corpus, the standards, the
harness, and everything that runs with a token.

D-10 (2026-09-08, corpus amendment; the coherence guard gains a second
branch). The guard told a build session what to do when its code and its own
spec disagree, and said nothing about the case that actually arose three
times in wave 2: the spec being built requires something a `complete` spec
forbids. Sessions read the silence in opposite directions. Spec 024's session
resolved two such contradictions on its own authority (D-2, D-3), left both
specs' text intact, declared `extends` edges, and shipped. Spec 022's and
spec 025's sessions refused the same shape and held at `in-progress`, which
cost two sessions and a human PR each time. Both readings were defensible
against the guard as written, which is the defect: a rule that licenses
opposite behaviors in the same situation is not governing.

The guard now turns on whether a mechanism exists that honors both
requirements. When one does, the session takes it, records a dated decision
naming both requirements and the rejected alternatives, declares the
`extends` edge, and leaves every spec's text as it found it; a complete
spec's acceptance criterion outranks a later spec's behavior text, because
the first has been verified and the second has not. When none does, because
another spec's requirement text is itself false, the session refuses and
surfaces it, and the reconciliation is a human's. Spec 024 D-2 and spec 025
D-11 are named in the rule as the worked examples of each branch.

This ratifies 024's behavior rather than reversing it: its decisions are
sealed, its reading is now the rule, and 025's refusal remains correct under
the same rule because no mechanism could have made spec 021 B-1's issuer
text true. Rejected alternative: requiring refusal in every case, which is
safest per instance and pays for it in stalled backlog every time, and which
would have made 024's two contradictions into two more human PRs for
reconciliations that changed nothing anyone needed to adjudicate.

D-11 (2026-09-09, corpus amendment; spec-spine kit v18 adoption). The pin
moves from 0.15.0 to 0.18.0 in every site that states it (`Makefile`, which
CI reads, plus the prose in `AGENTS.md`, `README.md` and the architect
agent). Unlike D-7 and D-9 this is not only a bump: three of the four things
0.18.0 changed are protocol substance, which the Territory section reserves
for an amendment, so B-2, B-3, B-4, B-5, B-7, FR-002, AC-1, AC-3, the
`establishes` list and the summary are amended here rather than annotated.

**The gate stops writing.** `make spine` ran `compile` and `index`, both
writes, and then `index check`, so it repaired the tree it was about to
judge and the freshness half could not fail. It is replaced by `make gate`,
read-only throughout, and `make refresh`, the writing half a live session
runs before committing the shards it regenerated. `spec-spine check`
(spec-spine spec 075) reads both committed trees in one verb; the CI job
runs the same one in place of `compile --check` and `index check`.
`--fail-on-warn` is passed, which is now reachable from CI at all
(spec-spine 077). `--fail-on-unresolved` is deliberately not: on a corpus
specified before it is built, every unit of every pending spec is
unresolved by design, which is 57 of them today. spec-spine's own CI opts in
because that repository builds what it claims inside one PR; rahi will not
until the last wave lands, and taking the flag would refuse every PR.

**`scripts/verify-spec.sh` is retired.** D-9 deferred this with a named
trigger: "it waits on the kit retiring its copy". spec-spine spec 074 did
exactly that, so the trigger has fired and FR-002 and AC-3 now name
`spec-spine verify <id>`, the verb spec-spine 049 added and the one the
orchestrator's verify stage already runs after merge. Two implementations of
one protocol is the drift the verb exists to remove; this repository now
ships none of its own. `make verify SPEC=<id>` and `/verify <id>` wrap it.

**The kit ships ten skills, not fifteen.** spec-spine spec 081 audited the
set and removed the five nothing in the loop reaches: `implement-plan`
restates `build`, `validate-and-fix` restates `ship` step 1 and `shepherd`,
and `cleanup`, `research` and `refactor-claude-md` are generic recipes whose
one governed sentence each is already a standing rule. A skill nobody calls
is a rule that goes stale unwatched. `/init` is renamed `/prime`
(spec-spine 075, which spent the name `init` on the scaffolding verb). The
ten are byte-identical to the kit, which is what D-8's "a future kit update
is a copy" promised and what held here: the ten needed no local edit, only
the copy. Two files deliberately did NOT take the kit's version.
`.claude/rules/adversarial-prompt-refusal.md` is a superset of the kit's
since D-10 added the second branch, which is not upstream yet; overwriting
it would silently revoke D-10. The four agents carry this repository's
localizations, which is what D-8 intended, so they took the changed project
facts and not the kit's text. `derived-artifacts-are-compiler-output.md`,
the kit's one worked example of a path-scoped rule, is added.

**The harness surfaces were never hashed.** Every `[index]
extra_hashed_inputs` entry that ended in `/**` matched directories only, and
the hasher keeps files, so `standards/**`, `.claude/agents/**`,
`.claude/rules/**`, `.claude/skills/**`, `.github/workflows/**`,
`docs/design/**`, `docker/**` and `deploy/**` had contributed zero bytes to
any content hash since this repository was scaffolded, along with eight more
in `[index.slices]`. Editing a skill or a workflow never staled the index,
and `spec-spine attest` has been sealing a ledger that had not read the
constitution, the contract or the harness. spec-spine's `L-010` (its specs
074 and 079) is what surfaced it, and rahi is the adopter that lint was
written about: fifteen dead patterns, seven in the table the lint could
already read and eight in the table 079 taught it to read. All fifteen are
corrected to file-matching form. They are written narrowly, by shape rather
than as `dir/**/*`, because this list hashes whatever is on disk: a broad
pattern would fold in the `.DS_Store` files this tree already carries under
`.claude/skills/` and `.github/`, and make the shard hashes differ per
machine. Hashing the workflows is safe as of spec-spine 073, which folds a
workflow as a governance projection with each `uses:` pinned ref stripped,
so a Dependabot action bump moves no hash while a changed step still does;
before 073 it would have walled every bot PR on exit 2.

**97 claimed files are declared out of the hash.** With the globs live,
`L-008` reports every path a spec claims that no content hash covers. Eleven
of the pre-fix 108 were governance files the corrected globs now hash. Of the
97 that remain, 96 are Rust sources claimed as bare `file` units: a `file`
unit carries no span, and only span-backing files enter a shard hash. The
97th is `apps/.gitkeep`, a placeholder spec 034 deletes when it lands the
reference app; `deploy/README.md` is listed with them for the day spec 032
creates it.
`[lint] unwitnessed_allowed = ["crates/**/*.rs", "apps/.gitkeep",
"deploy/README.md"]` declares the gap deliberate, which is the same reading
spec-spine reached for the identical situation in its spec 057. Rejected
alternative: folding `crates/**/*` into `extra_hashed_inputs`, which the
`L-008` message itself warns against and spec-spine 057 §3.4 rules out. It
would make every code edit stale every shard, so every PR would rewrite all
22 registry shards and reintroduce exactly the conflicts sharding removed,
and `index check` would start refusing for a condition `couple` already
refuses better. The gap is not undefended: `couple` refuses a changed source
file whose owning spec did not change, and `require_ownership` refuses an
unclaimed one. What it costs is written down here, and the allowance
suppresses the warning without suppressing the count, so `spec-spine check`
still prints 97 of 97 on every run and a 98th would be visible.

**Known residue, not fixed here.** `specs/000-rahi-bootstrap/spec.md` §8
names "the `spec-dag` check in `make spine`". Spec 000 is
`implementation: n-a` and pinned at the sha256 of its normalized `spec.md`,
and the reference is prose about a target this spec owns, not a requirement
of 000. Editing another spec's text to match a rename this spec made is the
move the coherence guard exists to refuse, so it is reported rather than
taken.

D-12 (2026-09-12, corpus amendment; human decision RH-08; corrects the count
D-11 put in `AGENTS.md`). D-11 wrote "97 of 97" into the New Sessions
protocol as the unwitnessed-claim count a primed session should expect. Spec
034 then widened `[lint] unwitnessed_allowed` to the reference app's sources,
manifest, page, and README and deleted `apps/.gitkeep` (its D-10), which is
the growth D-11 anticipated, and `AGENTS.md` kept saying 97: 034 does not own
the file, and the coupling gate refuses an `AGENTS.md` edit that its owner,
this spec, does not accompany. On 2026-09-12 `spec-spine check` at `c13cc70`
printed `unwitnessed claims: 138 (138 allowed by [lint] unwitnessed_allowed)`,
so every primed session reported a discrepancy that was only stale prose.

The owner decided that the correction is routine coupled work, not a waiver,
and that dated or generated evidence is preferred over another hardcoded
count. `AGENTS.md` therefore states no number: it tells a session to report
both numbers exactly as the check prints them, that equal numbers mean every
unhashed claim is declared, and that a count above the allowance is a new
unhashed claim. The check is the generated evidence, and this entry is the
dated evidence: 138 of 138 on the day of the change. D-11's "97" stays as the
record of its own day. A verification line keeps a count from returning to
the protocol. Rejected alternatives: replacing 97 with 138, which goes stale
at the next spec that claims a file outside `crates/`; a `Spec-Drift-Waiver:`
line, which is a human instrument for a contradiction and this is a
correction the owning spec can simply make.

D-13 (2026-09-17, corpus amendment; spec-spine 0.20.0 adoption). The pin
moves from 0.18.0 to 0.20.0 in every site that states it as the pin
(`Makefile`, which CI reads, plus the prose in `AGENTS.md`, `README.md` and
the architect agent). Three sites keep `0.18.0` on purpose and are not
bumped: `AGENTS.md`'s freshness paragraph names it as the floor at which the
`check` verb first existed, which is a fact about the verb and not about the
pin; D-11 above records its own day; and
`docs/design/02-operational-prerequisites.md` is a dated measurement from
2026-09-12. Both release notes were read, 0.19.0's and 0.20.0's, because a
0.18.0 adopter crosses both.

**The versioned read document broke the one consumer that parses one.**
spec-spine's spec 093 made every read document an object carrying
`schemaVersion` beside its payload, so `registry list --json` went from a
bare array to `{ "items": [...] }`. `scripts/spec-dag.sh` did
`json.load(...)` and iterated the result, which under the new shape iterates
a dict's keys and raises `TypeError: string indices must be integers` at
exit 1, the code FR-001 reserves for a DAG violation. A tool reporting a
schema change as a dependency cycle is the failure mode typed reads exist to
prevent, so the parser now accepts both shapes, and refuses a third at exit
3 with the `schemaVersion` it was handed. FR-001's text is unchanged: it
still reads that command, and which shape the command answers in was never
its claim. Every other `--json` site in this repository (`registry plan`,
`registry show`, `registry status-report`, the verdict envelopes) is read by
an agent, not decoded by a program, and all four keep every member they had.

**The commit boundary arrives, and B-10 is new substance.** spec-spine spec
090 observed that every hook the kit ships is bound to a Claude Code tool
name, so it fires only when a session took that route; a commit is one
command whatever wrote the bytes. `.githooks/pre-commit` is the kit's, with
this repository's claim header, and it refuses rather than repairs for the
reason `make gate` does: a hook that regenerates and stages collapses "was
never stale" into "was stale until the hook fixed it", and telling those
apart is the whole content of `check`. It gains one section the kit's does
not have: the coupling read, passing `--include-uncommitted` (spec-spine
spec 102), which is the flag's only sanctioned use. Spec 102 3.4 requires
CI's unflagged verdict not to depend on a runner's working tree, so
`govern.yml` is untouched and still diffs the event's two frozen SHAs; a
verification line below keeps the flag out of every workflow. The hook is
opt-in per clone through `.githooks/enable-hooks.sh`, the same shape B-9
already uses for the merge driver, so a clone that has not run it is
governed exactly as before. `.githooks/pre-commit` carries no extension, so
`[index] extra_hashed_inputs` names it directly rather than widening
`.githooks/*.sh` to `.githooks/*`, which would fold whatever a contributor
leaves in that directory into every shard hash.

**The session hooks stop guessing, and the shepherd classifies.** The fixes
for spec-spine specs 090, 099 and 104 live in `settings.json`, which
adopters copy, so the version pin does not deliver them: the `Stop` hook
read `check` through `>/dev/null` and printed one staleness remedy on every
non-zero exit, three of which are not staleness and none of which
regenerating clears. The four hook bodies are taken from the kit whole.
`permissions` is not: this repository's list carries `cargo`, `rustup` and
`git checkout`, which the kit's does not, and the kit's carries three `npx`
entries for an install route this repository does not use. `Stop` still only
reports, which is D-6's property and is preserved by the kit's own text.
`.claude/skills/shepherd/SKILL.md` takes spec 082's severity classification,
which keeps a CRITICAL finding from consuming a remediation round; the other
nine skills needed no copy and all ten are again byte-identical to the kit,
as B-5 requires.

**Three opt-ins are declined, and the reason is the same one each time.**
`check --fail-on-unresolved` stays off: D-11's reasoning is unchanged, and
on a corpus specified before it is built every unit of every pending spec is
unresolved by design. spec-spine spec 101 makes that refusal exit 1 rather
than 2, which changes nothing while the flag is off, but it does change what
a reader must be told, so `AGENTS.md` now says an unresolved claim is a
validation failure that regenerating never clears. `[coverage]
governed_scope` (spec 097) stays empty, which is its default and the state
in which it moves no verdict: declaring a scope here would be a governance
change made to accompany a version bump, not a decision anyone took.
`[lint] unwitnessed_allowed` keeps every entry: spec 094's new `W-003` found
no near miss in this tree (`lint --fail-on-warn` reports zero warnings), so
nothing was suppressed to reach green, and nothing was removed either.

**What was measured, not assumed.** spec-spine spec 103 resolves an `amends`
chain at `verify`, so an amended acceptance is the one that runs. No spec in
this corpus declares an `amends` edge, so no effective plan could have
moved, and that was checked rather than assumed: `spec-spine verify <id>
--plan` over all 29 specs matched each spec's own declared `verify:cli`
block line for line, with 27 declaring one and 000 and 002 declaring none.
No historical acceptance was rewritten to match current code. spec 092 now
judges mode-only and binary changes at the coupling gate; this change makes
two files executable, both of them new, so there is no mode-only path in it.

**Two untracked trees are reported, not adopted.** `.agents/skills/` (ten
`SKILL.md` files) and `.codex/` (four agent `.toml` files and a
`hooks.json`) have sat untracked in this clone since 2026-09-11. They are
copies of the `.claude/` tree with a case-insensitive `claude` to `Codex`
substitution, the defect spec-spine spec 100 measured in its own repository:
nine of the ten skills and three of the four agent files reference a
`.Codex/rules/` directory that exists on no filesystem. The kit does not
ship either tree, and spec 100 delivers parity inside spec-spine alone,
naming no adopter action. They are therefore left exactly as found, tracked
by nothing and claimed by nothing. Deleting them is not this session's call,
and tracking them would claim text no author wrote. Whether rahi wants
generated non-Claude trees at all is recorded as an open decision for the
owner, not settled here.

D-14 (2026-09-23, owner decision; spec-spine 0.24.0 adoption). The pin
moves from 0.20.0 to 0.24.0 in every site that states it as the pin
(`Makefile`, which CI reads, plus the prose in `AGENTS.md`, `README.md` and
the architect agent), and D-13's verification line is replaced by this
entry's. The owner chose 0.24.0 over 0.23.0. 0.22.0 was never published: its
candidate was frozen upstream, and the list on crates.io and the GitHub
releases goes from 0.21.0 straight to 0.23.0, so no CI install could reach
it. A local 0.22.0 build had been sitting in the shared `~/.cargo/bin`. The
sites D-13 kept on purpose are still kept, and so is every dated record
naming 0.20.0 (`CHANGELOG.md`, which 039 owns, `docs/design/01`, `03`, and
`AGENTS.md`'s "since 0.20.0" sentence about an unresolved claim). All three
release notes were read (0.21.0, 0.23.0 and 0.24.0), along with
spec-spine's `docs/adopter-migration.md` at v0.23.0, because a 0.20.0
adopter crosses all of them.

**What moved, measured on `b815b18`.** The registry shards go from
`specVersion` 1.3.0 to 1.8.0 and gain `sectionDigests`: 30 of 30 shards,
+389/-30. A bare bump moves no index shard; in this change all 41 move by
their `shardHash` alone, because the `Makefile`, `AGENTS.md` and
`spec-spine.toml` are hashed inputs. The formats are mutually exclusive:
each version reads the other's shards as stale at exit 2. That is why the
pin and the shards move in one change and nothing else rides with it. With
0.24.0 on its own shards, `check`, `lint`, `index coverage`
(161 of 161 claimed), `couple` and `spec-dag` all exit 0.

**One addition: a floor.** `[meta] required_version = ">=0.24.0"` in
`spec-spine.toml`, the upgrade checklist's item 3 and what the 0.24.0 notes
ask of a corpus that uses a 0.24.0 member. It is a floor, not the pin; B-3
is unchanged, and the pin is still stated only in the `Makefile`. It is here
because of a measured hazard. The pre-commit hook and three session hooks
resolve their binary as `$SPEC_SPINE_BIN`, then `target/release`, then
`PATH`. The merge driver and `scripts/spec-dag.sh` read `PATH`. None of them
reads the pin. In the measurement for this entry, a stray 0.22.0 on `PATH`
refused a correct 0.24.0 shard tree as stale. Under the floor, 0.20.0,
0.22.0 and 0.23.0 each refuse at exit 3 and name the requirement, instead
of judging shards they cannot read. The floor does not make the resolvers
pick the right binary; it makes a wrong pick fail by name. An exact
`=0.24.0` was rejected: it would state the pin a second time, which is
against B-3.

**Nothing turns red, checked and not assumed.** Spec 100 makes `couple`
refuse history it cannot read, and both `govern.yml` jobs already check out
with `fetch-depth: 0`. `moves` and `intent` are now typed keys, and
`[frontmatter] extra_known_keys` declares only `wave`. Spec 116 only lets
`lint` pass more; it reports zero warnings both before and after.

**Left open for the owner, not settled here.** B-5 requires every skill to
be byte-identical to "the spec-spine kit's copy", and 0.23.0 removed the kit
upstream (its spec 092); the migration note calls a local harness copy
"yours" to maintain. 0.21.0 also asked adopters to re-copy four kit files
(`Makefile`, `govern.yml`, `AGENTS.md`, the shepherd skill), and rahi never
ran 0.21.0. Neither is adopted here, because either would be protocol
substance riding on a version bump. What B-5's reference means now that the
kit is gone is for the owner to decide.

D-15 (2026-09-24, owner decision; the frozen skill reference, the gate
re-copy D-14 left open, and spec-spine 0.25.0 adoption). The owner settled
both questions D-14 left open, in three parts, and moved the pin to 0.25.0,
the family-aligned release every change below is measured against.

**(a) B-5's reference is frozen at the kit's tag v0.20.0.** The kit was
removed upstream in 0.23.0 (spec-spine spec 092), so "the spec-spine kit's
copy" named nothing that still exists. The owner adopted the interim text:
the ten skills are frozen at `kit/.claude/skills/` as tagged v0.20.0, with a
SHA-256 per file recorded here, and they change only by owner decision until
Statecraft harness delivery is confirmed. B-5's closing sentence is rewritten
to say that, under the owner's authority; nothing else in B-5 moves.

Measured, not assumed: every file under `.claude/skills/` was compared with
`git show v0.20.0:kit/.claude/skills/<name>/SKILL.md` in the spec-spine
repository. All ten are byte-identical to v0.20.0; none differs, and no
skill was rewritten.

| Skill | SHA-256 (identical in rahi and at spec-spine v0.20.0) |
|---|---|
| `build` | `b67bc87d3afb59712c95a8319a2e60127a0637303cd9531c38863069d3f60415` |
| `code-review` | `acfd7133e580734ea3a20d037a40e0c8e5ceb4af46e43ec935587762b15d4d0f` |
| `commit` | `f8424d82ba47124175ef431cd2bb2b16af09c709ad413ba8702716a13cf0767d` |
| `next` | `6bd284099b2e31a18da968e66745f820a6bdc1fa6f4910a5b2b9a74c4e1e7300` |
| `prime` | `94d127b27d53c4367053c802c4237e1792669ffa2318678e26fce68ab4c5a6a4` |
| `setup` | `e7a849cce1473a8f706dd7e4dcefc4f349dcdf67379c29c089215d4000d64947` |
| `shepherd` | `4f2bbbf1b7c2ad7f4b44dda3c97c456ec4d80765b4e2651ba5fafd9fc6065f06` |
| `ship` | `9adccef05acae28e63da77d0c10e45b8549d91cc18877f373bde3f2b3dcee1e8` |
| `spec` | `28bd59ef07dbb9dd9f4cddbb1b8af34cf7fce045309c01bb6cf916498f537c73` |
| `verify` | `512c5b11ce3c56658ff2b7daf4f0e515fbc90e917590693fe781546d85a89a85` |

The same ten lines, in `shasum -a 256` format, are `.claude/skills.sha256`,
a new unit this spec establishes. It is named in `[index]
extra_hashed_inputs` and the `governance` slice beside the skills it
describes, so it is witnessed: `check` reports 157 unwitnessed claims, 157
allowed, the same as before it existed. A verification line checks the
recorded hashes through `sha256sum -c` where GNU coreutils has it and
`shasum -a 256 -c` otherwise, so the check holds on BSD, macOS and GNU alike.
Between v0.20.0 and v0.21.0 exactly one skill changed upstream, `shepherd`;
`kit/AGENTS.md` did not change between the two tags.

**(b) The gate files are rahi's own, measured against 0.25.0.** The 0.21.0
notes asked adopters to re-copy `kit/Makefile`, `kit/govern.yml`,
`kit/AGENTS.md` and the shepherd skill (specs 113, 114, 116). At v0.25.0,
`docs/corpus-map.md` maps 113 to 095 with no surviving requirement, 114 to
094 (one gate and the boundaries it holds) and 116 to 093. The owner
authorized rahi's own change to `Makefile`, `.github/workflows/govern.yml`
and `AGENTS.md`. What was read: spec-spine v0.25.0 specs 093 and 094, its
own `Makefile` `gate` target, and v0.21.0's `kit/Makefile`,
`kit/govern.yml` and `kit/AGENTS.md`.

Adopted:

- **The gate's controls (094 3.3, 3.4).** `OWNERSHIP ?= auto`, `COUPLE ?=
  1`, `PR_BODY ?=` and `HEAD ?= HEAD` in the `Makefile`. `auto` asks the
  effective configuration through `spec-spine config show`, capturing the
  read and checking its status before reading the text, so a failed read
  fails the gate rather than reading as "ownership is off". Any word outside
  each control's set is refused at exit 3, and every skip prints that the
  assertion did not run. The target echoes each governed command it runs,
  since the recipe lines that decide are silent.
- **Both CI legs call `make gate` (094 4.1).** `govern.yml` stops restating
  the chain. The push and merge-queue leg runs `make gate COUPLE=0`; the
  pull-request leg runs `make gate` with `BASE` and `HEAD` set to the event's
  frozen SHAs and `PR_BODY` naming a file it writes under `$RUNNER_TEMP`. The
  variable holding the body's text is renamed from `PR_BODY` to
  `PR_BODY_TEXT`, because make imports the environment and `PR_BODY` is now
  a path. The separate `scripts/spec-dag.sh` step is removed because the
  target runs it; the Kubernetes step stays, because it belongs to `make ci`
  and not to `make gate`.
- **The protocol shape in `AGENTS.md` (the four points 113 named).** The
  freshness verb was already `check`. Added: `spec-spine --version` as a
  startup read, consulted before any freshness verdict; the gate spelled out
  in order in "Working the backlog" step 6; the coupling base's resolution
  (`$SPEC_SPINE_DEFAULT_BRANCH`, the remote's `HEAD`, then `main`); and the
  ownership assertion's conditionality, with the announced skips. The
  sentence on the skills now names the v0.20.0 freeze and the manifest.

Kept, as rahi's legitimate differences:

- `--fail-on-unresolved` stays off, for D-11's reason; both upstream gates
  pass it.
- `scripts/spec-dag.sh` stays the gate's last step. Upstream has no
  equivalent.
- The commit-boundary hook keeps its coupling read with
  `--include-uncommitted` (B-10, D-13). 094 4.2 says spec-spine's own hook
  must not run `couple`, because a range of commits cannot contain the
  change being committed. Spec 102's flag exists to close exactly that gap,
  and B-10 uses it. The flag stays local-only; no workflow passes it.
- The pin stays in the `Makefile` and CI reads it from there (B-3). The kit
  workflow installs whatever is latest.
- The kit workflow's `BASE=origin/${{ github.base_ref }}` with the checked-out
  merge ref as head is not taken. D-9 rejected it, and 094 4.1 itself now
  requires the frozen SHAs.
- The kit workflow's separate `probe` job and its `make build test fmt
  clippy` job are not taken: `ci.yml`'s `has_cargo` output and cargo job
  already serve that role, and rahi's target is `lint`, not `clippy`.
- The v0.25.0 `Makefile`'s `spec-spine-binary` prerequisite (spec 117),
  which resolves `./target/release` ahead of `PATH`, is not taken. It was not
  among the files 0.21.0 asked adopters to re-copy, and it would change
  which binary `make` governs with. The floor below already makes a wrong
  pick fail by name.
- Nothing is taken from the kit `AGENTS.md`'s writing gate list (`compile`
  and `index` before the checks), its gitignored-derived variant, or its
  `npx` route. B-2's read-only gate and the separate `make refresh` stand.

**Every line of the Verification block stays true except one.** The line
this entry replaces is D-14's pin line, which asserted `0.24.0` and now
asserts `0.25.0`. Every other line holds as written. The B-2 lines hold
because `gate` still runs no writing verb. The B-3 lines hold: `govern.yml`
still carries `workflow_call` and no event trigger, still reads the pin
with `SPEC_SPINE_VERSION ?= `, still binds `HEAD_SHA:` to the event's head
SHA, and still has no `--head HEAD`. B-2's and B-3's text also remain true without an edit: with the
defaults, `make gate` runs the five verbs B-2 lists in B-2's order, because
`OWNERSHIP=auto` resolves to on here (`[coupling] require_ownership = true`)
and `HEAD` defaults to `HEAD`. `govern.yml` still runs every verb B-3 lists,
now through the one target. New lines assert the manifest, the controls and
their refusals, and that both legs call the target and neither restates the
chain.

**The pin.** `SPEC_SPINE_VERSION ?= 0.25.0` in the `Makefile`, and the
prose sites D-14 moved: `AGENTS.md`, `README.md` and the architect agent.
The floor moves to `[meta] required_version = ">=0.25.0"`; 0.24.0 now
refuses this tree at exit 3 and names the requirement. The dated records
naming older versions are kept (D-13, D-14, `CHANGELOG.md`, `docs/design/`,
and `AGENTS.md`'s "since 0.20.0" and "older than 0.18.0" sentences). The
0.25.0 notes were read: specs 126 to 129 are path containment for derived
output and configuration, and no schema version changed (registry 1.8.0,
index 1.1.0). None of them turns this tree red. The spec ids are plain file
names, `derived_dir` is the default relative path, and no shard is a
Windows device name. Measured on `d17a638`, a bare 0.25.0 moves no shard at
all: `check` answers fresh on both trees at exit 0. In this change the
registry moves 1 of 30 shards (this spec's own), and all 41 index shards
move by their `shardHash` alone, because `Makefile`, `AGENTS.md`,
`spec-spine.toml` and a workflow are hashed inputs.

**(c) The shepherd re-copy is deferred.** `.claude/skills/shepherd/SKILL.md`
stays at its v0.20.0 bytes, recorded above. The 0.21.0 change (spec 116, now
093: shepherd reads every reviewer, not only line-anchored comments) is not
taken, because under (a) a skill changes only by owner decision, and the
owner deferred this one.


D-16 (2026-09-25, owner decision; spec-spine 0.26.0 adoption, pinned
exactly). The owner's decision of 2026-09-25 for every repository in the
family: move the spec-spine pin to 0.26.0, or the latest published release
if newer, "pinned exactly (`required_version = "=X.Y.Z"`), in its own PR,
refreshing derived files with that binary". 0.26.0 is the latest release
on crates.io (`spec-spine-cli`) and npm on this date.

**The pin.** `SPEC_SPINE_VERSION ?= 0.26.0` in the `Makefile`, and the prose
sites D-15 moved: `AGENTS.md`, `README.md` and the architect agent.
`[meta] required_version` becomes `"=0.26.0"`: an exact pin, where D-14 and
D-15 recorded a floor. The Makefile stays the place CI reads the version
from (B-3), so the two statements must agree, and a new verification line
asserts the manifest's. The consequence is intended: a newer binary now
refuses this tree at exit 3 too, so a shared `~/.cargo/bin/spec-spine` that
moves ahead of the pin is refused by name instead of silently judging.

**Measured.** On `32dd58b`, a bare 0.26.0 moves no shard: `check
--fail-on-warn` answers fresh on both trees at exit 0, with 154 unwitnessed
claims, all allowed. In this change the registry moves this spec's shard,
and the index shards move by their `shardHash` alone, because `Makefile`,
`AGENTS.md`, `spec-spine.toml` and `.claude/agents/architect.md` are hashed
inputs.

**Every line of the Verification block stays true except one.** D-15's pin
line asserted `0.25.0`; it now asserts `0.26.0`, and one line is added for
the manifest's exact pin. No other line depends on the version. The dated
records naming older versions are kept.

D-17 (2026-09-25, owner decision; CI is the Statecraft setup profile
`github-actions-rust`, revision 7). The owner's decisions of 2026-09-24
and 2026-09-25 for every Rust repository in the family: "one CI shape: the
Statecraft setup profile `github-actions-rust`, revision 7", with, for
rahi, "Carry spec-dag, Kubernetes manifests and corpus attestation as
declared extra required jobs, and weaken nothing", and "remove the old
`ci-gate` job" because the profile's aggregate carries that name. Rendered
with `statecraft-cli` at `9bb61881ef3ec12b08f00f090bab45d8b3ee81e6`.

**What B-3 now reads as.** B-3's text is kept as the record of what was
asked. Its mechanism changes: the one triggered workflow is the profile's
`.github/workflows/statecraft-ci.yml`, and its `ci-gate` is the one
required check. It runs governance (`spec-spine check --fail-on-warn`,
`lint --fail-on-warn`, `index coverage --fail-on-untraced`, `index check
--fail-on-unresolved`, coupling with the PR body, the authored-content
rules on files, title, body and commits, each commit's tree, signed
commits), the cargo gate (build, test, clippy `-D warnings`, fmt, all
`--locked`), and an AI review. `govern.yml` is unchanged except its header
comment, and is declared as the extra required job `govern`: it still runs
`make gate` with `scripts/spec-dag.sh`, the Kubernetes manifests and the
corpus attestation, none of which the profile runs. `ci.yml` becomes a
reusable workflow holding only cargo-deny, declared as `supply-chain`,
because the old `ci-gate` needed it and so made it required. Its cargo job
is removed (the profile's code job runs the same four verbs), and its
`ci-gate` job is removed. Nothing that was required stops being required.

**Rejected.** Splitting `govern.yml` into three workflows (spec-dag,
manifests, attestation): specs 031 and 032 extend `govern.yml` and 001
establishes it, so deleting it leaves three complete specs claiming an
absent file. Keeping `ci.yml`'s triggers: the cargo gate would then run
twice on every pull request.

**Verification.** The three lines that asserted `ci.yml` carries
`ci-gate`, calls `govern.yml` and runs on `merge_group` now assert those
of `statecraft-ci.yml`; lines are added asserting `ci.yml` is reusable and
carries no `ci-gate`.

D-18 (2026-09-26, owner instruction; CI profile revision 9 and Rahi's
unresolved-claim policy). Re-render the Statecraft setup profile
`github-actions-rust` at revision 9 from statecraft-cli commit
`cecb110217f3d8a661c9dc029d5f62acbdd48bad`, with
`governance.fail_on_unresolved` set to `false`. Rahi approves work orders
before their source units exist, so unresolved claims from approved and draft
specs are intentional until those specs are implemented. The governance gate
still runs `index check`, reports every unresolved claim, and retains every
other check; only `--fail-on-unresolved` is omitted. Revision 8's alternate
`ANTHROPIC_API_KEY` credential path is included as part of the revision-9
render, without reading or changing repository secrets.

As in D-17, the producer's generic `specs/000-bootstrap/spec.md` and
`standards/spec/templates/constitution-template.md` are not committed. The
former collides with Rahi's canonical `000-rahi-bootstrap`; retaining it would
make the corpus invalid. Applying the stable post-render plan a second time
left both the tracked diff and untracked content byte-identical. The render's
local governance gate then passed with all 18 unresolved claims reported as
warnings.

D-19 (2026-09-30, owner instruction; CI profile revision 12 and
authored-content identity refusal). Match the current Statecraft CI
contract used by statecraft-cli while retaining Rahi's two declared extra
required jobs and its intentional `governance.fail_on_unresolved = false`.
Render `github-actions-rust` revision 12 from statecraft-cli commit
`5ebae5c9158673e5dd4da8e39eb4645412292d68`. Keep
`governance.require_ratified` at its default `true`: implementation paths
owned by a draft spec are refused, and ratification is a separate owner flow
whose `draft` to `approved` pull request needs the
`statecraft-review-exception` Environment approval.

The upstream two-path automation is not yet part of that shipped floor.
Spec-spine spec 168 defines `Ratify, then build` and `Ratify at merge`, but is
still `status: draft` and `implementation: pending` at spec-spine commit
`113048e4`. Rahi records that dependency and does not claim that revision 12
implements it. Until its producer ships the contract, Rahi uses the deployed
ratification pull-request flow above.

The declared authored-content checker is now explicit territory of this
spec. It refuses agent-session attribution in authored files and text, and it
also checks every commit in the candidate range for the agent author and
committer addresses named by statecraft-cli spec 028. A human whose display
name happens to match an agent remains allowed because identity is judged by
address. The checker keeps Rahi's existing Unicode and session-link rules,
uses the Statecraft exit family, and carries an offline self-test.
`.claude/settings.json` also suppresses commit, pull-request, and session URL
attribution before authored content is generated.

This profile adoption deliberately retains the exact spec-spine 0.26.0 pin.
The revision-9 base gate links its selected binary into each temporary commit
worktree. Spec-spine 0.28.0 refuses that out-of-tree link under its containment
contract, so combining the profile and engine upgrades creates a branch the
base gate cannot judge. Revision 12 copies the binary into each temporary
worktree. After this authority change merges, a separate pull request may move
the exact pin to 0.28.0 while being judged by the corrected base gate.

D-20 (2026-10-02, governance engine upgrade). The exact spec-spine pin
moves to 0.28.0 in `spec-spine.toml`, the Makefile, the Statecraft environment
pin, and the current contributor instructions. Revision 12 is now the
merged base gate, satisfying D-19's prerequisite: it copies the selected
binary into temporary commit worktrees instead of linking outside them.
The registry and index are regenerated by 0.28.0 and committed with this
adoption. Contributor hooks now distinguish findings (1), refused reads
(2), invocation errors (3), and operational errors (4), preserving
diagnostics. The commit boundary
refuses a coupling read that did not answer. Historical decisions retain the
versions they describe. This upgrade changes no spec approval or implementation state and grants no
bootstrap authority to draft spec 044.

D-21 (2026-10-02, profile migration reconciliation). Adopt Statecraft
profile revision 13 rendered by statecraft-cli `8f718e2`, following the
merged engine upgrade in D-20. The exact pin remains 0.28.0 in
`spec-spine.toml`; Makefile and the reusable governance workflow derive
it there. The installer uses `.bin/`, while `.tooling/` remains ignored
for existing installations. Preserve D-20's contributor-hook exit
contract and refusal of unanswered coupling reads. Existing govern and
supply-chain jobs remain required. Regenerate both artifact trees against
the merged corpus, including spec 044 and the bootstrap owner act.
The inputs shard uses the existing derived-regeneration merge driver.

D-22 (2026-10-08, owner decision; governance engine upgrade). The owner
directed, verbatim: "bump rahi's spec-spine pin to 0.29.0". The exact pin
moves to 0.29.0 in `spec-spine.toml`, from which the Makefile and CI derive
it (D-21), and in the Statecraft environment pin and the current
contributor instructions. The exit family is unchanged from D-20. Of the
release's changes, spec-spine spec 192 matters here: a hashed `Cargo.toml`
folds as its input projection, so a dependency-only bump no longer stales
the index and Dependabot pull requests stop waiting on a re-index commit.
The registry and index are regenerated by 0.29.0 and committed with this
adoption. The profile revision and its managed workflows are unchanged.
Historical decisions retain the versions they describe. This upgrade
changes no spec approval or implementation state.

D-23 (2026-10-25, owner-directed rollout; profile and engine upgrade).
Adopt Statecraft profile revision 21 (renderer identity `29183723d833`,
plan `25c96fa2c2b2463858350b75aad4deb6f33e0d7aeed3f78077f4988bda27296c`)
rendered by statecraft-cli `167a02f3ce69472c029bdd64d0bcd04421e3df75`, and
move the exact spec-spine pin to 0.31.0 in the same change. Revision
21's plan withholds the whole profile while the pin does not admit the
producer it links (spec-spine-core 0.31.0), so unlike D-19 the two cannot
land separately. The pin moves in `spec-spine.toml`, from which the
Makefile and CI derive it (D-21), and in the Statecraft environment pin
and the current contributor instructions. Revisions 14 to 21 add the
`code.kind = rust` selection, the rendered remote desired-state document,
governance documents read as base blobs by the review, a required
preflight job with job-level concurrency, failure summaries with the cache
artifact drop, the review stall watchdog, and the review verdict published
as a `statecraft-ai-review` check run. The govern and supply-chain
jobs remain required. The 0.30.0 and 0.31.0 releases list no exit-family
change, so D-20's contributor-hook contract holds. The registry and index
are regenerated by 0.31.0 and committed with this adoption. Historical
decisions retain the versions they describe. This upgrade changes no spec
approval or implementation state, and no crate version or lockfile entry.

D-24 (2026-10-30, owner-directed rollout; engine upgrade ahead of profile
revision 22). Move the exact spec-spine pin to 0.32.0 on its own, under
profile revision 21. Revision 22's plan refuses a pin that differs from the
producer it links (spec-spine-core 0.32.0), and its policy-isolation guard
refuses a pull request that changes `spec-spine.toml` beside any other path
apart from the generated Statecraft records; when the base carries no
guard, the candidate's copy judges the adoption. So the move that D-23 made
in one change is two pull requests here, the pin first. This one changes
`spec-spine.toml`, from which the Makefile and CI derive the pin (D-21),
the contributor instructions and pre-commit comment that name it, and the
registry and index, regenerated by 0.32.0. The 0.32.0 release lists no
exit-family change, so D-20's contributor-hook contract holds. Historical
decisions retain the versions they describe. This upgrade changes no spec
approval or implementation state, and no crate version or lockfile entry.

D-25 (2026-10-30, owner-directed rollout; profile upgrade). Adopt
Statecraft profile revision 22 (renderer identity `6da3ede78368`, plan
`spine-init:31ef82b8e3049ed1706fb64520312c74839d3616402559ce7e60285129d03cb7`)
rendered by statecraft-cli `18fb8ecc`, over the 0.32.0 pin D-24 landed
first. Revision 22 adds four required jobs, each a need
of `ci-gate`: `supply-chain` (cargo deny against the committed
`deny.toml`, cargo audit and cargo vet when configured), `workflow-lint`
(zizmor offline, then every action pinned by commit digest), `sg-scan`
and `secret-scan`; and, on a pull request, a guard that refuses a change
to a policy path (`deny.toml`, `.cargo/audit.toml`, `supply-chain/`, any
`Cargo.toml` or `Cargo.lock`, `spec-spine.toml`,
`docs/adoption/spec-spine.md`) beside any other path, apart from the
generated `.statecraft/derived/` and `.statecraft/environment.json`. Where the base carries no guard the candidate's
copy judges the adoption, which is why D-24 moved the pin alone; this
change touches no policy path, and every later change to one is its own
pull request.

Three consequences, taken in this change. First, the profile's
`supply-chain` job replaces D-17's declared extra job of the same name:
the plan refuses a declared job the profile renders, and both ran the same
cargo-deny check. `.github/workflows/ci.yml` is removed and leaves this
spec's `establishes`; `govern` stays the one declared extra required job.
Second, `workflow-lint` judges every workflow, not only the rendered ones,
so `govern.yml`, `image.yml` (spec 031), `live.yml` (spec 037) and
`release.yml` (spec 039) pin each action by its 40-hex commit digest with
the tag as a comment, check out with `persist-credentials: false` (none
pushes with git), pass step outputs to `run` through `env` rather than
template expansion, and `image.yml` grants `packages: write` per job
instead of workflow-wide; the three foreign files are `extends` edges.
Third, B-3's cargo-deny clause is now served by the profile's job. B-3's
text and D-17 are left as written; this entry supersedes D-17's
`supply-chain` declaration only. Alternatives rejected: keeping `ci.yml`
under a new job name, which runs cargo deny twice; and a zizmor
configuration that suppresses the findings, which weakens the control the
revision adds. The registry and index are regenerated and committed with
this adoption. This upgrade changes no spec approval or
implementation state, and no crate version or lockfile entry.

D-26 (2026-10-31, reconciliation; the wave of ordinals past 039). The
contract's `wave` entry said wave 3 is ordinals 030 to 039, but every
spec from 040 to 049 declares `wave: 3`, and spec 002 §5 names three waves
and no fourth. The entry now reads 030 and above, which matches the corpus
and leaves every spec's frontmatter unchanged. Rejected: a fourth wave for
040 onward, which would contradict 002's three-wave order and re-label ten
approved specs.

D-27 (2026-11-26, owner-directed rollout; profile upgrade). Adopt
Statecraft profile revision 29 (renderer identity `9d5bb0e25975`, plan
`279765aed00717eb303bb63743d78ba94e2bf7b9aa624b6dc30fe8e8325a44a0`)
rendered by statecraft-cli `68832a2a`, over the 0.32.0 pin D-24 landed.
Revisions 23 to 29 arrive together: the managed reviewer guide
`.statecraft/REVIEW.md` (23); post-merge push handling where a merge queue
is declared, which this repository does not declare (24); the optional
free-disk step, off (25); a severity and category on every AI review
finding, and no owner exception for findings that are all low and
answered (26); and policy-guard classes that ignore a workspace version
bump (27), a self-pin and the spec that owns a changed policy file (28),
and a new workspace crate that adds no package (29). No recorded setup
parameter changes, and the change touches no policy path. This upgrade
changes no spec approval or implementation state.

D-28 (2026-11-26, harness fix; a secret-scan false positive). gitleaks'
`generic-api-key` rule reads a sha256 section digest in a compiled shard as
a credential when the section's key contains a word like `tokens`: draft
052's title heading did this, and the profile's secret-scan job refused
pull request #173 on `.derived/spec-registry/by-spec/052-*.json`. The
workflow names the project's committed gitleaks configuration as the only
allowlist mechanism, so `.gitleaks.toml` extends the default ruleset with
one allowlist that requires all three of: rule `generic-api-key`, a path
under `.derived/`, and a secret of exactly 64 lowercase hex characters.
Measured with gitleaks 8.30.1 over the repository history: 13 findings
by default, 12 with the allowlist, the removed one being the 052 digest; a
non-hex value under `.derived/` and a digest outside it both still fail.
Rejected: a global path allowlist on `.derived/`, which gitleaks applies by
skipping the file whole and so would hide any secret a shard ever carried;
a regex-only allowlist, which would exempt hex-shaped secrets everywhere;
renaming 052's heading, which leaves the next such title to fail the same
way.

D-29 (2026-12-02, owner-directed rollout; profile upgrade). Adopt
Statecraft profile revision 31 (renderer identity `7f85278c1a50`, plan
`744e70a29c9bd002a3c9a1024174dd9c617b1aa348189874160ad0a505727a83`)
rendered by statecraft-cli `8266f611`, over the 0.32.0 pin D-24 landed.
Revision 30 retries a transient pinned tool download (an HTTP 408, 429,
5xx or 6xx answer or a transport failure) at most five times and verifies
the pinned digest once (statecraft-cli spec 076). Revision 31 makes the
policy-isolation guard's generated class the `derived_dir` of
`spec-spine.toml`'s `[layout]` read at the merge base, `.derived` here,
instead of the literal `.statecraft/derived/` (statecraft-cli spec 077).
Under revision 29 a policy file, its owning spec and that spec's
regenerated shards read as policy mixed with other paths, so no split of
the 2026-12-01 advisory fix passed: pull request #180 merged by a one-time
owner bypass. No recorded setup parameter changes, and the change touches
no policy path. This upgrade changes no spec approval or implementation
state.

D-30 (2026-12-25, owner-directed rollout; profile upgrade). Adopt Statecraft
profile revision 49 (renderer identity
`041f78eff1cd5794d5bdc76c38729de217c49cee2599f75d19d9070392a6c7bb`, plan
`setup-upgrade:c8db483ebc13b5f23060144d0cf014a2471395605ee253f3071116d45ae599a5`)
rendered by the released statecraft-cli 0.3.0, over the unchanged 0.32.0 pin.
The judging jobs take their tools and the tools' configuration from the base
commit or from a verified release, install the pinned spec-spine from its
attested release without a cache, and give their verdicts before anything of
the change runs. A waiver that covers more than dependency manifests and lock
files asks for the owner. `governance.owner_signers` is recorded, which every
revision since 37 requires: a reserved act is then the owner's signature over
the pull request's head, beside the environment approval. No other recorded
setup parameter changes. `AGENTS.md` and the acceptance below name the
revision. This upgrade changes no spec approval or implementation state.

D-31 (2026-12-26, owner-directed rollout; engine upgrade ahead of profile
revision 51). Move the exact spec-spine pin to 0.33.0 on its own, under profile
revision 49. `env upgrade` of the released statecraft-cli 0.4.0 withholds
revision 51 while the pin differs from the producer it links (spec-spine-core
0.33.0), and the policy-isolation guard refuses `spec-spine.toml` beside any
path other than its owning spec and the generated records. The Makefile reads
the version out of `spec-spine.toml` with `sed`, and CI does too (D-21), so
neither changes and the acceptance line that asks the Makefile for the pin
answers 0.33.0 (run on this change). So this change is the pin, this spec with
the two acceptance lines that name the pin, and the registry and index,
regenerated by 0.33.0. The contributor instructions and the pre-commit comment
that name the version move with the profile upgrade that follows.

Measured here with both binaries: `check` and `lint --fail-on-warn` exit 0 on
this corpus, and `check` exits 1 when a spec is edited without its records,
under 0.32.0 and under 0.33.0. D-20's contributor hook reads those codes, so it
behaves as before. One rule widens (spec-spine spec 214): a diff made only of
version moves in `rust-toolchain.toml`, `spec-spine.toml` or existing cargo-vet
exemptions counts as dependency-only where `auto_waive_dependency_only` is
true, as it is here. On a copy of this change holding only the pin and the
index, `couple` under 0.33.0 exits 0 and reports the violation as auto-waived. This upgrade changes no spec approval or
implementation state, and no crate version or lockfile entry.

D-32 (2026-12-26, owner-directed rollout; profile upgrade). Adopt Statecraft
profile revision 51 (renderer identity
`832b33119b0193d584c5188042b8fa203e8303e9aee2353ce95b60fe66b5b723`, plan
`setup-upgrade:e602e3a2787582dd3d3bd22d0c674b206deaf016188fcce669e90d261ff5a205`)
rendered by the released statecraft-cli 0.4.0, over the 0.33.0 pin D-31 landed.
Revision 50 also admits an owner's signature over the content of a change
(statecraft-cli spec 169), so a rebase that keeps the change keeps the
signature; a signature over one head stays valid. Revision 51 adds
`review.bump_labels` (statecraft-cli spec 196), which this repository does not
declare. No recorded setup parameter changes, so no required check is added.
`AGENTS.md` and the acceptance below name the revision. `AGENTS.md`,
`CLAUDE.md`, `README.md` and the pre-commit comment no longer repeat the engine's
version and point to `spec-spine.toml`: the policy-isolation guard refuses that
file beside them, so each pin move left them naming the old one. This upgrade changes no spec approval
or implementation state.

D-33 (2026-12-27, build decision; `govern.yml` installs spec-spine with
the profile's installer). Both jobs piped `install.sh` from spec-spine's
moving `main` branch into a shell, with no checksum and no retry. Two runs
failed on 2026-12-26 and 2026-12-27 because that download answered 503.
They now run `scripts/statecraft/install-spec-spine.sh`, which
`statecraft-ci.yml` already uses: it reads the exact pin from
`spec-spine.toml`, admits the released binary only by its build provenance,
and builds with cargo when the release cannot be fetched. The same version
is installed as before. The Makefile's local setup target is unchanged.

D-34 (2026-12-27, owner decision; Statecraft's own hooks). The owner decided
that Statecraft's own hooks replace the ones this repository carried, which
were a copy of the spec-spine kit's. The kit was removed upstream in 0.23.0,
so the copy received no fixes, and it chose the engine without reading the pin
(D-14 measured that hazard). `.claude/settings.json` loses its `hooks`;
permissions and attribution stay. B-4, FR-003, FR-004 and the summary are
amended to match.

The owner accepted the consequence: a machine or cloud session without
`home apply` has no local gate, only CI, unless the clone enabled the commit
boundary (B-10). CI judges the same tree and is unchanged.

`.githooks/pre-commit` had the same engine lookup. It now takes the first of
`.bin/spec-spine`, `target/release/spec-spine` and `PATH` whose version is the
pin, and no longer reads `SPEC_SPINE_BIN`. `make tools` runs the profile's
install script. FR-004 described a refresh inside the pull-request gate, which
B-4 had already ruled out.

The ten skills stay the frozen bytes of D-15. `/setup` still says that the
hooks in `.claude/settings.json` use `jq`; `AGENTS.md` states what is true
now, as B-5 asks of a project fact.

D-35 (2026-12-28, owner decision; the acceptance follows D-33). D-33 moved
the reading of the pin out of `govern.yml` into the profile's installer, and
the acceptance still looked for `required_version` in the workflow, so
`spec-spine verify 001-agentic-harness` stopped there. It now asks that
`govern.yml` runs `install-spec-spine.sh`, which reads the exact pin. What
D-21 requires is unchanged: CI derives the pin from `spec-spine.toml`.

D-36 (2026-12-31, engine upgrade; adopted by the owner's merge). Move the exact
spec-spine pin from 0.33.0 to 0.34.0 on its own. 0.34.0 fixes the published
advisory GHSA-jhh5-24cv-42xh (medium): up to 0.33.0 the coupling gate could
accept an edit to the wrong spec. As under D-31, the change is the pin, this
spec with the two acceptance lines that name it, and the generated records. The
profile stays at revision 51, so `.statecraft/environment.json` still names
0.33.0 as the version that profile was rendered with; it moves with the next
profile upgrade.

Two gate rules narrow. A changed line inside a section or symbol claim is owned
by the specs that claim it and by those that claim the whole file, no longer by
a spec that claims another part of the file (spec-spine spec 246). A pin move is
waived as dependency-only only from one plain release to a higher one (spec-spine
spec 239). The record format does not change: on this corpus only the digest of
`spec-spine.toml` moved before this entry was written. This upgrade changes no
spec approval or implementation state, and no crate version or lockfile entry.

D-37 (2027-01-01, profile upgrade; adopted by the owner's merge). Adopt
Statecraft profile revision 55 (renderer identity
`b2cba371f5e75faea4ec8010079b96014ce90a2cb127366d2bc56b6fe1d0159a`, plan
`setup-upgrade:266bd76bfd2249aeee1584400704d31187339c2624bd147d1d0a8be6fef1f60e`)
rendered by the released statecraft-cli 0.7.2, which links the pinned 0.34.0.
Revision 52 changes only what a review says where `review.bump_labels` is set,
which it is not here. Revision 53 asks for the owner's signature when the text of
an approved spec changes outside its record sections, its Verification and four
front matter keys, and when a command leaves a verify block. The record section
is `Resolved decisions`, the default. The `Status` section that some specs have
is not one, so a status note in an approved spec needs a signature; adding it to
`governance.spec_records` would be the owner's decision. Revision 54 installs
every engine on a runner from its verified release and no longer builds one
there; `govern.yml` already gives the installer its `GH_TOKEN`. Revision 55
tells the review which owner acts the gate requires, so that an act still to
come is no finding; the gate asks for what it asked before. No recorded setup
parameter changes, and no required check is added. This upgrade changes no spec
approval or implementation state.

## Verification

```verify:cli
scripts/spec-dag.sh
spec-spine verify 000-rahi-bootstrap
make gate
# B-2: the gate never writes. Anchored on end of line, so `index coverage`,
# which is a read, is deliberately not matched; the writing verbs are the two
# that end their line, and they belong to `refresh` alone. No \t in these
# patterns: BSD grep reads it as a tab and GNU grep as a literal `t`, which
# would make the negation below pass vacuously on the runner that matters.
sh -c '! sed -n "/^gate:/,/^$/p" Makefile | grep -qE "SPEC_SPINE\\) (compile|index)$"'
sh -c 'sed -n "/^refresh:/,/^$/p" Makefile | grep -qE "SPEC_SPINE\\) compile$"'
sh -c 'sed -n "/^refresh:/,/^$/p" Makefile | grep -qE "SPEC_SPINE\\) index$"'
# B-5: ten skills, and exactly the ten the protocol reaches.
sh -c 'test "$(ls -d .claude/skills/*/ | wc -l | tr -d " ")" = 10'
sh -c 'for s in build code-review commit next prime setup shepherd ship spec verify; do test -f ".claude/skills/$s/SKILL.md" || exit 1; done'
# B-7: the kit's one worked example of a path-scoped rule.
test -f .claude/rules/derived-artifacts-are-compiler-output.md
# D-12: the protocol states no unwitnessed-claim count; the check prints it.
sh -c '! grep -A7 "unwitnessed-claim count" AGENTS.md | grep -qE "[0-9]+ of [0-9]+"'
# FR-002: one verification protocol, one implementation of it.
sh -c '! test -e scripts/verify-spec.sh'
sh -c 'sed -n "/^verify:/,/^$/p" Makefile | grep -q "SPEC_SPINE) verify"'
# B-3 as D-17 carries it: exactly one aggregate gate, named ci-gate, in the
# profile's triggered workflow.
grep -q '^  ci-gate:' .github/workflows/statecraft-ci.yml
# B-3: the governance chain is reusable only (no event triggers of its own).
grep -q 'workflow_call' .github/workflows/govern.yml
sh -c '! grep -qE "^  (push|pull_request|merge_group):" .github/workflows/govern.yml'
# D-24: the profile renders supply-chain itself, so ci.yml is gone, and
# every workflow passes the rendered action pin check.
sh -c '! test -e .github/workflows/ci.yml'
grep -q '^  supply-chain:' .github/workflows/statecraft-ci.yml
sh scripts/statecraft/verify-action-pins.sh
# D-17: the profile's workflow is the triggered entry point, calls both as
# declared extra required jobs, and runs on the merge queue.
grep -q 'uses: ./.github/workflows/govern.yml' .github/workflows/statecraft-ci.yml
grep -q '^  merge_group:' .github/workflows/statecraft-ci.yml
# B-3: the coupling gate diffs the event's frozen SHAs, never the merge ref.
grep -q 'HEAD_SHA: ..{ github.event.pull_request.head.sha }' .github/workflows/govern.yml
sh -c '! grep -q -- "--head HEAD" .github/workflows/govern.yml'
# D-21: Makefile and CI derive the pin from spec-spine.toml.
sh -c 'test -n "$(sed -n "s/^SPEC_SPINE_VERSION ?= //p" Makefile)"'
grep -q 'install-spec-spine.sh' .github/workflows/govern.yml
# B-9: LF normalization, the merge-driver attribute, and the driver itself.
grep -q 'text=auto eol=lf' .gitattributes
grep -q 'merge=spec-spine-derived-regen' .gitattributes
test -x .githooks/merge-derived-index.sh
test -x .githooks/enable-merge-driver.sh
test -f CODEOWNERS
# B-10 / AC-5: the commit boundary is executable and opt-in per clone.
test -x .githooks/pre-commit
test -x .githooks/enable-hooks.sh
# D-34 / B-4: no Claude Code hooks here; the commit boundary reads the pin.
python3 -c 'import json; assert "hooks" not in json.load(open(".claude/settings.json"))'
sh -c '! grep -q SPEC_SPINE_BIN .githooks/pre-commit'
grep -q 'install-spec-spine.sh' Makefile
# B-10: it judges the change being committed, and it refuses rather than
# repairs, so neither writing verb may appear in it.
grep -q -- '--include-uncommitted' .githooks/pre-commit
sh -c '! grep -qE "[\"] (compile|index)" .githooks/pre-commit'
sh -c '! grep -qE "git (-C [^ ]+ )?add" .githooks/pre-commit'
# B-10 / D-13: the flag is local-only. CI's coupling verdict must not depend
# on the state of a runner's working tree (spec-spine spec 102 3.4).
sh -c '! grep -rq -- "--include-uncommitted" .github/workflows/'
# D-21: the exact released pin and profile revision are recorded once.
grep -qx 'required_version = "=0.34.0"' spec-spine.toml
sh -c "printf '%s\n' 'print-spine-version:;@echo \$(SPEC_SPINE_VERSION)' | make -s -f Makefile -f - print-spine-version | grep -qx '0.34.0'"
grep -q 'statecraft-setup:github-actions-rust@55' .statecraft/environment.json
grep -q '"require_ratified": true' .statecraft/setup/github-actions-rust.json
python3 -c 'import json; a = json.load(open(".claude/settings.json"))["attribution"]; assert a == {"commit": "", "pr": "", "sessionUrl": False}, a'
grep -q -- '--identity BASE HEAD' scripts/check-authored-content.sh
grep -q 'identity_base=$BASE_SHA' scripts/check-authored-content.sh
scripts/check-authored-content.sh --self-test
# D-15 / B-5: the ten skills are the frozen v0.20.0 bytes, one hash per file.
# sha256sum where GNU coreutils has it, shasum (BSD and macOS) otherwise.
sh -c 'test "$(grep -c . .claude/skills.sha256)" = 10'
sh -c 'for s in build code-review commit next prime setup shepherd ship spec verify; do grep -qF "  .claude/skills/$s/SKILL.md" .claude/skills.sha256 || exit 1; done'
sh -c 'if command -v sha256sum >/dev/null 2>&1; then sha256sum -c .claude/skills.sha256; else shasum -a 256 -c .claude/skills.sha256; fi >/dev/null'
# D-15: the gate's controls exist, and an unrecognised word is refused by name
# rather than read as the default.
grep -qE '^OWNERSHIP \?= auto$' Makefile
grep -qE '^COUPLE \?= 1$' Makefile
grep -qE '^HEAD \?= HEAD$' Makefile
sh -c 'make gate OWNERSHIP=yes COUPLE=0 2>&1 | grep -q "OWNERSHIP=yes is not one of auto, 1, 0"'
sh -c 'make gate COUPLE=maybe 2>&1 | grep -q "COUPLE=maybe is not one of 1, 0"'
# D-15: both CI legs call the target and neither restates the chain.
grep -qF 'make gate COUPLE=0' .github/workflows/govern.yml
grep -qF 'make gate BASE="$BASE_SHA" HEAD="$HEAD_SHA" PR_BODY="$RUNNER_TEMP/pr-body.txt"' .github/workflows/govern.yml
sh -c '! grep -qE "^ +(- )?run: (spec-spine (check|lint|couple|index)|scripts/spec-dag)" .github/workflows/govern.yml'
sh -c '! grep -qF "PR_BODY:" .github/workflows/govern.yml'
# D-13: spec-dag reads the versioned read document (spec-spine spec 093).
grep -q 'schemaVersion' scripts/spec-dag.sh
```
