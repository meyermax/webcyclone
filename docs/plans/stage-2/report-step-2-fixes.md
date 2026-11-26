# Отчёт шага 2, правки по независимой проверке

Дата: 2026-11-26. Ветка `s2-contract` от `34ff546`. Источники: проверки контракта с линзой LSP (находки С1…С9, М1…М10) и с линзой поиска, слоя документа и оболочки (Б-1, С-1…С-12, М-1…М-12), решения оркестратора по каждой (пункты 1–34 задания). Версия пакета осталась 0.2.0, журнал `crates/plugin_api/CHANGELOG.md` дополнен. Новое решение — `docs/decisions/0022`, 0021 дополнено.

## Итог

Все правки WIT из пунктов 1–13 вошли: после этого коммита записи и подписи контракта не меняются, пока четыре станции работают параллельно. Точек стало 15 (добавлен `menu-item`). Пункты 14–34 сделаны. Ядро выполняет свои команды в том же нажатии (0022), это закрывает и находку 11 приёмки этапа 1. Пункты, которые я сделал иначе, чем предложено, и то, чего не сделал, — ниже, отдельными разделами.

Как проверено:

| Что | Результат |
| --- | --- |
| `cargo test --workspace --locked` | 705 прошли, 0 упали, 1 пропущен (разовый замер этапа 1) |
| `sh scripts/ci.sh` | Все шаги прошли (прогон перед коммитом) |
| Новые тесты | 54. Каждый падал, когда ошибку возвращали в код: скрипт вне репозитория правит код, гоняет тесты, возвращает правку. 85 мутаций, поймано 83. Две не ловятся ничем, они ничего не меняют: `<` вместо `<=` на пределе 500 единиц (подпись ровно на пределе и так не режется) и ветка `depth == 1` в свёртке мест, у которой есть равносильный путь. После первого прогона три теста не падали ни на одной мутации (короткая подпись, использования после набора, вопрос по ушедшему тексту) и одна мутация жила (проверка текста отказа в `prepare-rename`): тесты усилены, образец получил строку `look`, повтор поймал всё |
| Порядок задач | `plugin_api`, `shell`, `commands`, `application` с `SEED` 101, 202, 303, 404, 505, 606, 707, 808: падений нет |
| WIT вне репозитория | `wasmtime::component::bindgen!` 51.0.0 в двух режимах (`default: async` тоже) — собирается. `js-component-bindgen` 2.19.1 и `tsc --strict` 7.0.2 на объявлениях и примере с новыми записями (`completion-edit`, `rename-answer.refused`, `signature-reason`, `indentation-changed`, `project.root` с `await`) — код возврата 0 |

## Находка → что сделано → чем проверено

### WIT (пункты 1–13)

