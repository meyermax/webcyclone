#!/bin/sh
# The closed set of the versions of plugins in Rust and the modules of the tests of the host built from it
# (docs/decisions/0124, 0126).
#
# 1. wit-bindgen 0.63.0 of the set, crates/plugin_host/set/vendor/wit-bindgen: the package of crates.io as cargo has
#    it in its registry, without its build script. The script did one thing for wasm32-wasip2: it gave rustc the
#    ready object of the package, src/rt/libwit_bindgen_cabi_wasip3.a, to link. The set has that object under the name
#    the script gave it (native/) and the source of the package links it by `#[link]`, so cargo compiles nothing for
#    the machine and needs no linker of the machine (the probe "cargo under the sandbox", docs/plans/stage-6/
#    probe-toolchain.md). Whether the object is its C source compiled is checked by scripts/build-plugin-engine.sh,
#    whose module links the same file.
# 2. The modules of the tests, crates/plugin_host/tests/rust_guest/modules: each folder there is the src/ of a plugin,
#    built as the application builds the version of a plugin — the set as the host carries it (set.tar.gz, written by
#    scripts/update-plugin-api.sh), a copy with the Cargo.toml and the Cargo.lock of the set, cargo of the pinned
#    toolchain with `env -i`, an empty CARGO_HOME, offline, no linker of the machine — and the fingerprints of their
#    inputs (modules.inputs), which a test of webcyclone-plugin-host compares with the files. The bytes do not depend
#    on the directory of the copy or of the set (--remap-path-prefix): every run builds in a new one.
#
#   scripts/build-rust-modules.sh           write wit-bindgen of the set, build, write the modules and the fingerprints
#   scripts/build-rust-modules.sh --check   build both again and fail when a byte differs from the repository
#
# Needs the target wasm32-wasip2 of the pinned Rust and the package wit-bindgen 0.63.0 in the registry of cargo
# (crates/plugin_engine has it in its Cargo.lock: cargo fetch there).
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

sysroot=$(rustc --print sysroot)
if [ ! -d "$sysroot/lib/rustlib/wasm32-wasip2" ]; then
    echo "no target wasm32-wasip2 in $sysroot" >&2
    exit 1
