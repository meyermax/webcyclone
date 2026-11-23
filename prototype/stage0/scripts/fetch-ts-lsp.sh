#!/bin/sh
# Downloads the TypeScript 7 language server (`tsc --lsp --stdio`) for the
# stage 0 prototype (NAV-2, NAV-3; SEC-3).
#
# The tarballs come straight from registry.npmjs.org (npm on the developer
# machine may point at a private mirror, so `npm install` is not used and no
# package scripts run). Each tarball is checked against the sha512 pinned
# below, which is the `dist.integrity` value published by the registry
# (checked on 2026-11-24). The server is a native binary: Node is not needed.
#
# Usage:
#   fetch-ts-lsp.sh                      download, verify and unpack
#   fetch-ts-lsp.sh --print-path         print where the server binary lives
#   fetch-ts-lsp.sh --verify FILE SHA512 only check FILE against a base64 sha512
#
# Environment:
#   WEBCYCLONE_TS_LSP_DIR  target directory
#                          (default: ~/Library/Caches/webcyclone-stage0/ts-lsp)
set -eu

VERSION="7.0.2"
REGISTRY="https://registry.npmjs.org"

TS_URL="$REGISTRY/typescript/-/typescript-$VERSION.tgz"
TS_SHA512="8FYau96o3NKOhbjKi/qNvG/W5jhzxkbdm5sj9AbZ/5T5sWqn3hJgLfGx27sRKZWTvyzCP8dLRBTf5tBTSRVUNA=="

NATIVE_URL="$REGISTRY/@typescript/typescript-darwin-arm64/-/typescript-darwin-arm64-$VERSION.tgz"
NATIVE_SHA512="gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA=="

DEST="${WEBCYCLONE_TS_LSP_DIR:-$HOME/Library/Caches/webcyclone-stage0/ts-lsp}"
# The same layout npm would create, so the binary sees its usual surroundings.
TS_DIR="$DEST/node_modules/typescript"
NATIVE_DIR="$DEST/node_modules/@typescript/typescript-darwin-arm64"
SERVER="$NATIVE_DIR/lib/tsc"
STAMP="$DEST/.verified-$VERSION"

# Prints the base64 sha512 of a file, the format of npm's `dist.integrity`.
sha512_base64() {
    shasum -a 512 "$1" | cut -d' ' -f1 | xxd -r -p | base64 | tr -d '\n'
}

verify() {
    actual="$(sha512_base64 "$1")"
    if [ "$actual" != "$2" ]; then
        echo "error: sha512 mismatch for $1" >&2
        echo "  expected: $2" >&2
        echo "  actual:   $actual" >&2
        return 1
    fi
}

fetch_and_unpack() {
    url="$1"
    sha512="$2"
    target="$3"
    tarball="$WORK/$(basename "$url")"

    echo "downloading $url"
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
        --output "$tarball" "$url"
    verify "$tarball" "$sha512"
    echo "  sha512 ok"

    staging="$WORK/unpack-$(basename "$target")"
    mkdir -p "$staging"
    # npm tarballs keep everything under `package/`.
    tar -xzf "$tarball" -C "$staging" --strip-components 1
    rm -rf "$target"
    mkdir -p "$(dirname "$target")"
    mv "$staging" "$target"
}

case "${1:-}" in
    --print-path)
        echo "$SERVER"
        exit 0
        ;;
    --verify)
        [ $# -eq 3 ] || { echo "usage: $0 --verify FILE SHA512" >&2; exit 2; }
        verify "$2" "$3"
        exit 0
        ;;
    "")
        ;;
    *)
        echo "error: unknown argument \`$1\`" >&2
        exit 2
        ;;
esac

if [ "$(uname -s)-$(uname -m)" != "Darwin-arm64" ]; then
    echo "error: this script only knows the darwin-arm64 package of TypeScript $VERSION" >&2
    exit 1
fi

if [ -f "$STAMP" ] && [ -x "$SERVER" ]; then
    echo "already installed: $SERVER"
    exit 0
fi

mkdir -p "$DEST"
WORK="$(mktemp -d "$DEST/.download.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

fetch_and_unpack "$TS_URL" "$TS_SHA512" "$TS_DIR"
fetch_and_unpack "$NATIVE_URL" "$NATIVE_SHA512" "$NATIVE_DIR"

[ -x "$SERVER" ] || { echo "error: $SERVER is missing or not executable" >&2; exit 1; }
printf '%s\n%s\n' "$TS_SHA512" "$NATIVE_SHA512" > "$STAMP"
echo "installed: $SERVER"
"$SERVER" --version
