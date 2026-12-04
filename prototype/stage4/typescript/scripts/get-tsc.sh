#!/bin/sh
# The same TypeScript 7.0.2 the built-in plugin lsp downloads (crates/builtin/lsp/src/lib.rs: PINNED and the
# sha512 of darwin-arm64), straight from registry.npmjs.org, checked, unpacked into <dir>/ts702/package.
# Usage: sh scripts/get-tsc.sh <dir>
set -eu
dir=${1:?directory}
sha512="gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA=="
mkdir -p "$dir/dl" "$dir/ts702"
tgz="$dir/dl/typescript-darwin-arm64-7.0.2.tgz"
curl -sS -fL -o "$tgz" https://registry.npmjs.org/@typescript/typescript-darwin-arm64/-/typescript-darwin-arm64-7.0.2.tgz
got=$(openssl dgst -sha512 -binary "$tgz" | base64)
[ "$got" = "$sha512" ] || { echo "sha512 differs: $got" >&2; exit 1; }
tar -xzf "$tgz" -C "$dir/ts702"
"$dir/ts702/package/lib/tsc" --version
