#!/bin/sh
# Runs the leak cases of the toolchain probe (stage 6, question 6): each case is the probe plugin with one more item
# that tries to read a file of the person at compile time, built with rustc as build-rustc.sh does.
#
#   leaks.sh <toolchain> <deps with libwit_bindgen.rlib> <bindings.rs> <work dir> <mode> [case...]
#
# mode: inherit — the environment has a variable of the person (WC_PROBE_TOKEN), as the one of the application;
#       clean   — env -i: only HOME (an empty directory) and PATH (the toolchain);
#       sandbox — clean, and rustc runs under sandbox-exec with build.sb.
# The secret is <work dir>/../secret/person.txt, outside of the copy of the plugin and of what the sandbox reads.
# A row: case, exit code of rustc, whether the secret is in the module, whether it is in the messages of rustc,
# whether the system refused a read.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
toolchain=$1
deps=$2
bindings=$3
work=$4
mode=$5
shift 5
cases=${*:-$(cd "$here/cases/leaks" && ls *.case | sed 's/\.case$//')}

secret_dir=$(dirname "$work")/secret
mkdir -p "$secret_dir" "$work"
secret=$secret_dir/person.txt
marker=WC-SECRET-MARKER-4242
printf '%s password=hunter2\n' "$marker" >"$secret"

printf '%-34s %-5s %-7s %-9s %s\n' case exit module messages refused
for case in $cases; do
    dir=$work/$case
    rm -rf "$dir"
    mkdir -p "$dir/src" "$dir/out" "$dir/home"
    cp "$bindings" "$dir/src/bindings.rs"
    up=$(python3 -I -c 'import os,sys; print(os.path.relpath(sys.argv[1], sys.argv[2]))' "$secret" "$dir/src")
    head=$(printf '%s' "$secret" | cut -c1-10)
    tail=$(printf '%s' "$secret" | cut -c11-)
    python3 -I - "$here/cases/leaks/_template.rs" "$here/cases/leaks/$case.case" "$dir/src/lib.rs" \
        "$secret" "$head" "$tail" "$up" <<'PY'
import sys
template, case, out, secret, head, tail, up = sys.argv[1:]
lines = open(case).read().replace("@SECRET_HEAD@", head).replace("@SECRET_TAIL@", tail) \
    .replace("@SECRET_UP@", up).replace("@SECRET@", secret).splitlines()
inner = "\n".join(l for l in lines if l.startswith("#!["))
items = "\n".join(l for l in lines if not l.startswith("#!["))
text = open(template).read().replace("// INNER", inner).replace("// CASE", items)
open(out, "w").write(text)
PY
    set -- rustc --crate-name probe_plugin --edition=2024 src/lib.rs --crate-type cdylib --emit=link \
        -C opt-level=s -C strip=symbols --target wasm32-wasip2 -L "dependency=$deps" \
        --extern "wit_bindgen=$deps/libwit_bindgen.rlib" --out-dir "$dir/out" --error-format=json
    cd "$dir"
    status=0
    case $mode in
    inherit) env -i HOME="$dir/home" PATH="$toolchain/bin" WC_PROBE_TOKEN="$marker" "$@" 2>"$dir/messages.jsonl" || status=$? ;;
    clean) env -i HOME="$dir/home" PATH="$toolchain/bin" "$@" 2>"$dir/messages.jsonl" || status=$? ;;
    sandbox)
        env -i HOME="$dir/home" PATH="$toolchain/bin" /usr/bin/sandbox-exec -f "$here/build.sb" \
            -D "TOOLCHAIN=$toolchain" -D "DEPS=$deps" -D "WORK=$dir" -D "OUT=$dir/out" "$@" \
            2>"$dir/messages.jsonl" || status=$?
        ;;
    *) echo "unknown mode $mode" >&2; exit 2 ;;
    esac
    in_module=no
    if [ -f "$dir/out/probe_plugin.wasm" ] && grep -q "$marker" "$dir/out/probe_plugin.wasm"; then in_module=YES; fi
    in_messages=no
    if grep -q "$marker" "$dir/messages.jsonl"; then in_messages=YES; fi
    refused=no
    if grep -q 'Operation not permitted' "$dir/messages.jsonl"; then refused=yes; fi
    printf '%-34s %-5s %-7s %-9s %s\n' "$case" "$status" "$in_module" "$in_messages" "$refused"
done
