# Этап 4, шаг 7: таблица, форма и флажки окна инструмента

Дата: 2026-12-05. Ветка `s4-table-form`, начата на `770a075`. Станция «Таблица и форма». Требования: PL-9, AR-4, AR-5, UI-1, UI-2, UI-5, QA-4 (и REL-1). Запись решения — `docs/decisions/0074-table-and-form.md`. Машина: Mac16,8 (M4 Pro); рядом работали другие станции, загрузка (`vm.loadavg`) во время сборок и замеров — 40–100.

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT), одна правка** — `crates/plugin_api/wit/tool-windows.wit`: ячейка-значок. `cell-kind.icon`, `table-cell.icon(cell-icon)`, новая запись `cell-icon { icon: icon, label: label }` (подпись — подсказка и текст для экранного диктора). Задание называет «значок» среди видов ячейки, контракт 0.4.0 (`0070`) давал три вида; без правки WIT значка в ячейке нет. Внутри 0.4.0: строка в `CHANGELOG.md`, справочник. `crates/plugin_api/src/generated.rs` — через `sh scripts/update-plugin-api.sh`. После слияния `main` (там уже генератор и модуль движка станции «Генератор и движок») тем же скриптом перегенерированы привязки движка, мост хоста и `plugin-sdk/webcyclone.d.ts`, а модуль движка пересобран `sh scripts/build-plugin-engine.sh`: его отметка входов содержит SHA-256 WIT контракта (раздел 8).
- **Ядро**:
  - `crates/core/src/call.rs`: вид содержимого окна сравнивается без данных (`tables::Kind`: у `table` есть столбцы); `found_tool_window` отдаёт и вклад. Сообщение `tool-windows.wrong-content` — прежнее для дерева, списка и текста.
  - `crates/core/src/call/tables.rs` (новый): `Calls::table_rows` (отменяемый `Request`, предел команды), `Calls::form` (`Call`), проверки ответов в потоке плагина (`tool-windows.invalid-table`, `tool-windows.invalid-form`, `strings.missing-text`).
  - `crates/ui`: `tool_windows/table.rs`, `form.rs`, `panel/table_view.rs`, `panel/form_view.rs` (новые); `panel.rs` (виды `Table` и `Form`, клавиши, пробел, флажки дерева и списка вместо `Content::Native(NotShown)`), `elements.rs` (`check` узла и строки), `load.rs` (`ready_mut`), `service.rs` (комментарий), `commands` (`execute` — запуск команды с аргументами бегуном окна), `locales/en.toml` (9 строк), экспорт идентификаторов элементов в `lib.rs`.
