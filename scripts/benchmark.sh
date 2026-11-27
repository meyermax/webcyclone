#!/bin/sh
# Measures the release build (QA-1): the startup, the memory, the editor (opening a large file, the latency
# of typing), the same with the language server on the reference project, and Search Everywhere on a
# project of 100 thousand files. Adds a row to docs/benchmarks/trend.tsv and fails when a number is beyond
# the target of decision 2 of the plan of stage 2, or when the application does not start or cannot be
# measured. How it is measured: docs/decisions/0014, 0023 and 0034.
#
#   scripts/benchmark.sh          about 14 minutes besides the build and the first download
#   scripts/benchmark.sh --quick  two minutes of launches that check that it works: no row, no targets
#
# The reference project (microsoft/TypeScript of a release tag, 34 MB to download, 631 MB unpacked) and
# the language server (TypeScript 7 of the plugin lsp, 10 MB, 26 MB unpacked) are downloaded once, with
# their sums, into
# target/benchmark; later runs take them from there. The project of 100 thousand files is written into the
# temporary directory and removed after the run.
#
# It opens windows, so it needs a graphical session with the screen unlocked. Leave the screen and the
# keyboard alone while it runs; mains power and a quiet machine make the numbers comparable. A busy
# machine is said and marked in the row: whether such a run counts is for a person to decide.
set -eu
cd "$(dirname "$0")/.."

target=${CARGO_TARGET_DIR:-target}
# Without the dev-dependencies, so it is what users get.
cargo build --release --locked -p webcyclone-app --bin webcyclone
cargo run --quiet --locked -p webcyclone-app-benchmark -- "$@" \
    "$target/release/webcyclone" . "$target/benchmark"
