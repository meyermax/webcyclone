#!/bin/sh
# The modules of grammars the tests of the host of plugins run (PL-11, PL-16, docs/decisions/0080), built by the
# script of the SDK an author of a plugin uses, plugin-sdk/build-grammar.sh, from grammars of crates.io:
#
#   json.wasm     tree-sitter-json 0.24.8, the grammar of JSON of the editor
#   css.wasm      tree-sitter-css 0.23.2, with the external scanner of its author
#   hostile.wasm  the grammar of JSON with crates/plugin_host/tests/grammars/hostile.c in its lexer: it loops,
#                 takes memory, recurses or opens a file at certain characters
#
# The modules are files of the repository next to the fingerprints of their inputs (inputs.txt) and the
# licenses of the code inside of them (THIRD_PARTY_LICENSES.md), so the tests need no wasi-sdk; a test of
# webcyclone-plugin-host compares the fingerprints with the files.
#
#   scripts/build-grammar-modules.sh          build the modules, write the fingerprints and the licenses
#   scripts/build-grammar-modules.sh --check  build them again elsewhere and fail unless the bytes, the
#                                             fingerprints and the licenses are the ones in the repository; also
#                                             the format, Clippy and the tests of the guest, and cargo deny on
#                                             what the modules are built from
#   scripts/build-grammar-modules.sh --deny   only that cargo deny: an advisory comes without a change here, so
#                                             scripts/ci.sh asks it in every run
#
# Needs wasi-sdk (WASI_SDK) and the target wasm32-wasip1, cargo-about and cargo-deny for the licenses.
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)

check=no
case "$*" in
"") ;;
--check) check=yes ;;
--deny) check=deny ;;
*)
    echo "usage: $0 [--check | --deny]" >&2
    exit 2
    ;;
esac

: "${WASI_SDK:=/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}"
export WASI_SDK
out=crates/plugin_host/tests/grammars
guest=plugin-sdk/grammar
registry="${CARGO_HOME:-$HOME/.cargo}/registry"

sha() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@"
    else
        sha256sum "$@"
    fi
}

# The SHA-256 of a package of crates.io as its archive is: the checksum of Cargo.lock.
crate_sha() {
    archive=$(ls "$registry"/cache/*/"$1-$2.crate" 2>/dev/null | head -1)
    if [ -z "$archive" ]; then
        (cd "$guest" && cargo fetch --quiet >/dev/null 2>&1) || true
        archive=$(ls "$registry"/cache/*/"$1-$2.crate" | head -1)
    fi
    sha "$archive" | cut -d' ' -f1
}

