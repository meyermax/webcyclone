#!/bin/sh
# Question 5: the writes of the system git, each on a temporary repository, with the exact calls and what git
# answers. Prints Markdown.
#
#   sh scripts/isolated.sh <home> sh scripts/writes.sh <empty dir>
#
# Every command runs with the environment the plugin would give git (`ni` below) and with stdin from /dev/null.
# Network: none. "Remote" repositories are bare ones on the disk; the refusals of https and ssh come from
# 127.0.0.1 (a local server that answers 401, a closed port) and from the reserved name `nonexistent.invalid`.
set -u
here=$(cd "$(dirname "$0")" && pwd -P)
root=$1
mkdir -p "$root"
root=$(cd "$root" && pwd -P)
cd "$root"

# The environment the plugin gives every git it starts (proposal; question 5).
ni() {
    env \
        GIT_TERMINAL_PROMPT=0 \
        GIT_ASKPASS=/usr/bin/false \
        SSH_ASKPASS=/usr/bin/false \
        SSH_ASKPASS_REQUIRE=force \
        GCM_INTERACTIVE=never \
        GIT_EDITOR=true \
        GIT_SEQUENCE_EDITOR=true \
        GIT_MERGE_AUTOEDIT=no \
        GIT_PAGER=cat \
        PAGER=cat \
        LC_ALL=C \
        git -c color.ui=false -c core.quotepath=false "$@"
}

n=0
show() {
    label=$1
    shift
    n=$((n + 1))
    echo
    echo "### $n. $label"
    echo
    echo '```'
    echo "\$ $*" | sed "s|$root|<root>|g"
    "$@" > "$root/.out" 2> "$root/.err" < /dev/null
    code=$?
    sed "s|$root|<root>|g; s/^/1> /" "$root/.out" | head -n 25
    # Progress lines end with \r: one record per line here, the \r shown as ⏎.
    LC_ALL=C sed "s|$root|<root>|g" "$root/.err" | LC_ALL=C tr '\r' '\036' | LC_ALL=C sed 's/\x1e/⏎\
/g' | sed '/^$/d; s/^/2> /' | head -n 40
    echo "exit $code"
    echo '```'
}

note() {
    echo
    echo "$*"
}

repo() {
    rm -rf "$1"
    git init -q -b main "$1"
    (cd "$1" && printf 'one\ntwo\nthree\n' > a.txt && printf 'alpha\nbeta\n' > b.txt && git add -A && git commit -q -m base)
}

echo "# Запись системным git: вызовы и ответы"
echo
echo "$(git --version), $(ssh -V 2>&1); окружение каждого вызова — функция ni в scripts/writes.sh"

echo
echo "## Коммит"
repo commit
cd commit
printf 'one\ntwo\nTHREE\n' > a.txt
printf 'alpha\nBETA\n' > b.txt
git add a.txt
show "Коммит выбранного файла, сообщение из stdin, без индекса (--only): в коммит идёт b.txt из рабочего каталога, a.txt остаётся в индексе" \
    sh -c 'printf "Сообщение с кириллицей\n\n#123 — строка с решёткой\n" | env GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true LC_ALL=C git commit -q -F - --only -- b.txt && git show --stat --format="%s%n%b" HEAD && git diff --cached --name-only'
echo "new" > new.txt
show "Новый неотслеживаемый файл в --only без add" ni commit -q -F /dev/null --only -- new.txt
show "Пустое сообщение" sh -c 'printf "   \n" | git commit -q -F - --only -- a.txt'
mkdir -p .git/hooks
printf '#!/bin/sh\necho "lint: 2 errors in a.txt" >&2\nexit 1\n' > .git/hooks/pre-commit
chmod +x .git/hooks/pre-commit
show "Хук pre-commit отклонил коммит (a.txt в индексе)" sh -c 'git diff --cached --name-only; printf "msg\n" | LC_ALL=C GIT_EDITOR=true git commit -F -'
rm .git/hooks/pre-commit
printf '#!/bin/sh\ngrep -q "^[A-Z][A-Z]*-[0-9]" "$1" || { echo "commit-msg: the message must start with a ticket like ABC-1" >&2; exit 1; }\n' > .git/hooks/commit-msg
chmod +x .git/hooks/commit-msg
show "Хук commit-msg отклонил сообщение" sh -c 'printf "no ticket\n" | LC_ALL=C GIT_EDITOR=true git commit -F -'
rm .git/hooks/commit-msg
: > .git/index.lock
show "Индекс занят другим git (index.lock)" sh -c 'printf "msg\n" | LC_ALL=C git commit -q -F -'
rm .git/index.lock
cd "$root"
repo clean
cd clean
show "Нечего коммитить" sh -c 'printf "msg\n" | LC_ALL=C git commit -q -F -'
cd "$root"

