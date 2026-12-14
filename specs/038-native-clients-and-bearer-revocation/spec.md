---
id: "038-native-clients-and-bearer-revocation"
title: "Native clients and bearer revocation: the CSRF exemption wired, a public client for a CLI declared in the manifest, token lifetimes set, and a token that can be revoked"
status: approved
kind: feature
domain: identity
created: "2026-09-11"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "015-kernel-manifest-and-adjudication"
  - "020-edge-server"
  - "022-session-and-principal"
  - "025-api-tokens-and-resource-server"
  - "030-operational-verbs"
  - "031-single-container-packaging"
  - "034-hello-cell"
establishes:
  - "crates/rahi-idp/src/native.rs"
  - "crates/rahi-idp/src/revoke.rs"
  - "crates/rahi-idp/tests/native.rs"
extends:
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/middleware/csrf.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/router.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/lib.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/tests/middleware.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/bearer.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/bootstrap.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/manifest.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/src/lib.rs", nature: additive }
  - { spec: "015-kernel-manifest-and-adjudication", unit: "crates/rahi-kernel/tests/manifest.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "033-dev-substrate-and-harness", unit: "crates/rahi-harness/src/rauthy.rs", nature: additive }
  - { spec: "033-dev-substrate-and-harness", unit: "crates/rahi-harness/src/lib.rs", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/manifest.toml", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/src/notes.rs", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/tests/e2e.rs", nature: additive }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/README.md", nature: additive }
references:
  - { unit: { kind: file, path: "docs/design/01-consumer-contract.md" }, role: context }
  - { unit: { kind: file, path: "docs/design/02-operational-prerequisites.md" }, role: context }
summary: >
  A hosted control plane built as a cell and a command-line client that
  logs in to it need four things the chassis does not yet give. The CSRF
  layer exempts only /auth/*, so a POST with a bearer token is refused 403
  csrf (025 B-11 promised the exemption; D-6 left the wiring). No public
  client exists: the one client first boot creates is confidential, and a
  rauthy client defaults to EdDSA with no audience binding, so no CLI token
  passes the resource server without an admin's hand. Token lifetime is
  rauthy's default, 1800 seconds, not the fifteen minutes 025 B-5 states.
  And nothing writes the jti deny-list, so a bearer token cannot be
  revoked before it expires. This spec wires the exemption, declares
  native clients in the manifest and provisions them at boot bound to
  RS256 and the cell's audience, sets lifetimes explicitly, adds
  revocation by token and by subject, reports the bound in preflight, and
  gives hello-cell a scope-gated bearer route and a device-code login in
  its end-to-end test.
---

# 038: Native clients and bearer revocation

## 1. Purpose

Spec 025 made the cell a resource server: rauthy issues, the cell
validates, and the chassis never mints a credential. It left four gaps
that a device-code login by a CLI falls into, each verified on 2026-09-11
at `444bcf8`:

1. **CSRF.** `crates/rahi-edge/src/middleware/csrf.rs` exempts only
   `/auth/*`; `serve` passes no bearer predicate. An unsafe-method request
   carrying `Authorization: Bearer` is refused `403 csrf` unless it also
   carries an equal `csrf` cookie and `X-CSRF-Token` header. 025 B-11 says
   the layer "does not apply" to a bearer route; 025 D-6 records that the
   seam was never built.
2. **No public client.** First boot bootstraps one confidential client
   for the browser flow. rauthy's device endpoint demands the secret from
   a confidential client, which a CLI cannot keep. A new rauthy client
   signs with EdDSA (the resource server accepts RS256 only), and rauthy's
   device grant takes no `resource` parameter, so the cell's origin
   reaches `aud` only through the client's `default_aud`, set by an admin.
   A dynamically registered client needs the same admin call (025 D-12).
3. **Lifetimes.** rahi sets no access token lifetime; rauthy 0.36.2's
   default is 1800 seconds. 025 B-5 states fifteen minutes.
4. **Revocation.** `ResourceServer::deny` exists and has no caller;
   logout does not write it and no verb or route does. `preflight` does
   not report the bound 025 B-5 says it reports.

This spec closes the four without minting a credential (025 B-1) and
without introspecting on the request path (025 D-1).

## 2. Territory

`rahi-idp` gains `native.rs` (declared native clients, provisioned through
rauthy's admin API) and `revoke.rs` (revocation by `jti` and by subject,
and the routes that write it). Additive changes to the CSRF layer (020),
the resource server (025), the client bootstrap and the crate root (021),
the manifest's `[auth]` table (015), the serve composition and preflight
(030), the supervisor's custody step (031), and hello-cell (034).

## 3. Behavior

- **B-1 (the exemption, wired).** The CSRF layer takes an exemption
  predicate; `serve` passes one that is true for a request on a route
  declared bearer (025 D-6's `is_bearer_route`) that carries an
  `Authorization` header and no session cookie. Every other request is
  checked as today. A request with both credentials is still refused
  (025 B-10). Cookie-session CSRF protection is unchanged, and a bearer
  write never depends on the client presenting an equal `csrf` cookie and
  `X-CSRF-Token` header of its own choosing: no test, example, or document
  uses that pair as the way a bearer client writes (D-2).
- **B-2 (native clients in the manifest).** `[[auth.native_clients]]`
  declares `id`, `flows` (`device_code`, `authorization_code`, or both,
  and `refresh_token` beside either, D-1),
  `scopes`, and, for `authorization_code`, loopback `redirect_uris`
  (RFC 8252). The manifest validates them: ids unique, scopes a subset of
  the scopes the cell's bearer routes declare, redirect URIs loopback
  only. A native client is part of the declared ceiling and moves the
  manifest hash (spec 036 governs the change).
- **B-3 (provisioned at boot).** The supervisor's custody step, after the
  cell's own client, upserts each declared native client in rauthy as a
  public client: no secret, PKCE `S256`, RS256 access tokens,
  `default_aud` the cell's origin, the declared flows enabled, the
  declared scopes created if missing and allowed. It never deletes a
  client it did not declare.
- **B-4 (lifetimes set).** `[auth] access_token_lifetime_secs` (default
  600) is applied to the cell's own client and every native client, and
  is the deny-list's TTL. `[auth] native_refresh_lifetime_secs` (default
  86,400) is applied as rauthy's refresh token lifetime for every native
  client whose flows include `refresh_token`, in place of rauthy's
  72-hour device-grant default. hello-cell's manifest states both values.
  A client never derives expiry from the manifest: it reads the expiry
  the token response carries (`expires_in`) and renews on that (D-1). The
  browser session's assertion stays at 900 seconds (022).
- **B-5 (revocation).** Two deny-lists in the cache group, each with the
  lifetime as TTL: by `jti`, and by subject with an instant (a token for
  that `sub` issued before the instant is refused). A bearer request to
  `POST /session/token/revoke` deny-lists its own `jti`; an operator route
  `POST /operator/tokens/revoke` takes a `jti` or a `sub`; the browser
  logout deny-lists the subject when the manifest asks for it
  (`[auth] logout_revokes_bearer = true`). A revoked token is refused
  `401` with the challenge (025 B-6) within one cache read.
- **B-6 (the bound, reported).** `preflight` reads each declared client's
  lifetime back from rauthy and prints it with the deny-list TTL; a
  lifetime above the manifest's is a failure.
- **B-7 (the worked example).** hello-cell declares a bearer route
  `POST /api/v1/notes` behind scope `notes:write`, and a native client
  `hello-cli` with the device flow. Its end-to-end test, on the rauthy
  path, runs the device grant against rauthy through the cell's origin,
  approves it as the test user, polls the token, posts a note with the
  bearer token and no CSRF pair, renews with the `refresh_token` grant at
  the issuer's token endpoint and posts again with the new access token,
  revokes the token, and is refused.

## 4. Functional requirements

- **FR-001.** An edge test: a bearer request to a bearer route passes the
  CSRF layer with no pair; the same request with a session cookie is
  refused 400; a cookie request without a pair is refused 403.
- **FR-002.** A manifest test refuses a native client whose scope no route
  declares, and one whose redirect URI is not loopback.
- **FR-003.** `tests/native.rs` provisions a declared client against a
  stub admin API and asserts the upsert body (public, S256, RS256,
  `default_aud`, flows, scopes, lifetime).
- **FR-004.** A resource-server test refuses a deny-listed `jti` and a
  token for a deny-listed subject issued before the instant, and admits
  one issued after.
- **FR-005.** hello-cell's end-to-end test does B-7 against the pinned
  rauthy release.
- **FR-006 (audience, expiry, revocation, renewal).** Added 2026-09-12
  (D-1). Resource-server tests refuse a token whose `aud` is not the
  cell's origin and a token past `exp` plus the leeway, and admit a token
  obtained by refresh; FR-004 covers revocation. On the rauthy path, B-7
  asserts that the access token's lifetime as issued equals the manifest's
  600 seconds and that the client's renewal was driven by `expires_in`.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-edge --locked`, `cargo test -p rahi-idp
  --locked`, `cargo test -p rahi-kernel --locked`, and `cargo test -p
  hello-cell --locked` pass.
- **AC-2.** Spec 025 AC-1 still holds, and the workspace grep of 025 B-1
  still finds no minted key.
- **AC-3.** `docs/design/01-consumer-contract.md` section 8 and the CLI
  requests of section 9 are updated to the built behavior.

## 6. Out of scope

- Minting tokens or API keys in the chassis (025 B-1 stands).
- Token exchange (RFC 8693) and delegation chains (025 §6).
- Introspection on the request path (025 D-1).
- How a runner authenticates to a control plane: a consumer contract.
  Service-principal runner enrollment in particular is deferred (D-3).
- The CLI's own implementation of the device grant.
- Issuing, storing, or refreshing a token for a bearer client in the
  chassis: a native client renews at the issuer (D-1).

## 7. Resolved decisions

The owner decided the lifetimes, bearer writes, device refresh, and runners
on 2026-09-12 (decision RH-04 of the revision-3 register, which names P-1 to
P-3), and decided the three questions those left open on 2026-09-17 (D-4 to
D-6), attaching two build obligations (D-7, D-8). The spec was flipped to
`approved` on 2026-09-17; `implementation` stays `pending` until a session
builds it.

- **D-1 (2026-09-12, owner decision RH-04; lifetimes and device refresh).**
  The manifest configures a 600-second access token lifetime and an
  86,400-second refresh token lifetime (B-4), and clients still read the
  actual expiry from the token response rather than assuming either value.
  Device refresh is implemented for real: a native client's flows may
  include `refresh_token` (B-2), rauthy's refresh lifetime comes from the
  manifest, and B-7 renews through the issuer. This takes P-2. P-1's
  division of labor is recorded as part of it because it is the only
  renewal that keeps 025 B-1, not because the decision names it
  separately: the chassis issues, stores, and refreshes nothing for a
  bearer client, and 022's browser renewal is not offered to one. Tests cover audience, expiry, revocation, and renewal (FR-004,
  FR-006). Noticed for the build session and not decided here: a subject
  revocation (B-5) refuses tokens issued before its instant, and a refresh
  after the instant yields a token issued after it, so ending a refresh
  chain also needs the refresh token ended at rauthy; the build names the
  rauthy call it uses, or records that subject revocation stops at access
  tokens, and tests whichever it built.
- **D-2 (2026-09-12, owner decision RH-04; bearer writes and CSRF).** Real
  authenticated bearer writes are implemented through B-1's exemption.
  Cookie-session CSRF protection is kept. The equal cookie and header
  workaround that the evidence below shows passing the layer today is not
  authorized as a way for a bearer client to write, and nothing in this
  spec's build relies on it.
- **D-3 (2026-09-12, owner decision RH-04; runners).** Service-principal
  runner enrollment is deferred, following Statecraft's decision G-09 that
  first-pilot runners use an enrolled person's device-grant session renewed
  by refresh token. P-3 is not adopted; its text stays as the record of the
  alternative for when unattended runners are reopened.

The owner decided the three remaining questions on 2026-09-17 and flipped
this spec to `approved`. Each entry names the question as it stood.

- **D-4 (2026-09-17, owner decision; native clients are manifest
  content).** B-2 stands: `[[auth.native_clients]]` is declared in the
  manifest, not in deployment configuration, because a native client is
  part of what the cell permits and belongs inside the ceiling the manifest
  declares and the kernel enforces. It therefore moves the manifest hash,
  and spec 036 governs that change. Alternative rejected: deployment
  configuration, which would let an operator add a client without moving
  the hash, so the chain would not record the ceiling it was actually
  serving.
- **D-5 (2026-09-17, owner decision; dynamic registration stays
  token-gated).** `RAHI_IDP_REGISTRATION` keeps the `token` default that
  025 D-3 chose. Declared native clients do not turn it `off`. Alternative
  rejected: defaulting to `off` once native clients exist, which reads as
  tightening but removes a gated path 025 deliberately kept, and would
  amend a `complete` spec's decision to buy nothing the token gate does not
  already buy.
- **D-6 (2026-09-17, owner decision; revocation is a route, not a verb).**
  The surfaces stay the routes B-5 proposes, `POST /session/token/revoke`
  for a bearer client revoking its own token and `POST
  /operator/tokens/revoke` for an operator revoking by `jti` or `sub`. No
  operational verb is added, so spec 030 AC-2's exact verb list stays true
  and is not amended. Alternative rejected: a verb, which would amend a
  `complete` spec's acceptance criterion for a surface that is reachable
  only while the cell is serving anyway.

Two obligations the owner attached to this approval on 2026-09-17. They
bind the build; they are recorded here rather than left to the keyboard
because D-1 noticed both and decided neither.

- **D-7 (2026-09-17, owner decision; the deny-list outlives the token it
  denies).** A deny-list entry must cover the token's **entire accepted
  validity**, not its nominal lifetime. The resource server accepts `exp`
  and `nbf` with 60 seconds of leeway (025), so a TTL equal to
  `access_token_lifetime_secs` lapses while a token at the edge of the
  leeway window still validates, and the token comes back to life. B-4's
  "the lifetime is the deny-list's TTL" is therefore a floor, not the
  value: the TTL is the accepted validity including the leeway on both
  ends, and the build states the arithmetic it used and tests a token
  revoked at the edge of that window. B-6's preflight bound is checked
  against the same figure.
- **D-8 (2026-09-17, owner decision; revoking access is not ending the
  grant).** Subject revocation under B-5 refuses access tokens issued
  before its instant. It does **not**, by itself, end a refresh grant: a
  refresh presented after the instant yields a token issued after it,
  which the deny-list then accepts. The build must either name and call the
  rauthy mechanism that ends the refresh grant or session, and test that a
  refresh after revocation is refused, or state explicitly in the spec and
  in the consumer contract that revocation bounds access tokens only and
  that full sign-out is not offered. It may not leave the question implied
  by a test that never presents a refresh token after revoking. Whichever
  is built is what the documentation claims.

The build session of 2026-09-20 recorded the decisions below for choices
this spec was silent on. None of them changes what the spec requires.

- **D-9 (2026-09-20, build; the new `[auth]` fields are absent, not
  defaulted, in the model).** `access_token_lifetime_secs`,
  `native_refresh_lifetime_secs`, `logout_revokes_bearer` and
  `native_clients` are optional in the type and skipped when absent, so a
  manifest that says nothing about any of them serializes exactly as it did
  before this spec, and its hash does not move.
  `Manifest::hash` digests the parsed model (015 B-2) and that hash is the
  chain's genesis parent (013 B-2), so a field defaulted into every
  document's model would silently re-root every existing chain whose
  manifest never changed. A regression test pins `valid.toml` to the hash it
  had at `0caff51`. The consequence is that saying `access_token_lifetime_secs
  = 600` out loud is a different document from saying nothing, which is
  correct: the second is governed by this build's default and the first is
  governed by the operator.
  The same decision places B-2's scope-subset rule outside
  `Manifest::validate`: whether a client's scopes are ones a bearer route
  requires is a fact about the composed cell, not about the document, and the
  kernel neither knows nor may know the mounted routes.
  `Manifest::validate_native_scopes(&declared)` takes that set and is called
  at boot, where both halves are in hand. Alternative rejected: a manifest
  field listing the cell's scopes, which would be a second declaration of
  something the scope gates already state and could drift from them.
- **D-10 (2026-09-20, build; loopback means the literal address).** B-2's
  loopback rule accepts `http://127.0.0.1` and `http://[::1]`, with any port
  or none, and refuses `http://localhost`. RFC 8252 §8.3 says `localhost`
  resolves through whatever the host's name service answers, and a name that
  can be pointed elsewhere is not the property the loopback rule buys.
  Alternative rejected: accepting `localhost` for the convenience of a
  hand-written client, which would make the check advisory.
- **D-11 (2026-09-20, build; the refresh lifetime is rauthy's configuration,
  not a client field).** B-4 says the manifest's
  `native_refresh_lifetime_secs` is applied "as rauthy's refresh token
  lifetime for every native client whose flows include `refresh_token`". In
  rauthy 0.36.2 that lifetime is not a client field: it is
  `DEVICE_GRANT_REFRESH_TOKEN_LIFETIME`, a number of **hours** in rauthy's
  own configuration (`src/data/src/rauthy_config.rs`, default 72), read by
  `token_set.rs` when a device grant mints a refresh token. The build
  therefore applies it where rauthy reads it, in the environment spec 031
  renders, and the manifest value is refused unless it is a positive whole
  number of hours rather than silently rounded. Two consequences are stated
  rather than hidden: the value is cell-wide rather than per client, and it
  reaches rauthy at the restart that re-renders the environment. Alternative
  rejected: sending it in the client upsert, which rauthy's
  `UpdateClientRequest` has no field for and would discard.

- **D-12 (2026-09-20, build; a native client's settings replace rather than
  widen).** `bootstrap_client` (021 B-5) refuses to overwrite the cell's own
  client, because an operator who widened it did so on purpose. Provisioning
  a native client does the opposite: it writes the declared flows, scopes,
  audience, algorithms and lifetime over whatever rauthy holds, keeping only
  the fields this spec does not fix. A native client is manifest content
  (D-4), the manifest is the ceiling, and a grant the document no longer
  declares has to come off the client or the ceiling was a description rather
  than a bound. It still never deletes a client it did not declare.
  Alternative rejected: the union `bootstrap_client` takes, which would leave
  a removed flow enabled forever and make the manifest advisory.

- **D-13 (2026-09-20, build; rauthy's refresh-token `nbf` is kept, and the
  renewal window is what a client waits for).** rauthy issues a refresh
  token with `nbf = now + access_token_lifetime - 60`
  (`src/service/src/token_set.rs`), and presenting it earlier invalidates
  that token *and every session and token linked to the user*, which is a
  deliberate control against a leaked refresh token: rauthy's own
  documentation says to disable it only with a good reason
  (`DISABLE_REFRESH_TOKEN_NBF`, default false). The chassis keeps it. The
  consequence is stated rather than worked around: a native client renews in
  the last 60 seconds of its access token's life, which is what "renews on
  `expires_in`" (D-1) means in practice, and at the manifest's 600 second
  lifetime that window opens 540 seconds after the login. B-7's renewal leg
  therefore shortens `hello-cli`'s lifetime at the IdP to 70 seconds, logs
  in again, and waits for the window the way a real client does, rather than
  asking the chassis to turn the `nbf` off so a test could renew
  immediately. Alternative rejected: setting `DISABLE_REFRESH_TOKEN_NBF`,
  which would weaken a security control of the IdP to make an assertion
  convenient, and would hide from every consumer that an early refresh ends
  their session.
- **D-14 (2026-11-26, owner approval of 051; B-1's exemption clause is
  replaced).** B-1's clause "that carries an `Authorization` header and no
  session cookie" is replaced by spec 051 B-1, "that carries no session
  cookie", so an anonymous unsafe request on a declared bearer route reaches
  the bearer layer and is answered with 025 B-6's challenge rather than
  `403 csrf`. The contradiction was between this B-1 and 025 B-6, and 051
  resolves it in 025 B-6's favor (051 D-2). Everything else in B-1 holds.

### Evidence and proposals (2026-09-12)

Recorded by the operational-prerequisites session and kept as written. P-1
and P-2 were adopted on 2026-09-12 (D-1); P-3 was deferred (D-3).

- **D-15 (2026-12-14, maintenance on the owner's instruction; a native
  client's scope follows the pinned rauthy's rule).** B-2 names no scope
  grammar; the manifest's check (`is_scope`) said it was rauthy's rule and
  carried an older one, `^[a-z0-9-_/,:*]{2,64}$`. The pinned rauthy
  `v0.38.2` checks every scope against `RE_ROLES_SCOPES`,
  `^[a-zA-Z0-9-_/,:*.]{2,64}$` (`src/common/src/regex.rs` line 49), so a
  dotted scope such as aicortex's `memory.read`, which rauthy creates and
  grants, was refused at `Manifest::parse` and B-3 never reached rauthy.
  The check now matches the pinned rule, still without the comma, and a
  test holds it to rauthy's accepted and refused forms. Nothing B-2 or B-3
  requires changes. The owner instructed it on 2026-12-14 so that aicortex
  can adopt 052 D-17 in the same release.
- **Evidence (B-1).** At `c13cc70`, a `POST` carrying `Authorization:
  Bearer` and no CSRF pair is answered `403` `csrf` before any
  authentication runs; with an equal `csrf` cookie and `X-CSRF-Token` header
  of the client's own choosing it passes the layer and reaches
  authentication. `docs/design/02-operational-prerequisites.md` section 5.
- **Evidence (B-4, B-5).** The resource server checks `exp` and `nbf` with 60
  seconds of leeway and enforces no maximum lifetime; its revocation lag,
  `DEFAULT_REVOCATION_LAG`, is 900 seconds; rauthy 0.36.2's default access
  token lifetime is 1800 seconds. A deny-list entry written today would
  lapse while its token still validates. B-4's "lifetime is the TTL" is the
  rule that closes it; the build must also refuse (in preflight, B-6) a
  client whose lifetime exceeds the lag.
- **P-1 (renewal is the client's, and stays outside the request path).**
  Add to §6 and to the consumer note: the chassis issues, stores, and
  refreshes nothing for a bearer client. A native client renews with
  rauthy's `refresh_token` grant at the issuer's token endpoint and presents
  each new access token, which the resource server validates like any other.
  The browser session's renewal (022 B-5) is a different mechanism and is
  not offered to bearer clients.
- **P-2 (refresh tokens for native clients).** Allow `refresh_token` in a
  declared native client's flows, with rauthy's refresh lifetime set from
  the manifest (proposed `[auth] native_refresh_lifetime_secs`, default
  86,400) rather than rauthy's 72-hour device-grant default, and revocation
  by subject (B-5) ending every token the refresh chain produced before the
  instant.
- **P-3 (runners).** Recommend to Statecraft that a runner authenticate as a
  client-credentials service principal (025 D-4, `sub == azp`), one rauthy
  client per enrolled runner created by the control plane through rauthy's
  admin API, renewing by requesting a new token before `exp` (no refresh
  token), revoked by disabling the client and deny-listing its `sub`. Job
  continuity across tokens is the control plane's lease fence, not token
  lifetime. This keeps 025 B-1 (the chassis mints nothing) and needs no
  chassis change beyond B-3's lifetime and audience settings applied to
  those clients by whoever creates them.

## Verification

```verify:cli
cargo test -p rahi-edge --locked
cargo test -p rahi-idp --locked
cargo test -p rahi-kernel --locked
cargo test -p hello-cell --locked
```
