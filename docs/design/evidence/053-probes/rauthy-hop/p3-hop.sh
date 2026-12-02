#!/bin/sh
# Spec 053 P-3: does upstream Rauthy 0.37.2 open a store that the patched
# Rauthy 0.36.2-patched.3 wrote, and does 0.38.0 then open 0.37.2's? And
# does 0.38.0 refuse the patched store directly?
#
#   p3-hop.sh <bin-dir> [source-volume]
#
# <bin-dir> holds rauthy-0.37.2 and rauthy-0.38.0, copied out of the
# upstream images (`/app/rauthy`) for this host's architecture. Every
# Rauthy runs under the released rahi 0.7.1 cell's own supervisor
# (`RAHI_RAUTHY_BIN`), so each sees exactly the environment, configuration
# and working directory rahi renders for it. Without [source-volume] a
# fresh volume is written by rahi 0.7.1 and its patched Rauthy; with it,
# that volume is copied first and never written.
#
# Needs docker, curl and jq. Prints PASS or FAIL per check.
set -eu

bins="${1:?usage: p3-hop.sh <bin-dir> [source-volume]}"
src_given="${2:-}"
cell="ghcr.io/statecrafting/rahi-hello-cell:0.7.1"
run="p3$$"
port=18711
failures=0

say() { printf '%s\n' "$*" >&2; }
pass() { say "PASS  $1"; }
fail() { say "FAIL  $1"; failures=$((failures + 1)); }

cleanup() {
  for c in $(docker ps -aq --filter "name=${run}-"); do docker rm -f "$c" >/dev/null 2>&1 || true; done
  for v in $(docker volume ls -q --filter "name=${run}-"); do docker volume rm "$v" >/dev/null 2>&1 || true; done
}
trap cleanup EXIT

# Start the 0.7.1 cell on `volume`, with Rauthy `bin` (empty: its own).
start() {
  name="$1"; volume="$2"; bin="$3"
  if [ -n "$bin" ]; then
    docker run -d --name "$name" -p "${port}:8443" -e RAHI_PUBLIC_URL="http://localhost:${port}" \
      -e RAHI_RAUTHY_BIN="/opt/up/$bin" -v "${bins}:/opt/up:ro" -v "${volume}:/data" "$cell" >/dev/null
  else
    docker run -d --name "$name" -p "${port}:8443" -e RAHI_PUBLIC_URL="http://localhost:${port}" \
      -v "${volume}:/data" "$cell" >/dev/null
  fi
}

ready_within() {
  name="$1"; seconds="$2"; i=0
  while [ "$i" -lt "$seconds" ]; do
    if curl -fsS "http://localhost:${port}/readyz" >/dev/null 2>&1; then return 0; fi
    if [ "$(docker inspect -f '{{.State.Running}}' "$name" 2>/dev/null)" != "true" ]; then return 1; fi
    sleep 1; i=$((i + 1))
  done
  return 1
}

# The rendered API key's header value, read from the volume.
api_key() {
  docker run --rm -v "${1}:/data" --entrypoint sh "$cell" -c '
    # Read as data, never sourced: a value is text, not shell.
    BOOTSTRAP_API_KEY=$(sed -n "s/^BOOTSTRAP_API_KEY=//p" /data/rauthy-env/rauthy.env | tr -d "\"")
    BOOTSTRAP_API_KEY_SECRET=$(sed -n "s/^BOOTSTRAP_API_KEY_SECRET=//p" /data/rauthy-env/rauthy.env | tr -d "\"")
    name=$(printf %s "$BOOTSTRAP_API_KEY" | base64 -d | sed -n "s/.*\"name\":\"\([^\"]*\)\".*/\1/p")
    printf "API-Key %s\$%s" "$name" "$BOOTSTRAP_API_KEY_SECRET"'
}

