# Этап R, станция R3 «Редактор»: вкладки, документ ядра, подсветка, номера строк, IME и undo на Rune (RU-5)

Дата: 2026-12-22. Ветка `r3-editor`, worktree `webcyclone.worktrees/r3-editor`, начата от `main`, в неё влита `rune` (R0). Решение — `docs/decisions/0158-rune-editor.md`.

## 1. Итог

- **Вкладки в центральном острове** (`crates/ui/src/editor/`): открыть файл командой `editor.open-file` (тот же id и параметры, что в `main`; место — `line`, `character`, `end-line`, `end-character`), второй раз — та же вкладка в фронт с выделенным местом; закрыть кнопкой «×» или `editor.close-tab`; `*` перед именем у изменённой, значение «modified» для чтения с экрана; `ui.next-tab`, `ui.previous-tab`.
- **Правка и сохранение через слой документов ядра**: текст вкладки — `TextEdit` Rune, хранилище документов получает снимок каждой версии, плагины слышат `opened`, `changed`, `saved`, `closed`, `selection-changed`; `documents.apply` — все или ничего, один шаг undo, `documents.stale` и `documents.busy` как в `main`; `documents.save` и `editor.save`/`save-all` пишут через `disk::write_again` ядра с кодировкой, BOM и переводами строк файла, не поверх чужого изменения.
- **Внешние изменения файла**: без изменений во вкладке — текст диска приходит построчной заменой (undo её отменяет), с изменениями — полоса «Keep Mine / Take from the Disk», удалённый файл — вкладка с изменениями; файл проекта, ставший ссылкой наружу, не читается снова (находка A-3 ревью A, перенесена из `main`).
- **Undo/redo, выделение, буфер обмена, IME** — поле Rune; команды `editor.undo`, `redo`, `select-all`, `copy`, `cut`, `paste` делают то же.
- **Подсветка** лексерами Rune по языку документа ядра, цвета тёмной темы `0139`; **номера строк** — свои, виртуализованные; **строка каретки** — своя полоса под текстом; шрифт JetBrains Mono NL 13.
- **Основа выбрана замером** (решение, раздел 1): `CodeEditor` rune-kit без его поля номеров и без его строки каретки — свои номера (`virtual_rows`) и своя полоса строки каретки; номера и строка каретки rune-kit строят план строк всего документа на каждое нажатие. Окно WebCyclone: 10 тысяч строк — открытие 22–29 мс, ввод p50 0,5 мс; **100 тысяч — открытие 187–310 мс, ввод p50 3,1 мс, p99 7,0 мс в прогоне без пиков нагрузки (пороги `0034` выполнены), 24,7 мс под нагрузкой 105**; 200 тысяч — открытие 0,4–0,9 с, ввод p50 5,7 мс, p99 около 16 мс (вопрос владельцу 1).
- Completion, hover и сигнатуры LSP — **не сделаны**, пункт следующего этапа (раздел 9).

## 2. Что сделано, по файлам

