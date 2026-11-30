# Этап 3, шаг 1: проба git — `gix` и системный `git`

Дата: 2026-11-30. Ветка `s3-probe-git`. Требования: GIT-1…GIT-7, AR-4, QA-3. Машина: macOS 26.2, Apple M4 Pro (12 ядер), Rust 1.100.0, `git` 2.50.1 (Homebrew, `/opt/homebrew/bin`), OpenSSH 10.0p2. Машину делили другие станции: load average 12–85 за день, замеры шли при 12–30 (число в каждом файле доказательств).

Код пробы: `prototype/stage3/git` (отдельный пакет, свой `Cargo.lock`, код рабочего пространства не менялся). Сырые выводы: `docs/plans/stage-3/evidence/step-1-git-*.md`. Все команды ниже — из `prototype/stage3/git`, `<scratch>` — пустой временный каталог; `scripts/isolated.sh <home> …` даёт и `git`, и `gix` одну конфигурацию пробы (без системной и без конфигурации владельца).

## Итог

1. **`gix` 0.91.0 читает верно.** На матрице из 63 случаев (12 функций, кириллица, CRLF, worktree, подмодуль, конфликты) `gix` совпал с `git` в 62; единственное расхождение — blame без отслеживания переименований, оно у `gix` выключено по умолчанию и включается параметром. На репозитории в 50 000 коммитов совпали статус, ветки, upstream, лог (`--topo-order`, `--date-order`, все ветки) и blame.
2. **Читаем `gix`'ом всё, кроме blame.** Статус 24 мс против 42 мс у `git`, лог целиком 33 мс против 74 мс (с commit-graph). Blame `gix` медленнее в 1,6 раза (1,49 с против 0,89 с), держит 686–959 МиБ против 307 МиБ, не умеет `--ignore-revs-file`, `-w`, `-M/-C` и не отменяется флагом — его берёт системный `git`.
3. **Фоновое чтение не мешает `git` пользователя:** `gix` и `git` с `GIT_OPTIONAL_LOCKS=0` не тронули в `.git` ни одного файла; `git status` без этой переменной берёт `index.lock` и переписывает индекс.
4. **Стейджинг фрагмента работает:** 15 случаев из 15 (CRLF, без перевода строки в конце, новый, удалённый, переименованный файл, кириллица, одна строка из блока) — и патчем через `git apply --cached`, и записью текста индекса через `hash-object` + `update-index`.
5. **Нашлось для контракта:** ядро убивает только сам процесс, и `ssh`, которого запустил `git`, остаётся сиротой; чтение `.git` рабочей копии worktree идёт вне каталога проекта; `gix status` сам запускает программы фильтров из `.git/config` мимо службы `processes` и её проверки доверия.
6. **`bek.rs` — только порядок строк лога** (переделка `BekBranchCreator`/`BekBranch`/`Merger` из intellij-community), раскладки линий в нём нет. На трёх историях его порядок совпал с `git --topo-order` в 95–100 % строк. Решение за владельцем, факты — в разделе 1.7.
7. **Правки форка не нужны.** Новая зависимость — `gix` (109 пакетов, `cargo deny` чист, исключений не нужно).

## Функция → движок

| Функция | Чем читать | Почему (число, репозиторий 50 000 коммитов, 20 000 файлов) |
| --- | --- | --- |
| Поиск репозитория (корень, выше проекта, worktree, подмодуль, пустой, отделённая голова) | `gix::discover` | 7/7 совпадений; открытие 0,2 мс |
| Текущая ветка, upstream, впереди/позади | `gix` (`branch_remote_tracking_ref_name`, `ahead_behind_counts`) | 6/6; 11 мс с commit-graph (у `git` 18 мс), 133 мс без (у `git` 187 мс) |
| Ветки и метки | `gix` (`references()`) | совпало; 13 мс против 17 мс |
| Статус (индекс↔HEAD, рабочий каталог↔индекс, неотслеживаемые, игнорируемые свёрнуто, конфликты) | `gix` (`status()`, флаг `parallel`) | 21/21 и 1/1 на большом; 24 мс против 42 мс (`-uall`) и 94–337 мс (`git` с `--ignored=traditional`); не пишет в `.git`, останавливается за 0–2,4 мс |
| Текст файла из HEAD и индекса, рабочий файл в виде git (основа отметок на поле) | `gix` (`head_tree`, `index`, `filter_pipeline`) | байт в байт с `cat-file` и `hash-object --path`; 2–3 мс против 7 мс |
| Лог с родителями, `--topo-order`/`--date-order`/по времени, все ветки | `gix` (`rev_walk`, `Sorting::TopoOrder`) с кэшем объектов 32 МиБ | 10/10 и 3/3 на больших, порядок строка в строку; с commit-graph весь лог 33 мс (`git` 74 мс), первые 1000 — 0,7 мс; без commit-graph 186 мс (`git` 225 мс) |
| Фильтр по ветке и автору | `gix` + своя проверка автора | 3/3; 170 мс против 214 мс |
| Изменения коммита | `gix` (`diff_tree_to_tree`, переименования по конфигурации) | 4/4 (как множество: порядок путей другой); 1,6 мс против 7–8 мс |
| Blame | **системный `git blame --porcelain`** | `gix` 1,49 с и 686–959 МиБ RSS в процессе приложения; `git` 0,89 с и 307 МиБ в своём процессе; у `gix` нет `--ignore-revs-file`, `-w`, `-M/-C`, нет флага отмены |
| Список stash | `gix` (журнал `refs/stash`) | 2/2 |
| «Идёт merge / rebase / cherry-pick / revert» | `gix` (`Repository::state()`) | 5/5 |
| Все записи и сеть | системный `git` | решение `0049`; вызовы — раздел 1.5 |

