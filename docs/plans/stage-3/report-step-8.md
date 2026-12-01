# Этап 3, шаг 8: лог, blame, stash, состояние конфликта

Дата: 2026-12-01. Станция «Лог», ветка `s3-log`: коммиты `2ac9700` (работа), `5bf00ed` (`git merge main`: влита станция npm), `be21257` (отчёт), `f2acce7` (второй `git merge main`: влита станция «Коммит») и коммит поправки отчёта. Требования: GIT-6, GIT-7, AR-1, AR-3, AR-4, SEC-2, REL-1, UI-2, QA-1, QA-3, QA-4. Причины решений — `docs/decisions/0059-log-blame-stash.md`.

## Сначала: контракт

**Не менялся.** WIT, `generated.rs`, `CHANGELOG.md` — как в `0051`; новых кодов ошибок ядра нет (`core::ErrorCode` не тронут). В `GUIDE.md` — одна строка таблицы готовности: ответ на `annotations` теперь есть. Средства «подтвердить необратимое» в контракте нет: удаление stash подтверждается вторым списком выбора (`0059`, раздел 7; вопрос 2).

## Что сделано

1. **Окно Git** — окно инструмента `git.log` внизу, нативное представление плагина (`crates/builtin/git/src/views/log.rs`): виртуальный список (`uniform_list`) с графом слева (раскладка пробы, цвета — роли `graph1`…`graph8`), метками веток и тегов, темой, автором, датой (часовой пояс пользователя, форма — ресурсы); справа — панель коммита (дерево изменённых файлов с цветами `vcs-*`, сообщение целиком, автор, коммиттер, «слияние N родителей», id с кнопкой Copy). Полоса над логом — кнопки фильтров и состояние («50000 commits, reading…»). Кнопка Refresh в заголовке окна. Роли и подписи доступности у списка, строк, дерева, панели, состояния.
2. **Модель лога без GPUI** (`crates/builtin/git/src/log/`): `history.rs` — `gix` `TopoOrder` от HEAD, веток, удалённых веток и меток, порции 100 и по 2000 строк, кэш объектов 32 МиБ, `.mailmap`, отмена флагом между коммитами; `graph.rs` — раскладка линий (перенос из `prototype/stage3/views`, ключи коммитов вместо мест, линии отрезками), предел ширины `MAX_COLUMNS = 16` в одном месте; `details.rs` — подробности и файлы против первого родителя; `mod.rs` — `LogState` (фильтры, «репозиторий изменился», «выбрать коммит»), канал порций `Feed`/`Reading`, `LogSource` (источник плагина и тестов); `source.rs` — поток `git.log` для лога, `git.read` для ссылок и подробностей; `commands.rs` — окно, действия, списки фильтров.
3. **Обновление лога**: после каждого чтения состояния и поиска репозитория плагин даёт новость; вид сравнивает вершины фильтра — перечитывает в сторону и подменяет строки, когда новые содержат выбранный коммит и верхнюю строку (выбор и место те же), или берёт только метки; новое чтение бросает старое.
4. **Фильтры**: ветка (все, локальные, удалённые) и автор — списки выбора ядра по центру, чтение в фоне; автор — плоский список без графа.
5. **Дифф файла коммита**: Enter или двойной щелчок по файлу — вкладка `git.diff` с ключом `DiffKey::in_commit`; слияние — против первого родителя. **Вкладка диффа не менялась**: сторона «коммит против родителя» была у шага 5.
6. **Blame** (`blame.rs`): ответ на `vcs-handler.annotations` — `git blame --porcelain HEAD -- <путь>` через очередь чтений (в недоверенном проекте — без программ репозитория), предел 29 с и отмена, разбор на потоке `git.read`; файл не в HEAD и двоичный — понятные ошибки до запуска. `annotation-command` = `git.show-commit`: окно Git с фокусом и выбранным коммитом (догружает, при нужде снимает фильтры).
7. **Stash** (`stash.rs`): Stash Changes… (сообщение — `ask-text`; неотслеживаемые не прячутся), Unstash Changes… — список ядра с действиями записи Apply, Apply and Drop, Drop… (второй список подтверждения); операции очереди шага 7 (`Operation::Stash`); конфликт — уведомление с файлами и кнопкой «Stashes…».
8. **Конфликт** (`conflicts.rs`): Continue Merge or Rebase и Abort Merge or Rebase — действия и закреплённые пункты списка веток с группой Conflicts (файлы открываются в редакторе); Continue отказывает, пока в файле или открытом документе есть маркеры, иначе `git add -A` и `git <операция> --continue`; Abort — `--abort` (`bisect reset`). Подсказки элемента ветки и уведомления конфликта шага 7 называют эти команды вместо терминала; у уведомлений конфликта — кнопка Abort.
9. **Действия** реестра: Git, Refresh Git Log, Stash Changes…, Unstash Changes…, Continue Merge or Rebase, Abort Merge or Rebase — в Find Action, без привязок (раздел «Привязки»). Недоверенный проект: лог и blame работают, stash, continue, abort — отказ с кнопкой Trust Project.
10. **Строки** — `crates/builtin/git/locales/en.toml` (разделы `[log]`, `[log.filter]`, `[log.change]`, `[stash]`, `[tool_windows]` и строки в существующих).
11. **Пример замеров и снимков** `crates/app/examples/git_log` (за признаком `builtin-git`).
12. **Попутно**: причина нестабильного теста шага 7 найдена и исправлена (раздел «Нестабильный тест шага 7»).

