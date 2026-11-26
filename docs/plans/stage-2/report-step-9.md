# Отчёт шага 9 этапа 2. Навигация

Дата: 2026-11-26. Ветка `s2-navigation`. Требования: NAV-7, UI-2, UI-4, QA-4, AR-4. Решения и причины — `docs/decisions/0032-navigation.md`. Машина: Apple M4 Pro, macOS 26.2, Rust 1.100.0, `gpui-kit =0.11.0`.

## Итог

Сделано всё, что названо в задании: Recent Files, назад и вперёд, File Structure и окно Structure. Плагин ядра `navigation` вносит пять команд и окно; история мест и список недавних файлов живут с документами окна (`crates/editor/src/history/`), палитры и окно — в `crates/ui/src/navigation/`. Настоящего поставщика символов в `main` нет: File Structure и Structure проверены подставным поставщиком; как проверить их на сервере — раздел «Для шага 7 и приёмки». Сценарий приёмки этапа 1 проходит с новыми действиями. `sh scripts/ci.sh` после двух слияний с `main` (шаги 6 и 10, затем исправления шага 10) — код 0. WIT и `third_party/` не менялись, новых зависимостей нет.

Требуют внимания владельца (подробно — в конце): символ под кареткой в окне Structure выделен через `matches` (выделить узел контракт не умеет); одиночный щелчок в окне только выделяет; две находки в чужих компонентах, видные на снимках.

## Что сделано, по пунктам задания

| Пункт | Что сделано | Где |
| --- | --- | --- |
| 1. Recent Files | `navigation.recent-files`: палитра без текущего файла, первым — предыдущий и выделен (Enter возвращает к нему), дальше по времени; набор фильтрует, порядок остаётся; закрытые файлы открываются там, где была каретка; закрытый файл, которого нет на диске, убирается (диск смотрится в фоне), открытый документ без файла остаётся зачёркнутым; предел 50; список — данные `Recent` для REL-3 | `crates/editor/src/history/{recent,mod}.rs`, `crates/ui/src/navigation/recent_files.rs` |
| 2. Назад и вперёд | `navigation.back`, `navigation.forward`: прыжок — другой документ, сдвиг каретки дальше 10 строк без правки, место из `editor.open-file` (поиск, Find in Files, окна, File Structure, Structure); точка записи для шага 7 — `webcyclone_editor::mark_jump`. Набор, стрелки, undo — не прыжки; места ближе 10 строк склеиваются; новый прыжок обрезает путь вперёд; «назад» к закрытому файлу открывает его; правки сдвигают места в UTF-16, место за концом — конец; не открылся файл — история как была, без него, и сообщение | `crates/editor/src/history/{places,mod}.rs` |
| 3. File Structure | `navigation.file-structure`: палитра открывается сразу, `Calls::document_symbols` (или ответ окна Structure для той же версии); отступы по глубине, знак вида, `detail`; набор — подходящие и то, внутри чего они; выделен символ с кареткой; Enter — каретка на имя, запись в историю; понятные пустые состояния: нет поставщика, ждём, не ответил за предел ядра (5 с), нет символов | `crates/ui/src/navigation/{file_structure,symbols}.rs` |
| 4. Окно Structure | Вклад плагина ядра `navigation`: слева, значок `structure`, команда `navigation.toggle-structure`, дерево по глубине, `expanded`; следует за вкладкой (запрос сразу) и правками (через 300 мс тишины, прежний запрос отбрасывается); символ под кареткой — `matches`; Enter и двойной щелчок — к символу; до первого показа ничего не спрашивает | `crates/ui/src/navigation/{structure,plugin}.rs` |
| 5. Подставной поставщик и сценарий для сервера | Поставщик теста читает символы из текста (`structure.rs`), умеет держать ответ и считает брошенные запросы; сценарий для шага 7 — ниже | `crates/app/tests/application/structure.rs` |
| 6. Тесты и снимки | См. «Как проверено»; снимки — `docs/plans/stage-2/evidence/step-9-{recent-files,file-structure,structure}-{light,dark}.png` | — |

Сочетания из `keymap-pending.toml` внесены в наборы ядра, пять записей убраны из перечня (`navigation.recent-locations` и `navigation.last-edit-location` остались: задание их не просит):

