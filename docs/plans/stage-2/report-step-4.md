# Этап 2, шаг 4: функции редактора

Дата: 2026-11-26. Ветка `s2-editor`. Машина: Apple M4 Pro, macOS 26.2, Rust 1.100.0, `gpui-kit =0.11.0`. Требования: ED-1, ED-2, ED-3, ED-4, ED-7, PL-5 (пункты меню), UI-4, AR-4. Решение: `docs/decisions/0029-editor-functions.md`.

## Итог

Все подпункты таблицы пробелов этапа 0 (`docs/plans/stage-0/report-editor-gaps.md`) закрыты продуктом и тестами, кроме настоящего системного IME (не проверено, как и на этапе 0). Правок `third_party` нет, WIT не менялся.

- Подсветка девяти языков; TSX, JSX и SCSS — свои регистрации, SCSS — `tree-sitter-scss-modern =0.2.0` (владелец подтвердил вариант В1 в `0031`). Язык по имени файла определяется в одном месте — `core::language_of`; второй список расширений в редакторе удалён.
- 45 действий редактора — команды реестра: Find Action, функция главного потока (0022), условие `editor`, сочетания в наборах ядра (39 записей перенесены из `keymap-pending.toml`) или исключение с причиной. Меню правой кнопки вернулось: пункты — вклады точки «пункт меню», с группами и серыми пунктами, мышь и клавиатура делают одно и то же.
- Своя панель поиска и замены: регистр (по Unicode), слово целиком, регулярные выражения с группами, «в выделении», счётчик; поиск в фоне с отменой; «заменить» и «заменить всё» — по шагу undo.
- Выделение по дереву редактора для всех кареток, со встроенными языками; колоночный режим с клавиатуры по графемам; вхождения; строки и комментарии; сворачивание; Go to Line.
- `sh scripts/ci.sh` после второго слияния с `main` (шаг 10, сплиты): все шаги прошли, 1173 теста, 0 упали. Меню, панель поиска и действия работают в каждом сплите (тесты `editor_splits.rs`).

Требует внимания владельца: место «Editor» сценария приёмки этапа 1 теперь готовит документ, в котором каждое из 45 действий меняет своё (раздел «Сценарий приёмки этапа 1»); четыре действия без сочетаний по умолчанию из-за правила «наборы не берут клавиши у набора текста» (вопрос 1).

## Что сделано, по пунктам задания

| Пункт | Что сделано | Где |
| --- | --- | --- |
| 1. Подсветка (ED-1) | TS, JS, JSON, CSS, HTML, Markdown — грамматики gpui-kit; TSX — запрос TypeScript и правила JSX, JS и JSX — запрос JavaScript и те же правила (с частями `<List.Item>`), SCSS — `tree-sitter-scss-modern` 0.2.0 с нашими правилами впереди. Язык документа → грамматика: `grammars::grammar_of(core::language_of(имя))`; переименование файла меняет грамматику. `cargo deny` проходит, `THIRD_PARTY_LICENSES.md` обновлён `scripts/update-licenses.sh`; в `Cargo.lock` — новый пакет и понижение `cc` 1.11.3 → 1.10.0 (крейт требует `~1.10.0`), проверено: других изменений нет | `crates/editor/src/grammars.rs` |
| 2. Выделение (ED-2) | Extend и Shrink Selection для всех кареток по дереву редактора (правка 0004) и деревьям встроенных языков, с внутренностью скобок и кавычек; колоночный режим (Shift со стрелками, колонка — графема); мышью — Option+Shift у gpui-kit (тест); Add Selection for Next Occurrence, Select All Occurrences, Unselect Occurrence; Clone Caret Above/Below. Мультикурсор со слоем документа: одно событие `changed` с правками всех кареток, версия, один шаг undo (тест) | `selection.rs`, `tab.rs` |
| 3. Поиск и замена (ED-3) | Панель над текстом, Find/Replace/Find Next/Find Previous/Replace Occurrence/Replace All; регистр, слово целиком, выражение (`$1`, `${name}`, `\n`), «в выделении»; Enter и Shift+Enter в поле, кнопки, Escape; поиск в фоне с отменой и версией текста (AR-4); не больше 2000 подсвеченных совпадений вокруг каретки | `find.rs`, `find_panel.rs` |
| 4. Сворачивание и номера строк (ED-4) | Collapse, Expand, Collapse All, Expand All, Collapse/Expand Recursively по кандидатам из дерева; номера строк; Tab и Enter с отступом табуляцией и пробелами по `.editorconfig`; свои Indent/Unindent по отступу документа | `folding.rs`, `tab.rs`, `lines.rs` |
| 5. Unicode (ED-7) | Кириллица, эмодзи, ZWJ, комбинирующие знаки в тестах поиска, выделения, колоночного режима, сворачивания, строк, Go to Line; композиция метода ввода: правки действий и поиск ждут её конца (тест) | тесты `editing` |
| 6. Действия — команды реестра | Перечень и что не входит — `0029`, раздел «Действия». Меню правой кнопки — `CommandCatalog::menu(Menu::Editor, …)`, рисует `PopupMenu` вкладки по отпусканию правой кнопки | `actions.rs`, `tab.rs` |

