#!/bin/sh
# SEC-2: does a read start a program that the configuration of the repository names? A clean filter
# (`.gitattributes` + `filter.<name>.clean` in `.git/config`) and `core.fsmonitor`, each a script that writes a
# line into a file when it runs.
#
#   sh scripts/isolated.sh <home> sh scripts/config-programs.sh <empty dir>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd -P)
probe="$here/target/release/webcyclone-stage3-git-probe"
root=$1
mkdir -p "$root"
root=$(cd "$root" && pwd -P)
cd "$root"

printf '#!/bin/sh\necho clean >> %s/ran-filter\ncat\n' "$root" > filter.sh
printf '#!/bin/sh\necho fsmonitor >> %s/ran-fsmonitor\nexit 1\n' "$root" > fsmonitor.sh
chmod +x filter.sh fsmonitor.sh
git init -q -b main repo
cd repo
printf 'a\n' > f.txt
echo '*.txt filter=probe' > .gitattributes
git add -A && git commit -q -m base
git config filter.probe.clean "$root/filter.sh"
git config filter.probe.smudge cat
git config core.fsmonitor "$root/fsmonitor.sh"
printf 'b\n' > f.txt

count() {
    printf '%s: filter %s, fsmonitor %s\n' "$1" "$(cat "$root/ran-filter" 2> /dev/null | wc -l | tr -d ' ')" \
        "$(cat "$root/ran-fsmonitor" 2> /dev/null | wc -l | tr -d ' ')"
    rm -f "$root/ran-filter" "$root/ran-fsmonitor"
}
"$probe" bench . status --times 1 > /dev/null
count "gix status"
"$probe" bench . log all --times 1 > /dev/null
"$probe" bench . blame f.txt --times 1 > /dev/null
"$probe" bench . refs --times 1 > /dev/null
count "gix log, blame, refs"
GIT_OPTIONAL_LOCKS=0 git status --porcelain=v2 > /dev/null
count "git status, GIT_OPTIONAL_LOCKS=0"
GIT_OPTIONAL_LOCKS=0 git -c core.fsmonitor=false -c filter.probe.clean= -c filter.probe.smudge= status --porcelain=v2 > /dev/null
count "git -c core.fsmonitor=false -c filter.probe.clean= status"