- **Общие файлы**: `docs/backlog.md` — две строки в конце. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs`, `ci.sh`, `deny.toml` не менялись (пример `examples/table_form` находит cargo сам). В тестах приложения — по строке `mod` в `tests/application/main.rs` и `tests/shell/main.rs`.
- `third_party` не тронут, правки форка не нужны. Новых зависимостей нет.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1. Таблица | Столбцы из вклада: заголовок — текст ресурсов, ширина (своя у вида, если не задана; человек тянет край заголовка), выравнивание по виду (число вправо, флажок и значок по центру), сортируемость, вид ячейки — текст, число, флажок, значок. Строки — страницами по 100 через `Calls::table_rows` вокруг видимых (видимые и экран выше и ниже); ушедшая из виду страница отменяется, ответы прежнего порядка отбрасываются, кадр не ждёт плагин — строка без данных рисуется местом «…». Сортировка — щелчок по заголовку: по возрастанию, по убыванию, порядок плагина. Выделение строки (`selected`), Enter и двойной щелчок (`activated`), флажок в ячейке сразу в окне и событием `checked`. Подписи для экранного диктора: таблица (`Grid`), заголовки, строки с номером и текстом ячеек, ячейки, флажки. Клавиши — действия окна инструмента, как у списка: стрелки, Page Up/Down, Home/End, Enter; пробел — `on_key_down` без привязки. Действия заголовка окна — общие для всех видов (`render_actions`), команда с `element` получает id выделенной строки |
| 2. Форма | Поля из ответа `form` (контракт не даёт полей во вкладе — раздел 7): текст, число, флажок, выбор; подпись, описание, отметка «обязательно», начальное значение, текст в пустом поле, ошибка плагина под полем. Проверки ядра — обязательное, число, `min`, `max`, целое — текстом ядра под полем, пока человек печатает; кнопка неактивна, пока поле не годится. Кнопка и Enter в поле одной строки — команда плагина с аргументами-значениями; Tab ходит по полям; то, что человек изменил и не отправил, остаётся, когда плагин отдаёт форму снова. Противоречивое описание — `tool-windows.invalid-form` в окне |
| 3. Флажки дерева и списка | `tree-node.check` и `list-item.check` (контракт 0.4.0 их объявил): флажок перед значком, щелчок и пробел, событие `checked` с `cell: None` |
| 4. Подпись-сообщение | Ячейка (текст и подпись значка), вариант выбора, ошибка поля — `texts.label`: сообщение ресурсами плагина на языке интерфейса; заголовки столбцов, подписи, описания, текст в пустом поле, кнопка — ключи ресурсов. Ключ формы, которого нет у плагина, — `strings.missing-text` |
| 5. Цвета | Только роли темы, новых ролей не нужно (решение, раздел 5); снимки обеих встроенных тем |
| 6. Проверки | 43 новых теста (раздел 3), таблица на 10 000 и на 1 000 000 строк, замер кадра (раздел 4), снимки (раздел 5), пример `crates/app/examples/table_form` |
| 7. Сценарный тест | Новых действий реестра нет: клавиши таблицы — действия окна инструмента, пробел — без привязки. `scenario.rs` не менялся и проходит |
| 8. Запись решения | `docs/decisions/0074-table-and-form.md` |

## 3. Требования и пункты задания → чем проверено

Команды: `cargo test -p webcyclone-core --lib call::tests::tables`, `cargo test -p webcyclone-ui --lib tool_windows::`, `cargo test -p webcyclone-app --test shell`, `cargo test -p webcyclone-app --test application table_form` — все прошли; полный прогон — раздел 9.

| Требование / пункт | Тест | Мутация продукта → что говорит тест |
| --- | --- | --- |
| PL-9, AR-4: спрошено не больше нужного | `ui table::tests::pl9_only_the_pages_around_the_rows_in_sight_are_asked_for` (миллион строк: у вершины 1 запрос, в середине 2, у конца 1); shell `table::pl9_qa4_a_table_shows_its_columns_and_asks_for_the_rows_in_sight_only` (10 000: один запрос `rows 0 100`, нарисовано меньше 100 строк); shell `table::ar4_scrolling_a_table_asks_for_the_rows_that_come_in_sight` (колесо на ~5000 строк вниз: 1–2 запроса) | экран запаса ×10 → `assertion left == right failed`, в `left` лишние страницы; отрисовка не сообщает видимое → после прокрутки строки не приходят, тест падает с рядами «Loading…» |
| AR-4: страница, ушедшая из виду, отменяется | `ui table::tests::ar4_a_page_that_went_out_of_sight_before_it_came_is_dropped`, `core call::tests::tables::ar4_a_request_for_rows_that_is_dropped_is_cancelled` | без отмены дальних → `left: []` (против номера запроса); без `cancel` в `Started::drop` → вызов кончается пределом, `left: 1` ошибка у плагина против 0 |
| AR-4: страницы вне виду отпускаются | `ui table::tests::ar4_the_pages_out_of_sight_are_let_go` | 20 000 страниц вместо 20 → `… pages are kept` больше 22 |
| PL-9: сортировка, устаревший ответ | `ui table::tests::pl9_sorting_asks_for_the_rows_in_sight_again_and_drops_the_old_order`, shell `table::pl9_a_click_on_a_title_sorts_the_rows` | старые страницы не сброшены → `the old order is gone`, `left: Some("row 0")`; щелчок не сортирует → `left: []`, `right: ["rows 0 100 by size"]` |
| PL-9: `refresh` | `ui table::tests::pl9_a_refresh_shows_the_old_rows_until_the_new_ones_come` | без пометки устаревших → `left: []`, `right: ["0 100"]` |
| PL-9: выделение и клавиши | `ui table::tests::pl9_the_keys_move_the_selection_and_the_plugin_learns_the_id_when_the_row_comes`, shell `table::pl9_ui2_the_keys_move_through_a_table_and_activate_a_row` (End на 10 000 — `selected row-9999`, когда пришла страница) | без события при приходе страницы → `left: []`; Enter не активирует → `left: ["selected row-0", "selected row-1"]` без `activated row-1` |
| PL-9: `select` плагина | `ui table::tests::pl9_the_plugin_selects_a_row_by_its_id_when_it_comes`, shell `table::pl9_the_plugin_selects_a_row_of_a_table` | без прокрутки к строке → `left: None`, `right: Some(500)` |
| PL-9, UI-1: флажок ячейки | `ui table::tests::pl9_a_check_box_is_checked_at_once_and_the_plugin_is_told`, shell `table::pl9_ui1_a_check_box_of_a_table_is_checked_at_once_by_a_click_and_by_space` | флажок не переключается → `left: Some(Checked(CheckChange { element: "row-3", cell: Some("done"), checked: false }))`; пробел не ловится → `left: [false, true]` и в дереве, и в таблице |
| PL-9: флажки дерева и списка | `ui elements::tests::pl9_a_check_box_of_an_element_is_checked_at_once_and_the_plugin_is_told`, shell `views::pl9_ui1_check_boxes_of_tree_nodes_and_list_items` | без переключения → `checked: false` вместо `true`; флажок не рисуется → `sample.tree: none for c`, `left: []` |
| PL-9: ширина столбца | `ui panel::table_view::tests::pl9_a_column_without_a_width_has_one_for_its_kind`, shell `table::pl9_the_user_makes_a_column_wider` (+60 px, левый край на месте, без сортировки) | число без ширины → `left: None`; без фиксации столбцов «остаток» → `the border is under the pointer`, `left: 1172px` |
| UI-2: кнопка заголовка окна-таблицы | shell `table::pl9_ui2_a_button_of_the_title_of_a_table_gets_the_selected_row` (неактивна без выделения, команда получает `row-2`) | выделенная строка не отдаётся → `left: Some(true)` (кнопка неактивна) |
| PL-9: форма, проверки ядра, кнопка | `ui form::tests::pl9_the_core_checks_the_fields_while_the_user_types`, `pl9_the_button_runs_the_command_with_the_values_of_the_fields`, shell `form::pl9_ui1_the_core_checks_the_fields_and_the_button_runs_the_command` (Tab, «At least 1», «Not a whole number», «At most 10000», «Required», неактивная кнопка, Enter и кнопка → `sample.apply pattern=… limit=300 …`) | без проверки целого → `2.5`, `left: None`; целое как `number` → `Number(200.0)` вместо `Integer(200)`; Enter не запускает команду → `left: []`; фокус не в первом поле → `left: None` |
| PL-9: введённое остаётся | `ui form::tests::pl9_what_the_user_changed_stays_when_the_plugin_gives_the_form_again`, shell `form::pl9_what_the_user_typed_stays_when_the_plugin_gives_the_form_again` | без сохранения → `left: Number("50")` (значение плагина); в окне — `the user's`, `left: Some("200")` |
| PL-9: `tool-windows.invalid-form` | `core call::tests::tables::pl9_a_form_that_contradicts_itself_or_its_command_is_refused` (14 случаев), shell `form::pl9_rel1_a_form_that_contradicts_itself_says_why` | без проверки → `called Result::unwrap_err() on an Ok value`; в окне — `left: []`, ошибки нет |
| PL-9: форма, которая годится | `core call::tests::tables::pl9_a_form_whose_fields_fit_its_command_is_shown` | — (положительный тест) |
| REL-1: плагин отвечает мусором | `core call::tests::tables::rel1_a_page_that_is_not_what_was_asked_for_is_an_error_of_the_plugin` (5 случаев, ошибки в учёте плагина), shell `table::rel1_a_table_whose_plugin_answers_garbage_says_why`, `ui table::tests::rel1_a_page_that_cannot_be_loaded_says_why_and_is_asked_again_on_retry` | без `check_page` → `unwrap_err()` на `Ok`; в окне — `left: []`; без сброса отказа при повторе → `left: 0` строк |
| AR-4: плагин не отвечает — окно живо, ввод не ждёт | shell `table::ar4_a_table_whose_plugin_does_not_answer_keeps_the_window_alive`, `form::ar4_a_form_whose_plugin_does_not_answer_keeps_the_window_alive`, приложение `table_form::ar4_rel1_typing_does_not_wait_for_a_table_whose_plugin_never_answers` (набор в редакторе сразу; через 5 с — «The plugin did not answer in time»; форма, чей обработчик паникует, — ошибка в окне, приложение работает) | без предела у `table_rows` → `left: Some("Loading…")` в приложении и падение теста оболочки |
| AR-5: сторонний плагин | приложение `table_form::pl9_ar5_the_table_and_the_form_of_a_third_party_plugin` (`TrustLevel::ThirdParty`: таблица 100 000 строк, клавиши, пробел, форма → команда → новые строки, флажок у плагина) | кнопка не запускает команду → строки прежние, `left: ["TODO 99994, 99,994", …]` |
| PL-9: окно своего вида | `core call::tests::tables::pl9_rows_are_asked_for_only_in_a_window_with_a_table` | сравнение видов выключено → `a tree has no rows` |
| QA-4 | `ui table::tests::qa4_a_cell_is_shown_as_its_column_says`, `qa4_numbers_are_written_in_the_language_of_the_interface`, `form::tests::qa4_a_form_says_what_the_resources_of_the_plugin_say`, `core call::tests::tables::qa4_a_form_names_texts_that_the_plugin_has`, shell `form::pl9_qa4_a_form_shows_its_fields_with_the_texts_of_the_plugin` | ячейка не того вида не пуста → `assertion failed: page.rows[1].cells.iter().all(…Cell::Empty)`; без запятых → `1000`, `left: "1000"`; без описания → `left: None`; без проверки ключей → `unwrap_err()` на `Ok`; подпись значка пуста → `left: "row 0, 0, "` |
| AR-4: длинная подпись режется | `core call::tests::tables::pl9_a_table_gets_the_page_it_asked_for_in_its_order` | без обрезки → `2004 characters` |
| Таблица на 10 000 и 1 000 000 строк | shell `table::ar4_a_table_of_a_million_rows` (End → последняя строка, не больше 3 запросов, меньше 100 строк нарисовано), тесты модели на миллионе; замер — раздел 4 | — |