### Перечень действий

Входят (45): Undo, Redo, Cut, Copy, Paste, Select All; Find, Replace, Find Next, Find Previous, Replace Occurrence, Replace All; Extend Selection, Shrink Selection, Column Selection Mode, Add Selection for Next Occurrence, Select All Occurrences, Unselect Occurrence, Clone Caret Above, Clone Caret Below; Collapse, Expand, Collapse All, Expand All, Collapse Recursively, Expand Recursively; Comment with Line Comment, Comment with Block Comment, Duplicate Line or Selection, Delete Line, Move Line Up/Down, Move Statement Up/Down, Join Lines, Toggle Case, Start New Line, Start New Line Before Current, Split Line, Indent Line or Selection, Unindent Line or Selection, Move Caret to Matching Brace, Go to Line.

Не входят — набор и прямое манипулирование (`0016`): движение каретки и выделение стрелками, по словам, Home/End, Page Up/Down; удаление Backspace/Delete, по словам и до конца строки; Tab и Enter в тексте; мышь. Клавиши gpui-kit для них работают как раньше.

Без сочетания по умолчанию, с причиной в тесте раскладки: Clone Caret Above/Below (двойное нажатие Alt со стрелкой — раскладка так не пишет, `0026`), Start New Line (Shift+Enter — набор текста), Replace Occurrence и Replace All (у эталона нет; кнопки и Enter панели), Indent и Unindent (Tab и Shift+Tab делают это как набор).

## Подпункт таблицы пробелов → тест

Тесты `crates/editor/tests/editing/*` (новый набор, 28 тестов на исполнителе GPUI), модульные — в `crates/editor/src/*`, приложения — `crates/app/tests/application/*`.

