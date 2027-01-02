---
id: "021-idp-proxy-and-discovery"
title: "rauthy behind a same-origin proxy: the raw /auth/* route, discovery, JWKS, client bootstrap"
status: approved
kind: "kernel"
domain: "identity"
created: "2026-09-03"
authors: ["Bartek Kus"]
implementation: complete
risk: critical
wave: 2
depends_on:
  - "020-edge-server"
establishes:
  - "crates/rahi-idp/Cargo.toml"
  - "crates/rahi-idp/src/lib.rs"
  - "crates/rahi-idp/src/config.rs"
  - "crates/rahi-idp/src/proxy.rs"
  - "crates/rahi-idp/src/discovery.rs"
  - "crates/rahi-idp/src/jwks.rs"
  - "crates/rahi-idp/src/bootstrap.rs"
  - "crates/rahi-idp/tests/proxy.rs"
  - "crates/rahi-idp/tests/discovery.rs"
  - "crates/rahi-idp/tests/common/mod.rs"
  - "crates/rahi-idp/testdata/discovery/"
extends:
  - { spec: "010-workspace-and-core-types", unit: { kind: section, file: "Cargo.toml", anchor: "workspace.dependencies" }, nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/tests/session.rs", nature: additive }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/tests/oidc/", nature: additive }