## Требование или пункт задания → чем проверено

Команды: плагин — `cargo nextest run -p webcyclone-builtin-git`; на настоящих репозиториях — `-p webcyclone-app --test builtin -E 'test(/git::(log|log_view|blame|stash)::/)'`; приложение — `-p webcyclone-app --test application -E 'test(/git_log::|branches::|scenario::|keymap::/)'`.

| Пункт | Тесты | Результат |
| --- | --- | --- |
| 1. Граф: линейная история, ветвление, слияние, два корня, осьминог, свободная колонка занимается снова, прямая линия вниз — первый родитель, по частям = сразу | `log::graph::tests::git6_a_linear_history_is_one_column`, `git6_a_branch_takes_a_column_and_joins_its_base`, `git6_a_merge_opens_a_lane_and_the_fork_closes_it`, `git6_two_roots_end_their_lanes`, `git6_an_octopus_merge_opens_a_lane_for_each_branch`, `git6_a_free_column_is_taken_again_and_nothing_shifts`, `git6_a_line_straight_down_is_the_first_parent`, `git6_the_layout_by_parts_is_the_layout_at_once` | 8 из 8 |
| 1. Порядок `--topo-order`, авторы и темы как `git log`, метки, граф настоящей истории (осьминог — три линии, два корня) | `git::log::git6_the_log_is_the_topo_order_of_git_with_its_graph` | проходит |
| 1. Окно в приложении: Git показывает с фокусом, строки, клавиши ядра, Enter → файлы → дифф | `application git_log::git6_the_window_git_shows_the_log_and_the_files_of_a_commit` | проходит |
| 1. Нет репозитория — сказано, ничего не читается | `git_log::git6_a_project_without_a_repository_says_so` | проходит |
| 2. Порции, первая маленькая; ключи забываются | `log::history::tests::git6_the_rows_go_by_parts_with_their_graph` | проходит |
| 2. AR-4: окно есть сразу, кадры рисуются, пока ничего не прочитано; первые строки видны до конца чтения | `git::log_view::ar4_git6_the_first_rows_show_while_the_rest_is_read` | проходит |
| 2. AR-4: вызовы плагина (основа, подробности, список веток) отвечают, пока читаются 20 000 коммитов | `git::log::ar4_the_other_calls_answer_while_the_log_is_read` | проходит |
| 2. Изменение репозитория: новость, вершины, метки | `git::log::git6_the_log_hears_that_the_references_changed`; `log::tests::git6_the_news_of_the_commands_reach_the_view`, `git6_where_the_log_starts` | проходят |
| 2. Без потери места и выбора, только метки — без чтения, устаревшее чтение остановлено | `git::log_view::git6_a_new_reading_keeps_the_place_and_the_selection`; в приложении `git_log::git6_refresh_and_the_filter_of_a_branch` | проходят |
| 2. Замер на 50 000 коммитов | `examples/git_log measure`, игнорируемый `git::log::qa1_the_log_and_blame_on_the_repository_of_50_thousand_commits` | раздел «Замеры» |
| 3. Фильтры: ветка и удалённая ветка = `git log <ветка>`, автор = `git log --author`, без графа; список авторов | `git::log::git6_the_filters_by_branch_and_by_author`; `log::history::tests::git6_the_commits_of_an_author_have_no_graph` | проходят |
| 3. Фильтры из команд, кнопки показывают списки ядра; в приложении — список веток и выбор | `git::log_view::git6_the_filters_come_from_the_commands`; `git_log::git6_refresh_and_the_filter_of_a_branch` | проходят |
| 4. Подробности = `git show --name-status -M`, кириллица, переименование, удаление; слияние — против первого родителя | `git::log::git6_the_details_of_a_commit_are_the_ones_of_git` | проходит |
| 4. Дерево файлов | `views::log::tests::git6_the_files_of_a_commit_are_a_tree` | проходит |
| 4. Клавиши: стрелки, Page Down, End, Home, Enter, Right, Left; Enter по файлу — дифф | `git::log_view::git6_the_keys_move_in_the_log_and_in_the_files` | проходит |
| 4. Копирование id | `git::log_view::git6_the_id_of_the_commit_is_copied` | проходит |
| 4. Дифф файла в коммите (сторона шага 5) | прежние `git::diff::*` (`DiffKey::in_commit`); в приложении — тот же тест окна (вкладка `Modified`) | проходят |
| 5. Blame = `git blame`: кириллица, CRLF, переименованный файл, время, путь абсолютный и относительный | `git::blame::git6_the_annotations_are_the_blame_of_git`; `blame::tests::git6_the_porcelain_of_git_blame_is_runs_of_lines` | проходят |
| 5. Новый, неотслеживаемый, двоичный, нет репозитория | `git::blame::git6_new_untracked_and_binary_files_are_told_so` | проходит |
| 5. Недоверенный проект: blame без программ репозитория (у `git blame` теста программа запускается) | `git::blame::sec2_an_untrusted_project_is_annotated_without_its_programs` | проходит |
| 5. `annotation-command` | `git::blame::git6_the_command_of_an_annotation_shows_its_commit_in_the_log`; `git::log_view::git6_an_annotation_selects_its_commit_once_it_is_read` | проходят |
| 5. Колонка со стороной ядра шага 4 и настоящим плагином; щелчок → коммит в логе | `application git_log::git6_the_column_of_annotations_is_the_blame_of_git` | проходит |
| 6. Stash: сообщение спрашивается, неотслеживаемые остаются, список, Apply, Drop с подтверждением, Pop, запись ушла | `git::stash::git7_stash_apply_pop_and_drop` | проходит |
| 6. Конфликт применения с файлами, `pop` оставляет запись | `git::stash::git7_a_conflict_of_an_apply_is_told_with_its_files` | проходит |
| 7. Merge: пункты списка веток, отказ при маркерах (в файле и при несохранённом решении), Continue, Abort | `git::stash::git7_continue_and_abort_a_merge`; `conflicts::tests::git7_conflict_markers_start_their_lines` | проходят |
| 7. Rebase: Abort, Continue | `git::stash::git7_continue_and_abort_a_rebase` | проходит |
| 6–7. SEC-2: Stash, Unstash, Continue, Abort в недоверенном — отказ, репозиторий не тронут | `git::stash::sec2_an_untrusted_project_does_not_stash_continue_or_abort` | проходит |
| 7. Подсказки и уведомления шага 7 называют команды | обновлённые `git::branching::git4_git7_merge_and_rebase_and_their_conflicts`, `git::network::git5_update_project_with_branches_that_diverged` | проходят |
| 8. Действия в Find Action и в каждом месте сценарного теста, разное видимое | `application scenario::*` (до слияний 45 групп способов — было 41; после слияния с npm — шесть мест, 369 пар, 53 группы; после слияния с окном Commit — 405 пар, 58 групп и пятый набор сочетаний пользователя `ctrl-shift-cmd-f1…f35`: действий стало больше 140; 7 пар `ALIKE` в недоверенном месте `Diff`); `keymap::*` (6 действий в «без сочетания») | проходят |
| 9. AR-1: сборки и Clippy без плагина git | шаги AR-1 `scripts/ci.sh` | см. «Как проверено целиком» |
| 10. QA-4 | все тексты — ресурсы; вид получает их через `ViewHost`; тесты вида читают `locales/en.toml` | — |
| 10. Снимки обеих тем | `docs/plans/stage-3/evidence/step-8-{log,blame,stash}-{light,dark}.png` | раздел «Снимки» |
| Тесты падают, когда код сломан | `scratchpad/mutate.py` — раздел «Мутации» | см. там |

