---
id: "025-api-tokens-and-resource-server"
title: "The resource server: bearer tokens rauthy issued, audience bound, scope gated, never app minted"
status: approved
kind: "kernel"
domain: "identity"
created: "2026-09-03"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 2
depends_on:
  - "021-idp-proxy-and-discovery"
  - "022-session-and-principal"
  - "024-hardening"
establishes:
  - "crates/rahi-idp/src/resource.rs"
  - "crates/rahi-idp/src/bearer.rs"
  - "crates/rahi-idp/src/scope.rs"
  - "crates/rahi-idp/src/registration.rs"
  - "crates/rahi-idp/tests/bearer.rs"
  - "crates/rahi-idp/testdata/tokens/"
extends:
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/src/extractor.rs", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/src/session.rs", nature: additive }
constrains:
  - { flavor: invariant-freeze, unit: "crates/rahi-idp/src/principal.rs", note: "the app mints no credential; rauthy is the only issuer, cookie or bearer" }
summary: >
  A browser is not the only client. Command line tools, agent runtimes, and
  MCP clients hold no cookie and cannot follow a redirect into a browser
  session, and the chassis has so far had nothing to say to them. This spec
  makes the app an OAuth 2.1 resource server over the same IdP: it publishes
  protected resource metadata so a client can discover the authorization
  server, validates rauthy-issued JWT access tokens locally against the
  cached JWKS with a mandatory audience check, gates routes on scope, and
  answers an unauthenticated request with the challenge that bootstraps
  discovery. Registration and the grants themselves stay rauthy's: the app
  issues no API key, ever.
---

# 025: The resource server

## 1. Purpose

Constitution VII says the IdP is the principal authority and spec 022
delivered that for browsers. Every other client the products in this family
must serve is not a browser: `hqgit` has a CLI that reviews and attests, an
agent runtime acts under delegation, and a memory service is reached by
four different MCP clients over HTTP. The failure mode this spec forecloses
is the one every such system reaches for first and the one that made the
predecessor system indefensible: a static shared key, minted by the app,
accepted forever, carried in a query string. The app must be able to say no
to that by having a real answer already built.

The real answer is that rauthy is an OAuth 2.1 authorization server with
authorization code and PKCE, device authorization for clients with no
browser, client credentials, dynamic client registration, and resource
indicators. All of it is already reachable through the same-origin proxy of
spec 021. What the chassis owes is the resource server half: discovery,
validation, and the challenge.

## 2. Territory

Four modules and one test in `crates/rahi-idp`, plus token fixtures.
Extends 021's `lib.rs` with the new exports and 022's `extractor.rs` with a
credential that is a bearer token rather than a cookie. Freezes on 022's
`principal.rs` the property that no credential originates in this codebase.

## 3. Behavior

- **B-1 (no app-minted credentials).** This codebase contains no code that
  creates, stores, hashes, or compares an API key, a personal access token,
  or any other bearer secret of its own. Every accepted credential is a
  rauthy artifact validated against rauthy's keys. A test greps the
  workspace for `api_key`, `apikey`, and `access_key` outside comments and
  fails on a match.