summary: >
  One public origin for app and IdP: rauthy binds loopback, the app
  reverse-proxies the /auth/* subtree to it raw and unfiltered with bodies
  streamed, the issuer and every OIDC endpoint live under the app's URL, the
  driver trusts rauthy's discovery document fetched through the loopback
  base and caches its JWKS with rotation, and the app's OIDC client is
  bootstrapped on first boot with authorization-code plus refresh, S256
  PKCE, RS256, and redirect URIs derived from the public URL. rauthy is a
  release binary in the same container and is never forked. Carries
  enrahitu://005.
---

# 021: rauthy behind a same-origin proxy

## 1. Purpose

Exactly one exposed port and no CORS between app and IdP (constitution VI).
The proxy is the sole route into rauthy, which is why it is raw: filtering
it would mean re-implementing rauthy's surface, and rauthy already
authenticates and rate-limits its own endpoints. The app's identity
decisions (022) are built on the discovery document and JWKS this spec
fetches, never on assumptions about rauthy's paths.

## 2. Territory

The crate `rahi-idp` after this spec: config, proxy, discovery, JWKS,
bootstrap. Sessions and the principal (022) add modules inside it.
**Operator prerequisite for integration tests:** a rauthy binary on `PATH`
or `RAHI_TEST_RAUTHY` naming one; unit tests use recorded discovery
documents under `testdata/discovery/` and need nothing.

## 3. Behavior

- **B-1 (config).** `IdpConfig` is derived from `rahi_types::Config`:
  `loopback_base` (`http://127.0.0.1:8080`), `issuer`
  (`<public_url>/auth/v1/`, carrying the trailing slash rauthy emits; see
  D-10), `client_id` (the app name from the manifest),
  `redirect_uri` (`<public_url>/session/callback`, the app's own callback
  route outside the raw proxy subtree; see D-9), and the client secret path
  under `/data/keys/`.
- **B-2 (proxy).** `proxy_router() -> Router` mounts `/auth/*` and forwards
  method, path, query, headers (minus hop-by-hop), and a streamed body to
  `loopback_base`, returning the upstream status, headers, and streamed
  body unchanged. It sets `X-Forwarded-Proto` and `X-Forwarded-Host` from
  the public URL so rauthy builds correct redirects. No filtering, no
  buffering, no CSRF layer.
- **B-3 (discovery).** `Discovery::fetch(loopback_base) ->
  Result<Discovery>` retrieves
  `/auth/v1/.well-known/openid-configuration`, verifies `issuer` equals the
  configured issuer, and exposes the authorization, token, userinfo,
  end-session, and JWKS endpoints. It retries with backoff for up to sixty
  seconds at boot (rauthy starts in the same container) and is
  `Error::Upstream` after that.
- **B-4 (JWKS).** `Jwks::load(discovery)` fetches and caches keys; a token
  whose `kid` is unknown triggers one refresh before rejection; the cache
  refreshes on a timer (default one hour) and keeps the previous set for
  one interval for rotation.
- **B-5 (bootstrap).** `bootstrap_client(config, admin_token)` registers
  the OIDC client with rauthy's admin API on first boot (spec 031 supplies
  the admin token from `/data/keys/`): confidential client, `code` and
  `refresh_token` grants, S256 PKCE required, RS256, the redirect URI from
  B-1, post-logout redirect to the public URL. It is idempotent: an
  existing client with matching settings is left alone; a mismatch is
  `Error::Conflict` with the differing field named, never silently
  overwritten.
- **B-6 (cookie mode).** When the public URL is plain `http`, the config
  emits `COOKIE_MODE=danger-insecure` for rauthy (spec 031 writes it) so
  local trials work in Safari; with `https` it emits `PROXY_MODE=true`.

## 4. Functional requirements

- **FR-001.** A unit test proxies to an in-process stub upstream and
  asserts headers, a 2 MiB streamed body, a redirect status, and the
  forwarded proto and host.
- **FR-002.** Discovery tests over recorded documents: matching issuer
  parses; a mismatched issuer is `Error::Validation`; a document missing
  `jwks_uri` is `Error::Validation`.
- **FR-003.** JWKS tests: unknown `kid` refreshes once then rejects; a key
  removed upstream verifies for one interval and not after.
- **FR-004.** *(Moved to spec 031 FR-005 on 2026-09-07; see D-8.)* The
  integration run that boots a live rauthy, bootstraps the client, fetches
  discovery through the proxy, and asserts the issuer belongs to the spec
  that builds the container the two processes share. What stays here is the
  skip: `tests/discovery.rs` skips in both directions with a message naming
  031, so the suite never fails for the absence of a rauthy this crate
  cannot start.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-idp --locked` passes (integration test
  skipped or passed, never failed for absence of rauthy).

## 6. Out of scope

The login flow, sessions, and the principal (022); rauthy's own
configuration file and process supervision (031); booting a live rauthy to
exercise the proxy end to end (031 FR-005, by D-8); mail delivery for the
IdP (an operator concern documented in 031).

## 7. Resolved decisions

- **D-1 (2026-09-07, build session; completes B-1's `client_id`).**
  `IdpConfig::derive(&Config, client_id)` takes the client id as an argument
  rather than reading a manifest. B-1 says the id is the manifest's app name
  and that stays true: the composer (spec 030) holds both documents and
  passes `manifest.app.name`. Taking a `&Manifest` here would put
  `rahi-kernel` under the identity crate for one string, and the layering
  puts identity beside the edge rather than above the kernel's document
  model. The id is validated against rauthy's own client id rule on the way
  in, so a name rauthy would refuse fails at derivation instead of at first
  boot. Rejected alternative: a `rahi-kernel` dependency for one field read.
- **D-2 (2026-09-07, build session; completes B-2's signature).**
  `proxy_router(Proxy)` takes the forwarder, and `Proxy::new(&IdpConfig)`
  builds it. B-2 writes `proxy_router() -> Router`, which cannot know the
  loopback base, the forwarded scheme, or the forwarded host, all three of
  which are per-cell. Building the HTTP client once in `Proxy::new` also
  keeps the connection pool for rauthy's whole lifetime instead of one per
  request. Rejected alternative: a global set at boot, which makes two cells
  in one process impossible and makes a test depend on process state.
- **D-3 (2026-09-07, build session; completes B-3's signature).**
  `Discovery::fetch(&IdpConfig)` takes the configuration rather than the
  loopback base alone, because B-3's own requirement is that it "verifies
  `issuer` equals the configured issuer" and the loopback base does not carry
  the issuer. `Discovery::parse(document, expected_issuer)` is the pure half,
  which is what the recorded documents are tested through, and
  `fetch_within` names the budget so a test does not wait sixty seconds to
  watch a failure. A document that arrives and is wrong is returned as
  `Error::Validation` immediately rather than retried: retrying a wrong
  answer only delays it.
- **D-4 (2026-09-07, build session; realises B-4's timer).** The refresh is
  lazy. An access that finds the interval elapsed refreshes before it
  answers, and the previous set is served until `refreshed_at + interval`.
  B-4 says the cache "refreshes on a timer", and a spawned task would be a
  timer that outlives the value that owns it and keeps a cell talking to
  rauthy after the router is gone. The lazy form gives the same guarantee a
  caller can observe: no key set older than one interval is ever used, and a
  key rotated away verifies for exactly one interval. The cost is that a cell
  serving no traffic does not refresh, which is the case where it does not
  matter. The single-flight lock means concurrent unknown key ids buy one
  refresh between them, not one each. Rejected alternative: a background task
  with a shutdown channel, which is a lifecycle for the app to own.
- **D-5 (2026-09-07, build session; completes B-5's mechanics).** The
  bootstrap is create-then-update over rauthy's own client document.
  rauthy's create request carries five fields, and the flows, the challenge
  methods, and the algorithms B-5 fixes are only settable through the update,
  so the sequence is POST, read back, then PUT the document that came back
  with this spec's fields written over it. A field this crate has never heard
  of is sent back untouched, so a rauthy that grows one keeps it. The match
  is coverage rather than equality: an operator who added a second redirect
  URI or a third grant has widened the client deliberately, and the chassis
  only insists that what it needs is present. The secret is returned, never
  written: `/data/keys` is spec 031's. Rejected alternative: a typed mirror
  of rauthy's update request, which silently drops every field this crate
  does not model.
- **D-6 (2026-09-07, build session; bounds the proxy's own failure).** The
  proxy answers 502 with spec 020's envelope when rauthy cannot be reached,
  built in this crate rather than through `rahi-edge`. The layering names
  identity and the edge as peers and permits neither to depend on the other,
  and this is one condition with one status (`Error::Upstream`, which spec
  020 D-2 already maps to 502) rather than a second copy of that spec's
  table. The coupling is real and is written down here: if spec 020's table
  moves `Upstream` off 502, this follows. Rejected alternative: a
  `rahi-edge` dependency for one status, which makes the identity crate
  unusable without the edge.
- **D-7 (2026-09-07, build session; bounds B-3's model).** `Discovery` holds
  the six values this chassis uses (the issuer and the five endpoints B-3
  names) and ignores the rest of rauthy's document. A field nobody reads is a
  field nobody has to keep true, and every one of the six is required, so a
  document missing `jwks_uri` fails at the deserializer rather than at the
  first token. Rejected alternative: keeping the whole document, which makes
  every rauthy release a potential parse change for fields no caller wants.
- **D-8 (2026-09-07, corpus amendment; moves FR-004 to spec 031).** FR-004
  required an integration test that boots rauthy on loopback. This crate
  cannot start rauthy: the configuration file, the admin token, and the
  container the two processes share are all spec 031's territory, and B-5
  and B-6 already say so for the admin token and the cookie mode. A
  requirement that can only be discharged from another spec's territory
  belongs to that spec, so it moves to 031 as FR-005, where B-6's smoke
  test already fetched discovery through the proxy and asserted the issuer.
  Nothing is lost and no assertion is weakened; the requirement is filed
  where it can be met. With it gone, every claim in this spec is built and
  covered and `implementation` flips to `complete`. See spec 031 D-1 for
  the same decision from the receiving side. Rejected alternative: keeping
  the requirement here and holding this spec open until 031 merges, which
  blocks 022, 024, 030, and 031 itself on a spec only 031 can close.
- **D-9 (2026-09-07, corpus amendment; one callback constant).** B-1 fixed
  `redirect_uri` at `<public_url>/auth/callback`, and B-5's
  `bootstrap_client` registered exactly that string with rauthy. Spec 022 B-1
  mounts the app's callback at `<public_url>/session/callback` and states its
  reason: `/auth/*` is this spec's own raw-forwarded proxy subtree (B-2), so
  an app route inside it is a route the proxy hands straight back to rauthy,
  which has no such route. The two values cannot both be the redirect URI of
  a working cell: rauthy matches `redirect_uri` literally, so a browser-real
  login was refused, and B-1's own value was independently unusable for the
  reason B-2 gives. Spec 022's build session found this, recorded it as that
  spec's D-4, and correctly refused to amend this spec to match code it had
  just written; the reconciliation was left to a human and is made here.

  `config::CALLBACK_PATH` becomes `/session/callback` and B-1 states the new
  value. `bootstrap_client` reads `config.redirect_uri` and so registers the
  corrected URI with no further change; the eight literals asserting the old
  value in this spec's own tests (`config.rs`, `bootstrap.rs`) move with it.
  Nothing about the proxy, discovery, or the client bootstrap's mechanics
  changes: this corrects a value, not a behavior. Rejected alternative:
  leaving B-1 alone and having spec 030's composer register both URIs, which
  keeps a broken value in the corpus and defers the fix behind 030, a spec
  that is itself blocked by 022.

- **D-10 (2026-09-08, corpus amendment; the issuer's trailing slash).** B-1
  fixed `issuer` at `<public_url>/auth/v1` and B-3 holds the discovery
  document to it exactly, which is what RFC 8414 and the `iss` claim both
  want. rauthy builds its own issuer as `{scheme}://{pub_url}/auth/v1/`
  (`rauthy_config.rs:120`) and offers no setting that drops the slash, so
  `Discovery::parse` refused every document a real rauthy publishes: as the
  corpus stood, no deployment of this chassis could complete a handshake with
  the IdP it is built around. `Discovery::fetch_within` is how this spec
  reaches rauthy at boot and how spec 022 validates a session, and the same
  character refuses every token on the `iss` check spec 025 adds. Spec 025's
  third build session found it while driving that spec's AC-2 against a real
  rauthy image, recorded it as that spec's D-11, and correctly refused to
  amend this spec, whose B-1 *text* carried the wrong value rather than its
  code having drifted; the reconciliation was left to a human and is made
  here.

  `config::ISSUER_PATH` becomes `/auth/v1/` and B-1 states the new value.
  `DISCOVERY_PATH` and `CLIENTS_PATH` are independent literals and do not
  move, and `strip_suffix(ISSUER_PATH)` in `session.rs` and `resource.rs`
  still recovers the origin. The recorded discovery fixtures gain the slash
  they should always have carried, and a new test in `tests/discovery.rs`
  holds the fixture to what `ISSUER_PATH` builds: the reason this survived
  four specs is that the fixture and the constant were written slashless
  together, so every test asserted the corpus against itself rather than
  against rauthy. Spec 022's `tests/session.rs` and `tests/oidc/` built the
  same issuer from their own literals and now derive it from this spec's
  constant, which is why this spec declares `extends` edges onto both units.
  Rejected alternative: comparing modulo a trailing slash in
  `Discovery::parse`, which leaves a value in the corpus that no IdP
  publishes and softens an exact-equality check on the one field that says
  which deployment a token came from.

- **D-11 (2026-09-17, recorded by spec 037's build session under its B-4;
  where FR-005 is proven).** This spec's FR-004 moved to spec 031 FR-005 in
  D-8, and the assertion stayed written in `tests/discovery.rs` "where that
  arrangement will find it". It never found it: the test checked that
  `RAHI_TEST_RAUTHY` named an existing file, printed that booting rauthy
  needs spec 031's container, and returned, so it could not fail. Spec 037
  B-4 removed it and asks that its proof be named here. FR-005 is proven in
  `apps/hello-cell/tests/e2e.rs`, which boots the pinned rauthy release
  through the harness, logs a real user in, and reads discovery through this
  crate's proxy, and in `.github/workflows/live.yml`, which runs that test
  on every change to `crates/`, `apps/`, `docker/`, or `deploy/` with
  `RAHI_REQUIRE_RAUTHY=1`, so an absent rauthy fails the run instead of
  skipping it. Nothing this spec requires changes: the requirement moved in
  D-8, and this entry records only where the evidence now lives.
- **D-12 (2027-01-01, correctness fix; a silent JWKS endpoint, B-4).** The
  cache held its one lock while it fetched, and the fetch had no limit, so an
  endpoint that accepted the connection and sent nothing held up every token
  check, also those whose key was current. Now one fetch may take 10 seconds
  as a whole (`FETCH_LIMIT`) and is `Error::Upstream` after that. The lock
  over the key sets is held for a lookup or a swap only, and a second one
  lets one fetch run at a time. A key that is current therefore answers while
  a fetch is under way. Callers that wait for the same fetch share its
  failure instead of asking the same endpoint one after the other; the
  failure is not kept for later callers. B-4 is unchanged: a stale set is
  refreshed before it answers, and an unknown `kid` buys one refresh.
  Rejected alternative: answering from a stale set when the refresh fails,
  which would change B-4.
- **D-13 (2027-01-02, dependency maintenance; the HTTP library under
  reqwest).** hyper moves to 1.13.1, which fixes a connection reuse bug, and
  this crate names it as a dependency so that an application cannot lock an
  older one. No code here uses it directly. The cost for an application: its
  lock file takes hyper 1.13.1 or later and want 0.3.2, and an exact pin on
  an older hyper no longer resolves. The Rust version does not change.

## 8. Status

- **2026-09-07 (build session).** `implementation` stays `in-progress`:
  FR-004's integration run is written as a skip in both directions, not only
  when `RAHI_TEST_RAUTHY` is unset. Booting rauthy from a test needs what
  spec 031 builds and this spec does not own: rauthy's configuration file,
  its admin API key, and the key set under `/data/keys` that B-5's
  `admin_token` comes from. The skip says so where a reader will find it
  (`tests/discovery.rs`). Everything else in this spec is built and covered:
  B-1 through B-3 and B-5 through B-6 by unit tests, FR-001 by five proxy
  tests against a real loopback listener, FR-002 by the recorded documents,
  FR-003 by a key set that rotates under a held clock, and AC-1 passes with
  the integration run skipped, which is what AC-1 says it must do. What
  remains is FR-004's boot, and it is a human's call whether it lands here
  after spec 031 or moves into 031's own territory: writing it now would mean
  writing a container arrangement no session can execute.

- **2026-09-07 (corpus amendment).** That call was made: FR-004 moves into
  spec 031 as its FR-005 (D-8 here, D-1 there). Every remaining claim in
  this spec is built and covered, the index records no unresolved unit
  against it, and `implementation` is `complete`. The skip in
  `tests/discovery.rs` stays and now names 031 as the spec that closes it.
  This unblocks 022, and behind it 024, 030, and 031.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --test proxy
cargo test -p rahi-idp --locked --test discovery
cargo test -p rahi-idp --locked --lib jwks
```