## 1. Вопрос → ответ → чем проверено

| Вопрос | Ответ | Чем проверено |
| --- | --- | --- |
| 1. `gix`: версия, лицензии, пакеты, флаги, сборка, `cargo deny` | `gix =0.91.0` без флагов по умолчанию, флаги `sha1`, `status`, `blame`, `revision`, `mailmap`, `parallel`. Сеть, учётные данные, архивы, обработчики сигналов (`interrupt`), `fsmonitor` выключены. Сжатие — `zlib-rs` (Rust), SHA-1 — `sha1dc` (Rust), кода на C нет. 109 пакетов для macOS (123 для четырёх платформ `deny.toml`), из них 53 `gix-*`; 62 имени новых для `Cargo.lock` корня (53 `gix-*` и `clru`, `crossbeam-channel`, `dashmap`, `faster-hex`, `nonempty`, `prodash`, `sha1dc`, `unicode-bom`, `unicode-normalization`), ещё 8 пакетов есть в другой версии (`parking_lot` 0.13, `jiff` 1.0, `zlib-rs` 0.6.9 и др.). Без `parallel` статус считается целиком до первого элемента и не прерывается (документация `gix::status::Iter`) — флаг нужен. Чистая сборка одного `gix`: 17,9 с release, 10,0 с dev | `cargo tree -e normal --target aarch64-apple-darwin`; сборка в отдельном каталоге `/usr/bin/time -p cargo build --release --locked` при load 25–37; `cargo deny --manifest-path Cargo.toml --config ../../../deny.toml check` → `advisories ok, bans ok, licenses ok, sources ok` |
| 2. Верность по функциям | 62 из 63 случаев совпали (таблица выше). Расхождение: `blame_file` без `rewrites` не идёт за переименованием файла (`git` идёт) — плагину ставить `rewrites: Some(default)`. Подробности, которые нужны шагам 3–8: прерванный статус возвращает **частичный** список без ошибки — признак прерывания плагин проверяет сам; изменения коммита `gix` отдаёт в порядке обхода деревьев; игнорируемые каталоги `gix` сворачивает (`node_modules/`), `git -uall` перечисляет каждый файл — нужный дереву вид у `gix` получается за один проход; имя в NFD, смена регистра на нечувствительной ФС, CRLF при `core.autocrlf`, `eol=crlf`, ссылка, бит исполнения — совпали | `… matrix <scratch>/matrix` → «63 cases, 1 differ», таблица в `evidence/step-1-git-matrix.md`; `… compare <big> src/core/long-history.ts` — 7/7 в `evidence/step-1-git-bench.md` |
| 3. Замеры на 50 000 коммитов, память, цена процесса | Таблица «Функция → движок» и раздел 1.3. Репозиторий строит `scripts/make-big-repo.py` (50 000 коммитов, 27 898 в `main`, слияния, 344 ветки, 11 меток, 20 003 файла, файл на 2678 строк с 6297 изменениями, 30 000 файлов в игнорируемом `node_modules`) за 47 с. Запуск процесса: `git --version` — медиана 4,2 мс, худший 15,0 мс из 100; `/usr/bin/true` 1,3/4,2 мс; обёртка Apple `/usr/bin/git` 16,0/68,3 мс | `sh scripts/bench.sh <scratch> 5` → `evidence/step-1-git-bench.md`; кэш объектов — `evidence/step-1-git-object-cache.md` |
| 4. Фон и отмена | Статус: флаг `should_interrupt_owned` останавливает за 0–2,4 мс после флага; до начала работы (~10 мс на загрузку индекса и атрибутов) флаг не смотрится. Лог — итератор: отмена между коммитами (0,0008 мс на коммит); но первый коммит топологического порядка без commit-graph ждёт обхода всей истории — 152 мс без возможности прерваться. Blame: флага нет; обёртка над базой объектов, которая отказывает после флага, останавливает за 0,3 мс (`bench.rs`, `Stoppable`). Потоки: статус `gix` — до 8 своих потоков (10 в процессе вместе с главным и вызывающим); у `git status` выборка `ps -M` видела 1 поток. Запись при чтении: `gix` (открытие, статус при тронутых файлах, лог, blame, ветки) — 0 событий в `.git`; `git status` с `GIT_OPTIONAL_LOCKS=0` — 0; без неё — `index.lock` и `index`. Ни `gix`, ни `git` с этой переменной индекс не освежают: после `touch` всех файлов каждый статус стоит 382–390 мс (`gix`) и 518 мс (`git`), пока кто-то не обновит индекс (`git status` пользователя — 548 мс один раз, дальше 41 мс). `gix` при открытии и статусе с `PATH=/usr/bin:/bin` не запускает `git` (`GIT_TRACE` пуст) | `… cancel <big>`; `scripts/watch-git.sh` → «чтение» в `evidence/step-1-git-watch.md`; раздел «Все файлы тронуты» в `evidence/step-1-git-bench.md` |
| 5. Запись системным `git` | Раздел 1.5: точные вызовы, 64 сценария с ответами `git` | `sh scripts/isolated.sh <home> sh scripts/writes.sh <scratch>/writes` → `evidence/step-1-git-writes.md`; `… hunks <scratch>/hunks` → `evidence/step-1-git-hunks.md`; `python3 scripts/orphans.py` |
| 6. Слежение за `.git` | Раздел 1.6: список путей по операциям, обычный репозиторий и worktree | `sh scripts/isolated.sh <home> sh scripts/watch-git.sh <scratch>/watch` (FSEvents через `notify` 8, как у ядра) → `evidence/step-1-git-watch.md` |
| 7. Донор | Раздел 1.7 | Клон `l0ng-ai/openidea` @ `5006e19` в scratchpad, только чтение; `bek-compare/` → `evidence/step-1-git-bek.md` |
| 8. Итог и набросок контракта | Таблица «Функция → движок», раздел 2 | — |