| Находка | Что сделано | Чем проверено |
| --- | --- | --- |
| lsp С3, форматирование выделения | `format(…, range: option<range>)`; ядро передаёт `None`; команда — в backlog | `ed6_an_error_of_a_formatter_is_the_answer` и прежние тесты `format`; генерация `ar2_…` |
| lsp С4, отступ | Поле `document.indentation`, событие `indentation-changed(document)`; параметр `format` убран. Повторные смены склеиваются, последняя побеждает. Образец шлёт серверу отступ при открытии и при смене | `ed6_the_last_word_about_the_indentation_counts`, `ed6_the_server_knows_how_a_file_is_indented` |
| lsp С5, «вставить» и «заменить» | `completion-edit { new-text, insert, replace }` | Сценарий автодополнения `nav2_…`: оба диапазона у слова |
| lsp М1, причина сигнатур | `signature-reason { asked, typed(string), moved }` | Генерация, `tsc` |
| lsp М2, связанные места | `diagnostic.related: list<related-place>` | Генерация, сценарий диагностики |
| lsp М8, отказ в переименовании | `rename-check { possible, refused(message) }`, `rename-answer { edits, refused(message) }`; ядро проверяет, что текст у плагина есть (`strings.missing-text`), `Calls::refusal` даёт его на языке интерфейса. Образец отказывает ключевому слову и не-имени | `nav4_a_name_is_refused_in_the_language_of_the_user`, `nav4_a_name_that_is_not_possible_is_refused` |
| shell Б-1, каталог поиска | `search-options.directory`; `SearchResults::start` приводит путь и возвращает ошибку пути; корень равен «везде» | `nav7_a_search_may_be_limited_to_a_directory` |
| shell С-5, меню (PL-5) | Точка `menu-item { command, menu, group, order }`, `menu { editor, tool-window(id) }`, открыта сторонним; проверка идентификаторов; `CommandCatalog::menu` — порядок, название, серый пункт по условию, параметр `element` для узла окна | `pl5_a_menu_item_names_a_command_and_a_menu`, `pl5_a_menu_lists_its_items_by_groups_with_titles_and_availability`, сценарий `pl5_the_menu_of_the_editor_has_the_command_of_the_plugin` |
| shell С-7, lsp С7, `rescan` | `rescan(list<string>)`, пустой — весь проект; изменений в событии до 50 000; сверх — каталоги, не больше 100, вложенные свёрнуты к общим | `nav6_too_many_changes_are_the_directories_they_are_in`, `nav6_places_to_look_at_again_are_joined`, `pl6_changes_of_files_are_joined_up_to_the_limit` |
| shell С-8, значки | `tool-window.icon`, `icon.action(action-icon)`: project, structure, problems, find, search, settings, refresh, expand-all, collapse-all, previous, next, close. `project_tree` — `project` | Генерация; тесты `builtin` |
| shell С-9 (а), команда окна | `tool-window.toggle-command`; проверка при регистрации: команда того же плагина без обязательных параметров, в манифесте или внесённая раньше (`tool-windows.toggle-command`). `project_tree` и все тестовые плагины переведены | `ui4_a_tool_window_names_the_command_that_shows_it` |
| shell С-11, имя и выбор | `manifest.name-key` (`Registry::plugin_name`, проверка текста), `setting.choices`; значение файла не из списка не действует и видно в диагностике, `set` отказывает (`settings.not-a-choice`), неверный список — `settings.invalid-choices` | `ui6_a_plugin_has_a_name`, `ui6_the_choices_of_a_setting_are_values_of_it`, `ui6_a_value_that_is_not_one_of_the_choices_is_not_used`, `ui6_a_setting_is_set_to_one_of_its_choices` |
| shell М-6, команда с аргументами | `search-target.command(command-target { command, arguments })` | `pl10_a_result_runs_a_command_with_arguments` |

### Текст WIT и поведение ядра (пункты 14–26)