note "Частичный коммит, не трогающий чужой индекс (вариант C): временный индекс из HEAD, в него фрагмент, коммит им, потом запись этого пути в настоящем индексе приводится к HEAD."
repo partial
cd partial
seq 1 20 | sed 's/^/l/' > c.txt
git add c.txt && git commit -q -m c
seq 1 20 | sed 's/^/l/; s/^l2$/L2/; s/^l19$/L19/' > c.txt
printf 'staged by the user\n' > b.txt
git add b.txt
show "GIT_INDEX_FILE: коммит одного фрагмента c.txt, b.txt пользователя остаётся в индексе" sh -c '
    tmp=$(mktemp "$PWD/.git/probe-index.XXXXXX")
    GIT_INDEX_FILE=$tmp git read-tree HEAD &&
    git diff --no-color --no-ext-diff -- c.txt | awk "/^@@/{n++} n<2" | GIT_INDEX_FILE=$tmp git apply --cached - &&
    printf "one fragment\n" | GIT_INDEX_FILE=$tmp LC_ALL=C git commit -q -F - &&
    git reset -q -- c.txt && rm -f "$tmp" &&
    git show --format=%s --stat HEAD && echo "-- index against HEAD:" && git diff --cached --name-status && echo "-- worktree against index:" && git diff --name-status'
cd "$root"

echo
echo "## Ветки"
repo branches
cd branches
show "Создать и переключиться" ni switch -c feature
echo "feature" > f.txt && git add f.txt && git commit -q -m feature
show "Создать ветку в другом месте, не переключаясь" ni branch from-base HEAD~1
git switch -q main
show "Удалить невлитую ветку (-d)" ni branch -d feature
show "Удалить невлитую ветку (-D)" ni branch -D feature
show "Удалить текущую ветку" ni branch -d main
git switch -q -c other && printf 'one\ntwo\nOTHER\n' > a.txt && git commit -q -am other && git switch -q main
printf 'one\ntwo\nLOCAL\n' > a.txt
show "Переключиться при локальных изменениях, которые помешают" ni switch other
show "Переключиться, перенеся изменения (--merge)" ni switch --merge other
git checkout -q -f main
cd "$root"

echo
echo "## Merge и rebase с конфликтом"
conflict() {
    repo "$1"
    (cd "$1" && git switch -q -c other && printf 'one\ntwo\nTHEIRS\n' > a.txt && git commit -q -am theirs &&
        git switch -q main && printf 'one\ntwo\nOURS\n' > a.txt && git commit -q -am ours)
}
conflict merge
cd merge
show "merge с конфликтом" ni merge --no-edit other
show "Состояние: файлы и статус" sh -c 'ls .git | grep -E "MERGE|REBASE|CHERRY|REVERT|rebase"; git status --porcelain=v2 --branch'
show "Продолжить, пока конфликт не разрешён" ni commit --no-edit
printf 'one\ntwo\nRESOLVED\n' > a.txt
show "Разрешить и продолжить: add и merge --continue" sh -c 'git add a.txt && env GIT_EDITOR=true LC_ALL=C git merge --continue && git log --oneline --graph -3'
cd "$root"
conflict merge-abort
cd merge-abort
git merge --no-edit other > /dev/null 2>&1
show "Прервать merge" sh -c 'LC_ALL=C git merge --abort && git status --porcelain=v2 && ls .git | grep MERGE; true'
printf 'one\ntwo\nDIRTY\n' > a.txt
show "merge при незакоммиченных изменениях того же файла" ni merge --no-edit other
git checkout -q -- a.txt
cd "$root"
conflict rebase
cd rebase
show "rebase с конфликтом" ni rebase other
show "Состояние rebase" sh -c 'ls .git | grep -E "rebase|REBASE"; cat .git/rebase-merge/head-name .git/rebase-merge/msgnum .git/rebase-merge/end 2>/dev/null; git status --porcelain=v2 --branch'
printf 'one\ntwo\nRESOLVED\n' > a.txt
show "Разрешить и продолжить: add и rebase --continue" sh -c 'git add a.txt && env GIT_EDITOR=true LC_ALL=C git rebase --continue && git log --oneline -3'
cd "$root"
conflict rebase-abort
cd rebase-abort
git rebase other > /dev/null 2>&1
show "Прервать rebase" sh -c 'LC_ALL=C git rebase --abort && git log --oneline -1 && ls .git | grep -i rebase; true'
printf 'one\ntwo\nDIRTY\n' > a.txt
show "rebase при незакоммиченных изменениях" ni rebase other
git checkout -q -- a.txt
cd "$root"