| Подпункт `report-editor-gaps.md` | Тест |
| --- | --- |
| ED-1: TS, JS, JSON, CSS, HTML, Markdown с инъекциями | `ed1_typescript_and_javascript_are_highlighted`, `ed1_json_css_html_and_markdown_are_highlighted_with_what_they_embed` |
| ED-1: TSX | `ed1_tsx_and_jsx_have_colours_for_keywords_and_tags` |
| ED-1: JSX | тот же |
| ED-1: SCSS; карты, `@extend %x`, `0 #{$x}` | `ed1_scss_reads_maps_placeholders_and_interpolation` (и дерево без ошибок) |
| ED-1: язык → грамматика, одно место | `grammars::tests::ed1_the_grammar_follows_from_the_language_of_the_file`, `ed1_the_grammars_are_registered_once`; переименование — `pl6_a_renamed_file_is_closed_and_opened_with_its_new_name` (дополнен) |
| ED-2: мультикурсор, undo одним шагом | `ed2_typing_at_many_carets_is_one_change_of_the_document_and_one_step_of_undo` (событие, версии) |
| ED-2: чтение всех курсоров | `ed2_the_selection_extends_and_shrinks_by_the_syntax_at_every_caret` |
| ED-2: колоночное выделение мышью / с клавиатуры | `ed2_the_column_selection_by_the_mouse_selects_a_block` / `ed2_the_column_selection_mode_makes_a_block_by_keys`, `selection::tests::ed2_a_block_has_the_same_columns_on_every_line` |
| ED-2: расширение и сужение по синтаксису, встроенные языки, без второго разбора | `ed2_the_selection_extends_and_shrinks_by_the_syntax_at_every_caret`, `ed2_the_selection_extends_by_the_syntax_of_an_embedded_language`, `ar4_the_selection_of_a_large_file_extends_without_a_parse_of_its_own`, `selection::tests::ed2_a_selection_grows_by_the_syntax`, `…_an_embedded_language_is_selected_by_its_own_syntax` |
| ED-2: следующее и все вхождения | `ed2_occurrences_are_added_one_by_one_or_all_at_once_and_taken_back`, `selection::tests::ed2_occurrences_go_round_…`, `ed2_a_word_is_found_around_the_caret` |
| ED-2: строки, комментарии, регистр, скобки | `ed2_lines_are_duplicated_deleted_moved_and_joined_by_keys`, `ed2_statements_move_whole`, `ed2_comments_case_and_new_lines_by_keys`, `ed2_the_actions_without_keys_do_what_they_say`, `ed2_the_caret_goes_to_the_matching_brace`; 10 модульных в `lines.rs` |
| ED-3: undo и redo с клавиатуры и из кода | Undo/Redo — действия (`editor.undo`, `editor.redo`); `ed3_replace_and_replace_all_are_one_step_of_undo_each`, сценарий этапа 1 |
| ED-3: буквальный поиск, панель по Cmd+F, «заменить всё» одним шагом | `ed3_the_panel_finds_with_the_case_of_any_script_whole_words_and_regular_expressions`, `ed3_replace_and_replace_all_are_one_step_of_undo_each` |
| ED-3: регулярные выражения, слово целиком, группы | те же; `find::tests::ed3_regular_expressions_have_groups_in_the_replacement`, `ed3_a_whole_word_is_not_a_part_of_another`, `ed3_a_bad_query_says_why` |
| ED-3: регистр кириллицы | `find::tests::ed3_case_is_folded_in_cyrillic_too`, панель — первый тест |
| ED-3: правки одним шагом с курсором | `ed3_replace_and_replace_all_are_one_step_of_undo_each` (через `apply_edits`) |
| ED-3: следующее, предыдущее, счётчик | `ed3_next_and_previous_go_round_by_keys_buttons_and_enter`, `ed3_find_next_without_a_query_searches_the_word_at_the_caret`, `find::tests::ed3_next_and_previous_matches_go_round` |
| ED-3: в выделении | `ed3_the_search_stays_in_the_selection_of_several_lines` |
| ED-3, AR-4: 100 тысяч строк, фон, отмена | `ar4_a_file_of_a_hundred_thousand_lines_is_searched_in_the_background`, `find::tests::ed3_a_search_stays_in_its_scope_and_stops_when_cancelled` |
| ED-4: сворачивание по дереву, команды и клавиши | `ed4_collapse_and_expand_fold_the_regions_of_the_syntax_tree`, 3 модульных в `folding.rs` |
| ED-4: номера строк | `ed4_line_numbers_take_a_gutter_and_folds_hide_lines` |
| ED-4: отступ, Tab и Enter, `.editorconfig` | `ed4_tab_and_enter_indent_as_the_editorconfig_says`, `lines::tests::ed2_lines_are_indented_and_unindented_by_a_level` |
| ED-7: набор кириллицы и эмодзи, графемы | тексты всех тестов выше; `nav7_a_place_is_a_line_and_a_column` |
| ED-7: композиция метода ввода | `ed7_a_composition_counts_for_search_and_actions_when_it_is_committed` |
| ED-7: системный IME | не проверено |
| PL-5, UI-4: меню из реестра, группы, серый пункт, каретка | `pl5_the_menu_of_the_editor_has_the_items_of_the_registry_gray_where_not_available`, `ui4_a_text_field_has_no_menu_of_its_own` (дополнен), `ui4_no_menu_has_an_item_that_is_not_an_action` |
| UI-4: пункт меню = клавиши, мышью и клавиатурой меню | `ui4_an_item_of_the_menu_does_what_the_keys_of_its_action_do` |
| UI-4: каждое действие в реестре и в Find Action | `ui4_every_action_of_the_editor_is_in_the_registry_and_in_find_action`; сценарий этапа 1 (6 тестов `scenario.rs`) — каждое действие из палитры, по сочетанию по умолчанию и пользователя, разное |
| 0022: в том же нажатии | `ui4_a_letter_typed_after_an_action_of_the_editor_comes_after_it` |
| UI-1: сочетания | `ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` (7 новых исключений), `ui1_the_default_keymaps_have_the_agreed_commands`, `ui1_the_default_keymaps_do_not_clash` |