### 1.3. Замеры

Медиана из 5 прогонов (худший — в `evidence/step-1-git-bench.md`), load 12–16. `gix` — время вызова в процессе, открытие репозитория (0,2 мс) отдельно; `git` — запуск процесса целиком с `GIT_OPTIONAL_LOCKS=0`. Статус: 31 изменение, `main` впереди upstream на 49 950 коммитов.

| Операция | `gix` без commit-graph | `git` без commit-graph | `gix` с commit-graph | `git` с commit-graph |
| --- | --: | --: | --: | --: |
| Статус, первый в процессе / повторный | 24,2 / 21,8 мс | 42,4 мс (`-uall`), 94,1 мс (`--ignored=traditional`) | 23,9 / 18,7 мс | 43,2 / 100,0 мс |
| Лог: первый коммит в топологическом порядке | 151,9 мс | — | 0,0 мс | — |
| Лог: первые 1000, `--topo-order` | 154,0 мс | 185,6 мс | 0,7 мс | 7,4 мс |
| Лог целиком, `--topo-order` / `--date-order` | 185,9 / 184,5 мс | 224,5 / 224,9 мс | 33,2 / 34,0 мс | 73,9 / 67,6 мс |
| Лог целиком по времени (порядок `git log`) | 141,4 мс | 241,8 мс | 14,4 мс | 60,1 мс |
| Лог всех веток и меток (355 вершин) | 197,3 мс | 235,3 мс | 47,9 мс | 77,6 мс |
| Лог с фильтром по автору | 192,0 мс | 215,6 мс | 170,2 мс | 213,7 мс |
| Впереди/позади upstream | 133,1 мс | 186,9 мс | 11,4 мс | 18,4 мс |
| Blame файла на 2678 строк, 6297 изменений | 1526 мс | 984 мс | 1491 мс | 888 мс |
| Ветки и метки (356) | 13,0 мс | 16,5 мс | 12,9 мс | 16,8 мс |
| Изменения коммита / текст из HEAD и индекса | 1,6 / 1,8 мс | 7,4 / 7,0 мс | 1,6 / 2,5 мс | 8,0 / 7,6 мс |

Память (`maximum resident set size`, в него входят страницы pack-файла 192 МиБ, отображённого в память): статус `gix` 41 МиБ, `git` 14 МиБ; лог целиком `gix` 26 МиБ с commit-graph и 188–211 МиБ без, `git` 16 МиБ; blame `gix` 686–959 МиБ, `git` 307 МиБ. Кэш объектов `gix` решает для лога без commit-graph: без кэша 722 мс, 8 МиБ — 421 мс, 32 МиБ — 186 мс, 128 МиБ — 182 мс. Запись commit-graph на этом репозитории — 0,2–1,0 с, файл 3 МиБ.

Вывод для критерия 3 приёмки: ни одна операция чтения не должна идти в главном потоке (AR-4) — даже статус занимает 20–40 мс, а после массового `touch` 400–500 мс; лог на 50 000 коммитов строится за 33–186 мс в фоне.

### 1.5. Запись системным `git`

**Окружение каждого запуска** (проверено, `evidence/step-1-git-writes.md`, сценарии 57–64):

| Переменная | Зачем | Что без неё |
| --- | --- | --- |
| `GIT_TERMINAL_PROMPT=0` | `git` не спрашивает имя и пароль https | Под управляющим терминалом `git ls-remote` ждёт ввода (снят через 3 с); без терминала — отказ `Device not configured` |
| `GIT_ASKPASS=/usr/bin/false` | Помощник пароля не показывает окно | — |
| `SSH_ASKPASS=/usr/bin/false`, `SSH_ASKPASS_REQUIRE=force` | `ssh` не спрашивает парольную фразу и подтверждение ключа хоста через терминал | Под управляющим терминалом чтение парольной фразы ждёт ввода (проверено на `ssh-keygen -y`: та же функция OpenSSH); с `force` — отказ за 0,01 с. У донора `SSH_ASKPASS_REQUIRE=never` — это оставляет `ssh` терминал |
| `GCM_INTERACTIVE=never` | Git Credential Manager без окон | не проверено (GCM на машине нет) |
| `GIT_EDITOR=true`, `GIT_SEQUENCE_EDITOR=true`, `GIT_MERGE_AUTOEDIT=no` | `merge --continue`, `rebase --continue`, `pull` не открывают редактор | — |
| `GIT_PAGER=cat`, `-c color.ui=false`, `-c core.quotepath=false` | Вывод без пейджера, цветов и кавычек в путях | — |
| `LC_ALL=C` | Тексты отказов для разбора — английские | Этот `git` и с `LANG=ru_RU.UTF-8` пишет по-английски, хотя `git.mo` для `ru` лежит; другие сборки могут переводить — не проверено |
| `GIT_OPTIONAL_LOCKS=0` (только чтения) | Чтение не берёт `index.lock` | `git status` переписывает индекс и может столкнуться с `git` пользователя: `fatal: Unable to create '…/index.lock': File exists` (сценарий 6, код 128) |
| stdin — `/dev/null` или закрытая труба | Никто не ждёт ввода | — |