| Где | Что |
| --- | --- |
| `crates/ui/src/editor/mod.rs` | `Editor` (вкладки, вкладка в фронте, вопрос перед закрытием), `poll` (запросы ядра, записи и взгляды на диск с потоков ядра, новая версия документа раз в кадр), сохранение, внешние изменения, команды плагина `editor`, `ui.next-tab`/`ui.previous-tab`, сцены |
| `plugin.rs` | Плагин `editor`: манифест (команды и настройка `main`), обработчик (`editor.open-file` читает файл на потоке ядра), сторона слоя документов |
| `requests.rs` | Канал ядро → окно: `Select`, `Open`, `Edit`, `Save`, `Command`; `WindowEditors` (`Editors` ядра) |
| `tab.rs` | Документ вкладки: версия, снимок, сохранённый текст, формат файла, что известно о файле, конфликт, число строк и строка каретки приращением; правки плагина одним шагом undo |
| `text.rs` | Снимок версии (`TextSnapshot`), позиции контракта (UTF-16) словами по 8 байт, разница двух версий, построчная замена при чтении с диска |
| `on_disk.rs` | Взгляд на файл вкладки на потоке ядра (`disk::now`) и проверка ссылки наружу проекта |
| `code.rs` | Язык документа → лексер Rune; цвета кода тёмной темы `0139` |
| `view.rs` | Полоса вкладок, полоса вопроса/конфликта/удалённого/незаписанного файла, код: `CodeEditor` без поля номеров и строки каретки + свои номера (`virtual_rows`) и полоса строки каретки в окне прокрутки обеих осей |
| `sample.rs` | Сцены `r3-editor`, `r3-editor-dark`, `r3-10k`, `r3-200k`; генератор TypeScript бенчмарка `main` |
| `crates/ui/src/project.rs` (файл R0) | Короткая правка: регистрация плагина `editor`, его сторона слоя документов вместо `editor::editors()`, поле `Project::editor` (канал запросов) |
| `crates/ui/locales/en.toml` | Раздел `[editor]`: тексты `main` (команды, полосы, вопрос) и свои |
| `crates/ui/examples/editor_bases.rs`, `editor_window.rs`, `crates/ui/Cargo.toml` | Замеры основ и окна (решение, раздел 1); второй пример требует признак `testing` |
| `crates/ui/tests/golden/r3-*.txt` | Эталоны дерева доступности вкладок и редактора |
| `crates/app/tests/scenarios/r3-*.json`, `.flags`, `crates/app/tests/golden/scenario-r3-*.txt` | Сквозные сценарии и их эталоны |
| `scripts/benchmark/r3.txt`, `r3-typing.json`, `r3-scroll.json` | Пороги headless-бенчмарка и его сценарии |
| `docs/plans/stage-r/evidence/r3-editor.png`, `r3-editor-dark.png` | Снимки `--snap` обеих тем |

## 3. Числа

Полностью — в решении `0158`, раздел 1: основы рядом (пример `editor_bases`), окно WebCyclone (пример `editor_window`), профиль программы. Коротко (release, без окна, load average 20–150 от соседних станций — p99 и открытие ненадёжны):

| Файл | Открытие | Ввод p50 / p99 | Прокрутка p50 / p99 | `0034` |
| --- | --- | --- | --- | --- |
| 10 000 строк | 22–29 мс | 0,5–0,6 / 1,1–17,5 мс | 0,4 / 0,6–16 мс | да (p99 17,5 — в прогоне при нагрузке 105) |
| 100 000 строк | 187–310 мс | 3,1–3,2 / 7,0–24,7 мс | 0,7–0,8 / 2,5–16 мс | во втором прогоне да, в первом нет |
| 200 000 строк | 381–896 мс | 5,7 / 15,6–15,7 мс | 1,8–2,3 / 3,8–12 мс | порога нет; 8 мс p99 не держится |

До своей строки каретки (строка каретки rune-kit) на 100 тысячах было 1,4–2,0 с и 12 / 45 мс — решение, 1.2.

Headless-бенчмарк `scripts/benchmark.sh` (кадр процессора по отчёту Rune, сцены на проекте-образце) держит `scripts/benchmark/r3.txt`: `r3-10k` — первый кадр ≤ 300 мс (порог открытия `0034`), кадров в движении в покое ≤ 3, CPU кадра p95 при вводе и при прокрутке ≤ 16,7 мс; `r3-200k` — первый кадр ≤ 1,5 с как защита от регресса (в прогоне `ci.sh` — 367 мс). Сцены 100 тысяч строк в бенчмарке нет (бриф просил 10 и 200 тысяч); её числа — пример `editor_window`.

## 4. Тесты и мутации

Тесты на `rune::Runtime` без окна, ядро на временном проекте (`webcyclone_ui::testing`); у каждого — требование `main` и `ru5_`.

