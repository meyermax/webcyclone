#!/bin/sh
# Question 3: gix against the system git on the big repository (scripts/make-big-repository.py of the root), and the cost of a
# process on this machine. Prints a Markdown report to stdout.
#
#   sh scripts/bench.sh <scratch dir> [times]
#
# Builds <scratch dir>/big when it is not there (about a minute), puts it into a known state: a fresh index,
# 20 changed files, 5 of them staged, 10 new files, the ignored node_modules with 30 000 files.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd -P)
scratch=$1
times=${2:-5}
mkdir -p "$scratch"
scratch=$(cd "$scratch" && pwd -P)
probe="$here/target/release/webcyclone-stage3-git-probe"
iso="sh $here/scripts/isolated.sh $scratch/home"
repo=$scratch/big
long=src/core/long-history.ts

[ -x "$probe" ] || (cd "$here" && cargo build --release --quiet)
if [ ! -d "$repo" ]; then
    $iso python3 "$here/../../../scripts/make-big-repository.py" "$repo" --commits 50000 --files 20000 --node-modules 30000
fi

# A known state.
cd "$repo"
$iso git checkout -q -f main
$iso git clean -q -fd -e node_modules
rm -f .git/objects/info/commit-graph
rm -rf .git/objects/info/commit-graphs
i=0
for file in $(ls src/pkg01*/module-00*.ts | head -20); do
    echo "// changed by the benchmark" >> "$file"
    i=$((i + 1))
    if [ $i -le 5 ]; then $iso git add "$file"; fi
done
for i in 0 1 2 3 4 5 6 7 8 9; do echo "new $i" > "src/new-file-$i.ts"; done
$iso git update-index -q --refresh || true
feature=$($iso git for-each-ref --format='%(refname:short)' --count=1 refs/heads/feature)
# An upstream far away: main is thousands of commits ahead of it and a few behind.
$iso git config remote.origin.url /nonexistent/origin.git
$iso git config remote.origin.fetch '+refs/heads/*:refs/remotes/origin/*'
$iso git config branch.main.remote origin
$iso git config branch.main.merge refs/heads/main
$iso git update-ref refs/remotes/origin/main "$feature"

echo "# Замеры на большом репозитории"
echo
echo "- $(date '+%Y-%m-%d %H:%M'), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) ядер; $(git --version); load average: $(sysctl -n vm.loadavg)"
echo "- Репозиторий: $($iso git rev-list --all --count) коммитов, $($iso git ls-files | wc -l | tr -d ' ') файлов в индексе, $(find node_modules -type f | wc -l | tr -d ' ') файлов в node_modules, $($iso git for-each-ref refs/heads | wc -l | tr -d ' ') веток, $($iso git tag | wc -l | tr -d ' ') меток; $long: $(wc -l < $long | tr -d ' ') строк, $($iso git rev-list --count HEAD -- $long) коммитов"
echo "- Каждое число — медиана из $times прогонов и худший; gix — время внутри процесса пробы после открытия репозитория (open — отдельной строкой), git — запуск процесса с GIT_OPTIONAL_LOCKS=0 целиком
- upstream ветки main — origin/main, поставлен на $feature (впереди/позади считаются по всей истории)"
echo

section() {
    echo
    echo "## $1"
    echo
    echo '```'
}
done_section() {
    echo '```'
}

section "Сверка gix и git на этом репозитории"
$iso "$probe" compare "$repo" "$long" || true
done_section

g() { $iso "$probe" bench "$repo" "$@" --times "$times" | tail -n 2; }
gitb() { $iso "$probe" bench "$repo" git "$@" --times "$times" | tail -n 1; }

