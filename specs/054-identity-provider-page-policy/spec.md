---
id: "054-identity-provider-page-policy"
title: "Identity provider page policy: an answer from the identity provider's proxy mount keeps the Content-Security-Policy the provider sent, with the edge's frame-ancestors 'none' enforced beside it, so rauthy's pages run their own inline script; every other answer keeps the fixed floor"
status: approved
kind: feature
domain: edge
created: "2026-12-05"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "020-edge-server"
  - "021-idp-proxy-and-discovery"
  - "030-operational-verbs"
  - "034-hello-cell"
summary: >
  Spec 020 B-3 sets one Content-Security-Policy, default-src 'self';
  frame-ancestors 'none', on every answer and overwrites whatever the inner
  service sent (FR-003). The rauthy proxy (021 B-2) is inside that layer, so
  rauthy's own pages lose their policy and gain one that refuses their inline
  script and style: the admin UI, the account page, the device page and the
  OIDC login page all render blank, and nobody can sign in through a browser
  on a deployed cell. This spec lets the composer mount the proxy as the
  identity provider's, the edge marks that mount's answers with a type no
  other crate can construct, and such an answer keeps the policy the provider
  sent with the edge's frame-ancestors 'none' appended as a further policy.
  An app route that sets its own policy is overwritten exactly as before.
