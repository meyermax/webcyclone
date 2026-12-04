#!/bin/sh
# Builds the engine module of third-party plugins (docs/decisions/0069, 0071) from crates/plugin_engine into
# crates/plugin_host/engine/plugin-engine.wasm and writes next to it the fingerprints of its inputs
# (plugin-engine.inputs): the sources, Cargo.toml and Cargo.lock of the crate, its WIT and the WIT of the contract,
# the toolchain and this script. The module and the fingerprints are in the repository, so the application
# builds without a C compiler for WASM; a test of webcyclone-plugin-host compares the fingerprints with the files.
#
#   scripts/build-plugin-engine.sh           build, write the module and the fingerprints
#   scripts/build-plugin-engine.sh --check   build and fail when the bytes or the fingerprints differ from the
#                                            ones in the repository
#
# Needs the target wasm32-wasip2 of the pinned Rust and wasi-sdk 34 (WASI_SDK; by default the one of the machine
# of the owner): the C code of QuickJS is compiled with its clang. The same inputs give the same bytes: no
# absolute path of the registry or of the checkout is in the module (--remap-path-prefix), and the C code of
# QuickJS has no assertions with the path of its OUT_DIR (rquickjs feature `disable-assertions`).
set -eu
cd "$(dirname "$0")/.."
root=$(pwd)

check=no
case "$*" in
"") ;;
--check) check=yes ;;
*)
    echo "usage: $0 [--check]" >&2
    exit 2
    ;;
esac

: "${WASI_SDK:=/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}"
export WASI_SDK
if [ ! -x "$WASI_SDK/bin/clang" ]; then
    echo "no wasi-sdk in $WASI_SDK: set WASI_SDK" >&2
    exit 1
fi
registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
RUSTFLAGS="--remap-path-prefix=$registry=registry --remap-path-prefix=$root=webcyclone"
export RUSTFLAGS
unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS

engine=crates/plugin_engine
out=crates/plugin_host/engine
module=$out/plugin-engine.wasm
inputs=$out/plugin-engine.inputs

(cd "$engine" && cargo build --release --locked --target wasm32-wasip2 --quiet)
built=$engine/target/wasm32-wasip2/release/webcyclone_plugin_engine.wasm

# wit-bindgen links a ready object, libwit_bindgen_cabi_wasip3.a of its package, into the module
# (docs/decisions/0069, question 14). Its C source is in the same package: compiled here, the code, the data, the
# imports and the relocations must be the ones of the ready object byte for byte; only the metadata of the
# compiler (`producers`, `target_features`) may differ.
cabi() {
    package=$(ls -d "$registry"/*/wit-bindgen-0.63.0 | head -1)
    work=$(mktemp -d)
    "$WASI_SDK/bin/clang" --target=wasm32-wasip1 -O2 -fPIC -c "$package/src/rt/wit_bindgen_cabi_wasip3.c" \
        -o "$work/source.o"
    (cd "$work" && "$WASI_SDK/bin/llvm-ar" x "$package/src/rt/libwit_bindgen_cabi_wasip3.a")
    for section in TYPE IMPORT FUNCTION CODE DATA linking reloc.CODE; do
        ours=$("$WASI_SDK/bin/llvm-objdump" -s -j "$section" "$work/source.o" | tail -n +4)
        ready=$("$WASI_SDK/bin/llvm-objdump" -s -j "$section" "$work/wit_bindgen_cabi_wasip3.o" | tail -n +4)
        if [ "$ours" != "$ready" ]; then
            echo "libwit_bindgen_cabi_wasip3.a of wit-bindgen 0.63.0 is not its C source: section $section" >&2
            rm -rf "$work"
            return 1
        fi
    done
    rm -rf "$work"
}
cabi

sha() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@"
    else
        sha256sum "$@"
    fi
}

# The inputs in a fixed order; the test webcyclone-plugin-host::engine_module lists them the same way.
fingerprints() {
    {
        find "$engine/src" "$engine/wit" crates/plugin_api/wit -type f -name '*.rs' -o -type f -name '*.wit' | LC_ALL=C sort
        printf '%s\n' "$engine/Cargo.toml" "$engine/Cargo.lock" rust-toolchain.toml scripts/build-plugin-engine.sh
    } | while read -r file; do
        sha "$file"
    done
    printf '%s  %s\n' "$(sha "$1" | cut -d' ' -f1)" "$module"
}

if [ "$check" = yes ]; then
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    fingerprints "$built" >"$temporary/inputs"
    if ! cmp -s "$built" "$module"; then
        echo "$module differs from what its sources build: run sh scripts/build-plugin-engine.sh" >&2
        sha "$built" "$module" >&2
        exit 1
    fi
    if ! cmp -s "$temporary/inputs" "$inputs"; then
        echo "$inputs differs from the inputs: run sh scripts/build-plugin-engine.sh" >&2
        diff "$inputs" "$temporary/inputs" >&2 || true
        exit 1
    fi
    echo "$module is built from its sources: $(sha "$module" | cut -d' ' -f1)"
    exit 0
fi

mkdir -p "$out"
cp "$built" "$module"
fingerprints "$module" >"$inputs"
ls -l "$module"
sha "$module"
