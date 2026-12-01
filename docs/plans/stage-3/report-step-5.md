# Этап 3, шаг 5: дифф файла

Дата: 2026-12-01. Станция «Дифф», ветка `s3-diff`. Требования: GIT-3 (основа GIT-2 и GIT-6), AR-1, AR-3, AR-4, UI-3, QA-3, QA-4. Причины решений — `docs/decisions/0056-diff.md`.

## Сначала: контракт

**Не менялся.** WIT, `generated.rs`, `CHANGELOG.md`, `GUIDE.md` — как в `main`. Откат фрагмента делается точкой 0.2.0 `documents.apply` (открытый документ — правка как набором, один шаг undo; неоткрытый файл пишет ядро), правая сторона — `documents.text`/`documents.read`, обновление — `document-listener` и `project-listener`. Новых кодов ошибок ядра нет.

## Что сделано

1. **Плагин git с представлениями** (`crates/builtin/git`): зависимости `webcyclone-view-api` и `gpui-kit`, строка `("webcyclone-builtin-git", "gpui-kit")` в `ALLOWED_TO_PLUGINS`; точка входа `plugin(host) -> (Plugin, NativeViews)`, плагин переехал из `PLUGINS` в `WITH_VIEWS` (`crates/app/src/builtin.rs`); `with_handle` (шаги 3, 7) остался, добавлен `with_views`. GPUI — только в `src/views/` (`policy/views.rs` проходит). Манифест: свой блок `diff::commands::contributions()` после вкладов шага 3, у поставщика `diff_command = git.show-diff`.
2. **Модель без GPUI** (`src/diff/`): `Side` (путь, подпись — `Message` ресурсов, содержимое: нет / байты / двоичный), `Difference` (группы Myers с эвристиками git из `gix::diff::blob` — это `gix-imara-diff 0.3.4`, который `gix` уже приводит; вид изменения; строки; патч; `revert(i)`; `partial(chosen)` для шага 6; `group_at(line)`), писатель патча (`patch.rs`), ключ вкладки `DiffKey` на три случая (`key.rs`), новости об изменениях сторон `Changes` (`changes.rs`), порог `WHOLE_FILE_LINES = 20 000` и `CONTEXT_LINES = 3` — одно место.
3. **Стороны** (`src/diff/sides.rs`): HEAD, индекс, коммит и его родитель — `gix` на потоке `git.read`; рабочий файл — текст открытого документа (с несохранёнными правками и версией), иначе файл с диска через ядро; против рабочего файла HEAD — в рабочем виде (`base::to_worktree`), затем в виде документа (`\n`, без BOM, UTF-16 → UTF-8); переименование в индексе (`tree_index_status` с переименованиями по настройке); неотслеживаемый файл; первое чтение ждёт, пока плагин поищет репозиторий.
4. **Вкладка `git.diff`** (`src/views/diff.rs`): `Diff` gpui-kit на нашем патче; панель — предыдущая и следующая группа, «Change N of M», «Side by Side» / «Unified», откат, подписи сторон и вид изменения; значок отката ↶ у первой строки каждой группы; сообщения вместо диффа (сравнивается, нет репозитория, вне репозитория, нет ревизии, не читается, двоичный, нет различий); чтение, сравнение, патч и разбор — в фоне, устаревшее чтение отменяется более новым изменением; место прокрутки возвращается после новых сторон; режим помнится для новых вкладок; подсветка — встроенная, грамматикой редактора по языку.
5. **Команды** (`src/diff/commands.rs`): `git.show-diff` (`path`, `line` необязательные; без файла — уведомление), `git.next-difference`, `git.previous-difference`, `git.toggle-diff-layout`, `git.revert-difference` (условие `view == git.diff`); обработчик документов и файлов проекта будит открытые вкладки, `bases_changed` и новое открытие репозитория — тоже.
6. **Сценарный тест**: место `Place::Diff` (репозиторий в проекте, вкладка диффа с фокусом), `State::differences`, `Running::settle` ждёт, пока вкладки диффа дочитают; групп `ways!` — 30; пара `ALIKE` для вкладки.
7. **Тесты приложения** под плагин с представлениями (он регистрируется путём `register_plugins_with_views`, а не `register_builtin_plugins`): `builtin/support.rs::register_built_in`, `registration.rs`, `startup::ar1_…` (без плагинов — и без плагинов с представлениями), порядок страниц настроек (git теперь после lsp), `lsp/window.rs` (свой набор плагинов теста — без плагинов с представлениями; `built_in` — все встроенные для `acceptance.rs` и `scenario.rs`), `keymap.rs` (пять действий без клавиш, причина).
8. **Пример** `crates/app/examples/diff_view` — замеры в настоящем окне и снимки обеих тем, окно не берёт фокус (приложение не активируется, как `vcs_gutter` шага 4).
9. `git merge main` дважды. Первый раз — станция «Git в редакторе» (`0054`): конфликты в `keymap.rs`, `scenario.rs`, `support.rs` — оставлено обоих; «Show Diff» панели фрагмента ядра теперь открывает эту вкладку (тест от щелчка по полосе). Второй — станция «Ветки и сеть» (`0057`): конфликты в `lib.rs` и `locales/en.toml` плагина (одна таблица `[commands]`), `keymap.rs`, `scenario.rs`, `main.rs`, `git.rs` тестов. Обе станции сделали `CommandHandler` для `Git` — обработчик остался один (`actions.rs` шага 7), команды диффа он отдаёт `Git::diff_command`, прежде чем назвать команду неизвестной (три строки в `actions.rs`). В месте сценария `Diff` есть репозиторий: Fetch, Pull, Push шага 7 идут через потоки — `settle` ждёт их элемент строки состояния; проект места не доверен, и все три отказывают одним уведомлением — пары в `ALIKE`; групп `ways!` — 34.

