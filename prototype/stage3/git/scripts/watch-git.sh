#!/bin/sh
# Question 6: which files inside the git directory change on each operation, for an ordinary repository and
# for a linked working tree (`git worktree`). The list for the point of the contract «events of `.git`».
#
#   sh scripts/isolated.sh <home> sh scripts/watch-git.sh <empty dir>
#
# The events come from FSEvents through `notify` 8, the watcher of the core; objects are folded into
# objects/<xx>/<object> and objects/pack/….
set -eu
here=$(cd "$(dirname "$0")/.." && pwd -P)
probe="$here/target/release/webcyclone-stage3-git-probe"
root=$1
mkdir -p "$root"
root=$(cd "$root" && pwd -P)
cd "$root"

w() {
    dirs=$1
    label=$2
    shift 2
    "$probe" watch "$dirs" "$label" -- "$@" || echo "(the command failed)"
    echo
}

git init -q --bare -b main origin.git
git init -q -b main repo
cd repo
seq 1 20 > a.txt
echo b > b.txt
git add -A && git commit -q -m base
git remote add origin "$root/origin.git"
git push -q -u origin main
git branch other
git switch -q other && echo other > other.txt && git add other.txt && git commit -q -m other && git switch -q main
git clone -q "$root/origin.git" "$root/peer"
(cd "$root/peer" && echo peer > peer.txt && git add peer.txt && git commit -q -m peer && git push -q origin main)
# The index is fresh: git status of the watched commands should not need to write it.
git update-index -q --refresh

echo "# События внутри каталога git"
echo
echo "## Обычный репозиторий (пути относительно корня рабочего каталога)"
echo
seq 1 20 | sed 's/^5$/FIVE/' > a.txt
w "$root/repo" "чтение: git status с GIT_OPTIONAL_LOCKS=0" env GIT_OPTIONAL_LOCKS=0 git status --porcelain=v2
touch a.txt b.txt
w "$root/repo" "чтение: git status без GIT_OPTIONAL_LOCKS, файлы тронуты" git status --porcelain=v2
touch a.txt b.txt
w "$root/repo" "чтение: статус, лог, blame, ветки через gix (файлы тронуты)" sh -c "'$probe' bench . status --times 1 && '$probe' bench . log all --times 1 && '$probe' bench . blame a.txt --times 1 && '$probe' bench . refs --times 1 && '$probe' bench . branch --times 1"
w "$root/repo" "стейджинг файла: git add" git add a.txt
w "$root/repo" "коммит" git commit -q -m five
w "$root/repo" "создание ветки" git branch feature
w "$root/repo" "переключение ветки" git switch -q other
w "$root/repo" "переключение обратно" git switch -q main
w "$root/repo" "fetch с новыми коммитами" git fetch -q origin
w "$root/repo" "merge (без конфликта, fast-forward нет)" git merge -q --no-edit origin/main
w "$root/repo" "push" git push -q origin main
w "$root/repo" "rebase other на main" sh -c "git switch -q other && git rebase -q main && git switch -q main"
echo change > b.txt
w "$root/repo" "stash push" git stash push -q
w "$root/repo" "stash pop" git stash pop -q
git checkout -q -- b.txt
w "$root/repo" "удаление ветки" git branch -q -D feature
git switch -q -c conflict && echo conflict-a > b.txt && git commit -q -am a && git switch -q main && echo conflict-b > b.txt && git commit -q -am b
w "$root/repo" "merge с конфликтом" git merge -q --no-edit conflict
w "$root/repo" "merge --abort" git merge --abort
w "$root/repo" "git gc (упаковка: packed-refs, pack)" git gc -q
w "$root/repo" "commit-graph write" git commit-graph write --reachable

echo "## Рабочая копия git worktree: [0] — главный репозиторий (общий каталог .git), [1] — рабочая копия (файл .git)"
echo
git worktree add -q "$root/wt" -b wt
cd "$root/wt"
seq 1 20 | sed 's/^7$/SEVEN/' > a.txt
both="$root/repo:$root/wt"
w "$both" "стейджинг в рабочей копии" git add a.txt
w "$both" "коммит в рабочей копии" git commit -q -m seven
w "$both" "переключение ветки в рабочей копии" git switch -q -c wt2
w "$both" "fetch из рабочей копии" git fetch -q origin
touch a.txt
w "$both" "git status в рабочей копии без GIT_OPTIONAL_LOCKS, файл тронут" git status --porcelain=v2
cd "$root/repo"
w "$both" "коммит в главном репозитории (видит ли рабочая копия)" sh -c "echo main >> b.txt && git commit -q -am main-commit"