- **B-2 (protected resource metadata).** `GET
  /.well-known/oauth-protected-resource` returns RFC 9728 metadata:
  `resource` (the public URL, which is also the audience value),
  `authorization_servers` (the public URL plus rauthy's issuer path),
  `bearer_methods_supported: ["header"]`, `scopes_supported` (the union of
  scopes any mounted route requires), and `resource_documentation`. It is
  unauthenticated, cached for one hour, and derived from `Config` so it
  cannot disagree with the deployment.
- **B-3 (validation).** `Bearer` credentials are validated locally: RS256
  signature against the JWKS cache of 021, `iss` equal to the discovery
  issuer, `exp` and `nbf` with 60 seconds of leeway, and `aud` MUST contain
  the `resource` value of B-2. A token without the audience is rejected
  even when otherwise valid, because a token minted for another resource
  must not be replayable here (RFC 8707). There is no introspection call
  on the request path.
- **B-4 (principal from a token).** The `Principal` is built from the same
  claims as 022 B-4, with `sub` verbatim. A token with no `sub` claim is
  rejected. A token whose `sub` names a confidential client rather than a
  person (the client credentials grant) is accepted only on routes a spec
  has explicitly marked service-callable; every other route answers 403
  with a ledgered Decision. The validated `client_id` is carried on the
  principal for audit and for rate limiting.
- **B-5 (revocation lag).** Access tokens are short-lived and not
  introspected, so revocation is bounded rather than immediate. A `jti`
  deny-list lives in the store's cache group with a TTL of the maximum
  access token lifetime, written by the logout path of 022 and by an
  operator verb; validation consults it. The bound (default fifteen
  minutes) is reported by `preflight` and stated in the deployment
  documentation.
- **B-6 (the challenge).** An unauthenticated or invalid-credential
  request to a bearer-protected route answers `401` with
  `WWW-Authenticate: Bearer realm="<resource>",
  resource_metadata="<public_url>/.well-known/oauth-protected-resource"`,
  and, for a scope failure, `403` with `error="insufficient_scope",
  scope="<required>"`. This challenge is the entire bootstrap: a client
  that has never seen this deployment learns the authorization server from
  it.
- **B-7 (dynamic client registration).** rauthy's registration endpoint is
  reachable through the raw proxy and is never reimplemented here.
  `Config.idp.registration` is one of `off`, `token` (default), or `open`,
  it is passed through to rauthy's configuration by the packaging spec,
  and B-2 advertises `registration_endpoint` only when the value is not
  `off`. The default is `token` because an open registration endpoint on a
  public origin is an abuse surface.
- **B-8 (device authorization).** The device code grant is rauthy's and is
  reachable through the proxy. The chassis documents it as the supported
  flow for a client with no browser redirect and implements nothing.
- **B-9 (scope gate).** `RequireScope(&'static str)` is a layer beside
  022's `RequireRole`. A denial is a kernel Decision with the capability,
  the required scope, and the presented scopes, ledgered by 015 and
  answered per B-6. Scopes are space-delimited per RFC 6749 and matched
  exactly; no prefix or wildcard matching exists.
- **B-10 (one credential per request).** A request presenting both a
  session cookie and an `Authorization` header is rejected with 400. The
  ambiguity is never resolved in favor of one, because a resolution rule is
  a confused-deputy generator.
- **B-11 (cookie-free routes).** A bearer-authenticated route sets no
  cookie, and the CSRF layer of 020 does not apply to it, since CSRF
  defends ambient credentials and a bearer token is not ambient. The route
  registration carries the credential kind, so the exemption is declared
  rather than inferred from the request.
- **B-12 (rate limiting).** Token-authenticated requests are limited in
  their own group keyed by `(client_id, sub)` rather than by the client
  identity of 024, so one user's agent runtime cannot exhaust another's
  budget from the same egress address.

## 4. Functional requirements

- **FR-001.** Against the OIDC stub of 022: a token with the correct
  audience authenticates; the same token with `aud` set to another
  resource is rejected; an expired token is rejected; a token signed by a
  key absent from the JWKS is rejected; a `sub`-less token is rejected.
- **FR-002.** A 401 from a bearer route carries a `WWW-Authenticate`
  header whose `resource_metadata` URL is fetchable and returns B-2's
  document, and that document's `authorization_servers[0]` resolves to a
  discovery document through the proxy.
- **FR-003.** A request with both a valid cookie and a valid bearer token
  answers 400 and writes no Decision that would suggest either succeeded.
- **FR-004.** A token whose `jti` is on the deny-list is rejected within
  the lag, and the deny-list entry expires on its own.
- **FR-005.** A scope-gated route with an insufficient token answers 403,
  emits exactly one Decision, and names the required scope in the header.
- **FR-006.** The B-1 grep test fails when a fixture introduces an
  `api_key` column into a migration.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-idp --locked --test bearer` passes.
- **AC-2.** With `RAHI_TEST_RAUTHY` set, a client registered through
  rauthy's dynamic registration endpoint completes authorization code with
  PKCE against a loopback redirect, presents the resulting access token to
  a scope-gated route, and is admitted; the same token is refused by a
  route requiring a scope it lacks.

## 6. Out of scope

Delegation chains and agent principals, which are a product concern in
`hqgit` and wrap the `Sub` this spec produces rather than replacing it.
Per-tool authorization semantics and consent screens, which belong to the
product that defines the tools. MCP transport and session semantics, which
belong to the product that speaks MCP. Token exchange (RFC 8693), which no
consumer needs yet.

## 7. Resolved decisions

- **D-1 (2026-09-03, this spec).** Local JWT validation with a bounded
  revocation lag, rather than introspection on every request. Introspection
  makes every API call a round-trip to rauthy and makes the IdP a hot
  dependency of the data path, which contradicts the packaging model where
  rauthy may be restarting under supervision. Rejected alternative:
  introspect on every request; rejected fallback: introspect only for
  long-lived tokens, which reintroduces long-lived tokens.
- **D-2 (2026-09-03, this spec).** Audience is mandatory, not optional.
  A deployment that cannot mint audience-bound tokens is misconfigured and
  `preflight` says so, rather than the resource server relaxing.
- **D-3 (2026-09-07, build session; sites B-7's setting).** B-7's
  `Config.idp.registration` is read as the environment variable
  `RAHI_IDP_REGISTRATION` in this crate's `registration.rs`, not added to
  `rahi_types::Config`. That type is spec 010's territory, is derived from one
  public URL, and has no `idp` subtree to hang this on; the identity
  configuration in this chassis is `IdpConfig` in `rahi-idp`, and the setting
  has exactly two readers, both here: what B-2 advertises and what the
  packaging passes to rauthy. Rejected alternative: a field on
  `rahi_types::Config`, which makes a wave-2 identity setting part of the
  types crate every wave-1 spec already depends on.
- **D-4 (2026-09-07, build session; mechanises B-4's detection).** A client
  credentials token is recognised by `sub == azp`. rauthy omits `sub`
  entirely for that grant unless `client_credentials_map_sub` is set, in
  which case `sub` is the client id and `azp` always is; B-4's own rule that
  a `sub`-less token is rejected already refuses the first shape, so the
  second is the only one that reaches the check, and there it is exactly the
  statement "the subject names the client rather than a person". Rejected
  alternative: reading rauthy's `typ` claim, which says `Bearer` for both
  grants and so distinguishes nothing.
- **D-5 (2026-09-07, build session; sites B-12).** The bearer group's counter
  is incremented inside this crate's bearer layer, in the same cache group
  and key shape spec 020's limiter uses, rather than by that limiter with an
  injected resolver. The edge applies its limiter outside the app's mounts,
  which is before this layer has validated anything, so a resolver there
  could only key on claims nobody has verified: an attacker picks the
  `(client_id, sub)` pair it is counted under, and the isolation B-12 asks
  for becomes an evasion. Counting after validation is the only place the
  pair is a fact. Rejected alternative: keying the edge's limiter on a hash
  of the presented token, which is unforgeable but gives every fresh token a
  fresh budget.
- **D-6 (2026-09-07, build session; sites B-11's exemption).** The credential
  kind is declared here, in `BearerRoutes`, and published process-wide as
  `bearer::is_bearer_route`; the composer applies it to spec 020's CSRF
  layer. The identity crate is a peer of the edge and never a dependency of
  it (spec 021 D-6), and spec 020's `csrf::enforce` has no exemption seam
  today, so the fact lives where it is known and is applied where the router
  is assembled, exactly as spec 022 B-8's rate limit number does. The half
  this crate can enforce alone it does enforce: a bearer-authenticated
  response has its `Set-Cookie` headers removed. **What remains is wiring:**
  until the seam exists on the edge's CSRF layer and an app passes this
  predicate to it, an unsafe-method bearer request that passes through that
  layer is refused for want of a CSRF cookie. Rejected alternative: adding
  the seam to `rahi-edge` from here, which expands this spec's territory
  into two other specs' units on a build session's own authority.
- **D-7 (2026-09-07, build session; reads B-9's "capability").** A scope
  refusal's Decision payload names the capability as `"<method> <path>"`,
  beside the required scope and the presented ones. The manifest's capability
  catalog (spec 015 B-1) addresses resources a service acts on, not routes a
  client calls, so naming a catalog id here would record a different event
  than the one that happened. Rejected alternative: a catalog id passed in at
  gate construction, which asks every app to map routes onto capabilities
  before it can use a scope.
- **D-8 (2026-09-07, build session; shares the RS256 path).** The JWT segment
  decoder, the RS256 verification, the `aud` claim's one-or-many shape, and
  the JWT header become `pub(crate)` in spec 022's `session.rs` under an
  additive `extends` edge, and `Sessions::store()` is added beside them.
  There is one signature check in this crate and there will not be two: a
  second copy is a second chance to accept a signature that does not verify.
  Rejected alternative: a private copy in `bearer.rs`, which duplicates
  cryptographic code across two files that must agree forever.
- **D-9 (2026-09-07, build session; mechanises AC-2's skip, not AC-2).**
  The live-rauthy run is written as a test in `tests/bearer.rs` that skips
  with a message when `RAHI_TEST_RAUTHY` is unset and, when it is set,
  asserts the binary exists and reports what booting it still needs. That is
  the arrangement spec 021 held for its own live-rauthy criterion, and the
  assertion is written where the arrangement will find it. **This decision is
  about the test, not about the criterion:** whether AC-2 is discharged here,
  moved to the spec that owns the container, or given a deferral clause is a
  human authoring act, and section 8 records the hold rather than resolving
  it. Rejected alternative: reading "with `RAHI_TEST_RAUTHY` set" as a
  condition that is vacuously true when the variable is unset, which would
  let a build session flip the spec on its own reading of its own acceptance.

- **D-10 (2026-09-07, third build session; supersedes D-9's mechanism).**
  AC-2's live run is gated on `RAHI_TEST_RAUTHY_URL`, the origin of an
  already running rauthy, and when it is set `tests/bearer.rs` derives this
  cell's identity from that origin and fetches the discovery document,
  reporting what happened rather than reciting a prerequisite it never
  checked. Spec 021 keeps its own reading of `RAHI_TEST_RAUTHY` as a binary
  path in `tests/discovery.rs`, which this spec does not own and does not
  touch. The remaining steps AC-2 names were driven green by hand against
  `ghcr.io/sebadob/rauthy:0.36.0` and are recorded as a reproducible recipe in
  `testdata/tokens/README.md`. D-9's premise, that the run waits on the
  container spec 031 builds, is false: pointing the test at a running instance
  needs no container lifecycle, no new dependency, and no other spec's
  territory. Rejected alternative: redefining `RAHI_TEST_RAUTHY` itself as a
  URL, which contradicts spec 021 B-2's text and would make spec 021's own
  discovery test panic on a value that is not a path.

- **D-11 (2026-09-07, third build session; reports a contradiction rather
  than resolving it).** Spec 021 B-2 fixes this cell's issuer at
  `<public_url>/auth/v1` and `Discovery::parse` holds the published document
  to it exactly, while rauthy builds its issuer as
  `{scheme}://{pub_url}/auth/v1/` with no setting that removes the trailing
  slash. The comparison never succeeds against a real rauthy, which blocks
  AC-2 before dynamic registration is reached and would refuse every real
  access token on the `iss` check in `ResourceServer::validate`. This spec
  records the defect and does not repair it: it holds `extends` edges on spec
  021's `lib.rs` and spec 022's `extractor.rs` and `session.rs`, none on
  `config.rs` or `discovery.rs`, and spec 021 is `implementation: complete`.
  The reconciliation is spec 021's, either `ISSUER_PATH` carrying the trailing
  slash or `Discovery::parse` comparing modulo it, with B-2's text moving to
  match. Rejected alternative: normalising the issuer inside this spec's
  bearer validation alone, which would leave spec 021's boot handshake and
  spec 022's sessions still unable to reach a real rauthy while hiding the
  defect behind one passing criterion.

- **D-12 (2026-09-08, fourth build session; completes D-10's mechanism).**
  The live run reads four variables besides `RAHI_TEST_RAUTHY_URL`:
  `RAHI_TEST_RAUTHY_REG_TOKEN`, `RAHI_TEST_RAUTHY_API_KEY`,
  `RAHI_TEST_RAUTHY_USER` (default `admin@localhost`), and
  `RAHI_TEST_RAUTHY_PASSWORD`. Setting the URL is the opt in, so the rest are
  required rather than defaulted: a run that has opted in and then cannot
  reach rauthy is a failure, not a skip, because a silent skip is how a
  criterion rots. AC-2 names dynamic registration and a completed login, and
  neither is reachable anonymously: B-7's default `token` mode wants the
  registration token, and rauthy signs `EdDSA` and refuses an unlisted
  `resource` with `invalid_target`, so the client has to be moved to RS256 and
  bound to this cell's origin by an admin call first. The test performs that
  provisioning itself rather than leaving it to a README step, so the
  criterion is one command. Rejected alternative: assuming
  `registration = open` and a pre-provisioned client, which tests a rauthy
  nobody would deploy and leaves B-7's default unexercised.

- **D-13 (2026-12-18, maintenance; a bearer principal's `issued_at` is the
  token's `iat`).** B-4 builds the `Principal` "from the same claims as 022
  B-4" and names no source for `issued_at`. Spec 010 B-5 declares the field
  and `rahi-types` documents it as "When the IdP issued these claims". The
  validator filled it with its own clock at validation, so the value moved
  on every request and never named when rauthy minted the token. A consumer
  that compares `issued_at` with a cutoff (a suspension instant, for one)
  therefore never refused a token minted before the cutoff. The validator
  now passes the `iat` it has already admitted (043 B-6 refuses a token
  without one), the instant 038 B-5 and 043 B-6b already judge the same
  token by. Nothing B-3 or B-4 requires changes; which tokens are admitted
  does not change; only the value of `issued_at` on an admitted bearer
  principal does. A cookie session is untouched: 022 B-3 mints its assertion
  once at login or renewal, straight after rauthy answered, and caches it,
  so its `issued_at` is that mint instant and is stable for the assertion's
  life. Rejected alternative: a second field for the validation instant,
  which no reader needs and which would amend 010 B-5.

- **D-14 (2026-12-26, maintenance; an exact-path service declaration).** B-4
  admits a client credentials token "only on routes a spec has explicitly
  marked service-callable" and leaves the form of the mark open.
  `BearerRoutes` marks by path prefix: a declaration covers the paths below
  it and the longest match decides, which suits a consumer that opens a whole
  subtree. `BearerRoutes::service_route_exact` adds the form for a consumer
  that opens one route: it covers its own path, decides there ahead of any
  prefix, and leaves every other path to the remaining declarations. A prefix
  and an exact declaration on the same path both stand. `route` and
  `service_route` are unchanged, so no existing declaration changes meaning.
  Rejected alternative: making `service_route` itself exact, which would
  change what every existing consumer has declared.

- **D-15 (2026-12-27, maintenance; records spec 052 D-4's amendment of
  B-3).** `aud` must contain "the `resource` value of B-2". The owner decided
  in 052 D-4 that an origin and the same origin followed by `/` are one
  resource (RFC 3986 section 6.2.3), and 052 D-20 builds it: B-3 now admits a
  token whose `aud` holds either form of this cell's origin. Nothing wider is
  admitted, B-2 publishes the same value as before, and D-2 stands: a token
  without the audience is refused.

- **D-16 (2026-12-27, maintenance; records spec 074's amendment of B-4).** B-4
  admits a client credentials token of any client on a service-callable route.
  The owner decided in 074 D-1 that a service client is one an administrator
  created: such a token of a client that registered itself is now refused on
  every route, `401 invalid_token`, with no decision. For every other client B-4
  stands as written.

## 8. Status

- **2026-09-07 (build session).** B-1 to B-12, FR-001 to FR-006, and AC-1
  hold: `cargo test -p rahi-idp --locked --test bearer` passes sixteen tests
  over a real store, real RS256 signatures, and a real socket, and the whole
  governed gate is green. **AC-2 does not hold and cannot at this ordinal.**
  It needs a booted rauthy with dynamic client registration enabled and a
  user who can complete an authorization code login, and spec 021 D-8 already
  settled for the same prerequisite that booting rauthy from a test needs the
  configuration file, the admin API key, and the key set that spec 031 builds
  (it moved 021 FR-004 to 031 FR-005 for exactly this reason); spec 033
  FR-002 owns the harness that drives a real rauthy. No session at this
  position can close it, so this spec stays `implementation: in-progress`.

  Two repairs are available to a human, and both are shapes this corpus has
  used before. Move AC-2 to the spec that owns the arrangement, as 021 FR-004
  moved to 031 FR-005. Or give it the deferral clause spec 022's AC-2 already
  carries ("driven by the harness in 033; recorded here as the wave-2 exit
  condition, verified in 034"), which is what lets a wave-2 identity spec
  record a browser-real criterion without holding on it. Amending this
  spec's acceptance is not a build session's act, so the contradiction is
  surfaced rather than resolved. See D-9.

  The cost of the hold is one edge: spec 026 lists this spec in `depends_on`
  and will read as blocked until the repair lands.

- **2026-09-07 (second build session, remediation).** The hold is confirmed
  independently and the frontmatter stays `in-progress`. This session re-ran
  the whole governed gate (`make ci`, exit 0) and the spec's own verification
  block: `cargo test -p rahi-idp --locked --test bearer` passes sixteen tests,
  so AC-1 holds. AC-2 still does not, and the prerequisite was checked rather
  than assumed: the rauthy checkout beside this repository carries no built
  binary, and a binary alone would not close AC-2, which needs the
  configuration file, the admin API key, the key set, and a provisioned user
  who can complete a browser-real PKCE login. That arrangement is spec 031's
  container and spec 033's harness, exactly as the entry above records.
  Building it here would move this spec's territory into two other specs'
  units, and reading AC-2's condition as vacuous when `RAHI_TEST_RAUTHY` is
  unset is the alternative D-9 already rejected. The backlog protocol's own
  instruction for a criterion blocked on a missing sibling is to keep
  `in-progress`, record what remains, and report it, which is what this entry
  does. The repair is unchanged and remains a human authoring act: either move
  AC-2 to the spec that owns the arrangement, as 021 FR-004 moved to 031
  FR-005, or give it the deferral clause spec 022's AC-2 already carries.

- **2026-09-07 (third build session, remediation).** The hold stands and the
  frontmatter stays `in-progress`, but the reason the two entries above give
  is wrong and is corrected here. AC-2 is not blocked on the authorization
  server being unavailable, and it is not blocked on spec 031's container.
  Rauthy runs on this machine: the image `ghcr.io/sebadob/rauthy:0.36.0` is
  present locally, and every OAuth step AC-2 names was driven green against it
  by hand this session. A client registered through
  `POST /auth/v1/clients_dyn`; `PUT /auth/v1/clients/{id}` bound a scope and
  set `allowed_resources` to the cell's origin; `POST /auth/v1/oidc/authorize`
  with a solved proof of work and an S256 challenge answered `202` with the
  code on a loopback redirect; and `POST /auth/v1/oidc/token` with the
  verifier and `resource` returned an access token carrying
  `aud = [<client id>, <cell origin>]` and the granted scope. The recipe is
  recorded in `crates/rahi-idp/testdata/tokens/README.md`. No new dependency
  is needed to drive it: `ring`, `reqwest`, `base64`, and `serde_json` are
  already this crate's.

  **What blocks AC-2 is a contradiction in spec 021, and it blocks far more
  than this criterion.** Spec 021 B-2 fixes this cell's issuer at
  `<public_url>/auth/v1`, and `Discovery::parse` holds the published document
  to it exactly. Rauthy builds its issuer as `{scheme}://{pub_url}/auth/v1/`
  in `src/data/src/rauthy_config.rs` and exposes no setting that removes the
  trailing slash. The two never compare equal, so the handshake fails before
  registration is even reached:

  ```text
  the discovery document is issued by http://localhost:8080/auth/v1/ and this
  cell's issuer is http://localhost:8080/auth/v1: the document belongs to
  another deployment
  ```

  That is not a test-arrangement problem. `Discovery::fetch_within` is how
  spec 021 reaches rauthy at boot and how spec 022 validates a session, and
  the same one-character difference would refuse every real access token on
  the `iss` check in `ResourceServer::validate`. As the corpus stands, no
  deployment of this chassis can complete a handshake with the identity
  provider it is built around. The two earlier suggested repairs (moving AC-2
  to the spec that owns the arrangement, or giving it spec 022 AC-2's deferral
  clause) would not close it either: wherever the criterion is filed, it fails
  on the same comparison.

  The reconciliation belongs to spec 021: either `ISSUER_PATH` carries the
  trailing slash rauthy publishes, or `Discovery::parse` compares issuers
  modulo it, and B-2's text moves with whichever is chosen. This spec extends
  spec 021's `lib.rs` only, not `config.rs` or `discovery.rs`, and amending
  another spec's requirement mid-build is what
  `.claude/rules/adversarial-prompt-refusal.md` forbids, so the contradiction
  is surfaced rather than resolved. `tests/bearer.rs` now runs the handshake
  against a real rauthy when `RAHI_TEST_RAUTHY_URL` names one and reports
  exactly this, in place of the earlier claim about a missing container.

- **2026-09-08 (fourth build session, AC-2 closed).** Both criteria hold and
  the spec is `implementation: complete`. The hold the three entries above
  record is over: spec 021 reconciled its issuer on 2026-09-08 (021 D-10,
  `fix(021)`, PR #28), `ISSUER_PATH` now carries the trailing slash rauthy
  publishes, and the contradiction D-11 reported is gone rather than worked
  around. This session merged that repair into the branch and drove AC-2 green
  against a live `ghcr.io/sebadob/rauthy:0.36.0`.

  AC-1: `cargo test -p rahi-idp --locked --test bearer` passes sixteen tests.
  AC-2: with `RAHI_TEST_RAUTHY_URL` naming a running rauthy,
  `a_real_rauthy_admits_a_registered_client_by_scope` registers a client
  through `POST /auth/v1/clients_dyn`, completes authorization code with PKCE
  against a loopback redirect, presents the resulting access token to a route
  gated on `api:read` and is admitted with `200`, and watches the same token
  refused with `403` and `error="insufficient_scope", scope="api:write"` by a
  route requiring a scope it lacks. The run is reproducible: three consecutive
  green runs, and the arrangement is recorded in `testdata/tokens/README.md`.

  Three things the earlier sessions had not established, each now in the
  recipe. Rauthy rate limits dynamic registration per IP for sixty seconds by
  default, so `dynamic_clients.rate_limit_sec = 0` is what makes the criterion
  repeatable rather than green once an hour. Rauthy refuses a login with an
  empty `User-Agent`, which `reqwest` sends by default and which surfaces as
  `Invalid user credentials` rather than as itself. And the token is only
  audience-bound because the client's `allowed_resources` names this cell's
  origin; without it rauthy answers `invalid_target` and B-3 would refuse
  every token for want of the `aud` D-2 makes mandatory.

  Three assertions in this spec's own tests carried the slashless issuer and
  moved with the repair: the two literals in `resource.rs` and `bearer.rs` now
  derive from `ISSUER_PATH`, and the recorded claim sets under
  `testdata/tokens/` carry the issuer rauthy emits. That is the same drift the
  021 fix names, caught in this spec's territory.

  The edge D-11 recorded as the cost of the hold is paid: spec 026 lists this
  spec in `depends_on` and is unblocked.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test bearer
```
