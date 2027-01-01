# rahi

**The Rust chassis for governed cells.**

rahi is the substrate the statecrafting products stand on. It gives an
application seven things it should never build twice: identity (rauthy,
co-deployed, reached only through the app's own origin), replicated state
(hiqlite, in-process, its own Raft cluster), a hash-chained decision ledger,
a deny-by-default capability kernel, an axum edge with probes, metrics, and
tracing, single-container packaging with preflight, migrate, backup, and
restore, and a dev substrate that boots the real binary in tests. An app is
a Rust binary that composes the crates and declares a manifest. It extends
the chassis; it never forks it.

The name is the lineage: enrahitu was Encore, Rauthy, Hiqlite, Turso. Drop
Encore and Turso and what remains is what this is.

## Status: v0.10.1 release candidate, the first with provenance

This repository is a specification corpus, the harness that builds it, and
the code it specifies. Spec ordinals are the build order, and each spec is
bounded to one driven session's territory. Specs 036 to 049 and 053 are
`implementation: complete`, spec 043 with the owner's waivers recorded in
its D-36, and spec 044 (the split N=3 composition) on its qualification
evidence from v0.7.1 (flipped to `complete` on `main` by #167, `b510259`,
after v0.7.1 was tagged). Specs 051, 054 and 055 are built and `implementation:
in-progress`, each waiting on a consumer check run against a release that
carries it.
The split cell's coherent export and archive identity are spec 050, a
draft.
Nine crates and the reference app exist
(`rahi-types`, `rahi-store`, `rahi-ledger`, `rahi-kernel`, `rahi-edge`,
`rahi-idp`, `rahi-ops`, `rahi-cli`, `rahi-harness`, and `apps/hello-cell`),
every source file claimed by the spec that built it. `spec-spine registry
plan` is the live answer to what is buildable now.

Implementation, publication, and operational proof are separate:

| | State |
|---|---|
| Implemented | `spec-spine registry list` reports each spec's lifecycle. A complete implementation does not imply every deployment procedure was exercised: the N=3 rollout check remains recorded rather than run (032 D-1). |
| Released or installable | Versions 0.1.0 through 0.7.1 published all nine chassis crates. 0.7.0 adds deployment epochs (041), remote identity and the split N=3 overlay for qualification (044), and syncs a cluster's raft log before acknowledging; the [release record](CHANGELOG.md#070-release-candidate-2026-10-15) names its behavior and limits, and 0.7.1 [provisions a split cell's backup admin](CHANGELOG.md#071-release-candidate-2026-10-16) (044 D-13). 0.8.0 answers an anonymous bearer-route write with the `401` challenge (051), keeps Rauthy's page policy so a browser can sign in (054), and starts the split overlay in `Parallel` (044 D-14); its [release record](CHANGELOG.md#080-release-candidate-2026-12-06) names its behavior and limits. 0.9.0 moves to upstream hiqlite 0.17.0 and Rauthy 0.38.2 (053), refuses a volume or archive an earlier release wrote with exit `2`, and retires `upgrade-cache`; its [release record](CHANGELOG.md#090-release-candidate-2026-12-07) names its behavior and limits. 0.10.0 records each passkey Rauthy accepts through the cell's origin and lets a cell read a sub's credential ids and COSE keys in process, each confirmed live against Rauthy (055); its [release record](CHANGELOG.md#0100-release-candidate-2026-12-08) names its behavior and limits. 0.10.1 is 0.10.0's code published with provenance: the crates through crates.io trusted publishing, the images with SLSA build provenance (039 D-29) and no usable SBOM (039 D-33); its [release record](CHANGELOG.md#0101-release-candidate-2026-12-08) says how to verify them. 0.10.2 is the first release whose images also carry a CycloneDX SBOM on each platform digest (039 D-32); its [release record](CHANGELOG.md#0102-release-candidate-2026-12-10) says how to verify them. 0.11.0 lands a completed sign-in on a declared landing or a validated `return_to` (057), adds governed TLS connections with manifest schema 1.1.0 (059), passes the dynamic registration setting to Rauthy (052, without B-3), and runs upstream Rauthy 0.38.4 (053 D-30); its [release record](CHANGELOG.md#0110-release-candidate-2026-12-17) names its behavior and limits. 0.12.0 signs a self-registered client `RS256` so its token is admitted (052 B-3), holds Rauthy to 0.38.4 in `preflight` while registration is advertised, makes a bearer principal's `issued_at` the token's `iat` (025 D-13), and adds the read-only verb `rahi idp registration-token` (060); its [release record](CHANGELOG.md#0120-release-candidate-2026-12-19) names its behavior and limits. 0.13.0 gives the operator three verbs to list blacklisted addresses, lift an IP block, and remove a user with a second, narrowly scoped Rauthy key (058), makes `rahi_cli::Verb` `#[non_exhaustive]` and `rahi_cli::VERBS` a slice so a later verb is not a breaking change (030 D-12), stores KV cache values under a reserved key prefix so a build with this form and one before it do not read each other's bytes for a key (012 D-12), forwards one observed client address to Rauthy (061), bounds a transaction's encoded size (064), and disables Rauthy's self-service profile pictures by default (065); its [release record](CHANGELOG.md#0130-release-candidate-2026-12-25) names its behavior and limits. 0.14.0 asks the manifest's egress ceiling before a backup to a bucket (072), seals backups to a post-quantum key and adds `rahi backup rekey` for a cell that holds a classic one (056, 063), stops a running process from serving a schema it does not know (075), admits a client that names the origin with a trailing slash (052 D-20), lets an administrator's service client reach the routes declared for it (074), and lets a cell report its own readiness checks (073); its [release record](CHANGELOG.md#0140-release-candidate-2026-12-30) names what an operator must do before upgrading. 0.15.0 lets a cell declare one route with an id in its path as service-callable, by method and pattern (077), and makes a node that waits for its cluster say so (076); its [release record](CHANGELOG.md#0150-release-candidate-2026-12-31) names its behavior and limits. 0.16.0 honours a stop that arrives during `first-boot` or `migrate` (031 D-11), makes a stopped verb wait until its store has closed (048 D-10), gives a start ten minutes before the startup probe ends it (032 D-8), lets Prometheus find the Service (032 D-7), and lets a cell ask for the name a client registered with (078); its [release record](CHANGELOG.md#0160-release-candidate-2027-01-01) names what an operator does when upgrading. Earlier versions carry none. Publication and anonymous access are proven only after the tag workflows and fresh anonymous checks pass. |
| Exercised against the pinned rauthy | spec 037's `live.yml` runs the whole suite against upstream rauthy 0.38.4 pinned by digest, with gated skips refused. The proof covers login, audience and scope enforcement, fresh backups, restart, and restore with the original user, note, and ledger head. See spec 037's Status for the passing run and revision. |
| Supported topology | N=1. Three replicas run as three processes on one host, without rauthy, in spec 035's test, which CI runs: each replica mints its own decision ids and none of thirty concurrent denials is lost. The split N=3 overlay passed spec 044's AC-3 and AC-4 on a three-node Kubernetes cluster on v0.7.1 (044 D-16); a split cell's coherent export (050) is not built, and two follow-ups stay open (#168). |

Since 0.2.0, recovery compatibility has changed: new key sets contain an
origin-bound backup passkey; old sets are not automatically upgraded and
backups refuse without it. It **does** prevent duplicate ledger IDs after
sealing, by spec 042, at the cost of a stop-the-world reindex of any chain
sealed before it and one permanent resident row per decision; the
CHANGELOG's "Upgrade limits (spec 042)" is the procedure. From 0.4.0 to
0.8.0 it used registry-published `hiqlite-patched =0.15.0-patched.3`; since
0.9.0 it uses upstream `hiqlite =0.17.0` from crates.io, so consumers drop
any `hiqlite-patched` line or hiqlite `[patch.crates-io]`, and 0.9.0 starts
on a fresh volume: a volume or archive an earlier release wrote is refused
with exit `2` (spec 053). After restart, an expired
lease is reconsidered only on a fresh request after TTL+1; restart alone does
not wake a waiter. Its operational proof is N=1, with the split N=3
overlay evidenced on one cluster (044 D-16). Publication changes no
consumer rollout target.

The declared 0.10.1 gaps are explicit. The transition has a backward-clock
revocation gap and an old restore can revive refresh credentials. A SIGKILL
or shutdown timeout before app-store shutdown completes can leave hiqlite's
unclean marker, so the next boot refuses with exit `3` until an operator
runs spec 048 B-8's recovery procedure (053 B-14); automatic healing is not
enabled, and spec 048 removed every other exit that left the marker. No
volume or archive from before 0.9.0 has a supported crossing to this
version: the patched-era crossing (`upgrade-cache`) is retired. A passkey
registered before 0.10.0 is not returned by the passkey read until it is
registered again (055 B-7).

[`docs/design/01-consumer-contract.md`](docs/design/01-consumer-contract.md)
states what a consumer gets and what is proven, by which test, against which
identity provider;
[`docs/design/02-operational-prerequisites.md`](docs/design/02-operational-prerequisites.md)
records the measurements behind the table above, the maintainer's decisions
of 2026-09-12 on them (section 8.1, recorded in the specs they govern), and
the decisions still open.

The corpus is built by
[claude-observatory](https://github.com/bartekus/claude-observatory), which
schedules the lowest-numbered ready spec, drives one fresh session through
`AGENTS.md`'s backlog protocol, ships through this repo's own `/ship`
skill and hooks, shepherds the PR through the CI wired here, and runs the
spec's `## Verification` block after merge. Done is never self-authored.

## Reading the corpus

| Start here | What it is |
|---|---|
| `specs/002-chassis-thesis/spec.md` | the seven responsibilities, the crate topology, the three-wave build order |
| `docs/design/00-lineage.md` | what was carried from enrahitu, what was cut, and why |
| `standards/spec/constitution.md` | the fourteen principles, seven of them frozen at tier 1 |
| `specs/000-rahi-bootstrap/spec.md` | what a spec is, and the frozen invariants |
| `AGENTS.md` | the session protocol and the backlog discipline |
| `docs/design/01-consumer-contract.md` | how to consume the chassis today, and the exact guarantees it gives |
| `docs/design/02-operational-prerequisites.md` | the gaps a hosted consumer meets first, measured, with the open decisions |

The crate topology:

```
apps/hello-cell        the reference app: manifest, one resource kind, one page   (034)
rahi-cli               the binary composer: serve, preflight, migrate, backup, restore  (030)
rahi-ops               the verbs, first boot, keys, the die-together supervisor   (030, 031)
rahi-idp   rahi-edge   rauthy proxy, discovery, sessions   axum, middleware, probes, obs  (020-024)
rahi-kernel rahi-ledger manifest and adjudication          decision chain, sealing  (013-015)
rahi-store             hiqlite: txn, query, lock, notify, watermark, migrate, backup  (011, 012)
rahi-types             Error and exit codes, Principal, Revision, Fence, config  (010)
rahi-harness           dev-dependency only: boots the built binary, waits on /readyz  (033)
```

Rust throughout; no Node, no Encore. rauthy is consumed as a released
binary in the same container and never forked.

## Governance

The corpus is governed by [spec-spine](https://github.com/statecrafting/spec-spine),
at the version `spec-spine.toml` pins. `make gate` runs the gate, read-only throughout (freshness, lint,
ownership coverage, coupling, DAG check); `make refresh` is the writing half,
for a session that can commit the regenerated shards; `make ci` adds the
cargo gates once a workspace exists. Derived artifacts under `.derived/` are committed
and read only through `spec-spine` subcommands. Every source file inside a
crate must be specifically claimed by a spec; a session that adds a file
claims it in the spec it is implementing.

```sh
sh scripts/statecraft/install-spec-spine.sh   # reads spec-spine.toml
make gate
spec-spine registry list
scripts/spec-dag.sh
```

## Building it with claude-observatory

```sh
cd ../claude-observatory
bun src/index.ts orchestrator projects add /path/to/rahi   # registers, qualifies, arms
bun src/index.ts orchestrator dag                          # the readiness view
bun src/index.ts orchestrator next                         # the lowest-numbered ready spec
bun src/index.ts orchestrator daemon start
```

The orchestrator's state root for this project lives under `data/`, which
is gitignored. Any spec can be pulled back to `status: draft` to hold it for
human review; drafts are visible as blockers and never scheduled.

## License

Apache-2.0, see [`LICENSE`](LICENSE). `aicortex` is Apache-2.0 and
`hqgit` is AGPL-3.0; Apache-2.0 into AGPL-3.0 is the sanctioned direction,
so both consume this chassis and both may contribute back under Apache-2.0.