Мутации запускал скрипт в scratchpad (`mutate.py`): заменить строку продукта, запустить тест, вернуть байты из копии и сверить SHA-256. Модель и ядро — 23 мутации, все 23 роняют свой тест (одна, `KEPT_PAGES`, сначала не роняла: тест сравнивал с той же константой — исправлен на число 22). Уровень окна и приложения — раздел «Мутации окна» ниже.

Мутации окна и приложения — 16 (журналы `mutations-app.log` и перезапуски): 15 роняют свой тест. Две попытки были ошибками самой мутации и перезапущены верными: пробел (`&& false` стоял после вызова переключения, и флажок всё равно переключался) и ширина столбца (код изменился раньше мутации). Мутация «ширина = от левого края ячейки до указателя» тест `pl9_the_user_makes_a_column_wider` не роняет: после фиксации столбцов «остаток» левый край не двигается, и обе формулы дают одно; роняет его снятие фиксации (строка «ширина столбца» в таблице).

## 4. Замер кадра (`--release`, окно без фокуса, `-NSAppSleepDisabled YES`)

`cargo build --release -p webcyclone-app --example table_form`, затем `target/release/examples/table_form measure <work> -NSAppSleepDisabled YES`, три прогона; окно 1440×932, загрузка (`vm.loadavg`, за 1 минуту) 16–31. Кадр — работа главного потока: действие клавиш и `Window::draw` всего окна сразу после него (то, чего ждал бы экран); между кадрами 16 мс, за которые приходят страницы. Плагин отвечает каждой страницей, кроме первой, через 5 мс в своём потоке. После прогонов пример печатает, что окно таблицы показано с 10 000 и 1 000 000 строк и выделена последняя (`Some((1000000, Some("row-999999")))`). Окно не брало фокус: процесс запускается как в тестах (`start`), без `cx.activate`.

