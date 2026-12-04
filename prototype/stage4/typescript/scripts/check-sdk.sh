#!/bin/sh
# Question 6: a folder of a plugin with `webcyclone.d.ts` and `tsconfig.json` (what the IDE would write)
# passes the type check of the real tsc, and mistakes in the use of the API are errors.
# Usage: sh scripts/check-sdk.sh <tsc of TypeScript 7.0.2> <empty work directory>
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
tsc=${1:?tsc}
work=${2:?work directory}
mkdir -p "$work"

prepare() { # example → folder of the plugin as the IDE would leave it
    rm -rf "$work/$2"
    cp -R "$here/sdk/examples/$1" "$work/$2"
    cp "$here/sdk/webcyclone.d.ts" "$here/sdk/tsconfig.json" "$work/$2/"
}

check() { # label, folder, expected: pass | fail
    out=$(cd "$work/$2" && "$tsc" -p . 2>&1)
    code=$?
    first=$(printf '%s' "$out" | grep -m1 'error TS' || true)
    if [ "$3" = pass ] && [ $code -eq 0 ]; then verdict=ok; elif [ "$3" = fail ] && [ $code -ne 0 ]; then verdict=ok; else verdict=UNEXPECTED; fi
    echo "$verdict	$1	exit $code	$first"
}

for example in command tool-window-list diagnostics-quick-fix; do
    prepare "$example" "$example"
    check "$example as written" "$example" pass
done

mutate() { # label, example, file, sed expression
    prepare "$2" mutated
    sed -i '' "$4" "$work/mutated/$3"
    check "$1" mutated fail
}

mutate "typo in a function of the API: documents.activ()" command src/main.ts 's/documents\.active()/documents.activ()/'
mutate "typo in a service: toolWindows.refesh" tool-window-list src/main.ts 's/toolWindows\.refresh(WINDOW/toolWindows.refesh(WINDOW/'
mutate "typo in the name of a handler: comandHandler" command src/main.ts 's/commandHandler:/comandHandler:/'
mutate "typo in a method of a handler: listItem" tool-window-list src/main.ts 's/async listItems(/async listItem(/'
mutate "wrong case of an enum: severity warn" diagnostics-quick-fix src/main.ts 's/severity: "warning"/severity: "warn"/'
mutate "wrong variant payload: integer as text" tool-window-list src/main.ts 's/{ tag: "integer", val: todo.line }/{ tag: "integer", val: String(todo.line) }/'
mutate "an enum (not erasable)" command src/format.ts '1s/^/export enum Unit { Day }\n/'
mutate "a parameter property (not erasable)" command src/format.ts '1s/^/export class Box { constructor(private size: number) {} }\n/'
mutate "an assertion <T>x (not erasable)" command src/format.ts '$s/$/\nconst value: unknown = "s";\nexport const text = <string>value;/'
mutate "a type imported without type" command src/main.ts 's/type Plugin }/Plugin }/'
mutate "an import from npm" command src/format.ts '1s/^/import { debounce } from "lodash";\n/'
mutate "a module of Node.js" command src/format.ts '1s/^/import { readFile } from "node:fs";\n/'
mutate "a DOM global: document" command src/format.ts '1s/^/export const title = document.title;\n/'

# ECMAScript that tsc takes but QuickJS does not run: the editor says nothing, the host refuses it.
mutate_pass() { # label, example, file, sed expression
    prepare "$2" mutated
    sed -i '' "$4" "$work/mutated/$3"
    check "$1 (tsc takes it; the host has to refuse it)" mutated pass
}
mutate_pass "a decorator" command src/format.ts '1s/^/function d<T>(f: T, _c: ClassMethodDecoratorContext): T { return f; }\nexport class C { @d m(): void {} }\n/'
mutate_pass "an auto-accessor" command src/format.ts '1s/^/export class C { accessor size = 1; }\n/'
