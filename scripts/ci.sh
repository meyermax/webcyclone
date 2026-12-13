#!/bin/sh
# Local CI (QA-1): every check that must pass before a commit. Stops at the first failed step,
# names it and returns a non-zero code.
#
#   scripts/ci.sh              all the checks except the benchmark
#   scripts/ci.sh --benchmark  the benchmark too: the full CI of QA-1. It fails when a number is beyond
#                              its target (docs/decisions/0034), with a line that names the number, what
#                              the run got and the target
#
# The benchmark is not a part of every run (docs/decisions/0014): it needs a release build, the screen
# and a quiet machine, the network once, and it opens windows for about 14 minutes. With it come the tests
# in real windows of macOS (docs/decisions/0043): the tab bar of the system (patch 0008 of
# gpui-pre-macos), the keys of the keymap through AppKit with the menu and the tabs of the system, the order
# of the tabs after a restart. They make the application the active one for about two minutes.
#
# Needs cargo-deny, cargo-about (the version is in scripts/update-licenses.sh), cargo-nextest (0.9.152 or
# later: cargo install cargo-nextest --locked), git and, to download the archives of third_party once,
# curl.
set -eu
cd "$(dirname "$0")/.."

benchmark=no
case "$*" in
"") ;;
--benchmark) benchmark=yes ;;
*)
    echo "usage: $0 [--benchmark]" >&2
    exit 2
    ;;
esac

# With this variable the check of the plugin API (AR-2) would write the generated file instead of
# comparing it, and pass.
unset WEBCYCLONE_UPDATE_PLUGIN_API

# The tests of the real language server and the acceptance scenario of criterion 2 of stage 2 download
# TypeScript once (into target/tmp/lsp-downloads) and fail when it cannot be downloaded. A run without the
# network on purpose: WEBCYCLONE_OFFLINE=1 sh scripts/ci.sh; they say SKIPPED and pass, and so does the run,
# with a line about it at the end.
offline=${WEBCYCLONE_OFFLINE:-}

times=
step() {
    step_name=$1
    shift
    printf '\n== %s\n' "$step_name"
    began=$(date +%s)
    if ! "$@"; then
        printf '\nci.sh: step failed: %s\n' "$step_name" >&2
        exit 1
    fi
    times="$times$(printf '%5d s  %s' "$(($(date +%s) - began))" "$step_name")
"
}

# The compiler does not silence a package on this disk the way it silences one of the registry, and
# -D warnings is for the members of the workspace only: for them a warning is an error, so what is left is
# about the copies in third_party. The files are built by the step before, this shows its messages again.
no_warnings() {
    messages=$(cargo clippy --workspace --all-targets --locked -- -D warnings 2>&1) || {
        echo "$messages" >&2
        return 1
    }
    if echo "$messages" | grep -q '^warning'; then
        echo "$messages" >&2
        return 1
    fi
}