| Тест | Что держит |
| --- | --- |
| `editor::tests::ru5_ui3_open_file_opens_a_tab_once_and_selects_the_place` | `editor.open-file`: вкладка с текстом файла, фокус в поле, вторая команда — та же вкладка, место выделено; полоса строки каретки на строке каретки |
| `ru5_pl6_ed5_a_deleted_file_stays_as_changes_and_an_own_write_is_no_question` | Удалённый файл — вкладка с изменениями и полосой, Save пишет его снова; своя запись — не вопрос |
| `ru5_ed5_typing_makes_versions_and_save_keeps_the_format_of_the_file` | Набор — новая версия документа с текстом для плагинов, `is_modified` в хранилище, «modified» во вкладке; Save пишет BOM и CRLF файла, пометка уходит |
| `ru5_undo_and_redo_of_the_field_are_versions_of_the_document` | `⌘Z` поля — версия документа; отмена до текста диска снимает пометку; `editor.redo` |
| `ru5_pl7_a_composition_is_not_in_the_document_until_it_is_committed` | Набор методом ввода (кириллица) не в документе до конца; `documents.apply` во время него — `documents.busy`; после — версия |
| `ru5_pl7_edits_of_a_plugin_are_one_step_of_undo` | `documents.apply` в открытом документе — новая версия, один шаг undo; другая версия — `documents.stale` |
| `ru5_ed5_a_file_changed_on_the_disk_comes_in_or_is_asked_about` | Внешнее изменение: без правок — текст диска; с правками — полоса, Take from the Disk |
| `ru5_ed5_closing_a_tab_with_changes_saves_it_or_asks` | Закрытие с `editor.autosave` — запись и закрытие; без — вопрос, Do Not Save оставляет файл |
| `ru5_ui3_next_and_previous_tab_go_round` | `ui.next-tab`, `ui.previous-tab` по кругу |
| `ru5_pl6_listeners_hear_the_documents_open_change_save_and_close` | Встроенный плагин-слушатель слышит `opened`, `changed` с правкой, `saved`, `closed` |
| `ru5_the_tree_of_an_open_file` | Эталоны `r3-tabs`, `r3-editors-typed`: вкладка, кнопка, поле кода с текстом для чтения с экрана |
| `editor::text::tests::ru5_pl7_positions_are_the_ones_of_the_contract` | Позиции и смещения — те же, что `positions` контракта, на тексте не ASCII |
| `ru5_pl6_a_change_is_the_edit_between_the_common_start_and_end` | Правка между версиями, от начала и от известной строки; приращение строк |
| `ru5_ed5_the_edits_of_a_reload_make_the_text_of_the_disk_by_lines` | Построчная замена при чтении с диска (перенос теста `main`) |
| `editor::code::tests::ru5_ed1_the_lexer_follows_from_the_language_of_the_file` | Язык файла → лексер Rune, Rune его знает (перенос `ed1_the_grammar_follows…`) |
| `ru5_ui12_the_dark_code_has_the_colors_of_the_list` | Цвета `0139` по видам токенов, виды текста — цветом текста (перенос `ui12_the_highlighter_has_the_styles_of_the_list`) |
| `editor::on_disk::tests::ru5_pl14_ed5_a_file_that_became_a_link_out_of_the_project_is_not_read_again` | Перенос теста `main` (находка A-3) |
| `crates/app/tests/scenarios` — `r3-type`, `r3-undo`, `r3-close` | Программа на проекте-образце: набор (текст и «modified»), `⌘Z`, закрытие вкладки — эталоны дерева |



### 4.1. Мутации

Скрипт: копия файла, правка в одном месте, `cargo test -p webcyclone-ui --features testing <тест>`, возврат из копии и `touch`. Сценарии — `cargo test -p webcyclone-app --test scenarios`.