`ssh` при закрытом порте и несуществующем хосте (`nonexistent.invalid`) отказывает сразу: `ssh: connect to host 127.0.0.1 port 1: Connection refused`, `Could not resolve hostname …`, затем `fatal: Could not read from remote repository.`, код 128. Приложение, запущенное из Finder, управляющего терминала не имеет; запущенное из терминала (разработка, тесты) — имеет, и тогда без переменных выше `git` и `ssh` зависают на вводе. Хуки и `pinentry`, читающие `/dev/tty` напрямую, переменные не закрывают — не проверено.

**Вызовы:**

| Действие | Вызов | Что проверено |
| --- | --- | --- |
| Коммит выбранных файлов целиком | `git commit -F - --only -- <пути>`, сообщение в stdin | В коммит попал только `b.txt` из рабочего каталога, `a.txt` остался в индексе; строка `#123` и кириллица сохранились (при `-F` чистка — `whitespace`). Новый файл без `git add` → `error: pathspec 'new.txt' did not match any file(s) known to git`, код 1 |
| Стейджинг фрагмента, способ A | патч фрагмента из `git diff-files -p` (или `git diff --no-color --no-ext-diff`, см. ниже) → `git apply --cached --whitespace=nowarn -`; соседние изменения ближе 6 строк — `-U0` и `--unidiff-zero` | 15/15. Особые случаи: новый файл — сначала `git add -N`, либо патч из `git diff --no-index /dev/null <файл>`; часть удаления файла — заголовок `deleted file mode` убрать и `+++ /dev/null` заменить на `+++ b/<путь>`, иначе `error: deleted file gone.txt still has contents`; строки фрагмента выбираются «рядами» (n-я удалённая строка блока против n-й добавленной), иначе строки переставляются |
| Стейджинг фрагмента, способ B | текст индекса с применённым фрагментом → `git hash-object -w --stdin` → `git update-index --add --cacheinfo <режим>,<id>,<путь>`; удаление целиком — `git rm --cached` | 15/15; путей в кавычках, `\ No newline` и заголовков нет — меньше мест для ошибки |
| Снять фрагмент с индекса / откатить в рабочем каталоге | тот же патч, `git apply --cached -R` / `git apply -R` | верно; в IDE откат лучше делать правкой документа (Undo, несохранённый текст) |
| Коммит фрагмента, не трогая индекс пользователя (способ C) | `GIT_INDEX_FILE=<временный> git read-tree HEAD` → фрагмент в него (`apply --cached`) → `GIT_INDEX_FILE=… git commit -F -` (хуки работают) → `git reset -q -- <путь>` | В коммите только фрагмент `c.txt`, `b.txt` пользователя остался в индексе |
| Отказы коммита | — | Пустое сообщение: `Aborting commit due to empty commit message.`; нечего коммитить: `nothing to commit, working tree clean` (stdout), код 1; хук `pre-commit`/`commit-msg`: текст хука в stderr, код 1; `index.lock`: код 128 |
| Ветки | `git switch -c <имя>`; `git branch <имя> <откуда>`; `git switch <имя>`; `git branch -d`/`-D` | Невлитая: `error: the branch 'feature' is not fully merged`; текущая или занятая worktree: `cannot delete branch 'main' used by worktree at '…'`; мешают локальные изменения: `error: Your local changes to the following files would be overwritten by checkout:` + список, код 1; `git switch --merge` переносит их |
| merge | `git merge --no-edit <ветка>` | Конфликт: `CONFLICT (content): Merge conflict in a.txt` в **stdout**, код 1; в `.git` — `MERGE_HEAD`, `MERGE_MSG`, `MERGE_MODE`, `AUTO_MERGE`; статус `u UU`. Продолжить: `git add` + `git merge --continue` (с `GIT_EDITOR=true`); `git commit` до разрешения — `Committing is not possible because you have unmerged files`, код 128. Прервать: `git merge --abort`. Мешают изменения: код 2 |
| rebase | `git rebase <на что>` | Конфликт: `CONFLICT` в stdout, `error: could not apply 5a105b7... ours` в stderr, код 1; `.git/rebase-merge/` (`head-name`, `msgnum`, `end`), `REBASE_HEAD`, голова отделена. Продолжить: `git add` + `git rebase --continue`; прервать: `git rebase --abort`. Незакоммиченные изменения: `error: cannot rebase: You have unstaged changes.` |
| stash | `git stash push [-u] -m <сообщение> [-- <пути>]`; `git stash apply\|pop\|drop stash@{n}`; изменения записи — `git stash show --name-status --include-untracked` или дерево против первого родителя через `gix` | `apply` с конфликтом — код 1, `CONFLICT` в stdout; `pop` с конфликтом оставляет запись: `The stash entry is kept in case you need it again.` |
| push | `git push --porcelain --progress [-u] origin <ветка>` | Новая ветка: `*	HEAD:refs/heads/new-branch	[new branch]`, upstream `origin/new-branch`; отказы построчно: `!	refs/heads/main:refs/heads/main	[rejected] (fetch first)`, `… (non-fast-forward)`, `… [remote rejected] (pre-receive hook declined)` с `remote: <текст хука>`; несуществующий репозиторий — `fatal: '…' does not appear to be a git repository`, код 128 |
| fetch | `git fetch --porcelain --progress --prune origin` | Машинный вывод: `<флаг> <старый id> <новый id> <ссылка>` в stdout |
| pull | `git pull --no-edit` по настройке пользователя; без `pull.rebase` при расхождении — `fatal: Need to specify how to reconcile divergent branches.`, код 128 | `--no-rebase`/`--rebase`/`--ff-only` дают merge, rebase или `fatal: Not possible to fast-forward, aborting.`; конфликт — то же состояние, что у merge/rebase |
| Прогресс | `--progress`: записи в stderr через `\r`, итог через `\n`; формат `<Фаза>: <проц>% (<n>/<всего>)[, …], done.`; у сервера — префикс `remote: ` и 8 пробелов в конце | `clone --progress --no-local`: `remote: Counting objects:  25% (628/2512)` и т. д. |
| Диффы для патча | сантехника `git diff-files -p` или `git -c diff.noprefix=false -c diff.mnemonicPrefix=false diff --no-ext-diff --no-textconv` | При `diff.noprefix=true` у пользователя `git diff` даёт `--- a.txt` без `a/`, и патч не ляжет |