## Пункт задания → чем проверено

Команды — из корня ветки. Тесты плагина — `cargo nextest run -p webcyclone-builtin-git <имя>`; на настоящих репозиториях и вида — `-p webcyclone-app --test builtin git::<модуль>::<имя>`; приложения — `--test application diff::<имя>`.

| Пункт | Тесты и проверки | Результат |
| --- | --- | --- |
| 1. Модуль `views`, точка входа, `WITH_VIEWS`, `ALLOWED_TO_PLUGINS`, вклад `editor-view` | `policy views::*`, `policy architecture::*`, `policy disk::*`; `builtin registration::*`; `application native_views::*` | проходят |
| 1. AR-1: сборки без плагина | `sh scripts/ci.sh`, шаги «build/clippy of the app without …» (без git, без каждого, без всех) | проходят |
| 2. Группы Myers с эвристиками git | `diff::tests::git3_the_groups_are_the_ones_of_git` (сверено с `git diff --no-index -U0`; случай блока, который эвристики сдвигают, — после мутации, см. ниже), `git3_line_breaks_are_a_part_of_the_lines`, `git3_a_binary_side_makes_a_binary_difference`, `git3_how_the_file_changed`, `git3_the_group_at_a_line`, `git3_a_reverted_group_has_its_old_lines`, `git2_the_chosen_groups_only` | 7 из 7 |
| 2. Писатель патча: кириллица, CRLF и смена только перевода строки, без перевода строки в конце, пустой, новый, удалённый, переименованный, двоичный, очень длинные строки, не UTF-8, кавычки в пути | `diff::patch::tests::*` (10); разбор gpui-kit — `git::view::git3_the_patches_are_read_by_gpui_kit` | 11 из 11 |
| 2. Ключ на три случая | `diff::key::tests::git3_a_key_comes_back_from_its_text`, `git3_a_text_that_is_not_a_key`; стороны индекса и коммита — `git::diff::git3_the_index_and_a_commit_against_its_parent` | проходят |
| 3. Рабочий файл против HEAD: документ с несохранёнными правками, иначе диск; новый, удалённый, переименованный, неотслеживаемый, двоичный; CRLF рабочей копии | `git::diff::git3_the_working_file_against_head`, `git3_new_untracked_deleted_renamed_and_binary_files`, `git3_crlf_of_the_working_tree_is_no_change_against_the_document`, `git3_no_repository_and_a_file_outside_of_it`; `diff::sides::tests::*`; вид — `git::view::git3_what_is_not_a_difference_of_text_is_said`; приложение — `diff::git3_show_diff_compares_the_document_with_head` | проходят |
| 3. В фоне, главный поток не ждёт; устаревшее сравнение отменяется | `git::view::ar4_git3_the_tab_is_there_before_the_sides_are_read`, `git3_a_change_reads_again_and_a_stale_reading_is_dropped`; `diff::changes::tests::*`; приложение — `diff::ar4_show_diff_does_not_wait_for_git` (фильтр репозитория на 2 с: вкладка есть сразу и говорит «Comparing…», команда — < 1 с, редактор рядом принимает набор, дифф приходит через ≥ 2 с) | проходят |
| 3. Обновление при изменении файла, документа, HEAD; место прокрутки | `git::diff::git3_the_differences_hear_that_head_moved` (настоящий наблюдатель `.git`); `diff::git3_the_tab_follows_the_disk_and_head`, `git3_show_diff_compares_the_document_with_head` (набор в редакторе); `git::view::git3_the_place_is_kept_when_the_sides_change` (строка 200 сверху до и после) | проходят |
| 4. Режимы, переключение, режим помнится; следующее и предыдущее; заголовок | `git::view::git3_the_commands_of_the_tab`, `ar4_git3_…` (заголовок «a.ts: HEAD vs Working Tree») | проходят |
| 4. Копирование | `diff::git3_the_lines_of_the_tab_are_copied` (Cmd+A, Cmd+C в приложении с раскладкой ядра) | проходит |
| 4. Подсветка грамматиками редактора | `ar4_git3_…` (`language() == "typescript"`); снимки | проходит; цвет кода — на снимках |
| 5. Откат: значок у группы, открытый документ — один шаг undo, иначе запись файла; недоверенный проект | `diff::git3_a_revert_in_an_open_document_is_one_step_of_undo`, `git3_sec2_a_file_that_is_not_open_is_reverted_on_the_disk`; `git::view::git3_the_commands_of_the_tab` (версия документа), `git3_only_the_working_file_is_reverted`, `git3_ui4_the_marker_of_a_group_reverts_it_through_the_registry` (щелчок по значку ↶ второй группы: она текущая, запущена команда реестра `git.revert-difference`) | проходят |
| 6. Порог памяти | `git::view::git3_a_file_of_100_thousand_lines_keeps_the_memory_down`: патч 903 строки, рост процесса **+36…+37 МиБ** (3 прогона, отладочная сборка), предел теста 80 МиБ; тот же тест с порогом, поднятым в 100 раз (весь файл в патче), — **+374 МиБ**, падает «the tab took 374 MiB, at most 80» | проходит |
| 7. Команды, `diff-command`, Find Action, сценарий | `scenario::*` (место `Diff`), `find_action::*`, `keymap::*`; `diff::git3_show_diff_at_a_line_of_the_margin`, `git3_show_diff_of_the_panel_of_a_change_on_the_margin` (щелчок по полосе ядра → Show Diff → вкладка на второй группе, плагин git как поставщик) | проходят |
| 7. Привязки по данным эталона | `crates/core/keymaps/*.toml`, `docs/plans/stage-2/keymap-pending.toml`: этих действий нет — без привязок; `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` знает их с причиной | проходит |
| 8. Цвета в обеих темах, `muted` | `builtin themes::git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes` (код и номера строк на добавленной, удалённой строке, слове, свёртке — ≥ 4,5 по WCAG); снимки `docs/plans/stage-3/evidence/step-5-diff-{split,unified}-{light,dark}.png` | проходит |
| 8. Строки в ресурсах плагина | `policy strings::*`; тексты — `crates/builtin/git/locales/en.toml` | проходят |
| 9. Скорость | Пример `diff_view` (таблица ниже); тест AR-4 выше | числа ниже |

