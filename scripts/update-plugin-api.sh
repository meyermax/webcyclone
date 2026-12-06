#!/bin/sh
# Regenerates what comes from the WIT files of the plugin API (AR-2, docs/decisions/0007, 0071):
#
# - crates/plugin_api/src/generated.rs: the Rust types and traits of the API;
# - crates/plugin_engine/src/generated.rs: the bindings of JavaScript of the engine module;
# - crates/plugin_host/src/generated.rs: the bridge between the types of wasmtime and the ones of the API;
# - crates/plugin_host/src/manifest/generated.rs: the reader of plugin.toml;
# - plugin-sdk/webcyclone.d.ts: the declarations of TypeScript of the SDK, and their copies in plugin-sdk/template and
#   plugins/examples/*;
# - the version of the contract in crates/plugin_engine/wit/engine.wit;
# - from the table of methods of the control API, not from WIT (docs/decisions/0092): its reference
#   docs/agent/methods.md and the shapes of its methods crates/control_api/methods.stamp, which is written only
#   when the version of the control API moved with a changed shape;
# - from the codes of errors and the rules of the control API (docs/decisions/0100): docs/agent/errors.md and
#   docs/agent/closed.md;
# - the extension points as data, crates/plugin_api/src/points.rs, and from them, the permissions of the core and the
#   examples of docs/agent/examples (docs/decisions/0099): the pages docs/agent/points and the examples the binary
#   carries, crates/control_api/src/points/examples.rs.
#
# The checks that they are up to date are ordinary tests, scripts/ci.sh runs them. After a change of the engine,
# rebuild its module: sh scripts/build-plugin-engine.sh.
set -eu
cd "$(dirname "$0")/.."

WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test --locked --quiet \
    -p webcyclone-plugin-api-bindgen --test bindings match_the_wit_files
WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test --locked --quiet \
    -p webcyclone-control-api --test reference match_the_table
WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test --locked --quiet \
    -p webcyclone-control-api --test points match_the_contract
WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test --locked --quiet \
    -p webcyclone-control-api --test agent_docs matches_the_
