#!/bin/sh
# The repository of the scenes s5-* of the benchmark (docs/decisions/0167): a history of fifty thousand commits on main,
# every tenth of them the merge of a side branch of one commit, twenty authors, and two hundred branches in folders.
#
#   scripts/benchmark/log-repository.sh <a new directory> [the number of commits]
set -eu
root=$1
count=${2:-50000}
mkdir -p "$root"

# Without the configuration of the person.
git_here() {
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$root" -c init.defaultBranch=main \
        -c core.autocrlf=false "$@"
}

git_here init -q
awk -v count="$count" 'BEGIN {
    time = 1600000000
    # The commit <mark> on <ref>: from <from>, a merge of <merge> when it is not 0.
    for (n = 1; n <= count; n++) {
        side = n % 10 == 9
        merge = n % 10 == 0
        ref = side ? "refs/heads/side" : "refs/heads/main"
        message = merge ? "Merge the work of step " n : "Step " n ": what the service keeps of a payment"
        who = "Author " (n % 20) " <author" (n % 20) "@example.org> " (time + n * 600) " +0000"
        print "commit " ref
        print "mark :" n
        print "author " who
        print "committer " who
        print "data " length(message)
        print message
        if (side) { print "from :" (n - 1); last = n }
        else if (merge) { print "from :" main; print "merge :" last }
        else if (n > 1) print "from :" main
        print "M 100644 inline src/step" (n % 100) ".ts"
        text = "export const step = " n ";\n"
        print "data " length(text)
        printf "%s", text
        print ""
        if (!side) main = n
    }
    for (b = 1; b <= 200 && b * 200 <= count; b++) {
        print "reset refs/heads/feature/team-" (b % 10) "/task-" b
        print "from :" (b * 200)
        print ""
    }
    print "reset refs/heads/side"
    print "from 0000000000000000000000000000000000000000"
    print ""
}' | git_here fast-import --quiet
git_here checkout -q -f main
