#!/bin/sh
# Local CI (QA-1): every check that must pass before a commit. Stops at the first failed step,
# names it and returns a non-zero code.
#
#   scripts/ci.sh              all the checks except the benchmark
#   scripts/ci.sh --benchmark  the benchmark too: the full CI of QA-1
#
# The benchmark is not a part of every run (docs/decisions/0014): it needs a release build, the screen
# and a quiet machine, and it opens windows for a minute or two.
#
# Needs cargo-deny and cargo-about (the version is in scripts/update-licenses.sh).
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

step "format" cargo fmt --all --check
step "clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
step "tests" cargo test --workspace --locked
step "dependency policy (QA-3)" cargo deny --locked check
step "third-party licenses (QA-3)" sh scripts/update-licenses.sh --check

# AR-1: the application builds and passes its tests without each built-in plugin, one by one, and without
# all of them. The plugin in crates/builtin/<name> is behind the feature builtin-<name>, with `-` for `_`;
# crates/app/tests/policy/architecture.rs checks that.
#
# The check comes first: it is the build of the product, without the dev-dependencies.
check_app() {
    without=$1
    set -- -p webcyclone-app --locked --no-default-features --features "$2"
    step "build of the app without $without (AR-1)" cargo check "$@"
    step "clippy of the app without $without (AR-1)" cargo clippy "$@" --all-targets -- -D warnings
    step "tests of the app without $without (AR-1)" cargo test "$@"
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
    step "benchmark (QA-1)" sh scripts/benchmark.sh
fi

printf '\n%s' "$times"
if [ "$benchmark" = no ]; then
    printf 'not run  benchmark (QA-1): scripts/ci.sh --benchmark\n'
fi
printf '\nci.sh: all steps passed\n'
