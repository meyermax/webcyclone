#!/bin/sh
# Local CI (QA-1): every check that must pass before a merge. Stops at the first failed step, names it and returns a
# non-zero code; Ctrl+C ends what runs, with everything it started.
#
#   scripts/ci.sh            every check: the condition of a merge
#   scripts/ci.sh --quick    for the work on a change: the format, Clippy, one build of AR-1 and the tests. It says at
#                            the end that the run is not complete
#
# The order (docs/decisions/0172): what is cheap and fails most often comes first, the tests come last. What does not
# wait for the lock of target/debug — the policy of the dependencies, the licenses, the modules of the plugins — runs
# beside the builds; its output is printed whole when it is over. Nothing runs beside the tests: some of them have limits
# of time.
#
# The headless benchmark (scripts/benchmark.sh) is not a step here: it runs once, at a release, and
# scripts/package-macos.sh makes no disk image when a number is beyond its limit (docs/decisions/0172, the word of the
# owner).
#
# The branch of stage R has no GPUI (docs/decisions/0155): the window is on Rune and is checked without a window —
# the tests on Rune's headless runtime and the scenarios of `--script` with their golden texts
# (crates/app/tests/scenarios). What only a real window shows — the system material, the menus and the tabs of the
# system, input methods, a drag from Finder — is a short list in the report of each station, not a step here.
#
# Needs cargo-deny, cargo-about (the version is in scripts/update-licenses.sh), cargo-nextest (0.9.152 or
# later: cargo install cargo-nextest --locked) and git; the network, when Cargo has not fetched the revision of Rune
# (scripts/update-third-party.sh).
set -eu
cd "$(dirname "$0")/.."

quick=
case "$*" in
"") ;;
--quick) quick=1 ;;
*)
    echo "usage: $0 [--quick]" >&2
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

# The steps. Each runs in a process group of its own (`set -m`), so that a run that fails or is interrupted ends the
# group: cargo with its compilers, nextest, which ends the tests it started. The files of step N are in $steps: N.name,
# N.group, N.log (only of a step beside the others) and, when it is over, N.done with its code and its seconds.
steps=$(mktemp -d)
count=0
beside=
times=
began_all=$(date +%s)

run_step() {
    run_number=$1
    shift
    run_began=$(date +%s)
    run_code=0
    "$@" || run_code=1
    echo "$run_code $(($(date +%s) - run_began))" >"$steps/$run_number.part"
    mv "$steps/$run_number.part" "$steps/$run_number.done"
}

launch() { # <where its output goes: a file or -> <name> <command…>
    count=$((count + 1))
    launch_log=$1
    printf '%s\n' "$2" >"$steps/$count.name"
    shift 2
    set -m
    if [ "$launch_log" = - ]; then
        run_step "$count" "$@" </dev/null &
    else
        run_step "$count" "$@" </dev/null >"$launch_log" 2>&1 &
    fi
    echo $! >"$steps/$count.group"
    set +m
}

is_over() {
    [ -e "$steps/$1.done" ] || ! kill -0 "$(cat "$steps/$1.group")" 2>/dev/null
}