echo
echo "## Stash"
repo stash
cd stash
printf 'one\ntwo\nSTASHED\n' > a.txt
echo "untracked" > u.txt
show "stash push с сообщением и неотслеживаемыми" ni stash push --include-untracked -m "моя работа"
printf 'alpha\nONLY B\n' > b.txt
show "stash push одного пути" ni stash push -m "only b" -- b.txt
show "Список" ni stash list --format=%H%x20%gd%x20%gs
printf 'one\ntwo\nCONFLICT\n' > a.txt && git commit -q -am conflicting
show "apply с конфликтом" ni stash apply stash@{1}
git checkout -q -f HEAD && rm -f u.txt
show "Изменения записи (против первого родителя)" ni stash show --name-status --include-untracked stash@{1}
show "drop" ni stash drop stash@{0}
show "pop последней" ni stash pop
cd "$root"

echo
echo "## Push, fetch, pull на локальном голом репозитории"
git init -q --bare -b main origin.git
python3 "$here/../../../../scripts/make-big-repository.py" seed --commits 300 --files 400 > /dev/null
(cd seed && git push -q "$root/origin.git" main)
git clone -q origin.git mine
git clone -q origin.git theirs
cd mine
git switch -q -c new-branch
echo new > new.txt && git add new.txt && git commit -q -m new
show "push новой ветки с upstream" ni push --porcelain --progress -u origin HEAD
show "upstream после push" ni rev-parse --abbrev-ref --symbolic-full-name @{u}
cd "$root/theirs"
echo theirs > theirs.txt && git add theirs.txt && git commit -q -m theirs && git push -q origin main
cd "$root/mine"
git switch -q main
echo mine > mine.txt && git add mine.txt && git commit -q -m mine
show "push отклонён: на сервере есть новые коммиты (fetch first)" ni push --porcelain --progress origin main
show "fetch с прогрессом и машинным выводом" ni fetch --porcelain --progress --prune origin
show "push отклонён: non-fast-forward (после fetch)" ni push --porcelain origin main
show "pull без настройки pull.rebase при расхождении" ni pull --no-edit
show "pull --ff-only при расхождении" ni pull --ff-only
show "pull --no-rebase (merge)" ni pull --no-rebase --no-edit
show "push после merge" ni push --porcelain origin main
cd "$root"
printf '#!/bin/sh\necho "policy: pushes to main are closed" >&2\nexit 1\n' > origin.git/hooks/pre-receive
chmod +x origin.git/hooks/pre-receive
cd mine
echo more > more.txt && git add more.txt && git commit -q -m more
show "push отклонён хуком сервера (pre-receive)" ni push --porcelain origin main
show "push в несуществующий репозиторий" ni push --porcelain /nonexistent/repo.git main
show "fetch из несуществующего репозитория" ni fetch /nonexistent/repo.git
rm "$root/origin.git/hooks/pre-receive"
cd "$root"
# Two clones that change the same line: the pull of the second one conflicts.
git init -q --bare -b main pull.git
git clone -q pull.git a 2> /dev/null
(cd a && printf 'one\ntwo\nthree\n' > c.txt && git add c.txt && git commit -q -m base && git push -q origin main)
git clone -q pull.git b
(cd a && printf 'one\nTWO BY A\nthree\n' > c.txt && git commit -q -am a && git push -q origin main)
(cd b && printf 'one\nTWO BY B\nthree\n' > c.txt && git commit -q -am b)
cp -R b b-merge
cd b
show "pull --rebase с конфликтом" ni pull --rebase
show "Состояние после pull --rebase" sh -c 'ls .git | grep -iE "rebase|MERGE"; git status --porcelain=v2 | head -3'
ni rebase --abort > /dev/null 2>&1
cd "$root/b-merge"
show "pull --no-rebase с конфликтом" ni pull --no-rebase --no-edit
show "Состояние после pull --no-rebase" sh -c 'ls .git | grep -iE "rebase|MERGE"; git status --porcelain=v2 | head -3'
ni merge --abort > /dev/null 2>&1
cd "$root"

echo
echo "## Прогресс"
show "clone --progress --no-local: сырой поток ошибок (записи через возврат каретки, здесь ⏎)" ni clone --progress --no-local origin.git progress-clone

