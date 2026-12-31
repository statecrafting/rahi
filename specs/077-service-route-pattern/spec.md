---
id: "077-service-route-pattern"
title: "One route with an id in its path can be declared service-callable, by method and pattern, without opening the prefix around it"
status: approved
kind: feature
domain: identity
created: "2026-12-31"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "025-api-tokens-and-resource-server"
  - "030-operational-verbs"
  - "051-anonymous-bearer-challenge"
  - "074-service-client-tokens"
summary: >
  A cell declares where a client credentials token is accepted by a path
  prefix or by one exact path (spec 025 B-4, D-14). A route with an id in its
  path fits neither: the exact form cannot name it, and the prefix opens every
  route beside it. This spec adds a third form, one method and one route
  pattern in which one segment stands for an id. The declaration decides only
  for a request the router has matched to that very route. Existing
  declarations keep their meaning.
extends:
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/bearer.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
establishes:
  - "crates/rahi-idp/src/route_pattern.rs"
  - "crates/rahi-cli/tests/service_route_pattern.rs"
---

# 077: Service route pattern

## 1. Purpose

Spec 025 B-4 admits a client credentials token only on a route a spec has
marked service-callable. `BearerRoutes` has two marks: `service_route` covers a
prefix and everything below it, and `service_route_exact` covers one path. A
cell that wants a service to call `POST /api/things/{id}/parts` can use neither.
The exact form has no id to name, and `service_route("/api/things")` opens every
route under it, for every method.

This spec adds the smallest form that fits: one method, and one pattern with one
id segment.

## 2. Territory

`BearerRoutes` in `crates/rahi-idp/src/bearer.rs` gains one declaration and one
check; the pattern is a type of its own in `route_pattern.rs`. `serve` runs the
check (`crates/rahi-cli/src/serve.rs`). No new dependency, no manifest field, no
environment variable.

## 3. Behavior

- **B-1 (the declaration).** `BearerRoutes::service_route_pattern(method,
  pattern)` declares one route, for example
  `service_route_pattern(Method::POST, "/api/things/{id}/parts")`. On that route
  a person's token or a client credentials token is accepted, as under
  `service_route`. It opens nothing else.
- **B-2 (when it decides).** The declaration decides for a request only when all
  three hold:
  1. the request's method is the declared one. `HEAD` counts as `GET`, because
     axum answers it with the `GET` handler;
  2. the request's path matches the pattern under B-3;
  3. the route axum matched is the declared one: its `MatchedPath` equals the
     pattern segment by segment, whatever the id is called.

  When one does not hold, or there is no `MatchedPath`, this declaration does
  not exist for the request and the others decide. A path the router gives to
  another route, such as a fixed route `/api/things/special/parts` beside the
  pattern, is therefore never opened by it.
- **B-3 (how a path matches).** The comparison is on the path as it arrived,
  without decoding or normalising. Every fixed segment is equal byte for byte.
  The id is one whole segment of one or more unreserved characters (`A-Z a-z
  0-9 - . _ ~`, RFC 3986), and is neither `.` nor `..`. So the pattern does not
  match an empty id (`/api/things//parts`), a dot segment, a segment with a
  percent sign, a trailing slash, or a doubled slash anywhere.
- **B-4 (which declaration wins).** Where several cover one request: the exact
  path first, then the pattern, then the longest prefix. A person's prefix
  around the pattern keeps the rest of the subtree closed to a service, and a
  longer person's prefix does not close the declared route. Two patterns never
  compete, because condition 3 of B-2 holds for at most one shape. Declaring the
  same method and shape twice is one declaration.
- **B-5 (an invalid pattern).** A pattern is valid when it starts with `/`, has
  no empty segment, has exactly one segment of the form `{name}` with a name of
  letters, digits and `_`, and every other segment is made of unreserved
  characters and is neither `.` nor `..`. A wildcard, a second id and a segment
  that is only partly an id are invalid. `serve` refuses to start on an invalid
  one, before it listens, with `Error::Config` (exit 3) naming the pattern and
  the reason. A composition that does not use `serve` calls the same check,
  `BearerRoutes::check`. Unchecked, an invalid pattern matches nothing.
- **B-6 (the CSRF exemption).** `is_bearer_route(path)` is also true for a path
  that matches a declared pattern under B-3. It sees no method and no route, so
  it can be true where B-2 is not. That grants nothing: the exemption applies
  only to a request without a session cookie (051 B-1), and such a request is
  still not authenticated (051 B-4).
