#!/bin/sh
# Regenerates THIRD_PARTY_LICENSES.md from Cargo.lock (QA-3).
#
#   scripts/update-licenses.sh          write the file
#   scripts/update-licenses.sh --check  fail if the file is out of date
#
# The settings are in about.toml, the layout of the file is in about.hbs.
set -eu
cd "$(dirname "$0")/.."

# The output depends on the version of the tool, so it is pinned.
ABOUT_VERSION=0.9.3
OUTPUT=THIRD_PARTY_LICENSES.md

case "${1-}" in
"" | --check) ;;
*)
    echo "usage: $0 [--check]" >&2
    exit 2
    ;;
esac

installed=$(cargo about --version 2>/dev/null || true)
if [ "$installed" != "cargo-about $ABOUT_VERSION" ]; then
    echo "cargo-about $ABOUT_VERSION is required, found: ${installed:-none}" >&2
    echo "install it: cargo install cargo-about --version $ABOUT_VERSION --locked --features cli" >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The file covers all target platforms, so the crates of all of them have to be there.
cargo fetch --locked --quiet
# No network: the result depends only on Cargo.lock and the settings.
cargo about generate --frozen --fail --workspace --all-features \
    --output-file "$tmp/raw.md" about.hbs 2>"$tmp/messages" || {
    cat "$tmp/messages" >&2
    exit 1
}
# cargo-about only warns about a clarification in about.toml that no longer matches its crate.
if [ -s "$tmp/messages" ]; then
    cat "$tmp/messages" >&2
    echo "cargo-about reported problems, see about.toml" >&2
    exit 1
fi
# Some license files have CRLF line ends, the repository keeps LF.
tr -d '\r' <"$tmp/raw.md" >"$tmp/$OUTPUT"

if [ "${1-}" = --check ]; then
    if ! diff -u "$OUTPUT" "$tmp/$OUTPUT" >"$tmp/diff"; then
        head -n 40 "$tmp/diff" >&2
        echo "$OUTPUT is out of date: run scripts/update-licenses.sh and commit the result" >&2
        exit 1
    fi
else
    mv "$tmp/$OUTPUT" "$OUTPUT"
fi
