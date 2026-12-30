---
id: "059-governed-tls-connect"
title: "Govern a non-HTTP outbound connection: a net.connect capability that declares host, port and protocol, admits before connecting, pins the resolved address, and hands back a verified TLS stream"
status: approved
kind: kernel
domain: kernel
created: "2026-12-12"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "010-workspace-and-core-types"
  - "015-kernel-manifest-and-adjudication"
summary: >
  The kernel governs egress with one kind, `http.egress`: it admits a host
  and hands back a `Permit`, and the caller opens the connection with its
  own client (015 B-5, `Governed<Egress>::permit`). That fits HTTP, whose
  client the app already carries, and says nothing about a port, a
  protocol, or where the name resolved. A consumer that needs a raw TLS
  socket (aicortex 067, mail over IMAPS) has no governed path: spending an
  HTTP permit on a socket makes the manifest say less than the cell does.
  This spec adds a second egress kind, `net.connect`, in the same policy
  model as `http.egress`: the same `resources.egress` host patterns, the
  same matcher, the same adjudication and denial record. Its grants must
  also fix a port and a protocol label. The facade performs the connection
  itself. It admits the request before any socket opens, resolves the name
  once, refuses loopback, link-local and other special-purpose addresses
  (and private ranges unless the grant opts in), and connects to the pinned
  address. It completes TLS with the declared host as the verified name and
  returns the stream. Plaintext and STARTTLS are not offered.
extends:
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/capability.rs", nature: amending }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/manifest.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/adjudicate.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/facade.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/lib.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/Cargo.toml", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/observe.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/tests/manifest.rs", nature: amending }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/testdata/manifests/", nature: additive }
  - { spec: "010-workspace-and-core-types", unit: "crates/rahi-types/src/version.rs", nature: amending }
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.dependencies" }, nature: additive }
establishes:
  - "crates/rahi-kernel/src/connect.rs"
  - "crates/rahi-kernel/tests/connect.rs"
---

# 059: Govern a non-HTTP outbound connection

## 1. Purpose

Constitution: deny by default. The manifest declares a ceiling, the kernel
enforces it, and every denial is ledgered. For egress the ceiling today is
a list of host patterns (`resources.egress`) and one kind, `http.egress`.
`Governed<Egress>::permit` admits a host and returns a `Permit`, "the
evidence a caller shows its own client". The chassis ships no HTTP client,
so it governs which hosts a service may reach and leaves the transport to
the caller (015 B-5).

That is enough for HTTP. It is not enough for anything else:

- A permit names a host and no port or protocol, so a grant for
  `api.example.com` admits a connection to any port on it.