## Замеры

`cargo run --release -p webcyclone-app --example diff_view -- measure <случай> <режим> <config> <project>`: приложение с плагином git сборки, репозиторий во временном каталоге, `git.show-diff` как от пользователя; кадр рисуется намеренно (`Window::draw`), как в пробах шага 1. Средняя загрузка машины **88–135** (соседние станции) — сравнивать с пробой (22–50) только по порядку. Сырой вывод — `docs/plans/stage-3/evidence/step-5-diff-measurements.txt`.

| Случай | Групп / строк патча | От команды до кадра с диффом, мс (сам кадр) | Прокрутка 48 px, кадр p50/p95/p99/max, мс | Память: до → с диффом → после подсветки и прокрутки, МиБ |
| --- | --- | --- | --- | --- |
| p10k, две колонки (8000 строк, каждая третья изменена, файл целиком) | 2667 / 10 671 | 114,5 (54,5) | 8,33 / 9,09 / 10,22 / 15,89 | 101 → 122 → 126 |
| p10k, одна колонка | 2667 / 10 671 | 37,1 (15,5) | 5,87 / 6,67 / 9,24 / 10,69 | 105 → 133 → 121 |
| f100k, две колонки (100 тысяч строк, 100 групп, выше порога) | 100 / 903 | 58,1 (12,5) | 5,80 / 7,11 / 7,40 / 10,61 | 111 → 129 → 139 |
| f100k, одна колонка | 100 / 903 | 49,0 (12,5) | 3,63 / 5,39 / 5,54 / 7,24 | 111 → 139 → 142 |
| f20k, две колонки (20 тысяч строк, на пороге, файл целиком) | 100 / 20 104 | 27,0 (9,3) | 4,60 / 4,98 / 5,16 / 7,67 | 108 → 136 → 186 |
| f20k, одна колонка | 100 / 20 104 | 28,5 (10,3) | 2,96 / 5,84 / 7,66 / 8,58 | 109 → 137 → 185 |

