# Этап 3, шаг 6: окно Commit

Дата: 2026-12-01. Станция «Коммит», ветка `s3-commit`. Требования: GIT-2, AR-1, AR-3, AR-4, SEC-2, REL-1, UI-2, QA-3, QA-4. Причины решений — `docs/decisions/0058-commit.md`.

## Сначала: контракт

**Одна узкая правка WIT**: `documents.save: async func(paths: list<string>) -> result<_, api-error>` (`crates/plugin_api/wit/documents.wit`) и код ошибки ядра `documents.not-saved` (`core::ErrorCode::DocumentsNotSaved`, последним в `ALL`, 92 → 93). Сохраняет открытые документы названных файлов с несохранёнными правками, как Save (с форматированием, если оно включено), и возвращается, когда они записаны; общий «сохранить всё» не делался (вопрос 17 `0050` открыт). `generated.rs` — `sh scripts/update-plugin-api.sh`; `CHANGELOG.md` (0.3.0: «Ломает» — реализации службы добавляют функцию; «Добавлено»); `GUIDE.md` (таблица документов, пункт 13 обязанностей слоя документа). Реализации: служба ядра (`DocumentService::save` → `Editors::save` → `EditorRequest::Save` → `EditorTabs::save_for`), `NotConnected`, `MemoryDocuments`, подделки тестов (`FakeEditors`, `NoEditors`, `HeldDocuments`).

Вне WIT: `failure::Reason` получил пять причин отказа коммита; `run::Queue` — ход записей на несколько запусков (`write_turn`, `run_in_turn`); `operations::Operation::Commit`; `diff::DiffSource::commit()` с ответом по умолчанию `None`.

## Что сделано

1. **Окно инструмента Commit** (`crates/builtin/git/src/views/commit.rs`, вклад `git.commit-window`, слева): дерево изменений по каталогам в двух секциях — «Changes» и «Unversioned Files» (неотслеживаемые не отмечены), цепочки каталогов одной строкой, цвет имени по роли `vcs-*`, флажок трёх состояний у файла, каталога и секции, счётчик «N of M» у секций и каталогов и «N of M files chosen» внизу; поле сообщения в четыре строки; кнопки Commit и Commit and Push (команды реестра); что сказал коммит — под кнопками; пустые состояния «Reading the changes…», «нет репозитория», «нет изменений». Клавиши — привязки ядра в контексте `tool-window` (стрелки, Enter, Page Up/Down, Home/End) и Space; роли доступности (дерево, строки с уровнем, выделением, раскрытием, `toggled`, описанием вида изменения словами, флажок, отказ, счётчик). Рисуются строки в видимой части; состояние — в плагине (`commit::Commit`), окно следует за ним без опроса.
2. **Модель** (`crates/builtin/git/src/commit/`, без GPUI): изменения из той же прогулки статуса, что статусы для ядра (`status.rs`: вид изменения против HEAD, имя, из которого переименован, свёрнутый каталог неотслеживаемых — `dir/`); дерево и строки (`tree.rs`); выбор файлов и групп с ключом группы по её строкам (`choice.rs`).
3. **Флажки групп во вкладке диффа** ключа `for_commit` (шаг 5): флажок в столбце маркеров вместо ↶; дерево и вкладка согласованы через состояние плагина; выбор переживает новое чтение сторон, пока группа есть; во время операции флажки неактивны.
4. **Коммит через временный индекс** (`commit/write.rs`, одно место): `documents.save` выбранных файлов, проверка автора, маркеров конфликта, части групп в виде git; `update-index --force-write-index` (занятый `index.lock` — отказ до коммита), `read-tree HEAD` во временный индекс, `git add -A` выбранного, HEAD с выбранными группами через `hash-object`/`update-index --index-info`, `git commit -F -` (хуки), `git reset -q` закоммиченных путей в настоящем индексе. Во время merge, rebase, cherry-pick, revert — настоящий индекс, все изменения репозитория и выбранные неотслеживаемые.
5. **Отказы** — `failure::Reason` (новые `NoIdentity`, `NothingChosen`, `Unresolved`, `PartialNotPossible`, `NotSaved`), текст ресурсов и слова `git` или хука целиком под кнопками; у недоверенного проекта — кнопка Trust Project. Сообщение и выбор при отказе остаются; после коммита поле очищается.
6. **Commit and Push**: после коммита — `Operation::Push` шага 7; отказ push не отменяет коммит, уведомление коммита говорит об этом.
7. **Действия реестра** (`commit/commands.rs`): Commit Window, Commit, Commit and Push, Include All Changes in Commit, Exclude All Changes from Commit, Show Diff of Commit Change — в Find Action, без привязок; без репозитория у каждого своё уведомление. Коммит — операция очереди шага 7 («Committing…» в строке состояния).
8. **Контракт**: `documents.save` (раздел выше).
9. Тесты, снимки, пример `crates/app/examples/commit_view`, запись `0058`, строки backlog.