## Замеры

Пример `cargo run --release -p webcyclone-app --example git_log -- measure <config> <repository> -NSAppSleepDisabled YES`: окно без фокуса (фокус не забран), кадр рисуется явно и меряется (`Window::draw`), как в пробах. Репозиторий — `python3 scripts/make-big-repository.py <scratch>/big --commits 50000 --files 20000` (50 000 коммитов, 344 ветки, 11 меток, 98 с импорта). MacBook владельца, High Power, **машину делили другие станции: load average 19–50** — абсолютные числа не приёмочные (приёмочные — шаг 11).

| Что | Без commit-graph (3 прогона) | С commit-graph (2 прогона) |
| --- | --- | --- |
| От Git до кадра с первыми строками | 224–768 мс (зависит от загрузки: подготовка топологического обхода `gix` без commit-graph читает всю историю до первой строки) | 87–106 мс |
| От Git до кадра со всеми 50 000 | 283–828 мс | 255–345 мс |
| Кадры, пока лог читается, p50/p95/max | 0,46–0,52 / 1,04–1,12 / 3,4–3,7 мс | 0,39–0,54 / 0,98–1,14 / 3,1–3,2 мс |
| Прокрутка 300 кадров по две строки, p50/p95/p99/max | 0,87–2,11 / 1,58–4,72 / 1,88–5,39 / 4,0–6,5 мс | 0,70–0,95 / 1,31–1,67 / 1,44–2,27 / 1,9–5,0 мс |
| Выбор на строку вниз ×100, p95 | 0,96–3,08 мс | 0,96–1,11 мс |
| Прыжок к последнему коммиту, кадр | 1,2–4,3 мс | 1,2–1,6 мс |
| Blame `src/core/long-history.ts` (2679 строк, 6297 изменений): от Annotate до кадра с колонкой | 1054–1891 мс | 939–1023 мс |
| Кадры, пока идёт blame, p95/max | 0,83–0,95 / 12,6 мс (первый кадр открытого файла — отдельно, 38–48 мс: открытие редактора, не blame) | 0,85–1,06 / 13,7 мс |
| Память процесса (RSS), МиБ: до / с логом / после прокрутки / с колонкой | 140 / 309–310 / 310–311 / 326–327 | 141–142 / 309–312 / 310–312 / 328 |