Смена режима — кадр 5,6–10,7 мс; следующая группа — кадр p99 4,9–15,1 мс. «От команды» включает чтение HEAD на потоке плагина, файла службой ядра, сравнение, патч и разбор в фоне. RSS колеблется (у p10k после подсветки меньше, чем до неё): память под нагрузкой сжимает система.

## Мутации

Скрипт в scratchpad меняет строку кода во временной копии, прогоняет названный тест (`cargo nextest run`), возвращает файл из копии с новым временем изменения (иначе Cargo взял бы собранное с поломкой) и сравнивает; после всех — `git status` показывает только настоящие правки. **24 из 24 пойманы**; четыре теста первый прогон не поймали — они усилены (отмечено).

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Myers без эвристик git | `diff::tests::git3_the_groups_are_the_ones_of_git` | `[(4..4, 4..7)]` вместо `[(3..3, 3..6)]`. Сначала не поймано: на прежних случаях Myers и эвристики дают одно; добавлен блок между двумя такими же (сверено с `git diff --no-index`) |
| Нет `\ No newline at end of file` | `diff::patch::tests::git3_a_file_without_a_line_break_at_its_end` | патч без строки маркера |
| Весь файл и выше порога | `git3_a_big_file_has_its_groups_with_three_lines_around` | `["@@ -1,20010 +1,20010 @@"]` вместо двух кусков |
| Пути никогда не в кавычках | `git3_cyrillic_lines_and_paths` | `a/x "y"\tz` без кавычек |
| Откат берёт новые строки | `diff::tests::git3_a_reverted_group_has_its_old_lines` | `text: "zero\n"` вместо `""` |
| Пробел пути в ключе не экранирован | `diff::key::tests::git3_a_key_comes_back_from_its_text` | ключ не читается: `None` |
| Новость о любом файле | `diff::changes::tests::git3_a_difference_hears_of_its_own_files` | `Ready(1)` вместо `Pending` |
| Одиночный `\r` остаётся | `diff::sides::tests::git3_the_old_side_is_in_the_form_of_a_document` | байт 13 на месте 10 |
| Нет поиска переименования | `git::diff::git3_new_untracked_deleted_renamed_and_binary_files` | `"moved.txt"` вместо `"move-me.txt"` |
| Левая сторона не в виде документа | `git::diff::git3_crlf_of_the_working_tree_is_no_change_against_the_document` | `"первая\r\nвторая\r\n"` |
| Сдвиг HEAD без новости вкладкам | `git::diff::git3_the_differences_hear_that_head_moved` | «the difference was not told». Сначала не поймано: тест следил за файлом, который сам писал перед коммитом; теперь не следит ни за одним |
| Место прокрутки не возвращается | `git::view::git3_the_place_is_kept_when_the_sides_change` | `Some(1)` вместо `Some(200)` |
| Устаревшее чтение показывается | `git::view::git3_a_change_reads_again_and_a_stale_reading_is_dropped` | «the stale reading was not shown»: 3 вместо 2 |
| `git.show-diff` ждёт чтения сторон | `diff::ar4_show_diff_does_not_wait_for_git` | вкладки нет сразу (`None`) |
| Вид делается не «сравнивается» | `git::view::ar4_git3_the_tab_is_there_before_the_sides_are_read` | `… NoRepository` |
| «Следующая» идёт назад | `git::view::git3_the_commands_of_the_tab` | «next, round»: `Some(2)` вместо `Some(1)`. Сначала не поймано: из двух групп по кругу вперёд и назад — одно; групп три |
| Откат без версии документа | `git::view::git3_the_commands_of_the_tab`; `diff::git3_a_revert_in_an_open_document_is_one_step_of_undo` | `None` вместо `Some(3)`. Сначала тест приложения не поймал: автосохранение сохраняло документ при уходе фокуса, и ядро принимало правку без версии; теперь автосохранение выключено |
| Откат двух ревизий | `git::view::git3_only_the_working_file_is_reverted` | откат записан |
| Значок запускает откат, не сделав свою группу текущей | `git::view::git3_ui4_the_marker_of_a_group_reverts_it_through_the_registry` | `None` вместо `Some(1)` |
| Строка Show Diff теряется | `diff::git3_show_diff_at_a_line_of_the_margin` | «the group of line 6: … Modified -/2» |
| Изменение документа не слышно | `diff::git3_show_diff_compares_the_document_with_head` | «the typing: …» |
| Изменение файла на диске не слышно | `diff::git3_the_tab_follows_the_disk_and_head` | «the change on the disk: … Modified -/1» |
| Свёртки тёмной темы светлые | `themes::git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes` | «themes.dark: MutedForeground on a fold: 2.65» |
| Режим не переключается | `scenario::ui4_different_actions_are_seen_to_do_different_things` | «git.toggle-diff-layout in Diff changes nothing the test sees» |