fi
registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
package=$(ls -d "$registry"/*/wit-bindgen-0.63.0 2>/dev/null | head -1)
if [ -z "$package" ]; then
    echo "no wit-bindgen 0.63.0 in $registry: run cargo fetch --locked in crates/plugin_engine" >&2
    exit 1
fi

set_dir=crates/plugin_host/set
archive=crates/plugin_host/set.tar.gz
modules=crates/plugin_host/tests/rust_guest/modules
inputs=$modules/modules.inputs

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

sha() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@"
    else
        sha256sum "$@"
    fi
}

# wit-bindgen of the set into $1.
vendor() {
    out=$1
    mkdir -p "$out"
    (cd "$package" && find . -type f ! -name .cargo-ok ! -name build.rs | LC_ALL=C sort) | while read -r file; do
        mkdir -p "$out/$(dirname "$file")"
        cp "$package/$file" "$out/$file"
    done
    python3 -I - "$out" <<'PY'
import re, sys
out = sys.argv[1]
manifest = open(out + "/Cargo.toml").read()
assert re.search(r'(?m)^build = "build.rs"\n', manifest), "wit-bindgen has its build script in its manifest"
manifest = re.sub(r'(?m)^build = "build.rs"\n', 'build = false\n', manifest)
open(out + "/Cargo.toml", "w").write(manifest)
source = open(out + "/src/lib.rs").read()
source += '''
// The closed set of WebCyclone (docs/decisions/0126): what build.rs links for wasm32-wasip2, without a build script.
// The object is the one of this package, src/rt/libwit_bindgen_cabi_wasip3.a, under the name build.rs gives it; the
// set has it in native/, which the build names with `-L native=`.
#[cfg(all(target_family = "wasm", target_env = "p2"))]
#[link(name = "wit_bindgen_cabi_wasip3_0_63_0", kind = "static")]
unsafe extern "C" {}
'''
open(out + "/src/lib.rs", "w").write(source)
# A directory source: cargo compares the package with the checksum of Cargo.lock, the files with nothing — the set
# is ours, as `cargo vendor` with its files changed would be.
open(out + "/.cargo-checksum.json", "w").write(
    '{"files":{},"package":"b85a987ab61d365382d25c7d47e26edd48941b3bf6e3fbf76eff918bc71dab06"}')
PY
}

vendor "$work/vendor/wit-bindgen"
native="$package/src/rt/libwit_bindgen_cabi_wasip3.a"
if [ "$check" = yes ]; then
    if ! diff -r "$work/vendor/wit-bindgen" "$set_dir/vendor/wit-bindgen" >"$work/vendor.diff"; then
        head -n 40 "$work/vendor.diff" >&2
        echo "$set_dir/vendor/wit-bindgen is not wit-bindgen 0.63.0 of crates.io without its build script: run sh $0" >&2
        exit 1
    fi
    if ! cmp -s "$native" "$set_dir/native/libwit_bindgen_cabi_wasip3_0_63_0.a"; then
        echo "$set_dir/native differs from the object of wit-bindgen 0.63.0: run sh $0" >&2
        exit 1
    fi
else
    rm -rf "$set_dir/vendor/wit-bindgen"
    mkdir -p "$set_dir/vendor" "$set_dir/native"
    cp -R "$work/vendor/wit-bindgen" "$set_dir/vendor/wit-bindgen"
    cp "$native" "$set_dir/native/libwit_bindgen_cabi_wasip3_0_63_0.a"
fi

# The set as the host lays it out.
laid=$work/set
mkdir -p "$laid"
tar -xzf "$archive" -C "$laid"
for file in vendor/webcyclone-plugin-sdk/Cargo.toml copy/Cargo.toml copy/Cargo.lock vendor/wit-bindgen/Cargo.toml native; do
    if [ ! -e "$laid/$file" ]; then
        echo "$archive has no $file: run sh scripts/update-plugin-api.sh" >&2
        exit 1
    fi
done

# Module name, folder of its src/, the cfg it is built with (the broken versions of the port of acme.todo).
list() {
    cat <<'LIST'
acme_todo acme-todo -
acme_todo_panics acme-todo webcyclone_panics_at_third_command
acme_todo_wrong acme-todo webcyclone_counts_one_more
faults faults -
wasi_probe wasi-probe -
wasi_files wasi-files -
wasi_network wasi-network -
LIST
}

built=$work/built
mkdir -p "$built"
list | while read -r name folder cfg; do
    copy=$work/copies/$name
    mkdir -p "$copy/target" "$copy/home" "$copy/tmp" "$copy/cargo-home"
    cp -R "$modules/$folder/src" "$copy/src"
    cp "$laid/copy/Cargo.toml" "$copy/Cargo.toml"
    cp "$laid/copy/Cargo.lock" "$copy/Cargo.lock"
    flags="\"--remap-path-prefix=$copy=plugin\", \"--remap-path-prefix=$laid=set\", \"-L\", \"native=$laid/native\""
    flags="$flags, \"--check-cfg\", \"cfg(webcyclone_panics_at_third_command, webcyclone_counts_one_more)\""
    if [ "$cfg" != - ]; then
        flags="$flags, \"--cfg\", \"$cfg\""
    fi
    (cd "$copy" && env -i HOME="$copy/home" PATH="$sysroot/bin" TMPDIR="$copy/tmp/" CARGO_HOME="$copy/cargo-home" \
        cargo build --offline --locked --release --target wasm32-wasip2 --quiet \
        --config 'source.crates-io.replace-with="set"' --config "source.set.directory=\"$laid/vendor\"" \
        --config "build.rustflags=[$flags]" --config 'target.aarch64-apple-darwin.linker="/nonexistent/cc"')
    cp "$copy/target/wasm32-wasip2/release/plugin.wasm" "$built/$name.wasm"
done

# The inputs in a fixed order; the test webcyclone-plugin-host rust_guest::modules lists them the same way.
fingerprints() {
    {
        find "$modules" -type f -name '*.rs' | LC_ALL=C sort
        printf '%s\n' "$archive" rust-toolchain.toml scripts/build-rust-modules.sh
    } | while read -r file; do
        sha "$file"
    done
    list | while read -r name _ _; do
        printf '%s  %s\n' "$(sha "$1/$name.wasm" | cut -d' ' -f1)" "$modules/$name.wasm"
    done
}

if [ "$check" = yes ]; then
    fingerprints "$built" >"$work/inputs"
    failed=no
    list | while read -r name _ _; do
        if ! cmp -s "$built/$name.wasm" "$modules/$name.wasm"; then
            echo "$modules/$name.wasm differs from what its sources build: run sh $0" >&2
            sha "$built/$name.wasm" "$modules/$name.wasm" >&2
            exit 1
        fi
    done || failed=yes
    if ! cmp -s "$work/inputs" "$inputs"; then
        echo "$inputs differs from the inputs: run sh $0" >&2
        diff "$inputs" "$work/inputs" >&2 || true
        failed=yes
    fi
    [ "$failed" = no ] || exit 1
    echo "the modules of $modules are built from their sources and the set, in $work"
    exit 0
fi

list | while read -r name _ _; do
    cp "$built/$name.wasm" "$modules/$name.wasm"
done
fingerprints "$modules" >"$inputs"
ls -l "$modules"/*.wasm