RSS растёт на ~170 МиБ при чтении лога в основном за счёт страниц pack-файла (192 МиБ), отображённых в память при чтении всех коммитов (проба шага 1 видела то же: 188–211 МиБ RSS у `gix` без commit-graph). Свои структуры лога — по игнорируемому тесту (`WEBCYCLONE_BIG_REPOSITORY=<scratch>/big cargo nextest run -p webcyclone-app --test builtin --run-ignored only -E 'test(/qa1_the_log/)' --no-capture`, отладочная сборка, load ≈16): граф 50 000 строк — **1,68 МиБ** (9 колонок), строки — около **4,6 МиБ**; все ветки — первая порция через 282 мс, всё за 1,41 с; ветка `main` — 67 мс / 1,34 с; автор «Елена Смирнова» (1940 коммитов, плоский список) — 1,31 с; blame `long-history.ts` — 925–1001 мс (2672 отрезка). Числа сверены с `git rev-list --count` (50 000) и `git log --format=%aN | grep -c` (1940).

Выводы: кадр прокрутки — в пределах 1,3–4,7 мс при бюджете 8,3 мс (120 Гц); чтение лога и blame кадр не держат (p95 ≈ 1 мс, ни одного кадра > 4 мс, кроме первого кадра открытого файла); без commit-graph первые строки зависят от загрузки машины до 0,8 с — запись commit-graph по команде (вопрос 4 `0050`) это снимает.

## Нестабильный тест шага 7

`application branches::git4_a_checkout_keeps_the_edits_of_an_open_document_that_are_not_saved`, «the branch is checked out did not happen» за 28 с при load 48.