**Дерево процессов.** Служба `processes` ядра шлёт сигнал только самому процессу. `scripts/orphans.py`: после `SIGKILL` одному `git ls-remote ssh://…` его `ssh` (здесь `sleep 30` через `GIT_SSH_COMMAND`) остаётся работать с ppid 1; группа процессов, убитая целиком, не оставляет никого.

### 1.6. События `.git`

FSEvents через `notify` 8 (как у ядра), события склеены по пути (`evidence/step-1-git-watch.md`). Всегда есть временные `*.lock` (создан → переименован в файл или удалён).

| Операция | Что меняется (без `*.lock`) |
| --- | --- |
| Чтение `gix`; `git status` с `GIT_OPTIONAL_LOCKS=0` | ничего |
| `git status` без неё, файлы тронуты | `index` |
| Стейджинг (`git add`) | `index`, `objects/…` |
| Коммит | `index`, `COMMIT_EDITMSG`, `refs/heads/<ветка>`, `logs/HEAD`, `logs/refs/heads/<ветка>`, `objects/…` (`HEAD` не меняется) |
| Создание / удаление ветки | `refs/heads/<имя>`, `logs/refs/heads/<имя>`; при удалении ещё `config` |
| Переключение ветки | `HEAD`, `index`, `logs/HEAD` |
| fetch | `FETCH_HEAD`, `refs/remotes/<удалённый>/…`, `logs/refs/remotes/…`, `objects/…` |
| push | `refs/remotes/<удалённый>/<ветка>`, его журнал |
| merge без конфликта | `ORIG_HEAD`, `refs/heads/<ветка>`, `index`, журналы, `objects/…`; `MERGE_HEAD`, `MERGE_MSG`, `MERGE_MODE`, `AUTO_MERGE` появляются и исчезают |
| merge с конфликтом / `--abort` | остаются `MERGE_HEAD`, `MERGE_MSG`, `MERGE_MODE`, `AUTO_MERGE`, `ORIG_HEAD`, `index` / они же удаляются |
| rebase | каталог `rebase-merge/` (13 файлов), `REBASE_HEAD`, `CHERRY_PICK_HEAD`, `MERGE_MSG`, `AUTO_MERGE`, `ORIG_HEAD`, `HEAD`, `index`, ветка — всего 38 путей за 3 команды |
| stash push / pop | `refs/stash`, `logs/refs/stash`, `index`, `ORIG_HEAD`, временный `index.stash.<pid>` |
| `git gc`, `commit-graph write` | `packed-refs` (ссылки уходят из `refs/`), `objects/pack/…`, `objects/info/commit-graph` |
| Авто-обслуживание после commit/fetch | `objects/maintenance.lock` |

**Рабочая копия `git worktree`:** её файл `.git` не меняется никогда. Свои `HEAD`, `index`, `COMMIT_EDITMSG`, `FETCH_HEAD`, `logs/HEAD`, `AUTO_MERGE` — в `<главный>/.git/worktrees/<имя>/`; ветки, объекты, `packed-refs`, `config` — в общем `<главный>/.git/`. То есть для проекта в рабочей копии слежение идёт **вне каталога проекта**, а коммит в главном репозитории меняет общие ссылки, видимые рабочей копии.

### 1.7. Донор