| Что (кадров в прогоне) | p50, мс (3 прогона) | p95, мс | худший кадр, мс |
| --- | --- | --- | --- |
| 10 000 строк: кадр без изменений (120) | 1,27–1,30 | 1,39–1,44 | 3,26 |
| 10 000: Down, кадр на нажатие (200) | 1,47–1,54 | 1,59–1,77 | 1,96 |
| 10 000: Page Down (100) — каждый кадр новые строки, страницы догоняют | 1,80–1,83 | 2,03–4,12 | 5,14 |
| 10 000: Home и End по очереди (41) — прыжок через всю таблицу | 1,85–1,86 | 2,00–2,13 | 2,20 |
| 10 000: пробел на флажке (50) | 1,33–1,39 | 1,45–1,70 | 6,94 |
| 1 000 000 строк: кадр без изменений (120) | 1,29–1,42 | 1,39–1,62 | 2,95 |
| 1 000 000: Down (200) | 1,48–1,68 | 1,66–1,93 | 5,33 |
| 1 000 000: Page Down (100) | 1,87–1,92 | 2,01–2,16 | 2,57 |
| 1 000 000: Home и End (41) | 1,78–1,89 | 1,92–2,14 | 2,17 |
| 1 000 000: пробел на флажке (50) | 1,32–1,39 | 1,42–1,66 | 2,92 |
| Форма: символ в поле (100) | 2,12–2,46 | 2,47–4,25 | 7,63 |