**Причина.** Команда `git.checkout` (и все команды шага 7, `repository_now()`) ждала, пока плагин станет «свободен» (`is_idle`: ни поиска репозитория, ни статуса), опросом с `background.sleep(20)` до ста раз. В тестах приложения таймер ядра — таймер исполнителя GPUI, а он срабатывает **только когда тест сдвигает часы**. Тест ждал элемент ветки «main» (его плагин показывает после чтения состояния, до статусов), открывал файлы и печатал; на свободной машине статусы к этому времени кончались, плагин был свободен, и команда шла сразу. Под нагрузкой статусы (поток `git.status`) не успевали — команда засыпала на 20 мс «теста» навсегда. Разница в сто раз — не медленная машина, а таймер, который не идёт. В приложении таймер настоящий, но ожидание статусов было лишним и там (до 2 с задержки команды после каждой смены файлов).

**Воспроизведение.** (1) Под нагрузкой: `cargo nextest run -p webcyclone-app --test application -E 'test(=branches::git4_a_checkout…)' --stress-count 40 --test-threads 12` при load ≈50 — **1 отказ из 40** с тем же сообщением. (2) Без нагрузки, детерминированно: новый тест `branches::git4_a_command_while_the_plugin_reads_the_statuses_is_not_held` — фильтр `clean` репозитория спит 2 с, проект становится доверенным, тест ждёт, пока плагин занят статусом, и даёт checkout — до исправления падает каждый раз через 20 с с тем же «the branch is checked out did not happen».

**Исправление** (`crates/builtin/git/src/actions.rs`, `repository_now`): ждать не «свободен», а новость «репозиторий искали» (`known_repository`, по событию, без таймера); таймер в 2 с остался только пределом. После исправления: регрессионный тест — 1,1 с; оба теста `--stress-count 40 --test-threads 12` — **40 из 40** (load 30–45). Запись в backlog: другие ожидания плагинов опросом с таймером стоит проверить тем же образом.

## Мутации

`scratchpad/mutate.py`: правка во временной копии файла, прогон названного теста, возврат файла из копии с новым временем изменения (`os.utime`), после всех — сверка хеша `git diff` с сохранённым до прогона (совпал). Признак «поймано» — `panicked at` названного теста, а не слова nextest.

34 поломки, по одной на новый тест; первым прогоном поймано 31. Три доработаны:

- «вторая линия слияния занимает колонку самого коммита» (`free_lane` без `taken`) не задевала ни одной раскладки — добавлен тест `git6_a_line_straight_down_is_the_first_parent` (слияние, чей первый родитель уже ожидается в другой колонке), он ловит;
- `git blame -C -C -C` вместо `git blame` оказалась равнозначной (тот же результат на истории теста) — заменена сдвигом номера строки на единицу, ловится;
- одна поломка вида не собиралась (охранник `if false` с перемещением) — заменена «строки добавляются только после конца чтения», ловится.