Клон OpenIDEA @ `5006e1934da26a991b6369120aef39681755a997`, `crates/ide-vcs`: 22 502 строки кода и 10 702 строки тестов (`tests/`, 330 тестов) плюс 103 модульных. Зависимости крейта: `gix` (флаги `sha1`, `sha256`, `status`, `blob-diff`, `revision`, `index`, `dirwalk`, `parallel`), `ide-core`, `specta`, `notify`, `redb`, `blake3`, `encoding_rs`, `which`, `regex-lite`, `tempfile`, `libc`. Что стоит взять на шагах 3–8:

| Кусок | Файл, строки | Тесты | От чего зависит | Что переделывать |
| --- | --- | --- | --- | --- |
| Ограничения `git` для чтения в чужом репозитории: `core.fsmonitor=false`, `core.hooksPath=`, `diff.autoRefreshIndex=false`, `diff.external=`, `core.attributesFile=`, `submodule.recurse=false`, `log.showSignature=false`, программы `gpg.*` — несуществующий путь, `GIT_NO_LAZY_FETCH=1`; пустые `filter.<имя>.clean/smudge/process` по конфигурации | `cli.rs` `restrict`, `filter_overrides_from` (≈70) | 1 модульный, 9 сценариев в `tests/` | `std::process`, `ide-core` (ошибки) | Только список и разбор; запуск — наша служба `processes` |
| Подавление вопросов о паролях | `cli.rs` `suppress_credential_prompts` (13) | — | — | `SSH_ASKPASS_REQUIRE=never` заменить на `force` (раздел 1.5) |
| Повтор при занятом `index.lock` | `cli.rs` `retryable_index_conflict` и вокруг (≈100) | 4 | `ide-core` | Под нашу очередь запусков |
| Разбор прогресса и хвоста ошибок | `cli.rs` `run_streaming_command`, `is_progress_line` (≈180) | 0 прямых | `CancellationToken` (`tokio-util`), свои потоки чтения | Чтение потоков у нас делает ядро; берётся деление по `\r`/`\n` и список префиксов (≈30 строк) |
| Текст ошибки: `CONFLICT` из stdout рядом со stderr; грубая классификация | `cli.rs` `failure`, `classify` (≈50) | 1 | `ide-core` | Классификация в 4 вида слабая — свою по таблице раздела 1.5 |
| Списки файлов из отказов («would be overwritten», неотслеживаемые, ветка в другом worktree) | `write.rs` `overwritten_files`, `refused_untracked`, `branch_of_other_worktree`, `listed_files` (≈45) | в `tests/git_workflows.rs` | — | Почти как есть |
| Разбор `push --porcelain` | `push_report.rs` (58) | через `tests/` (10 упоминаний) | `cli`, `ide-core::error` | Свой тип отчёта; число коммитов — через `gix` |
| Отметки на поле и патч фрагмента: построчный дифф (imara-diff Histogram через `gix::diff::blob`), патч `-U0` для `git apply --cached --unidiff-zero` | `diff.rs` (454) | 7 модульных, 6 в `tests/` | `gix` | Работает на `&str` — нужны байты (не-UTF-8); выбирает фрагменты целиком — нужны «ряды» строк; правило CRLF по виду текста индекса |
| Разбор `git blame --porcelain` | `blame.rs` (90) | 1 | — | Под наш тип строки blame; донор тоже читает blame системным `git` |
| Статус через `gix` с записью освежённого индекса и защитой от гонки | `status.rs` (642), `index_writes.rs` (108) | 7 + 2 | `gix`, свой реестр записей индекса | Образец, если владелец разрешит писать индекс (вопрос 4) |

Не берём: `ide-core` (6881 строка за `ide-vcs`), `specta`, `redb`-кэш лога (`log_index.rs`), changelists, shelf, окна диалогов.

**`bek.rs`** (192 строки, 1 тест, только `std`):

- Что делает: **только порядок строк лога** — перестановку коммитов, где дети выше родителей. Разбивает историю на ветки обходом в глубину от «голов» по приоритету (у донора: `HEAD`, `main`/`master`, локальные, удалённые, метки), затем собирает их снизу вверх блоками по времени: блок ветки рвётся, если между соседними коммитами больше 3 суток или больше 4 часов при блоке длиннее 20. Раскладки линий графа в нём нет: она у донора в TypeScript (`src/features/vcs/graph.ts`, 741 строка, с LinearBek).
- Откуда: заголовок файла — «Bek branch partitioning and bottom-up block merge. Adapted from JetBrains intellij-community BekBranchCreator/BekBranch/Merger, Copyright 2000-2026 JetBrains s.r.o. and contributors, Apache-2.0.» `THIRD_PARTY_LICENSES.md` OpenIDEA, раздел «JetBrains IntelliJ Platform VCS log graph algorithms»: `bek.rs` и `graph.ts` переделаны из intellij-community (`platform/vcs-log/graph`, коммит `1d70d5c`: `impl/facade/sort/bek`, `impl/permanent/GraphLayoutBuilder.kt`, `linearBek/LinearBekGraphBuilder.java`), «Modified from the originals», Apache-2.0. В `NOTICE` OpenIDEA — общая строка о коде JetBrains под Apache-2.0 и о товарных знаках.
- Чем отличается от `git --topo-order` / `--date-order` и сортировок `gix` (`bek-compare/`, `evidence/step-1-git-bek.md`):

