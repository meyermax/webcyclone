#!/bin/sh
# Measures the startup, the memory and the editor (opening a large file, the latency of typing) of the release
# build and adds a row to docs/benchmarks/trend.tsv (QA-1). There are no limits: it fails when the
# application does not start or cannot be measured, not because of the numbers. How it is measured:
# docs/decisions/0014, the editor: docs/decisions/0023.
#
#   scripts/benchmark.sh          about eight minutes besides the build
#   scripts/benchmark.sh --quick  a few launches that check that it works, no row
#
# It opens windows, so it needs a graphical session with the screen unlocked. Leave the screen and the
# keyboard alone while it runs; mains power and a quiet machine make the numbers comparable.
set -eu
cd "$(dirname "$0")/.."

# Without the dev-dependencies, so it is what users get.
cargo build --release --locked -p webcyclone-app --bin webcyclone
cargo run --quiet --locked -p webcyclone-app-benchmark -- "$@" \
    "${CARGO_TARGET_DIR:-target}/release/webcyclone" .
