# Probes behind spec 053

Owned by `specs/053-upstream-dependency-return/spec.md`, which cites them as
D-2, D-3 and D-4. They are probes, not rahi tests: `unclean-stop/` is a
standalone package (its own `[workspace]`, `Cargo.lock` ignored) on rahi's
hiqlite pin under 053 B-1, so its `heal` feature (hiqlite's `auto-heal`)
never reaches a rahi build.

## `unclean-stop/`: a SIGKILLed single voter, and leases (D-2, D-3)

```sh
cd docs/design/evidence/053-probes/unclean-stop
cargo test --test rebuild -- --test-threads=1 --nocapture                  # no auto-heal: panic, then 048 B-8
cargo test --test rebuild --features heal -- --test-threads=1 --nocapture  # auto-heal
cargo test --test lease -- --test-threads=1 --nocapture                    # debug: 2 s window
cargo test --release --test lease -- --test-threads=1 --nocapture          # release: 10 s window
```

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