## Как проверено

| Что | Команда | Результат |
| --- | --- | --- |
| Всё до слияния | `sh scripts/ci.sh` (коммит `27a5ef3`) | Все шаги прошли; тестов 972 прошли, 0 упали, 1 пропущен. Первый прогон упал на `watcher::tests::pl6_git_and_the_temporary_files_of_the_application_are_left_out` ядра (см. «Чужие файлы») |
| Всё после слияния | `sh scripts/ci.sh` | см. «Слияние с main» |
| Порядок задач | `SEED=101…505 cargo test -p webcyclone-editor --test editing`; `SEED=111,222,333` для `--test application` и `--test documents` | 28/28 при каждом из 5; 113/113 и 27/27 при каждом из 3 (до слияния) |
| Снимки | Временный пример `editor_shots` (вне коммита) на `webcyclone_app::start`: проект в scratchpad, тема в настройках пользователя; окно ищется по PID (`CGWindowListCopyWindowInfo`, `kCGWindowOwnerPID`), `screencapture -x -o -l <id>`, процесс завершается сам | 22 снимка настоящего окна в `docs/plans/stage-2/evidence/step-4-*`: 9 языков × 2 темы (`ts`, `tsx`, `js`, `jsx`, `json`, `css`, `scss`, `html`, `md`), панель поиска (`find`) и меню правой кнопки (`menu`) в двух темах. Уменьшены `sips` до 1440 точек |

Замеры времени тестами не закреплены (под нагрузкой соседних станций простое движение каретки в файле на 100 тысяч строк — 180–310 мс в отладочной сборке, см. «Второе слияние»). Что выделение растёт без второго разбора, проверяет счётчик разборов; что поиск идёт вне главного потока — проверка, что в нажатии он не кончается.

## Мутации

Скрипт вне репозитория: правка на месте, тесты, которые должны её поймать, возврат файла из копии. 39 мутаций в трёх наборах.

| Итог | Сколько |
| --- | --- |
| Пойманы с первого прогона | 32: регистрация JSX, SCSS, порядок правил SCSS, TSX как TS; внутренность скобок, порядок деревьев, история Shrink, Unselect первого, регистр, слово целиком, группы, поиск в главном потоке, замена по одной правке, область «в выделении», Collapse и Expand наоборот, обратная скобка, первый оператор, ширина отступа, серый пункт, каретка по правой кнопке, распространение `RunCommand` дальше (ловят 12 тестов), регистр Toggle Case, каретка комментария, действия во время композиции, режим колонок не выключается, первое вхождение не слово, команды без условия, команды не главного потока, привязка Duplicate удалена, грамматика после переименования, корень проекта в наблюдателе |
| Выжили, тест усилен, поймано | 3: колонки символами и каретка Duplicate (ловили только модульные тесты — в `editing` добавлены проверки), линии между группами меню |
| Поймана модульным тестом, не тем набором, где запускалась | 1: склейка Join у скобок (`lines::tests::ed2_join_lines_glues_the_next_line`) |
| Равносильна по результату | 1: без события `Closed` панель всё равно отдаёт фокус тексту — окно само передаёт фокус передней вкладке (`on_focus_lost`). Код оставлен: он не зависит от этого поведения окна |
| Неудачные | 2: одна не собралась, другая заменяла ключи привязки, а не убирала её; заменены двумя из первой строки |

Флаг отмены поиска мутацией не проверялся: он экономит процессор, а результат отменённого поиска отбрасывается и без него (по версии текста и снятой задаче); сам флаг проверен модульным тестом `ed3_a_search_stays_in_its_scope_and_stops_when_cancelled`.

Каждый новый тест падал хотя бы на одной мутации с сообщением теста.

## Сценарий приёмки этапа 1

`crates/app/tests/application/scenario.rs` запускает каждое действие реестра в каждом месте, где оно доступно, и требует, чтобы оно меняло видимое состояние и отличалось от любого другого. Для 45 действий редактора:

- `State` теста знает выделения, свёрнутые области, панель поиска, колоночный режим, Go to Line, меню вкладки (`EditorTab::state`) и буфер обмена.
- Место «Editor» готовит документ `PROGRAM` (функции в функции, классы, имя `bee` три раза), правку, которую можно повторить (дублирование и undo), текст в буфере обмена, закрытый поиск `bee` с заменой `zz`, свёрнутые области (функция, `if` в ней, класс) и выделение, расширенное один раз. Так каждое действие меняет своё: Collapse — внешнюю функцию, Expand — свёрнутую на строке каретки, Shrink — назад к каретке, Unselect — каретка в конец, Find Next и Previous — разные вхождения, Replace Occurrence и Replace All — одно и все.

Все шесть тестов сценария проходят. Действия, которые начинают работать с последним поиском без открытой панели (Find Next, Replace Occurrence, Replace All), — так и задуманы (`0029`).

## Что изменено за пределами своих файлов

| Файл | Что и почему |
| --- | --- |
| `crates/editor/src/tabs.rs` | Одна строка: регистрация действий; метод `tab_for_action` — вкладка с фокусом, иначе активного документа |
| `crates/editor/src/document.rs` | Грамматика из `core::language_of` и `grammars`, смена грамматики при переименовании, доступ к `Calls` для меню |
| `crates/editor/src/language.rs` | Удалён второй список расширений (`language_of`); модуль шага 6 (подсказки сервера) остался корнем своих подмодулей |
| `crates/core/keymaps/*.toml`, `crates/core/src/keymap/tests.rs` | 37 (macOS) и 40 (Windows и Linux) привязок действий редактора; ожидаемые списки теста |
| `crates/core/src/watcher.rs` | Наблюдатель не сообщает о корне проекта как о файле (`path: ""`). FSEvents сообщает корень, когда в нём что-то создают; тест ядра `pl6_git_…` падал в 3 прогонах из 5 на этой машине. Мутация возврата ловится тем же тестом |
| `crates/app/tests/application/*` | Новый модуль `editor_actions.rs`; `support.rs` — место «Editor» и `State`; ожидания тестов палитры, где действий стало больше, чем строк на экране (`find_action.rs`, `startup.rs`, `search.rs`), меню без подписи — линия между группами (`interface.rs`), исключения и размер перечня (`keymap.rs`) |
| `Cargo.toml`, `Cargo.lock`, `THIRD_PARTY_LICENSES.md` | `tree-sitter-scss-modern =0.2.0`, `unicode-segmentation` (уже в дереве), `regex` (уже в `main` от шага 8) |
| `docs/plans/stage-2/keymap-pending.toml` | 39 записей шага 4 убраны |
| `docs/plans/stage-2/api-guide.md` | Строка точки `menu-item`: меню редактора рисует вкладка |
| `docs/backlog.md` | 8 строк |

`crates/ui` не менялся: меню вкладки открывается по отпусканию кнопки, нажатие окно по-прежнему перехватывает.

## Слияние с main