Не мутировалось: копирование (Cmd+A, Cmd+C — код gpui-kit, тест проверяет, что раскладка ядра им не мешает); порог памяти проверен отдельно (порог ×100 — тест падает «the tab took 374 MiB, at most 80»).

## Что нужно следующим шагам

**Шаг 6 (окно Commit).**
- Открыть дифф: ручка плагина (`with_views`/`with_handle` → `Arc<Git>`), `git.open_diff(&DiffKey::staged(path), focus)` — индекс против HEAD; `DiffKey::for_commit(path)` — рабочий файл против HEAD для выбора групп. Вкладка `for_commit` сейчас только не откатывает (значок отката не рисуется) — флажок добавляет шаг 6.
- Флажок «включить в коммит»: в `views/diff.rs` столбец маркеров уже есть (`markers`, `Marker::Group`); для `key.for_commit` вместо ↶ рисовать флажок там же (ответ 2 пробы: в столбце маркеров, а откат в окне Commit — через меню), держать `chosen: Vec<bool>` в виде (сбрасывать, когда меняются группы) и отдавать окну Commit (метод вида или общее состояние плагина по ключу). Если окну нужен свой дифф внутри окна, а не вкладка, — `DiffView::new(key, diff::source(&git), view_host, window, cx)`.
- Группы и строки: `wait(diff::source(&git).read(&key))` → `Sides`; `Difference::new(sides.old, sides.new)` → `groups()`, `lines(old, range)`, `partial(&chosen)` — содержимое файла для временного индекса (`git update-index --cacheinfo` с блобом из `git hash-object -w --stdin` через очередь, или `git apply --cached` патча от HEAD к `partial`).
- Изменение индекса вкладки сейчас не будит: добавить `self.changes.everything()` на путь `index` в `wanted_by_path` (одна строка), когда появятся вкладки индекса.

