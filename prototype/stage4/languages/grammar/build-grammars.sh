#!/bin/sh
# Compiles the grammars of JSON and JavaScript, the versions the editor bundles, to WASM with the clang of
# wasi-sdk 34, with the flags of `tree-sitter build --wasm` 0.26.13 (tree-sitter-loader, compile_parser_to_wasm).
# Output: target/grammars/<name>.wasm (not committed).
set -eu
WASI_SDK="${WASI_SDK:-/Users/max/personal/webcyclone.tools/wasi-sdk-34.0-arm64-macos}"
REGISTRY="${CARGO_HOME:-$HOME/.cargo}/registry/src/index.crates.io-1949cf8c6b5b557f"
out="$(cd "$(dirname "$0")" && pwd)/target/grammars"
mkdir -p "$out"
build() {
  name="$1"; src="$2"; shift 2
  (cd "$src" && "$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" \
    -o "$out/$name.wasm" -fPIC -shared -Os "-Wl,--export=tree_sitter_$name" -Wl,--allow-undefined \
    -Wl,--no-entry -nostdlib -fno-exceptions -fvisibility=hidden -I . parser.c "$@")
  ls -l "$out/$name.wasm"
}
build json "$REGISTRY/tree-sitter-json-0.24.8/src"
build javascript "$REGISTRY/tree-sitter-javascript-0.23.1/src" scanner.c

# A grammar of JavaScript whose external scanner never returns at a snowman (U+2603) in a template string: what a defective or
# hostile grammar of a plugin may do. Only for the probe of interruption.
hang="$out/hang-src"
rm -rf "$hang"
mkdir -p "$hang"
cp -R "$REGISTRY/tree-sitter-javascript-0.23.1/src/." "$hang/"
chmod -R u+w "$hang"
awk '
  { print }
  /^static bool scan_template_chars\(/ { inside = 1 }
  inside && /lexer->mark_end\(lexer\);/ {
    print "        if (lexer->lookahead == 0x2603) { volatile unsigned spin = 0; for (;;) { spin++; } }"
    inside = 0
  }
' "$REGISTRY/tree-sitter-javascript-0.23.1/src/scanner.c" > "$hang/scanner.c"
(cd "$hang" && "$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" \
  -o "$out/javascript-hang.wasm" -fPIC -shared -Os "-Wl,--export=tree_sitter_javascript" -Wl,--allow-undefined \
  -Wl,--no-entry -nostdlib -fno-exceptions -fvisibility=hidden -I . parser.c scanner.c)
ls -l "$out/javascript-hang.wasm"

# Variant A': the runtime of tree-sitter, the grammar and guest/highlight.c in one module for the host.
TS="$REGISTRY/tree-sitter-0.26.13"
guest() {
  name="$1"; src="$2"; shift 2
  "$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" -O2 \
    -mexec-model=reactor -DGRAMMAR="tree_sitter_$name" -I "$TS/include" -I "$TS/src" -I "$src" \
    -o "$out/guest-$name.wasm" "$TS/src/lib.c" "$src/parser.c" "$@" "$(dirname "$0")/guest/highlight.c"
  ls -l "$out/guest-$name.wasm"
}
guest javascript "$REGISTRY/tree-sitter-javascript-0.23.1/src" "$REGISTRY/tree-sitter-javascript-0.23.1/src/scanner.c"
guest json "$REGISTRY/tree-sitter-json-0.24.8/src"
# The same with the scanner that never returns.
"$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" -O2 \
  -mexec-model=reactor -DGRAMMAR=tree_sitter_javascript -I "$TS/include" -I "$TS/src" -I "$hang" \
  -o "$out/guest-javascript-hang.wasm" "$TS/src/lib.c" "$hang/parser.c" "$hang/scanner.c" "$(dirname "$0")/guest/highlight.c"
ls -l "$out/guest-javascript-hang.wasm"