# cargo-deny has no advisories for a package on this disk: it looks for those of a registry only.
no_advisories() {
    database=
    for crates in "${CARGO_HOME:-$HOME/.cargo}"/advisory-dbs/*/crates; do
        [ -d "$crates" ] || continue
        database=$crates
        while read -r name version _; do
            if [ -d "$crates/$name" ]; then
                echo "third_party/$name $version: read the advisories in $crates/$name" >&2
                return 1
            fi
        done <third_party/archives.txt
    done
    if [ -z "$database" ]; then
        echo "no database of advisories, cargo deny check must have downloaded it" >&2
        return 1
    fi
}

step "third-party copies (QA-3)" sh scripts/update-third-party.sh --check
step "format" cargo fmt --all --check
step "clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
step "warnings of the third-party copies" no_warnings
# The tests of the builds of ports of plugins run on a real toolchain of Rust (docs/decisions/0127): the one
# WEBCYCLONE_TEST_RUST_TOOLCHAIN names (its root, where bin/cargo is), or the one the installer of the application
# puts once into target/tmp/rust-toolchain — 138 MB from static.rust-lang.org, the sha512 of the application. Without
# either, offline, they say SKIPPED and pass, with a line about it at the end.
rust_toolchain=
test_rust_toolchain() {
    output=$(cargo run --quiet --locked -p webcyclone-core --features testing --example install_rust_toolchain -- \
        target/tmp/rust-toolchain) || {
        echo "$output" >&2
        return 1
    }
    rust_toolchain=$(echo "$output" | tail -n 1)
}
if [ -z "${WEBCYCLONE_TEST_RUST_TOOLCHAIN:-}" ] && [ "$offline" != 1 ]; then
    step "toolchain of Rust for the tests of the builds of ports (AG-13)" test_rust_toolchain
    WEBCYCLONE_TEST_RUST_TOOLCHAIN=$rust_toolchain
    export WEBCYCLONE_TEST_RUST_TOOLCHAIN
fi
# cargo-nextest runs the test binaries at the same time, every test in a process of its own; cargo test
# runs the binaries one after another (docs/decisions/0031). It does not run the tests of the
# documentation, so they have a step.
tests() {
    if ! cargo nextest --version >/dev/null 2>&1; then
        echo "cargo-nextest is not installed: cargo install cargo-nextest --locked" >&2
        return 1
    fi
    if ! cargo nextest run --workspace --locked; then
        echo "ci.sh: tests failed, see the lines FAIL and TIMEOUT above. TIMEOUT is a test that ran past its" \
            "limit (.config/nextest.toml) and was ended together with the processes it started" >&2
        return 1
    fi
}
step "tests" tests
# The WASM module of the converter of TypeScript is a file of the repository (docs/decisions/0072). The test
# pl1_the_module_is_built_from_the_sources_of_the_repository of the step above compares its inputs everywhere;
# where the target wasm32-wasip1 is installed the module is built again and compared byte for byte.
if [ -d "$(rustc --print sysroot)/lib/rustlib/wasm32-wasip1" ]; then
    step "the module of the converter of TypeScript (PL-1)" sh scripts/build-plugin-typescript.sh --check
fi
step "tests of the documentation" cargo test --workspace --doc --locked
step "dependency policy (QA-3)" cargo deny --locked check
step "advisories of the third-party copies (QA-3)" no_advisories
step "third-party licenses (QA-3)" sh scripts/update-licenses.sh --check
# The engine module of third-party plugins is built from its sources (docs/decisions/0071). A test of
# webcyclone-plugin-host compares the fingerprints of its inputs on every machine; where wasi-sdk and the target
# wasm32-wasip2 are, the module is built again here and its bytes compared.
engine_module() {
    sysroot=$(rustc --print sysroot)
    if [ -x "${WASI_SDK:-/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}/bin/clang" ] &&
        [ -d "$sysroot/lib/rustlib/wasm32-wasip2" ]; then
        sh scripts/build-plugin-engine.sh --check
    else
        echo "no wasi-sdk or no target wasm32-wasip2: the module is not built again, the test of its inputs ran"
    fi
}
step "engine module of the plugins (PL-17, QA-3)" engine_module
# The modules in Rust of the tests of the host are built by cargo from the closed set the host carries, as the
# application builds the version of a plugin (docs/decisions/0126). A test of webcyclone-plugin-host compares the
# fingerprints of their inputs on every machine; where the target wasm32-wasip2 is, they are built again here and
# their bytes compared, and wit-bindgen of the set with the package of crates.io.
rust_modules() {
    sysroot=$(rustc --print sysroot)
    if [ -d "$sysroot/lib/rustlib/wasm32-wasip2" ] &&
        ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/wit-bindgen-0.63.0 >/dev/null 2>&1; then
        sh scripts/build-rust-modules.sh --check
    else
        echo "no target wasm32-wasip2 or no wit-bindgen 0.63.0 in the registry: the modules are not built again," \
            "the test of their inputs ran"
    fi
}
step "modules in Rust of the tests (AG-13, QA-3)" rust_modules
# The modules of grammars that the tests of the host of plugins run are built by the script of the SDK from grammars
# of crates.io (docs/decisions/0080). A test of webcyclone-plugin-host compares the fingerprints of their inputs on
# every machine; where wasi-sdk and the target wasm32-wasip1 are, they are built again here and their bytes compared.
grammar_modules() {
    sysroot=$(rustc --print sysroot)
    if [ -x "${WASI_SDK:-/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}/bin/clang" ] &&
        [ -d "$sysroot/lib/rustlib/wasm32-wasip1" ]; then
        sh scripts/build-grammar-modules.sh --check
    else
        echo "no wasi-sdk or no target wasm32-wasip1: the modules are not built again, the test of their inputs ran"
    fi
}
step "grammar modules of the tests (PL-11, QA-3)" grammar_modules

# AR-1: the application builds without each built-in plugin, one by one, and without all of them. The
# plugin in crates/builtin/<name> is behind the feature builtin-<name>, with `-` for `_`;
# crates/app/tests/policy/architecture.rs checks that.
#
# The check comes first: it is the build of the product, without the dev-dependencies. Clippy compiles
# the tests of these builds too, but they are not run: every test runs once, in the step "tests"
# (docs/decisions/0027). That the application starts with no built-in plugin registered is a test of that
# step: ar1_the_application_starts_without_built_in_plugins.
check_app() {
    without=$1
    set -- -p webcyclone-app --locked --no-default-features --features "$2"
    step "build of the app without $without (AR-1)" cargo check "$@"
    step "clippy of the app without $without (AR-1)" cargo clippy "$@" --all-targets -- -D warnings
}

plugins=
for dir in crates/builtin/*/; do
    plugins="$plugins $(basename "$dir" | tr _ -)"
done
for removed in $plugins; do
    features=
    for plugin in $plugins; do
        if [ "$plugin" != "$removed" ]; then
            features="$features,builtin-$plugin"
        fi
    done
    check_app "the built-in plugin $removed" "${features#,}"
done
check_app "built-in plugins" ""

if [ "$benchmark" = yes ]; then
    if [ "$(uname -s)" = Darwin ]; then
        step "real windows: tabs, keys and menu of macOS (UI-1, UI-8)" \
            cargo nextest run --locked -p webcyclone-app --test system_tabs --test system_keys \
            --run-ignored only --no-fail-fast
    fi
    step "benchmark (QA-1)" sh scripts/benchmark.sh
fi

printf '\n%s' "$times"
if [ "$benchmark" = no ]; then
    printf 'not run  benchmark (QA-1) and the tests in real windows (UI-1, UI-8): scripts/ci.sh --benchmark\n'
fi
if [ "$offline" = 1 ]; then
    printf 'WEBCYCLONE_OFFLINE=1: a test whose package could not be downloaded is skipped, SKIPPED in its output\n'
fi
if [ -z "${WEBCYCLONE_TEST_RUST_TOOLCHAIN:-}" ]; then
    printf 'no toolchain of Rust: the tests of the builds of ports are skipped, SKIPPED in their output\n'
fi
printf '\nci.sh: all steps passed\n'