# The grammar of JSON with the hostile lexer, in a folder of its own.
hostile_source() {
    source=$(ls -d "$registry"/src/*/tree-sitter-json-0.24.8 | head -1)
    rm -rf "$1"
    mkdir -p "$1"
    cp -R "$source/." "$1/"
    chmod -R u+w "$1"
    sed -i.orig 's/^name = "tree-sitter-json"$/name = "tree-sitter-hostile"/' "$1/Cargo.toml"
    cp "$out/hostile.c" "$1/src/hostile.c"
    awk '
        { print }
        /^#include "tree_sitter\/parser.h"$/ { print "#include \"hostile.c\"" }
        /^static bool ts_lex\(/ { lexer = 1 }
        lexer && /START_LEXER\(\);/ { print "  if (webcyclone_hostile(lexer)) return false;"; lexer = 0 }
    ' "$source/src/parser.c" >"$1/src/parser.c"
    rm -f "$1/Cargo.toml.orig"
    grep -q 'webcyclone_hostile(lexer)' "$1/src/parser.c"
}

build() {
    into=$1
    work=$2
    GRAMMAR_BUILD_DIR="$work" sh plugin-sdk/build-grammar.sh crates.io:tree-sitter-json@0.24.8 "$into/json.wasm"
    GRAMMAR_BUILD_DIR="$work" sh plugin-sdk/build-grammar.sh crates.io:tree-sitter-css@0.23.2 "$into/css.wasm"
    hostile_source "$work/hostile-source"
    GRAMMAR_BUILD_DIR="$work" sh plugin-sdk/build-grammar.sh "$work/hostile-source" "$into/hostile.wasm"
}

# The inputs in a fixed order; the test pl11_qa3_the_grammar_modules_are_built_from_their_sources of
# webcyclone-plugin-host reads the lines with a path.
fingerprints() {
    echo "# The inputs of the modules of grammars of the tests and the modules, SHA-256. Written by"
    echo "# scripts/build-grammar-modules.sh; a test of webcyclone-plugin-host compares the files with it."
    echo "crates.io tree-sitter-json 0.24.8 $(crate_sha tree-sitter-json 0.24.8)"
    echo "crates.io tree-sitter-css 0.23.2 $(crate_sha tree-sitter-css 0.23.2)"
    echo "wasi-sdk $(head -1 "$WASI_SDK/VERSION")"
    {
        find "$guest" -type f ! -name '.*' ! -path "$guest/target/*" | LC_ALL=C sort
        printf '%s\n' "$out/hostile.c" plugin-sdk/build-grammar.sh scripts/build-grammar-modules.sh rust-toolchain.toml
    } | while read -r file; do
        sha "$file"
    done
    for module in json css hostile; do
        printf '%s  %s\n' "$(sha "$1/$module.wasm" | cut -d' ' -f1)" "$out/$module.wasm"
    done
}

# A crate that has what is inside of the modules, the guest and both grammars, for cargo-about and cargo-deny.
contents() {
    crate="$1/licenses"
    mkdir -p "$crate/src"
    cat >"$crate/Cargo.toml" <<EOF
[package]
name = "webcyclone-grammar-modules"
version = "0.1.0"
edition = "2024"
license = "Apache-2.0"
publish = false

[workspace]

[dependencies]
webcyclone-grammar-guest = { version = "0.1.0", path = "$root/$guest" }
tree-sitter-json = "=0.24.8"
tree-sitter-css = "=0.23.2"
EOF
    echo "fn main() {}" >"$crate/src/main.rs"
    cp "$guest/Cargo.lock" "$crate/Cargo.lock"
}

deny() {
    (cd "$crate" && cargo deny --config "$root/deny.toml" check)
}

# The licenses of the crates inside the modules, read by cargo-about with the settings of the root. The code of C of
# tree-sitter and of the grammars is in these crates.
licenses() {
    contents "$1"
    (cd "$crate" && cargo about generate --fail --config "$root/about.toml" --output-file "$2.raw" "$root/about.hbs" \
        2>"$2.messages") || {
        cat "$2.messages" >&2
        exit 1
    }
    tr -d '\r' <"$2.raw" | sed \
        -e 's|generated by `scripts/update-licenses.sh`|generated by `scripts/build-grammar-modules.sh`|' \
        -e 's|^It lists the crates from which WebCyclone is built, for all target platforms,.*|It lists the crates from which the modules of grammars of the tests, `json.wasm`, `css.wasm` and `hostile.wasm`, are built: tree-sitter with its code of C, the grammars with theirs and what the guest of `plugin-sdk/grammar` uses.|' \
        >"$2"
    rm -f "$2.raw" "$2.messages"
    if [ "$check" = yes ]; then
        deny
    fi
}

if [ "$check" = deny ]; then
    contents "$root/target/grammar-modules-deny"
    deny
    exit 0
fi

if [ "$check" = no ]; then
    work="$root/target/grammar-modules"
    build "$out" "$work"
    fingerprints "$out" >"$out/inputs.txt"
    licenses "$work" "$root/$out/THIRD_PARTY_LICENSES.md"
    ls -l "$out"/*.wasm
    exit 0
fi

(cd "$guest" && cargo fmt --check)
(cd "$guest" && cargo clippy --locked --all-targets --target-dir "$root/target/grammar-modules-check" -- -D warnings)
(cd "$guest" && cargo test --locked --target-dir "$root/target/grammar-modules-check")
work="$root/target/grammar-modules-check"
mkdir -p "$work/out"
build "$work/out" "$work"
for module in json css hostile; do
    if ! cmp -s "$work/out/$module.wasm" "$out/$module.wasm"; then
        echo "$out/$module.wasm is not what its sources build: $(sha "$work/out/$module.wasm" | cut -d' ' -f1) was" \
            "built, $(sha "$out/$module.wasm" | cut -d' ' -f1) is in the repository; run sh $0" >&2
        exit 1
    fi
done
expected=$(fingerprints "$out")
if [ "$expected" != "$(cat "$out/inputs.txt")" ]; then
    echo "$out/inputs.txt does not list the inputs as they are; run sh $0:" >&2
    echo "$expected" | diff "$out/inputs.txt" - >&2 || true
    exit 1
fi
licenses "$work" "$work/THIRD_PARTY_LICENSES.md"
if ! diff -u "$out/THIRD_PARTY_LICENSES.md" "$work/THIRD_PARTY_LICENSES.md" >&2; then
    echo "$out/THIRD_PARTY_LICENSES.md is out of date; run sh $0" >&2
    exit 1
fi
echo "build-grammar-modules.sh: the modules are what their sources build"