# What Rauthy holds, as one comparable text: its signing key ids, its
# clients and its users (ids only).
state() {
  key="$1"
  # The key is read from the volume, so it is checked before it reaches
  # curl: one line of visible ASCII, which cannot start another header.
  [ "$(printf '%s' "$key" | wc -l | tr -d ' ')" = 0 ] && printf '%s' "$key" | grep -Eq '^API-Key [!-~]+$' \
    || { say "the bootstrap API key is not one header value; refusing"; return 1; }
  {
    curl -fsS "http://localhost:${port}/auth/v1/oidc/certs" | jq -c '[.keys[].kid] | sort'
    curl -fsS -H "Authorization: ${key}" "http://localhost:${port}/auth/v1/clients" | jq -c '[.[].id] | sort'
    curl -fsS -H "Authorization: ${key}" "http://localhost:${port}/auth/v1/users" | jq -c '[.[].id] | sort'
  }
}

copy_volume() {
  docker volume create "$2" >/dev/null
  # As root, so ownership and modes are copied as they are.
  docker run --rm --user 0:0 -v "${1}:/from:ro" -v "${2}:/to" --entrypoint sh "$cell" -c 'cp -a /from/. /to/'
}

# Run `bin` on `volume` until ready, read its state, stop it cleanly.
# Echoes the state; returns 1 when it did not become ready.
serve_once() {
  label="$1"; volume="$2"; bin="$3"; name="${run}-${label}"
  start "$name" "$volume" "$bin"
  if ! ready_within "$name" 240; then
    docker logs "$name" > "/tmp/${run}-${label}.log" 2>&1 || true
    say "$label: not ready; log tail:"; tail -25 "/tmp/${run}-${label}.log" >&2
    docker rm -f "$name" >/dev/null 2>&1 || true
    return 1
  fi
  docker exec "$name" sh -c 'for p in /proc/[0-9]*; do tr "\\0" " " < $p/cmdline 2>/dev/null | grep -o "^/[^ ]*rauthy[^ ]*"; done | sort -u' >&2 || true
  out="$(state "$(api_key "$volume")")"
  docker logs "$name" 2>&1 | grep -i -E 'rauthy v?0\.3[678]|migrat|db version|database version' | head -8 >&2 || true
  docker stop -t 50 "$name" >/dev/null
  code="$(docker inspect -f '{{.State.ExitCode}}' "$name")"
  docker rm "$name" >/dev/null
  say "$label: stopped with exit $code"
  printf '%s\n' "$out"
}

# 1. The source: a volume the patched Rauthy wrote.
src="${run}-src"
if [ -n "$src_given" ]; then
  copy_volume "$src_given" "$src"
  say "source: a copy of $src_given"
fi
if [ -z "$src_given" ]; then
  docker volume create "$src" >/dev/null
  before="$(serve_once patched "$src" "")" || { fail "rahi 0.7.1 did not become ready on a fresh volume"; exit 1; }
else
  before="$(serve_once patched "$src" "")" || { fail "the patched cell did not become ready on the copy"; exit 1; }
fi
say "patched state:"; say "$before"

# 2. The hop: 0.37.2 on a copy, then 0.38.0 on the same copy.
hop="${run}-hop"
copy_volume "$src" "$hop"
if after37="$(serve_once up-0.37.2 "$hop" shim-0.37.2)"; then
  if [ "$after37" = "$before" ]; then pass "0.37.2 opens the patched store with keys, clients and users unchanged"
  else fail "0.37.2 opened the patched store but its state differs"; say "$after37"; fi
  if after38="$(serve_once up-0.38.0-after-hop "$hop" shim-0.38.0)"; then
    if [ "$after38" = "$before" ]; then pass "0.38.0 opens the store 0.37.2 left, state unchanged"
    else fail "0.38.0 opened the hopped store but its state differs"; say "$after38"; fi
  else
    fail "0.38.0 did not become ready on the store 0.37.2 left"
  fi
else
  fail "0.37.2 did not become ready on the patched store"
fi

# 3. The control: 0.38.0 straight onto a copy of the patched store.
direct="${run}-direct"
copy_volume "$src" "$direct"
if serve_once up-0.38.0-direct "$direct" shim-0.38.0 >/dev/null; then
  fail "0.38.0 opened the patched store directly: the hop is not required"
else
  pass "0.38.0 refuses the patched store directly (the hop is required)"
fi

say "failures: $failures"
[ "$failures" -eq 0 ]
