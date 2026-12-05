#!/bin/sh
# Checks the declarations of the SDK (plugin-sdk/webcyclone.d.ts, generated from the WIT files) with the real
# compiler of TypeScript 7.0.2, the version the built-in plugin lsp downloads (crates/builtin/lsp/src/lib.rs:
# PINNED and the sha512 of the package). A plugin that uses the API passes; mistakes in its use are errors. Then the
# examples (plugins/examples) and the template of a plugin (plugin-sdk/template) as they are, each with its own
# tsconfig.json and webcyclone.d.ts, the way a folder of plugins of the user has them (docs/decisions/0082).
#
#   scripts/check-plugin-sdk.sh <directory>
#
# The package is downloaded once into <directory> straight from registry.npmjs.org and checked by its sha512; the
# plugin is checked in a copy there. Only macOS on Apple silicon: the sha512 of the other platforms is in lib.rs.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
work=${1:?usage: $0 <directory>}
mkdir -p "$work"
work=$(cd "$work" && pwd)

sha512="gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA=="
tgz=$work/typescript-darwin-arm64-7.0.2.tgz
tsc=$work/typescript/package/lib/tsc
if [ ! -x "$tsc" ]; then
    curl -sS -fL -o "$tgz" https://registry.npmjs.org/@typescript/typescript-darwin-arm64/-/typescript-darwin-arm64-7.0.2.tgz
    got=$(openssl dgst -sha512 -binary "$tgz" | base64)
    if [ "$got" != "$sha512" ]; then
        echo "the sha512 of the package differs: $got" >&2
        exit 1
    fi
    mkdir -p "$work/typescript"
    tar -xzf "$tgz" -C "$work/typescript"
fi
"$tsc" --version

failed=0
check() { # label, expected: pass | fail, sed expression or empty
    rm -rf "$work/plugin"
    cp -R "$here/plugin-sdk/check/plugin" "$work/plugin"
    cp "$here/plugin-sdk/webcyclone.d.ts" "$here/plugin-sdk/check/tsconfig.json" "$work/plugin/"
    if [ -n "$3" ]; then
        sed -i '' "$3" "$work/plugin/src/main.ts"
    fi
    out=$(cd "$work/plugin" && "$tsc" -p . 2>&1) && code=0 || code=$?
    first=$(printf '%s\n' "$out" | grep -m1 'error TS' || true)
    if { [ "$2" = pass ] && [ "$code" -eq 0 ]; } || { [ "$2" = fail ] && [ "$code" -ne 0 ]; }; then
        echo "ok	$1	$first"
    else
        echo "UNEXPECTED	$1	exit $code	$out"
        failed=1
    fi
}

check "the plugin as written" pass ""
check "a typo in a service: documents.activ()" fail 's/documents\.active()/documents.activ()/'
check "a typo in a namespace: toolWindow.refresh" fail 's/toolWindows\.refresh(/toolWindow.refresh(/'
check "a typo in a handler: comandHandler" fail 's/commandHandler:/comandHandler:/'
check "a typo in a method: listItem" fail 's/listItems:/listItem:/'
check "a wrong tag of a variant" fail 's/case "texts":/case "list":/'
check "a wrong field: newtext" fail 's/newText:/newtext:/'
check "a handler closed to third-party plugins: vcsHandler" fail 's/documentHandler: {/vcsHandler: {/'
check "a service closed to third-party plugins: background" fail 's/  documents,$/  documents, background,/'
check "a method named with a reserved word: secrets.delete" pass 's/      const name = text(settings.get("acme.sample.name"));/      await secrets.delete("token");\n      const name = text(settings.get("acme.sample.name"));/;s/  documents,$/  documents, secrets,/'
check "a missing argument of a service" fail 's/toolWindows\.refresh("acme.sample.list", undefined)/toolWindows.refresh("acme.sample.list")/'

folder() { # label, folder, expected: pass | fail, file of the folder, sed expression or empty
    rm -rf "$work/folder"
    cp -R "$2" "$work/folder"
    if [ -n "$5" ]; then
        sed -i '' "$5" "$work/folder/$4"
    fi
    out=$(cd "$work/folder" && "$tsc" -p . 2>&1) && code=0 || code=$?
    first=$(printf '%s\n' "$out" | grep -m1 'error TS' || true)
    if { [ "$3" = pass ] && [ "$code" -eq 0 ]; } || { [ "$3" = fail ] && [ "$code" -ne 0 ]; }; then
        echo "ok	$1	$first"
    else
        echo "UNEXPECTED	$1	exit $code	$out"
        failed=1
    fi
}

for example in "$here"/plugins/examples/*/; do
    name=$(basename "$example")
    folder "the example $name" "$example" pass src/main.ts ""
done
folder "the template" "$here/plugin-sdk/template" pass src/main.ts ""
# The folders check what they hold: a mistake in a module that main.ts imports, and in the template.
folder "a typo in a module of an example: project.readDirectry" "$here/plugins/examples/acme.todo" fail src/scan.ts \
    's/project\.readDirectory(/project.readDirectry(/'
folder "a wrong case of a variant in an example: gutter-icons" "$here/plugins/examples/acme.no-console" fail \
    src/main.ts 's/tag: "gutter-icon"/tag: "gutter-icons"/'
folder "a typo in the template: notifications.shw" "$here/plugin-sdk/template" fail src/main.ts \
    's/notifications\.show(/notifications.shw(/'
folder "an enum in the template, syntax the host cannot erase" "$here/plugin-sdk/template" fail src/main.ts \
    's/^export default {/enum Kind { A }\nexport default {/'
exit $failed
