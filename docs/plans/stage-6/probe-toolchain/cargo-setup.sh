#!/bin/sh
# The closed set for the build of a port with cargo (probe "cargo under the sandbox", stage 6, decision 0124): what the
# application would carry, made once from the guest probe (prototype/stage6/guest) of this repository.
#
#   cargo-setup.sh <toolchain with cargo> <set dir>
#
# <set>/vendor           the crates of the SDK and of wit-bindgen 0.63.0 (cargo vendor; the network once, with a
#                        CARGO_HOME of its own — never the one of the person)
# <set>/vendor-nohost    the same, wit-bindgen without its build script: the ready object of its package is linked by
#                        `#[link]` in its source, so nothing is compiled for the machine (question 4)
# <set>/native           that object, under the name the build script gives it
# <set>/sdk              the SDK of the probe with the WIT of the contract and of the engine next to it, and its bindings
#                        as a file (written by gen-bindings): feature `macro` on — the macro writes them at every
#                        build; off — the file
# <set>/Cargo.lock       the lock of a plugin `acme-todo` that depends on the SDK alone; the IDE writes the name of the
#                        plugin into it. Cargo.lock.file: the same with the bindings as a file
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
guest=$root/prototype/stage6/guest
toolchain=$1
set=$2
rm -rf "$set"
mkdir -p "$set/sdk/src" "$set/sdk/wit/plugin" "$set/sdk/wit/engine" "$set/native" "$set/work"
own_home=$set/work/home
mkdir -p "$own_home"

# The SDK: its sources, the WIT the macro reads, the bindings file.
cp "$guest/sdk/src/lib.rs" "$set/sdk/src/lib.rs"
sed -i '' 's|path: \["../../../../crates/plugin_api/wit", "../../../../crates/plugin_engine/wit"\]|path: ["wit/plugin", "wit/engine"]|' \
    "$set/sdk/src/lib.rs"
grep -q 'path: \["wit/plugin", "wit/engine"\]' "$set/sdk/src/lib.rs"
cp "$root"/crates/plugin_api/wit/*.wit "$set/sdk/wit/plugin/"
cp "$root"/crates/plugin_engine/wit/*.wit "$set/sdk/wit/engine/"
(cd "$guest" && cargo build --quiet --locked -p gen-bindings)
"$guest/target/debug/gen-bindings" "$set/sdk/src/bindings.rs" "$root/crates/plugin_api/wit" "$root/crates/plugin_engine/wit"
cat >"$set/sdk/Cargo.toml" <<'TOML'
[package]
name = "webcyclone-plugin-sdk"
version = "0.1.0"
edition = "2024"
publish = false
build = false

[dependencies]
wit-bindgen = { version = "=0.63.0", default-features = false, features = ["realloc", "async", "std"] }

[features]
default = ["macro"]
macro = ["wit-bindgen/macros"]
TOML

# A plugin that depends on the SDK alone, to vendor and lock what it needs.
template=$set/work/template
mkdir -p "$template/src"
printf '// the lock of a plugin\n' >"$template/src/lib.rs"
cat >"$template/Cargo.toml" <<TOML
[package]
name = "acme-todo"
version = "0.1.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
webcyclone-plugin-sdk = { path = "$set/sdk" }

[workspace]
TOML
cp "$guest/Cargo.lock" "$template/Cargo.lock"
(cd "$template" && env -i HOME="$own_home" PATH="$toolchain/bin:/usr/bin:/bin" CARGO_HOME="$set/work/cargo-home" \
    cargo vendor --quiet "$set/vendor" >/dev/null)
(cd "$template" && env -i HOME="$own_home" PATH="$toolchain/bin:/usr/bin:/bin" CARGO_HOME="$set/work/cargo-home" \
    cargo generate-lockfile --quiet --offline \
    --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$set/vendor\"")
cp "$template/Cargo.lock" "$set/Cargo.lock"
# The lock of the same plugin with the bindings as a file: no macro, so fewer packages, and --locked refuses a lock with
# more.
sed -i '' 's|webcyclone-plugin-sdk = { path|webcyclone-plugin-sdk = { default-features = false, path|' "$template/Cargo.toml"
(cd "$template" && env -i HOME="$own_home" PATH="$toolchain/bin:/usr/bin:/bin" CARGO_HOME="$set/work/cargo-home" \
    cargo generate-lockfile --quiet --offline \
    --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$set/vendor\"")
cp "$template/Cargo.lock" "$set/Cargo.lock.file"

# wit-bindgen without its build script (question 4).
cp -c -R "$set/vendor" "$set/vendor-nohost"
runtime=$set/vendor-nohost/wit-bindgen
cp "$runtime/src/rt/libwit_bindgen_cabi_wasip3.a" "$set/native/libwit_bindgen_cabi_wasip3_0_63_0.a"
rm "$runtime/build.rs"
python3 -I - "$runtime" <<'PY'
import json, re, sys
runtime = sys.argv[1]
manifest = open(runtime + "/Cargo.toml").read()
manifest = re.sub(r'(?m)^build = "build.rs"\n', "", manifest)
manifest = manifest.replace("[package]\n", "[package]\nbuild = false\n", 1)
open(runtime + "/Cargo.toml", "w").write(manifest)
source = open(runtime + "/src/lib.rs").read()
source += '''
// The closed set of WebCyclone: what build.rs links for wasm32-wasip2, without a build script.
#[cfg(target_family = "wasm")]
#[link(name = "wit_bindgen_cabi_wasip3_0_63_0", kind = "static")]
unsafe extern "C" {}
'''
open(runtime + "/src/lib.rs", "w").write(source)
checksum = json.load(open(runtime + "/.cargo-checksum.json"))
checksum["files"] = {}
json.dump(checksum, open(runtime + "/.cargo-checksum.json", "w"))
PY
rm -rf "$set/work"
du -sh "$set/vendor" "$set/vendor-nohost" "$set/sdk" | sed 's/^/size /'
ls "$set/vendor" | wc -l | sed 's/^/crates /'
