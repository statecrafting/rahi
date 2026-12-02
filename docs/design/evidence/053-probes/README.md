# Probes behind spec 053

Evidence gathered for spec 053 (the return to upstream hiqlite 0.17.0 and
Rauthy 0.38.0), a draft proposed in its own change and not yet on `main`.
This directory lands first and stands on its own: each probe below says
what it measures and how to run it, without the spec. Once the spec lands,
`specs/053-upstream-dependency-return/spec.md` references this directory
and cites the probes as D-2 to D-4, D-6 and D-7. They are probes, not rahi
tests: `unclean-stop/` is a
standalone package (its own `[workspace]`, `Cargo.lock` ignored) on rahi's
hiqlite pin under 053 B-1, so its `heal` feature (hiqlite's `auto-heal`)
never reaches a rahi build. The node's raft and API secrets and its
encryption key are drawn from the operating system's random source at run
time (`src/lib.rs`, `Secrets`), kept beside the data directory inside the
run's temporary directory, and gone with it; none is written in the source.

## `unclean-stop/`: a SIGKILLed single voter, and leases (D-2, D-3)

The package manifest, `unclean-stop/Cargo.toml`, lands in its own change: the
policy-isolation guard keeps any `Cargo.toml` apart from other paths.

```sh
cd docs/design/evidence/053-probes/unclean-stop
cargo test --test rebuild -- --test-threads=1 --nocapture                  # no auto-heal: panic, then 048 B-8
cargo test --test rebuild --features heal -- --test-threads=1 --nocapture  # auto-heal
cargo test --test lease -- --test-threads=1 --nocapture                    # debug: 2 s window
cargo test --release --test lease -- --test-threads=1 --nocapture          # release: 10 s window
cargo test --release --test sync_cost -- --test-threads=1 --nocapture      # D-6: per-write cost by LogSync mode
```

`PROBE_SYNC_DIR=<dir>` puts `sync_cost`'s stores on the volume under test.

Results, 2026-11-30, macOS 26 arm64, rustc 1.96.0, hiqlite 0.17.0:

| run | result |
|---|---|
| restart over the marker, no `auto-heal` | exit 101, "Node did not shut down gracefully - needs manual interaction", marker kept |
| 048 B-8, 600 writes, log purged | 600 of 600, consistent, reopens unchanged |
| 048 B-8, 5 kills mid-write | 425 of 425 each |
| 048 B-8, 30 writes before a snapshot, 7 runs | 30 of 30 after the replay latch; an ungated read held 21 to 29 in 6 of 7 |
| `auto-heal`, same three shapes | same counts; ungated pre-snapshot read stale in 5 of 7 |
| live holder, 12 s | never superseded, `is_locked()` true (debug and release) |
| SIGKILLed holder, node restarted | queued waiter woken after 2.99 s (debug), 10.99 s (release) |
| hung holder, watchdog drops the `Lock` at a 4 s deadline | waiter granted 4.00 s after acquisition (debug and release) |
| release with a queued waiter | granted after 6.5 ms (debug), 0.65 ms (release) |
| same, one `lock()` abandoned by a timeout first | granted after 2.78 s (debug), 11.78 s (release): one window |
| `sync_cost`, mean per write, Linux container | `ImmediateAsync` 0.34 ms, `Immediate` 0.58 ms, `IntervalMillis(200)` 0.34 ms |
| `sync_cost`, `hcloud-volumes` claim (053 D-6) | `ImmediateAsync` 1.3 ms (p50 0.4), `Immediate` 6.4 to 8.3 ms (p50 4.3), `IntervalMillis(200)` 1.5 ms |

## `rauthy-hop/`: Rauthy 0.36.2-patched.3 to 0.37.2 to 0.38.0 (D-4)

```sh
docs/design/evidence/053-probes/rauthy-hop/p3-hop.sh <bin-dir> [source-volume]
```

`<bin-dir>` holds `rauthy-0.37.2` and `rauthy-0.38.0` copied from the
upstream images (`/app/rauthy`) for the host's architecture, plus the two
`shim-*` scripts here, which add the unit to the device-grant lifetime (053
B-9) and run the upstream binary unchanged. Without `source-volume` a fresh
volume is written by `rahi-hello-cell:0.7.1`; with it, that volume is copied
and never written.

Result, 2026-11-30, fresh volume: 0.37.2 opens the patched store with keys,
clients and users unchanged; 0.38.0 opens what 0.37.2 left, unchanged;
0.38.0 directly on the patched store aborts on a 6.9 EB allocation. Not yet
run on a copy of a real volume.

`p3-hop-k8s.sh <namespace> <source-pvc> <cell-image> <bin-dir>` asks the
same questions of a restored copy of a real volume in a namespace of its
own (053 D-5), under the cell's own image, and adds one: after a failed
direct 0.38.0 start, does 0.37.2 still open that copy? The namespace holds
`ghcr-pull`, `rahi-keys` and a `p3-cell-config` ConfigMap with no
object-store key; the script refuses one that has any.

Before it copies or serves anything, the script applies a deny-all egress
NetworkPolicy (`p3-deny-egress`) to the namespace and proves it: a probe
pod must fail TCP to the internet, the object-store endpoint, cluster DNS
and the API server, and a name lookup; `P3_EGRESS_EXTRA` adds targets
(`"prod-cell <pod-ip> 8443"`). A target whose address is not a dotted IPv4
address, or whose port is not a decimal in 1 to 65535, stops the run with
exit 2 before anything reaches the probe pod's shell. Any reached target stops the run with exit
2. Result, 2026-11-30, in `rahi-qual-053` (053 D-11): without the policy
all six targets (those five and the production cell's pod) reached; with
it all six were blocked, in a pod that predated the policy and in a fresh
one.