| Команда | macOS | Windows и Linux |
| --- | --- | --- |
| `navigation.recent-files` | `cmd-e` | `ctrl-e` |
| `navigation.back` | `cmd-[`, `alt-cmd-left` | `ctrl-alt-left` |
| `navigation.forward` | `cmd-]`, `alt-cmd-right` | `ctrl-alt-right` |
| `navigation.file-structure` | `cmd-f12` | `ctrl-f12` |
| `navigation.toggle-structure` | `cmd-7` | `alt-7` |

`ctrl-alt-left/right` на Linux берёт система; по `0031` они оставлены как в эталоне, сверки раскладки ядра и приложения знают эти два случая (`ACCEPTED_CLASHES`).

## Как проверено

| Что | Команда | Результат |
| --- | --- | --- |
| Всё | `sh scripts/ci.sh` | Код 0 трижды: до слияния (1020 тестов), после первого слияния (1161), после второго слияния перед коммитом отчёта (1168 прошли, 0 упали). 3 пропущены — разовые замеры прежних шагов. Коммит со снимками (только PNG и backlog) и второе слияние, которое git закоммитил сам, отдельным прогоном CI не предварялись; прогон на 1168 — после них, на том же коде |
| Чистая логика истории и списка | `cargo nextest run -p webcyclone-editor --lib -E 'test(history)'` | 12 прошли |
| Дерево символов и узлы окна | `cargo nextest run -p webcyclone-ui --lib -E 'test(navigation)'` | 5 прошли |
| Приложение в безоконном окне | `cargo nextest run -p webcyclone-app --test application -E 'test(/navigation::\|structure::/)'` | 31 прошли |
| Сценарий приёмки этапа 1 | `… -E 'test(scenario::)'` | 5 прошли; каждое из пяти действий — в каждом месте, где доступно, из палитры, по сочетанию набора и пользователя, и меняет что-то своё |
| Порядок задач | те же наборы и `scenario::` с `SEED` 1, 2, 3, 7, 13, 42, 101, 202, 303, 404 | 36 из 36 при каждом |
| Новые тесты ловят ошибки | Скрипт вне репозитория (scratchpad): правка кода, нужный тест, возврат из копии | 49 мутаций, все пойманы; каждый новый тест падает хотя бы на одной с сообщением `assertion … failed` и ожидаемым значением |

Тесты по пунктам (имена начинаются с требования):

| Пункт | Тесты |
| --- | --- |
| Recent Files: порядок, предыдущий по Enter | `nav7_recent_files_start_with_the_file_before_the_current_one_and_enter_goes_back`, юнит `nav7_the_file_the_user_was_in_last_comes_first` |
| Фильтр | `nav7_typing_filters_recent_files_in_their_order` |
| Закрытый файл | `nav7_a_closed_file_is_in_recent_files_and_opens_again_where_the_caret_was` |
| Удалённые | `nav7_a_closed_file_gone_from_the_disk_leaves_recent_files`, `nav7_an_open_document_whose_file_is_gone_is_marked_in_recent_files` |
| Предел, REL-3 | юнит `nav7_the_list_has_a_limit`, `nav7_the_kept_caret_follows_the_edits_and_the_name` |
| Прыжок: место из `editor.open-file` | `nav7_a_place_opened_with_open_file_is_a_jump_however_short` |
| Прыжок: точка шага 7 | `nav7_what_marks_a_jump_is_one_however_short` |
| Прыжок: смена вкладки | `nav7_another_tab_is_a_jump` |
| Прыжок: каретка далеко; стрелки и набор — нет | `nav7_a_far_move_of_the_caret_is_a_jump_and_arrows_and_typing_are_not`, `nav7_undo_that_moves_the_caret_far_is_not_a_jump` |
| Склейка | `nav7_places_next_to_each_other_are_one_place` (и юнит) |
| Обрезка ветки | `nav7_a_jump_after_back_cuts_the_way_forward` (и юнит) |
| Закрытый файл | `nav7_back_opens_a_closed_file_again`, `nav7_typing_while_a_closed_file_opens_is_not_a_jump`, `nav7_back_to_a_file_that_is_gone_forgets_it_and_says_so` |
| Правки выше места | `nav7_edits_above_a_place_move_it` (правка плагином через `documents.apply`), юниты `nav7_edits_move_…`, `nav7_a_place_inside_what_is_replaced_goes_to_its_start` |
| Кириллица и эмодзи, UTF-16 | `nav7_places_are_counted_in_utf16_with_cyrillic_and_emoji` (набор `🎉ё` перед местом в строке с `привет` и `👋`), юнит `nav7_positions_after_cyrillic_and_emoji_are_counted_in_utf16` |
| Место за концом | `nav7_a_place_past_the_end_is_the_end` |
| File Structure: отступы | `nav7_file_structure_shows_the_symbols_indented_by_depth` (глубины и начала имён на экране), юнит `nav7_the_flat_list_with_depths_is_a_tree` |
| Каретка при открытии | `nav7_file_structure_opens_on_the_symbol_with_the_caret`, юнит `ui2_the_caret_is_in_the_deepest_symbol_around_it` |
| Фильтр | `nav7_typing_filters_file_structure` |
| Переход и история | `nav7_enter_in_file_structure_puts_the_caret_on_the_symbol_and_back_returns` |
| Пустое состояние, медленный поставщик | `ar4_file_structure_without_a_provider_says_so`, `ar4_a_slow_provider_keeps_nothing_waiting` (палитра сразу, набор идёт, ответ показывается, через 5 с — «не ответил», запрос отброшен) |
| Ответ окна без нового запроса | `nav7_file_structure_takes_the_symbols_the_window_has` |
| Structure: значок, команда, сочетание | `ui2_the_window_structure_has_its_icon_command_and_shortcut` |
| Следует за вкладкой | `ui2_structure_follows_the_active_tab` (запрос по разу на документ, все закрыты — пояснение) |
| Следует за кареткой | `ui2_structure_marks_the_symbol_with_the_caret`, юнит `ui2_a_level_of_the_window_is_the_symbols_at_its_depth` |
| Перезапрос после паузы, прежний отброшен | `ui2_structure_asks_again_after_a_pause_and_drops_the_request_before` |
| Переход | `ui2_enter_and_a_double_click_in_structure_go_to_the_symbol` |
| Без поставщика | `ui2_structure_without_a_provider_says_why`, юнит `ui2_without_symbols_the_window_says_why` |
| Идентификаторы узлов | юнит `ui2_ids_are_stable_and_unique` |

