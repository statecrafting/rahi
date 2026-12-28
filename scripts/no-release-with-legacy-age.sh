#!/bin/sh
# Spec 066: a release carries no classic age recipient.
#
# The age 0.13 migration (spec 056 D-3) lands in parts, and between the part
# that turns the `legacy`/`legacy-decrypt` features on and the part that turns
# them off there is a window on `main` where a backup would seal a classic
# X25519 recipient, which spec 056 B-1 and B-6 forbid in a released tree. This
# refuses to cut a release inside that window: run on a `v*` tag in the release
# path, it fails if the root manifest or any workspace member enables either
# legacy feature of `age`. It makes the "no release inside the window" a control, not a promise.
#
# It also refuses while spec 063, the verb that re-keys a cell's backup key in
# place, is not approved and complete (spec 066 B-4). A release refuses a cell's
# classic backup key, so its operator needs that verb (spec 056 D-4). The spec
# is read beside CARGO_TOML, and one that is missing or unreadable refuses.
#
# Usage:
#   no-release-with-legacy-age.sh [CARGO_TOML]   # default ./Cargo.toml
#   no-release-with-legacy-age.sh --self-test
#
# Exit 0 if a release may be cut, 1 if a legacy feature is enabled or the re-key
# verb is not complete, 2 on a usage error.

set -eu

REKEY_SPEC=specs/063-operator-backup-key-rekey/spec.md

list=$(mktemp)
trap 'rm -f "$list"' EXIT