- **B-7 (what does not change).** `route`, `service_route` and
  `service_route_exact` keep their meaning, and `BearerRoutes::covers(path)`
  answers from these three alone. A service token refused on a covered path is
  still `403` with a ledgered decision (025 B-4). A client that registered
  itself is still refused everywhere (074 B-2). Limits, the challenge and the
  cookie rule apply on the declared route as on any other bearer route.

## 4. Functional requirements

- **FR-001.** The pattern's parsing and matching are pure functions, tested
  without a server.
- **FR-002.** The gate reads `MatchedPath` from the request. It is there because
  `with_bearer` layers the whole router (025 B-11); inside a `nest_service` or a
  fallback service it is not, and the pattern then decides nothing.
- **FR-003.** The documentation of the new method shows the surrounding
  `route` prefix, says that a pattern no mounted route has is never used and is
  not reported, and says which ids B-3 leaves out.

## 5. Acceptance criteria

- **AC-1.** Unit tests hold a table of paths for B-3 and a table of patterns for
  B-5, one row for each case named there, and the order of B-4.
- **AC-2.** In a router with a person's prefix around it, a service token is
  admitted on the declared route, and refused `403` with a ledgered decision on:
  another method of that route, the fixed sibling route, the route above it, a
  route below it, and the declared route with an empty id, with `..`, with
  `%2e%2e` and with `a%2Fb`. A person's token reaches each of these that has a
  handler, as before. With no prefix declared around the pattern, each of
  these requests is answered as on an undeclared path (025 B-11), for either
  token.
- **AC-3.** The same admission and the refusal on the fixed sibling hold through
  the router `serve` composes, for a route mounted by `merge` and for one
  mounted by `nest`, so `MatchedPath` reaches the gate there.
- **AC-4.** `serve` on a cell with an invalid pattern exits 3, names it, and
  never listens.
- **AC-5.** A request with a session cookie, on a path that only a pattern has
  the form of, is still held to the CSRF check (B-6).
- **AC-6.** Every existing test of `BearerRoutes` passes unchanged.

## 6. Out of scope

- A pattern for a person's token only: `route` covers that.
- More than one id in a pattern, and wildcards (D-3).
- A list of the mounted routes, which axum does not offer, and so a warning for
  a pattern that matches none of them.
- A limit on which service client may call which route.

## 7. Resolved decisions

- **D-1 (2026-12-31, decided by the owner; the method belongs to the
  declaration).** The two older forms have no method. This one opens a single
  route inside a subtree that stays closed, and in axum a route is a method and
  a path. Without the method, a handler added later on the same path would be
  open to services without anybody deciding it. Rejected: no method, for
  symmetry with the older forms. A cell that wants two methods declares two.
- **D-2 (2026-12-31, decided by the owner; the id is limited to unreserved
  characters).** axum itself is wider: measured with 0.8.9, `{id}` also matches
  an empty segment, `..` and `a%2Fb`, and the handler receives them decoded as
  an empty text, `..` and `a/b`. A service has no need of these, and a handler
  that uses the id in a path or a key should not meet them first from a machine.
  The usual ids (UUID, ULID, number, slug) all fit. Widening the set later breaks
  nobody; narrowing it would. Rejected: everything axum matches.
- **D-3 (2026-12-31, decided by the owner; exactly one id).** It is the case
  that exists. A second id can be allowed later without changing a declaration.
- **D-4 (2026-12-31, drafted; the router's own match is required).** Comparing
  the path alone would also cover a fixed sibling route, which axum prefers over
  the pattern. axum gives the matched route to a layer around the router
  (measured on nested and merged routes), so the declaration asks for it. When
  it is missing, the answer is the closed one. Rejected: listing exceptions by
  hand, which nobody would keep up to date.
- **D-5 (2026-12-31, drafted; refuse at boot, not in the builder).** The builder
  methods return `Self` and cannot fail. A panic there would be axum's way, but
  `serve` has an exit code and a sentence for a wrong declaration (057 B-2 does
  the same for the landing). Rejected: a panic; a warning that leaves the route
  silently closed.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --lib
cargo test -p rahi-idp --locked --test bearer
cargo test -p rahi-cli --locked --test service_route_pattern
cargo clippy -p rahi-idp -p rahi-cli --all-targets --locked -- -D warnings
```
