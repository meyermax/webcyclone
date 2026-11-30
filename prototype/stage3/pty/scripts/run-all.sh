#!/bin/sh
# Every check of the probe, both candidates; the output is the evidence of the report
# (docs/plans/stage-3/evidence/step-1-pty-runs.txt). No window is opened.
# Usage, from prototype/stage3/pty: PROBE_ROOT=<scratch dir> sh scripts/run-all.sh
set -u
cargo build --release --examples --features libproc 2>&1 | tail -1
probe=./target/release/examples/probe
[ -f "$PROBE_ROOT/file-100mb.txt" ] || "$probe" file x
for backend in native portable; do
    PROBE_REMOVED=present "$probe" checks "$backend"
    "$probe" close "$backend"
    "$probe" close "$backend" trap
    "$probe" stuck "$backend"
    "$probe" badexec "$backend"
    "$probe" halfline "$backend" close | tail -1
    "$probe" speed "$backend" first
    "$probe" speed "$backend" cat
    "$probe" speed "$backend" yes
done
"$probe" halfline portable drop
"$probe" halfline portable close-after | tail -1
"$probe" wake native
PROBE_READ=blocking "$probe" speed native cat
PROBE_READ=blocking "$probe" close native
PROBE_READ=blocking "$probe" close native trap
PROBE_READ=blocking "$probe" stuck native
sh scripts/abandon.sh
