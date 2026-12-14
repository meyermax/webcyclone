#!/bin/sh
# Regenerates THIRD_PARTY_LICENSES.md from Cargo.lock (QA-3), and the list of the crates the engine of
# third-party plugins is built from, crates/plugin_host/engine/THIRD_PARTY_LICENSES.md, from the Cargo.lock of
# crates/plugin_engine: the module plugin-engine.wasm is compiled into the product, and its crates are not in
# the graph of the workspace.
#
#   scripts/update-licenses.sh          write the files
#   scripts/update-licenses.sh --check  fail if a file is out of date
#
# The settings are in about.toml, the layout of the files is in about.hbs.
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

# The crates of the engine of third-party plugins: they ship inside the module, not in the graph of the
# application. The settings and the layout of the root; cargo-about warns about the clarifications of crates
# that only the application has, so its messages are shown only when it fails.
ENGINE_OUTPUT=crates/plugin_host/engine/THIRD_PARTY_LICENSES.md
root=$(pwd)
(cd crates/plugin_engine && cargo fetch --locked --quiet &&
    cargo about generate --frozen --fail --config "$root/about.toml" \
        --output-file "$tmp/engine.raw" "$root/about.hbs" 2>"$tmp/engine.messages") || {
    cat "$tmp/engine.messages" >&2
    exit 1
}
tr -d '\r' <"$tmp/engine.raw" | sed \
    -e 's|^It lists the crates from which WebCyclone is built, for all target platforms,.*|It lists the crates from which the module `plugin-engine.wasm`, the engine of third-party plugins, is built. The code of QuickJS inside `rquickjs-sys` has a license of its own: its text is in `NOTICE`.|' \
    >"$tmp/engine.md"

if [ "${1-}" = --check ]; then
    for pair in "$OUTPUT:$tmp/$OUTPUT" "$ENGINE_OUTPUT:$tmp/engine.md"; do
        file=${pair%%:*}
        made=${pair#*:}
        if ! diff -u "$file" "$made" >"$tmp/diff"; then
            head -n 40 "$tmp/diff" >&2
            echo "$file is out of date: run scripts/update-licenses.sh and commit the result" >&2
            exit 1
        fi
    done
else
    mv "$tmp/$OUTPUT" "$OUTPUT"
    mv "$tmp/engine.md" "$ENGINE_OUTPUT"
fi
