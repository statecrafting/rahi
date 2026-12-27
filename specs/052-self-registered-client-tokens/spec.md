---
id: "052-self-registered-client-tokens"
title: "Self-registered client tokens: a client that registers itself through dynamic registration and asks for this cell with an RFC 8707 resource indicator receives a token the resource server admits, with no administrator call"
status: approved
kind: feature
domain: identity
created: "2026-11-24"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 3
depends_on:
  - "025-api-tokens-and-resource-server"
  - "031-single-container-packaging"
  - "038-native-clients-and-bearer-revocation"
  - "043-patched-dependency-adoption"
  - "051-anonymous-bearer-challenge"
summary: >
  Spec 025 B-7 offers rauthy's dynamic client registration, and B-3 and D-2
  make the cell origin in `aud` mandatory. On the pinned rauthy those two
  cannot both hold for a client that registers itself: rauthy refuses any
  RFC 8707 `resource` from a dynamic client, and its only other route to an
  audience is `default_aud`, which only an administrator can set (025 D-12,
  037 D-7). Three more defaults stand between a self-registered client and
  admission: rauthy signs its access tokens EdDSA where the chassis accepts
  RS256 only, grants it only `openid profile email groups`, and gives it a
  thirty-minute lifetime above the cell's ceiling; and the packaged cell
  passes none of rauthy's dynamic client settings at all. This spec makes
  the packaged cell configure rauthy so a standards-only client (RFC 7591
  registration, RFC 8707 resource, PKCE) gets an admissible token, without
  relaxing the audience check.
establishes:
  - "crates/rahi-idp/tests/self_registered.rs"
  - "crates/rahi-ops/tests/preflight_registration.rs"
extends:
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/registration.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/bearer.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/resource.rs", nature: amending }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/supervise.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/first_boot.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/lib.rs", nature: amending }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-ops/src/preflight.rs", nature: additive }
  - { spec: "049-cell-preflight-checks", unit: "crates/rahi-cli/tests/preflight_app.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/tests/oidc/", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/tests/session.rs", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/tests/principal.rs", nature: additive }
  - { spec: "038-native-clients-and-bearer-revocation", unit: "crates/rahi-idp/tests/native.rs", nature: additive }
  - { spec: "043-patched-dependency-adoption", unit: "crates/rahi-idp/tests/revocation_durable.rs", nature: additive }
  - { spec: "037-identity-recovery-and-live-proof", unit: ".github/workflows/live.yml", nature: amending }
references:
  - { unit: { kind: file, path: "docker/Dockerfile" }, role: context }
---

# 052: Self-registered client tokens

## 1. Purpose

The MCP authorization flow, and any OAuth client that has never seen a
deployment, goes: `401` challenge (025 B-6, reachable on an unsafe request
once 051 lands), protected resource metadata (025 B-2), dynamic client
registration (RFC 7591, 025 B-7), authorization code with PKCE carrying an
RFC 8707 `resource` indicator naming the resource, and a token for that
resource. The user pastes a URL and nothing else.

Against this chassis that flow ends with a token the resource server
refuses. aicortex recorded it in its spec 020 D-14 and its spec 021 Status
(rahi 0.7.1, `rauthy-patched` 0.36.2-patched.3): its live tests reach a
token only because a fixture administrator sets the dynamic client's
`default_aud`, which is how rahi's own 025 AC-2 test works too (025 D-12,
037 D-7's correction). That is the administered path, and 037 D-7 says in
as many words that it "claims no universal RFC 8707 or MCP
interoperability". A client that registers itself has no administrator.

Four things stand in the way, each measured against rauthy's source at the
pinned tag (`v0.36.2-patched.3` of `bartekus/rauthy`) and against rahi at
`b1fa33f`:

1. **Audience.** `Client::validate_resource_request`
   (`src/data/src/entity/clients.rs` line 967) refuses every `resource` from
   a client whose id starts `dyn$` with `invalid_target`, "dynamic clients
   must not request a `resource`" (line 981). `default_aud` is set only
   through the admin API. So a self-registered client's token carries only
   its own client id in `aud`, and `ResourceServer::validate`
   (`crates/rahi-idp/src/bearer.rs` line 396) refuses it, as 025 B-3 and D-2
   require.
2. **Signature algorithm.** A dynamic client's access token algorithm is
   taken from the registration request's `token_endpoint_auth_signing_alg`
   (clients.rs line 1823) and defaults to `EdDSA`. The chassis accepts
   `RS256` only (bearer.rs line 361). A standards-only client does not send
   that field, so its token is refused on the algorithm before the audience
   is read.
3. **Scopes.** A dynamic client is granted `dynamic_clients.allowed_scopes`
   (clients.rs line 1854), default `openid profile email groups`. The scopes
   a cell's routes require (025 B-9) are not among them, so the token, even
   once admitted, passes no scope gate.
4. **Lifetime.** A dynamic client's access token lifetime is
   `dynamic_clients.default_token_lifetime` (clients.rs line 1879), default
   thirty minutes. The resource server refuses a token whose `exp - iat`
   exceeds the cell's ceiling (bearer.rs line 464, 043 B-6), which a cell
   may set lower (aicortex sets 600 seconds).