- The caller resolves the name after the kernel has admitted it. A name
  that resolves to `127.0.0.1` or `169.254.169.254` reaches the cell's own
  loopback services (rauthy's admin API, hiqlite) or a cloud metadata
  endpoint under a grant written for a public host. That is DNS rebinding,
  and nothing in the permit closes it.
- Whether the connection uses TLS, and against which name, is the
  caller's business.

aicortex 067 (mail import over IMAPS, aicortex PR #200) needs an outbound
TLS socket to a mail server. Its review rightly refused spending an
`http.egress` permit on it, and its D-1 asks rahi for a protocol-neutral
capability: "host, port and protocol declared in the manifest, admitted by
the kernel before the socket opens". The chassis is consumed, never forked,
so the capability belongs here.

## 2. Territory

- `crates/rahi-kernel/src/capability.rs` (015): the kind `net.connect` and
  the constraint fields `port`, `protocol` and `allow_private`.
- `crates/rahi-kernel/src/manifest.rs` (015): validating a `net.connect`
  capability (B-2).
- `crates/rahi-kernel/src/adjudicate.rs` (015): a request that carries a
  port and a protocol.
- `crates/rahi-kernel/src/connect.rs` (new): resolution, the address
  policy, the dial, and the TLS handshake.
- `crates/rahi-kernel/src/facade.rs`, `lib.rs` (015):
  `Governed<Egress>::connect` and its re-exports.
- `crates/rahi-kernel/Cargo.toml` (015) and the root
  `[workspace.dependencies]` (010): `tokio-rustls` and
  `rustls-platform-verifier`, both already in the lock file through
  `reqwest`, and tokio's `net` feature.
- `crates/rahi-types/src/version.rs` (010): `MANIFEST_SCHEMA_VERSION` moves
  to `1.1.0`.
- `crates/rahi-kernel/tests/connect.rs` (new): the acceptance tests.

## 3. Behavior

- **B-1 (one policy model, a second kind).** `net.connect` joins the closed
  kind vocabulary (015 B-1) in the egress resource family, beside
  `http.egress`. Its declared resource is a host pattern drawn from
  `resources.egress` and matched by the same rule `http.egress` uses
  (`ResourceName::matches_host`: exact, or `*.suffix` covering at least one
  more label). Both kinds share one resource list, one matcher, one
  `Constraints` type, one `Kernel::admit` path, and one denial record
  (015 B-4, B-6). `http.egress` keeps its meaning and its API unchanged.
- **B-2 (what a grant must declare).** A `net.connect` capability MUST
  carry, in `constraints`:
  - `port`: one TCP port, `1` to `65535`, matched exactly (no ranges);
  - `protocol`: a lowercase label naming the application protocol (for
    example `imaps`), matched exactly against the request and recorded on
    every decision;
  - optionally `allow_private = true` (B-5).

  The resource MUST be a DNS name or a `*.suffix` pattern, never an IP
  literal, because the TLS handshake (B-6) verifies a name. A `net.connect`
  capability missing `port` or `protocol`, or naming an IP literal, is
  `Error::Validation` at manifest load. An `http.egress` capability that
  declares `port`, `protocol` or `allow_private` is also
  `Error::Validation`: those fields would read as a restriction that
  `permit` cannot enforce.
- **B-3 (admission before any socket).**
  `Governed<Egress>::connect(actor, host, port, protocol)` adjudicates a
  request carrying all three before it resolves or dials anything. A host,
  port or protocol outside every covering grant is `Error::Denied` and one
  ledgered decision (015 B-6). No packet leaves the cell on a denied
  request, a DNS query included.
- **B-4 (resolve once, pin, never re-resolve).** On admission the facade
  resolves the host once, through the system resolver. It judges every
  returned address against B-5. If any address is refused, the whole
  connection is refused with a ledgered decision naming the refused
  address and its range: a name answering with a mix of public and
  private addresses is the shape of a rebinding attempt, so the facade
  does not pick the public one. Otherwise it dials the returned addresses
  in order until one accepts. The stream it returns is bound to that one
  address for its whole life. Nothing re-resolves the name, follows a
  referral, or reconnects. A protocol's own referral or redirect (an IMAP
  `REFERRAL`, an SMTP relay hint) is the caller's to act on, and acting on
  it means a new `connect` call, admitted afresh.
- **B-5 (the address policy).** These are always refused:
  - IPv4: `0.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `224.0.0.0/4`,
    `240.0.0.0/4` (which contains `255.255.255.255`);
  - IPv6: `::/128`, `::1/128`, `fe80::/10`, `ff00::/8`;
  - IPv6 forms whose embedded IPv4 cannot be read reliably, or that are
    deprecated: `::/96` (IPv4-compatible), `::ffff:0:0:0/96` (SIIT
    IPv4-translated), `64:ff9b:1::/48` (RFC 8215 local-use NAT64, whose
    embedding depends on a prefix length the cell cannot know), and
    `2001::/32` (Teredo, whose IPv4 is obfuscated);
  - any address that embeds an IPv4 address the IPv4 rules above, or
    the private rules below, would refuse: `::ffff:0:0/96`
    (IPv4-mapped, the low 32 bits), `64:ff9b::/96` (RFC 6052 well-known
    NAT64, the low 32 bits), and `2002::/16` (6to4, bits 16 to 47). The
    embedded address is judged exactly as if it had been answered
    directly, `allow_private` included.

  These are refused unless the grant declares `allow_private = true`:
  - IPv4: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
    `100.64.0.0/10`;
  - IPv6: `fc00::/7`.

  Loopback is never admissible. Inside one deployment unit it reaches
  rauthy's admin API and the stores, which no app capability may reach
  around the chassis.
- **B-6 (TLS, verified against the declared name).** Every `net.connect`
  connection is TLS. The facade completes the handshake (TLS 1.2 or 1.3,
  `rustls`) with the admitted host as the SNI name and as the name the
  certificate is verified against. It verifies with
  `rustls-platform-verifier`, the trust store the cell's HTTP client
  (`reqwest`) already uses. It returns the stream only after the handshake
  verifies. A handshake whose certificate does not verify is refused with
  a ledgered decision (reason `tls-verification`): it is the one failure
  after admission that can mean someone is in the path. Plaintext TCP and
  STARTTLS are not offered.
- **B-7 (bounded).** Resolution, dial and handshake together are bounded
  by one deadline, 10 seconds by default. A caller may shorten it and never
  lengthen it. Running out is `Error::Upstream` naming the stage. A
  resolution failure, a refused dial, or a timeout is `Error::Upstream` and
  not a decision, because nothing the policy decided failed.
- **B-8 (what the decision chain records).** A `net.connect` denial
  carries, in the decision payload (015 B-6), the capability id when a
  grant was matched, the kind, the host, the port, the protocol, and the
  reason. The reasons are `no-grant` (B-3), `address-refused` with the
  refused address and range name (B-4, B-5), or `tls-verification` with
  the verifier's error class (B-6). An admitted connection is not ledgered,
  as with every other allowed operation (015 B-6). It is observed: the
  decision observer (015 B-7) and the governed-operation span (023) carry
  the host, port, protocol and the pinned address.
- **B-9 (schema).** `MANIFEST_SCHEMA_VERSION` moves from `1.0.0` to
  `1.1.0`: a new kind and new optional constraint fields are additive. A
  manifest that uses `net.connect` or the new fields MUST name
  `schema_version` `1.1.0` or later, and one that does not is
  `Error::Validation` naming the version it needs. A `1.0.0` manifest
  keeps loading unchanged, and its hash (015 B-2) is unchanged because no
  field it declares changed.

## 4. Functional requirements

- **FR-001.** The address policy of B-5 is one pure function over an
  `IpAddr` returning admit, refuse-always (with the range name), or
  refuse-unless-private (with the range name). It is unit tested at
  every range's first and last address and at one address outside each,
  including `::ffff:127.0.0.1`, `::ffff:10.0.0.1`, `64:ff9b::a9fe:a9fe`,
  `64:ff9b:1::7f00:1`, `2002:7f00:1::1` (6to4 for `127.0.0.1`),
  `2002:0a00:5::1` (6to4 for `10.0.0.5`, refused unless private is
  allowed), `2001:0:4136:e378::1` (Teredo), `::7f00:1`, and
  `169.254.169.254`.
- **FR-002.** The connector's constructor takes three seams and no
  others: a resolver (name to addresses), a dialer (address to TCP
  stream), and a set of extra trust roots. Production passes
  `tokio::net::lookup_host`, `TcpStream::connect`, and no extra roots. The
  tests pass a resolver answering a fixed set, a dialer that records the
  address it was asked for and connects to a loopback TLS listener, and
  the root of FR-004. The address policy, the verifier and the name it
  verifies are not seams: every constructor uses B-5's policy and
  `rustls-platform-verifier`, and extra roots can only add trust anchors
  to that verifier, never replace it or skip the name check. No cargo
  feature changes any of this (a test-only feature on the crate's own
  dev-dependency breaks `cargo package`).
- **FR-003.** Manifest tests: a `net.connect` capability without `port`,
  without `protocol`, with port `0`, or with an IP-literal resource is
  refused by name. An `http.egress` capability with `port` is refused. A
  `net.connect` manifest at `schema_version = "1.0.0"` is refused naming
  `1.1.0`. The valid `1.0.0` fixture's hash is byte-identical before and
  after this change.
- **FR-004.** The TLS tests mint a root and a certificate for the
  declared name in the test. They pass the root as FR-002's extra trust
  root, which the connector hands to `rustls-platform-verifier`'s
  extra-roots constructor. The verifier is the production one in every
  test, so AC-4's wrong-name refusal exercises the same check a deployed
  cell runs.

## 5. Acceptance criteria

- **AC-1.** A grant for `imap.example.com`, port `993`, protocol `imaps`
  admits `connect(actor, "imap.example.com", 993, "imaps")`. With the
  resolver answering a public address, the dialer is asked for exactly
  that address, and the caller gets a stream whose handshake verified
  `imap.example.com`.
- **AC-2.** The same grant refuses port `143`, protocol `imap`, and host
  `smtp.example.com`. Each is one ledgered decision with reason `no-grant`,
  and in each case the resolver and the dialer are never called.
- **AC-3.** With the resolver answering `127.0.0.1`, `169.254.169.254`,
  `::1`, `::ffff:127.0.0.1`, or a public address together with
  `10.0.0.5`, the connection is refused `address-refused`, naming the
  address and range, and the dialer is never called. With
  `allow_private = true`, `10.0.0.5` alone is admitted and `127.0.0.1` is
  still refused.
- **AC-4.** A listener presenting a certificate for another name is
  refused `tls-verification`, ledgered, and no stream is returned.
- **AC-5.** FR-001 and FR-003 hold. `http.egress`'s existing tests pass
  unchanged.
- **AC-6.** `cargo test -p rahi-kernel --locked`, `cargo deny check`, and
  `cargo clippy --workspace --all-targets --locked -- -D warnings` pass,
  and `cargo tree -p rahi-kernel` still shows `rahi-ledger`, `rahi-store`
  and `rahi-types` as its only workspace dependencies (015 AC-2).

## 6. Out of scope

- Plaintext TCP, STARTTLS, UDP, and QUIC. Each is its own decision: a
  plaintext socket defeats B-6's reason for existing, and STARTTLS's
  downgrade window needs its own treatment.
- Moving `http.egress` onto this connector. That would make the chassis
  own an HTTP client, which 015 chose not to. The two kinds share one
  policy model and differ in who performs the connection.
- Proxies (`HTTPS_PROXY`, SOCKS). A cell's egress through a proxy changes
  what "the address we connected to" means and is its own spec.
- Client certificates (mutual TLS) and certificate pinning beyond the
  platform trust store.
- What aicortex does on the socket (IMAP, MIME), which is aicortex 067's.

## 7. Resolved decisions

- **D-1 (2026-12-12, drafting session; a new spec, not an amendment of
  015).** 015 is complete. Its B-1 lists the closed kind vocabulary, and
  this spec adds to that list, so 015's text stops being the whole list
  once this lands. Editing a complete spec's text is not a drafting
  session's to do. A new spec with an `amending` edge on `capability.rs`
  records the change and leaves 015 as it was approved. The owner's
  approval of this draft is the ratification of that departure.
  Alternative rejected: a second egress resource family (`endpoints`) with
  its own list and matcher, which is the two policy models the consumer
  asked not to have.
- **D-2 (2026-12-12, drafting session; the chassis performs the
  connection).** For `http.egress` the caller performs the connection with
  a permit in hand. For a raw socket that leaves the gap of section 1: the
  caller resolves, so the address the kernel judged and the address the
  socket reached can differ. Only the party that dials can pin the address
  and refuse loopback, so the facade dials. It also completes TLS, because
  verification against the admitted name is the other half of "the socket
  reached the host the manifest names". Alternative rejected: a permit
  carrying a pinned address for the caller to dial, which a caller can
  ignore and a test cannot catch.
- **D-3 (2026-12-12, drafting session; wildcards).** `net.connect` admits
  `*.suffix` patterns because `http.egress` already defines them (015 B-1
  and `ResourceName::matches_host`), and two matchers for one resource
  list would be two policy models. The address policy (B-5) applies to
  whatever the wildcard resolves to, so a wildcard cannot reach loopback.
- **D-4 (2026-12-12, drafting session; refuse the whole answer).** A
  resolution that returns any refused address refuses the connection,
  rather than filtering the refused addresses and dialing the rest. A
  public name with a private answer among its records is either
  misconfigured or hostile, and in both cases the record should say so.
- **D-5 (2026-12-12, drafting session; the trust store).**
  `rustls-platform-verifier`, already in the lock file through `reqwest`,
  so the cell's HTTP client and its sockets trust the same roots.
  Alternative rejected: `webpki-roots`, a second, compiled-in root set
  that would drift from the one the container image's HTTP calls use.
- **D-6 (2026-12-14, owner ratification).** On the owner's instruction
  "Proceed with all supervisor recommendations", given after reviewing the
  morning decision table, this spec moves from `draft` to `approved`, and
  the `extends` edges held in a frontmatter comment while it was draft
  (so the ratification check froze no approved file) are restored in this
  same change, before any code is written (Constitution III). The
  approval itself is the owner's `statecraft-review-exception` approval on
  this change's run; this entry records the instruction, it does not
  substitute for that approval.

- **D-7 (2026-12-16, build session; where the seams enter).** B-3 names
  `Governed<Egress>::connect(actor, host, port, protocol)` and FR-002 a
  connector with three seams, and neither says how the two meet. `Egress`
  stays the unit marker `http.egress` already hands out, and `connect` goes
  through a system `Connector` built once per process.
  `Governed<Egress>::connect_with(&Connector, actor, host, port, protocol)`
  is the same path through a connector the caller built with
  `Connector::new(resolver, dialer, extra_roots)`, which is how the tests
  reach the seams. B-7's "a caller may shorten it" is
  `Connector::within(duration)`, which clamps anything longer than 10
  seconds to 10. Neither the address policy nor the verifier is reachable
  through either entry (FR-002). Alternative rejected: giving `Egress` a
  connector field, which would break every `Egress` value a consumer
  already constructs for `http.egress`.
- **D-8 (2026-12-16, build session; the refusal paths).** A refusal at the
  gate (B-3) takes the existing `Kernel::admit` path; for a `net.connect`
  request its payload also carries `port`, `protocol` and
  `reason = "no-grant"`, whichever gate code refused it (no covering grant,
  a port or protocol constraint, or an unknown service). A refusal after
  admission (B-4 to B-6) is a decision with reason text
  `connect:deny:<reason>: <detail>` whose payload adds `reason` and either
  `address` and `range` or `class`, and it names the capability that
  admitted the request. That capability comes from `admitting_capability`,
  which walks the service's grants in `GrantCheck`'s order and returns the
  first whose constraints hold, and its `allow_private` is the one B-5
  applies. An embedded address's range is named as
  `<outer> embedding <inner>`, for example
  `::ffff:0:0/96 embedding 127.0.0.0/8`, so the record says both why the
  form was read and what it carried.
- **D-9 (2026-12-16, build session; observing an admitted connection).**
  B-8 asks the decision observer to carry an admitted connection, which
  015 B-7's observer receives only for decisions on their way to the
  chain. The kernel builds an `Allow` decision naming the admitting
  capability, the host, port, protocol and pinned `address`, and hands it
  to the observers through a new `observe::notify`. It is neither queued
  nor counted on `kernel_decisions`, and its id,
  `kernel:<nonce>:<node>:admitted:<seq>`, comes from a counter of its own,
  so the ids of ledgered decisions keep their sequence. The governed span
  is spec 023's `store.op`, with `kind = net.connect` and `host`, `port`,
  `protocol` and `address` fields, the last recorded once the address is
  pinned. That needs an additive `extends` edge on 015's `observe.rs`.
- **D-10 (2026-12-16, build session; the TLS stack).** The verifier and the
  handshake use the `ring` provider, named explicitly: this tree compiles
  rustls with both `ring` and `aws-lc-rs`, so the process default is
  ambiguous, and `ring` is the backend the chassis already carries (022).
  TLS 1.3 and 1.2 are offered. A certificate refusal's class is a stable
  label derived from rustls' `CertificateError` (`not-valid-for-name`,
  `unknown-issuer`, `expired` and so on, `other` for the rest). A protocol
  label is a lowercase letter followed by `a-z`, `0-9` and `-`, at most 32
  bytes; B-2 says only "a lowercase label". The tests mint their
  certificates with `rcgen`, a dev-dependency already in the lock file
  through hiqlite, valid for a month around the test run, because the
  macOS platform verifier refuses a certificate that lives for decades.
  `Request` grows two public fields, `port` and `protocol`. A consumer
  that builds a `Request` with a struct literal stops compiling, and none
  in this workspace does: every site uses `Request::new` and the builders.
- **D-11 (2026-12-16, build session; two spec 015 tests and the
  fixtures).** B-9 moves `MANIFEST_SCHEMA_VERSION` to `1.1.0`, and FR-003
  keeps the `1.0.0` fixture byte-identical, so two of 015's manifest tests
  could no longer pass as written. One asserted that the
  no-`schema_version` refusal names `"1.0.0"`, the version the build
  speaks; it now asserts `MANIFEST_SCHEMA_VERSION`. The other asserted that
  the `1.0.0` fixture exercises every kind, which `net.connect` cannot be
  added to without moving that fixture's hash; it now reads the union of
  that fixture and a new `1.1.0` fixture, `testdata/manifests/connect.toml`,
  which the connection tests load too. 015's own rule for a new kind
  (its vocabulary paragraph: raise the minor, and show that every manifest
  valid before still parses and hashes byte for byte) is what both
  changes serve, and the pinned hash test in `tests/connect.rs` is that
  showing. Both edits sit on `extends` edges to 015's test file and
  fixture directory. Alternative rejected: adding `net.connect` to
  `valid.toml`, which FR-003 forbids.
- **D-12 (2026-12-23, test added; no behaviour change).** B-2's rule that a
  declared port or protocol is matched exactly and never admitted by
  silence gained a property test in `capability.rs`'s inline `mod tests`: a
  hand-rolled xorshift64 generator (the tree pins no proptest dependency)
  draws, for each of the five constraint dimensions, a sometimes-declared
  constraint and a sometimes-absent fact over small overlapping alphabets.
  An independent per-field oracle recomputes the expected verdict, `admits`
  must agree on every draw, and the silence case is asserted directly. It
  is an inline unit test because `admits` is `pub(crate)`. Nothing the spec
  requires changes.

- **D-13 (2026-12-25, test fix; the failed-dial case reserves its closed
  port).** `a_failed_dial_is_upstream_and_not_a_decision` built its "closed"
  address by binding an ephemeral port and dropping the listener, then expected
  the dial to be refused. Under load the freed port was reused by a parallel
  TLS listener before the dial, so the handshake completed and verification
  failed, producing a `tls-verification` denial instead of the expected
  `upstream` error (seen on the #297 live suite, 2026-12-25). The closed port
  now comes from the file's existing `loopback_port()` allocator, whose
  per-port lock is held until the process exits, so no parallel binary reuses
  it and the dial is refused. Nothing the spec requires changes.
- **D-14 (2026-12-30, maintenance; reads no B-n: a test-support defect).**
  The test port allocator in `crates/rahi-kernel/tests/connect.rs` probes a
  port with a bind and drops the listener. On macOS a socket is marked
  close-on-exec in a second step, so a child that another thread spawns
  between the two steps keeps a listening copy, and the port stays taken for
  that child's life although the probe is closed. The cell or store given
  the port then fails to bind it with `Address already in use`. The
  allocator now also connects to the port after the probe is dropped, and
  goes on to the next port if anything answers. Every copy of the allocator
  in the workspace has the same check. Only test ports are affected; no
  requirement changes.

## Verification

```verify:cli
cargo test -p rahi-kernel --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo deny check
```