echo
echo "## Язык сообщений"
cd merge
show "Переводы git на этой машине" sh -c 'ls "$(git --exec-path)/../../share/locale/ru/LC_MESSAGES/" 2>&1 | head -3; git version --build-options | head -12'
show "LANG=ru_RU.UTF-8 без LC_ALL" env LANG=ru_RU.UTF-8 LC_ALL= LC_MESSAGES= git checkout nonexistent-branch
show "LANG=ru_RU.UTF-8 LC_ALL=C" env LANG=ru_RU.UTF-8 LC_ALL=C git checkout nonexistent-branch
show "LANG=ru_RU.UTF-8 LC_MESSAGES=C" env LANG=ru_RU.UTF-8 LC_ALL= LC_MESSAGES=C git checkout nonexistent-branch
show "Пути с кириллицей при LC_ALL=C, -z" sh -c 'echo x > "Отчёт.md" && LC_ALL=C git status --porcelain=v2 -z | tr "\0" "\n"; rm "Отчёт.md"'
cd "$root"

echo
echo "## Диффы для патча: настройки пользователя"
repo prefixes
cd prefixes
printf 'one\nTWO\nthree\n' > a.txt
git config diff.noprefix true
show "git diff при diff.noprefix=true: нет a/ и b/" git diff --no-color
show "git diff-files -p (сантехника): префиксы на месте" git diff-files -p --no-color
show "git -c diff.noprefix=false diff" git -c diff.noprefix=false diff --no-color
cd "$root"

echo
echo "## Сеть без вопросов: https, ssh, парольная фраза"
python3 - "$root/port" > /dev/null 2>&1 <<'PY' &
import http.server, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="probe"')
        self.send_header("Content-Length", "0")
        self.end_headers()
    def log_message(self, *a):
        pass
server = http.server.HTTPServer(("127.0.0.1", 0), H)
open(sys.argv[1], "w").write(str(server.server_address[1]))
server.serve_forever()
PY
server=$!
while [ ! -s "$root/port" ]; do sleep 0.1; done
port=$(cat "$root/port")
show "https, сервер просит пароль; окружение ni" ni ls-remote "http://127.0.0.1:$port/repo.git"
show "https, без GIT_TERMINAL_PROMPT и askpass, без терминала" env -u GIT_ASKPASS -u SSH_ASKPASS LC_ALL=C git ls-remote "http://127.0.0.1:$port/repo.git"
show "https под управляющим терминалом без GIT_TERMINAL_PROMPT и askpass: спрашивает имя (снят через 3 с)" python3 "$here/tty.py" 3 env -u GIT_ASKPASS -u SSH_ASKPASS LC_ALL=C git ls-remote "http://127.0.0.1:$port/repo.git"
show "https под управляющим терминалом, окружение ni" python3 "$here/tty.py" 3 env GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=/usr/bin/false LC_ALL=C git ls-remote "http://127.0.0.1:$port/repo.git"
kill $server 2> /dev/null
wait $server 2> /dev/null
show "ssh, порт закрыт" ni ls-remote ssh://git@127.0.0.1:1/repo.git
show "ssh, хоста нет" ni ls-remote ssh://git@nonexistent.invalid/repo.git
rm -f "$root/key" "$root/key.pub"
ssh-keygen -q -t ed25519 -N "secret phrase" -f "$root/key" -C probe
note "Парольная фраза: настоящего ssh-сервера нет, поэтому то же чтение пароля (read_passphrase OpenSSH) проверено на ssh-keygen -y, который расшифровывает ключ. Запуск под псевдотерминалом — scripts/tty.py: процесс с управляющим терминалом, как приложение, запущенное из терминала."
show "Без управляющего терминала (как из Finder), stdin /dev/null" env -u SSH_ASKPASS -u SSH_ASKPASS_REQUIRE ssh-keygen -y -f "$root/key"
show "С управляющим терминалом, без SSH_ASKPASS: ждёт ввода (снят через 3 с)" python3 "$here/tty.py" 3 env -u SSH_ASKPASS -u SSH_ASKPASS_REQUIRE ssh-keygen -y -f "$root/key"
show "С управляющим терминалом, SSH_ASKPASS=/usr/bin/false SSH_ASKPASS_REQUIRE=force" python3 "$here/tty.py" 3 env SSH_ASKPASS=/usr/bin/false SSH_ASKPASS_REQUIRE=force ssh-keygen -y -f "$root/key"
echo
echo "Конец."
