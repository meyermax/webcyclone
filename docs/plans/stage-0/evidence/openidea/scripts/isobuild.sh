#!/bin/sh
# usage: isobuild.sh <iso project dir> <log prefix> <crate>
D=$1; L=$2; C=$3
cd "$D" || exit 1
( /usr/bin/time -p cargo +1.100.0 test -p "$C" --no-run ) > "$L-build.log" 2>&1
echo "build exit=$?"
( /usr/bin/time -p cargo +1.100.0 test -p "$C" --no-fail-fast ) > "$L-test.log" 2>&1
echo "test exit=$?"
grep -E '^test result' "$L-test.log" | awk '{p+=$4; f+=$6; i+=$8} END {print "passed="p" failed="f" ignored="i}'
grep -E 'Finished|^real' "$L-build.log"; grep '^real' "$L-test.log"
grep -E '^(warning|error)' "$L-build.log" | sort | uniq -c
