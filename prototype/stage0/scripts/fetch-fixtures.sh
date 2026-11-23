#!/bin/sh
# Stage 0 fixtures: the sources of microsoft/TypeScript at tag v6.0.3 and
# big.ts, which is src/compiler/checker.ts glued twice (108 868 lines).
#
# Usage: fetch-fixtures.sh [CACHE_DIR]
#   CACHE_DIR defaults to ~/Library/Caches/webcyclone-stage0/fixtures
#
# Result:
#   CACHE_DIR/typescript/   the repository without its tests/ directory
#   CACHE_DIR/big.ts        checker.ts twice
#
# The archive is pinned by commit SHA and verified by sha256 before anything
# is unpacked. A second run finds the stamp file and downloads nothing.
# The fixtures are never committed to the repository.

set -eu

TS_TAG="v6.0.3"
TS_COMMIT="050880ce59e30b356b686bd3144efe24f875ebc8"
TS_ARCHIVE_SHA256="43d388f7fc6511ae105f23f4779e1c8df96f6dfa003025b70249816089609f5b"
BIG_FILE_LINES=108868

# Overrides for the script's own test (tests/fetch_fixtures.rs), which feeds
# it a local fake archive instead of the network.
url="${WEBCYCLONE_FIXTURES_URL:-https://github.com/microsoft/TypeScript/archive/$TS_COMMIT.tar.gz}"
expected_sha256="${WEBCYCLONE_FIXTURES_SHA256:-$TS_ARCHIVE_SHA256}"
expected_lines="${WEBCYCLONE_FIXTURES_BIG_LINES:-$BIG_FILE_LINES}"

if [ "$#" -gt 1 ]; then
    echo "usage: $0 [CACHE_DIR]" >&2
    exit 2
fi
cache="${1:-$HOME/Library/Caches/webcyclone-stage0/fixtures}"

sources="$cache/typescript"
big="$cache/big.ts"
stamp="$cache/.complete"
stamp_text="microsoft/TypeScript $TS_TAG $TS_COMMIT sha256=$expected_sha256 lines=$expected_lines"

count_lines() {
    wc -l < "$1" | tr -d ' '
}

if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$stamp_text" ] \
    && [ -f "$sources/src/compiler/checker.ts" ] \
    && [ -f "$big" ] && [ "$(count_lines "$big")" = "$expected_lines" ]; then
    echo "fixtures are up to date: $cache"
    exit 0
fi

mkdir -p "$cache"
# Everything is prepared in a temporary directory inside the cache and moved
# into place only after all checks pass, so a failure leaves nothing behind.
tmp="$(mktemp -d "$cache/.tmp.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

archive="$tmp/archive.tar.gz"
echo "downloading $url"
if ! curl --fail --silent --show-error --location --retry 3 --output "$archive" "$url"; then
    echo "error: download failed: $url" >&2
    exit 1
fi

actual_sha256="$(shasum -a 256 "$archive" | cut -d ' ' -f 1)"
if [ "$actual_sha256" != "$expected_sha256" ]; then
    echo "error: checksum mismatch for $url" >&2
    echo "  expected sha256 $expected_sha256" >&2
    echo "  actual   sha256 $actual_sha256" >&2
    exit 1
fi

# The archive has one top-level directory. tests/ holds about 83 000 baseline
# files that the prototype never opens, so it stays packed. The pattern is
# anchored with ^: a bare */tests would also drop scripts/eslint/tests.
top="$(tar -tzf "$archive" | head -n 1 | cut -d / -f 1)"
if [ -z "$top" ]; then
    echo "error: the archive is empty" >&2
    exit 1
fi
mkdir "$tmp/typescript"
tar -xzf "$archive" -C "$tmp/typescript" --strip-components 1 --exclude "^$top/tests"

checker="$tmp/typescript/src/compiler/checker.ts"
if [ ! -f "$checker" ]; then
    echo "error: src/compiler/checker.ts is missing from the archive" >&2
    exit 1
fi

cat "$checker" "$checker" > "$tmp/big.ts"
actual_lines="$(count_lines "$tmp/big.ts")"
if [ "$actual_lines" != "$expected_lines" ]; then
    echo "error: big.ts has $actual_lines lines, expected $expected_lines" >&2
    exit 1
fi

rm -rf "$sources" "$big" "$stamp"
mv "$tmp/typescript" "$sources"
mv "$tmp/big.ts" "$big"
printf '%s\n' "$stamp_text" > "$stamp"

echo "fixtures are ready: $cache"
echo "  project:  $sources"
echo "  big file: $big ($actual_lines lines)"
