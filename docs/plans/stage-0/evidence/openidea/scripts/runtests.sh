#!/bin/sh
# usage: runtests.sh <clone> <logs> <crate>...
O=$1; L=$2; shift 2
cd "$O" || exit 1
for c in "$@"; do
  ( /usr/bin/time -p cargo +1.100.0 test --locked -p "$c" --no-run ) > "$L/$c-build.log" 2>&1
  echo "$c build exit=$?" >> "$L/summary.txt"
  ( /usr/bin/time -p cargo +1.100.0 test --locked -p "$c" --no-fail-fast ) > "$L/$c-test.log" 2>&1
  echo "$c test exit=$?" >> "$L/summary.txt"
done