Сообщение теста двоичного файла было «called `unwrap_err()` on an `Ok` value» — заменено `expect_err` со словами («image.bin has nothing to annotate»). Выборка:

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Порядок `BreadthFirst` вместо `TopoOrder` | `git::log::git6_the_log_is_the_topo_order_of_git_with_its_graph` | `the order of git log --topo-order` (левый и правый списки) |
| Удалённая ветка помечена как локальная | то же | `… "local origin/main" …` против `"remote origin/main"` |
| Вершина фильтра ветки — любая, кроме неё | `git::log::git6_the_filters_by_branch_and_by_author` | списки id |
| Файлы слияния против последнего родителя | `git::log::git6_the_details_of_a_commit_are_the_ones_of_git` | `left: ["a.txt", "gone.txt", "kept.txt", "new.txt"] right: ["side.txt"]` |
| Нет новости после чтения состояния | `git::log::git6_the_log_hears_that_the_references_changed` | `no news of the repository` |
| Лог на потоке `git.read` | `git::log::ar4_the_other_calls_answer_while_the_log_is_read` | `the other calls answered in 901ms, after the log of 894ms: they waited for it` |
| Недоверенный blame с программами | `git::blame::sec2_an_untrusted_project_is_annotated_without_its_programs` | `no program of the repository ran: Ok("textconv\n")` |
| Двоичный файл аннотируется | `git::blame::git6_new_untracked_and_binary_files_are_told_so` | `image.bin has nothing to annotate: [Annotation …]` |
| Окно показывается без фокуса | `git::blame::git6_the_command_of_an_annotation_shows_its_commit_in_the_log` | `left: ["show git.log"] right: ["show git.log with focus"]` |
| Drop без второго вопроса | `git::stash::git7_stash_apply_pop_and_drop` | `left: [] right: ["show-list git.stash-confirm-drop …"]` |
| Continue без проверки маркеров | `git::stash::git7_continue_and_abort_a_merge` | `left: "git.continued: …"` против `git.unresolved` |
| `--skip` вместо `--continue` у rebase | `git::stash::git7_continue_and_abort_a_rebase` | `left: "main\nfirst" right: "topic\nmain\nfirst"` |
| Строки подменяются сразу | `git::log_view::git6_a_new_reading_keeps_the_place_and_the_selection` | `the old rows until the new ones have the place: left: 100 right: 3000` |
| Метки перечитывают лог | то же | `left: 2 right: 1` (чтений) |
| Коммит аннотации не выбирается при приходе | `git::log_view::git6_an_annotation_selects_its_commit_once_it_is_read` | id |
| Канал «нет репозитория» не закрывается | `application git_log::git6_a_project_without_a_repository_says_so` | `git works for 20 s; the window Git reads Some(["the log"])` |
| Нет `annotation-command` | `application git_log::git6_the_column_of_annotations_is_the_blame_of_git` | `the commit in the log did not happen` |
| Прежний `repository_now` (опрос с таймером) | `application branches::git4_a_command_while_the_plugin_reads_the_statuses_is_not_held` | `the branch is checked out did not happen` |
| Unstash без репозитория говорит то же, что Stash | `application scenario::ui4_different_actions_are_seen_to_do_different_things` | `git.unstash and git.stash look the same in Window` |

## Снимки

Пример `git_log pictures <light|dark> <config> <project> <pictures>` на `webcyclone_app::start` без активации: приложение впереди осталось прежним (фокус не забран), окно неактивно и кадров от системы не получает — снимки — кадры рендерера GPUI (`render_to_image`), 1440 точек по ширине. Репозиторий примера: ветки `feature/login`, `fix/cart`, `feature/search`, два слияния, метка `v1.0`, `origin/main`, кириллица, два stash.

- `step-8-log-*` — окно Git, растянутое `ui.stretch-tool-window`: граф трёх линий, метки (текущая `main` жирным), выбран коммит из четырёх файлов в трёх каталогах (добавленные, изменённый, удалённый — цвета ролей), подробности снизу.
- `step-8-blame-*` — колонка аннотаций `docs/plan.md` от настоящего плагина (`git blame`, три автора, даты в поясе пользователя) и окно Git под редактором.
- `step-8-stash-*` — список stash по центру: `stash@{0}`, `stash@{1}` с кириллицей.

Видно на снимках и записано: по правилу раскладки пробы линия первого родителя слияния переходит в колонку, где этот родитель уже ожидается (линия `main` продолжается цветом ветки `fix/cart`); эталон держит главную линию прямой — backlog вместе со сворачиванием длинных рёбер.

## Привязки клавиш

В данных эталона (`crates/core/keymaps/default-*.toml`, `docs/plans/stage-2/keymap-pending.toml`) действий git нет — ни окна Git (в эталоне Cmd+9), ни stash, ни продолжения. По заданию — без привязок: `git.toggle-log`, `git.refresh-log`, `git.stash`, `git.unstash`, `git.continue`, `git.abort` в списке `WITHOUT_SHORTCUT` теста раскладки с причиной; строка в backlog для шага 11.

## Новые зависимости

Новых пакетов нет. Плагин `git` получил прямую зависимость `jiff =1.0.2` (MIT OR Unlicense) — та же версия, что у редактора, уже в графе плагина через `gix-date`: `Cargo.lock` изменился одной строкой (список зависимостей плагина); строка `("webcyclone-builtin-git", "jiff")` в `ALLOWED_TO_PLUGINS`. `cargo deny --locked check`: `advisories ok, bans ok, licenses ok, sources ok`. Кода донора нет: раскладка — из пробы этого проекта, разбор `git blame --porcelain` — свой.