## Пункт задания → чем проверено

Команды — из корня ветки. Плагин — `cargo nextest run -p webcyclone-builtin-git <имя>`; настоящие репозитории и вид без приложения — `-p webcyclone-app --test builtin git::commit::<имя>`, `git::commit_view::<имя>`; приложение — `--test application commit::<имя>`; ядро — `-p webcyclone-core --features testing <имя>`.

| Требование или пункт | Чем проверено | Результат |
| --- | --- | --- |
| Контракт `documents.save` (п. 5): только открытые с правками, каждый раз, по имени проекта, ошибка незаписанного | `core documents::service::tests::git2_save_writes_the_open_documents_with_changes_only`; `plugin_api` `ar2_the_rust_types_match_the_wit_files` (в CI) | проходят |
| П. 5. Сохранение документов выбранных файлов перед коммитом, не выбранных — нет | `application commit::git2_the_documents_of_the_chosen_files_are_saved_before_the_commit` (редактор, правка поверх изменения на диске — в коммите текст редактора; второй документ не сохранён) | проходит |
| П. 1. Дерево по каталогам, две секции, неотслеживаемые не отмечены, три состояния, счётчик | `commit::tree::tests::git2_the_tree_has_the_changes_by_directories_in_two_sections`, `git2_a_directory_has_three_states`; `commit::choice::tests::git2_changes_are_chosen_and_untracked_files_are_not`; снимки | проходят |
| П. 1. Клавиши: стрелки, Left/Right, Space, Enter, Page Down, Home/End; щелчок по флажку; кнопки — команды реестра | `git::commit_view::git2_ui2_the_keys_the_flags_and_the_buttons_of_the_window`; в приложении с раскладкой ядра — `application commit::git2_ui2_the_window_the_keys_and_the_flags_of_a_difference_agree` (Down, Space, Enter, щелчок по флажку группы, ввод сообщения, кнопка Commit) | проходят |
| П. 1. Пустые состояния | `git::commit_view::ui2_the_window_says_why_it_has_no_tree` | проходит |
| П. 1, AR-4. Тысячи файлов не тормозят кадр | `git::commit_view::ar4_ui2_thousands_of_changes_draw_the_rows_in_sight_only` (10 000 файлов: нарисованы только видимые строки, End — последняя); замер ниже | проходит |
| П. 1. Обновление по статусам без опроса, флажки и выделение сохраняются | `commit::tests::ar4_a_change_of_the_state_wakes_who_waits`; `git::commit::git2_exactly_the_chosen_group…` (после коммита статусы перечитаны, снятое осталось снятым) | проходят |
| П. 2. Дифф с флажком у каждой группы, согласован с деревом (часть групп — файл частично), выбор переживает новое чтение | `git::commit_view::git2_the_flags_of_the_groups_and_the_tree_agree`; `commit::choice::tests::git2_a_group_keeps_its_choice_while_it_is_there`, `git2_a_file_is_checked_partly_by_its_groups`; приложение — тест окна выше | проходят |
| П. 3. Ровно выбранный фрагмент; индекс пользователя не теряется и не попадает в коммит; `git status` без обратных изменений | `git::commit::git2_exactly_the_chosen_group_is_committed_and_the_index_of_the_user_stays` (сверка `git show HEAD:a.txt`, `--name-only`, `git status --porcelain`, `git diff --cached`) | проходит |
| П. 3. Новый, удалённый, переименованный, двоичный, CRLF, без перевода строки в конце, кириллица, исполняемый бит, каталог неотслеживаемых — целиком | `git::commit::git2_every_kind_of_file_is_committed_whole` | проходит |
| П. 3. Те же случаи частью групп | `git::commit::git2_chosen_groups_of_crlf_no_line_break_cyrillic_program_and_rename` | проходит |
| П. 3. Группы, которые git видит иначе, чем вкладка (сменился только перевод строки одной строки), по одной не коммитятся — отказ `PartialNotPossible`, ничего не закоммичено | `git::commit::git2_groups_that_git_sees_otherwise_are_not_committed_alone` | проходит |
| П. 3. Пустой репозиторий, отделённая голова | `git::commit::git2_the_first_commit_of_an_empty_repository_and_one_on_a_detached_head` | проходит |
| П. 3, GIT-7. Merge: группы не выбираются, изменения репозитория не снимаются, маркеры конфликта не дают закоммитить, коммит настоящим индексом завершает merge | `git::commit::git7_a_merge_waits_for_its_conflicts_and_a_commit_ends_it`; `commit::write::tests::git7_the_markers_of_a_conflict_are_found` | проходят |
| П. 4. Отказы: пустое сообщение, ничего не выбрано, нет автора (с подсказкой `git config`), хук (слова целиком), занятый `index.lock`, нет `git`, старый `git`; сообщение остаётся, ничего не закоммичено | `git::commit::git2_the_refusals_of_a_commit_are_said_and_keep_the_message`; разбор — `failure::tests::git2_the_refusals_of_a_commit_are_told_apart`, `qa4_every_reason_has_a_text_with_its_data` | проходят |
| П. 4, SEC-2. Недоверенный проект: отказ до `git`, хук не запущен, кнопка доверия в окне | `git::commit::sec2_an_untrusted_project_commits_nothing_and_runs_no_hook`; кнопка — `git::commit_view::git2_the_window_says_why_not_and_follows_the_message` | проходят |
| П. 4. Отказ виден у кнопки, слова хука целиком; поле очищается после коммита | `git::commit_view::git2_the_window_says_why_not_and_follows_the_message` | проходит |
| П. 6. Commit and Push против голого репозитория; отказ push не отменяет коммит и говорит об этом | `git::commit::git2_commit_and_push_to_a_bare_repository_and_a_refused_push_keeps_the_commit` | проходит |
| П. 7. Действия в Find Action и в каждом месте, разные; без привязок | `application scenario::*` (до слияния с `main` — 313 пар «место — действие», 45 групп способов; после — 369 пар, 53 группы: место `Npm` станции npm); `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` (шесть действий в `WITHOUT_SHORTCUT` с причиной) | проходят |
| П. 8, AR-4. Медленный хук (3 с): команда и другие команды отвечают, окно говорит «идёт», сообщение, набранное за это время, остаётся | `git::commit::ar4_a_slow_hook_holds_neither_the_window_nor_the_commands` | проходит |
| П. 9, QA-4. Строки в ресурсах | `commit::commands::tests::qa4_the_texts_of_the_window_commit_are_in_the_resources`, `failure::tests::qa4_…`, `policy strings::*` | проходят |
| П. 9. Снимки обеих тем | `docs/plans/stage-3/evidence/step-6-commit-{light,dark}.png`, `step-6-commit-diff-{light,dark}.png` (пример `commit_view pictures`) | раздел «Снимки» |
| AR-1, AR-3, Clippy, формат, `cargo deny`, лицензии | `sh scripts/ci.sh` | раздел «Проверка рабочего пространства» |
| Тесты падают, когда код сломан | `scratchpad/mutate.py`: правка во временной копии, прогон названного теста, возврат файла из копии с новым временем изменения; `git diff --stat` после — только настоящие правки | 33 из 33 (раздел «Мутации») |

