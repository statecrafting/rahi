#!/bin/sh
# One rauthy image, pinned identically wherever a running cell reads it.
#
# A cell is one deployment unit (spec 000): the container built from
# docker/Dockerfile and docker/runtime.Dockerfile, and the split N=3 overlay
# in deploy/n3-split/rauthy.yaml, must all start the same rauthy. If a bump
# moves one pin and not the others, the single-container cell and the split
# cell run different rauthy builds, which spec 053 (B-11, D-13) says cannot
# read each other's stores. This check refuses that drift.
#
# It compares the fully-pinned rauthy reference (tag @ sha256 digest) in the
# three files a running cell reads. Historical references in specs and in
# prose are not checked: only the live deployment files, and only a
# digest-pinned reference, which is never a historical aside.
#
# Exit 0 when the three agree, 1 when they drift, 2 on a usage or parse error.
#
# Usage:
#   scripts/rauthy-pin-is-consistent.sh [REPO_ROOT]
#   scripts/rauthy-pin-is-consistent.sh --self-test

set -eu

# Pull the one ghcr.io/sebadob/rauthy:TAG@sha256:DIGEST token out of a file.
# Prints the reference, or nothing when the file has no digest-pinned one.
extract_ref() {
	file="$1"
	[ -f "$file" ] || return 0
	grep -oE 'ghcr\.io/sebadob/rauthy:[0-9A-Za-z._-]+@sha256:[0-9a-f]{64}' "$file" \
		| sort -u
}

check_root() {
	root="$1"
	df="$root/docker/Dockerfile"
	rt="$root/docker/runtime.Dockerfile"
	k8="$root/deploy/n3-split/rauthy.yaml"

	for f in "$df" "$rt" "$k8"; do
		if [ ! -f "$f" ]; then
			echo "rauthy-pin: cannot read $f" >&2
			return 2
		fi
	done

	# Each file must carry exactly one digest-pinned rauthy reference.
	refs=""
	for f in "$df" "$rt" "$k8"; do
		found=$(extract_ref "$f")
		count=$(printf '%s' "$found" | grep -c . || true)
		if [ "$count" -ne 1 ]; then
			echo "rauthy-pin: $f has $count digest-pinned rauthy references, expected 1" >&2
			return 2
		fi
		refs="$refs$found
"
	done

	distinct=$(printf '%s' "$refs" | grep -c . | tr -d ' ')
	unique=$(printf '%s' "$refs" | sort -u | grep -c . | tr -d ' ')
	if [ "$unique" -ne 1 ]; then
		echo "rauthy-pin: the deployment files pin different rauthy images:" >&2
		echo "  docker/Dockerfile:            $(extract_ref "$df")" >&2
		echo "  docker/runtime.Dockerfile:    $(extract_ref "$rt")" >&2
		echo "  deploy/n3-split/rauthy.yaml:  $(extract_ref "$k8")" >&2
		return 1
	fi

	echo "rauthy-pin: all three deployment files pin $(printf '%s' "$refs" | sort -u | grep .)"
	return 0
}

self_test() {
	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT
	pass=0
	fail=0
	ref_a='ghcr.io/sebadob/rauthy:0.38.4@sha256:59681c630b6665947a28561fd25267741c6163663eb5ec7acd048bb2846fe51c'
	ref_b='ghcr.io/sebadob/rauthy:0.38.3@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'

	make_tree() {
		d="$1"; a="$2"; b="$3"; c="$4"
		mkdir -p "$d/docker" "$d/deploy/n3-split"
		printf 'ARG RAUTHY_IMAGE=%s\n' "$a" > "$d/docker/Dockerfile"
		printf 'ARG RAUTHY_IMAGE=%s\n' "$b" > "$d/docker/runtime.Dockerfile"
		printf '          image: %s\n' "$c" > "$d/deploy/n3-split/rauthy.yaml"
	}
	expect() {
		want="$1"; got="$2"; name="$3"
		if [ "$want" -eq "$got" ]; then
			pass=$((pass + 1))
		else
			fail=$((fail + 1))
			echo "  FAIL $name: wanted rc=$want, got rc=$got" >&2
		fi
	}

	# 1. All three identical -> 0.
	make_tree "$tmp/ok" "$ref_a" "$ref_a" "$ref_a"
	rc=0; check_root "$tmp/ok" >/dev/null 2>&1 || rc=$?
	expect 0 "$rc" "identical pins pass"

	# 2. One file drifts -> 1.
	make_tree "$tmp/drift" "$ref_a" "$ref_b" "$ref_a"
	rc=0; check_root "$tmp/drift" >/dev/null 2>&1 || rc=$?
	expect 1 "$rc" "a drifted pin is refused"

	# 3. The k8s overlay drifts -> 1.
	make_tree "$tmp/k8s" "$ref_a" "$ref_a" "$ref_b"
	rc=0; check_root "$tmp/k8s" >/dev/null 2>&1 || rc=$?
	expect 1 "$rc" "a drifted k8s overlay is refused"

	# 4. A file missing its digest pin -> 2.
	make_tree "$tmp/nopin" "$ref_a" "$ref_a" "$ref_a"
	printf 'image: ghcr.io/sebadob/rauthy:0.38.4\n' > "$tmp/nopin/deploy/n3-split/rauthy.yaml"
	rc=0; check_root "$tmp/nopin" >/dev/null 2>&1 || rc=$?
	expect 2 "$rc" "a non-digest reference is a parse error"

	# 5. A missing file -> 2.
	make_tree "$tmp/gone" "$ref_a" "$ref_a" "$ref_a"
	rm "$tmp/gone/docker/runtime.Dockerfile"
	rc=0; check_root "$tmp/gone" >/dev/null 2>&1 || rc=$?
	expect 2 "$rc" "a missing deployment file is a usage error"

	echo "rauthy-pin self-test: $pass passed, $fail failed"
	[ "$fail" -eq 0 ]
}

case "${1:-}" in
--self-test)
	self_test
	;;
"")
	check_root "$(CDPATH= cd "$(dirname "$0")/.." && pwd)"
	;;
-*)
	echo "usage: $0 [REPO_ROOT] | --self-test" >&2
	exit 2
	;;
*)
	check_root "$1"
	;;
esac
