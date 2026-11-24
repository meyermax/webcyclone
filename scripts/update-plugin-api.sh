#!/bin/sh
# Regenerates crates/plugin_api/src/generated.rs from the WIT files (AR-2).
#
# The check that the file is up to date is an ordinary test, scripts/ci.sh runs it.
set -eu
cd "$(dirname "$0")/.."

WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test --locked --quiet \
    -p webcyclone-plugin-api-bindgen --test bindings ar2_the_rust_types_match_the_wit_files
