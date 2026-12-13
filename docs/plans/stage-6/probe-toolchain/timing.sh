#!/bin/sh
# Times N builds of the probe plugin with rustc, without and with the sandbox (toolchain probe, stage 6).
#   timing.sh <toolchain> <deps> <bindings.rs> <work dir> <n>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
toolchain=$1 deps=$2 bindings=$3 work=$4 n=$5
rm -rf "$work"
mkdir -p "$work/src" "$work/out" "$work/home"
cp "$here/plugin/src/lib.rs" "$work/src/lib.rs"
cp "$bindings" "$work/src/bindings.rs"
cd "$work"
build() {
    "$@" rustc --crate-name probe_plugin --edition=2024 src/lib.rs --crate-type cdylib --emit=link -C opt-level=s \
        -C lto -C codegen-units=1 -C strip=symbols --target wasm32-wasip2 -L "dependency=$deps" \
        --extern "wit_bindgen=$deps/libwit_bindgen.rlib" --out-dir "$work/out"
}
plain() { env -i HOME="$work/home" PATH="$toolchain/bin" "$@"; }
boxed() {
    env -i HOME="$work/home" PATH="$toolchain/bin" /usr/bin/sandbox-exec -f "$here/build.sb" -D "TOOLCHAIN=$toolchain" \
        -D "DEPS=$deps" -D "WORK=$work" -D "OUT=$work/out" "$@"
}
now() { python3 -I -c 'import time; print(time.time())'; }
for mode in plain boxed plain boxed; do
    start=$(now)
    i=0
    while [ $i -lt "$n" ]; do build $mode; i=$((i + 1)); done
    end=$(now)
    python3 -I -c 'import sys; print("%-6s %d builds, %.3f s each" % (sys.argv[1], int(sys.argv[2]), (float(sys.argv[4]) - float(sys.argv[3])) / int(sys.argv[2])))' "$mode" "$n" "$start" "$end"
done