**Шаг 8 (лог).** `DiffKey::in_commit(id, path, old_path)` → `git.open_diff(&key, true)`: две стороны — первый родитель и коммит, байт в байт, без отката; переименование — `old_path` из дерева изменений коммита. Коммит без родителя — файл «новый». Неизвестный коммит — сообщение.

**Шаг 11.** Привязки пяти действий (в данных эталона их нет): `git.show-diff`, `git.next-difference`, `git.previous-difference`, `git.toggle-diff-layout`, `git.revert-difference` — `WITHOUT_SHORTCUT` в `crates/app/tests/application/keymap.rs` их перечисляет.

## Новые зависимости

Новых сторонних пакетов нет: `gix-imara-diff 0.3.4` уже был в графе через `gix` (признак `status`), плагин берёт его как `gix::diff::blob`. Плагину добавлены пакеты рабочего пространства `webcyclone-view-api` и `gpui-kit =0.11.0` (строка `ALLOWED_TO_PLUGINS`, `0052`). `Cargo.lock` изменился только списком зависимостей `webcyclone-builtin-git` (две строки). `cargo deny --locked check`: `advisories ok, bans ok, licenses ok, sources ok`; `THIRD_PARTY_LICENSES.md` не меняется (`sh scripts/update-licenses.sh --check` в CI проходит).

## Не сделано и не проверено

- **Смена только переводов строк в рабочей копии** во вкладке не видна: ядро отдаёт текст документа и файла с `\n`, байтов файла у плагина нет (AR-3); так же считают отметки поля (`0054`). Между ревизиями (шаги 6, 8) видна.
- **Режим «две колонки / одна»** помнится до перезапуска: хранилища состояния плагина в контракте нет.
- **Место прокрутки** после прыжка внутрь развёрнутой неизменённой области длиннее 32 строк точно только со следующего кадра; после новых сторон развёрнутые свёртки снова свёрнуты (`set_files` компонента сбрасывает раскрытие).
- **QA-4**: тексты самого компонента gpui-kit («N unchanged lines», «No newline at end of file», подписи доступности) — из его ресурсов.
- Мышью в настоящем окне (щелчок по ↶, выделение номеров строк) — не проверено: событий ОС нет; щелчки — событиями GPUI в тестах.
- Linux, Windows — не проверено.
- Замеры — под загрузкой 88–135; приёмочные — шаг 11.

## Вопросы владельцу

1. **Порог памяти (вопрос 5 `0050`)** сделан по рекомендации: до 20 тысяч строк — весь файл, больше — группы с контекстом 3 (тест: +36 МиБ против +374 МиБ). Подтвердить или назвать другой порог (одна константа `diff::WHOLE_FILE_LINES`).
2. **Режим диффа после перезапуска**: оставить «до перезапуска» или дать плагинам хранилище состояния в контракте (этап 4)?
3. **Смена только переводов строк в рабочей копии** не видна (как у отметок поля). Нужно ли её показывать? Тогда в контракт — байты файла или признак перевода строки документа.
4. **Next/Previous Difference** ходят по текущей группе по кругу, а не от места прокрутки (эталон, по памяти, — от каретки). Так оставить?
5. **«Show Diff» без репозитория** открывает вкладку с текстом «The project is not in a git repository.» Или лучше уведомление без вкладки?

## Проверка рабочего пространства

