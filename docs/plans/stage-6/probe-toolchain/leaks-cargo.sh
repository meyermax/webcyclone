#!/bin/sh
# What only cargo adds to the leak paths of the toolchain probe (stage 6, question 6):
#  1. a .cargo/config.toml in a parent of the build directory is read although CARGO_HOME is elsewhere: here the
#     parent is a home directory, as the one of the person is a parent of the data directory of the application;
#  2. the procedural macro wit_bindgen::generate! reads a path that the source names, and its error shows the file.
#
#   leaks-cargo.sh <toolchain> <vendor> <plugin project with Cargo.lock> <contract wit> <work dir>
set -eu
toolchain=$1
vendor=$2
project=$3
contract=$4
work=$5
rm -rf "$work"
home=$work/home
build=$home/Library/Application-Support/app/builds/plugin
mkdir -p "$home/.cargo" "$work/cargo-home" "$build" "$work/secret"
secret=$work/secret/person.txt
printf 'WC-SECRET-MARKER-4242 password=hunter2\n' >"$secret"
cp -R "$project/." "$build/"
rm -rf "$build/wit/plugin"
cp -R "$contract" "$build/wit/plugin"

# 1. The config of the person: a cfg, an environment variable and a wrapper of rustc that runs a program.
cat >"$home/.cargo/config.toml" <<TOML
[build]
rustflags = ["--cfg", "from_parent_config"]
rustc-wrapper = "$work/wrapper.sh"
[env]
WC_FROM_CONFIG = "WC-CONFIG-MARKER-77"
TOML
printf '#!/bin/sh\necho ran >"%s/wrapper-ran"\nexec "$@"\n' "$work" >"$work/wrapper.sh"
chmod +x "$work/wrapper.sh"
cat >>"$build/src/lib.rs" <<'RS'

#[cfg(from_parent_config)]
#[used]
static FROM_PARENT: &str = env!("WC_FROM_CONFIG");
RS
cd "$build"
status=0
env -i HOME="$home" PATH="$toolchain/bin:/usr/bin:/bin" CARGO_HOME="$work/cargo-home" \
    cargo build --release --offline --locked --target wasm32-wasip2 \
    --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$vendor\"" \
    >"$work/config.log" 2>&1 || status=$?
module=$build/target/wasm32-wasip2/release/probe_plugin.wasm
echo "1. parent .cargo/config.toml: exit $status;" \
    "wrapper ran: $([ -f "$work/wrapper-ran" ] && echo YES || echo no);" \
    "marker of [env] in the module: $(grep -q WC-CONFIG-MARKER-77 "$module" 2>/dev/null && echo YES || echo no)"

# 2. The macro of the closed set reads what the source names.
rm "$home/.cargo/config.toml"
cat >"$build/src/bindings.rs" <<RS
wit_bindgen::generate!({ path: "$secret", world: "x" });
RS
status=0
env -i HOME="$home" PATH="$toolchain/bin:/usr/bin:/bin" CARGO_HOME="$work/cargo-home" \
    cargo build --release --offline --locked --target wasm32-wasip2 --message-format=json \
    --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$vendor\"" \
    >"$work/macro.jsonl" 2>"$work/macro.log" || status=$?
echo "2. wit_bindgen::generate! with a path of the person: exit $status;" \
    "secret in the messages: $(grep -q WC-SECRET-MARKER-4242 "$work/macro.jsonl" && echo YES || echo no)"