| Находка | Что сделано | Чем проверено |
| --- | --- | --- |
| lsp С1, `project.root` со ссылками | `root` — `async func`, настоящий путь, ищется в фоне один раз; процесс без каталога стартует в нём; файл узнаётся по обоим путям, в том числе в `processes.untrusted` | `nav4_the_root_of_the_project_has_no_symbolic_links` (диск не читается в вызывающем потоке), `pl9_the_root_is_an_absolute_path`, `sec2_the_project_is_recognized_by_its_real_path` |
| lsp С2, событие обгоняет запрос | Ход плагина занят, пока обработчик запроса не дошёл до первого `await` (не дольше `Limits::start`, дальше `give_up`). Образец сверяет версию и шлёт вопрос под одной блокировкой, иначе `documents.stale` | `nav4_an_event_does_not_overtake_the_beginning_of_a_request`, `rel1_a_request_that_does_not_return_does_not_hold_the_events`, сценарий `nav4_a_question_about_a_text_that_is_gone_is_not_asked` |
| shell С-12, команда обгоняет события | Команда плагина с `document-listener` начинается после прежних событий и держит ход так же | `nav3_a_command_of_a_plugin_that_listens_to_documents_comes_after_the_events`, сценарий `nav3_usages_are_looked_for_in_what_was_typed` |
| shell С-1, `apply` без версии | Без версии — текст на диске; открыт с несохранённым — `documents.stale`, без него — правится документ | `pl7_edits_of_the_file_on_the_disk_do_not_touch_another_text` |
| shell С-3, обязанности `apply` | В WIT и справочнике: брошенный вызов доходит до конца; диск, потом редакторы, при отказе диск возвращается (кроме изменённых другими); undo возвращает только нетронутые файлы; `documents.busy` при композиции. `MemoryDocuments` ведёт себя так же: своя задача, `hold_apply`, `set_composing`, `undo(path)` | `pl7_edits_are_made_when_nobody_waits_for_them`, `pl7_the_disk_is_taken_back_when_an_editor_refuses`, `pl7_undo_leaves_the_files_that_were_changed_since` |
| lsp М7, shell М-1, переводы строк | Фраза у `text-edit`; `positions::line_break`, `with_line_breaks`; `MemoryDocuments` приводит | `pl7_the_line_breaks_of_a_text_become_the_ones_of_the_file`, сценарий `pl7_new_text_has_the_line_breaks_of_the_file` (CRLF и одиночный `\r`) |
| lsp М9, переименован или удалён | Фраза у `document-event`; `MemoryDocuments::rename_file`, `delete_file` | `pl6_a_document_follows_its_file` |
| lsp С6, ошибка `format` | Ошибка — конец цепочки; «не мой файл» — `none` | `ed6_an_error_of_a_formatter_is_the_answer` |
| lsp С8, процессы | Фразы у `start` и `kill`, обязанности шага 6 в справочнике (пункты 9–12) | Текст; настоящей службы нет (шаг 6) |
| shell С-6, `limit` | Фраза: остаются добавленные первыми, источник с разным `rank` отдаёт лучшие первыми; образец сортирует весь список | `nav6_of_too_many_results_the_first_ones_are_kept`, сценарий `nav6_files_are_found_in_parts_until_the_next_key` (предел 1) |
| shell С-10, `shift shift` | Фраза в `keymap.wit`; `keys.rs`: пара модификатора — два нажатия без модификаторов, всё прочее с одиночным модификатором — ошибка «a modifier alone can only be doubled»; `Keys::doubled_modifier` | `nav6_a_modifier_is_doubled_only_as_the_whole_of_the_keys` |
| shell М-5, длина подписи | `crates/core/src/labels.rs`: больше 500 единиц UTF-16 — часть вокруг первого совпадения, `matches` сдвинуты; у результата поиска и узла дерева, у подписи и `detail`, в потоке плагина | `ar4_a_short_label_stays_as_it_is`, `ar4_a_long_label_is_cut_around_its_first_match`, `ar4_the_beginning_stays_while_the_match_is_near`, `rel1_matches_that_are_not_in_the_label_do_no_harm`, `ar4_a_long_line_is_cut_around_what_was_found`, `ar4_the_labels_of_a_tree_are_bounded` |
| shell М-11, язык в условии | `editor-language` в `keymap.wit` и `key_contexts::EDITOR_LANGUAGE`; значение даёт шаг 3 | Тест списка ключей в `crates/app/tests/shell/contexts.rs` |

### Ядро, образцы, тесты (пункты 27–29)