## Замеры

Пример `cargo run --release -p webcyclone-app --example commit_view -- measure 5000 <config> <project> -NSAppSleepDisabled YES`: 5000 изменённых файлов в 100 каталогах, окно не берёт фокус, кадр рисуется намеренно (`Window::draw`). Загрузка машины ~60 (соседние станции). Сырой вывод — `docs/plans/stage-3/evidence/step-6-commit-measurements.txt`.

| Что | Прогон 1 | Прогон 2 |
| --- | --: | --: |
| От старта приложения до дерева со всеми 5000 файлами (поиск репозитория, статус, дерево) | 3468 мс | 2852 мс |
| Первый кадр окна | 6,06 мс | 4,81 мс |
| Down ×200, кадр p50/p95/p99/max, мс | 1,70 / 2,51 / 3,90 / 5,76 | 1,70 / 2,40 / 5,24 / 7,07 |
| Space ×20 (строки делаются заново), кадр p50/p95/p99/max, мс | 1,86 / 3,98 / 10,02 / 10,02 | 1,82 / 1,99 / 2,03 / 2,03 |
| 40 строк ×50, кадр p50/p95/p99/max, мс | 2,55 / 5,52 / 6,00 / 6,00 | 2,48 / 7,03 / 8,18 / 8,18 |

