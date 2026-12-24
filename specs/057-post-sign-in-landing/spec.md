---
id: "057-post-sign-in-landing"
title: "Land a completed sign-in on a page the cell serves: a declared landing path and a validated same-origin return-to"
status: approved
kind: kernel
domain: identity
created: "2026-12-12"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "022-session-and-principal"
  - "030-operational-verbs"
summary: >
  The session callback (022 B-1) ends every successful sign-in with a 303 to
  the bare public origin, so the browser lands on `/`. A cell that serves
  nothing at `/` (the 0.10.0 roll of cell.statecraft.ing) turns a successful
  sign-in into a 404. This spec lets a cell declare where a completed
  sign-in lands, through a defaulted `Cell::landing` hook validated at boot,
  and lets the login start carry a `return_to` path that is validated as a
  same-origin path, sealed in the login cookie, and honored by the callback
  in place of the landing. A `return_to` that fails validation falls back to
  the landing and never becomes a redirect off the origin.
extends:
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/src/login.rs", nature: amending }
  - { spec: "022-session-and-principal", unit: "crates/rahi-idp/src/session.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/cell.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
establishes:
  - "crates/rahi-idp/tests/landing.rs"
---

# 057: Land a completed sign-in on a page the cell serves

## 1. Purpose

Spec 022 B-1 says the callback "establishes the session" and is silent on
where the browser goes next. The build answered with `sessions.origin()`,
so every sign-in ends at `/`. That is right for a cell whose static slot
(020 B-7) is mounted at the root, which falls back to `index.html` for any
path, and is why the reference cell (034) never showed the defect. It is
wrong for a cell whose pages live under a prefix, or that serves only an
API and an operator surface: statecraft-39 reported that on the 0.10.0 roll
of `cell.statecraft.ing` a successful sign-in landed on a 404.

Two facts decide the shape. Only the cell knows which of its paths is a
page a person should arrive on, so the default must be declared by the
cell, not guessed by the chassis. And a person who starts a sign-in from a
deep page expects to return to it, which is a return-to carried through the
login. A return-to is also the textbook open redirect, so it is accepted
only as a path on this origin, and it rides inside the sealed login cookie
(022 B-1) so the callback never trusts a value from its own query string.

## 2. Territory

- `crates/rahi-idp/src/login.rs` (022): `GET /session/login` reads an
  optional `return_to` query parameter, the login cookie's `LoginState`
  carries the validated value, and the callback redirects to it or to the
  landing.
- `crates/rahi-idp/src/session.rs` (022): `Sessions` holds the landing
  path, set through a builder method that validates it.
- `crates/rahi-cli/src/cell.rs` (030): a defaulted `Cell::landing` hook.
- `crates/rahi-cli/src/serve.rs` (030): `serve` passes the hook's value to
  `Sessions`.
- `crates/rahi-idp/tests/landing.rs` (new): the acceptance tests, over the
  loopback stub IdP the 022 tests already use.

## 3. Behavior

- **B-1 (declared landing).** `Cell::landing() -> &'static str` names the
  path a completed sign-in lands on when no return-to applies. Its default
  is `"/"`, so a cell that does not override it behaves exactly as before
  this spec. `serve` passes it to `Sessions` before the session routes are
  mounted.
- **B-2 (landing is validated at boot).** `Sessions` MUST refuse a landing
  that is not a same-origin path (B-4) with `Error::Config` naming the
  value, so a misdeclared landing stops the boot rather than surfacing as a
  bad redirect after somebody signs in. The redirect target is the public
  origin joined with the landing path.
- **B-3 (return-to at login start).** `GET /session/login` MAY carry
  `return_to=<path>`. When the value passes B-4, it is stored in
  `LoginState` and sealed in the login cookie with the rest of the login
  (022 B-1). When it is absent or fails B-4, `LoginState` carries none and
  the login proceeds unchanged; a failed value never refuses the login.
- **B-4 (same-origin path).** The value judged is the `return_to`
  parameter as the query string delivers it, after the one
  form-urlencoded decoding every query parameter undergoes; call that the
  raw form. The check decodes the raw form's percent-escapes exactly once
  into a decoded form, used only to judge and never to answer, and never
  decodes a second time. A value is a same-origin path when all of these
  hold:
  - the raw form is at most 2048 bytes and begins with exactly one `/`;
  - every `%` in the raw form starts a well-formed escape (`%` and two hex
    digits), or the value is refused;
  - neither form contains a control character (C0 `0x00` to `0x1F`, or
    `0x7F`), whitespace, or `\`, so `%0D`, `%0A`, `%00`, and `%09` are
    refused as surely as the bytes themselves;
  - neither form begins with `//` or `/\`;
  - the raw form parses as a relative reference with no scheme and no
    authority;
  - the decoded path has no `.` or `..` segment;
  - the decoded path, taken without its query and fragment, is neither
    `/session` nor `/auth` and does not begin with `/session/` or
    `/auth/`. This keeps the browser out of the session routes (a loop
    through the login) and out of rauthy's raw prefix, whether the value
    names the prefix bare, with a trailing slash, with a query,
    percent-encoded, or behind a dot segment a browser would remove.

  A query and a fragment are otherwise allowed. One function in
  `rahi-idp` decides this for both B-2 and B-3.
- **B-5 (callback target).** On success the callback MUST answer 303 to
  the origin joined with the sealed return-to when the login cookie holds
  one, otherwise with the landing. The value sealed is the raw form that
  passed B-4, byte for byte, still percent-encoded; `Location` is the
  origin concatenated with exactly those bytes, and no decoded form is
  ever sealed or written to a header. The target is never read from the
  callback's query or from any header. The callback's failure answers
  (022 B-1) are unchanged.
- **B-6 (cookies in flight).** A login cookie sealed before this spec,
  which has no return-to field, MUST still open and complete, landing on
  the landing path, so a sign-in that straddles an upgrade is not refused.

## 4. Functional requirements

- **FR-001.** The same-origin check is a pure function over a `&str` with
  no I/O, unit tested with at least these accepted: `/`, `/app/`,
  `/app?x=1#y`, and `/app/%250D%250A`, which decodes once to the inert text
  `/app/%0D%0A` and is answered unchanged as `<origin>/app/%250D%250A`;
  and these refused: `//evil.example`, `/\evil.example`,
  `/%2F%2Fevil.example`, `/%5Cevil.example`, `https://evil.example/`,
  `evil`, `""`, a value with a space, a value with a control character,
  `/app%0D%0A`, `/app%0d%0aSet-Cookie:x=1`, `/app%00`, `/app%09`,
  `/app%zz`, `/app%4`, `/session`, `/session?x=1`, `/session/login`,
  `/auth`, `/auth/v1/`, `/%73ession/login`, `/./session/login`,
  `/app/../auth`, and a 2049-byte path.
- **FR-002.** `Sessions` exposes the landing through a builder in the
  style of `with_login_ttl`, returning `Result` so B-2's refusal is typed.
- **FR-003.** `LoginState`'s return-to field deserializes as absent when
  the sealed payload lacks it (B-6).
- **FR-004.** The end-to-end tests run the real `session_router` against
  the loopback stub IdP, so the redirect under test is the one a browser
  would follow.

## 5. Acceptance criteria

- **AC-1.** With a cell landing of `/app/`, a completed sign-in started
  without `return_to` answers 303 with `Location: <origin>/app/`.
- **AC-2.** A sign-in started with `return_to=/app/notes?id=7` answers 303
  to `<origin>/app/notes?id=7`.
- **AC-3.** A sign-in started with each refused value of FR-001 completes
  and lands on the landing path; no answer of the login or the callback
  carries a `Location` off the origin.
- **AC-4.** `Sessions` with a landing of `//evil.example` or `/session/x`
  is refused with `Error::Config`.
- **AC-5.** A cell that does not override `Cell::landing` lands on `/`, as
  before (B-1); a login cookie sealed without a return-to completes (B-6).
- **AC-6.** `cargo test -p rahi-idp --locked` and
  `cargo test -p rahi-cli --locked` pass.

## 6. Out of scope

- The post-logout destination. Logout (022 B-7) sends the browser to
  rauthy's end-session endpoint with `post_logout_redirect_uri` set to the
  origin, a value registered with rauthy at client bootstrap (021 B-5).
  Moving it means changing a registered value on existing clients, which
  is its own spec.
- Redirecting an anonymous browser request to the login. An unauthenticated
  page request is answered by the edge (020, 024, 051) and this spec does
  not change that answer; a cell's page links to
  `/session/login?return_to=...` itself.
- Checking that the landing is a route the cell actually serves. The static
  slot's index fallback (020 B-7) and nested routers make that undecidable
  from the exposure table (024 B-3), so the declaration is the cell's
  responsibility.

## 7. Resolved decisions

- **D-1 (2026-12-12, drafting session).** Both a declared landing and a
  return-to, not one of them. The landing alone fixes the reported 404 but
  drops a deep link; a return-to alone still needs a default for the plain
  sign-in button. Alternative rejected: a manifest key for the landing. The
  manifest (015) declares the capability ceiling and is hashed into the
  chain's genesis, and where a browser lands grants nothing, so it belongs
  on the `Cell` trait beside `static_dir`, not in the manifest.
- **D-2 (2026-12-12, drafting session).** A failed `return_to` falls back
  to the landing rather than refusing the login with 400. The value comes
  from a link the person did not write, and refusing would turn a crafted
  link into a broken sign-in; falling back makes the crafted link inert.
  The boot-time landing, which the cell's own author wrote, is refused
  instead (B-2), because a wrong value there is a defect to fix, not input
  to tolerate.
- **D-3 (2026-12-12, drafting session).** The return-to is carried in the
  sealed login cookie, not in the OAuth `state` parameter and not in a
  second cookie. The login cookie is already sealed under the session key
  and cleared on every callback outcome (022 B-1), so the value inherits
  its integrity and lifetime with no new secret and no new cookie. What is
  sealed is the validated raw form, byte for byte (B-5): decoding is a
  judging step only, so the bytes that reach `Location` are the bytes B-4
  approved, and an escape that decodes to a control character can never
  reach a header.
- **D-4 (2026-12-14, owner ratification).** On the owner's instruction
  "Proceed with all supervisor recommendations", given after reviewing the
  morning decision table, this spec moves from `draft` to `approved`, and
  the `extends` edges held in a frontmatter comment while it was draft
  (so the ratification check froze no approved file) are restored in this
  same change, before any code is written (Constitution III). The
  approval itself is the owner's `statecraft-review-exception` approval on
  this change's run; this entry records the instruction, it does not
  substitute for that approval.
- **D-5 (2026-12-17, build session).** B-4's "parses as a relative
  reference with no scheme and no authority" is judged against the RFC 3986
  grammar, not a WHATWG URL parser: after the leading `/` (and not `//`)
  rules, the raw form may hold only `pchar` and `/` in its path, those and
  `?` in its query and fragment, and at most one `#`. A non-ASCII character
  is therefore refused, so every byte that reaches `Location` is ASCII.
  Alternative rejected: the `url` crate's parser, which accepts and
  silently re-encodes what the grammar refuses, so the bytes answered would
  not be the bytes judged (D-3).
- **D-6 (2026-12-17, build session).** A login start whose query names
  `return_to` more than once carries none and lands on the landing, rather
  than honoring the first or the last. The query is read raw, not through a
  typed extractor, so no shape of it can refuse the login (B-3). Alternative
  rejected: first-wins, which makes the answer depend on how a proxy or
  browser orders duplicates.
- **D-7 (2026-12-17, build session).** `serve` judges `Cell::landing` with
  the same function before the identity composition starts, so a
  misdeclared landing stops the boot even in a composition without rauthy
  (B-2); `Sessions::with_landing` judges it again where it is applied. The
  callback also re-judges the sealed return-to before answering, falling
  back to the landing, at the cost of a few byte comparisons. With the
  default landing the callback now answers `<origin>/` where it answered
  the bare `<origin>` before; a browser resolves both to the same page,
  which is what B-1 and AC-5 mean by "as before".
- **D-8 (2026-12-23, test added; no behaviour change).** B-2 and B-4 are
  the open-redirect guard, so `same_origin_path` gained a property test: a
  hand-rolled xorshift64 generator (the tree pins no proptest dependency)
  draws short strings from the dangerous alphabet (slashes, backslashes,
  percent escapes one and two levels deep, control bytes, dots, a colon,
  query and fragment marks), together with a curated list of known redirect
  vectors, and asserts that every value the function accepts, joined onto a
  concrete origin by the `url` crate, resolves to the same origin. The `url`
  crate, not this spec's own reasoning, is the oracle. The test sits in
  `login.rs`'s inline `mod tests`, beside the function. It could equally
  live in `tests/landing.rs`: `same_origin_path` is `pub` and an integration
  test can name the `url` dependency (both verified by compiling a probe),
  so placing it inline is locality, not necessity. Nothing the spec requires
  changes.

## Verification

```verify:cli
cargo test -p rahi-idp --locked
cargo test -p rahi-idp --locked --test landing
cargo test -p rahi-cli --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
