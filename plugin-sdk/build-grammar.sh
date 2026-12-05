#!/bin/sh
# Builds the WASM module of a grammar of tree-sitter for a language of a plugin (PL-11, docs/decisions/0080): the
# grammar, the runtime of tree-sitter and the guest of plugin-sdk/grammar in one module of wasm32-wasip1, which
# the host of plugins runs with its limits. The module goes into the folder of the plugin, and the contribution
# `language` names it in `grammar.module`, next to the queries `grammar.highlights` and `grammar.folds`.
#
#   sh plugin-sdk/build-grammar.sh <grammar> <module.wasm>
#
# <grammar> is the folder of a grammar with the Rust binding that `tree-sitter init` makes (Cargo.toml,
# bindings/rust/lib.rs with the constant LANGUAGE, src/parser.c and src/scanner.c if it has one), or a grammar
# of crates.io as `crates.io:<package>@<version>`, such as `crates.io:tree-sitter-json@0.24.8`.
#
# Needs the target wasm32-wasip1 of Rust and wasi-sdk (WASI_SDK, the folder with bin/clang): the C code of the
# grammar and of tree-sitter is compiled with its clang. The same inputs give the same bytes: no path of this
# machine is in the module. Where the build happens: GRAMMAR_BUILD_DIR, by default target/grammar-build of the
# repository; the versions of the crates of the guest are the ones of plugin-sdk/grammar/Cargo.lock.
set -eu

if [ $# -ne 2 ]; then
    echo "usage: $0 <grammar folder | crates.io:<package>@<version>> <module.wasm>" >&2
    exit 2
fi
grammar=$1
out=$2
sdk=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$sdk/.." && pwd)
guest="$sdk/grammar"

# The Rust of the repository, wherever the build happens: the folder of the build may be outside of it.
if [ -z "${RUSTUP_TOOLCHAIN:-}" ] && [ -f "$root/rust-toolchain.toml" ]; then
    RUSTUP_TOOLCHAIN=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' "$root/rust-toolchain.toml")
    export RUSTUP_TOOLCHAIN
fi

: "${WASI_SDK:=/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}"
if [ ! -x "$WASI_SDK/bin/clang" ]; then
    echo "no wasi-sdk in $WASI_SDK: set WASI_SDK to the folder of wasi-sdk (with bin/clang)" >&2
    exit 1
fi
if [ ! -d "$(rustc --print sysroot)/lib/rustlib/wasm32-wasip1" ]; then
    echo "the target wasm32-wasip1 of $(rustc --version) is not installed: rustup target add wasm32-wasip1" >&2
    exit 1
fi

build=${GRAMMAR_BUILD_DIR:-$root/target/grammar-build}
work="$build/module"
mkdir -p "$work/src"

# The guest and the grammar are copied into the folder of the build and named by paths relative to it. Cargo
# derives the names of the symbols of a package from where the package is, and for a package outside of the
# workspace of the module that is its absolute path: the same sources in another checkout of the repository
# gave a module of the same size with other bytes (found when the modules of the tests were checked in the
# main checkout, docs/decisions/0080).
copy_sources() {
    rm -rf "$2"
    mkdir -p "$2"
    (cd "$1" && tar -cf - --exclude ./target --exclude ./.git .) | (cd "$2" && tar -xf -)
}
copy_sources "$guest" "$work/guest"
# The guest is a workspace of its own in the repository; inside the module it is a member of the one of the module.
sed -i.orig '/^\[workspace\]$/d' "$work/guest/Cargo.toml"
rm -f "$work/guest/Cargo.toml.orig" "$work/guest/Cargo.lock"

# The dependency on the grammar: a folder, or a package of crates.io.
case "$grammar" in
crates.io:*@*)
    spec=${grammar#crates.io:}
    package=${spec%@*}
    version=${spec#*@}
    dependency="grammar = { package = \"$package\", version = \"=$version\" }"
    grammar_dir=
    rm -rf "$work/grammar"
    ;;
*)
    grammar_dir=$(cd "$grammar" && pwd)
    if [ ! -f "$grammar_dir/Cargo.toml" ] || [ ! -f "$grammar_dir/src/parser.c" ]; then
        echo "$grammar is not a grammar with its Rust binding: no Cargo.toml or src/parser.c" >&2
        exit 1
    fi
    package=$(sed -n '/^\[package\]/,/^\[/s/^name *= *"\([^"]*\)".*/\1/p' "$grammar_dir/Cargo.toml" | head -1)
    if [ -z "$package" ]; then
        echo "$grammar_dir/Cargo.toml names no package" >&2
        exit 1
    fi
    copy_sources "$grammar_dir" "$work/grammar"
    dependency="grammar = { package = \"$package\", path = \"grammar\" }"
    ;;
esac

# The module: one line of its own, the guest serves the language of the grammar.
cat >"$work/Cargo.toml" <<EOF
[package]
name = "webcyclone-grammar-module"
version = "0.1.0"
edition = "2024"
publish = false

# The grammar is no member: the dependencies of its own tests (another tree-sitter) are not a part of the module.
[workspace]
exclude = ["grammar"]

[dependencies]
webcyclone-grammar-guest = { version = "0.1.0", path = "guest" }
$dependency

# Small and the same bytes from the same inputs; a panic aborts: the host sees a trap.
[profile.release]
debug = false
strip = true
lto = true
codegen-units = 1
panic = "abort"
EOF
cat >"$work/src/main.rs" <<'EOF'
//! A grammar of a plugin: the guest of plugin-sdk/grammar serves its language (docs/decisions/0080).

fn main() -> std::process::ExitCode {
    webcyclone_grammar_guest::serve(grammar::LANGUAGE.into())
}
EOF
# The versions of the guest; cargo adds the module and the grammar.
cp "$guest/Cargo.lock" "$work/Cargo.lock"

registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
# No path of this machine in the module: Rust and C alike. The stack of Rust and C in the linear memory is
# 16 MiB instead of 1, so the stack of WASM of the host (2 MiB) runs out first on a deep recursion: a clean trap.
# The guest and the grammar are inside of the folder of the build: one prefix covers them.
remap="--remap-path-prefix=$registry=registry --remap-path-prefix=$work=module"
prefix="-ffile-prefix-map=$registry=registry -ffile-prefix-map=$work=module"
RUSTFLAGS="$remap -C link-arg=-zstack-size=16777216"
CC_wasm32_wasip1="$WASI_SDK/bin/clang"
AR_wasm32_wasip1="$WASI_SDK/bin/llvm-ar"
CFLAGS_wasm32_wasip1="--sysroot=$WASI_SDK/share/wasi-sysroot $prefix"
export RUSTFLAGS CC_wasm32_wasip1 AR_wasm32_wasip1 CFLAGS_wasm32_wasip1
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS
(cd "$work" && cargo build --release --target wasm32-wasip1 --target-dir "$build/target" --quiet)

mkdir -p "$(dirname "$out")"
cp "$build/target/wasm32-wasip1/release/webcyclone-grammar-module.wasm" "$out"
chmod 644 "$out"
echo "$out: $(wc -c <"$out" | tr -d ' ') bytes, the grammar $package"