Дерево строит задача плагина, когда приходят статусы; в главном потоке — строки при смене выбора (один проход по 5000 файлам) и кадр с видимыми строками.

## Снимки

Пример `commit_view pictures <light|dark> …` (по образцу `diff_view` и `vcs_gutter`): приложение не активируется — впереди до и после запуска `nodeterm` (проверено `NSWorkspace.frontmostApplication`); окно неактивного приложения кадров от системы не получает, поэтому снимок — кадр рендерера GPUI (`render_to_image`). Проект: изменённый, переименованный (`git mv`), удалённый, добавленный в индекс файлы, неотслеживаемые файл и каталог.

- `step-6-commit-{light,dark}.png` — окно: секции, каталоги со счётчиками, `app.ts` частично (одна группа из трёх снята), `core.ts` «from src/legacy.ts», отмеченный каталог неотслеживаемых `feature/`, счётчик «6 of 7 files chosen», сообщение в две строки с пустой между ними, кнопки.
- `step-6-commit-diff-{light,dark}.png` — вкладка диффа `app.ts` с флажками групп в столбце маркеров: первая и третья отмечены, вторая снята — как в дереве.

## Мутации

33 поломки, по одной на новый тест или проверку; первым прогоном поймано 28. Пять не пойманы, тесты усилены, все пойманы повторным прогоном:

- группа, которой больше нет, не забывалась: прежний тест смотрел только флажок файла; теперь — что снятое забыто и вернувшаяся группа выбрана;
- файл со всеми снятыми группами не снимался сам: флажок был тот же; теперь новая группа у такого файла остаётся снятой;
- разбор «нет автора»: у причины три признака, снятие одного ничего не меняло — мутация переделана на подмену причины;
- группы в виде git не сверялись с группами вкладки: на прежних файлах они совпадали — добавлен тест `git2_groups_that_git_sees_otherwise_are_not_committed_alone` (строка, у которой сменился только перевод строки);
- вкладка диффа не перерисовывалась при смене выбора в дереве: тест читал выбор, а не уведомление вида — теперь проверяет, что вкладке сказано перерисоваться.

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Реальный индекс не сбрасывается | `git::commit::git2_exactly_the_chosen_group…` | `left: ["MM a.txt", "M  b.txt"] right: [" M a.txt", "M  b.txt"]` |
| В коммит идут все группы | то же | `exactly the chosen group` — `ONE…NINE` вместо одной `FIVE` |
| Коммит настоящим индексом | то же | `"The middle only\n\nb.txt"` вместо `a.txt` (в коммит попало положенное пользователем) |
| `read-tree HEAD` в пустом репозитории | `git2_the_first_commit…` | `Not a valid object name HEAD` |
| Без `-A` у `git add` | `git2_every_kind_of_file…` | удаление и старое имя переименования не в коммите |
| Группы git не сверяются | `git2_groups_that_git_sees_otherwise…` | `refused, not Some(Committed …)` |
| Merge через временный индекс | `git7_a_merge…` | `left: ["UU a.txt", "?? u.txt"]` — merge не завершён |
| Маркеры не ищутся | то же | коммит с маркерами прошёл |
| Нет проверки автора / `index.lock` | `git2_the_refusals…` | `refused, not Some(Committed …)` |
| Нет push после коммита | `git2_commit_and_push…` | одно уведомление вместо двух |
| Коммит в обработчике команды | `ar4_a_slow_hook…` | `the commands took 3.30s` |
| Документы не сохраняются | `application commit::git2_the_documents…` | `left: "let a1;\n" right: "// typed\nlet a1;\n"` |
| Space ничего не делает; Left не к родителю; кнопки перепутаны | `git::commit_view::git2_ui2_the_keys…` | `2 of 3 chosen` вместо `1 of 3`; `Some("file:src/a.ts")`; `["git.commit-and-push", …]` |
| Поле не следует за плагином; слова git не показаны | `git2_the_window_says_why_not…` | `left: "Fix it" right: ""`; `the words of the hook` |
| Флажок группы не меняет выбор | `git2_the_flags_of_the_groups…` | `Some([true, true])` вместо `Some([true, false])` |
| Рисуются все строки | `ar4_ui2_thousands…` | `the last one is drawn` |
| `save` просит все документы | `core git2_save…` | `called Option::unwrap() on a None value` |

