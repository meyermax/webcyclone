#!/bin/sh
# Builds the probe plugin with rustc alone, without cargo (toolchain probe, stage 6, variant "rustc"):
# the runtime of wit-bindgen once into an rlib, then the plugin against it. Nothing of the host is
# compiled: no procedural macro, no build script, so neither the host standard library nor a system
# linker is needed. The bindings come written ahead by gen-bindings.
#
#   build-rustc.sh <toolchain> <wit-bindgen-0.63.0 source> <bindings.rs> <plugin src> <work dir> [rlib|plugin|both]
#
# <toolchain> is the directory with bin/rustc; <work dir> gets native/, deps/, src/, out/ and an empty home/.
# The environment of rustc is only HOME and PATH (env -i). Extra rustc flags: $EXTRA (word-split).
set -eu
toolchain=$1
runtime=$2
bindings=$3
source=$4
work=$5
what=${6:-both}
mkdir -p "$work/native" "$work/deps" "$work/out" "$work/home"

if [ "$what" != plugin ]; then
    # What build.rs of wit-bindgen 0.63.0 does for wasm32-wasip2: links its ready libwit_bindgen_cabi_wasip3.a.
    cp "$runtime/src/rt/libwit_bindgen_cabi_wasip3.a" "$work/native/libwit_bindgen_cabi_wasip3_0_63_0.a"
    env -i HOME="$work/home" PATH="$toolchain/bin" rustc --crate-name wit_bindgen --edition=2024 \
        "$runtime/src/lib.rs" --crate-type lib --emit=link -C opt-level=s -C linker-plugin-lto -C codegen-units=1 \
        --cfg 'feature="async"' --cfg 'feature="realloc"' --cfg 'feature="std"' -C metadata=webcyclone \
        -C strip=symbols --target wasm32-wasip2 --cap-lints allow \
        -L "native=$work/native" -l static=wit_bindgen_cabi_wasip3_0_63_0 --out-dir "$work/deps" ${EXTRA:-}
fi
if [ "$what" != rlib ]; then
    rm -rf "$work/src"
    cp -R "$source" "$work/src"
    cp "$bindings" "$work/src/bindings.rs"
    cd "$work"
    env -i HOME="$work/home" PATH="$toolchain/bin" rustc --crate-name probe_plugin --edition=2024 src/lib.rs \
        --crate-type cdylib --emit=link -C opt-level=s -C lto -C codegen-units=1 -C strip=symbols \
        --target wasm32-wasip2 -L "dependency=$work/deps" --extern "wit_bindgen=$work/deps/libwit_bindgen.rlib" \
        --out-dir "$work/out" ${EXTRA:-}
fi
