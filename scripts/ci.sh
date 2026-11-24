#!/bin/sh
# Local CI (QA-1): every check that must pass before a commit. Stops at the first failed step,
# names it and returns a non-zero code.
#
# Needs cargo-deny and cargo-about (the version is in scripts/update-licenses.sh).
set -eu
cd "$(dirname "$0")/.."

step() {
    name=$1
    shift
    printf '\n== %s\n' "$name"
    if ! "$@"; then
        printf '\nci.sh: step failed: %s\n' "$name" >&2
        exit 1
    fi
}

step "format" cargo fmt --all --check
step "clippy" cargo clippy --workspace --all-targets --locked -- -D warnings
step "tests" cargo test --workspace --locked
step "dependency policy (QA-3)" cargo deny --locked check
step "third-party licenses (QA-3)" sh scripts/update-licenses.sh --check

# AR-1: the application builds without each built-in plugin, one by one, and without all of them.
# The plugin in crates/builtin/<name> is behind the feature builtin-<name>, with `-` for `_`;
# crates/app/tests/policy/architecture.rs checks that.
plugins=
for dir in crates/builtin/*/; do
    plugins="$plugins $(basename "$dir" | tr _ -)"
done
for without in $plugins; do
    features=
    for plugin in $plugins; do
        if [ "$plugin" != "$without" ]; then
            features="$features,builtin-$plugin"
        fi
    done
    step "app without the built-in plugin $without (AR-1)" \
        cargo check -p webcyclone-app --locked --no-default-features --features "${features#,}"
done
step "app without built-in plugins (AR-1)" \
    cargo check -p webcyclone-app --locked --no-default-features

printf '\nci.sh: all steps passed\n'