# The process groups that a step made besides its own.
groups_of() { # <pid of the step>
    ps -Ao pid=,ppid=,pgid= | awk -v root="$1" '
        { parent[$1] = $2; group[$1] = $3 }
        END {
            for (pid in parent) {
                up = pid
                for (n = 0; up != root && up > 1 && up in parent && n < 64; n++) up = parent[up]
                if (up == root && group[pid] != root) print group[pid]
            }
        }' | sort -u
}
# Ends the steps that still run. nextest gives its tests ten seconds to end (.config/nextest.toml). A build of the core
# has a group of its own and its watchdog is in the test: when the test is killed, a build without end stays for ever
# (ag13_rel1_the_watchdog_stops_the_builds_without_end), so what the step started is written down before and ended after.
stop_steps() {
    trap '' INT TERM HUP
    for file in "$steps"/*.group; do
        [ -e "$file" ] && [ ! -e "${file%.group}.done" ] || continue
        group=$(cat "$file")
        started=$(groups_of "$group")
        kill -TERM -- "-$group" 2>/dev/null || continue
        tries=0
        while kill -0 -- "-$group" 2>/dev/null; do
            tries=$((tries + 1))
            if [ $tries -gt 150 ]; then
                kill -KILL -- "-$group" 2>/dev/null || true
                break
            fi
            started="$started $(groups_of "$group")"
            sleep 0.1
        done
        for left in $started; do
            kill -KILL -- "-$left" 2>/dev/null || true
        done
    done
}
trap 'stop_steps; rm -rf "$steps"' EXIT
trap 'echo "ci.sh: interrupted" >&2; exit 130' INT
trap 'echo "ci.sh: interrupted" >&2; exit 143' TERM
trap 'exit 129' HUP

# Takes the result of a step that is over: its line for the table at the end, or the end of the run.
take() {
    name=$(cat "$steps/$1.name")
    code=1
    seconds=0
    if [ -e "$steps/$1.done" ]; then
        read -r code seconds <"$steps/$1.done"
    fi
    if [ -e "$steps/$1.log" ]; then
        # The step in front, when one runs, ends first: the reason of the failure is the last thing on the screen.
        [ "$code" = 0 ] || stop_steps
        printf '\n== %s (beside the others)\n' "$name"
        cat "$steps/$1.log"
        name="$name, beside the others"
    fi
    if [ "$code" != 0 ]; then
        printf '\nci.sh: step failed: %s\n' "$name" >&2
        exit 1
    fi
    times="$times$(printf '%5d s  %s' "$seconds" "$name")
"
}

look_beside() {
    left=
    for number in $beside; do
        if is_over "$number"; then
            take "$number"
        else
            left="$left $number"
        fi
    done
    beside=$left
}

# Runs a step in front: its output is the output of the run.
step() {
    printf '\n== %s\n' "$1"
    launch - "$@"
    front=$count
    while [ -n "$beside" ] && ! is_over "$front"; do
        sleep 0.1
        look_beside
    done
    wait "$(cat "$steps/$front.group")" 2>/dev/null || true
    take "$front"
}

# Starts a step beside the ones in front.
step_beside() {
    launch "$steps/$((count + 1)).log" "$@"
    beside="$beside $count"
}

join_beside() {
    while [ -n "$beside" ]; do
        look_beside
        [ -z "$beside" ] || sleep 0.1
    done
}

# -D warnings is for the members of the workspace only, and Cargo warns about the manifests without failing (an unused
# dependency of the workspace) and about the copy of Rune in third_party: a warning left is an error too. The files are
# built by the step before, this shows its messages again.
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

# cargo-deny has no advisories for a package on this disk: it looks for those of a registry only. The crates of Rune are
# from git, but the name of a copy may be the one of a crate with an advisory.
no_advisories() {
    database=
    for crates in "${CARGO_HOME:-$HOME/.cargo}"/advisory-dbs/*/crates; do
        [ -d "$crates" ] || continue
        database=$crates
        for copy in third_party/*/crates/*/; do
            name=$(basename "$copy")
            if [ -d "$crates/$name" ]; then
                echo "$copy: read the advisories in $crates/$name" >&2
                return 1
            fi
        done
    done
    if [ -z "$database" ]; then
        echo "no database of advisories, cargo deny check must have downloaded it" >&2
        return 1
    fi
}

# The modules of WASM in the repository are built again from their sources and compared byte for byte when something they
# are built from changed since the last time that passed in this checkout: their sources and fingerprints, the scripts,
# the settings of the licenses, the module itself, the versions of the tools. The state is in target/ci, so a new checkout
# and a deleted target build them. Without a change the same build gives the same bytes; the tests compare the
# fingerprints of the inputs in every run (docs/decisions/0172).
wasi_sdk=${WASI_SDK:-/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}
module_state() {
    {
        rustc -vV
        cargo --version
        cargo about --version
        cat "$wasi_sdk/VERSION" 2>/dev/null || echo "no wasi-sdk"
        find "$@" rust-toolchain.toml -type f ! -path '*/target/*' ! -name .DS_Store | LC_ALL=C sort |
            xargs shasum -a 256
    } | shasum -a 256 | cut -d' ' -f1
}
module_built() { # <name> <script> <what it is built from…>
    built_name=$1
    built_script=$2
    shift
    state=$(module_state "$@")
    if [ "$(cat "target/ci/$built_name.built" 2>/dev/null)" = "$state" ]; then
        echo "$built_name: built again and compared before, nothing it is built from has changed since"
        return
    fi
    sh "$built_script" --check || return 1
    mkdir -p target/ci
    # Not when a file changed during the build: the state is the one that was built.
    if [ "$(module_state "$@")" = "$state" ]; then
        echo "$state" >"target/ci/$built_name.built"
    fi
}
has_target() {
    [ -d "$(rustc --print sysroot)/lib/rustlib/$1" ]
}