| Что | Команда | Результат |
| --- | --- | --- |
| CI до слияния, 1-й прогон | `sh scripts/ci.sh` | упал `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform`: у новых действий нет клавиш — внесены в `WITHOUT_SHORTCUT` с причиной; вслед за ним — `settings_window::ui6_…` (порядок страниц) и `startup::ar1_…` (без плагинов) — поправлены (п. 7 «Что сделано») |
| CI до слияния, 2-й прогон, перед коммитом `851acc1` | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1733 теста прошли, 9 пропущены |
| `git merge main` (станция «Git в редакторе») | конфликты `keymap.rs`, `scenario.rs`, `support.rs` — оставлено обоих | затронутые тесты (`scenario::*`, `diff::*`, `keymap::*`, `startup::*`, `settings_window::*`) — 84 из 84 |
| CI после слияния, 1-й прогон | `sh scripts/ci.sh` | упал `lsp marks::nav8_the_setting_and_a_document_without_a_provider` (ширина поля 28 вместо 32 px): тестовая сборка lsp получала git через путь представлений, а с ним — полосу изменений шага 4; исправлен её набор плагинов (`lsp/window.rs`). Не нестабильность |
| Все тесты без остановки | `cargo nextest run --workspace --locked --no-fail-fast` | 1769 из 1769 |
| CI после слияния, 2-й прогон | `sh scripts/ci.sh` | упал шаг Clippy сборки без плагина git: пример `diff_view` зависит от плагина — в `crates/app/Cargo.toml` `required-features = ["builtin-git"]` |
| CI после слияния, 3-й прогон, перед коммитами `8d5303e`, `c4f34a5` | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1769 тестов прошли (1 «leaky» — тест AR-4: его медленный фильтр жил дольше теста с его stderr; поправлено в последнем коммите), 9 пропущены |
| Тесты на исполнителе GPUI со случайным порядком | `SEED=1,7,42,1234,99999 cargo nextest run -p webcyclone-app --test builtin --test application git::view:: diff::` | 23 из 23 при каждом |
| CI после правки теста AR-4 | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1769 тестов прошли, «leaky» нет, 9 пропущены |
| Последний прогон, перед коммитом отчёта (добавлен тест значка ↶) | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1770 тестов прошли, 9 пропущены |

| `git merge main` второй раз (станция «Ветки и сеть»), все тесты | `cargo nextest run --workspace --locked --no-fail-fast` | 1811 из 1811 (после правок: `diff_command`, ожидание операции git в `settle`, `ALIKE`, 34 группы) |
| CI после второго слияния, 1-й прогон | `sh scripts/ci.sh` | упал `application project_switcher::ui9_the_rows_have_the_branches_of_their_repositories` («a directory that is gone is not chosen»: выбрана строка `feature`). Разбор: тест не касается диффа и плагина git (список проектов читает `.git/HEAD` ядром); один проходит 5 из 5 и `--stress-count 30` — 30 из 30; загрузка 45. Нестабилен под нагрузкой — строка в `docs/backlog.md` |
| 2-й прогон | `sh scripts/ci.sh` | упал `lsp scenario::nav2_a_trusted_project_completes_imports_signs_hovers_and_saves_with_the_real_server` («the list has the name of the other module: not in 30 s», настоящий сервер TypeScript) — из записи backlog 2026-11-30; один — проходит |
| 3-й прогон, перед коммитом второго слияния | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1811 тестов прошли, 9 пропущены |
| `git merge main` третий раз (станция «Терминал», `0055`), по просьбе оркестратора | конфликты `crates/app/Cargo.toml` (оба примера), `builtin.rs` (в `WITH_VIEWS` и `git`, и `terminal`), `policy/architecture.rs`, `scenario.rs` (`ALIKE` обеих сторон — 9), `startup.rs`, `support.rs` (места `Diff` и `Terminal`, оба поля `State`) — оставлено обоих. Слияние без конфликта взяло мою подготовку редактора только для `ToolWindow` и `Editor` — возвращено «все места, кроме `Window` и `Diff`», чтобы место `Terminal` готовилось, как в `main`. Пар «место — действие» стало 283 — групп `ways!` 41. `registration.rs`: среди встроенных и `terminal` (его регистрирует путь представлений). `Cargo.lock` и `THIRD_PARTY_LICENSES.md` слились без правок | `sh scripts/ci.sh`: 1-й прогон упал на трёх тестах `registration::*` (нет `terminal` в списке встроенных) — поправлено; 2-й — `ci.sh: all steps passed`, 1862 теста прошли, 9 пропущены |

Других нестабильных тестов из записи backlog (2026-11-30) в этих прогонах не было; загрузка машины 50–135. Своих процессов (`diff_view`, `webcyclone`) после работы не осталось (`ps`).