## Что нужно следующим шагам

- **Шаг 8 (лог, продолжить и прервать):** во время rebase коммит окна делает коммит настоящим индексом, rebase после этого ждёт `--continue` — команды шага 8. Флаг «идёт операция» окно берёт из снимка (`Commit::set_operation`); маркеры конфликта ищет `commit::write::has_markers`. Общие правки в крейте: `lib.rs` (поле `commit`, блок вкладов), `views/mod.rs` (фабрика окна), `status.rs` (изменения для окна), `failure.rs` (пять причин), `operations.rs` (`Operation::Commit`, `Told::new/with` — `pub(crate)`), `actions.rs` (`repository_now`, `say` — `pub(crate)`, вызов `commit_command`), `run.rs` (`write_turn`, `run_in_turn`).
- **Шаг 11:** привязки шести действий (данных эталона нет; `WITHOUT_SHORTCUT`); вопрос 17 (`documents.save-all`) — точка `documents.save` уже есть, «всё» — список открытых документов.
- **Шаг 12 (приёмка):** сценарий «изменить два файла, закоммитить один фрагмент, создать ветку, push» — Commit Window, Enter на файле, флажок группы, сообщение, Commit; затем New Branch… и Push шага 7. Состояние окна — `webcyclone_builtin_git::Git::commit()`; в тестах приложения — `crates/app/tests/application/commit.rs` (плагин с представлениями и `git` теста).

## Новые зависимости

Нет. `cargo deny --locked check` — в CI ниже.

## Не сделано и не проверено

- Файл с одними несохранёнными правками в дереве не виден, пока документ не сохранён: статус читает диск. Правка поверх изменения на диске коммитится (сохранение перед коммитом). Backlog.
- Свёрнутый статусом каталог неотслеживаемых файлов — один узел, коммитится целиком. Backlog.
- Сообщение не берётся из `MERGE_MSG`; история сообщений нет. Backlog.
- Rebase, cherry-pick и revert идут тем же путём, что merge, но тестом проверен только merge (не проверено отдельно).
- Временный индекс `webcyclone-commit.index` остаётся в каталоге git (`0058`, раздел 4).
- Хуки, которые сами работают с индексом (`lint-staged` и т. п.), видят временный индекс — не проверено.
- Подпись коммитов (`commit.gpgSign`) и `pinentry` — не проверено.
- Мышью в настоящем окне (флажки, шевроны, двойной щелчок) и VoiceOver — не проверено: событий ОС нет, щелчки — событиями GPUI в тестах.
- Настоящий сервер для Commit and Push — не проверено (голый репозиторий).
- Linux, Windows — не проверено.

## Что проверить руками в установленном приложении

1. Проект-репозиторий, два изменённых файла, неотслеживаемый файл. Кнопка «C» слева (или Find Action → Commit Window): две секции, неотслеживаемый не отмечен, счётчик внизу.
2. Стрелками на файл, Enter — вкладка «… HEAD vs Working Tree» с флажками у групп; снять один — файл в дереве с «минусом», счётчик секции «N of M».
3. Ввести сообщение в две строки, Commit. В терминале: `git show --stat HEAD` — только выбранное; `git status` — остаток файла не в индексе (` M`), то, что было в индексе по другим файлам, осталось (`M `).
4. Правка в редакторе выбранного файла без сохранения, затем Commit — документ сохранён, в коммите текст редактора; другой открытый документ с правками остаётся несохранённым.
5. Хук `.git/hooks/pre-commit` с `echo нельзя >&2; exit 1` — текст под кнопками, сообщение на месте.
6. Commit and Push на настоящий сервер (ssh-агент): уведомление коммита и push; при отказе push коммит остаётся.
7. Merge с конфликтом из списка веток: окно говорит, что идёт операция; Commit отказывает, пока в файле маркеры; убрать маркеры, Commit — merge завершён.
8. Мышь: флажки строк и групп, шевроны, двойной щелчок по файлу; Tab между деревом и полем сообщения.
9. VoiceOver на строках дерева: имя, уровень, «отмечено/частично», вид изменения.

