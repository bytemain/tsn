#!/usr/bin/env bash
# Compare one or more native builds against Node 24, including unseen inputs.
set -euo pipefail
if (( $# == 0 )); then
  echo "usage: $0 ./prog [./prog-pgo ...]" >&2
  exit 2
fi
src=$(dirname "$0")/main.ts
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for mode in train holdout mixed; do
  node "$src" "$mode" > "$tmp/reference"
  for exe in "$@"; do
    "$exe" "$mode" > "$tmp/actual"
    diff -u "$tmp/reference" "$tmp/actual"
  done
  cat "$tmp/reference"
done