Таблица на миллион строк стоит кадру столько же, сколько на 10 000: рисуются видимые строки. Порог кадра 16 мс не превышен ни разу; худшие кадры (5–7 мс) — по одному на прогон, под загрузкой соседних станций. Щелчок по заголовку (сортировка) в замер не вошёл: пример не нажимает мышью; кадр сортировки — сброс страниц и места «…», как кадр End до прихода страницы (по чтению кода, не замерено).

## 5. Снимки

`crates/app/examples/table_form -- pictures <work> <dir> -NSAppSleepDisabled YES` (кадр рендера `Window::render_to_image`, окно не брало фокус): `docs/plans/stage-4/evidence/step-7-table-form-{light,dark}.png` — таблица (флажки, число вправо, значки состояния с подписью ресурсов, выделенная строка, флажок по пробелу), форма (обязательное поле, описание, ошибка плагина «No row has XXX in its name», ошибка ядра «At least 1», неактивная кнопка, флажок, выбор), дерево с флажками; `step-7-table-waits-{light,dark}.png` — End на миллионе строк, страницы конца ещё не пришли (ответ плагина задержан на 30 с): строки — места «…», выделение на последней.

## 6. Новые зависимости

Нет. `cargo deny check` — раздел 9.

## 7. Что не сделано, не проверено, отличия от задания

