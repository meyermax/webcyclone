#!/bin/sh
# Builds a ported plugin with cargo as the IDE would (probe "cargo under the sandbox", stage 6, decision 0124): a copy
# of its src/ next to a Cargo.toml and a Cargo.lock the IDE writes, an empty CARGO_HOME and HOME of the copy, the closed
# set of cargo-setup.sh, `env -i`, offline, and — mode `sandbox` — under sandbox-exec with build-cargo.sb.
#
#   cargo-build.sh <variant> <plugin src> <build dir> <mode> <toolchain> <set> [cargo argument...]
#
# variant: macro  — the SDK with its feature `macro`: wit-bindgen writes the bindings at every build (procedural macro);
#          file   — the bindings as a file, wit-bindgen without macros but with its build script;
#          nohost — the file, and wit-bindgen of vendor-nohost without a build script: nothing for the machine, PATH has
#                   only the toolchain, the sandbox allows no linker (question 4).
# SANDBOX_PROFILE=<file>: another profile; NO_BUILD_FALSE=1: the Cargo.toml without `build = false` (probe of a build.rs).
# mode:    sandbox | none | inherit (none, without env -i: the environment of the caller passes). NO_CLT=1: no linker of the machine, as without the Command Line Tools.
# The copy is <build dir> itself: Cargo.toml, Cargo.lock, src/, target/, cargo-home/, home/, tmp/. The messages of cargo
# (JSON) go to <build dir>/messages.jsonl, its text to <build dir>/cargo.log; the line printed: exit code, seconds,
# the module and its SHA-256.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
variant=$1 source=$2 build=$3 mode=$4 toolchain=$5 set=$6
shift 6
mkdir -p "$build"
rm -rf "$build/src" "$build/cargo-home" "$build/home" "$build/tmp"
# target/ is made by the IDE: cargo makes a missing one through a temporary directory next to it, in the copy, which the
# sandbox does not let it write.
mkdir -p "$build/cargo-home" "$build/home" "$build/tmp" "$build/target"
cp -R "$source" "$build/src"
vendor=$set/vendor
features=
case $variant in
macro) ;;
file) features='default-features = false, ' ;;
nohost)
    features='default-features = false, '
    vendor=$set/vendor-nohost
    ;;
*) echo "unknown variant $variant" >&2; exit 2 ;;
esac
cat >"$build/Cargo.toml" <<TOML
# Written by the IDE for the copy; the plugin has only its src/*.rs.
[package]
name = "acme-todo"
version = "0.1.0"
edition = "2024"
publish = false
${NO_BUILD_FALSE:+# }build = false
autobins = false
autoexamples = false
autotests = false
autobenches = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib"]

[dependencies]
webcyclone-plugin-sdk = { ${features}path = "$set/sdk" }

[lints.rust]
unsafe_code = "forbid"

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
strip = true
panic = "abort"
debug = false

[workspace]
TOML
lock=$set/Cargo.lock
[ "$variant" = macro ] || lock=$set/Cargo.lock.file
cp "$lock" "$build/Cargo.lock"

rustflags="\"--remap-path-prefix=$build=plugin\", \"--remap-path-prefix=$set=set\""
if [ "$variant" = nohost ]; then
    rustflags="$rustflags, \"-L\", \"native=$set/native\""
fi
# The linker of the machine by its path in the developer directory, and its SDK: nothing through the shims of /usr/bin.
path=$toolchain/bin
developer=$(xcode-select -p)
sdkroot=$developer/SDKs/MacOSX.sdk
linker="--config=target.aarch64-apple-darwin.linker=\"$developer/usr/bin/clang\""
# NO_CLT=1: as on a machine without the Command Line Tools.
if [ "$variant" = nohost ] || [ "${NO_CLT:-}" = 1 ]; then
    developer=/nonexistent
    sdkroot=/nonexistent
    linker="--config=target.aarch64-apple-darwin.linker=\"/nonexistent/clang\""
fi
set -- cargo build --offline --locked --release --target wasm32-wasip2 --message-format=json \
    --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$vendor\"" \
    --config "build.rustflags=[$rustflags]" "$linker" "$@"
if [ "$mode" = sandbox ]; then
    set -- /usr/bin/sandbox-exec -f "${SANDBOX_PROFILE:-$here/build-cargo.sb}" -D "TOOLCHAIN=$toolchain" -D "SET=$set" -D "BUILD=$build" \
        -D "TARGET=$build/target" \
        -D "DEVELOPER=$developer" "$@"
fi
cd "$build"
started=$(python3 -I -c 'import time; print(time.time())')
status=0
if [ "$mode" = inherit ]; then
    # The environment of the application as it is, with the same variables of the build on top: what env -i removes.
    HOME="$build/home" PATH="$path" TMPDIR="$build/tmp/" CARGO_HOME="$build/cargo-home" SDKROOT="$sdkroot" "$@" \
        >"$build/messages.jsonl" 2>"$build/cargo.log" || status=$?
else
    env -i HOME="$build/home" PATH="$path" TMPDIR="$build/tmp/" CARGO_HOME="$build/cargo-home" SDKROOT="$sdkroot" "$@" \
        >"$build/messages.jsonl" 2>"$build/cargo.log" || status=$?
fi
took=$(python3 -I -c 'import sys, time; print("%.2f" % (time.time() - float(sys.argv[1])))' "$started")
module=$build/target/wasm32-wasip2/release/acme_todo.wasm
sha=-
[ -f "$module" ] && [ "$status" = 0 ] && sha=$(shasum -a 256 "$module" | cut -c1-16)
echo "$variant $mode exit $status ${took}s module $sha"
