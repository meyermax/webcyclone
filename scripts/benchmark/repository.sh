#!/bin/sh
# The repository of the scenes s2-* of the benchmark (docs/decisions/0163): src/main.ts of ten thousand lines of
# TypeScript in HEAD and, in the working tree, 500 changes of it — lines changed, added, deleted and rewritten — one every
# twenty lines.
#
#   scripts/benchmark/repository.sh <a new directory>
set -eu
root=$1
mkdir -p "$root/src"

# Without the configuration of the person.
git_here() {
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$root" -c user.name=Test -c user.email=test@example.org \
        -c init.defaultBranch=main -c commit.gpgsign=false -c core.autocrlf=false "$@"
}

awk 'BEGIN {
    for (n = 1; n <= 10000; n++) {
        kind = n % 7
        if (kind == 0) print "// Step " n ": what the service keeps of a payment."
        else if (kind == 1) print "export function step" n "(value: number, name = \"step\"): string {"
        else if (kind == 2) print "    const total = value * " n " + name.length;"
        else if (kind == 3) print "    if (total > " n * 3 ") { return `${name}: ${total}`; }"
        else if (kind == 4) print "    return String(total - " n ");"
        else if (kind == 5) print "}"
        else print ""
    }
}' >"$root/src/main.ts"
printf '{ "name": "payments" }\n' >"$root/package.json"
git_here init -q
git_here add .
git_here commit -q -m "The steps of a payment"

awk '{
    change = (NR % 20 == 10) ? int(NR / 20) % 4 : -1
    if (change == 0) print $0 " // changed"
    else if (change == 1) { print; print "    log(\"added after " NR "\");"; print "    audit(total);" }
    else if (change == 2) next
    else if (change == 3) { gsub(/total/, "sum"); gsub(/value/, "amount"); print $0 " // rewritten" }
    else print
}' "$root/src/main.ts" >"$root/src/main.ts.new"
mv "$root/src/main.ts.new" "$root/src/main.ts"