# Print every place a manifest can set age's features, one per line, comments
# dropped: each `age = ...` entry in any table, joined until its braces and
# brackets balance; each `features` list in a `[...dependencies.age]` table; and
# each `[features]` value that names `age/` or `age?/`.
age_settings() {
  awk '
    function bal(t,  o, c) { o = gsub(/[{[]/, "&", t); c = gsub(/[]}]/, "&", t); return o - c }
    {
      line = $0
      sub(/#.*/, "", line)
      if (!open && line ~ /^[[:space:]]*\[/) {
        agetable = (line ~ /dependencies\.age[[:space:]]*\]/)
        features = (line ~ /^[[:space:]]*\[features\]/)
        next
      }
      if (!open) {
        if (line ~ /^[[:space:]]*age([[:space:]]*=|\.)/ || (agetable && line ~ /[^[:space:]]/)) { take = 1 }
        else if (features && line ~ /=/) { take = 2 }
        else next
        acc = ""; depth = 0; open = 1
      }
      acc = acc " " line
      depth += bal(line)
      if (depth <= 0) { emit(); }
    }
    function emit() { if (take == 1 || acc ~ /"age\??\//) print acc; open = 0 }
    END { if (open) emit() }   # unclosed: check what is there
  ' "$1"
}

check_manifest() {
  settings=$(age_settings "$1")
  if printf '%s\n' "$settings" | grep -E '"legacy"|"legacy-decrypt"|"default"|"age\??/(legacy|default)|default-features[[:space:]]*=[[:space:]]*true' >&2; then
    echo "no-release-with-legacy-age: $1 enables a classic X25519 feature of age, by name or through its default features (above); a release must not seal X25519 (spec 056 B-1, B-6)" >&2
    return 1
  fi
}

# Print the value of a top-level key in a spec's front matter, which is the
# block between a `---` on the first line and the next one. A key given twice
# prints twice, and a block that never closes prints nothing.
front_matter() { # $1: the spec; $2: the key
  awk -v key="$2" '
    { sub(/\r$/, "") }
    NR == 1 { if ($0 != "---") exit; next }
    $0 == "---" { printf "%s", out; exit }
    index($0, key ":") == 1 {
      value = substr($0, length(key) + 2)
      sub(/[[:space:]]+#.*/, "", value)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", value)
      gsub(/^"|"$/, "", value)
      out = out value "\n"
    }
  ' "$1"
}

# Refuse unless the re-key verb is ratified and built (spec 066 B-4).
check_rekey() { # $1: the repository root
  spec="$1/$REKEY_SPEC"
  if [ ! -f "$spec" ] || [ ! -r "$spec" ]; then
    echo "no-release-with-legacy-age: cannot read $spec, which says whether the backup re-key verb exists (spec 066 B-4)" >&2
    return 1
  fi
  status=$(front_matter "$spec" status)
  built=$(front_matter "$spec" implementation)
  if [ "$status" != approved ] || [ "$built" != complete ]; then
    echo "no-release-with-legacy-age: spec 063 is status '$status', implementation '$built'; a release needs its re-key verb approved and complete (spec 066 B-4, spec 056 D-4)" >&2
    return 1
  fi
}

# Check the root manifest, which must declare age, then every workspace member
# beside it: a member can add a feature to the dependency it inherits.
check_cargo() {
  cargo_toml="$1"
  if [ ! -f "$cargo_toml" ]; then
    echo "no-release-with-legacy-age: no such file: $cargo_toml" >&2
    return 2
  fi
  if [ -z "$(age_settings "$cargo_toml")" ]; then
    echo "no-release-with-legacy-age: no 'age' dependency found in $cargo_toml" >&2
    return 2
  fi
  bad=0
  check_manifest "$cargo_toml" || bad=1
  # Both legacy features are on by default, so the root entry must say no.
  if ! age_settings "$cargo_toml" | grep -qE 'default-features[[:space:]]*=[[:space:]]*false'; then
    echo "no-release-with-legacy-age: $cargo_toml leaves age's default features on, and they include the classic X25519 ones" >&2
    bad=1
  fi
  root=$(dirname "$cargo_toml")
  n=1
  patterns=$(awk '
    { sub(/#.*/, "") }
    !open && /^[[:space:]]*members[[:space:]]*=/ { open = 1 }
    open { acc = acc $0; if (/\]/) { print acc; exit } }
  ' "$cargo_toml" | sed 's/^[^[]*\[//; s/\].*//' | tr -d '"\047 \t' | tr ',' '\n')
  if [ -z "$patterns" ] && grep -q '^\[workspace\]' "$cargo_toml"; then
    echo "no-release-with-legacy-age: cannot read the workspace members in $cargo_toml" >&2
    return 2
  fi
  printf '%s\n' "$patterns" > "$list"
  while read -r pattern; do
    [ -n "$pattern" ] || continue
    # shellcheck disable=SC2231 # the pattern is a glob on purpose
    for member in "$root"/$pattern/Cargo.toml; do
      [ -f "$member" ] || continue
      n=$((n + 1))
      check_manifest "$member" || bad=1
    done
  done < "$list"
  check_rekey "$root" || bad=1
  [ "$bad" -eq 0 ] || return 1
  echo "no-release-with-legacy-age: age carries no legacy feature in $n manifest(s), and the re-key verb is complete; safe to release."
}

self_test() {
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp" "$list"' EXIT
  rc=0

  # The fixtures sit beside a built spec 063, so each case below is judged on
  # its manifest alone; case 8 is about the spec.
  ready='---\nid: "063"\nstatus: approved\nimplementation: complete\n---\n'
  rekey() { # $1: the repository root; $2: the spec's text
    mkdir -p "$1/${REKEY_SPEC%/*}"
    printf '%b' "$2" > "$1/$REKEY_SPEC"
  }
  rekey "$tmp" "$ready"
  rekey "$tmp/ws" "$ready"

  # 1. The end-state line (no legacy) passes.
  printf '[workspace.dependencies]\nage = { version = "0.13", default-features = false }\n' > "$tmp/clean.toml"
  if check_cargo "$tmp/clean.toml" > /dev/null 2>&1; then
    echo "ok: a clean age dependency is allowed"
  else
    echo "FAIL: a clean age dependency was refused"; rc=1
  fi

  # 2. The transitional line (legacy on, single line) is refused.
  printf '[workspace.dependencies]\nage = { version = "0.13", default-features = false, features = ["legacy", "legacy-decrypt"] }\n' > "$tmp/legacy.toml"
  if check_cargo "$tmp/legacy.toml" > /dev/null 2>&1; then
    echo "FAIL: a legacy age dependency was allowed"; rc=1
  else
    echo "ok: a legacy age dependency is refused"
  fi

  # 3. A legacy feature in a multi-line inline table is refused.
  printf '[workspace.dependencies]\nage = { version = "0.13", default-features = false, features = [\n  "legacy",\n] }\n' > "$tmp/multiline.toml"
  if check_cargo "$tmp/multiline.toml" > /dev/null 2>&1; then
    echo "FAIL: a multi-line legacy age dependency was allowed"; rc=1
  else
    echo "ok: a multi-line legacy age dependency is refused"
  fi

  # 4. A legacy feature further down a multi-line list is refused.
  printf '[workspace.dependencies]\nage = { version = "0.13", default-features = false, features = [\n  "std",\n  "legacy-decrypt",\n] }\n' > "$tmp/later.toml"
  if check_cargo "$tmp/later.toml" > /dev/null 2>&1; then
    echo "FAIL: a legacy feature further down the list was allowed"; rc=1
  else
    echo "ok: a legacy feature further down the list is refused"
  fi

  # 5. The word "legacy" in a comment above a clean line does not trip it.
  printf '[workspace.dependencies]\n# legacy support was dropped in spec 056\nage = { version = "0.13", default-features = false }\n' > "$tmp/comment.toml"
  if check_cargo "$tmp/comment.toml" > /dev/null 2>&1; then
    echo "ok: 'legacy' in a comment does not trip the check"
  else
    echo "FAIL: 'legacy' in a comment tripped the check"; rc=1
  fi

  # 6. An entry that leaves the default features on is refused.
  printf '[workspace.dependencies]\nage = "0.13"\n' > "$tmp/default.toml"
  if check_cargo "$tmp/default.toml" > /dev/null 2>&1; then
    echo "FAIL: age with its default features was allowed"; rc=1
  else
    echo "ok: age with its default features is refused"
  fi

  # 7. A workspace member that adds a legacy feature is refused, in each form
  # Cargo accepts; the same member without one is allowed.
  mkdir -p "$tmp/ws/crates/a" "$tmp/ws/crates/b"
  printf '[workspace]\nmembers = ["apps/*", "crates/*"]\n[workspace.dependencies]\nage = { version = "0.13", default-features = false }\n' > "$tmp/ws/Cargo.toml"
  printf '[package]\nname = "a"\n' > "$tmp/ws/crates/a/Cargo.toml"
  member() { # $1: allowed or refused; $2: what; $3: the manifest
    printf "$3" > "$tmp/ws/crates/b/Cargo.toml"
    got=0; check_cargo "$tmp/ws/Cargo.toml" > /dev/null 2>&1 || got=$?
    case "$1 $got" in
      "allowed 0" | "refused 1") echo "ok: a member with $2 is $1" ;;
      *) echo "FAIL: a member with $2 should be $1 (exit $got)"; rc=1 ;;
    esac
  }
  member allowed "a plain age dependency" '[dependencies]\nage = { workspace = true }\nother = { version = "1", features = ["legacy"] }\n'
  member refused "an inline legacy feature" '[dependencies]\nage = { workspace = true, features = ["legacy"] }\n'
  member refused "a second, dev age entry" '[dependencies]\nage = { workspace = true }\n[dev-dependencies]\nage = { workspace = true, features = [\n  "std",\n  "legacy-decrypt",\n] }\n'
  member refused "a dependencies.age table" '[dependencies.age]\nworkspace = true\nfeatures = [\n  "legacy",\n]\n'
  member refused "a dotted age.features key" '[dependencies]\nage.workspace = true\nage.features = ["legacy"]\n'
  member refused "default features turned back on" '[dependencies]\nage = { workspace = true, default-features = true }\n'
  printf '[workspace]\nmembers = [\n  "apps/*", # none here\n  "crates/*",\n]\n[workspace.dependencies]\nage = { version = "0.13", default-features = false }\n' > "$tmp/ws/Cargo.toml"
  member allowed "a plain age dependency (multi-line members list)" '[dependencies]\nage = { workspace = true }\n'
  member refused "an inline legacy feature (multi-line members list)" '[dependencies]\nage = { workspace = true, features = ["legacy"] }\n'
  member refused "a crate feature naming age/legacy" '[features]\nold = [\n  "age/legacy-decrypt",\n]\n'

  # 8. Spec 063 must say approved and complete, in its front matter, once each
  # (the workspace is clean of legacy features here).
  spec063() { # $1: allowed or refused; $2: what; $3: the spec's text
    printf '[dependencies]\nage = { workspace = true }\n' > "$tmp/ws/crates/b/Cargo.toml"
    rekey "$tmp/ws" "$3"
    got=0; check_cargo "$tmp/ws/Cargo.toml" > /dev/null 2>&1 || got=$?
    case "$1 $got" in
      "allowed 0" | "refused 1") echo "ok: a spec 063 $2 is $1" ;;
      *) echo "FAIL: a spec 063 $2 should be $1 (exit $got)"; rc=1 ;;
    esac
  }
  spec063 allowed "approved and complete" "$ready"
  spec063 allowed "approved and complete, quoted, with a comment" '---\nstatus: "approved"\nimplementation: complete # built\n---\n'
  spec063 refused "approved and pending" '---\nstatus: approved\nimplementation: pending\n---\n'
  spec063 refused "approved and in progress" '---\nstatus: approved\nimplementation: in-progress\n---\n'
  spec063 refused "complete but still a draft" '---\nstatus: draft\nimplementation: complete\n---\n'
  spec063 refused "without an implementation key" '---\nstatus: approved\n---\n'
  spec063 refused "complete only in its text" '---\nstatus: approved\nimplementation: pending\n---\nimplementation: complete\n'
  spec063 refused "that says both pending and complete" '---\nstatus: approved\nimplementation: pending\nimplementation: complete\n---\n'
  spec063 refused "whose front matter never closes" '---\nstatus: approved\nimplementation: complete\n'
  spec063 refused "that is empty" ''
  rm "$tmp/ws/$REKEY_SPEC"
  got=0; check_cargo "$tmp/ws/Cargo.toml" > /dev/null 2>&1 || got=$?
  if [ "$got" -eq 1 ]; then echo "ok: a missing spec 063 is refused"; else echo "FAIL: a missing spec 063 should be refused (exit $got)"; rc=1; fi

  if [ "$rc" -eq 0 ]; then echo "no-release-with-legacy-age: self-test passed"; else echo "no-release-with-legacy-age: self-test FAILED" >&2; fi
  return "$rc"
}

case "${1:-}" in
  --self-test) self_test ;;
  "") check_cargo "Cargo.toml" ;;
  -*) echo "usage: no-release-with-legacy-age.sh [CARGO_TOML | --self-test]" >&2; exit 2 ;;
  *) check_cargo "$1" ;;
esac