| Находка | Что сделано | Чем проверено |
| --- | --- | --- |
| shell С-2, `in_sequence` | Каждый диапазон — тот, что он значит (позиция за концом строки, внутри пары); если правка склеивает `\r` и `\n`, правки сливаются в одну | `pl7_edits_in_sequence_make_what_they_make_together` (таблица), `pl7_random_edits_in_sequence_make_what_they_make_together` (20 000 случайных раундов с кириллицей, эмодзи, ZWJ, `\r\n`, одиночным `\r`) |
| shell С-4, порядок ввода | Решение 0022: `add_main_thread_command`, `RunCommand` на корне окна выполняется сразу; общий обработчик и палитра — тоже в главном потоке; из других потоков — `MainThreadCommands` и `serve`; условие и учёт — `CommandCatalog::run_here`. Переведены `ui.find-action` и `app.quit` | `ui1_a_command_of_the_core_is_done_between_the_keys_around_it` (буквы и команда подряд без ожидания), `ui1_the_keys_that_were_held_back_keep_their_order` (задержанные началом аккорда), `ui4_what_is_typed_right_after_the_keys_of_the_palette_is_its_query`, `ar4_a_command_of_a_plugin_does_not_hold_the_keys_back`, `ui1_a_command_of_the_core_obeys_its_condition`, `ui4_other_threads_ask_the_window_to_do_a_command_of_the_core`, `ag6_without_a_window_a_command_of_the_core_is_refused`, `ui1_the_action_runs_a_command_of_the_core`, `ag6_a_command_of_the_core_that_is_not_there_is_refused`, `ar4_a_command_that_is_run_here_is_checked_and_counted` |
| shell М-4, пробелы | Для вида `text` пуст только пустой запрос | `nav7_spaces_are_looked_for_in_texts_only` |
| shell М-8, слабые тесты | Сценарий быстрого набора считает вызовы плагина (`registry.stats`): два, первый и склеенный (`ar4_fast_typing_costs_the_plugin_two_calls_and_loses_nothing`); поиск с разным `rank` и пределом 1 | Мутация «склейка выключена» роняет сценарий |
| shell М-9, обрезка до рассылки | Событие режется один раз до цикла по слушателям | Прежние тесты склейки |
| shell М-12, паника образца | Образец ищет в самой строке посимвольно, без смещений нижнего регистра | Сценарий с файлом `İя.ts` и запросом `Я` |

### Справочник и записи (пункты 30–34)

| Находка | Что сделано |
| --- | --- |
| lsp С9 | Раздел справочника «Символы и использования до первого открытого файла»; проверка — шаг 7 |
| lsp М6, shell М-2, М-3, М-7, ответ 3 | Обязанности слоя документа 8, 10, 11 (композиция, один файл под двумя именами, полоса конфликта во вкладке); абзац о нечётком сравнении в разделе поиска; окно Structure — плагин ядра |
| lsp М10, shell М-10 | 0021, раздел «К этапу 4» |
| lsp М3, М4, М5 | Строки в `docs/backlog.md` |
| План: PL-8 и PL-11 | Раздел «Отступления от плана» в `report-step-2.md` |

## Сделано иначе, чем предложено