| История | Строк, где Bek = `--topo-order` | Bek = `--date-order` | Ширина графа, максимум / среднее (topo · date · Bek) | Время `bek::sort` |
| --- | --: | --: | --- | --: |
| `big`, 50 000 коммитов, 355 голов | 50 000 из 50 000 | 4 183 | 9/5,5 · 9/5,4 · 9/5,5 | 2,4 мс |
| `log`, 3004 коммита, три коммита с неверными датами | 2 857 из 3 004 | 391 | 9/4,9 · 10/5,0 · 10/4,9 | 0,3 мс |
| `long`, 755 коммитов, ветки живут 200 дней, коммиты раз в сутки | 718 из 755 | 38 | 8/4,6 · 8/4,6 · 8/4,6 | <0,1 мс |

  `gix` `Sorting::TopoOrder` и `DateOrder` совпадают с `git` строка в строку (таблица «Функция → движок»), так что «порядок как у `git log --topo-order`» есть без Bek. Bek требует весь граф в памяти до первой строки (родители и время всех коммитов), то есть полного обхода: 33 мс с commit-graph, 186 мс без; `TopoOrder` с commit-graph отдаёт первые 1000 строк за 0,7 мс.
- Сколько стоит своё: порядок — не нужен (`gix` уже даёт `--topo-order`). Раскладка линий графа — нужна в любом случае и в `bek.rs` её нет: своя на Rust — оценка S–M, 2–5 дней с тестами (по памяти, не проверено).

## 2. Что нужно от контракта 0.3.0

1. **Точка «события `.git`».** Плагин называет каталоги, за которыми следить, — каталог git и общий каталог (у рабочей копии worktree они вне проекта — проверено; при `core.worktree` и отдельном `GIT_DIR` — не проверено); ядро сообщает пути внутри них, относительно названного каталога, с паузой как у наблюдателя проекта (50 мс; rebase даёт 38 путей, `gc` — 40) и «перечитай всё» при потере событий. Ядро отбрасывает `*.lock`, `objects/` (кроме `objects/info/commit-graph*`) и `logs/` (кроме `logs/refs/stash`); значимые пути — таблица 1.6: `index`, `HEAD`, `refs/**`, `packed-refs`, `FETCH_HEAD`, `ORIG_HEAD`, `MERGE_*`, `REBASE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `rebase-merge/`, `rebase-apply/`, `config`, `worktrees/<имя>/…`. Свои записи плагин узнаёт сам (после своей команды он перечитывает состояние в любом случае).
2. **`processes`:** (а) убивать группу процессов, а не процесс (`CommandExt::process_group(0)` из `std` и сигнал группе через `rustix`, он уже в графе) — иначе `ssh`, помощники `git-remote-*` и хуки переживают отмену; (б) не только добавлять, но и убирать переменные окружения (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_CONFIG_*`, если приложение само запущено из хука или с ними); (в) решить, нужен ли запуск без управляющего терминала (новая сессия требует `setsid` до `exec`, то есть `unsafe` или вспомогательную программу); переменные из 1.5 закрывают `git` и `ssh`, но не хуки, которые читают `/dev/tty`.
3. **Долгая блокирующая работа в фоне.** Вызовы `gix` блокируют поток на 20 мс–1,5 с и запускают до 8 своих потоков. Задача `background` держит поток исполнителя; нужен способ выполнить блокирующую работу на отдельном потоке с флагом отмены (или разрешение встроенному плагину держать свои потоки) и вернуть результат в задачу.
4. **Доверие (SEC-2).** `gix status` сам запускает программу фильтра (`filter.<имя>.clean` из `.git/config` при `.gitattributes`) — 2 запуска за статус, мимо `processes` и `processes.untrusted`; лог, blame и ветки `gix` — ни одного. `git status` запускает фильтр (3 раза) и `core.fsmonitor` (2 раза); с `-c core.fsmonitor=false -c filter.probe.clean=` — ничего (`sh scripts/isolated.sh <home> sh scripts/config-programs.sh <scratch>/config-programs`). Для недоверенного проекта нужно правило: плагин git не читает ничего или читает с ограничениями донора (вопрос 3 владельцу).
5. **Зависимости плагина.** `gix` и его граф — в `ALLOWED_TO_PLUGINS` (`0016`), запись решения.
6. **Статус файла для дерева и вкладок** (точка шага 2): путь, состояние в индексе и в рабочем каталоге (X/Y как в `porcelain=v2`), вид конфликта (7 видов), «откуда переименован», неотслеживаемый, игнорируемый (каталог целиком). Отдавать снимком: обычно десятки записей, в худшем случае — все файлы.
7. **Отметки на поле:** основа — текст из индекса через `gix`, документ приводится к виду git через фильтры `gix` (CRLF; для недоверенного — без программ фильтров).

## 3. Правки форка

Не нужны: проба не касалась GPUI, gpui-kit и редактора.

## 4. Новые зависимости

| Пакет | Версия | Лицензия | Сколько приводит | `cargo deny` |
| --- | --- | --- | --- | --- |
| `gix` (флаги `sha1`, `status`, `blame`, `revision`, `mailmap`, `parallel`) | 0.91.0 | MIT OR Apache-2.0 | 109 пакетов для macOS, 123 для четырёх платформ; 53 `gix-*`; 62 имени новые для `Cargo.lock` корня | ok, исключений не нужно |
| `notify` (только проба, запись событий `.git`) | 8.2.2 | CC0-1.0 | уже в графе ядра | ok |