### Мутации

49 мутаций: 12 в чистой логике, 5 в дереве и узлах, 32 в связке с окном. С первого прогона 46 пойманы. Две не применились — строки изменились после правки `open_again`; исправлены, пойманы. Одна выжила: «правка текста не прыжок» (проверка версии) — набор её не ловил, потому что место у каретки и так сдвигается правкой. Добавлен тест с undo, который уносит каретку далеко; пойман. Ещё три теста добавлены, чтобы у каждой ветви кода был свой: набор во время открытия закрытого файла, «назад» к удалённому файлу, ответ окна для File Structure.

### Снимки

Экран был включён: это снимки настоящего окна (`screencapture -x -o -l` по номеру окна своего процесса, найденному по PID через `CGWindowListCopyWindowInfo`), с заголовком, уменьшены `sips` до 1440 точек по ширине. Временный пример на `webcyclone_app::start` (вне коммита): проект в scratchpad, тема — файлом настроек, поставщик символов — подставной (плагин `lsp` в примере не регистрировался: без сервера он показал бы уведомление о загрузке), команды — `runner.execute`. Пример заодно сохранял кадры рендерера GPUI; они совпадают со снимками без заголовка.

На снимках: окно Structure слева со значками видов, раскрытыми узлами и выделенным символом под кареткой (`item`); Recent Files без текущего файла, выделен предыдущий; File Structure с отступами, знаками видов, сигнатурами и выделенным символом под кареткой.

Две находки в чужих компонентах, видные на снимках, — в backlog, не исправлены:
- В строке узла окна инструмента `detail` не сжимается, сжимается подпись: у метода `find` с длинной сигнатурой имя пропало целиком, `createMenu` обрезан (`tool_windows/panel.rs`, шаг 10).
- Палитры на `Command` gpui-kit выделяют строку под неподвижным указателем при перерисовке: первый снимок File Structure показал выделенным `open` вместо `item`, хотя палитра выделила `item` (проверено печатью и безоконным тестом). Для снимков пример уводит указатель GPUI в сторону синтетическим движением мыши.

## Для шага 7 и приёмки: File Structure и Structure на настоящем сервере

Что нужно от плагина `lsp` (шаг 7): `Feature::DocumentSymbols` в его `language-provider` и `document-symbols` в обработчике: `textDocument/documentSymbol` с `hierarchicalDocumentSymbolSupport: true` в возможностях клиента; ответ-дерево — в плоский список по обходу в глубину (`depth` — уровень, `selectionRange` → `selection`, `kind` по таблице LSP → `symbol-kind`, `detail` как есть); ответ `SymbolInformation[]` — глубина по вложенности диапазонов. Позиции LSP уже в UTF-16.

