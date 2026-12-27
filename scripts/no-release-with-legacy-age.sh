#!/bin/sh
# Spec 066: a release carries no classic age recipient.
#
# The age 0.13 migration (spec 056 D-3) lands in parts, and between the part
# that turns the `legacy`/`legacy-decrypt` features on and the part that turns
# them off there is a window on `main` where a backup would seal a classic
# X25519 recipient, which spec 056 B-1 and B-6 forbid in a released tree. This
# refuses to cut a release inside that window: run on a `v*` tag in the release
# path, it fails if the workspace `age` dependency enables either legacy
# feature. It makes the "no release inside the window" a control, not a promise.
#
# Usage:
#   no-release-with-legacy-age.sh [CARGO_TOML]   # default ./Cargo.toml
#   no-release-with-legacy-age.sh --self-test
#
# Exit 0 if no legacy feature is enabled, 1 if one is, 2 on a usage error.

set -eu

# Print the `age = { ... }` dependency definition as a single line, so a
# multi-line inline table is checked as a whole. Only the workspace `age`
# dependency (a line beginning `age =`, ignoring leading spaces) is taken;
# `age-core` or a key named `age` inside another table does not begin a line
# this way in this workspace, and the match is anchored to avoid them.
age_dependency() {
  awk '
    /^[[:space:]]*age[[:space:]]*=/ { collecting = 1 }
    collecting {
      line = $0
      sub(/#.*/, "", line)          # drop a trailing comment
      acc = acc " " line
      # An inline table ends where its braces balance, however many lines that
      # takes. A bare `age = "0.13"` opens none and ends at once.
      depth += gsub(/\{/, "{", line) - gsub(/\}/, "}", line)
      if (depth <= 0) { print acc; done = 1; exit }
    }
    END { if (collecting && !done) print acc }   # unclosed: check what is there
  ' "$1"
}

check_cargo() {
  cargo_toml="$1"
  if [ ! -f "$cargo_toml" ]; then
    echo "no-release-with-legacy-age: no such file: $cargo_toml" >&2
    return 2
  fi
  def=$(age_dependency "$cargo_toml")
  if [ -z "$def" ]; then
    echo "no-release-with-legacy-age: no 'age' dependency found in $cargo_toml" >&2
    return 2
  fi
  # Match a legacy feature inside the features list, not the word "legacy" in a
  # comment (already stripped) or elsewhere: look for the quoted feature names.
  if printf '%s' "$def" | grep -qE '"legacy"|"legacy-decrypt"|age/legacy'; then
    echo "no-release-with-legacy-age: the age dependency enables a classic X25519 feature; a release must not seal X25519 (spec 056 B-1, B-6):" >&2
    echo "  $def" | sed 's/[[:space:]]\{1,\}/ /g' >&2
    return 1
  fi
  echo "no-release-with-legacy-age: age carries no legacy feature; safe to release."
  return 0
}

self_test() {
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  rc=0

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

  if [ "$rc" -eq 0 ]; then echo "no-release-with-legacy-age: self-test passed"; else echo "no-release-with-legacy-age: self-test FAILED" >&2; fi
  return "$rc"
}

case "${1:-}" in
  --self-test) self_test ;;
  "") check_cargo "Cargo.toml" ;;
  -*) echo "usage: no-release-with-legacy-age.sh [CARGO_TOML | --self-test]" >&2; exit 2 ;;
  *) check_cargo "$1" ;;
esac