| № | Где | Мутация | Тест | Итог |
| --- | --- | --- | --- | --- |
| M1 | `mod.rs`, `select` | место `editor.open-file` не выделяется | `ru5_ui3_open_file…` | убита |
| M2 | `mod.rs`, `bring_to_front` | поле вкладки в фронте без фокуса | `ru5_ui3_open_file…` | убита |
| M3 | `tab.rs`, `bytes` | запись с `\n` вместо перевода строк файла | `ru5_ed5_typing…` | убита |
| M4 | `tab.rs`, `follow` | новая версия не кладётся в хранилище | `ru5_ed5_typing…` | убита |
| M5 | `view.rs` | вкладка без значения «modified» | `ru5_ed5_typing…` | убита |
| M6 | `tab.rs`, `written` | записанный текст не становится сохранённым | `ru5_ed5_typing…` | убита |
| M7 | `mod.rs`, `text_action` | `editor.redo` отменяет | `ru5_undo_and_redo…` | убита |
| M8 | `tab.rs`, `is_modified` | вкладка всегда с изменениями | `ru5_undo_and_redo…` | убита |
| M9 | `mod.rs`, `edit` | правки плагина во время набора методом ввода | `ru5_pl7_a_composition…` | убита |
| M10 | `tab.rs`, `apply` | правки плагина — шаг undo на каждую | `ru5_pl7_edits_of_a_plugin…` | убита |
| M11 | `mod.rs`, `edit` | окно не сверяет версию | `ru5_pl7_edits_of_a_plugin…` | сначала выжила: ядро сверяет версию раньше окна; тест дополнен — человек напечатал между проверкой ядра и `poll` окна (`rt.update`); убита |
| M12 | `mod.rs`, `disk_news` | вкладка без изменений не берёт текст диска | `ru5_ed5_a_file_changed…` | убита |
| M13 | `mod.rs`, `reload` | Take from the Disk не берёт текст | `ru5_ed5_a_file_changed…` | убита |
| M14 | `mod.rs`, `ask_to_close` | условие `editor.autosave` наоборот | `ru5_ed5_closing…` | убита |
| M15 | `mod.rs`, `answer_close` | Do Not Save не закрывает | `ru5_ed5_closing…` | убита |
| M16 | `mod.rs`, `run` | `ui.previous-tab` идёт вперёд | `ru5_ui3_next_and_previous…` | убита |
| M17 | `mod.rs`, `close` | нет события `closed` | `ru5_pl6_listeners…` | убита |
| M18 | `mod.rs`, `written_tab` | нет события `saved` | `ru5_pl6_listeners…` | убита |
| M19 | `view.rs` | подпись кнопки закрытия — имя файла | `ru5_the_tree…` (эталон) | убита |
| M20 | `view.rs` | нет `*` у изменённой вкладки | `ru5_the_tree…` (эталон) | убита |
| M21 | `text.rs`, `position` | символы вместо единиц UTF-16 | `ru5_pl7_positions…` | убита |
| M22 | `text.rs`, `change` | приращение строк без удалённых | `ru5_pl6_a_change…` | убита |
| M23 | `text.rs`, `line_near` | счёт строк назад от якоря неверен | `ru5_pl6_a_change…` | убита |
| M24 | `text.rs`, `line_edits` | замена с места правки, а не с начала строки | `ru5_ed5_the_edits_of_a_reload…` | сначала выжила (во всех случаях теста правка начиналась с начала строки); добавлен случай правки посреди строки; убита |
| M25 | `code.rs`, `lexer_of` | `typescriptreact` — лексер TypeScript | `ru5_ed1…` | убита |
| M26 | `code.rs`, `syntax_theme` | без цветов `0139` | `ru5_ui12…` | убита |
| M27 | `code.rs`, `syntax_theme` | виды текста — цвета rune-kit | `ru5_ui12…` | убита |
| M28 | `on_disk.rs`, `leads_out` | ссылка наружу читается | `ru5_pl14_ed5_…link_out…` | убита |
| M29 | `mod.rs`, `learn` | удалённый файл не замечен | `ru5_pl6_ed5_a_deleted…` | убита |
| M30 | `view.rs`, `code` | полоса каретки всегда на первой строке | `ru5_ui3_open_file…` | убита |
| M31 | `mod.rs`, `disk_news` | без защиты от своей записи, которую наблюдатель увидел раньше окна | `ru5_pl6_ed5_a_deleted…` | **выжила**: окно узнаёт о конце записи раньше наблюдателя (у него пауза 50 мс), и к его вопросу вкладка уже знает новый файл; гонку тест без окна не воспроизводит. Защита оставлена: её случай — занятая машина |
| M32 | `view.rs` | `on_change` поля ничего не говорит | сценарий `r3-type` | **выжила**: о наборе говорит и `on_input_selection` (каретка движется) — два обработчика страхуют друг друга; общее место — M33 |
| M33 | `mod.rs`, `Editor::touched` | о правке поля никто не узнаёт | сценарий `r3-type` | убита |

Сценарии `r3-undo` и `r3-close` своих мутаций не имеют: их пути (отмена поля, закрытие кнопкой) держат M8 и M15.

**Отказ системы во время мутаций.** На M12–M14 запись в `crates/ui/src/editor/mod.rs` и в `target` получила «Operation not permitted»: две мутации (M13, M14) остались в файле. Прогон остановлен, обе сняты обратной заменой, все 27 мест проверены скриптом (старый текст — ровно раз, нового нет), M13 и M14 прогнаны снова. Средства защиты машины не обходились.

## 5. Сцены, сценарии, эталоны, снимки