run_all() {
    echo "-- gix"
    g open
    g status
    g status-no-ignored
    g status-collapsed
    g log 1000 topo
    g first-commit
    g log all topo
    g log all date
    g log 1000 time
    g log all time
    g log-all-refs
    g log-author Елена
    g blame "$long"
    g refs
    g branch
    g changes HEAD
    g head-blob "$long"
    echo "-- git"
    gitb status --porcelain=v2 -z --untracked-files=all --ignored=no
    gitb status --porcelain=v2 -z --untracked-files=normal --ignored=traditional
    gitb log --format=%H%x20%P --topo-order -n 1000
    gitb log --format=%H%x20%P --topo-order
    gitb log --format=%H%x20%P --date-order
    gitb log --format=%H%x20%P -n 1000
    gitb log --format=%H%x20%P
    gitb log --format=%H%x20%P --topo-order --branches --tags --remotes HEAD
    gitb log --format=%H --author=Елена --fixed-strings
    gitb blame --porcelain HEAD -- "$long"
    gitb for-each-ref
    gitb rev-list --left-right --count "main...origin/main"
    gitb status --porcelain=v2 --branch --untracked-files=no
    gitb diff-tree -r -M --name-status HEAD
    gitb cat-file blob "HEAD:$long"
}

section "Без commit-graph"
run_all
done_section

$iso git commit-graph write --reachable --no-progress
section "С commit-graph (git commit-graph write --reachable)"
run_all
done_section

section "Память процесса (maximum resident set size, один прогон)"
mem() {
    label=$1
    shift
    rss=$(/usr/bin/time -l "$@" 2>&1 > /dev/null | awk '/maximum resident set size/ {print $1}')
    echo "$label: $((rss / 1024 / 1024)) MiB"
}
mem "gix status" $iso "$probe" bench "$repo" status --times 1
mem "gix log all topo" $iso "$probe" bench "$repo" log all topo --times 1
mem "gix log all refs" $iso "$probe" bench "$repo" log-all-refs --times 1
mem "gix blame" $iso "$probe" bench "$repo" blame "$long" --times 1
mem "gix open" $iso "$probe" bench "$repo" open --times 1
mem "git status" $iso env GIT_OPTIONAL_LOCKS=0 git status --porcelain=v2 --untracked-files=all
mem "git log all topo" $iso git log --format=%H%x20%P --topo-order
mem "git blame" $iso git blame --porcelain HEAD -- "$long"
mem "git --version" git --version
done_section

section "Все файлы тронуты (touch): индекс устарел, каждый файл надо читать"
find src -type f -exec touch {} +
echo "-- gix, индекс не записывается"
g status-no-ignored
echo "-- git с GIT_OPTIONAL_LOCKS=0: индекс тоже не записывается"
gitb status --porcelain=v2 -z --untracked-files=all --ignored=no
echo "-- git без GIT_OPTIONAL_LOCKS: первый прогон обновляет индекс, дальше быстро"
began=$(python3 -c 'import time; print(time.time())')
$iso git status --porcelain=v2 > /dev/null
python3 -c "import time; print('git status, refreshing the index: %.1f ms' % ((time.time() - $began) * 1000))"
gitb status --porcelain=v2 -z --untracked-files=all --ignored=no
done_section

section "Потоки и отмена: gix (scripts: probe cancel) и git status (ps -M во время работы, файлы тронуты)"
$iso "$probe" cancel "$repo"
find src -type f -exec touch {} +
most=0
$iso env GIT_OPTIONAL_LOCKS=0 git status --porcelain=v2 > /dev/null &
pid=$!
while kill -0 $pid 2> /dev/null; do
    threads=$(ps -M -p $pid 2> /dev/null | tail -n +2 | wc -l | tr -d ' ')
    [ "$threads" -gt "$most" ] && most=$threads
done
wait $pid || true
echo "git status: at most $most threads"
$iso git update-index -q --refresh || true
done_section

section "Цена запуска процесса: git --version, 100 раз"
$iso "$probe" bench "$repo" git --version --times 100 | tail -n 1
echo "то же для /usr/bin/true и для /usr/bin/git (обёртка Apple, ищет xcrun):"
$iso "$probe" bench "$repo" run /usr/bin/true --times 100 | tail -n 1
$iso "$probe" bench "$repo" run /usr/bin/git --version --times 100 | tail -n 1
done_section
echo
echo "load average в конце: $(sysctl -n vm.loadavg)"