# The WASM module of the converter of TypeScript is a file of the repository (docs/decisions/0072). The test
# pl1_the_module_is_built_from_the_sources_of_the_repository compares its inputs everywhere; where the target
# wasm32-wasip1 is installed the module is built again and compared byte for byte.
typescript_module() {
    if has_target wasm32-wasip1; then
        module_built plugin-typescript scripts/build-plugin-typescript.sh crates/plugin_typescript/guest \
            crates/plugin_typescript/module about.toml about.hbs
    else
        echo "no target wasm32-wasip1: the module is not built again, the test of its inputs runs"
    fi
}
# The engine module of third-party plugins is built from its sources (docs/decisions/0071). A test of
# webcyclone-plugin-host compares the fingerprints of its inputs on every machine; where wasi-sdk and the target
# wasm32-wasip2 are, the module is built again here and its bytes compared.
engine_module() {
    if [ -x "$wasi_sdk/bin/clang" ] && has_target wasm32-wasip2; then
        module_built plugin-engine scripts/build-plugin-engine.sh crates/plugin_engine crates/plugin_api/wit \
            crates/plugin_host/engine
    else
        echo "no wasi-sdk or no target wasm32-wasip2: the module is not built again, the test of its inputs runs"
    fi
}
# The modules in Rust of the tests of the host are built by cargo from the closed set the host carries, as the
# application builds the version of a plugin (docs/decisions/0126). A test of webcyclone-plugin-host compares the
# fingerprints of their inputs on every machine; where the target wasm32-wasip2 is, they are built again here and
# their bytes compared, and wit-bindgen of the set with the package of crates.io.
rust_modules() {
    if has_target wasm32-wasip2 &&
        ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/wit-bindgen-0.63.0 >/dev/null 2>&1; then
        module_built rust-modules scripts/build-rust-modules.sh crates/plugin_host/set crates/plugin_host/set.tar.gz \
            crates/plugin_host/tests/rust_guest/modules
    else
        echo "no target wasm32-wasip2 or no wit-bindgen 0.63.0 in the registry: the modules are not built again," \
            "the test of their inputs runs"
    fi
}
# The modules of grammars that the tests of the host of plugins run are built by the script of the SDK from grammars
# of crates.io (docs/decisions/0080). A test of webcyclone-plugin-host compares the fingerprints of their inputs on
# every machine; where wasi-sdk and the target wasm32-wasip1 are, they are built again here and their bytes compared.
# A crate with a Cargo.lock of its own, which ships inside the product as a module of WASM: the graph of the workspace
# does not have it. It is looked at for the target of the module and for this computer, where its build scripts run;
# deny.toml has the targets of the application.
deny_module() { # <directory> <target of the module>
    printf '\n%s\n' "$1"
    cargo deny --target "$2" --target "$(rustc -vV | sed -n 's/^host: //p')" --manifest-path "$1/Cargo.toml" \
        --config deny.toml --locked check
}
# One after the other: cargo-deny locks the database of advisories, and one that waits for another gives up after a time.
# The test qa3_the_dependency_policy_covers_every_lock_of_the_product looks for a lock that is not here.
dependency_policy() {
    cargo deny --locked check &&
        deny_module crates/plugin_engine wasm32-wasip2 &&
        deny_module crates/plugin_typescript/guest wasm32-wasip1 &&
        sh scripts/build-grammar-modules.sh --deny
}
grammar_modules() {
    if [ -x "$wasi_sdk/bin/clang" ] && has_target wasm32-wasip1; then
        module_built grammar-modules scripts/build-grammar-modules.sh plugin-sdk/grammar plugin-sdk/build-grammar.sh \
            crates/plugin_host/tests/grammars about.toml about.hbs
    else
        echo "no wasi-sdk or no target wasm32-wasip1: the modules are not built again, the test of their inputs runs"
    fi
}