Дата: 2026-11-26. В ветку влит `main` на `f75f87c`: шаги 6 (LSP, части А и Б: подсказки, автодополнение и сигнатуры в редакторе, модуль `crates/editor/src/language/`) и 8 (поиск, Search Everywhere, Find in Files), решение `0031` (ответы владельца, CI на `cargo-nextest`). Слияние — `git merge main`, без rebase. Отчёты `report-step-6a.md`, `report-step-6b.md`, `report-step-8.md` прочитаны в части, касающейся редактора, раскладки и палитры.

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/editor/src/language.rs` (удалён здесь, изменён в `main`) | Оставлен файл `main` — корень модулей подсказок шага 6, — без второго списка расширений `language_of` и его теста: язык определяет `core::language_of`, грамматику — `grammars.rs` |
| `crates/editor/src/tab.rs` | Подсказки шага 6 (`language::assist`, `language::keys`) стоят на тексте вкладки (`EDITOR_TEXT_ID`), а не на всей вкладке: стрелки, Enter и Tab в полях панели поиска остаются полям |
| `crates/editor/src/{lib,plugin}.rs`, `Cargo.toml`, `locales/en.toml` | Обе стороны: модули, экспорты, вклады манифеста, команды главного потока; `lsp-types` — обычная зависимость (шаг 6) |
| `Cargo.toml` (корень) | `regex = "1.13.2"` уже внёс шаг 8 — моя строка убрана |
| `Cargo.lock` | Взята версия `main`, `cargo metadata --offline` дописал `tree-sitter-scss-modern` и понизил `cc` 1.11.3 → 1.10.0, как до слияния; руками не правился. `THIRD_PARTY_LICENSES.md` — заново `scripts/update-licenses.sh` |
| `crates/core/keymaps/*.toml`, `crates/core/src/keymap/tests.rs` | Привязки шагов 6 и 8, затем мои; ожидаемые списки обеих сторон. Конфликтов и занятых клавиш нет (тесты) |
| `docs/plans/stage-2/keymap-pending.toml` | Версия `main` без 39 записей шага 4: осталось 34 |
| `crates/app/tests/application/{keymap,find_action,startup}.rs` | Исключения без сочетаний обеих сторон (15); проверка размера перечня — не меньше 30; запрос «TRE » — первые две строки (третья теперь зависит от действий редактора); в `startup.rs` — вариант `main` |
| Без конфликта, но упало | `find_action::ar1_the_window_works_without_the_plugin_of_the_interface` и `search::nav6_the_actions_are_the_ones_of_find_action`: действий больше, чем строк на экране, а палитра Find Action прокручивает к первому доступному. Первый ищет действия по запросу, второй сравнивает строки, видные в обеих палитрах, в их порядке |

Проверено после слияния:

| Что | Команда | Результат |
| --- | --- | --- |
| Всё | `sh scripts/ci.sh` | Все шаги прошли; `cargo nextest`: 1135 тестов, 1135 прошли, 3 пропущены |
| Порядок задач | `SEED=7,77,777` для `--test editing` и для `scenario`, `editor_actions`, `interface` приложения | 28/28 и 12/12 при каждом |

## Второе слияние с main (задача 2)

Дата: 2026-11-26. В ветку влит `main` на `fdb3e7b`: шаг 10 (оболочка — окна инструментов с трёх сторон, вкладки и сплиты в `crates/ui/src/editor_area.rs` и `crates/editor/src/tabs.rs`, строка состояния, значки; `docs/decisions/0030`, `report-step-10.md`). Слияние — `git merge main`, без rebase.

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/editor/src/plugin.rs` | Обе ветви обработчика команд: `CLOSE_OTHER_TABS` шага 10 среди команд документа и действия редактора шага 4 |
| `crates/core/keymaps/*.toml`, `crates/core/src/keymap/tests.rs` | Привязки шага 10 (Escape в окне инструмента, размер места, «разделить и перенести»), затем мои; ожидаемые списки обеих сторон. Конфликтов и занятых клавиш нет (тесты) |
| `crates/app/tests/application/support.rs` | Место «Editor» — как в `main` (третий файл в сплите справа), затем подготовка документа шага 4 в левом сплите; помощники обеих сторон (`layout`, `places`, `dialog` и `select`, `editor_state`, `clipboard`); импорт `CLOSE_QUESTION_ID` вместо `KEEP_OPEN_ID` |
| `crates/app/tests/application/keymap.rs` | Исключения без сочетаний обеих сторон — 22; перечень ждущих — не меньше 25 (осталась 31 запись после шагов 4, 6, 8 и 10) |
| `crates/app/tests/application/find_action.rs` | Запрос `test oth` из `main` |
| `Cargo.lock` | Версия `main`, `cargo metadata --offline` дописал `tree-sitter-scss-modern` и понизил `cc` до 1.10.0; руками не правился. `THIRD_PARTY_LICENSES.md` — заново скриптом |
| `crates/editor/src/{tab,tabs}.rs` | Слились сами: у вкладки — `tab_name` для значка (шаг 10). Действия редактора по-прежнему берут вкладку с фокусом (`tab_for_action`), а область сплитов делает её документ активным (`CurrentTab`) |
| Без конфликта, но упало | `scenario::ui4_the_palette_shows_the_actions_of_the_registry` и `scenario::ar1_without_a_plugin_its_actions_are_not_in_the_palette`: в месте без вкладок по запросу «Save» лучшее совпадение (недоступное там) оказалось выше видимых строк. Причина: палитра при открытии прокручивается к первому доступному действию (с 45 действиями редактора оно дальше девяти видимых строк), а при смене запроса `CommandState` gpui-kit прокрутку сохраняет. Метода «прокрутить к началу» у `CommandState` нет, `third_party` закрыт: тесты смотрят список, прокрученный вверх колесом (`found_from_the_top`), строка в backlog |
| Без конфликта, но упало под нагрузкой | `ar4_the_selection_of_a_large_file_extends_without_a_parse_of_its_own` мерил время (меньше 200 мс). При средней загрузке 30 простое движение каретки в этом файле занимает 180–310 мс в отладочной сборке. Тест переписан: разборы считает фабрика парсеров реестра gpui-kit (через неё идёт каждый разбор подсветчика); пока выделение растёт и сжимается, их ноль. Мутация «свой разбор на каждое расширение» теперь ловится, на прежнем тесте по времени она выживала. Из теста поиска на 100 тысяч строк убрано условие по времени нажатия: остались проверки, что поиск идёт в фоне и в нажатии не кончается |

Совместная работа проверена новым модулем `crates/app/tests/application/editor_splits.rs` (два документа в двух сплитах):

| Что | Тест |
| --- | --- |
| Меню правой кнопки открывается во вкладке того сплита, где нажали, во втором сплите его нет; панель поиска открывается в нём же и считает совпадения своего документа | `pl5_the_menu_and_the_find_panel_work_in_every_split` |
| Действия редактора (клавиши и Find Action) действуют на редактор сплита с фокусом, после `ui.next-split` — на другой | `ui3_the_actions_of_the_editor_work_on_the_split_with_the_focus` |
| Строка состояния показывает каретки колоночного режима: «2 carets (4 chars)», после набора — «2 carets» | `ui7_the_status_bar_counts_the_carets_of_the_column_mode` |
| Сценарий приёмки этапа 1 с действиями шагов 4 и 10 | 6 тестов `scenario.rs` |

| Проверка | Команда | Результат |
| --- | --- | --- |
| Всё | `sh scripts/ci.sh` | Все шаги прошли; `cargo nextest`: 1173 теста, 1173 прошли, 3 пропущены |
| Порядок задач | `SEED=11,22,33` для `--test editing` и для `editor_splits`, `editor_actions` и двух тестов палитры | 28/28 и 7/7 при каждом |
| Мутация | Свой разбор на каждое расширение выделения | Поймана новым тестом |

## Что не получилось и что не проверено

- Настоящий системный IME (японский, китайский, панель эмодзи, мёртвые клавиши) — не проверено, композиция проверена вызовами обработчика ввода.
- Настоящие нажатия через ОС — не проверено (разрешения «Универсальный доступ» нет); в окне снимков меню открыто событием мыши изнутри процесса.
- Семья эмодзи (ZWJ) рисуется в редакторе квадратами шрифта (видно на снимках) — шрифт и отрисовка GPUI, текст и позиции верны; строка в backlog.
- «Свернуть всё» в файле с десятками тысяч кандидатов — секунды (`FoldMap::set_folded`, строка backlog шага 5); `third_party` не меняется.
- Linux и Windows — не проверено.
- Замеры — отладочная сборка под нагрузкой; release и тихая машина — не проверено.
- Колоночный режим мышью без Option+Shift, «виртуальное пространство» за концом строки, вхождения словами целиком — backlog.

## Вопросы владельцу

1. Четыре действия без сочетания по умолчанию из-за правила `0026` «наборы не берут клавиши у набора текста»: Start New Line (Shift+Enter), Indent и Unindent (Tab, Shift+Tab). Оставить так (клавиши делают то же как набор, у действий есть меню и Find Action) или разрешить исключение для привязок с условием `editor`?
2. Find Next, Replace Occurrence и Replace All работают и с закрытой панелью — по последнему поиску (у эталона замена — только в панели). Подходит?
3. Clone Caret Above/Below без сочетаний (у эталона — двойной Alt с удержанием и стрелкой); gpui-kit сам ставит на них Cmd+Alt+стрелки, они работают. Внести эти клавиши в набор?
