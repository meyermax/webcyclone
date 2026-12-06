#!/bin/sh
# The tests of the probe against a copy of the product with patched/host.diff applied: the instances of the host
# read the clocks and the random bytes of WASI from a recording (AG-11). The product in the repository is not
# changed: the copy is made in a directory outside of it.
#
#   sh patched/run.sh <directory for the copy> [arguments of cargo test]
#
# CARGO_TARGET_DIR is used as it is; a target directory of its own is better: the copy is other crates for cargo.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
repository=$(cd "$here/../../.." && pwd)
copy=${1:?the directory for the copy}
shift
rm -rf "$copy"
mkdir -p "$copy/prototype/stage5"
# Only what the probe builds: the crates it depends on and the WIT files of the engine.
(cd "$repository" && git archive HEAD Cargo.toml Cargo.lock rust-toolchain.toml crates/plugin_host crates/plugin_api \
    crates/core crates/plugin_typescript crates/plugin_engine/wit) | tar -x -C "$copy"
(cd "$copy" && git apply "$here/patched/host.diff")
# The probe as it is in the working copy, without its build.
(cd "$here" && tar -c --exclude ./target .) | (mkdir -p "$copy/prototype/stage5/recording" && tar -x -C "$copy/prototype/stage5/recording")
cd "$copy/prototype/stage5/recording"
cargo test --features patched "$@"
