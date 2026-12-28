---
id: "074-service-client-tokens"
title: "A service client's token names the client, and a service client is one an administrator created"
status: approved
kind: feature
domain: identity
created: "2026-12-27"
authors: ["Bartek Kus"]
implementation: complete
risk: high
wave: 3
depends_on:
  - "025-api-tokens-and-resource-server"
  - "052-self-registered-client-tokens"
  - "071-rauthy-fixed-settings-every-start"
extends:
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/src/bearer.rs", nature: amending }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "031-single-container-packaging", unit: "crates/rahi-ops/src/rauthy_env.rs", nature: additive }
  - { spec: "039-release-and-out-of-tree-packaging", unit: "crates/rahi-ops/rauthy.env.template", nature: additive }
  - { spec: "052-self-registered-client-tokens", unit: "crates/rahi-idp/tests/self_registered.rs", nature: additive }
summary: >
  A route can be declared service-callable (spec 025 B-4), but rauthy leaves
  the subject out of a client credentials token by default, and a token
  without a subject is refused everywhere. This spec adds
  `CLIENT_CREDENTIALS_MAP_SUB=true` to rauthy's fixed settings, so such a
  token names its client and the declaration works. It also states who may be
  a service: a client an administrator created. A service token of a client
  that registered itself is refused on every route.
---

# 074: Service client tokens

## 1. Purpose

Spec 025 B-4 admits a client credentials token on a route declared
service-callable. Rauthy puts no `sub` in that token unless
`client_credentials_map_sub` is set, and 025 B-4 refuses a token without one.
A packaged cell does not set it, so the declaration has no effect there. This
spec sets it.

A service client is one an administrator created. A client that registered
itself (025 B-7, spec 052) acts for the person who signs in through it, and not
as a service.

Release note (for the version that ships this): a service client's token now
reaches the routes a cell declares service-callable, with no change to rauthy's
configuration. On every other route the answer to such a token changes from
`401` to `403`, and the refusal is in the ledger. A client that registered
itself cannot act as a service: its client credentials token is refused `401`.
People who sign in through such a client are not affected.
`client_credentials_map_sub = false` in rauthy's `config.toml` is overridden
without a message; to keep `false`, put `CLIENT_CREDENTIALS_MAP_SUB=false` in
the cell's rauthy environment file.

## 2. Territory

One line of `crates/rahi-ops/rauthy.env.template`, and one check in
`ResourceServer::validate` (`crates/rahi-idp/src/bearer.rs`).

## 3. Behavior

- **B-1 (the subject).** `CLIENT_CREDENTIALS_MAP_SUB=true` is a fixed line in
  the sense of 071 B-1: `rahi supervise` gives it to rauthy at every start. A
  line of that name in the cell's own rauthy environment file wins (071 B-2).
- **B-2 (who is a service).** A service token is one whose `sub` equals its
  `azp` (025 D-4). The resource server refuses a service token whose client
  registered itself, on every route, declared service-callable or not. The
  answer is that of any token that is not valid: `401` with
  `error="invalid_token"` (025 B-6). It is not a ledgered decision.
- **B-3 (what does not change).** A person's token through a self-registered
  client is admitted as before. A service token of a client an administrator
  created is admitted on a route declared service-callable, and refused `403`
  with a ledgered decision on every other (025 B-4).

## 4. Functional requirements

- **FR-001.** The template carries the line of B-1, and `fixed_lines` returns it.
- **FR-002.** `ResourceServer::validate` makes the check of B-2, so every
  caller of it gets the check. A self-registered client is known by its id:
  rauthy starts each one with `dyn$`.

## 5. Acceptance criteria

- **AC-1.** Unit and router tests show the fixed line, that the cell's own line
  wins, and B-2 and B-3 on tokens this repository signs.
- **AC-2.** Against the pinned rauthy with registration on: a client that
  registers itself for the client credentials grant gets a token whose `sub` is
  its own id, and the cell refuses that token `401` on a service-callable route
  and on another. A client created through rauthy's admin API is admitted on
  the first and refused `403` on the second. A person who signs in through a
  self-registered client is admitted on both.

## 6. What else changes, and what does not

- **Rauthy's userinfo endpoint** answers a service token "The user has not been
  found" instead of "Not a user token". Both are refusals.
- **Introspection** of a service token shows `sub`.
- **A standalone rauthy (spec 044)** reads its environment from a Secret. It
  gets the line when that Secret is exported and applied again, not before.
- **Token exchange (RFC 8693)**, read in rauthy 0.38.4. Rauthy refuses it to
  self-registered clients. It needs a confidential client on which an
  administrator enabled that flow. Scopes can only narrow. When the token given
  as subject is a service token, the new token carries the exchanging client's
  id as `sub`, so the cell judges it as a service token of that client. A
  service token can now also be the `actor_token`, which needs a `sub`.

Open points, with no code here:

- The `act` claim of an exchanged token is not read. A token exchanged for a
  person is admitted as that person's, whoever the actor is.
- A client whose id equals a person's id would make that person's token through
  it look like a service token. Only an administrator can create such a client,
  so there is no guard.

## 7. Resolved decisions

- **D-1 (2026-12-27, owner decision).** The setting is on in every cell, and a
  service token of a self-registered client is refused on every route. This
  narrows 025 B-4, which admitted any client on a service-callable route, and
  gives such a token `401` where 025 B-4 gives `403`.
- **D-2 (2026-12-27, build decision).** The check is on the id prefix. Rauthy
  0.38.4 decides the same way (`Client::is_dynamic`), makes these ids itself,
  and accepts no `$` in the id of a client an administrator creates. Rejected:
  asking rauthy about the client, which would put a call to it on the request
  path (025 D-1).
- **D-3 (2026-12-27, build decision).** The refusal is in `validate` and not in
  the route gate, so a caller that validates a token without the gate gets it
  too. A token refused there is not valid, and 025 B-6 answers it `401` with no
  decision, as for a wrong audience.

## Verification

```verify:cli
cargo test -p rahi-ops --locked --lib
cargo test -p rahi-idp --locked --test bearer --test self_registered
cargo clippy -p rahi-idp -p rahi-ops --all-targets --locked -- -D warnings
```