Лицензии графа пробы: Apache-2.0 и MIT (почти все — двойные), Unlicense (`jiff*`, `memchr`, `walkdir`, `same-file`, `winapi-util` — вместе с MIT), Zlib (`zlib-rs`, `foldhash`, `tinyvec`, `objc2-core-*`), ISC (`inotify*`), CC0-1.0 (`notify`), Unicode-3.0, Apache-2.0 WITH LLVM-exception (`rustix`, `linux-raw-sys`); `r-efi` — `MIT OR Apache-2.0 OR LGPL-2.1-or-later`, берётся по MIT/Apache. Команда: в `cargo-deny` 0.22 `--config` — общий ключ и стоит до `check`: `cargo deny --manifest-path Cargo.toml --config <корень>/deny.toml check` (форма из задания с `--config` после `check` отвергается: `unexpected argument '--config'`).

## 5. Риски и что не проверено

1. **Индекс не освежается сам.** Чтение без записи (наш выбор ради `git` пользователя) после массового изменения файлов стоит 380–520 мс на каждый статус, пока `git` пользователя не обновит индекс. Запись из фона — риск `index.lock` у пользователя (донор пишет, с проверкой гонки). Вопрос 4 владельцу.
2. **Без commit-graph лог в 5–6 раз медленнее**, а первый коммит топологического порядка ждёт 152 мс без отмены. Свежий клон commit-graph может не иметь. Вопрос 4 владельцу.
3. **Blame тяжёл в обоих движках** (0,9–1,5 с, 300–960 МиБ на файле с 6297 изменениями) — только в фоне, только по запросу, отдельным процессом.
4. **Числа сняты на машине под нагрузкой** других станций (load 12–30 при замерах); отношения `gix`/`git` устойчивы между пробным и финальным прогоном, абсолютные числа на свободной машине будут меньше.
5. **Не проверено:** настоящий ssh-сервер и запрос парольной фразы `ssh` (проверена та же функция чтения на `ssh-keygen -y`); Git Credential Manager; `pinentry` и хуки, читающие `/dev/tty`; перевод сообщений другими сборками `git`; Git LFS и фильтры процессов (`filter.<имя>.process`); подмодули глубже одного уровня, разреженный checkout, `core.fsmonitor` у `gix` (флаг выключен); Linux и Windows; поведение `gix` на SHA-256-репозиториях.
6. **Чужие программы из конфигурации репозитория** запускаются и при чтении (раздел 2, п. 4); как `gix` выключает программы фильтров, не проверено — по исходникам видно только, что фильтры берутся из конфигурации репозитория.

## 6. Вопросы владельцу

1. **`bek.rs`:** брать ли его ради порядка строк лога «как в эталоне» (факты — раздел 1.7: на трёх историях он совпал с `--topo-order` в 95–100 % строк, `gix` даёт `--topo-order` сам, раскладки линий в `bek.rs` нет)?
2. **Окно Commit и индекс пользователя:** коммитить ровно отмеченное, не трогая того, что пользователь сам положил в индекс (способ C, временный индекс), или работать через общий индекс (способы A/B: отмеченное кладётся в индекс, `git commit` берёт весь индекс)?
3. **Недоверенный проект:** плагин git в нём не читает ничего (ни статуса, ни лога) или читает с ограничениями донора (`core.fsmonitor=false`, без фильтров и хуков; `gix` с выключенными программами фильтров)?
4. **Запись в `.git` из фона:** можно ли плагину (а) освежать индекс после массовых изменений файлов (`git update-index -q --refresh`, берёт `index.lock`) и (б) один раз записать commit-graph, если его нет (`git commit-graph write --reachable`: 0,2–1,0 с и 3 МиБ на 50 000 коммитов)? Рекомендую: (а) нет, (б) да — по команде или настройке, не молча.

## Проверка

| Что | Команда | Результат |
| --- | --- | --- |
| Форматирование и clippy пробы | `cargo fmt`, `cargo clippy --release --all-targets -- -D warnings` (в `prototype/stage3/git`) | без замечаний |
| Матрица | `… matrix <scratch>/matrix` | 63 случая, 1 расхождение (ожидаемое) |
| Стейджинг фрагмента | `… hunks <scratch>/hunks` | 15/15 обоими способами, снятие и откат — верно |
| `cargo deny` графа пробы | см. раздел 4 | `advisories ok, bans ok, licenses ok, sources ok` |
| Программы из конфигурации | `sh scripts/isolated.sh <home> sh scripts/config-programs.sh <scratch>/config-programs` | `gix status`: фильтр 2, fsmonitor 0; лог, blame, ветки `gix`: 0, 0; `git status`: 3, 2; с `-c core.fsmonitor=false -c filter.probe.clean=`: 0, 0 |
| Дерево процессов | `python3 scripts/orphans.py` | после сигнала одному `git` его «ssh» живёт с ppid 1; группа — никого |
| `sh scripts/ci.sh` из корня | `sh scripts/ci.sh` | `ci.sh: all steps passed` с первого прогона: 19 шагов, в тестах 1566 прошли, 0 упали, 8 пропущены (load 15–55). Код рабочего пространства не менялся |