## Вопросы владельцу

1. **Правка контракта `documents.save`** (раздел «Сначала: контракт»): узкая — только названные файлы, не «сохранить всё» (вопрос 17 `0050` открыт). Принять?
2. **Вопрос 2 `0050` — временный индекс** — сделан по рекомендации, одним файлом `commit/write.rs`; подтвердить или выбрать общий индекс.
3. **Отказы коммита — в окне, не уведомлениями**; удача — уведомлением и строкой в окне. Так?
4. **Файл с одними несохранёнными правками** не виден в дереве до сохранения (статус читает диск). Показывать такие файлы, как эталон (backlog), или оставить?
5. **Свёрнутый каталог неотслеживаемых** — один узел, коммитится целиком. Раскрывать его по запросу (backlog)?
6. **Временный индекс** остаётся файлом в каталоге git после коммита (плагину нечем удалить). Допустимо, или нужна точка ядра?
7. **Rebase**: коммит окна во время остановленного rebase делает коммит настоящим индексом, а rebase продолжает шаг 8 (`--continue`). Так?
8. **Привязки** шести действий (в эталоне Commit — Cmd+K, по памяти): брать на шаге 11 из раскладки OpenIDEA?

## Проверка рабочего пространства

| Что | Команда | Результат |
| --- | --- | --- |
| CI, 1-й прогон | `sh scripts/ci.sh` | упали 7 тестов `lsp acceptance::*` одной причиной: загрузка пакета TypeScript в свежий `target/tmp/lsp-downloads` — `curl: (56) Failure writing output to destination` (параллельные загрузки в пустой каталог или агент защиты, `0046`); один из них после этого прошёл в одиночку (`acceptance::nav6_nav7_file_structure_and_structure_with_the_real_server`). Код плагина git тут ни при чём |
| CI, 2-й прогон, перед коммитом работы `1729538` | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1894 теста прошли, 9 пропущены; сборки и Clippy без каждого встроенного плагина и без всех (AR-1) — прошли; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok` |
| `git merge main` (станция npm, `0060`) | конфликты `keymap.rs` (список без сочетаний: 39 + 4 npm + 6 Commit = 49), `scenario.rs` (группы `ways!` 42–48 npm, Commit — 49–53; `ALIKE` — 11: пара npm и пара Commit), `support.rs` (поля `State` `scripts` и `commit`), `CHANGELOG.md` (строки обеих станций) — оставлено обоих | `scenario::*`, `keymap::*`, `commit::*` — 64 из 64; пар «место — действие» 369, групп 53 |
| CI после слияния, 1-й прогон | `sh scripts/ci.sh` | упал `application diff::ar4_show_diff_does_not_wait_for_git` (шаг 5): «git works for 20 s» — ожидание шагов теста, рядом шли `npm_real::*` и сценарий, загрузка ~45. Разбор: в одиночку 3 из 3 и `--stress-count 10` — 10 из 10; окно Commit в этом тесте не создаётся (добавленная в ожидание проверка `commit::is_loading` отвечает «нет»). Нестабилен под нагрузкой — строка в `docs/backlog.md` |
| CI после слияния, 2-й прогон, перед коммитами слияния и отчёта | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1942 теста прошли, 9 пропущены; AR-1 — прошли; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok` |
| Тесты на исполнителе GPUI со случайным порядком | `SEED=<1, 7, 42, 1234, 99999> cargo nextest run -p webcyclone-app --test builtin --test application -E 'test(/git::commit_view::\|^commit::/)'` | 7 из 7 при каждом |

Нестабильные тесты из записи backlog от 2026-11-30 в этих прогонах не падали; упали два других, оба разобраны выше (загрузка пакета TypeScript; `diff::ar4_show_diff_does_not_wait_for_git` под нагрузкой). Средняя загрузка машины — 13–62 (соседние станции). Своих процессов (`commit_view`, `webcyclone`) после работы не осталось (`ps`).
