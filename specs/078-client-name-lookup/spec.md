---
id: "078-client-name-lookup"
title: "A cell can ask for the name a client registered with, by client id, and always gets one of three plain answers"
status: approved
kind: feature
domain: identity
created: "2027-01-01"
authors: ["Bartek Kus"]
implementation: complete
risk: medium
wave: 3
depends_on:
  - "021-idp-proxy-and-discovery"
  - "025-api-tokens-and-resource-server"
  - "030-operational-verbs"
  - "044-n3-split-composition"
  - "052-self-registered-client-tokens"
  - "055-passkey-credential-read"
summary: >
  A bearer token names its client only by id, and the id of a client that
  registered itself is a random text that tells a person nothing. This spec
  adds a reader in the cell's state that answers the name for one client id:
  the name, no name, or could not ask. It answers within 500 ms, keeps a small
  cache in memory, and never hands out Rauthy's client record or the key it
  asks with. The name is the client's own claim: a label beside the id, never
  a ground for a decision.
extends:
  - { spec: "021-idp-proxy-and-discovery", unit: "crates/rahi-idp/src/lib.rs", nature: additive }
  - { spec: "030-operational-verbs", unit: "crates/rahi-cli/src/serve.rs", nature: additive }
  - { spec: "025-api-tokens-and-resource-server", unit: "crates/rahi-idp/tests/bearer.rs", nature: additive }
  - { spec: "052-self-registered-client-tokens", unit: "crates/rahi-idp/tests/self_registered.rs", nature: additive }
establishes:
  - "crates/rahi-idp/src/client_name.rs"
  - "crates/rahi-idp/tests/client_name.rs"
  - "crates/rahi-cli/tests/client_name.rs"
---

# 078: Client name lookup

## 1. Purpose

A cell that shows which client did something has `Bearer::client_id` (025).
For a client that registered itself this is a text such as
`dyn$putlM7qARQlgyx8Y`. The client may have given a name when it registered, and
Rauthy keeps it, but only the chassis's API key can read it, and a cell does not
hold that key. This spec adds the read.

## 2. Territory

A new module in `rahi-idp`, on the pattern of 055's reader, and its registration
in `serve`. No new dependency, setting, manifest field, migration or right.

## 3. Behavior

- **B-1 (the question).** `state.extension::<rahi_idp::ClientNames>()` gives the
  reader, and `names.name_of(client_id).await` asks it. `client_id` is the text
  of `Bearer::client_id`. `serve` always registers the reader, also in a cell
  with no identity provider or no API key; there it answers `CouldNotAsk`.
- **B-2 (the answer).** The answer is a `ClientName`, never an error:
  - `Name(String)`: the name Rauthy holds for this client;
  - `NoName`: the client has none, or Rauthy does not know the client;
  - `CouldNotAsk`: there is nobody to ask, or Rauthy did not answer in time,
    refused, or answered something else.

  Nothing else of Rauthy's client record is returned or logged.