## Как проверено целиком

| Что | Команда | Результат |
| --- | --- | --- |
| Тесты плагина | `cargo nextest run -p webcyclone-builtin-git` | 73 из 73 (новых 15) |
| Тесты на настоящих репозиториях | `cargo nextest run -p webcyclone-app --test builtin -E 'test(/git::/)'` | все проходят; новых 20 (+1 игнорируемый замер) |
| Clippy и формат | `cargo clippy -p webcyclone-builtin-git -p webcyclone-app --all-targets --locked -- -D warnings`, `cargo fmt --all --check` | без замечаний |
| `cargo deny` | `cargo deny --locked check` | `advisories ok, bans ok, licenses ok, sources ok` |
| CI до коммита работы | `CARGO_INCREMENTAL=0 sh scripts/ci.sh` | `ci.sh: all steps passed`, 1905 тестов прошли, 10 пропущены. До того четыре прогона упали: (1) старый тест шага 3 «аннотации — шаг 8» (`git::base::git6_the_annotations_are_a_later_step`) — удалён, его место заняли тесты blame; (2) сценарий: `git.abort` из палитры в месте `Diff` — уведомление пришло после сравнения, команда читала состояние на потоке плагина; теперь берёт прочитанный снимок (6 из 6 под нагрузкой); (3) 16 тестов LSP: пакет TypeScript качался в пустой кэш этой рабочей копии несколькими тестами сразу (`curl: (56) Failure writing output`), повтор — 132 из 132, не мой код; (4) текстовая проверка AR-3: `Refs::default()` содержит `fs::` — тип переименован в `References` |
| `git merge main` (влита станция npm `0060`): конфликты в `keymap.rs` (список без сочетаний 39 + 4 + 6 = 49) и `scenario.rs` (`ALIKE` 10 + 7 = 17, `ways!` 48 + 5 = 53) — оставлено обоё | `CARGO_INCREMENTAL=0 sh scripts/ci.sh` | `ci.sh: all steps passed`, 1953 теста прошли, 10 пропущены |
| Второй `git merge main` (влита станция «Коммит» `0058`): конфликты в девяти файлах — `lib.rs`, `operations.rs`, `actions.rs`, `views/mod.rs`, `locales/en.toml` плагина (оставлены оба блока: окно Commit и окно Git), `Cargo.toml` приложения (оба примера), `application/diff.rs` (ожидание обоих окон), `scenario.rs` (`ALIKE` 18, группы 58), `0050` (вопросы станции «Коммит» 34–39, мои — 40–44); `keymap.rs` — 55 действий без сочетания; пятый набор сочетаний пользователя в `scenario.rs` | `CARGO_INCREMENTAL=0 sh scripts/ci.sh` | `ci.sh: all steps passed`, 1986 тестов прошли, 10 пропущены |
| Процессы после работы | `ps` по `s3-log/target`, `examples/git_log`, `cargo-nextest` | ни одного |

Нестабильных тестов из записи backlog от 2026-11-30 в моих прогонах не было (load 17–55). После слияния кнопка Refresh в заголовке окна Git видна: сторону ядра кнопок окна сделал шаг 10 (`0060`).

## Что нужно следующим шагам

- **Окно Commit (шаг 6, уже в `main`):** после коммита вид лога обновляется сам — новость `repository_changed` идёт после каждого чтения состояния. Кнопки «показать в логе» нет; команда `git.show-commit` (`path`, `revision`) выбирает коммит в логе — её можно звать из окна Commit.
- **Шаг 11:** привязки шести действий; замеры `examples/git_log measure` на свободной машине, с commit-graph и без; решение по записи commit-graph (вопрос 4 `0050`) — без него первые строки на 50 000 коммитов приходят через 0,2–0,8 с.
- **Шаг 12 и другие станции:** в тестах приложения плагины с представлениями получают поддельные процессы (`played_shells`); тест, которому нужен настоящий `git` плагина, регистрирует `git` сам (`application git_log.rs`, `views_with_real_git`).
- `Operation::Stash` и `Operation::Conflict` — в очереди операций шага 7; `Git::log_state()` и `log::source(&git)` — для тестов.