- **Поля формы «из вклада»** (задание, пункт 2) контракт 0.4.0 не даёт: `content-kind.form` без данных, поля — ответ `form` (`0070`). Оставлено так, правку WIT ради этого не делал.
- **`select` строки, чья страница не у ядра**, выделяет её, только когда страница придёт (например, человек прокрутил к ней): ядро не знает, где строка с этим id. Переход к далёкой строке — вопрос 2.
- Нет перестановки столбцов, горизонтальной прокрутки (что не влезло справа, обрезается), сортировки с клавиатуры, ширины по содержимому; ширины, выбранные человеком, не сохраняются между запусками — backlog.
- Имя плагина в диалогах подтверждения и списке (строка шага 7 в `0070`) — не сделано: диалоги по заданию — станции «Службы плагинов».
- На настоящем экране (с фокусом) окно не открывалось: снимки и замеры — кадры рендера окна без фокуса. Экранный диктор (VoiceOver) не включался: подписи проверены через дерево доступности GPUI в тестах.
- Точность прокрутки миллиона строк: смещение списка GPUI — `f32` (на высоте 24 млн пикселей шаг 2 px); строки на месте (номера считаются в `f64`), не проверено глазами на настоящем экране.
- Windows и Linux — не проверено.

## 8. Что нужно следующим шагам

- Шаг 11 (окно Plugins): окно — встроенный плагин с `content-kind.table`; столбцы с `icon` (состояние) и `number` (вызовы, время, память); `select` строки по id работает для строк в пришедших страницах.
- Станции «Службы плагинов» и «Плагины в редакторе»: если их ветки меняют WIT, после слияния нужен тот же круг — `sh scripts/update-plugin-api.sh`, `sh scripts/build-plugin-engine.sh`, `--check`.
- Хост (шаг 3 и дальше): `table-rows` и `form` стороннего плагина идут через тот же `Calls`, проверки ответа уже в ядре.

## 9. CI, слияние

| Прогон | Дерево | Итог |
| --- | --- | --- |
| 1 | ветка до слияния (коммит `93a9894`) | `2190 tests run: 2190 passed, 10 skipped`, `ci.sh: all steps passed` (тесты 410 с) |
| 2 | после `git merge main` (`ca2dcbb`, станция «Генератор и движок»), `sh scripts/update-plugin-api.sh` и `sh scripts/build-plugin-engine.sh` (коммит `812dd75`) | `2219 tests run: 2219 passed (1 slow), 10 skipped`, шаг «engine module of the plugins» — `plugin-engine.wasm is built from its sources: 5047a17f…`, `ci.sh: all steps passed`. Медленный — `interface::ui4_no_menu_has_an_item_that_is_not_an_action_1` (69 с, прошёл; под загрузкой) |

Слияние `main` прошло без конфликтов (`docs/backlog.md` слился сам). Из-за ячейки-значка перегенерированы `crates/plugin_engine/src/generated.rs`, `crates/plugin_host/src/generated.rs`, `plugin-sdk/webcyclone.d.ts` (`CellIcon`, случай `icon` у `TableCell`) и пересобран `crates/plugin_host/engine/plugin-engine.wasm` (1 706 785 → 1 708 537 байт; отметка входов — новые SHA-256 `tool-windows.wit`, `generated.rs` движка и модуля). `cargo deny check` — в обоих прогонах (`dependency policy`) прошёл. Нестабильных тестов из backlog в этих прогонах не падало. `scripts/ci.sh --benchmark` не запускался (по правилам этапа).

Своих процессов после прогонов нет (`ps` по имени примера и `target/` этой рабочей копии); каждый запуск примера кончался сам (`DONE`).

## 10. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Ячейка-значок добавлена в контракт 0.4.0 (`cell-kind.icon`, `cell-icon` с обязательной подписью) по заданию шага; это правка WIT после принятия `0070` и пересборка модуля движка | Принять: окну Plugins нужен значок состояния, подпись — для экранного диктора |
| 2 | `tool-windows.select` для строки, чья страница не у ядра, ждёт её страницу. Нужен ли плагину переход к далёкой строке (функция с номером строки, или номер строки в ответе) | Отложить до заказчика (окно Plugins короче страницы); строка в backlog |
| 3 | Таблица — свой слой на `uniform_list`, а не `DataTable` gpui-kit (решение, раздел 1): нет перестановки столбцов и горизонтальной прокрутки | Принять; backlog |
