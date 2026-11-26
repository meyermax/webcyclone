# Этап 2, шаг 10: оболочка

Дата: 2026-11-26. Ветка `s2-shell`. Машина: macOS 26.2, Apple M4 Pro, Rust 1.100.0, `gpui-kit =0.11.0`. Требования: UI-2, UI-3, UI-5, UI-7, UI-4, PL-9, QA-4. Решения и причины — `docs/decisions/0030-shell.md`.

## Итог

Окна инструментов стоят слева, справа и снизу, их кнопки — у краёв окна; вкладки редактора делятся на сплиты командами и мышью; строка состояния показывает каретку, переводы строк, кодировку и элементы плагинов; уведомления плагинов — карточки с кнопками; значки — Lucide и свои рисунки в обеих темах. Сценарий приёмки этапа 1 проходит с новой оболочкой. `sh scripts/ci.sh` после двух слияний с `main` (шаги 8 и 6) проходит целиком: 1113 тестов.

Требуют внимания владельца (подробно — в конце): кнопка окна делает то же, что команда, а не то, что кнопка эталона; клавиши размера окна — две команды, а не четыре; вопрос о выходе с несохранёнными документами (`0031`) на этом шаге не сделан.

## Что сделано, по пунктам задания

| Пункт | Что сделано | Где |
| --- | --- | --- |
| 1. Окна инструментов (UI-2) | Колонки кнопок у краёв: слева окна левой стороны и под ними окна низа, справа — правой; кнопка со значком окна (без значка — первая буква названия), подсказка «название и сочетание», признак «показано»; кнопка запускает `toggle-command` окна. `show` с фокусом и без, `open-at-start`. Узел дерева: `expanded`, `detail`, `icon`, `matches`, длинная подпись вокруг первого совпадения. Размер места мышью (край) и клавишами (`ui.stretch-tool-window`, `ui.shrink-tool-window`). Escape в окне — `ui.focus-editor`. Скрытое место не занимает места | `crates/ui/src/{main_window,dock,stripes}.rs`, `tool_windows/{elements,panel}.rs` |
| 2. Вкладки и сплиты (UI-3) | Область редактора — свой незапертый dock в центре запертого (проба Б). Команды `ui.split-and-move-{right,left,up,down}`, `ui.move-to-next-split`, `ui.next-split`; `editor.close-tab` с необязательным `path` (крестик и средняя кнопка), `editor.close-other-tabs`. Мышь: внутри полосы, в чужую полосу, в середину, к краям; пустой сплит исчезает; Escape отменяет перетаскивание. «Изменён» и полоса конфликта идут с вкладкой. Второй вид документа не сделан (`0031`: «разделить» переносит) | `crates/ui/src/editor_area.rs`, `crates/editor/src/tabs.rs` |
| 3. Строка состояния (UI-7) | Каретка «строка:столбец», «(N chars)», «K carets»; переводы строк и кодировка активного документа; элементы плагинов по стороне и порядку, «занят», уровень, подсказка, щелчок — команда. Уведомления: несколько сразу, кнопки-команды, крестик, повторный `show` на месте | `crates/ui/src/{status_bar,notification_cards}.rs` |
| 4. Значки (UI-5) | Lucide из gpui-kit-assets (19 недостающих через `icon_assets!`), свои рисунки 11 типов файлов и 4 окон с происхождением в `README.md`; цвет по роли, оттенок на тему. Дерево проекта и вкладки показывают значки типов | `crates/ui/src/icons.rs`, `crates/ui/assets/icons/` |
| 5. Тесты | См. «Проверка» | |