- **B-3 (no name is Rauthy's word).** An unknown client is a `404` whose body is
  Rauthy's own error with `NotFound`. Any other `404`, from a proxy or a wrong
  address, is `CouldNotAsk`.
- **B-4 (which ids are asked).** The id becomes one percent-encoded path
  segment. An empty id, `.`, `..` and an id over 256 bytes, Rauthy's own limit,
  are `NoName` without a question: the first three would otherwise address the
  list of all clients.
- **B-5 (time).** `name_of` answers within 500 ms. That bound covers the wait
  for a free slot (B-7), the connection and the body.
- **B-6 (the cache).** In the memory of one process, per client id: a name for
  10 minutes, `NoName` for 1 minute, `CouldNotAsk` for 30 seconds. It holds at
  most 1,024 ids; when it is full, expired entries go first, then the oldest. It
  is not shared between replicas and not kept over a restart. So a changed name
  can show late by ten minutes.
- **B-7 (load on Rauthy).** Questions for one id at the same time share one
  call. The call goes on when the caller that began it is cancelled. At most 8
  calls run at once.
- **B-8 (the text).** Control characters and bidirectional formatting characters
  are removed, the ends are trimmed, and the name is cut to 128 characters,
  Rauthy's own limit. If nothing is left, the answer is `NoName`. The text is
  not escaped: the caller escapes it for where it shows it.
- **B-9 (what a name is worth).** The doc comments of `ClientName` and `name_of`
  say: a self-registered client chose this text itself, it is not verified, it
  is not unique, and another client can carry the same one. Show the id beside
  it. Never use it as identity, as a key, or to decide anything. rahi itself
  never reads it.
- **B-10 (the log).** One line when questions begin to fail, with the reason,
  and one when Rauthy answers again. Neither holds the key or a name. An absent
  provider or key is not a failure and is not logged.

## 4. Functional requirements

- **FR-001.** The reader uses `back_channel::base` and `back_channel::builder`,
  so a supervised and a remote Rauthy (044) are asked the same way. It follows
  no redirect, and reads at most 64 KiB of an answer.
- **FR-002.** The bearer path does not change: no token validation asks for a
  name.
- **FR-003.** `Debug` of the reader shows neither the key nor a cached name.

## 5. Acceptance criteria

- **AC-1.** Against a stub: a client with a name, one without, one that is
  unknown, one whose `404` is not Rauthy's, a `403`, a `500`, a body that does
  not parse, one that is too long, and a dead address each give the answer of
  B-2 and B-3.
- **AC-2.** Against a stub that counts: the ids of B-4 cause no request; twenty
  questions at once for one id cause one; a cancelled first caller does not
  cost the others the answer; each of the three answers is asked again only
  after its time, on a test clock; and the 1,025th id does not grow the cache.
- **AC-3.** Against a stub that never answers, `name_of` answers `CouldNotAsk`,
  and the test bounds the wait loosely, so that a loaded machine does not fail
  it.
- **AC-4.** In a cell composed by `serve` without an identity provider, the
  reader is there and answers `CouldNotAsk`.
- **AC-5.** Against the pinned Rauthy: a client registers itself with a name and
  one registers without, both answer as they should, and after the first is
  deleted a fresh reader answers `NoName`.

## 6. Out of scope

- Another field of the client, a list of clients, or a search by name.
- A name on `Bearer` or in the ledger.
- A route: the cell decides whom it shows a name to.
- Storing the name. A cell that wants the name as it was at some moment stores it
  then. A person may have named their own client, so the name can be personal
  text: a cell that stores it treats it like any other text of that person, in
  an export and in a deletion too. Where registration is open, Rauthy deletes self-registered clients that
  are not used, and their names go with them.

## 7. Resolved decisions

- **D-1 (2027-01-01, decided by the owner; the existing API key asks).**
  Reading a client needs Rauthy's right `Clients: read`. The chassis's key has
  it, and `serve` already holds that key for 055. **The key can do much more
  than this read:** create and change clients, read client secrets, read, create
  and change users, read and create roles and scopes, and end sessions. This
  spec gives the cell no way to reach the key, and the reader sends only one
  `GET` to one fixed path. Rejected: a second key with `Clients: read` alone. It
  would be narrower, but it is one more secret to mint, provision and rotate,
  while the process would still hold the first key.
- **D-2 (2027-01-01, decided by the owner; every client is answered).** A client
  an administrator created has a name too, and the administrator chose it. The
  reader answers it the same way, and the caller can tell the two apart by the
  prefix `dyn$`. Rejected: answering only for self-registered clients, because
  `NoName` would then be untrue for the others.
- **D-3 (2027-01-01, drafted; a lookup, not a field).** A name on `Bearer` would
  put a call to Rauthy on every token validation, which makes none today.
- **D-4 (2027-01-01, drafted; the times and sizes).** They are constants, not
  settings. Ten minutes is short enough for a label; half a minute keeps a cell
  from waiting 500 ms on every question while Rauthy is away.
- **D-5 (2027-01-01, build session; reads B-2, B-4, AC-2).** The spec was silent
  on three points. An answer counts only when the record's own `id` is the one
  that was asked for, so another document with a `200` is `CouldNotAsk` and not
  `NoName`. The reader encodes the id itself, because the URL parser drops a
  tab or a line break, and an id of two dots with a tab between them would
  become `..`. And the tests that need a clock, or that are not about the 500 ms,
  are in the module, where the clock and the bound can be set; a loaded machine
  then does not fail them. The scan that holds 025 B-1 (no credential minted
  here) names the files that may handle an API key; the reader and its test
  join that list, because the reader presents the key and mints none.

## Verification

```verify:cli
cargo test -p rahi-idp --locked --lib
cargo test -p rahi-idp --locked --test client_name
cargo test -p rahi-cli --locked --test client_name
cargo clippy -p rahi-idp -p rahi-cli --all-targets --locked -- -D warnings
```