- Сцены: `r3-editor`, `r3-editor-dark` (файл `src/greet.ts` проекта-образца в фронте, фокус в поле), `r3-10k`, `r3-200k` (TypeScript генератора в памяти).
- Сценарии `--script` (на сцене `r3-editor`): `r3-type` — набор «// привет⏎», в конце текст и «modified»; `r3-undo` — набор и `⌘Z`, в конце исходный текст без пометки; `r3-close` — «×», в конце «No file is open».
- Снимки (свидетельства, не эталон): `docs/plans/stage-r/evidence/r3-editor.png` (светлая), `r3-editor-dark.png` (тёмная, цвета `0139`).

## 6. Прогоны

Машина весь день под нагрузкой соседних станций (load average 20–150).

| Прогон | Итог |
| --- | --- |
| `cargo test -p webcyclone-ui --features testing` | 28 тестов, все прошли (из них 17 тестов `ru5_` модуля редактора) |
| `cargo test -p webcyclone-app --test scenarios` | прошёл: `r0-window`, `r0-window-dark`, `r3-close`, `r3-type`, `r3-undo` |
| `cargo test -p webcyclone-app --test policy` | 42 прошли (RU-1, архитектура, строки QA-4, коды ошибок, лицензии) |
| `cargo clippy -p webcyclone-ui --features testing --all-targets -- -D warnings` | чисто |
| `CARGO_INCREMENTAL=0 sh scripts/ci.sh` (копия с `--no-fail-fast` у nextest), прогон 1 | шаги до «tests» прошли; «tests»: 1 627 из 1 629, упали `webcyclone-core` `user_path::tests::rel1_a_shell_that_does_not_say_its_path_leaves_the_one_of_the_application` (13 с) и `rust_build::tests::ag13_rel1_the_watchdog_stops_the_builds_without_end_and_the_next_build_passes` (33 с); отдельно оба прошли за 0,9 и 0,3 с |
| прогон 2 | «tests»: 1 628 из 1 629, упал `webcyclone-plugin-host::recording` `fallback::ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not` (мягкий предел по времени); отдельно прошёл |
| прогон 3 | «tests»: 1 628 из 1 629, упал `webcyclone-plugin-host::examples` `port::ag12_the_task_names_the_recordings_and_the_handlers_none_calls` (`call.cancelled`); отдельно прошёл |
| копия `ci.sh` без строки шага «tests» | **все остальные шаги прошли** (`ci.sh: all steps passed`): формат, clippy, «no warnings», модуль конвертера TypeScript, тесты документации, `cargo deny`, лицензии, модули движка, Rust и грамматик, сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1), headless-бенчмарк |

Каждый из трёх прогонов «tests» упал на одном тесте ядра или хоста плагинов, каждый раз другом; это не тесты поверхности R3 (R3 не трогал `crates/core` и `crates/plugin_host`), все три — про время, все проходят отдельно. Ни один прогон шага «tests» целиком зелёным не был — это сказано как есть. Копии `ci.sh` удалены.

Headless-бенчмарк этого прогона (`scripts/benchmark/r3.txt`):

| Сцена | Число | Значение | Предел |
| --- | --- | --- | --- |
| `r3-10k` | первый кадр | 34,9 мс | 300 |
| `r3-10k` | кадров в движении в покое | 1 | 3 |
| `r3-10k` + `r3-typing.json` | CPU кадра p95 | 2,1 мс | 16,7 |
| `r3-10k` + `r3-scroll.json` | CPU кадра p95 | 1,4 мс | 16,7 |
| `r3-200k` | первый кадр | 367 мс | 1 500 |

## 7. Тесты `main` поверхности R3

В `main` их 332 (`crates/editor` — 214, `crates/app/tests/application/{documents,editor_actions,editor_font,editor_splits,splits,plugin_grammar,diff}.rs` — 59, редакторные части `crates/app/tests/lsp` — 54). Все на GPUI: перенос — это тест того же поведения на Rune, где поведение есть.