Сочетания (из данных эталона, OpenIDEA): `ui.focus-editor` — Escape в окне инструмента; размер окна — `ctrl-alt-стрелки` (macOS) и `ctrl-alt-shift-стрелки` (Windows и Linux); `ui.split-and-move-right` — `cmd-\` на macOS (действие эталона «Split Right»: по `0031` «разделить» переносит вкладку). Записи `ui.focus-editor`, `ui.next-split`, `ui.split-right` убраны из `keymap-pending.toml`. Без сочетания, с причиной в сверке: три других «разделить и перенести», «перенести в следующий сплит», «закрыть другие» (в эталоне без клавиш), `ui.next-split` (клавиши эталона Alt+Tab заняты системой Windows и Linux, а на macOS Option+Tab считается набором текста), `ui.split-and-move-right` на Windows и Linux.

## Проверка

| Что | Команда | Результат |
| --- | --- | --- |
| Локальный CI после слияния с `main` | `sh scripts/ci.sh` | Код 0, все шаги; шаг тестов (`cargo nextest`, решение `0031`): 1113 прошли, 0 упали, 3 пропущены. До слияния (на `cargo test`): 949 прошли, 0 упали, 1 пропущен. `cargo deny`: новых зависимостей нет |
| Значки | `cargo test -p webcyclone-ui --lib icons` | 4 прошли |
| Модель узлов | `cargo test -p webcyclone-ui --lib tool_windows` | 29 прошли, из них 3 новых |
| Оболочка с подставным плагином | `cargo test -p webcyclone-app --test shell` | 86 прошли, из них 12 новых (`stripes` 8, `status_bar` 4) и 3 переписанных |
| Приложение | `cargo test -p webcyclone-app --test application` | 146 прошли (после второго слияния), из них 16 новых (`splits`); сценарий приёмки этапа 1 (`scenario.rs`) — все 5 тестов с новыми действиями |
| Встроенные плагины | `cargo test -p webcyclone-app --test builtin` | 49 прошли, 3 пропущены (так было) |
| Разный порядок задач | `SEED=11, 22, 33`: `--test application -- splits:: scenario:: interface::` и `--test shell` | 3 × (24 + 86), все прошли; после последних правок `splits::` — ещё раз с теми же `SEED` |
| Снимки | Временный пример вне коммита на `webcyclone_app::start` с демонстрационным плагином (окна справа и снизу, элемент строки состояния, уведомление), кадр — `Window::render_to_image` (Metal), тема — файлом настроек | `evidence/step-10-shell-light.png`, `evidence/step-10-shell-dark.png`: три стороны, три сплита, строка состояния с элементом «занят», уведомление с кнопками, значки типов файлов в дереве и на вкладках, значки важности и символов в окнах. Системное оформление окна на снимках не видно |

Тесты по пунктам задания (имена начинаются с требования):

| Пункт | Тесты |
| --- | --- |
| Стороны, кнопки, показ и скрытие (UI-2) | `shell/tool_windows.rs`: `ui2_tool_windows_are_placed_around_the_editor` (колонки, места, строка состояния), `ui2_a_place_hidden_with_the_mouse_gives_the_focus_back`, `ui2_a_click_on_a_tab_of_the_hidden_bottom_shows_it`; `shell/stripes.rs`: `ui2_every_tool_window_has_a_button_at_its_edge`, `ui2_a_button_runs_the_command_of_its_window`, `ui2_the_tooltip_of_a_button_has_the_title_and_the_shortcut`; кнопка и команда дают одно — `application/interface.rs` `ui4_a_place_that_a_button_hides_is_hidden_by_an_action_too` |
| `show`, `open-at-start` (PL-9) | `ui2_a_window_that_is_not_open_at_start_waits_to_be_shown`; прежний `pl9_a_plugin_shows_its_window_with_the_focus_or_without` |
| Узел дерева (PL-9, UI-5) | `pl9_a_tree_node_has_its_icon_its_detail_and_starts_expanded`; модель: `pl9_a_node_that_wants_to_be_expanded_is_until_the_user_collapses_it`, `pl9_the_matches_of_a_label_are_found_in_its_text` (кириллица, эмодзи), `pl9_a_long_label_is_cut_around_its_first_match` |
| Размеры, фокус в редактор | `ui2_the_keys_make_a_place_bigger_and_smaller`, `ui2_the_edge_of_a_place_is_dragged_to_resize_it`, `ui2_escape_in_a_tool_window_gives_the_focus_to_the_editor`; прежний `ui2_a_place_closed_by_its_edge_gives_the_focus_back` |
| Сплиты командами (UI-3) | `application/splits.rs`: `ui3_commands_split_the_editors_and_move_tabs_between_splits` (четыре стороны, вложенные, файл открывается в текущем сплите, фокус), `ui3_the_only_tab_of_a_split_is_not_split_off`, `ui3_the_only_tab_of_a_split_keeps_its_size`, `ui3_a_split_without_tabs_goes_away_and_the_focus_goes_on` |
| Перенос мышью по каждой цели | `ui3_a_tab_is_dragged_to_another_place_in_its_bar`, `ui3_a_tab_is_dragged_into_the_bar_of_another_split`, `ui3_a_tab_is_dropped_into_the_middle_of_another_split`, `ui3_a_tab_is_dropped_at_an_edge_and_makes_a_split_there` (четыре края, вкладка из-за текущей), `ui3_a_tab_is_not_dropped_among_the_tool_windows`, `ui3_the_only_tab_there_is_cannot_be_dragged`, `ui3_escape_gives_up_a_drag`, `ui3_the_mouse_and_the_commands_make_the_same_splits` |
| Закрытие | `ui3_the_close_button_and_the_middle_button_close_their_tab` (вкладка другого сплита, фокус остаётся, вопрос слоя документа), `ui3_close_other_tabs_closes_the_rest_of_the_split` (вопросы по очереди, «Отмена») |
| «Изменён», конфликт, область | `ui3_the_mark_of_changes_and_the_bar_of_a_conflict_go_with_the_tab`, `ui3_the_editor_area_fills_the_center` |
| Строка состояния (UI-7) | `shell/status_bar.rs`: `ui7_the_status_bar_shows_the_caret_the_encoding_and_the_line_breaks` (строка, столбец UTF-16, выделение, несколько кареток, CRLF и BOM), `ui7_the_status_bar_follows_the_current_tab` (вкладки, сплиты, UTF-16 BE, закрытие), `ui7_the_items_of_plugins_are_shown_on_their_side_by_order` (стороны, порядок среди 10/20/30, подстановки, «занят», щелчок, скрытие, снятие плагина) |
| Уведомления (PL-9) | `pl9_notifications_are_shown_with_buttons_that_run_commands` (два сразу, порядок, кнопки, крестик, повторный `show`, снятие плагина) |
| Значки (UI-5) | `crates/ui`: `ui5_every_icon_of_the_contract_has_a_picture_in_both_themes` (каждый вариант `icons.wit` растеризуется рендерером GPUI и виден; контраст ≥ 3:1 на шести фонах светлой и тёмной темы), `ui5_a_tone_has_a_shade_for_each_theme`, `ui5_the_type_of_a_file_decides_its_picture`, `ui5_the_assets_serve_our_pictures_and_the_icons_of_lucide`; дерево проекта — `builtin/project_tree.rs` `ar3_the_tree_is_directories_and_then_files_by_name_in_any_case` |
| Сочетания (UI-1) | `application/keymap.rs` (сверка с исключениями), `crates/core` `ui1_the_default_keymaps_have_the_agreed_commands`, сценарий этапа 1 по сочетаниям набора и пользователя |

## Мутации

Скрипт вне репозитория (scratchpad): правка на месте, тесты, которые должны её поймать, возврат файла из копии. 48 мутаций в новом и изменённом коде, по крайней мере одна на каждый новый тест, кроме одного (ниже).

| Итог | Сколько |
| --- | --- |
| Поймано с первого прогона | 40 |
| Строка мутации не нашлась после `cargo fmt` — исправлена, поймано | 2 |
| Запущены не те тесты — повторено с нужными (Escape в наборе: тест оболочки и сверка наборов ядра), поймано | 1 |
| Выжили, тест усилен, поймано | 4: «Отмена» в «закрыть другие» не останавливала очередь (тест закрывает ещё одну вкладку после «Отмены»); область в четверть ширины (тест сверяет края области с деревом, краем окна и строкой состояния); проверка «единственная вкладка сплита» и перенос фокуса после сброса на содержимое (подробнее ниже) |
| Равносильна | 1: внешний dock не заперт. Полоса окон инструментов своя и перетаскивание не начинает, а dock не принимает чужую панель; запирание остаётся вторым барьером (`0011`) |

Две выжившие мутации сначала выглядели как лишний код, и я его убрал; проверка показала, что слабы были тесты, и код вернулся. Проверка «единственная вкладка сплита» в `split_and_move`: без неё раскладка та же, но dock вынимает вкладку и ставит её рядом заново, и сплит теряет размер, заданный пользователем, — новый тест `ui3_the_only_tab_of_a_split_keeps_its_size`. Перенос фокуса после сброса: dock даёт фокус вкладке, сброшенной в другой сплит, но не при сбросе к краю своего — тест краёв теперь тащит вкладку, что стоит за текущей.

Тест `ui3_a_tab_is_not_dropped_among_the_tool_windows` мутацией не проверен: свойство держится на устройстве (два dock, внутренний не принимает чужие панели), сломать его можно только заменой устройства; так его проверяла проба Б (`ui_3_gap_in_one_unlocked_dock_…`). Падение каждого остального нового теста видно в выводе: `assertion … failed` с ожидаемым и полученным текстом раскладки, строки состояния или списка.

## Правки вне своих файлов

| Файл | Что | Почему |
| --- | --- | --- |
| `crates/editor/src/tab.rs` | `Panel::tab_name` — имя документа (3 строки) | Полоса вкладок рисует значок типа файла (UI-5) |
| `crates/editor/src/plugin.rs`, `lib.rs`, `locales/en.toml` | Необязательный параметр `path` у `editor.close-tab`; команда `editor.close-other-tabs` | Крестик и средняя кнопка — та же команда закрытия; «закрыть другие» |
| `crates/builtin/project_tree/src/lib.rs` | Узлам — `icon`: каталог или файл | Значки типов в дереве (UI-5), через контракт |
| `crates/core/keymaps/*.toml`, `crates/core/src/keymap/tests.rs` | Сочетания новых команд | Правило перечня ожидающих |
| `crates/app/src/application.rs` | Источник ресурсов `UiAssets`; строка состояния и уведомления в службах окна | Подключение |
| Тесты `crates/app/tests/{application,shell,builtin,plugin_api,window.rs}`, `crates/editor/tests/documents/desk.rs`, пример `crates/app/examples/shell` | Новые поля `MainWindowServices`; места сценария приёмки — с правым сплитом и третьим файлом; `State` видит раскладку сплитов, места окон с размерами и вопрос закрытия с именем документа; кнопки краёв вместо кнопок мест | Сценарий этапа 1 должен видеть, что делают новые действия |

Палитры, окно настроек, `commands*`, WIT и `third_party/` не менялись. Новых зависимостей нет.

## Слияние с main

Первое: `git merge main` (без rebase) на `651da9a`: шаг 8 (поиск, Search Everywhere, Find in Files) и решение `0031` (ответы владельца, CI на `cargo-nextest`). Отчёт шага 8 прочитан.

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/ui/src/main_window.rs` | Взята новая оболочка; перенесено из шага 8: общее место палитры (`palette`, `open_palette`, `close_palette`) вместо поля Find Action, доступ к `runner` и `keymap`, `search::add_commands` после команд окна |
| `crates/ui/src/plugin.rs` | Оба набора команд в манифесте (`… .chain(search::contributions())`), импорт `key_contexts` и `search` |
| `crates/app/src/application.rs` | Импорты обеих сторон: `connect_search` и `icons::UiAssets` |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Привязки поиска и окон; в сверке ядра — команды обоих шагов |
| `crates/app/tests/application/{keymap,startup,support}.rs` | Предел ждущих — 60 (оба шага забрали свои); список действий ядра — объединение; импорты `Modifiers` и `Pixels` |

Сделано вместе со слиянием:

| Что | Как |
| --- | --- |
| Сочетание «Split Right» эталона | По `0031` «разделить» переносит вкладку: `cmd-\` привязан к `ui.split-and-move-right` на macOS (на Windows и Linux у эталона клавиш нет — исключение в сверке); запись `ui.split-right` убрана из перечня ожидающих |
| Find Action | Тест `ui4_the_strongest_shortcut_is_shown` искал «Open Keymap File» среди видимых строк без запроса; действий стало больше строк в окне — тест вводит название, как уже делает для остальных |

После первого слияния `sh scripts/ci.sh` — код 0, 1011 тестов прошли.

Пока шла проверка мутациями, в `main` влит шаг 6 (LSP, `f75f87c`); второе слияние, отчёты `report-step-6a.md` и `report-step-6b.md` прочитаны:

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/editor/src/plugin.rs` | Маршрут в главный поток — команды документов вместе с `editor.close-other-tabs` и команды языка шага 6 (`language::is_command`) |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Привязки обоих шагов (автодополнение, сигнатуры, документация; окна и сплиты) |
| `crates/app/tests/application/{keymap,startup,find_action}.rs`, `plugin_api/on_disk.rs` | Исключения сверки обоих шагов (15); список действий ядра — объединение; проверка «Quit» первой строкой из `main`; запрос «test oth» и два ожидаемых результата для «TRE » — из ветки (третьим теперь может быть и «Trust Project», и «Stretch Tool Window»); импорты обеих сторон |

Элемент `lsp.status` и уведомления шага 6 рисуются строкой состояния и карточками этого шага; в тестах приложения сеть не используется (`NoNetwork` шага 6), а `State` сценария уже видит строку состояния и уведомления. Проверено после второго слияния: `sh scripts/ci.sh` — код 0, 1113 тестов прошли, 3 пропущены; `--test application` 146, `--test shell` 86, `--test builtin` 49 (3 пропущены), `--test plugin_api` 46 — все прошли.

## Что не сделано и не проверено

- **Вопрос о выходе и закрытии окна с несохранёнными документами при выключенном автосохранении** (`0031`: «спрашивать на этапе 2; делает шаг 10 или отдельная задача до приёмки») — не сделан: в задании шага его нет. Нужна отдельная задача.
- Действия эталона из перечня шага 10, которых нет в задании: следующая и предыдущая вкладка, Switcher, «скрыть все окна», «скрыть активное окно», «к последнему окну», «открыть закрытую вкладку», «предыдущий сплит» — остались в `keymap-pending.toml` (строка в backlog). Каждому нужен способ отличаться от соседних действий в сценарии приёмки этапа 1: в приложении одно окно инструмента, «скрыть активное» и «скрыть все» дали бы там одно и то же.
- Второй вид документа — backlog (`0031`).
- Раскладка сплитов, размеры и открытость мест не сохраняются между запусками (REL-3, backlog); данные уже есть (`EditorArea::layout`).
- Окно без значка показывает в кнопке первую букву названия — тестом не проверено (тестовая разметка не видит текст кнопки, у окон демонстрации на снимках значки есть).
- Подсказка кнопки проверена функцией текста, появление подсказки при наведении — не проверено.
- Контраст значков проверен на фонах тем gpui-kit по умолчанию; на темах продукта (`WebCyclone Light/Dark`) — только глазами по снимкам.
- Скорость строки состояния на файле в 100 тысяч строк не замерялась: расчёт — O(каретки · log n) по rope.
- Настоящие мышь и клавиатура через ОС, Linux и Windows — не проверено. Снимки — кадры рендерера вне экрана, не снимки экрана.

## Вопросы владельцу

| № | Вопрос | Сейчас |
| --- | --- | --- |
| 1 | Кнопка видимого окна без фокуса: дать ему фокус (как команда `toggle`) или скрыть (как кнопка эталона) | Как команда: контракт велит кнопке запускать команду окна (`0021`) |
| 2 | Размер окна клавишами: две команды «больше» и «меньше» на стрелках эталона (для окна справа влево и вправо наоборот) — или добавить в контракт ключ стороны окна и сделать четыре команды, как в эталоне | Две команды; ключ стороны — строка в backlog |
| 3 | «Фокус в следующий сплит» без сочетания по умолчанию: клавиши эталона Alt+Tab берёт система Windows и Linux, а на macOS Option+Tab считается набором текста | Без сочетания, назначается в файле раскладки |
| 4 | Вопрос при выходе с несохранёнными документами (`0031`) | Не сделан на шаге 10; отдельная задача |
| 5 | Окно без значка — первая буква названия в кнопке | Так; полное название — в подсказке |
