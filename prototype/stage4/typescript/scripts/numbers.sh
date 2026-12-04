#!/bin/sh
# Every number of the report, in one run: docs/plans/stage-4/report-step-1-typescript.md.
# Usage: sh scripts/numbers.sh <scratch directory>   (needs scripts/get-tsc.sh run into the same directory)
# The clean builds of scripts/size.sh are slow and are run on their own.
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
s=${1:?scratch directory}
tsc="$s/ts702/package/lib/tsc"
probe="$here/probe/target/release/webcyclone-stage4-typescript-probe"
host="$here/wasm/host/target/release/webcyclone-stage4-typescript-wasm-host"
mkdir -p "$s/gen"
(cd "$here/probe" && cargo build --release --quiet) || exit 1
(cd "$here/wasm/host" && cargo build --release --quiet) || exit 1
(cd "$here/wasm/guest" && cargo build --release --quiet --target wasm32-wasip1) || exit 1
(cd "$here/wasm/guest" && CARGO_TARGET_DIR="$s/guest-blank-target" cargo build --release --quiet --target wasm32-wasip1 --no-default-features) || exit 1
full="$here/wasm/guest/target/wasm32-wasip1/release/webcyclone-stage4-typescript-wasm-guest.wasm"
blank="$s/guest-blank-target/wasm32-wasip1/release/webcyclone-stage4-typescript-wasm-guest.wasm"
for n in 100 1000 10000; do "$probe" generate $n > "$s/gen/gen-$n.ts"; done

echo "## load"; uptime
echo "## T1 and swc in the process (3 runs of 101 timings)"
for i in 1 2 3; do "$probe" bench 101 100 1000 10000; done
echo "## first conversion in a fresh process"
for v in oxc oxc-blank swc-strip swc-transform; do for n in 1000 10000; do "$probe" once $v "$s/gen/gen-$n.ts"; done; done
echo "## T3: in WASM under wasmtime 51, a new instance per conversion"
"$host" "$full" 31 oxc "$s/gen/gen-100.ts" "$s/gen/gen-1000.ts" "$s/gen/gen-10000.ts"
"$host" "$blank" 31 oxc-blank "$s/gen/gen-100.ts" "$s/gen/gen-1000.ts" "$s/gen/gen-10000.ts"
echo "## T2: tsc 7.0.2, a process per edit"
python3 -I "$here/scripts/t2.py" "$tsc" "$s/gen" "$s/t2" 7
echo "## load"; uptime
echo "## stack: deepest nesting of [] that converts, by stack size"
for stack in 2048 8192 65536; do for v in oxc oxc-blank swc-strip; do
    lo=100; hi=100000
    while [ $((hi - lo)) -gt $((lo / 20 + 1)) ]; do
        mid=$(((lo + hi) / 2))
        python3 -I -c "import sys; n=int(sys.argv[1]); open(sys.argv[2],'w').write('export const x = ' + '['*n + ']'*n + ';\n')" $mid "$s/gen/deep-x.ts"
        if (PROBE_STACK_KB=$stack "$probe" once $v "$s/gen/deep-x.ts") >/dev/null 2>&1; then lo=$mid; else hi=$mid; fi
    done
    echo "stack $stack KiB, $v: converts depth $lo, aborts at $hi"
done; done
echo "## stack: other shapes, 16 MiB stack"
for kind in sum not ternary member arrow assign; do for n in 10000 100000; do
    python3 -I "$here/scripts/deep.py" $kind $n "$s/gen/k.ts"
    for v in oxc oxc-blank swc-strip; do
        if (PROBE_STACK_KB=16384 "$probe" once $v "$s/gen/k.ts") >/dev/null 2>&1; then r=ok; else r=ABORT; fi
        printf '%s %s %s: %s   ' $kind $n $v $r
    done; echo
done; done
echo "## stack in WASM"
python3 -I -c "open('$s/gen/deep-10000.ts','w').write('export const x = ' + '['*10000 + ']'*10000 + ';\n')"
"$host" "$full" 1 oxc "$s/gen/deep-10000.ts" 2>&1 | grep -i "trap\|exit" | head -3
echo "## features, errors, plugin of several files, freezing"
"$probe" features "$here/samples/features"
"$probe" errors "$here/samples/errors"
"$probe" compare "$here"/samples/features/*.ts "$here"/samples/errors/*.ts $(find "$here/samples/plugin-multi" -name '*.ts' | sort)
"$probe" plugin "$here/samples/plugin-multi" src/main.ts activate
"$probe" plugin "$here/samples/plugin-multi" src/npm.ts
"$probe" freeze "$here/samples/errors" runtime.ts
echo "## reload: write → JavaScript of the plugin"
rm -rf "$s/small-plugin" && cp -R "$here/samples/plugin-multi" "$s/small-plugin"
"$probe" reload "$s/small-plugin" src/main.ts src/util.ts 51
big="$s/big-plugin"; rm -rf "$big" && mkdir -p "$big/src"
for i in 0 1 2 3 4 5 6 7 8 9; do "$probe" generate 1000 | sed "s/Item\([0-9]\)/Item${i}x\1/g; s/Store\([0-9]\)/Store${i}x\1/g; s/load\([0-9]\)/load${i}x\1/g; s/Kind\([0-9]\)/Kind${i}x\1/g" > "$big/src/part$i.ts"; done
{ for i in 0 1 2 3 4 5 6 7 8 9; do echo "import * as part$i from \"./part$i.ts\";"; done; echo 'export const parts = [part0, part1, part2, part3, part4, part5, part6, part7, part8, part9].length;'; } > "$big/src/main.ts"
"$probe" reload "$big" src/main.ts src/part3.ts 21
echo "## watcher: write → event of FSEvents"
rm -rf "$s/watch-plugin" && cp -R "$here/samples/plugin-multi" "$s/watch-plugin"
"$probe" watch "$s/watch-plugin" src/main.ts 20
echo "## SDK: tsc and the language server on the example plugins"
rm -rf "$s/sdk-check"; sh "$here/scripts/check-sdk.sh" "$tsc" "$s/sdk-check"
rm -rf "$s/lsp-check" && mkdir -p "$s/lsp-check/global-plugins" "$s/lsp-check/project/src"
cp -R "$s/sdk-check/command" "$s/lsp-check/global-plugins/acme.date" && cp "$here/sdk/examples/command/src/main.ts" "$s/lsp-check/global-plugins/acme.date/src/main.ts"
echo 'export const a = 1;' > "$s/lsp-check/project/src/a.ts"
python3 -I "$here/scripts/lsp.py" "$tsc" "$s/lsp-check/project" "$s/lsp-check/global-plugins/acme.date/src/main.ts"
echo "## load"; uptime