1. **`project.root` стал `async func`**, а не «найти до регистрации плагинов». Поиск настоящего пути читает диск, а диск может висеть; при запуске он шёл бы в главном потоке до первого кадра (AR-4). Подпись меняется (`root().await`), но пункт 14 и так даёт последнее окно для смены подписей.
2. **Смена отступа — событие документа** `indentation-changed`, а не, например, повтор `opened`: текст тот же, а `opened` заставил бы плагин слать серверу весь файл. Повторные смены склеиваются.
3. **`limit`** — вариант «остаются добавленные первыми» из пункта 23, без кучи в ядре. Держа лучшие `limit` в ядре, нельзя ответить «хватит» никому, пока источник не перебрал всё; Find in Files по одной букве перебирал бы весь проект. Источнику имён сортировка ничего не стоит, он держит список целиком. Записано в 0021.
4. **`rescan` после потерянных событий — пустой список (весь проект)**: что пропало, неизвестно. Каталогов в одном `rescan` не больше 100, лишние сворачиваются к общим, а свёрнутые до верхнего уровня — весь проект.
5. **`fn fn` не принимается**: двойное нажатие Fn системы занимают сами (диктовка, смена раскладки). Ошибка подсказывает добавить клавишу.
6. **Ход среди событий держит и команда плагина с `document-listener`** (пункт 16), тем же способом, что запрос: до первого `await`, а не до конца. Команда до 5 с держала бы набор.
7. **Пункт меню без своей команды не прячется** по условию, а серый; команда меню окна получает узел параметром `element` (`core::ELEMENT`). Без этого «переименовать этот файл» из дерева не сделать.
8. **Команды ядра в главном потоке (пункт 28).** Реестр функций живёт в `crates/ui`, а не в ядре: ядро не знает `Window`. Корень окна обрабатывает `RunCommand` сам — так задержанные началом аккорда клавиши (GPUI отдаёт их все в одном цикле) не обгоняют команду. Отложенный вызов из общего обработчика этого не давал. Переведены `ui.find-action` и `app.quit`; действия редактора переводит шаг 4. Паника такой команды — ошибка `call.panic`, приложение работает дальше.
9. **Окно инструмента называет команду своего плагина**, команда вносится раньше окна или вместе с ним. Снять команду отдельно (`withdraw`) по-прежнему можно, окно тогда остаётся без неё: проверка — только при добавлении (строка в backlog).
10. **Подпись режется у результатов поиска и узлов дерева**, как сказано в находке; у `list-item` нет, хотя риск тот же (строка в backlog: это вне пункта 25).
11. **`Problem.expected` в настройках — `Box<str>`**, а не `Cow`: иначе ошибка настроек выросла до 128 байт, и clippy (`result_large_err`) отказал.

## Не сделано и не проверено

- Настоящих служб `documents` и `processes` нет: обязанности `apply` (порядок записи, возврат, undo по группе), композиция метода ввода, брошенный `start`, `kill` без чтения проверены только на подставных `MemoryDocuments` и `MemoryProcesses`. Настоящие делают шаги 3 и 6; список обязанностей — в справочнике.
- Раздел про символы до первого открытого файла на настоящем `tsc --lsp` мной не проверен: опирается на пробы p1 и p9 проверки. Проверка — шаг 7.
- Распознавание `shift shift` в GPUI и его показ — не моя часть (`crates/ui`, шаг 8); ядро только разбирает запись.
- Меню не рисуется: точка, проверка и список готовы, рисует шаг 4.
- Команды редактора в главный поток не переведены: их ещё нет, это шаг 4. Механизм и тесты на нём готовы.
- Окон с проектами несколько: функция команды ядра одна на приложение. С несколькими окнами `ui.find-action` должен брать окно из аргумента (0022, «Ограничение»).
- Отмена в QuickJS и экспорты мира — только записи к этапу 4, ничего не проверено.
- Windows: пути и ссылки на корень проверены только на macOS.

## Что изменено за пределами своих каталогов

| Файл | Что и почему |
| --- | --- |
| `crates/ui/src/commands.rs`, `commands/main_thread.rs`, `commands/runner.rs`, `main_window.rs`, `find_action.rs`, `plugin.rs`, `lib.rs` | Пункт 28 (0022) |
| `crates/ui/src/key_contexts.rs` | Ключ `editor-language` (пункт 26) |
| `crates/ui/locales/en.toml`, `crates/editor/locales/en.toml`, `crates/editor/src/plugin.rs` | `name-key` плагинов `ui` и `editor` |
| `crates/app/src/application.rs`, `plugin.rs` | `app.quit` — команда главного потока; `MainThreadRequests` вместо канала палитры |
| `crates/app/tests/{shell,commands,application,settings,window.rs,runtime.rs}`, `crates/app/examples/shell` | Новые поля записей; новые тесты `shell/main_thread.rs` и в `commands/bridge.rs` |

Новых зависимостей нет, корневой `Cargo.toml`, `Cargo.lock`, `deny.toml`, `scripts/`, `third_party/` и `prototype/` не тронуты.

## Вопросы владельцу

Нет. Решения, которые он может изменить: пункт 3 раздела «Сделано иначе» (кто держит лучшие результаты) и пункт 1 (`root` асинхронный).