| Тесты `main` | Перенесено | Не перенесено и почему |
| --- | --- | --- |
| `crates/editor/src/grammars.rs` (2) | `ed1_the_grammar_follows…` → `ru5_ed1_the_lexer_follows…` | `ed1_the_grammars_are_registered_once`: регистрации грамматик gpui-kit нет |
| `crates/ui/src/themes/syntax.rs` (UI-12) | `ui12_the_highlighter_has_the_styles_of_the_list` → `ru5_ui12_…` | — |
| `crates/editor/src/disk_news.rs` (2) | оба: `ru5_ed5_the_edits_of_a_reload…`, `ru5_pl14_ed5_…link_out…` | — |
| `crates/editor/tests/documents/positions.rs` (4) | `pl7_edits_are_refused_while_an_input_method_composes`, `ed7_the_end_of_a_composition…` → `ru5_pl7_a_composition…`; позиции UTF-16 → `ru5_pl7_positions…` | `ed7_positions_after_a_pasted_carriage_return…`: вставка `\r` в поле Rune не проверена (раздел 9) |
| `documents/apply.rs` (5) | `pl7_nothing_is_changed_when_a_version_is_another_one`, один шаг undo → `ru5_pl7_edits_of_a_plugin…` | undo правок файлов на диске вместе с открытыми, «правки без изменений», «никто не ждёт» — следующий этап (undo диска не сделан) |
| `documents/disk.rs` (9) | чтение с диска с кареткой и undo, вопрос при правках → `ru5_ed5_a_file_changed…`; удалённый файл и «своя запись — не внешнее изменение» → `ru5_pl6_ed5_a_deleted…` | переименования (3), файл под двумя именами, повторный вопрос диска |
| `documents/files.rs` (5) | CRLF и BOM → `ru5_ed5_typing…`; место и абсолютный путь — место перенесено | не текстовый файл; ключ контекста языка (R4 строит ключи — `Editor::focused_language`); кодировка в строке состояния (R1) |
| `documents/autosave.rs` (9) | запись при закрытии, вопрос без autosave → `ru5_ed5_closing…` | запись при уходе со вкладки (поведение есть, теста нет), при потере фокуса окном (не сделано), конфликт и autosave, вопрос при незаписываемом файле, выход из программы (следующий этап) |
| `documents/writes.rs` (8), `documents/refused.rs` (11) | — | запись поверх изменения, которое наблюдатель не сказал (проверка `disk::now` перед заменой есть, теста нет); отказы системы (`0047`, `0114`): полоса и карточка есть, повторы по таймеру, Copy Text, вопросы с потерей — нет |
| `documents/{big,editorconfig,languages,grammar,plugins}.rs` | большой файл — замеры решения 1 вместо теста | `.editorconfig` (ядро читает, вкладка берёт отступ — без теста), языки и грамматики плагинов (сторонние плагины — следующий этап) |
| `crates/app/tests/application/documents.rs` (9) | `ed5_save_writes_the_text_of_the_document` → `ru5_ed5_typing…` | выход из программы с вопросами (окно выхода — следующий этап, R6) |
| `crates/editor/src/tabs.rs` (3) | — | `pl7_the_edits_that_take_a_change_back…` (undo диска), строка состояния (R1) |
| `crates/editor/tests/editing/*` (28), `src/{actions,find,folding,go_to_line,lines,selection,rope}.rs` (37) | — | действия `0029` (поиск и замена, сворачивание, строки, Go to Line, расширение выделения, многокаретка в меню): только то, что поле Rune делает само; команды — следующий этап |
| `crates/editor/tests/fork/*` (55) | — | тесты форка gpui-kit (`0020`, `0023`): разбор в фоне, кандидаты сворачивания, список автодополнения — у Rune своя основа |
| `src/{changes,history/*,language/*,plugin_grammar_tests,plugin_languages}.rs` (39), `application/{diff,editor_actions,editor_font,editor_splits,splits,plugin_grammar}.rs` (50), `lsp/{editor,marks,places,navigation,on_disk}.rs` (54) | — | метки изменений git, история и навигация, LSP (completion, hover, сигнатуры, переходы, метки), дифф, шрифт (`0141`), разделения, грамматики плагинов — следующий этап (раздел 9) |

## 8. Швы для других станций

- **Открыть файл на строке** (R2 Project, R4 палитры, R5 пути терминала): команда `editor.open-file` через реестр, `project.runner.execute_by_person("editor.open-file".into(), vec![Argument::new("path", путь), Argument::new("line", строка), …])`; строки и символы — с нуля, как в `text.wit`; путь — относительно корня или абсолютный. Константы — `webcyclone_ui::editor::plugin::{OPEN_FILE, PATH, LINE, CHARACTER, END_LINE, END_CHARACTER}`.
- **Ключи контекста** (R4): `Editor::focused_language()` — язык документа в фронте, пока его поле в фокусе; R4 ставит по нему `editor` и `editor-language`. Клавиши, которые поле Rune не берёт (`⌘S`, `⌘W`…), приходят в `window::on_key` → раскладка R4 → команды `editor.*` этого плагина. До слияния с R4 `⌘S` в окне ветки `r3-editor` ничего не делает — команда работает.
- **`crates/ui/src/project.rs`** (файл R0): правка в одном месте — регистрация плагина `editor` и поле `Project::editor`; подпись шва `editor::editors()` заменена на `editor::plugin(paths) -> EditorPlugin`.