And underneath all four: `Registration::rauthy_env`
(`crates/rahi-idp/src/registration.rs` line 126), which 025 B-7 says the
packaging passes to rauthy, has no caller outside its own unit tests, and
`crates/rahi-ops/src/rauthy_env.rs` writes no `ENABLE_DYN_CLIENT_REG` or
`DYN_CLIENT_*` key. A packaged cell advertises `registration_endpoint`
(025 B-2, B-7) while its rauthy runs with dynamic registration at rauthy's
default, which is off. aicortex's fixture enables it itself, which is why
this was not seen there.

Upstream rauthy closed the audience half: `v0.37.0` adds
`dynamic_clients.allowed_resources` (`DYN_CLIENT_ALLOWED_RESOURCES`,
upstream commit `0eb1b589`, "let operators allow-list RFC 8707 resources
for dynamic/ephemeral clients", sebadob/rauthy#1686), an operator allow-list
resolved from the live configuration on every request, written for exactly
this: "an MCP client, which must send one, would otherwise get
`invalid_target`". The access token's `aud` is then the client id plus the
granted `resource` (`src/service/src/token_set.rs`, `build_access_token`).
No rauthy release has a dynamic-client default for the access token
algorithm.

## 2. Territory

- `crates/rahi-ops/src/rauthy_env.rs` (031's): the rauthy environment gains
  the dynamic client settings of B-1 to B-4, derived from the cell's
  configuration and manifest.
- `crates/rahi-idp/src/registration.rs` (025's): `Registration::rauthy_env`
  grows into the full set of B-1 to B-4 and is what `rauthy_env.rs` calls,
  so the setting 025 B-7 names reaches rauthy.
- `crates/rahi-idp/src/bearer.rs` and `resource.rs` (025's): the audience
  comparison gains D-4's empty-path equivalence when FR-005 measures a
  trailing `/`, and the validator gains `EdDSA` only under D-3's fallback
  (a); otherwise untouched.
- `docker/Dockerfile` (031's, pinned under 043): the rauthy image moves to
  a build carrying `dynamic_clients.allowed_resources`. That move is its own
  adoption under 043's rules and its own pull request; this spec names it as
  a prerequisite and does not perform it.
- `crates/rahi-idp/tests/self_registered.rs` (new): the live proof.

The approving change (D-5) turned the units the build may touch into
`extends` edges; `docker/Dockerfile` stays a `references` edge, because the
image move is 043's adoption and not this spec's change.

## 3. Behavior

- **B-1 (registration reaches rauthy).** The packaged cell MUST pass
  `Config.idp.registration` (025 B-7, `RAHI_IDP_REGISTRATION`) to rauthy:
  `off` disables dynamic registration, `token` enables it with the
  registration token from the key set, `open` enables it without one. The
  protected resource metadata MUST NOT advertise a registration endpoint
  rauthy is not serving.
- **B-2 (audience by resource indicator).** When registration is not
  `off`, the packaged cell MUST set rauthy's
  `dynamic_clients.allowed_resources` to this cell's resource value (025
  B-2's `resource`, the public origin) and nothing else. A dynamic client
  that requests that `resource` on authorization and on the code exchange
  then receives a token whose `aud` contains it, and 025 B-3's audience
  check admits it unchanged. A dynamic client that requests another
  resource is refused `invalid_target` by rauthy; one that requests none
  receives a token without the audience and is refused by B-3, as today.
  The audience check MUST NOT be relaxed to accept the client id, a
  wildcard, or a prefix (025 D-2).
- **B-3 (an algorithm the chassis verifies).** A token issued to a
  dynamic client that sent only RFC 7591 metadata MUST be signed with an
  algorithm the resource server verifies. The mechanism is D-3's open
  decision; whichever is chosen, the resource server MUST keep refusing
  `none`, any symmetric algorithm, and any token whose header `alg`
  disagrees with the published key's.
- **B-4 (scopes and lifetime from the manifest).** When registration is not
  `off`, the packaged cell MUST set `dynamic_clients.allowed_scopes` to
  `openid` plus the scopes the manifest declares for bearer routes (the set
  025 B-2 advertises as `scopes_supported`), and
  `dynamic_clients.default_token_lifetime` to no more than the cell's
  access token lifetime ceiling (043 B-6). Each scope MUST exist in rauthy's
  catalog before a client can be granted it, created the way 038's native
  client provisioning creates scopes.
- **B-5 (no administrator in the loop).** The flow of section 1 MUST
  complete with no admin API call, no `default_aud`, and no client-specific
  configuration, against the packaged cell's own rauthy.

## 4. Functional requirements

- **FR-001.** A unit test asserts the rauthy environment for each of `off`,
  `token`, and `open`: the enable flag, the registration token's presence
  only under `token`, and, when not `off`, `DYN_CLIENT_ALLOWED_RESOURCES`
  equal to the resource value, `DYN_CLIENT_ALLOWED_SCOPES` equal to B-4's
  set, and `DYN_CLIENT_DEFAULT_TOKEN_LIFETIME` within the ceiling.
- **FR-002.** `preflight` reports a configuration that advertises
  registration while the rauthy environment does not enable it, or that
  enables it on a rauthy build without `dynamic_clients.allowed_resources`
  (read from the pinned version), as a failure.
- **FR-003.** `crates/rahi-idp/tests/self_registered.rs`, opted in by
  `RAHI_TEST_RAUTHY` (the pinned rauthy binary, 033's harness variable),
  which it starts configured as the packaging derives (D-10, D-12),
  registers a public client
  through `POST /auth/v1/clients_dyn` with RFC 7591 metadata only (redirect
  URI, grant types, `token_endpoint_auth_method: none`), completes
  authorization code with S256 PKCE and `resource` set to the protected
  resource metadata's `resource`, and presents the token: a scope-gated
  route admits it `200`, a route requiring an undeclared scope refuses it
  `403 insufficient_scope`. The test makes no admin API call.
- **FR-004.** The same test requests a `resource` that is not this cell
  and asserts rauthy refuses it `invalid_target`, and omits `resource` and
  asserts the resulting token is refused `401 invalid_token` on audience.
- **FR-005.** The resource value a client sends MUST be measured, not
  assumed: a client that derives it with a URL parser may send the origin
  with a trailing `/`, which rauthy matches verbatim (D-4). FR-003 runs
  with the value as published and as a URL parser serializes it, and the
  Status note records what the reference MCP client sends.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-idp --locked --test self_registered`
  passes, with the live half run against the pinned rauthy in `live.yml`
  (037 B-5) and recorded in the Status note.
- **AC-2.** `cargo test -p rahi-ops --locked` passes, including FR-001, and
  `rahi preflight` fails on each misconfiguration FR-002 names.
- **AC-3 (consumer check, never `verify:cli`).** With 051 also released, a
  real MCP client given only the cell's URL completes the bootstrap,
  registration, authorization, and an authenticated tool call. aicortex
  021 AC-2 is the expected first run; the client and version are recorded.

## 6. Out of scope

The rauthy image change itself, which is its own adoption under 043 (a
rauthy-patched build on upstream `v0.37.x`, or a backport of `0eb1b589`
onto the 0.36.2-patched line). Client ID Metadata Documents (rauthy's
ephemeral clients), which rauthy 0.37 also allow-lists but no consumer
needs yet. Consent screens and per-tool authorization (025 section 6).
Token exchange. The CSRF exemption for the anonymous first request, which
is 051.

## 7. Resolved decisions

- **D-1 (2026-11-24; the audience mechanism).** A resource indicator
  allow-listed by the operator (B-2), rather than either alternative the
  consumer named. Rejected: accepting the client id as an audience, which
  would admit any token rauthy issues to any client of this cell's rauthy,
  for any resource, and undo 025 D-2 and RFC 8707's replay protection.
  Rejected: a configured default audience for every dynamic client, which
  rauthy has no setting for, and which would stamp this cell on tokens a
  client never asked for it; the resource indicator is the client stating
  which resource it wants, which is what the MCP authorization flow already
  sends.
- **D-2 (2026-11-24; a draft claims no unit).** As 050 D-2: section 2's
  existing units are `references` edges while this spec is `draft`.
- **D-3 (2026-11-24, decided 2026-11-26 by the owner; the signature
  algorithm).** B-3 needs one of three: (a) the resource server also
  verifies `EdDSA` (Ed25519) under a key rauthy publishes, which widens a
  critical validator and amends 025 B-3's "RS256 signature"; (b) a rauthy
  setting giving dynamic clients a default access token algorithm, which no
  upstream release has; (c) rauthy signing every token `RS256` by
  configuration, if a global default exists in the adopted build (not found
  in `v0.37.0`). **Decision: (b), offered upstream first.** The build
  proposes the setting to sebadob/rauthy and adopts it only from an
  upstream release, carried in the same rauthy adoption as
  `allowed_resources`; the chassis validator stays untouched. The owner
  does not want a standing local rauthy patch: if upstream declines or does
  not take the setting, the build does not carry it on `bartekus/rauthy`
  and falls back to (c) if the adopted build offers a global default, else
  to (a). Under (a) the validator MUST bind the accepted algorithm to the
  published key's type (`OKP`/`Ed25519` for `EdDSA`, `RSA` for `RS256`),
  keep B-3's refusals, and record the amendment of 025 B-3 on 025 in the
  same change. Whichever lands is recorded in the Status note with the
  upstream issue or pull request.
- **D-4 (2026-11-24, decided 2026-11-26 by the owner; the resource
  string).** rauthy compares `resource` verbatim against the allow-list,
  and the chassis compares `aud` verbatim against the origin (bearer.rs
  line 396, `resource.rs` line 122). If a reference client sends
  `https://cell.example.com/` for a published `https://cell.example.com`,
  B-2 fails on the string. FR-005 measures it. **Decision: normalize the
  empty path, pre-authorized.** If FR-005 measures a trailing `/`, both
  forms go on rauthy's allow-list and the audience check treats an origin
  and the origin plus `/` as one resource (RFC 3986 section 6.2.3,
  scheme-based normalization of an empty path), and nothing wider: no other
  path, no case folding beyond the scheme and host RFC 3986 already makes
  case-insensitive, no prefix match. Allow-listing alone is not enough,
  because the issued `aud` would still fail the verbatim comparison. The
  change records the amendment of 025 B-3 on 025. If FR-005 measures no
  trailing `/`, nothing changes.
- **D-5 (2026-11-26; owner approval).** The owner approved this spec on
  2026-11-26 with D-3 and D-4 decided as above. The approving change turns
  the units the build may touch into `extends` edges (`bearer.rs` and
  `resource.rs` `amending`, since D-3's fallback and D-4 change 025 B-3;
  the rest `additive`).
- **D-6 (2026-12-12, build session; where B-1's registration token comes
  from).** B-1 says `token` enables registration "with the registration
  token from the key set", and the key set holds none: spec 031's
  `keys::generate` mints no such file, first boot is the only place a key is
  minted, a key set mounted as a read-only Secret (032 B-2) can never gain
  one, and every volume that exists today predates this spec. The token is
  therefore derived from the key set instead of stored in it:
  HMAC-SHA-256 over the label `rahi dynamic client registration token v1`,
  keyed with the rauthy API key's secret from `keys/rauthy.json`, as
  unpadded URL-safe base64 (`RauthySecrets::registration_token`). Every
  replica, a restored volume, and an old key set derive the same value with
  nothing written, and the token does not reveal the secret under it.
  Rejected: a new key file minted at first boot, which leaves `token`, the
  default, unusable on every existing volume and on every read-only key
  mount. Rejected: minting the file when it is absent at a later start,
  which makes a second place keys are minted and still fails read-only.
  What this leaves open: no verb prints the derived token, so an operator
  who wants to hand it to a client has no supported way to read it yet.
  That surface is a new verb or a line of an existing one, which this spec
  does not name; it is recorded in the Status note for the owner.
- **D-7 (2026-12-12, build session; which scopes B-4 means).** B-4 names
  "the scopes the manifest declares for bearer routes (the set 025 B-2
  advertises as `scopes_supported`)" as one set, and they are two. The
  manifest declares scopes in exactly one place, `auth.native_clients[]
  .scopes` (038 B-2, each held to a scope a bearer route requires). The set
  025 B-2 advertises is published by the scope gates as the routes are
  built, inside `serve`, after the supervisor has already started rauthy,
  and `dynamic_clients.allowed_scopes` is read once at rauthy's start and
  copied onto each client as it registers. The build takes the manifest's
  set: `openid` plus the union of the declared native clients' scopes. It is
  known before rauthy starts, it is the ceiling the manifest declares, and
  it is the narrower of the two, so a client nobody has seen is never
  granted a scope no declaration names. B-4's catalog requirement then
  holds with no new code: those are the scopes 038's native client
  provisioning already creates in rauthy's catalog at every start. Rejected:
  the published union, which would need the routes built before rauthy is
  spawned (a reordering of `supervise` and `serve` outside this territory)
  or a restart of rauthy after `serve` composes. Consequence, recorded for
  the owner: a cell whose bearer routes require scopes that no native
  client declares (aicortex today) grants a self-registered client `openid`
  alone until its manifest declares them; a manifest field for that, apart
  from a native client, would be a spec of its own. `default_scopes` is
  pinned to `openid`, rauthy's own default, so nothing the manifest names is
  granted unasked.
- **D-8 (2026-12-12, build session; where the settings are applied).**
  Section 2 puts the settings in "the rauthy environment" without saying
  which of its two forms. The template (`rauthy.env.template`) is rendered
  once per volume and never again (031 B-2), so a key added to it reaches no
  existing deployment and cannot follow a manifest or a
  `RAHI_IDP_REGISTRATION` that changes with a deploy. The settings are
  therefore derived at every start by `rauthy_env::dynamic_clients` (which
  calls `Registration::rauthy_env`, as section 2 says) and applied to the
  rauthy child by `supervise::apply_dynamic_clients`, the way 038 D-11
  applies the device grant's refresh lifetime. The supervisor clears every
  variable of the family from the child before setting the derived ones, so
  a line added to the rendered file cannot enable the endpoint, drop its
  token, or allow a second resource. A standalone Rauthy (044) has no
  supervisor, so `first-boot --export` writes the same settings into its
  Secret; `first_boot::export_with` and `rauthy_env::standalone_env` take
  the manifest for that. `serve` reads the same setting for the metadata
  (`Resource::with_registration`), which until now always advertised the
  default. Under `off` only the switch is set: with rauthy's allow-list
  empty, no dynamic client can name a resource. rauthy's registration rate
  limit (`DYN_CLIENT_RATE_LIMIT_REG`, one registration per address per hour,
  applied only when no token is required) is left at its default. Rejected:
  template placeholders, for the reason above. A consequence for upgrades:
  a cell left at the default `token` starts serving rauthy's registration
  endpoint, gated by D-6's token, where its rauthy answered `404` before;
  that is what 025 B-7 always said the default was.
- **D-9 (2026-12-12, build session; what FR-002's check reads).** FR-002
  names two misconfigurations and says the rauthy version is "read from the
  pinned version" without saying which reading. `preflight` gains one check,
  `registration`, reported after `tokens`, that holds three things to one
  another: the setting the metadata advertises (`RAHI_IDP_REGISTRATION`),
  the environment the supervisor derives for rauthy
  (`rauthy_env::dynamic_clients`, D-8), and the rauthy that answers on the
  loopback (its discovery document's `registration_endpoint`, which rauthy
  `v0.38.2` publishes exactly when `dynamic_clients.enable` is set,
  `src/data/src/entity/well_known.rs` line 112, and its `/auth/v1/version`,
  `src/api/src/generic.rs` line 620). The version is read twice: from the
  image the packaged build declares (`RAHI_RAUTHY_IMAGE`, the tag of the
  reference 040's binding already reads), and from the rauthy that answers,
  because a standalone Rauthy (044) may run another image than the one the
  cell was built with. Either below `0.37.0`, or unreadable, fails while
  registration is advertised. Every disagreement fails in both directions:
  an endpoint advertised and not served, and one served and not advertised
  (a door nobody decided to open). A cell under `RAHI_RAUTHY_MODE=none`
  mounts no identity and passes; a volume whose key set does not check, or
  whose rauthy key file does not read while rauthy does not answer, skips
  the check after a misspelled setting has had its chance to fail. 049's
  process fixture counted twelve chassis lines by literal; it now counts
  `preflight::CHECKS`, which is the only change to it. Rejected: reading the
  pinned version from `docker/Dockerfile` at test time only, which says
  nothing about the deployment `preflight` is run against.
- **D-10 (2026-12-12, build session; the rauthy FR-003 runs against).**
  FR-003 names `RAHI_TEST_RAUTHY_URL` as the opt-in, as 025 D-12's test
  has it. That variable names the rauthy `live.yml` starts from its own
  fixture environment, which sets `ENABLE_DYN_CLIENT_REG` and a token and
  no `DYN_CLIENT_ALLOWED_RESOURCES`; it is not configured by the packaging,
  so a run against it proves nothing about B-2 or B-5 and fails B-2's
  positive case. The test is therefore opted in by `RAHI_TEST_RAUTHY`, the
  rauthy binary `live.yml` extracts from the pinned image (the harness's
  variable, 033), and starts that binary itself on loopback ports with a
  fixture base environment (the listener, hiqlite, the encryption key, the
  bootstrap admin) plus exactly what the packaging derives for the dynamic
  clients: `Registration::rauthy_env` for `token` over the origin's
  `Resource`, and a registration token beside it. The flow then runs as
  FR-003 says with no admin API call: no scope, no client, no `default_aud`
  is provisioned, and the person who logs in is rauthy's bootstrap admin,
  whom rauthy creates from its environment. Because no administrator may
  create a scope, the test's allowed scope is `profile` and its withheld one
  `email`, both in rauthy's catalog from its first start; the catalog half
  of B-4 for a manifest's own scopes is 038's provisioning (D-7) and is not
  re-proven here. Two measurements shape the assertions, both against
  `v0.38.2` source and the running binary. First, B-3 is open: a client
  that sends RFC 7591 metadata only receives an `EdDSA` token
  (`src/data/src/entity/clients.rs` line 2403 takes the algorithm from
  `token_endpoint_auth_signing_alg`, whose type defaults to `EdDSA`,
  `src/api_types/src/oidc.rs` line 620), which the resource server refuses
  on the algorithm before it reads the audience. The test asserts that
  refusal, so it is the assertion that changes when B-3 lands, and proves
  FR-003's admission (`200` on the allowed scope, `403 insufficient_scope`
  on the withheld one) with a second registration that adds only
  `token_endpoint_auth_signing_alg: RS256`. That is an RFC 7591 field and no
  administrator sets it, but it is not "metadata only", so FR-003's literal
  case stays unmet until B-3. Second, rauthy's JSON login
  (`POST /auth/v1/oidc/authorize`) answers every error after the
  credentials as `InvalidCredentials` (`src/api/src/oidc.rs` line 485), so
  FR-004's and FR-005's `invalid_target` at the authorization leg is read
  where a client meets it: the `GET /auth/v1/oidc/authorize` a browser
  carries, which redirects to the client with `error=invalid_target`
  (line 187). Rejected: provisioning the scopes through the admin API,
  which FR-003 forbids; editing `live.yml` to add the allow-list, which is
  CI configuration outside this territory.
- **D-11 (2026-12-12, build session; section 1 re-measured on the pinned
  rauthy `v0.38.2`).** Section 1 measured `0.36.2-patched.3`; spec 053
  moved the pin to upstream `ghcr.io/sebadob/rauthy:0.38.2`, which carries
  `dynamic_clients.allowed_resources` and so meets section 6's
  prerequisite. At `v0.38.2`: a dynamic client's `resource` is matched
  verbatim against `DYN_CLIENT_ALLOWED_RESOURCES`, resolved from the live
  configuration, empty by default, `invalid_target` otherwise
  (`src/data/src/entity/clients.rs` lines 1096 to 1124); the granted
  `resource` joins the client id in `aud` (`src/service/src/token_set.rs`
  lines 238 to 252); a token request may only repeat the resource the code
  was issued for (`src/service/src/oidc/grant_types/authorization_code.rs`
  lines 169 to 181); a dynamic client's scopes, default scopes, and access
  token lifetime are copied from `dynamic_clients` at registration
  (`clients.rs` lines 2432 to 2441 and 2476 to 2484); its access token
  algorithm is as section 1 item 2 says, now at line 2403. rauthy reads
  every `DYN_CLIENT_*` list one entry per line, trimmed, an environment
  value winning over the file (`src/data/src/rauthy_config.rs` lines 2392
  to 2490 and 6199), and a duration as a number and a one-letter unit
  (line 6037). The registration rate limit applies only when no token is
  required (`src/api/src/clients.rs` lines 186 to 199). Measured against the
  binary (a `v0.38.2` build): the standards-only token's `aud` was the
  client id and the published origin, its `scope` `openid profile` with
  `email` requested and dropped, `exp - iat` the derived 600 seconds, and
  its `alg` `EdDSA`. FR-005: the reference MCP client,
  `@modelcontextprotocol/sdk` 1.32.2, sends the protected resource
  metadata's `resource` verbatim (`dist/esm/client/auth.js` lines 263 to
  268, its issue 1968), so it sends the origin with no trailing `/` and
  D-4's normalization is not triggered; nothing changes in `bearer.rs` or
  `resource.rs`. The same origin as a URL parser serializes it, with a
  trailing `/`, is refused `invalid_target`, which is what an SDK from
  before that fix would meet.
- **D-12 (2026-12-14, owner ruling; D-3's wait and FR-003's opt-in).** On
  the owner's instruction "Proceed with all supervisor recommendations",
  given after reviewing the morning decision table: (1) the D-3 (b) proposal
  is posted upstream as sebadob/rauthy#2094 on 2026-12-14, and the build
  waits for it until 2026-12-28. If no upstream rauthy release carrying the
  setting is adoptable by then, the build falls back as D-3 already orders:
  to (c) if the adopted build offers a global default (`v0.38.2` does not),
  else to (a), the resource server also verifying `EdDSA`, bound to the
  published key's type, with D-3's refusals and the 025 B-3 amendment
  recorded in the same change. (2) FR-003 names `RAHI_TEST_RAUTHY`, the
  opt-in D-10 chose and the test uses; this owner amendment corrects the
  FR text and discharges the delegate's 2026-12-12 waiver of the old
  `RAHI_TEST_RAUTHY_URL` wording.
- **D-13 (2026-12-14, maintenance; the registration rate limit is pinned).**
  D-8 leaves rauthy's registration rate limit at its default and says the
  supervisor clears every variable of the family before setting the derived
  ones, but the cleared list (`RAUTHY_DYNAMIC_CLIENT_VARS`) did not name
  `DYN_CLIENT_RATE_LIMIT_REG`, so a line added to the rendered environment
  reached rauthy and could lower the one limit an `open` endpoint has
  (rauthy `v0.38.2`, `src/data/src/rauthy_config.rs` line 2473, applied
  only when no token is required, `src/api/src/clients.rs` lines 186 to
  199). The variable joins the cleared family, and `token` and `open` pin it
  to rauthy's own default, `1h` (`rauthy_config.rs` line 482), so what D-8
  says holds. Pinned rather than only cleared, because rauthy takes an
  environment value over its configuration file (`t_duration`, line 6082),
  so the pin also outranks a `rate_limit_reg` written into `config.toml`.
  `off` clears it and sets nothing, since rauthy serves no endpoint to
  limit. Nothing 052 requires changes: this makes D-8's description true.
  The `DYN_CLIENT_CLEANUP*` and `DYN_CLIENT_SECRET_AUTO_ROTATE` settings
  stay outside the family; none of them widens what an anonymous party can
  do.
- **D-14 (2026-12-14, maintenance; the live registration's failure message).**
  025's live test (`crates/rahi-idp/tests/bearer.rs`, `register`) explained
  a failed dynamic registration as a `429` from
  `dynamic_clients.rate_limit_sec`, a setting rauthy `v0.38.2` no longer
  reads (its name is `DYN_CLIENT_RATE_LIMIT_REG`, D-11) and one that could
  not fire there anyway: the test registers with a token, and rauthy applies
  the limit only when no token is required (`src/api/src/clients.rs` lines
  186 to 199). The message now names what a refusal of that request does
  mean (a token the fixture rauthy does not hold) and why the limit is not
  it. The edge to that file is declared `additive`: the assertion is
  unchanged, only its message.
- **D-15 (2026-12-14, maintenance; the `oidc::boot` fixture shuts its
  store down).** The shared identity test fixture
  (`crates/rahi-idp/tests/oidc/mod.rs`, `boot`) owned a node-owning
  `Store` and only dropped it, so every test that booted a cell (this
  spec's FR-003 among them) printed spec 048's "dropped without
  Store::shutdown" warning. 41 tests in six test files boot a cell; without
  a live rauthy, two of them (one in `bearer.rs`, the one in
  `self_registered.rs`) return before booting, and the other 39, across
  five test binaries, printed it, measured with `--nocapture`, since
  libtest hides a passing test's stderr. A `Drop`
  cannot shut the node down, because the shutdown is async and the tests run
  on a current-thread runtime that the drop blocks. `Cell::shutdown` now
  aborts and joins the stub's server task and shuts the node down, and each
  test that boots a cell calls it as its last statement; measured after, the
  same runs print none. The warning itself is untouched: a test that panics
  before its last line still prints it, which is what 048 B-6 wants. The
  edges to the five test files and the fixture are declared `additive`:
  each gains one line and no assertion changes.
- **D-16 (2026-12-14, maintenance; `live.yml` names no dead rate limit).**
  The live job's rauthy fixture environment set
  `DYN_CLIENT_RATE_LIMIT_SEC=0`, a name rauthy `v0.38.2` does not read; its
  setting is `DYN_CLIENT_RATE_LIMIT_REG`, a duration (D-13). The line is
  removed rather than renamed. The fixture sets `DYN_CLIENT_REG_TOKEN`, and
  rauthy applies the limit only when no token is required
  (`src/api/src/clients.rs` lines 186 to 199), so no value of it changes
  what the job runs; a renamed `0` would also be refused at rauthy's start,
  which reads a duration by its last character and panics on a bare number
  (`parse_duration`). A comment in the job says why there is none. The edge
  is declared `amending` because a line goes away, though no behavior of
  037's job changes.
- **D-17 (2026-12-14, owner ruling; D-7's consequence is settled on the
  consumer's side).** D-7 left a cell whose bearer routes require scopes no
  native client declares granting a self-registered client `openid` alone.
  Measured on aicortex `3aec5bd`: its bearer routes require `memory.read`,
  `memory.write` and `memory.delete` (`crates/aicortex-api/src/scopes.rs`),
  and `apps/aicortex/manifest.toml` declares no `[[auth.native_clients]]`.
  The owner ruled (asked directly on 2026-12-14, the owner confirmed the
  ruling as their own; this record stands on the owner's approval of the
  change that carries it) that aicortex declares its
  scopes through a native client it needs anyway (`aicortex-cli`,
  `device_code` and `refresh_token`, those three scopes; aicortex 021
  D-14), so B-4 and D-7 stand as built: no derivation from the bearer
  routes and no new manifest field in this spec. A manifest field that
  bounds dynamic clients apart from native ones remains possible as a spec
  of its own, as D-7 says; this ruling does not create one.

- **D-18 (2026-12-17, build session; B-3 lands by D-3 (b)).** The upstream
  setting D-12 waited for has shipped: sebadob/rauthy#2094 was closed as
  completed by pull request #2097, and `v0.38.4` (released 2026-12-15) reads
  `dynamic_clients.default_token_alg`, overwritten by
  `DYN_CLIENT_DEFAULT_TOKEN_ALG`, "the algorithm the access and id tokens of
  a dynamic client are signed with, when its registration requests none"
  (`config.toml` at the tag, default `EdDSA`). The pin moved to `0.38.4` in
  its own change, under 053 D-30, as section 2 says it must. Under `token`
  and `open`, `Registration::rauthy_env` now sets it to `RS256`, the one
  algorithm 025 B-3's validator verifies, and the variable joins
  `RAUTHY_DYNAMIC_CLIENT_VARS`, so the supervisor clears it before applying
  the derived set and a line in the rendered environment cannot choose
  another (as D-13 did for the rate limit); `off` clears it with the family
  and sets nothing. A standalone Rauthy's Secret carries it through the same
  function (D-8). `bearer.rs` and `resource.rs` are untouched: the resource
  server still verifies `RS256` only, so B-3's refusals hold unchanged, and
  D-3's fallbacks (c) and (a) are not taken. A client that asks for `EdDSA`
  in `token_endpoint_auth_signing_alg` still gets it, because rauthy's
  default applies only when none is requested, and that token is refused on
  the algorithm: the live test keeps that case as B-3's refusal and turns
  D-10's standards-only case from a refusal into FR-003's admission, so
  FR-003 now holds as written, with no field beyond RFC 7591 metadata.
  Rejected: setting `RS256` only under `open`, which leaves a `token`
  client, the default, on `EdDSA`.
- **D-19 (2026-12-17, build session; FR-002 holds rauthy to the release
  that carries D-18).** D-9's version check fails a rauthy older than
  `0.37.0`, the first with `dynamic_clients.allowed_resources`. A rauthy
  between `0.37.0` and `0.38.4` has the allow-list and ignores
  `DYN_CLIENT_DEFAULT_TOKEN_ALG`, so B-2 holds while every standards-only
  client receives an `EdDSA` token the resource server refuses, and nothing
  says why. A standalone Rauthy (044) can be on such an image while the
  cell's pin is current. While registration is advertised, `preflight`'s
  `registration` check now also fails a rauthy, answering or pinned,
  older than `0.38.4` (`RAUTHY_DEFAULT_TOKEN_ALG_SINCE`), naming the missing
  setting and its first release. FR-002's two misconfigurations are
  unchanged; this is the same reading of "a rauthy build without" what the
  packaging relies on, applied to B-3's setting. Rejected: leaving the
  floor at `0.37.0`, which passes a deployment that cannot meet B-3.
- **D-20 (2026-12-27, maintenance; D-4's condition is met).** Claude Code
  2.1.358 reads the published `resource`, an origin with no path, and sends it
  with a trailing `/` on every authorization request; the allow-list held the
  published form only, so Rauthy answered `invalid_target` and the client
  could not sign in. That is FR-005's measurement with the result D-4
  decided for in advance, so D-4 is built as the owner wrote it. The
  allow-list holds the origin and the origin plus `/`, and the audience check
  admits a token whose `aud` holds either (`Resource::forms`, read by both and
  by FR-002's preflight check). FR-001's "equal to the resource value" and
  B-2's "nothing else" are read with D-4: one resource, two equal strings. A
  public URL that has a path keeps one form. The metadata still publishes the
  form without `/`: RFC 9728 section 3.3 makes the client compare it for
  identity, and the MCP authorization specification recommends that form. Case
  is not folded, so a public URL written with an upper-case host is still
  matched as written. Rejected: publishing the form with `/`, which would move
  the fault to the clients that work today; parsing and normalizing what a
  token carries, which admits more strings than two.

## Status

- **2026-12-12 (in-progress; B-3 open).** Built: B-1 (the setting reaches
  rauthy at every supervised start and in a standalone Rauthy's Secret, and
  the metadata advertises the endpoint from the same setting), B-2 (the
  allow-list is the published resource and nothing else), B-4 (the
  manifest's scopes beside `openid`, the manifest's lifetime, D-7), FR-001
  (`cargo test -p rahi-ops --locked` and `-p rahi-idp`), FR-002 (the
  `registration` preflight check, D-9), and FR-003 to FR-005 as D-10
  describes (`crates/rahi-idp/tests/self_registered.rs`,
  run locally against a `v0.38.2` build; the authoritative live leg is
  `live.yml` on the pull request). B-5 holds for a client that asks for `RS256`; for a
  standards-only client it waits on B-3. What remains: B-3, which waits on
  the owner's ruling on D-3 (option (b) needs an upstream rauthy setting
  for a dynamic client's default access token algorithm, which no release
  has; the issue text is prepared and not posted; the supervising session
  recommends waiting two weeks for upstream and then falling back to D-3
  (a), the chassis verifying `EdDSA`, which is built only if the owner so
  rules), and with it FR-003's
  literal case and AC-1's flip; AC-3, the consumer run, after B-3 and a
  release. Recorded for the owner: D-6's derived registration token has no
  verb that prints it, and D-7 leaves a cell whose bearer scopes no native
  client declares (aicortex today) granting a self-registered client
  `openid` alone. FR-003's literal opt-in variable
  (`RAHI_TEST_RAUTHY_URL`) is waived by the owner's delegate on 2026-12-12
  per D-10, and the FR text is corrected in the next amendment.
- **2026-12-14 (owner amendment).** D-12 sets D-3's wait: sebadob/rauthy#2094
  is posted, and B-3 falls back on 2026-12-28 if upstream has not shipped
  the setting. FR-003's text now names `RAHI_TEST_RAUTHY`, so the
  2026-12-12 waiver of its opt-in variable is no longer needed.
- **2026-12-14 (maintenance follow-ups).** D-13 pins rauthy's
  registration rate limit, D-14 corrects the live registration's failure
  message, D-15 shuts the identity fixture's store down, and D-16 drops the
  dead rate limit name from `live.yml`, each in its own change. D-17
  records the owner's ruling that settles D-7 on aicortex's side. D-6 stays
  open as a proposal for the owner: an operator verb,
  `rahi idp registration-token`, that prints the derived token from the key
  set (`RauthySecrets::registration_token`), refuses under `open` and `off`
  where there is none, and is read-only like 058's `rahi idp blocks`. The
  verb set is 030's, so nothing is added before the owner rules, and the
  verb would be a spec of its own or an amendment of 030.
- **2026-12-17 (in-progress; B-3 built).** D-18: the packaged cell sets
  `DYN_CLIENT_DEFAULT_TOKEN_ALG=RS256` for rauthy `0.38.4` (adopted under
  053 D-30), so a standards-only client's token is `RS256` and admitted;
  D-19: `preflight` fails a rauthy older than `0.38.4` while registration
  is advertised. B-1 to B-5 and FR-001 to FR-005 are built. Locally:
  `cargo test -p rahi-ops --locked` and `cargo test -p rahi-idp --locked`
  pass, the live half of `self_registered.rs` skipped (no `0.38.4` binary
  on this host). AC-1's live leg passed in `live.yml` on the pull request
  against the pinned `ghcr.io/sebadob/rauthy:0.38.4` (run 50043537102,
  commit `4030199`, under `RAHI_REQUIRE_RAUTHY=1`, so the test could not
  skip): a standards-only client's `RS256` token was admitted. What remains: AC-3, a real MCP
  client's run against a released cell (aicortex 021 AC-2), after the
  release that carries this change. D-6's verb is the owner's approved
  proposal, to be authored as its own spec.
- **2026-12-22 (complete; AC-3 met).** aicortex recorded its 021 AC-2 run
  in the entry dated 2026-12-21 of its `specs/021-mcp-server/spec.md`
  (statecrafting/aicortex#230, on its `main` at `298afe92`); this note
  reads that record and the script it names, and repeats no run.
  - Cell: aicortex built from its `07e61ead` (the 0.12.0 crates) on
    `ghcr.io/statecrafting/rahi-runtime:0.12.0` (`sha256:5f631791...`),
    with the pinned Rauthy 0.38.4 supervised by the chassis. 0.12.0 is the
    release that carries B-3, and it carries 051.
  - Client: `@modelcontextprotocol/sdk` 1.32.3 on Node 24.6.0 over
    streamable HTTP, driven by aicortex's `scripts/mcp-sdk-bootstrap.mjs`
    and given the MCP URL.
  - What it did: the anonymous `POST /mcp` was answered `401` with
    `resource_metadata` (051); it registered itself at
    `/auth/v1/clients_dyn` (`201`), authorized with PKCE `S256` and the
    resource indicator, was granted `openid memory.delete memory.read
    memory.write`, had its token admitted, and completed authenticated tool
    calls, `capture` and `fetch`. The person's sign-in, the step a browser
    shows, was driven through Rauthy's login API.
  - Limits of the record: a local run, not CI, under
    `RAHI_IDP_REGISTRATION=open`. Under the default, `token`, B-1 requires
    a registration token, so a client is given that value besides the URL
    (`rahi idp registration-token`, 060); the record says the same run
    passes with it.
  - FR-005 for this client version: the published 1.32.3 package sends the
    metadata's `resource` verbatim (`dist/esm/client/auth.js`), as D-11
    found for 1.32.2, so D-4's normalization stays unused.
  - AC-1 and AC-2 hold as recorded on 2026-12-17; the live half of AC-1
    passed again on `main` at `47e1195` (`live.yml` run 50784310101). D-6's
    verb shipped as spec 060.
- **2026-12-27 (D-4 built, D-20).** Unit tests cover the allow-list, the
  preflight check and the audience check, each with the other paths, ports,
  schemes and hosts that stay refused. The live half of `self_registered.rs`
  now takes a token for the form with `/` from the pinned Rauthy; it runs in
  `live.yml`. Not yet recorded: a sign-in by Claude Code against a build that
  carries this.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test self_registered
cargo test -p rahi-ops --locked
```