## Что проверить руками в установленном приложении (владельцу)

1. Открыть проект с репозиторием, щёлкнуть кнопку Git внизу (значок ветки) или Find Action → «Git»: лог с графом и метками, первая строка выбрана, справа — файлы и сообщение.
2. Мышью: прокрутка колёсиком и полосой, щелчок по коммиту, двойной щелчок по файлу — вкладка диффа; кнопка Copy — id в буфере.
3. Клавиатурой в окне: стрелки, Page Up/Down, Home/End, Enter (к файлам), Enter на файле (дифф), Left/Right, Tab до кнопок фильтров.
4. «Branch: All» → список веток, выбрать ветку; «User: All» → автор: список без графа; «All Branches»/«All Authors» — назад.
5. Сделать коммит в терминале и fetch: лог обновится сам, выбранный коммит останется выбранным; новая ветка на HEAD — появится метка.
6. В редакторе Annotate (Find Action): колонка с датами и авторами; щелчок по аннотации — окно Git с этим коммитом. Новый файл и двоичный — сообщение.
7. Stash Changes… с сообщением; Unstash Changes… → запись → Apply / Apply and Drop / Drop… (второй список с «cannot be undone»).
8. Merge с конфликтом из списка веток: элемент ветки «Merging…», в списке веток сверху Continue и Abort и файлы с конфликтом; Continue с маркерами — отказ с файлами; убрать маркеры, сохранить, Continue — слияние закончено. Abort — назад.
9. Недоверенный проект: лог и blame работают, Stash/Unstash/Continue/Abort — отказ с кнопкой Trust Project.
10. Тёмная тема: цвета линий графа и меток.
11. Большой репозиторий (свой, не рабочий): лог появляется сразу, ввод в редакторе не замедляется, пока лог читается.

## Не сделано и не проверено

- Сворачивание длинных рёбер и «прямая» главная линия — нет (вопрос 11 `0050`, backlog); граф шире 16 колонок обрезан.
- Действия над коммитом из лога, поиск по сообщениям, окно разрешения конфликтов, stash с неотслеживаемыми — backlog (задание).
- Настоящее окно с фокусом и ввод мышью и клавиатурой через ОС — **не проверено** (нет «Универсального доступа»); клавиши — тестовая платформа GPUI, мышь в тестах — события GPUI; снимки — кадры рендерера.
- Linux и Windows — не проверено.
- `git am` и `bisect` в состоянии конфликта — сделано по `--continue`/`--abort` и `bisect reset`, тестами не покрыто (тесты — merge и rebase).
- Тесты `cherry-pick` и `revert` с конфликтом — нет (тот же код, что у merge).
- Переход Tab к кнопкам фильтров и Copy — тестом **не проверен**: кнопки gpui-kit принимают фокус и Enter/Space, порядок обхода задаёт GPUI (корень gpui-kit, `focus_next`).

## Вопросы владельцу

Вопросы внесены в `0050` под номерами 40–44 (номера 34–39 заняла станция «Коммит», влитая раньше; в сообщении коммита отчёта `be21257` ещё стоят 34–38).

1. **Граф лога (вопрос 11 `0050`)**: длинные рёбра не сворачиваются, ширина ограничена 16 колонками; главная линия переходит в колонку уже ожидающей её ветки. Сворачивать и держать главную линию прямой, как эталон, — на шаге 11 или позже? Рекомендую backlog этапа 4.
2. **Подтверждение удаления stash**: средства в контракте нет; сделано вторым списком выбора. Добавить в контракт `dialogs.confirm` (текст, две кнопки) — правка WIT для всех станций. Рекомендую оставить список до этапа 4.
3. **Stash и неотслеживаемые файлы**: сейчас не прячутся (как `git stash`). Нужен ли вариант «с неотслеживаемыми» (отдельное действие или пункт)? Рекомендую backlog.
4. **commit-graph** (вопрос 4 `0050`): без него первые строки лога на 50 000 коммитов — 0,2–0,8 с под нагрузкой, с ним — 0,1 с. Писать его по команде или настройке? Рекомендую команду на шаге 11.
5. **Привязки** шести действий: данных эталона нет — брать из раскладки OpenIDEA на шаге 11 (окно Git — Cmd+9 по памяти, не проверено)?
