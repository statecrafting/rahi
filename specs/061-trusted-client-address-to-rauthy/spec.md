---
id: "061-trusted-client-address-to-rauthy"
title: "Send rauthy a trusted client address: the proxy drops the client's own address headers and forwards the one address rahi observed under the declared proxy hops"
status: approved
kind: feature
domain: identity
created: "2026-12-22"
authors: ["Bartek Kus"]
implementation: in-progress
risk: high
wave: 3
depends_on:
  - "021-idp-proxy-and-discovery"
  - "024-hardening"
  - "030-operational-verbs"
summary: >
  rauthy counts failed logins and blacklists per client address, and with
  PROXY_MODE it reads that address from X-Real-IP or the first X-Forwarded-For
  entry, believed from its trusted loopback peer. The cell's proxy (spec 021
  B-2) forwards every client header raw, so the client's own copies of those
  headers reach rauthy: a client chooses the address rauthy attributes its
  failures to, and can get any address blacklisted for about a day. With no
  such header and no proxy declared, rauthy instead sees this proxy's loopback
  peer for every client, so one client's failed logins blacklist 127.0.0.1,
  which is every client of the cell. This spec closes both: the proxy drops
  the client's X-Real-IP and X-Forwarded-For and forwards exactly one
  X-Real-IP, the address rahi itself observed under RAHI_TRUSTED_PROXY_HOPS
  (spec 024's rule): the n-th X-Forwarded-For entry from the right behind n
  trusted proxies, or the TCP peer when none is declared. The cell is served
  with connection info so that peer exists. This closes both faults on an
  https origin. An http origin cannot: rauthy couples PROXY_MODE to an https
  issuer, so it cannot trust a forwarded address without breaking the http
  origin, and the shared-bucket lockout remains there as a documented limit
  of the local-trial mode (D-5).
extends:
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/proxy.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/config.rs", nature: amending }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/resource.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
establishes:
  - "crates/rahi-idp/tests/forwarded_address.rs"
---

# 061: Send rauthy a trusted client address

## 1. Purpose

Constitution: the IdP is the principal authority, reached only through the
app's origin, and rauthy authenticates and rate-limits its own endpoints
(spec 021 B-2's rationale). rauthy's brute-force defence is per client
address: `handle_login_delay` counts failed logins per address and, past a
threshold, blacklists that address for about a day; `catch_all` blacklists a
scanning address; the geo filter and the blacklist middleware read the same
address. With `PROXY_MODE` (set for an `https` origin, spec 021 B-6) rauthy
resolves that address from a trusted peer: its configured header, then
`X-Real-IP`, then the first `X-Forwarded-For` entry, else the socket peer
(`rauthy_common::utils::real_ip`). The cell's proxy is that trusted peer,
on loopback.

The proxy forwards every client header raw (spec 021 B-2: "no filtering"),
so a client's own `X-Real-IP` and `X-Forwarded-For` reach rauthy and are
believed. Two faults follow from the one cause, both measured against the
pinned rauthy on an isolated cell:

- **A chosen-address lockout.** A client sets `X-Real-IP` to any address and
  rauthy attributes its failed logins and its blacklist to that address. The
  blacklist escalates with the count (`login_delay::sleep_time`: 60s at 7
  failures, rising to about a day at 25), so a sustained run against a
  victim's address locks the victim out. rauthy's own defence becomes a
  denial-of-service lever.
- **A whole-cell lockout, no header needed.** With no such header and no
  proxy declared, rauthy sees the proxy's loopback peer (`127.0.0.1`) for
  every client, so failed logins from anyone blacklist `127.0.0.1` and every
  client of the cell is refused, for the same escalating duration. Measured
  at seven failures (60s) and confirmed to lock out a second, unrelated
  client.

This spec gives rauthy one trusted address per request on an `https` origin:
the address rahi itself observed, under the operator's declared proxy
topology. It honours spec 021 B-2's intent (rauthy's own IP logic decides) by
making the input to that logic the truth rather than client-chosen; it
narrows B-2's raw forwarding for exactly two headers (D-1). An `http` origin
is a local-trial mode that rauthy cannot be made to trust a forwarded address
on; the lockout persists there and is documented, not closed (B-5, D-5).

## 2. Territory

- `crates/rahi-idp/src/proxy.rs` (021, amending): the request the proxy
  builds for rauthy drops the client's `X-Real-IP` and `X-Forwarded-For` and
  carries one resolved `X-Real-IP` (B-1, B-2). The from-the-right read and
  the peer read are rebuilt here (D-2).
- `crates/rahi-idp/src/config.rs` (021, amending): `IdpConfig` carries
  `trusted_proxy_hops`, derived from the cell `Config` (spec 010).
- `crates/rahi-idp/src/resource.rs` (021, amending): the struct literal in
  its test names the new field.
- `crates/rahi-cli/src/serve.rs` (030, additive): the cell is served with
  `into_make_service_with_connect_info::<SocketAddr>()` so the proxy can read
  the TCP peer (B-3).
- `crates/rahi-idp/tests/forwarded_address.rs` (new): the acceptance tests.

This spec adds no crate, no dependency, and no environment variable. It does
not change rauthy's rendered environment: the https origin already carries
`PROXY_MODE` (spec 021 B-6, 031), and the http origin deliberately keeps none
(D-5).
`RAHI_TRUSTED_PROXY_HOPS` is spec 010's and spec 024's; this spec reads it on
a second path.

## 3. Behavior

- **B-1 (the client's address headers never travel).** The request the proxy
  sends to rauthy MUST NOT carry the client's `X-Real-IP` or
  `X-Forwarded-For`. Both are dropped in the request direction, alongside the
  hop-by-hop headers spec 021 already drops. Every other client header still
  travels raw (spec 021 B-2 otherwise unchanged).
- **B-2 (one trusted address).** The proxy MUST set `X-Real-IP` on the
  upstream request to the address rahi observed for the client, resolved by
  spec 024's rule over `RAHI_TRUSTED_PROXY_HOPS`:
  - with `n >= 1` declared hops, the `n`-th `X-Forwarded-For` entry from the
    right of the client's request (the address the outermost trusted proxy
    observed; entries the client forged sit to the left and shift nothing);
  - with `0` hops, the TCP peer of the connection to the cell; no header is
    read.

  When the rule resolves no address (no connection info, and no
  `X-Forwarded-For` entry the declared topology vouches for), the proxy MUST
  NOT set `X-Real-IP`; rauthy then falls back to its loopback peer (B-4, D-3).
  The proxy sets at most one `X-Real-IP`; it never forwards the client's.
- **B-3 (the peer is available).** `serve` MUST serve the cell's router with
  connection info (`into_make_service_with_connect_info::<SocketAddr>()`) so
  that B-2's `0`-hop case has a TCP peer to read. The cell binds a TCP
  listener (spec 030), so the peer is a socket address.
- **B-4 (the residual shared bucket is named, not hidden).** When B-2 sets no
  address, rauthy counts the request against its own loopback peer, as it did
  before this spec. This remains for a cell reached over a transport with no
  socket peer, and for genuinely same-host clients whose observed address is
  one address (D-3). It is not a defect this spec can close at the address
  layer; separating such clients needs a correctly configured proxy hop
  count.
- **B-5 (the fix is effective only where rauthy trusts the address).** rauthy
  reads `X-Real-IP` only with `PROXY_MODE` and only from a peer in
  `TRUSTED_PROXIES`; without `PROXY_MODE` (`rauthy_common::utils::real_ip`) it
  returns the socket peer and ignores every header. An `https` cell already
  sets `PROXY_MODE=true` and `TRUSTED_PROXIES=127.0.0.1/32` (spec 021 B-6,
  031), so B-2's injected `X-Real-IP` is read and both faults are closed. An
  `http` cell sets no `PROXY_MODE` and cannot be given one, because rauthy
  couples `PROXY_MODE` to an https issuer (D-5), so on `http` the injected
  header is ignored and rauthy still counts its loopback peer: the whole-cell
  lockout persists there. This spec does not change rauthy's environment; the
  `http` limit is recorded, not papered over (D-5, Out of scope).

## 4. Functional requirements

- **FR-001.** The resolution is a pure function of the request headers, the
  TCP peer (when present), and `trusted_proxy_hops`; it is exercised by
  driving the proxy router directly with a `ConnectInfo` extension, needing
  no running rauthy and no network. It mirrors
  `rahi_edge::client_identity::{forwarded, address, peer_ip}` (spec 024 B-1)
  entry for entry (D-2).
- **FR-002.** `trusted_proxy_hops` reaches the proxy through `IdpConfig`,
  derived from the cell `Config` (spec 010's `RAHI_TRUSTED_PROXY_HOPS`),
  consistent with the value spec 024's edge rate limiter keys on. The two
  paths read one setting.
- **FR-003.** The change is confined to the request the proxy builds and to
  `serve`'s service wiring. The upstream status, headers and streamed body
  are relayed unchanged (spec 021 B-2), and the passkey capture path (spec
  055) is untouched.

## 5. Acceptance criteria

- **AC-1.** With `0` hops and a TCP peer, a request carrying a forged
  `X-Real-IP` and `X-Forwarded-For` reaches rauthy with `X-Real-IP` equal to
  the peer, no `X-Forwarded-For`, and neither forged value.
- **AC-2.** With `0` hops and a TCP peer and no address header, rauthy is
  sent `X-Real-IP` equal to the peer, so one client's failures cannot
  blacklist the loopback peer for the whole cell.
- **AC-3.** With `1` hop and `X-Forwarded-For: <forged>, <client>`, rauthy is
  sent `X-Real-IP` equal to `<client>` (one from the right), the forged left
  entry and the peer both ignored, and no `X-Forwarded-For`.
- **AC-4.** With no connection info and only a forged `X-Real-IP`, the request
  reaches rauthy with no `X-Real-IP` at all (the forged header dropped,
  nothing put in its place).
- **AC-5.** FR-003 holds: spec 021's proxy tests and spec 055's passkey tests
  pass unchanged.
- **AC-6 (end to end, https).** Against the pinned rauthy in a rebuilt image,
  on an `https` cell with two distinct client addresses: a forged `X-Real-IP`
  is not what rauthy counts (the observed address is); after one client's
  failed logins lock that client out, the second client, from a different
  address, is not locked out; and behind one declared hop the from-the-right
  address is what rauthy counts. Run with two clients on an internal-only
  docker network, no published port and no stored credential.
- **AC-7 (the http limit is real, not a test gap).** On an `http` cell, the
  same two-client measurement shows the second client IS locked out after the
  first's failures, because rauthy ignores the injected header without
  `PROXY_MODE` (D-5). This is the documented limit, recorded so it is not
  mistaken for the fix failing.
- **AC-8.** `cargo test -p rahi-idp --locked`, `cargo test -p rahi-ops
  --locked --test first_boot`, `cargo build -p rahi-cli --locked`, `cargo
  clippy --workspace --all-targets --locked -- -D warnings` and `cargo fmt
  --all --check` pass.

## 6. Out of scope

- A configurable registration rate-limit interval. That is a separate change
  (its own spec) and follows this one.
- Changing rauthy's own blacklist thresholds, durations, or whether its
  IP-based defence is enabled. This spec only fixes the address rauthy reads.
- Closing the whole-cell lockout on an `http` origin. rauthy cannot trust a
  forwarded address without forcing an https issuer (D-5), so an `http` cell
  keeps the shared-bucket behaviour. A real fix needs an upstream rauthy
  change behind a patched-dependency spec; `https` is the production path.
- The edge rate limiter's own use of the peer (spec 024). Serving with
  connection info (B-3) lets that limiter key per peer where it could not
  before, but this spec adds no behaviour to it and no test of it.
- A hard preflight refusal when `RAHI_TRUSTED_PROXY_HOPS` exceeds the real
  number of proxies. rahi cannot observe the deployment topology, so it
  cannot detect this; it is the operator's responsibility (D-4).
- Refusing a request whose TCP peer is not a configured trusted-proxy address
  when hops are declared (D-6). A `RAHI_TRUSTED_PROXY_CIDRS`-style setting
  would close the direct-reachability bypass; it is recommended as a
  follow-up, not built here.

## 7. Resolved decisions

- **D-1 (2026-12-22, build session; narrows spec 021 B-2 for two headers).**
  Spec 021 B-2 forwards every client header raw and says "no filtering", on
  the rationale that rauthy authenticates and rate-limits its own endpoints
  and a second opinion is where answers differ. Forwarding a forgeable client
  address header defeats that rationale rather than serving it: rauthy's IP
  logic then decides on a client-chosen input. This spec drops exactly two
  headers (`X-Real-IP`, `X-Forwarded-For`) and replaces them with the one
  address rahi observed, so rauthy's own logic decides on the truth. Spec 021
  B-2's text is left unchanged and this departure is declared by the `extends`
  edge on its `proxy.rs` and recorded here; the mechanism honours both
  requirements, so this is the build session's to resolve (spec 001 D-10,
  `.claude/rules/adversarial-prompt-refusal.md`). The alternative, leaving the
  headers raw, was rejected: it is the defect.

- **D-2 (2026-12-22, build session; the resolver is rebuilt, not imported).**
  The from-the-right `X-Forwarded-For` read and the peer read are spec 024's
  (`rahi_edge::client_identity`). `rahi-idp` and `rahi-edge` sit at the same
  layer and neither depends on the other (spec 021 D-1, the crate topology),
  so importing is not available without a dependency edge the topology
  forbids. The functions are rebuilt in `proxy.rs`, mirroring 024's
  `forwarded`, `address` and `peer_ip` entry for entry, as spec 024 D-2 itself
  rebuilt a gate rather than cross a layer. The alternative, a shared home in
  `rahi-types`, was rejected for this fix: it would move a unit spec 024 owns
  and is broader than a security fix should be; it is noted as the right home
  if a third consumer appears.

- **D-3 (2026-12-22, build session; the residual shared bucket).** When no
  address resolves, the proxy sets no `X-Real-IP` and rauthy falls back to its
  loopback peer. This is deliberate: injecting a placeholder would be the
  whole-cell lockout again under a different address. It persists only where
  clients genuinely share one observed source address: a same-host loopback
  deployment (for example a consumer reaching the cell over loopback), or a
  NAT or bridge in front of a cell with `0` hops. rahi forwards whatever
  address it observed, loopback or private included, without rewriting or
  refusing it; a loopback or private address is a true answer when the client
  is genuinely there, and refusing it would drop back to rauthy's own loopback
  peer. The limit is inherent to address-based limiting behind a shared
  origin, not a defect this spec can close.

- **D-4 (2026-12-22, build session; `RAHI_TRUSTED_PROXY_HOPS` is the
  operator's to set correctly).** The from-the-right read is only as
  trustworthy as the hop count. Set too high, it reads an entry the client
  supplied, and address spoofing returns; set too low, it counts a whole
  trusted proxy's clients as one address. rahi cannot observe how many proxies
  actually stand in front of the cell, so it cannot refuse a wrong value at
  preflight. The operator MUST set `RAHI_TRUSTED_PROXY_HOPS` to exactly the
  number of trusted proxies in front of the cell. This matches spec 024's
  existing contract for the same variable; this spec adds no new refusal.

- **D-5 (2026-12-22, build session; an http origin cannot trust a forwarded
  address, so the http lockout is a documented limit).** rauthy reads
  `X-Real-IP` only with `PROXY_MODE` (`rauthy_common::utils::real_ip`: without
  it the socket peer is returned and every header ignored). The obvious fix,
  setting `PROXY_MODE` for an `http` origin too, was built and then reverted:
  rauthy derives its issuer scheme as `is_https = ... || proxy_mode`
  (`rauthy_config.rs`), so `PROXY_MODE` forces an `https` issuer. An `http`
  cell then advertises `https://.../auth/v1/`, rahi's discovery check (spec
  021 B-3) sees it disagree with the cell's `http` issuer, and boot fails
  (measured: `the discovery document belongs to another deployment`,
  serve_error). rauthy offers no way to trust a forwarded address while
  keeping an `http` issuer, and no HTTP-only toggle for its per-IP
  brute-force defence (only an LDAP one). So an `http` cell keeps
  `COOKIE_MODE=danger-insecure` and no `PROXY_MODE`, exactly as before this
  spec, and rauthy counts its loopback peer for every client: the whole-cell
  lockout persists on `http`. This is accepted as a limit of the `http`
  local-trial mode (its cookies already say `danger-insecure`), not closed.
  A production, multi-client cell is `https`, where the fix is effective.
  Recommendation for the owner: require `https` for any cell more than one
  client reaches; a real close of the `http` case needs an upstream rauthy
  change (decouple address trust from the issuer scheme) and belongs in a
  patched-dependency spec (043's mechanism), not here.

- **D-6 (2026-12-22, build session; direct reachability defeats the rule).**
  B-2 falls back to the TCP peer when no `X-Forwarded-For` the topology
  vouches for is present, which is right for a client that reaches the cell
  through its proxy. A caller that reaches the cell directly, bypassing the
  declared proxy (for example an in-cluster pod dialing the Service rather
  than the ingress), and sends its own `X-Forwarded-For`, is believed: the
  from-the-right read lands on that client's entry. This is D-4's hazard
  arriving by a different route. The cell MUST therefore be reachable only
  through its trusted proxy when hops are declared; direct reachability is a
  deployment fault. rahi could close it by refusing a request whose TCP peer
  is not a configured trusted-proxy address (a `RAHI_TRUSTED_PROXY_CIDRS`
  setting, mirroring rauthy's own `TRUSTED_PROXIES` but keyed on the real
  peer rahi observes rather than rauthy's loopback peer). Recommended as a
  follow-up spec, not built here: this fix stays minimal, and the setting
  needs its own behavior and preflight. Noted so the limit is legible.

- **D-7 (2026-12-25, comment correction; no behavior change).** The doc
  comment on `client_address` said an `extends` edge on 024 names the unit it
  mirrors. This spec declares no such edge: D-2 rebuilds 024's rule here and
  touches no unit 024 owns. The sentence is removed.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test forwarded_address
cargo test -p rahi-idp --locked --test proxy
cargo test -p rahi-idp --locked --test passkey
cargo test -p rahi-ops --locked --test first_boot
cargo build -p rahi-cli --locked
```