Сценарий (автоматический тест рядом с `crates/app/tests/lsp/scenario.rs`, на том же доверенном проекте с TypeScript 7.0.2):

1. Файл `src/menu.ts`: класс `Меню` с методами `открыть` и `close`, в `открыть` — `const items` и вложенная функция; строка `"👋 мир"` перед именем на той же строке; функция `main`; интерфейс.
2. `webcyclone_app::start` с каталогом, `editor.open-file` `src/menu.ts`, дождаться в строке состояния `TypeScript 7.0.2`.
3. Каретка внутрь `открыть` (`editor.open-file` с местом), нажать `cmd-f12`. Ждать, пока `webcyclone_ui::navigation::inspect::palette` даст строки (не дольше 5 с; до ответа — заметка «Getting the structure…»).
4. Сверить строки и глубины (`inspect::palette(...).rows`: `label`, `depth`), выделенную строку (как `palette_of` в `navigation.rs`) — символ с кареткой.
5. Набрать часть имени → только подходящие и их родители; Enter → `documents.active().caret` равен началу имени (столбец в UTF-16 после кириллицы и эмодзи); `cmd-[` → каретка там, где была.
6. `cmd-7` → `inspect::structure()`: те же символы с отступами; `with_caret` — символ под кареткой. Дописать метод, подождать 300 мс и ответ сервера → новый символ в `symbols`. Сдвинуть каретку в другой метод → `with_caret` сменился. Фокус в окно, выбрать строку, Enter → каретка на имени.
7. Вручную на приёмке — то же клавишами в настоящем окне: Cmd+F12, набор, Enter, Cmd+[, Cmd+7.

## Правки вне своих файлов

| Файл | Что | Почему |
| --- | --- | --- |
| `crates/editor/src/tabs.rs` (шаг 10) | Документы окна — в `Rc` до создания вкладок (2 строки), вызов `history::serve` (1 строка), `history::mark_jump` в начале `select_place` (1 строка) | Подключение истории; место из `editor.open-file` — прыжок |
| `crates/editor/src/services.rs` | Поле `navigation`, его создание, `heard` в `tell` (3 строки) | Правки и закрытия документов для истории |
| `crates/editor/src/document.rs` | `look_later` в `publish_selection`, `renamed` в `rename` (2 строки). Доступ `services()` после слияния — тот, что принёс шаг 6 | Где каретка; переименование |
| `crates/editor/src/lib.rs`, `crates/ui/src/lib.rs`, `crates/ui/locales/en.toml` | Модули, экспорт `mark_jump`, строки | Подключение, QA-4 |
| `crates/app/src/application.rs` | Создание плагина `navigation`, регистрация после встроенных, обслуживание его запросов главного потока | Подключение |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Сочетания и сверка ядра (с принятыми занятыми на Linux) | Правило перечня ожидающих |
| `docs/plans/stage-2/keymap-pending.toml` | Пять записей убраны | То же |
| `crates/app/tests/application/{support,keymap,startup,find_action,startup_report}.rs` | `State` видит активный документ с кареткой и палитру навигации; места с вкладками получают историю (прыжок в другой документ и «назад»); ожидания списков; тесты Find Action вводят название (действий больше строк в окне); окна тестового плагина отчёта о старте — справа (слева первым стоит Structure, не открытое при старте, и сторона остаётся скрытой) | Сценарий этапа 1 должен видеть, что делают новые действия |
| `crates/app/tests/lsp/editor.rs` (шаг 6) | Ввод `1,` — по клавише | Ниже, «Слияние» |
| `crates/editor/src/tab.rs` (шаг 4) | `history::mark_jump` по `Done` строки Go to Line (1 строка) | Go to Line — прыжок, третье слияние |
| `docs/plans/stage-2/api-guide.md`, `docs/backlog.md` | Абзац про `navigation` и `mark_jump` для шага 7; строки backlog | — |

## Слияние с main

Первое: `git merge main` (без rebase) на `fdb3e7b` — шаг 6 (плагин `lsp`) и шаг 10 (оболочка). Отчёты `report-step-6a.md`, `report-step-6b.md`, `report-step-10.md` прочитаны.

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Привязки трёх шагов; в сверке ядра — команды всех. На Windows и Linux `ctrl-alt-left` — «назад», размер окна шага 10 — `ctrl-alt-shift-…`; на macOS размер окна — `ctrl-alt-…` в окне инструмента, «назад» — `alt-cmd-left`: конфликтов нет |
| `crates/app/tests/application/support.rs` | Места сценария: правый сплит шага 10 и моя история. «Назад» вело бы в правый сплит — так же, как «следующий сплит», и сценарий счёл бы действия одинаковыми; поэтому прыжок идёт к началу другого документа, назад, снова к его второй строке и «назад»: «назад» ведёт к строке 0, «вперёд» — к строке 1 другого документа |
| `crates/app/tests/application/{startup,keymap,find_action}.rs` | Списки плагинов и действий — объединение; предел ждущих сочетаний — 55; `find_action.rs` — версия `main` (там тот же приём с вводом названия) |
| `crates/editor/src/lib.rs`, `crates/ui/src/lib.rs`, `crates/app/src/application.rs` | Модули и импорты обеих сторон |
| Без конфликта, но столкнулось | `Document::services` принёс и шаг 6 — оставлен один. `select_tab` берёт `EntityId` — убрано лишнее преобразование. С оболочкой шага 10 окно Structure не открыто при старте и узлы раскрыты сразу: три теста окна ждут раскрытого дерева, регистрация после встроенных плагинов нужна по новой причине (первое окно стороны решает, открыта ли она) |

Тест шага 6 `nav2_the_signature_comes_with_its_trigger_follows_the_caret_and_goes_with_escape` в моей ветке падал при порядке задач по умолчанию — 8 из 20 значений `SEED`. Причина (печатью стеков вопросов): тест подаёт `1,` одним обновлением; помощник получает правку `,` раньше события документа о `1`, спрашивает «набрано `,`», а следом — «каретка сдвинулась», и первый вопрос отменён; дойдёт ли он до подставного поставщика, решает порядок задач. Без моих точек подключения тест падал так же: дело в числе задач приложения, а не в истории. Настоящий ввод — по событию на клавишу. Тест переведён на `type_text("1")`, `type_text(",")` — 20 из 20 `SEED`; сама связь «набранное — событие документа» помощника — строка в backlog.

Второе слияние — `23fac89` (исправления шага 10: вопрос при выходе, каретка в начале места из `editor.open-file`, тихие задачи после ухода приложения), отчёт `report-step-10-fixes.md` прочитан. Конфликтов нет; `select_place` теперь ставит каретку в начало, отметка прыжка в нём осталась. Все тесты прошли (1168).

## Что не сделано и не проверено

- **Настоящий сервер**: File Structure и Structure проверены только подставным поставщиком — у плагина `lsp` пока нет `document-symbols` (шаг 7). Сценарий — выше.
- **Выделение узла** в окне Structure — через `matches` (подпись символа выделена цветом), строка не выделяется и не прокручивается в видимую часть: в контракте нет «выделить узел».
- **Одиночный щелчок** в окне только выделяет узел; к символу ведут Enter и двойной щелчок (`activated`).
- **Скрытое окно** Structure после первого показа продолжает спрашивать символы после пауз набора: контракт не говорит плагину, что окно скрыто.
- Recent Locations, Last Edit Location, сохранение списков между запусками (REL-3), закладки — не делались по заданию.
- Не проверено: настоящие нажатия через ОС (клавиши — события GPUI в безоконном окне), Linux и Windows (сочетания — данными раскладки), скорость «взгляда» истории на файле в 100 тысяч строк (на каждое уведомление редактора — две позиции по rope, O(log n); не мерилось), поведение при очень быстром вводе в настоящем окне (взгляд идёт задачей окна после обновления; при нескольких клавишах между взглядами стрелки сложились бы в один сдвиг — в тестах клавиши подаются по одной).

## Вопросы владельцу

| № | Вопрос | Сейчас |
| --- | --- | --- |
| 1 | Символ под кареткой в окне Structure | Выделен цветом подписи (`matches`). Выделение строки с прокруткой — поле или функция в следующей версии контракта (backlog) |
| 2 | Одиночный щелчок в окне Structure | Только выделяет; Enter и двойной щелчок ведут к символу. Переход по одиночному щелчку — признак «мышью» у `selected` (backlog) |
| 3 | Recent Files: текущий файл, удалённые | Текущего в списке нет; закрытый удалённый убирается, открытый без файла — зачёркнут |
| 4 | Числа | Прыжок — дальше 10 строк; склейка — ближе 10 строк; путь назад — 100 мест; недавних — 50; пауза окна Structure — 300 мс |
| 5 | Скрытое окно Structure | Не спрашивает, пока его ни разу не показали; после — спрашивает и скрытым (одна просьба на паузу набора) |
| 6 | Две находки в чужих компонентах (строка узла окна, выделение палитр под указателем) | В backlog, не исправлены: файлы шага 10 и gpui-kit |

## Третье слияние с main: шаг 4 (задача 2 оркестратора)

`git merge main` (без rebase) на `9294379` — шаг 4, функции редактора (`docs/decisions/0029`, `report-step-4.md` прочитаны). `Cargo.lock` не конфликтовал и руками не правился.

| Что конфликтовало | Как решено |
| --- | --- |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Привязки обоих шагов: 45 действий редактора, затем мои пять; в сверке ядра — оба списка. Пересечений клавиш нет: у редактора на macOS `cmd-[`/`cmd-]` не заняты (отступ — свои команды без них), `cmd-e`, `cmd-7`, `cmd-f12` свободны; на Windows и Linux `ctrl-e`, `ctrl-f12`, `alt-7`, `ctrl-alt-left/right` свободны |
| `crates/editor/src/lib.rs`, `tabs.rs` | Модули обоих шагов; в `EditorTabs::serve` обе строки: `actions::add_commands` шага 4 и `history::serve` |
| `crates/app/tests/application/support.rs` | Место «Editor»: сначала история (прыжок в другой документ и «назад»), затем подготовка редактора шага 4 (`PROGRAM`, повтор, буфер обмена, поиск, свёртки, выделение). Подготовка двигает каретку в пределах нескольких строк и прыжков не делает: «назад» и «вперёд» по-прежнему ведут к строкам 0 и 1 другого документа. `State` — поля обоих шагов (место и палитра навигации; состояние редактора и буфер обмена). Сам сценарий (`scenario.rs`) не трогал |
| `crates/app/tests/application/keymap.rs` | Предел ждущих сочетаний — 20 (в перечне 26: шаги 4, 6, 8, 9, 10 забрали свои) |
| `crates/app/tests/application/find_action.rs` | Версия `main`: тот же приём — название вводится, потому что действий больше строк в окне |

**Прыжки шага 4.**

| Действие | В истории? | Как |
| --- | --- | --- |
| Go to Line | Да, на любое расстояние | Пользователь сам назвал место: вкладка по событию `Done` строки Go to Line зовёт `history::mark_jump` (одна строка в `crates/editor/src/tab.rs`, файл шага 4) |
| Find Next, Find Previous, Enter в поле поиска | Если совпадение дальше 10 строк | Общее правило «каретка ушла далеко без правки». Отметки на каждое совпадение нет: листание совпадений рядом засоряло бы историю |
| Add Selection for Next Occurrence, Select All Occurrences, Move Caret to Matching Brace | Так же, по расстоянию | Активная каретка ушла далеко — место, откуда ушла, запоминается |
| Replace, Replace All, Duplicate, Move Line и другие правки | Нет | Правка текста — не прыжок |

Тест `nav7_go_to_line_is_a_jump_and_a_far_match_of_find_is_one`: Go to Line на три строки ниже — «назад» возвращает; Find с совпадением на 40 строк ниже — тоже. Мутации: без отметки в `tab.rs` и с порогом расстояния 1000 строк тест падает (2 из 2).

**Пункты меню правой кнопки.** Не добавлены. В меню редактора эталона нет «назад», «вперёд», Recent Files и File Structure; навигационная группа там — «Go To» (объявление, реализация, тип, использования), это действия шага 7. Добавить пункт — один вклад `MenuItem` в манифест плагина `navigation`, если владелец захочет.

**Сверки раскладки** (`ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform`, `ui1_every_binding_of_the_default_keymaps_runs_an_action_of_the_registry`, `ui1_the_default_keymaps_have_the_agreed_commands`, `ui1_the_default_keymaps_do_not_clash`) проходят.

| Что | Команда | Результат |
| --- | --- | --- |
| Тесты приложения | `cargo nextest run -p webcyclone-app --test application` | 190 прошли |
| Порядок задач | `navigation::`, `structure::`, `scenario::` с `SEED` 1, 2, 3, 42, 101 | 38 из 38 при каждом |
| Всё | `sh scripts/ci.sh` | Код 0, все шаги; 1229 тестов прошли, 0 упали, 3 пропущены (разовые замеры) |