extends:
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/middleware/security_headers.rs", nature: amending }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/src/router.rs", nature: additive }
  - { spec: "020-edge-server", unit: "crates/rahi-edge/tests/middleware.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: amending }
  - { spec: "034-hello-cell", unit: "apps/hello-cell/tests/e2e.rs", nature: additive }
references:
  - { unit: { kind: file, path: "crates/rahi-idp/src/proxy.rs" }, role: context }
  - { unit: { kind: file, path: "docker/Dockerfile" }, role: context }
---

# 054: Identity provider page policy

## 1. Purpose

Spec 020 B-3 fixes the security headers of every answer, and its layer
inserts rather than fills in, so the set is "a floor the app cannot lower"
(`security_headers.rs`'s module comment). Spec 021 B-2 forwards `/auth/*` to
rauthy raw and returns rauthy's headers unchanged, and the composer mounts
that proxy inside the edge, under the header layer. The two together replace
rauthy's `Content-Security-Policy` with the edge's `default-src 'self';
frame-ancestors 'none'` on every rauthy answer.

rauthy's pages are prerendered SvelteKit pages, each with one inline
`<script>` and inline style. A browser enforces every policy a page is under,
and `default-src 'self'` with no `script-src` admits no inline script, so the
browser refuses it ("Refused to execute a script because its hash, its
nonce, or 'unsafe-inline' appears in neither the script-src directive nor the
default-src directive") and the page renders blank. Measured on 2026-12-05
against a deployed cell: `/auth/v1/admin` answers with exactly the edge's
policy and an inline script. The admin UI, the account page, the device-code
verification page and the login page reached from `/auth/v1/oidc/authorize`
are all affected, so no person can sign in through a browser on a deployed
cell.

Nothing in the suite saw it. Spec 022 AC-2 asks for "a browser-real login
through the proxy", and 034's end-to-end test discharges it with the
harness's `rauthy::login`, which drives rauthy's JSON endpoints and never
renders a page, so no policy was ever evaluated against one.

## 2. Territory

- `crates/rahi-edge/src/middleware/security_headers.rs` (020's): a
  crate-private marker type, the function that puts it on a response, and
  the policy rule of B-2 in `apply`.
- `crates/rahi-edge/src/router.rs` (020's): `EdgeBuilder::mount_identity_provider`.
- `crates/rahi-edge/tests/middleware.rs` (020's): FR-002's three cases and
  the exposure row.
- `crates/rahi-cli/src/serve.rs` (030's): the composer mounts the proxy with
  the new method in place of `mount("/", ..)` plus its `Proxy` exposure row.
- `apps/hello-cell/tests/e2e.rs` (034's): AC-2's live page check and the
  unit test of its CSP reader.

`crates/rahi-idp/src/proxy.rs` does not change: the proxy still relays
rauthy's answer raw (021 B-2), and 020 AC-2 keeps `rahi-idp` out of
`rahi-edge`'s tree, so the marking cannot live in the proxy.

## 3. Behavior

- **B-1 (the provider's mount is declared, and marked by the edge).**
  `EdgeBuilder::mount_identity_provider(path, router)` mounts `router` at the
  root, as the proxy's full paths have always been mounted, and records
  `path` in the exposure table as `Proxy`. The edge wraps that router's
  routes, and only its matched routes, in a layer that marks each answer
  with a marker type private to `rahi-edge`. No other crate, handler, header,
  path or route class can produce the mark. The composer (`serve`) mounts
  rauthy's proxy with this method and with nothing else.
- **B-2 (the provider's policy stands, and framing stays forbidden).** On a
  marked answer that carries at least one `Content-Security-Policy` value,
  the header layer MUST keep every value the provider sent, unchanged and in
  order, and MUST append `frame-ancestors 'none'` as a further value. A
  browser enforces each policy, so framing is refused whatever the provider
  sent. A marked answer with no policy gets 020 B-3's policy, as does every
  answer the edge produces itself under the provider's subtree (a limiter or
  CSRF refusal, the router's 404). The proxy's own `502`, when rauthy cannot
  be reached, is marked but carries no policy, so it gets the floor too.
- **B-3 (the floor is otherwise unchanged).** Every answer that is not
  marked gets 020 B-3's policy by overwrite, exactly as before, including an
  app handler's answer that set its own policy and an answer from a router
  mounted with `mount` even when it serves the same paths. On every answer,
  marked or not, `X-Content-Type-Options`, `Referrer-Policy`,
  `Permissions-Policy` and `Strict-Transport-Security` are set or removed as
  020 B-3 says, by overwrite.
- **B-4 (the provider's policy is not judged).** The edge does not parse,
  filter or tighten the provider's policy beyond B-2's appended value (D-2).

## 4. Functional requirements

- **FR-001.** `security_headers::PROVIDER_FRAME_POLICY` is the appended
  value, `frame-ancestors 'none'`.
- **FR-002.** `crates/rahi-edge/tests/middleware.rs` asserts: a provider
  answer carrying the pinned rauthy's header policy keeps it and its policy
  values end with `frame-ancestors 'none'`, with the rest of the floor set;
  an app answer that sets its own policy, in a router that also mounts the
  provider, carries only the floor's policy, and so does the provider
  stand-in when mounted with `mount`; a provider answer with no policy and
  the router's 404 under the provider's subtree carry only the floor's
  policy; the exposure table names the provider's path as `Proxy`.
- **FR-003.** `apps/hello-cell/tests/e2e.rs`, with a rauthy present, fetches
  `/auth/v1/admin`, `/auth/v1/account` and the authorize URL the cell's
  `/session/login` redirects to, through the cell, and asserts for each that
  one header policy is `frame-ancestors 'none'`, that the page has at least
  one inline script, and that every policy the page is under (each header
  value and each `<meta http-equiv>` policy) admits each inline script, by
  its sha256 hash source or by `'unsafe-inline'` with no hash or nonce beside
  it or by the absence of `script-src` and `default-src`, and admits the
  page's inline style the same way. A unit test in the same file proves that
  reader against a page of the measured shape and against the floor, which
  it must refuse, without a rauthy.

## 5. Acceptance criteria

- **AC-1.** `cargo test -p rahi-edge --locked --test middleware` passes,
  including FR-002's cases.
- **AC-2.** `cargo test -p hello-cell --locked --test e2e` passes with
  `RAHI_TEST_RAUTHY` naming the pinned rauthy and `RAHI_REQUIRE_RAUTHY=1`,
  which is the `live` workflow's run (spec 037 B-5), including FR-003's page
  check. Without a rauthy the unit test of FR-003 runs and the page check is
  reported skipped with the rest of the rauthy-gated path.
- **AC-3 (consumer check, never `verify:cli`).** On a cell built from the
  release carrying this spec, a browser renders `/auth/v1/admin` and the
  login page reached from `/auth/v1/oidc/authorize`, with no CSP violation
  in its console, and a person completes a login. Recorded in the Status
  section with the cell, the release and the browser.

## 6. Out of scope

The other floor headers on rauthy's answers: they stay overwritten (B-3),
including `Referrer-Policy`, where rauthy sends the stricter `no-referrer`
and the edge's `strict-origin-when-cross-origin` replaces it; rauthy's
`X-Frame-Options: DENY` passes through as before. A policy for app pages
that need inline code: an app that wants one is a separate decision about
the floor, not this spec. Upstream rauthy changes.

## 7. Resolved decisions

- **D-1 (2026-12-05; what the pinned rauthy sends, measured).** The pinned
  image (`docker/Dockerfile`, rauthy-patched `0.36.2-patched.3`, by digest)
  was run locally and `/auth/v1/admin`, `/auth/v1/account`,
  `/auth/v1/device` and `/auth/v1/oidc/authorize` were fetched from it
  directly. Each answered `200` with exactly one policy header,
  `frame-ancestors 'none'; object-src 'none';`, set by rauthy's actix
  `DefaultHeaders` (upstream `src/bin/src/server.rs` at `v0.36.2`, which adds
  a header only when the handler did not). Scripts and styles are governed by
  a `<meta http-equiv="content-security-policy">` that SvelteKit's `kit.csp`
  writes into each prerendered page (upstream `frontend/svelte.config.js`):
  `default-src 'none'; connect-src 'self'; img-src 'self'; script-src 'self'
  'wasm-unsafe-eval' 'sha256-...'; style-src 'self' 'unsafe-inline'`, and the
  sha256 of each page's one inline script matched the hash source in its own
  meta policy on all four pages. The pages are cached per language with no
  per-request nonce (upstream `src/data/src/html/mod.rs`). So rauthy's header
  policy forbids framing and plugins and leaves scripts to the meta policy;
  the edge's header policy is what refuses the script.
- **D-2 (2026-12-05; why the provider's policy is kept and not checked).**
  rauthy is the pinned, co-deployed identity provider, and 021 B-2 already
  relays every other header it sends unexamined, on the reasoning that a
  second opinion about rauthy's own surface is a place for the two answers to
  differ (constitution VII). A check would have to judge a header policy
  that, by D-1, deliberately says nothing about scripts, so any rule strict
  enough to mean something (requiring `script-src`, refusing a policy without
  `default-src`) refuses rauthy's real answer; and a check that followed the
  page's meta policy would mean parsing HTML in the header layer. What the
  floor must not lose on these pages is framing, and B-2 keeps that by
  enforcement rather than by inspection: the appended policy is honoured
  whatever the provider sent. Rejected: replacing the floor on provider
  answers with a fixed policy that admits rauthy (its hashes change with
  every rauthy build, and `'unsafe-inline'` would be looser than rauthy
  itself); merging the edge's directives into the provider's string (a
  parser for a value the browser already combines correctly); dropping the
  edge's policy on provider answers altogether (it would leave framing to
  rauthy's goodwill).
- **D-3 (2026-12-05; why the mark is a private type set on the mount, not a
  path or a header).** The header layer could recognise `/auth/` by path, but
  any route an app or a later spec put under that prefix would then lower
  its own floor, and the edge would be restating 021's prefix, which 020
  AC-2 keeps it from importing. A response header as the mark could be set
  by any handler. A response extension of a type private to `rahi-edge`,
  inserted only by a layer the edge itself applies to the mount the composer
  declared, can be produced by nothing else; `route_layer` keeps it off the
  mount's fallback, so a 404 merged in from that router is not marked. The
  one party that can declare a provider mount is whoever composes the edge,
  which already decides every route and layer the cell has; for a shipped
  cell that is `serve`, which declares rauthy's proxy only.
- **D-4 (2026-12-05; the draft carries its edges).** This spec makes no
  file of its own, so its `extends` edges on the five units of section 2 are
  its only territory, and a draft with none is refused by lint (L-001). It
  is drafted with them, unlike 050 D-2 and 053 D-14, whose drafts each
  establish a file of their own: while it is `draft` the ratification gate
  refuses any other change to those five units, and no other open change
  touches them. Ratification is the owner's act, in its own change, before
  the change that implements this spec.
- **D-5 (2026-12-05; AC-2 runs where a rauthy runs).** The harness spawns
  the rauthy binary per instance, and the pinned build is a Linux binary, so
  FR-003's page check runs in the `live` workflow, which every pull request
  touching `crates/` or `apps/` triggers. Locally on macOS the check is
  skipped with the rest of the rauthy-gated path; D-1's measurement and
  FR-003's unit test stand in for it until that run.

## Status

- **2026-12-12 (complete; AC-2 and AC-3 recorded by a maintenance
  session).**
  **AC-2.** The `live` workflow's scheduled run 48862129744 (2026-12-11,
  `main` at `b2ae271`, which contains this spec's change `63a3e2d`) ran the
  whole suite with `RAHI_REQUIRE_RAUTHY=1` against the pinned rauthy.
  `hello-cell`'s `tests/e2e.rs` passed both its tests,
  `the_inline_check_reads_a_page_as_a_browser_does` and
  `the_cell_end_to_end`, in 38.79 s. The second carries FR-003's page
  check on its rauthy path, which that variable makes a failure to skip.
  **AC-3, the browser.** The published reference image
  `ghcr.io/statecrafting/rahi-hello-cell@sha256:7df290dfa4e7537e1f8a8e2bb48fce0c9b1da99c6f8da6c4d1264dd6f9fc88f4`
  (tag `0.10.2`, `rahi --version` answering `rahi 0.10.2`; this spec is in
  every tag from `v0.10.0`) ran on a fresh volume at
  `http://localhost:18080`. Google Chrome 158.0.8127.109 (headless, fresh
  profile, driven by `puppeteer-core` 26.1.0) listened for
  `securitypolicyviolation` events and console messages. It loaded
  `/auth/v1/admin`, which with no session rauthy renders as its own login
  ("Login: Rauthy"), and then the login page reached from `/session/login`
  through `/auth/v1/oidc/authorize` ("Login: hello-cell"). Both answered
  `200` under `frame-ancestors 'none'; object-src 'none';, frame-ancestors
  'none'`. Neither raised a violation event or a CSP console message.
  rauthy's two-step password login then completed for a throwaway user
  created on that cell (its first `POST` answers `400 PasswordRequired` by
  design, before the password field shows). The browser came back to
  `http://localhost:18080/` holding the `session` cookie, and `GET
  /api/notes` from the page answered `200`.
  **AC-3, the person.** A person completing a login, and using rauthy's
  admin pages, on a cell of a release carrying this spec is recorded in
  statecrafting/statecraft: section 7 of
  `docs/acceptance/2026-12-12-rahi-0.10.0-roll.md` (squash commit
  `10d3269`). On `https://cell.statecraft.ing` on rahi 0.10.0, the owner
  signed in, and its "Sign-in finding" is what spec 057 now addresses. The
  owner also deleted a temporary user, which is done from rauthy's admin
  panel. That record does not read the browser console, so the console
  half of AC-3 rests on the headless run above.
  **Found on the way, not this spec's.** On the same run, `hello-cell`'s
  own page `/` raised one violation: its inline `<style>` (`web/index.html`
  line 7) is refused by the edge's default `default-src 'self'`, so the
  reference page renders unstyled. That page is spec 034's and the policy
  is 020's; it is reported for its own change and does not bear on
  rauthy's pages. With AC-1, AC-2 and AC-3 recorded, `implementation`
  flips to `complete`.
- **2026-12-05 (in-progress).** AC-1 passes locally. FR-003's unit test
  passes locally, and the e2e runs with its rauthy path skipped (no Linux
  rauthy on the build host, D-5). AC-2 waits on the `live` workflow's run on
  the pull request, and AC-3 on a release and a browser login on a deployed
  cell; the flip to `complete` follows AC-3's recorded run.

## Verification

```verify:cli
cargo test -p rahi-edge --locked --test middleware
cargo test -p hello-cell --locked --test e2e
```