## 9. Что не сделано и что не проверено

- **Пороги `0034` под нагрузкой**: на 100 тысячах строк выполнены в одном прогоне из двух (второй — при load average 105: открытие 310 мс, p99 24,7 мс); на 200 тысячах ввод p99 около 16 мс. Тихого прогона на машине не было.
- **Completion, hover, сигнатуры LSP** — не сделаны: основа съела время станции; встроенный плагин `lsp` получает документы и их правки (события есть), окна списка и подсказок — следующий этап.
- Разделения (`ui.split-and-move-*`), действия `0029` кроме undo/redo/выделения/буфера, поиск и замена в файле, сворачивание, Go to Line, навигация и история, метки изменений git, inline blame (`0146`), дифф, грамматики плагинов, настройки шрифта (`0141`) — следующий этап.
- Undo правок `documents.apply` в файлах на диске (не открытых) вместе с открытыми — не сделано: правка открытых — один шаг, диск — без отмены.
- Запись при потере фокуса окном (ED-5) — не сделана; при уходе со вкладки и при закрытии — сделана.
- Отказы записи (`0047`, `0114`): полоса и карточка есть, повтор по таймеру, Copy Text и вопросы «потеря изменений» — нет.
- Переименование открытого файла на диске — вкладка его не видит (как удаление и новый файл не связываются).
- Не проверено, остаётся ли прокрутка вкладки при переключении на другую и обратно (у каждой вкладки своё окно прокрутки; при закрытии и новом открытии файла место не помнится — в `main` это история мест, следующий этап).
- **Только в настоящем окне** (headless не показывает) — **не проверено**: настоящий метод ввода macOS (кириллица и японский через `NSTextInputClient`; headless проверен `Ime::Preedit`/`Commit`), системный буфер обмена (`⌘C`/`⌘V` с другими программами), перетаскивание текста и файла из Finder. Снимков `screencapture` нет: настоящее окно в этой сессии не открывалось.
- Сценарии не проверяют `⌘S`/`⌘W` клавишами: раскладка — R4.
- Вставка текста с `\r` (`⌘V` поля Rune): попадает ли `\r` в документ — не проверено; документ ядра держит только `\n`, а позиции редактора считают строки по `\n` (команда `editor.paste` заменяет `\r\n`).
- Числа сняты на перегруженной машине; тихого прогона не было.

## 10. Вопросы владельцу

1. **Большие файлы.** Редактор на Rune держит пороги `0034` на 10 и 100 тысячах строк (во втором прогоне: открытие 187 мс, ввод p99 7,0 мс), а на 200 тысячах ввод p50 5,7 мс, p99 около 16 мс. Остаток — в rune-kit и поле Rune: спаны цветов всего документа и копия с хэшем всего текста поля на каждое построение вида. Варианты: (а) замечание к Rune — спаны видимой части, снимок поля без копии (рекомендую; pull request Rune не принимает, нужен issue); (б) своё «окно» текста вокруг видимых строк — каретка, выделение, undo и IME уже не Rune, много работы и риска; (в) принять 16 мс p99 для файлов больше 100 тысяч строк. В `ci.sh` держится сцена 10 тысяч строк и защита открытия 200 тысяч от регресса.
2. **Цвета кода.** У rune-kit 17 видов токенов: логические значения и константы — цвет числа (в `0139` — ключевое слово и `#c77dbb` курсивом), теги — цвет ключевого слова (было `#d5b778`), комментарий документации — обычный. Светлая тема — цвета rune-kit (в `main` — gpui-kit). Принять, или вести свои правила поверх лексеров (тогда свой подсветчик и своя инкрементальность)?
3. **Вопрос перед закрытием** при выключенном `editor.autosave` — полоса во вкладке (Save / Do Not Save / Cancel), а не модальный диалог `main`: окна вопросов — следующий этап. Оставить так до него?