# The tests of the builds of ports of plugins run on a real toolchain of Rust (docs/decisions/0127): the one
# WEBCYCLONE_TEST_RUST_TOOLCHAIN names (its root, where bin/cargo is), or the one the installer of the application
# puts once into target/tmp/rust-toolchain — 138 MB from static.rust-lang.org, the sha512 of the application. Without
# either, offline, they say SKIPPED and pass, with a line about it at the end.
test_rust_toolchain() {
    output=$(cargo run --quiet --locked -p webcyclone-core --features testing --example install_rust_toolchain -- \
        target/tmp/rust-toolchain) || {
        echo "$output" >&2
        return 1
    }
    echo "$output" | tail -n 1 >"$steps/rust-toolchain"
}

# cargo-nextest runs the test binaries at the same time, every test in a process of its own; cargo test
# runs the binaries one after another (docs/decisions/0031). It does not run the tests of the
# documentation, so they have a step. The threads and what runs first are in .config/nextest.toml.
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

# AR-1: the application builds without each built-in plugin, one by one, and without all of them. The
# plugin in crates/builtin/<name> is behind the feature builtin-<name>, with `-` for `_`;
# crates/app/tests/policy/architecture.rs checks that.
#
# Clippy compiles the tests of these builds too, but they are not run: every test runs once, in the step "tests"
# (docs/decisions/0027). That the window opens a project with no built-in plugin registered is a test of that
# step: the tests of crates/ui open their projects with the plugins of the core only (`TestProject::new`).
app_without() { # <what is left out> <the features that stay>
    step "the app without $1 (AR-1)" cargo clippy -p webcyclone-app --locked --no-default-features --features "$2" \
        --all-targets -- -D warnings
}

if [ -z "$quick" ]; then
    step "third-party copies (QA-3, RS-11)" sh scripts/update-third-party.sh --check
fi
step "format" cargo fmt --all --check
if [ -z "$quick" ]; then
    step_beside "dependency policy, of the modules of the plugins too (QA-3, PL-11)" dependency_policy
    step_beside "third-party licenses (QA-3)" sh scripts/update-licenses.sh --check
    step_beside "the module of the converter of TypeScript (PL-1)" typescript_module
    step_beside "engine module of the plugins (PL-17, QA-3)" engine_module
    step_beside "modules in Rust of the tests (AG-13, QA-3)" rust_modules
    step_beside "grammar modules of the tests (PL-11, QA-3)" grammar_modules
fi
step "clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
if [ -z "$quick" ]; then
    step "no warnings" no_warnings
    # The product as it ships: without the dev-dependencies, which turn on the features `testing` of our crates in every
    # build with the tests. Code of the product that needs them passes Clippy and the tests, and fails here.
    step "the app without the features of its tests (AR-1)" cargo check -p webcyclone-app --locked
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
        app_without "the built-in plugin $removed" "${features#,}"
    done
fi
app_without "built-in plugins" ""
if [ -z "$quick" ]; then
    step "tests of the documentation" cargo test --workspace --doc --locked
    join_beside
    step "advisories of the third-party copies (QA-3, RS-11)" no_advisories
fi
if [ -z "${WEBCYCLONE_TEST_RUST_TOOLCHAIN:-}" ] && [ "$offline" != 1 ]; then
    step "toolchain of Rust for the tests of the builds of ports (AG-13)" test_rust_toolchain
    WEBCYCLONE_TEST_RUST_TOOLCHAIN=$(cat "$steps/rust-toolchain")
    export WEBCYCLONE_TEST_RUST_TOOLCHAIN
fi
step "tests" tests

printf '\n%s%5d s  the whole run\n' "$times" "$(($(date +%s) - began_all))"
if [ "$offline" = 1 ]; then
    printf 'WEBCYCLONE_OFFLINE=1: a test whose package could not be downloaded is skipped, SKIPPED in its output\n'
fi
if [ -z "${WEBCYCLONE_TEST_RUST_TOOLCHAIN:-}" ]; then
    printf 'no toolchain of Rust: the tests of the builds of ports are skipped, SKIPPED in their output\n'
fi
if [ -n "$quick" ]; then
    printf '\nci.sh --quick: the steps of a quick run passed. THE RUN IS NOT COMPLETE: no dependency policy, licenses,\n'
    printf 'third-party copies, modules of the plugins, tests of the documentation, and one build of AR-1 of all.\n'
    printf 'Before a merge: sh scripts/ci.sh\n'
else
    printf '\nci.sh: all steps passed\n'
fi
