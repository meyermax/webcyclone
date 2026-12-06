# Этап 5, шаг 2: таблица методов

Дата: 2026-12-06. Ветка `s5-methods`, начата на `38108eb`. Требования: AG-1, AG-2, AG-3, AG-5, AG-6, AG-7, AR-1, AR-2, AR-4, QA-1, QA-2. Запись решения — `docs/decisions/0092-control-api-methods.md`.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок) | Нет |
| `crates/core/src/error.rs` | 57 новых кодов `ErrorCode` одним блоком в конце перечисления, `ALL` (171 → 228) и `as_str`: `control.*` (26), `app.quitting`, `project.closed`, `project.not-open`, `project.ambiguous`, `docs.not-found`, `contract.unknown-point`, `documents.not-open`, `plugin.exists`, `changes.*` (19), `recording.*` (4) |
| `Cargo.toml` корня | Зависимости рабочего пространства `serde = "1.0.229"` (`derive`) и `schemars = "=1.2.3"` (`derive`, `std`) отдельным блоком; обе уже в дереве тех же версий |
| `Cargo.lock` | Только список зависимостей пакета `webcyclone-control-api`; новых пакетов нет |
| `crates/app/tests/policy/architecture.rs` | `CONTROL_API => Allowed::Only(&[CORE])` и строка комментария над ним (была «A placeholder until stage 5») |
| `crates/app/src/lib.rs` | `pub mod control;` вместо `use webcyclone_control_api as _;` |
| `scripts/update-plugin-api.sh` | Вторая команда: `WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test … -p webcyclone-control-api --test reference match_the_table`; две строки в шапке |
| `scripts/ci.sh`, `deny.toml`, `crates/app/Cargo.toml`, `application.rs` | Не менялись |
| `docs/backlog.md` | Две строки в конце: отметка списка кодов ошибок, структура конфликтов в ответе `keymap.*` |

Новое: `crates/control_api/src/` (таблица, 11 групп методов, обработчики, ошибки, запреты, справочник), `crates/control_api/methods.stamp`, `crates/control_api/tests/` (5 файлов), `crates/app/src/control/` (место обработчиков: 11 групп, `plugins/` — по файлу на шаг), `docs/agent/methods.md`, запись решения, этот отчёт.

## 2. Что сделано

- **Таблица** (`crates/control_api/src/table.rs`, `methods/`): метод — тип с `Spec` (типы входа и ответа и строка `Method`), группы объявляет макрос `methods!`. В строке: имя, сводка, текст для агента, вид `Read(&[Source])` / `Act(&[Effect])`, область (`Application` / `Project` с параметром `project`), где исполняется (`Main`, `Snapshot`, `Server`, `Long`), схемы JSON Schema 2020-12 из `schemars` (вход — объект без `$ref`, отказ на лишнее поле), пределы входа, ответа и времени, пример входа и ответа (тест читает их типами метода), коды ошибок метода, версия появления. Для `Act` — `Effect::configuration()`: какие пути каталога настроек метод может менять (шагу 6 — что коммитить).
- **28 методов этапа** с типами и текстами, без исполнения (раздел 3).
- **Место для исполнения** (`handler.rs`, `crates/app/src/control/`): `Handlers<Cx>` с `main`/`long`/`snapshot`/`server`, `Call` (агент одной печатной строкой по `core::shown`, лицо, проект, срок, отмена), `Pending`/`Reply` для долгих методов, ответ сериализуется на потоке сервера. В приложении — файл на группу, `plugins/` — файл на шаг; `control::handlers()` не меняется. `NOT_YET` — единственный список «ещё не исполнено», по записи на шаг. Обработчиков-заглушек нет: ни один метод пока не отвечает.
- **Ошибки** (`errors.rs`): класс JSON-RPC, «`<код>: <сообщение>`», `ApiError` целиком в `data` (с `source` для ошибки плагина); 57 кодов в `core::ErrorCode`; `errors::ABOUT` — место, смысл, что ожидалось, как исправить для каждого кода API (данные страницы ошибок шага 9).
- **Версия** `API_VERSION = "0.1.0"`, отметка форм методов `methods.stamp` и правило совместимости (запись решения, раздел 6; шапка справочника).
- **Запреты** (`policy.rs`): `allow` для `--safe-mode`; закрытые перечни `Source` и `Effect`; `table_problems` по словам имени и схем.
- **Справочник** `docs/agent/methods.md` из таблицы: только методы с обработчиком — сейчас без методов; обновление — `sh scripts/update-plugin-api.sh`.

## 3. Полный перечень методов

Порядок — порядок справочника и инструментов MCP. «Проект» — метод области `Project` (параметр `project`). Где исполняется: `Main` — главный поток, отвечает сразу; `Snapshot` — поток сервера по снимку главного; `Server` — поток сервера; `Long` — начинается на главном потоке, отвечает позже.

| Метод | Вид: что читает или меняет | Область | Где | Время | Шаг |
| --- | --- | --- | --- | --- | --- |
| `app.info` | чтение: процесс | приложение | `Snapshot` | 2 с | 3 |
| `docs.list` | чтение: документация | приложение | `Server` | 2 с | 9 |
| `docs.get` | чтение: документация | приложение | `Server` | 2 с | 9 |
| `contract.list` | чтение: контракт плагинов | приложение | `Server` | 2 с | 9 |
| `contract.get` | чтение: контракт плагинов | приложение | `Server` | 2 с | 9 |
| `documents.list` | чтение: открытые документы | проект | `Main` | 2 с | 4 |
| `documents.text` | чтение: открытые документы | проект | `Long` | 5 с | 4 |
| `diagnostics.list` | чтение: диагностика | проект | `Long` | 5 с | 4 |
| `plugins.list` | чтение: плагины | проект | `Main` | 2 с | 4 |
| `plugins.log` | чтение: плагины | проект | `Main` | 2 с | 4 |
| `plugins.create` | действие: папка глобального плагина | приложение | `Long` | 30 с | 5 |
| `plugins.reload` | действие: код плагина | проект | `Long` | 60 с | 5 |
| `plugins.freeze` | действие: папка глобального плагина | проект | `Long` | 60 с | 5 |
| `plugins.unfreeze` | действие: папка глобального плагина | проект | `Long` | 60 с | 5 |
| `plugins.test` | действие: воспроизведение записей | проект | `Long` | 300 с | 8 |
| `commands.list` | чтение: реестр проекта | проект | `Main` | 2 с | 5 |
| `commands.execute` | действие: команда | проект | `Long` | 15 с | 5 |
| `settings.list` | чтение: реестр проекта | проект | `Main` | 2 с | 5 |
| `settings.set` | действие: файл настроек | проект | `Long` | 15 с | 5 |
| `settings.reset` | действие: файл настроек | проект | `Long` | 15 с | 5 |
| `keymap.bind` | действие: файл раскладки | проект | `Long` | 15 с | 5 |
| `keymap.unbind` | действие: файл раскладки | проект | `Long` | 15 с | 5 |
| `changes.list` | чтение: история конфигурации | приложение | `Long` | 30 с | 6 |
| `changes.commit` | действие: коммит правок агента | приложение | `Long` | 30 с | 6 |
| `changes.rollback` | действие: откат | приложение | `Long` | 60 с | 6 |
| `recording.start` | действие: запись плагина | проект | `Long` | 10 с | 7 |
| `recording.stop` | действие: запись плагина | проект | `Long` | 30 с | 7 |
| `recording.list` | чтение: записи плагина | приложение | `Long` | 10 с | 7 |

Вход и ответ каждого — в коде групп (`crates/control_api/src/methods/*.rs`, типы с описаниями, которые становятся `description` схем) и на странице, которую даёт `reference::page(table::all())` (тест `ag7_the_page_of_a_method_has_its_text_schemas_example_and_errors` её проверяет); кратко:

| Метод | Вход | Ответ |
| --- | --- | --- |
| `app.info` | — | `pid`, `version`, `api_version`, `contract_version`, `safe_mode`, `projects` |
| `docs.list` / `docs.get` | — / `path?` | `pages[{path, title}]` / `{path, text}` |
| `contract.list` / `contract.get` | — / `name` | `version`, `points[{name, kind, summary}]` / `{name, kind, summary, text, manifest?{table, schema}, functions[{name, text, declaration, permission?}]}` |
| `documents.list` | — | `documents[{path, language, version, modified}]`, `active?{path, version, selection, caret}` |
| `documents.text` | `path` | `{path, version, modified, text}` |
| `diagnostics.list` | `path?`, `severity?`, `limit?` (1000, ≤ 10000) | `files[{path, provider, version?, diagnostics[{range, severity, message, code?, source?, tags, related}]}]`, `truncated` |
| `plugins.list` | — | `plugins[{id, name, version?, origin, state, error?, frozen, draft_differs, folder?, owner?, problems, permissions[{text, granted, new, dangerous}], asking, account{calls, errors, total_microseconds, worst_microseconds, memory_bytes?, reloads, last_error?}}]` |
| `plugins.log` | `plugin`, `count?` (100, ≤ 1000) | `{plugin, lines[{level, text}]}` |
| `plugins.create` | `id`, `name?` | `{id, folder, files, change}` |
| `plugins.reload` / `.freeze` / `.unfreeze` | `plugin` | `{plugin: <как в plugins.list>, change?}` |
| `plugins.test` | `plugin`, `recordings?` | `{plugin, passed, recordings[{name, passed, calls, differences[{kind, place, expected?, found?, message}]}]}` |
| `commands.list` | `plugin?` | `commands[{id, title, plugin, parameters[{name, kind, required}], condition?, available, action, keys[{keys, context?, layer, plugin?, line?}], closed?}]` |
| `commands.execute` | `command`, `arguments{имя: значение}` | `{command, milliseconds, change?}` |
| `settings.list` | `prefix?` | `settings[{key, kind, default, value, origin, description, choices[{value, title}], plugin}]`, `file?` |
| `settings.set` / `.reset` | `key`, `value` / `key` | `{key, value, origin, change?}` |
| `keymap.bind` / `.unbind` | `command`, `keys`, `context?`, `platforms?` / `command`, `keys` | `{command, keys[…], notes, change}` |
| `changes.list` | `limit?` (20, ≤ 1000) | `changes[{id, time, kind, by, agent?, method?, subject, paths, rolled_back_by?}]` |
| `changes.commit` | `plugin?` или `paths?`, `message` | `{change, paths, found}` |
| `changes.rollback` | `change?` или `since?` | `{change, rolled_back, paths, plugins}` |
| `recording.start` | `plugin`, `name?` | `{plugin, recording}` |
| `recording.stop` / `recording.list` | `plugin` | `{plugin, recording{name, calls, bytes, ended?}, change?}` / `{plugin, recordings[…]}` |

Ключи ответа — `snake_case`, как у пробы канала (`rolled_back_by`, а не `rolledBackBy` из отчёта репозитория); значения перечислений — через дефис (`waits-for-permissions`).

## 4. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. `cargo test -p webcyclone-control-api` — 28 тестов в 5 файлах (`table` 7, `policy` 4, `errors` 4, `handlers` 8, `reference` 5), все проходят; `cargo test -p webcyclone-app --lib control` — 1 тест, проходит.

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1, AG-1: у каждого метода имя, текст, схемы-объекты 2020-12 без `$ref`, отказ на лишнее поле, пределы, пример, который читают его типы, версия | `table::ag1_every_method_has_a_text_object_schemas_limits_and_an_example_its_types_read` | Проходит; 28 методов |
| П. 1: генерация и разбор из таблицы, без второго списка имён | Имена есть только в строках групп; `NOT_YET` ссылается на типы (`name::<m::app::AppInfo>()`), опечатка — ошибка компиляции; `table::find`/`all`/`answering` — единственные поиски | Просмотр кода |
| П. 1: для `Act` — что меняет в каталоге настроек; ответ называет коммит | `table::ag3_ag4_a_method_that_writes_the_configuration_answers_its_change`; `policy::ag5_the_closed_lists_are_the_ones_the_owner_allowed` (пути — только конфигурация) | Проходят |
| П. 2, AG-2, AG-3: все методы этапа | `table::ag2_ag3_every_thing_to_read_and_every_action_has_a_method` — каждый источник чтения и каждое действие закрытых перечней есть у метода | Проходит |
| П. 2: правило имён и имена инструментов MCP | `table::ag1_the_names_fit_the_tools_of_mcp_and_wrong_ones_are_refused` (8 неверных имён отвергнуты, после замены `.` и `-` на `_` имена различны) | Проходит |
| П. 2: параметр `project` | `table::ag1_a_method_of_a_project_takes_project_and_a_method_of_the_application_refuses_it`, `handlers::ag1_a_call_of_a_project_finds_its_project` | Проходят |
| П. 3: интерфейс обработчика, вход типом, ответ вне главного потока | `handlers::ag1_a_handler_gets_its_typed_input_and_the_answer_is_written_where_it_is_sent`, `…_a_handler_that_runs_elsewhere_than_its_row_says_is_refused`, `…_a_method_has_one_handler`, `…_a_snapshot_method_answers_from_what_the_main_thread_said` | Проходят |
| П. 3: отмена и срок, долгий метод | `handlers::ar4_a_long_method_answers_later_and_sees_its_cancellation`, `ar4_a_call_past_its_deadline_starts_nothing` | Проходят |
| П. 3: агент — одна печатная строка (`core::shown`) | `handlers::ag1_an_agent_is_named_by_one_printable_line` | Проходит |
| П. 3: метод отвечает ⇔ его нет в `NOT_YET`; список — методы таблицы по шагам | `crates/app/src/control` `ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait`; `table::ag1_the_methods_that_wait_are_methods_of_the_table_by_their_steps` | Проходят |
| П. 4, AG-6: формат ошибки JSON-RPC | `errors::ag6_an_error_rides_in_json_rpc_with_its_class_its_line_and_the_whole_error`, `ag6_the_class_says_who_is_to_blame`; `table::ag6_parameters_that_do_not_fit_are_refused_with_the_place_and_the_fix` | Проходят |
| П. 4: коды в одном списке ядра, не повторяются, каждый код API объяснён | `errors::ag6_the_codes_of_the_control_api_are_in_the_one_list_of_the_core`, `ag6_ag7_every_code_of_the_control_api_is_in_the_reference_of_errors`; тест ядра `ag6_codes_are_unique_and_look_like_area_and_reason` (228 кодов) | Проходят |
| П. 5: версия и отметка | `reference::ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table` (падает при изменённой форме без новой версии), `ag1_a_changed_shape_needs_a_greater_version`, `ag1_a_new_word_in_a_description_is_no_new_shape` | Проходят |
| П. 6, AG-5: `--safe-mode`, закрытые перечни, добавленный метод ловится | `policy::ag5_safe_mode_allows_only_the_methods_that_read`, `ag5_the_table_has_no_method_closed_to_an_agent`, `ag5_the_closed_lists_are_the_ones_the_owner_allowed`, `ag5_a_method_added_to_grant_trust_switch_on_answer_or_read_a_secret_is_caught` (8 добавленных методов пойманы) | Проходят |
| П. 7, AG-7: справочник, свежесть, обновление | `reference::ag1_ag7_…_match_the_table`, `ag7_the_page_of_a_method_has_its_text_schemas_example_and_errors`, `ag1_the_check_becomes_an_update_only_on_purpose`; `sh scripts/update-plugin-api.sh` пишет страницу и отметку | Проходят; правку шапки страницы без обновления тест поймал при работе: «docs/agent/methods.md is not what the table of methods gives, run `sh scripts/update-plugin-api.sh`» |
| П. 8, AR-1: `control_api` зависит только от ядра | `crates/app/tests/policy/architecture.rs` в шаге «tests» `ci.sh` | Проходит (раздел 12) |
| QA-1 | `sh scripts/ci.sh` | Все шаги прошли (раздел 12) |

## 5. Новые тесты и проверка возвратом ошибки

Каждая ошибка возвращена в код по одной сценарием в scratchpad (`mutations.py`): файл копируется, правится, запускается один тест, файл восстанавливается из копии с новым временем изменения. **Пойманы все 30.** Три теста сначала падали с неясными словами (`unwrap_err` на `Ok`, `plugins.create: ()`) — их сообщения переписаны, мутации повторены.

| № | Возвращённая ошибка | Тест | Что сказал |
| --- | --- | --- | --- |
| 1 | `inline_subschemas = false` | `ag1_every_method_has_…` | `docs.list: the output has $ref` |
| 2 | Правило имён пускает `_` | `ag1_the_names_fit_…` | `plugins.list_all passed` |
| 3 | `plugins.reload` объявляет `Command` вместо `PluginCode` | `ag2_ag3_every_thing_…` | `nothing does PluginCode` |
| 4 | У ответа `keymap.*` нет поля `change` | `ag3_ag4_a_method_that_writes_…` | `keymap.bind: changes the configuration and does not say which change` |
| 5 | `take_project` не вынимает `project` | `ag1_a_method_of_a_project_takes_project_…` | `left == right` failed |
| 6 | Параметры массивом читаются | `ag6_parameters_that_do_not_fit_…` | `["acme.hello"] was read as PluginsLogInput {…}: it must be refused` |
| 7 | Метод дважды в `NOT_YET` | `ag1_the_methods_that_wait_…` | `documents.list waits twice` |
| 8 | `allow` не смотрит на `--safe-mode` | `ag5_safe_mode_allows_only_…` | `plugins.create acts and is allowed in --safe-mode` |
| 9 | Метод переименован в `plugins.enable-again` | `ag5_the_table_has_no_method_closed_…` | `name plugins.enable-again speaks of enable, which is closed to an agent (AG-5)` |
| 10 | `Effect::Command` может писать `../webcyclone-data/plugin-permissions.toml` | `ag5_the_closed_lists_…` | `Command: ../webcyclone-data/plugin-permissions.toml` |
| 11 | Проверка слов не смотрит в свойства схем | `ag5_a_method_added_…` | `plugins.switch: []` (поле `enabled` не поймано) |
| 12 | `error.message` без кода | `ag6_an_error_rides_…` | `right: "plugin.not-found: there is no plugin acme.nope"` |
| 13 | `control.cancelled` — класс −32000 | `ag6_the_class_says_…` | `left == right failed: control.cancelled` |
| 14 | Нет объяснения `recording.none` | `ag6_ag7_every_code_…` | `not in errors::ABOUT: ["recording.none"]` |
| 15 | Два кода ядра с одной строкой | `ag6_the_codes_…_in_the_one_list_of_the_core` | `left == right` failed (длины) |
| 16 | `Handlers::methods` называет методы без обработчика | `ag1_a_handler_gets_its_typed_input_…` | `left == right` failed |
| 17 | Регистрация не сверяет, где исполняется | `ag1_a_handler_that_runs_elsewhere_…` | `test did not panic as expected` |
| 18 | Второй обработчик метода принимается | `ag1_a_method_has_one_handler` | `test did not panic as expected` |
| 19 | `may_start` не видит отмены | `ar4_a_long_method_answers_later_…` | `nothing starts after a cancellation` |
| 20 | `may_start` не видит срока | `ar4_a_call_past_its_deadline_…` | `assertion failed: !late.may_start()` |
| 21 | `snapshot` регистрирует как `Server` | `ag1_a_snapshot_method_answers_…` | `the handler of app.info runs as Server, the table says Snapshot` |
| 22 | Имя агента не проверяется | `ag1_an_agent_is_named_…` | `"two\nlines": … Agent("two\nlines")` |
| 23 | Без `project` берётся первый из нескольких | `ag1_a_call_of_a_project_finds_…` | `two projects are open, none is named, and "/a/shop" was taken` |
| 24 | Новое поле входа `plugins.log` без новой версии | `ag1_ag7_…_match_the_table` | `methods.stamp: the methods changed and API_VERSION is still 0.1.0: plugins.log changed. Raise it …` |
| 25 | Обновление включается словом `true` | `ag1_the_check_becomes_…` | `` `true` `` |
| 26 | Удалённый метод не замечается | `ag1_a_changed_shape_…` | `unwrap_err() on an Ok value` |
| 27 | Описания входят в форму | `ag1_a_new_word_…` | форма с `"description":"The last lines…"` |
| 28 | Страница без кодов метода | `ag7_the_page_of_a_method_…` | `plugins.log: plugin.not-found` |
| 29 | У `app.info` обработчик, а он в `NOT_YET` | `ag1_ag7_a_method_has_a_handler_…` (приложение) | `app.info has a handler and is in NOT_YET (step 3): remove it there` |
| 30 | `app.info` убран из `NOT_YET` без обработчика | то же | `app.info has no handler and is not in NOT_YET: an agent would see a method that does not answer` |

Не проверены возвратом ошибки: что исключение `_` в сопоставлении `ag5_the_closed_lists_…` не даёт собрать тест при новом варианте (это компилятор, а не утверждение теста); что справочник называет классы −32700 и −32600 (текст шапки сверяет тест свежести, а не смысл).

## 6. Что нужно шагам 3–9

Общее для всех: обработчик — в своём файле `crates/app/src/control/…` (`register` своей группы), регистрация — `handlers.main::<M>(…)` / `long` / `snapshot` / `server` по полю `runs` строки (иначе приложение не стартует — `assert` в `Handlers::add`); убрать свою запись из `control_api::NOT_YET` и запустить `sh scripts/update-plugin-api.sh` (страница `docs/agent/methods.md` получит методы). Тексты ошибок — из `control_api` или ядра: тест QA-4 запрещает тексты ошибок в `crates/app/src`. Изменить схему метода — поднять `API_VERSION` (тест отметки), лучше не менять: схемы подобраны так, чтобы исполнить их без правки.

| Шаг | Что взять из таблицы | Что сделать самому |
| --- | --- | --- |
| 3. Канал | Разбор запроса: `table::find` → `errors::unknown_method`, если метода нет или у него нет обработчика; `policy::allow(method, safe_mode)`; предел `method.limits.input` до чтения; `method.take_project` → `project::resolve(…, &snapshot.projects)`; `Call::new(agent, face, project, now + limits.time)` и `Cancel` на время вызова; `(handler.read)(params)`; запуск по `Run`; `Answer::into_value()` на потоке сервера и предел `limits.output` (`control.answer-too-large`); ошибка — `errors::to_rpc` (не-JSON — `to_rpc_of(class::PARSE_ERROR, …)`). Список инструментов MCP и справка `ctl` — `Handlers::methods()`, `input_schema()`, `output_schema()`, `kind.is_read()` → `readOnlyHint`. Коды `control.*`, `app.quitting`, `project.*` и их объяснения уже есть | Обработчик `app.info` (`snapshot`, файл `control/app.rs`); откуда имя агента (`Agent::new`: `clientInfo.name` у MCP, флаг или переменная у `ctl`, поле запроса у сокета — решить); при необходимости — поля `Snapshot` |
| 4. Чтение | `documents.*`, `diagnostics.list`, `plugins.list`, `plugins.log`; типы ответа повторяют `documents.wit`, `diagnostics.wit`, `plugins.wit` по полям | Найти сторы проекта по корню из `Call::project` (`DocumentStore`, `DiagnosticsStore`, `PluginsService`); `documents.text` и `diagnostics.list` — `Long`: снимок на главном потоке, копия текста и перевод в фоне; `documents.text` — только документ проекта (`project.outside-root`), не открыт — `documents.not-open`; перевод `api::plugins::PluginSummary` в `plugins::Plugin` (`state` + `error` вместо варианта с данными) |
| 5. Действия и запреты | `commands.*`, `settings.*`, `keymap.*`, `plugins.create/reload/freeze/unfreeze`; поле `closed` у `commands.list` и коды отказов `commands.execute`; `Effect::configuration()` — что метод может записать | `policy::may_execute` в `policy.rs` (13 команд «только человек», ответы подтверждений, `editor.cut/copy/paste`) и тест на каждую через все лица; вызывающий `Agent` в реестре ядра (отчёт канала, вопрос 2 владельцу); **запись `keymap.toml`** — ядро файл только читает: писатель с сохранением остального, как у `SettingsStore`; шаблон SDK в бинарнике (`plugin-sdk/template` и `webcyclone.d.ts`), замена `author.my-plugin` и имени; `change` — через репозиторий шага 6; `control.project-plugin` для заморозки и разморозки плагина проекта; в ответах `plugins.*` — плагин после действия |
| 6. Репозиторий и откат | `changes.*` с типами элемента списка из отчёта репозитория; 19 кодов `changes.*` с объяснениями; `REPOSITORY_ERRORS` — отказы любого метода, который пишет конфигурацию (справочник называет их сам) | Крейт репозитория, обработчики `changes.*` (`Long`, `git` на своём потоке); обёртка `change(агент, метод, пути, запись)` для методов шага 5, пути — `Effect::configuration()`; коммит изменения настроек командой (`Effect::Command`) |
| 7. Запись | `recording.start/stop/list`, `Effect::Recording` (путей нет, пока шаг 7 не решит, где записи), коды `recording.already-on`, `.not-on`, `.not-found`, `.none` | **Сверить типы с отчётом пробы записи**: к моему последнему `git merge main` его в `main` не было. Новое необязательное поле — младшая цифра версии; другое — старшая. Решить место записей и дописать пути в `Effect::configuration()` |
| 8. Воспроизведение | `plugins.test` (файл `control/plugins/test.rs`), виды расхождений по решению 3 плана | Форма `expected`/`found` и текст `place` по формату записи шага 7 |
| 9. Документация | `docs.list/get`, `contract.list/get`; `reference::methods_page()` — страница `methods.md`; `errors::ABOUT` — данные кодов API | Страницы в бинарнике; **выходы генератора для `contract.*`** (раздел 8); страница ошибок из `ABOUT`, таблицы кодов `GUIDE.md`, `plugin_typescript::Code` и строк хоста и движка (`plugin.out-of-memory`, `plugin.reads-no-files`, `plugin.too-slow`, …), тест «каждый код назван» |
| 10. Приёмка | `NOT_YET` пуст | Убрать `name` и `use … as m` из `not_yet.rs` вместе с последней записью (иначе предупреждение о неиспользуемом) |

## 7. Чего не хватило в ядре для AG-2 и AG-3

Поля, которые ядро дать не может, не обещаны:

| Метод | Не обещано | Почему |
| --- | --- | --- |
| `documents.list` | Выделения других редакторов, несколько кареток, видимая область, кодировка и переводы строк | `DocumentStore` держит одно выделение — редактора, у которого фокус или был последним (`set_active`), и `Document` без кодировки |
| `diagnostics.list` | Проблемы настроек, раскладки и плагинов | `DiagnosticsStore` хранит только опубликованное языковыми поставщиками; проблемы плагинов — в `plugins.list.problems`, раскладки — в `notes` у `keymap.*` |
| `plugins.list`, `plugins.log` | История вызовов, время по функциям, память встроенного плагина, журнал прошлых экземпляров | Учёт хоста — итоги с регистрации в проекте; `console` — 1000 строк экземпляра, после перезагрузки заново (`0081`, раздел 7) |
| `commands.list` | Описание команды кроме заголовка, последний запуск | В `commands.wit` у команды только ключ заголовка; `available` зависит от контекстных ключей окна проекта — приложение должно их дать (шаг 5) |
| `contract.*` | Всё, пока нет выходов генератора | Раздел 8 |
| `keymap.bind/unbind` | — (обещано, но ядру нужно дописать) | Ядро читает `keymap.toml` и не пишет его |

## 8. Выходы генератора для точек расширения (шаг 9)

Генератор `crates/plugin_api/bindgen` сейчас даёт типы Rust, привязки движка, мост хоста, читатель `plugin.toml`, объявления TypeScript и версию мира движка. Для `contract.list` и `contract.get` не хватает одного выхода — данных точек расширения, обновляемых тем же `sh scripts/update-plugin-api.sh` с тестом `…match_the_wit_files`, например `crates/plugin_api/src/points.rs` с константой (доступна `control_api` через `core::api` без новой зависимости):

1. Список точек: имя, вид (вклад — запись `manifest.wit`; обработчик — интерфейс, который мир экспортирует; служба — который импортирует), первая строка и весь текст документации WIT.
2. Для вклада — имя таблицы в `plugin.toml` и JSON Schema одной записи с ключами, как их пишет `plugin.toml` (генератор читателя манифеста эти записи и ключи уже обходит).
3. Для обработчика и службы — функции с документацией и объявлением TypeScript (генератор `webcyclone.d.ts` его уже пишет целым файлом; нужен по функции).

Разрешение функции (`permission`) берётся при ответе из `core::PERMISSION_RULES`, а не из WIT. Служба `plugins` (только встроенным) в список для агента не входит: SDK её не объявляет.

## 9. Зависимости и `cargo deny`

Новых пакетов в `Cargo.lock` нет. `control_api` берёт уже бывшие в дереве: `serde` 1.0.229 (MIT OR Apache-2.0), `serde_json` 1.0.154 (MIT OR Apache-2.0), `schemars` 1.2.3 и `schemars_derive` 1.2.3 (MIT; в дереве через `gpui-base`), `async-channel` 2.5 (Apache-2.0 OR MIT); для тестов — `futures-lite`. `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok (шаг «dependency policy» `ci.sh`, раздел 12). Отпечаток формы метода — FNV-1a своими шестью строками, без `sha2`.

## 10. Что не сделано и не проверено

- Ни один метод не исполняется — так задано: обработчики делают шаги 3–9. Страница `docs/agent/methods.md` без методов.
- **Не проверено**, что схемы годятся клиенту MCP: настоящий клиент на этих схемах не запускался (мост — шаг 3). Проба канала проверяла такие же схемы `schemars` на Claude Code.
- Сверка методов записи с отчётом пробы записи — не сделана: к последнему `git merge main` отчёта в `main` не было; осталась шагу 7.
- Выходы генератора для `contract.*` — описаны (раздел 8), не сделаны (шаг 9).
- Проверка запретов видит описание метода, а не его обработчик: обработчик, который объявил одно, а делает другое, она не поймает (запись решения, раздел 4).
- «Код не переиспользуется» проверен единственностью кодов в одной сборке; что удалённый код позже не получит другой смысл, тест не видит — строка в `docs/backlog.md`.

## 11. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Агент меняет только глобальные плагины: заморозка и разморозка плагина проекта через API — отказ `control.project-plugin` (папка в репозитории проекта, откат API её не вернёт); перезагрузка плагина проекта разрешена — файлов не меняет | Принять |
| 2. `plugins.unfreeze` через API — без подтверждения, которое видит человек в окне Plugins: у агента это коммит, и откат возвращает снимок | Принять |
| 3. `settings.set` меняет любую настройку файла пользователя, в том числе путь программы (`git.path`): это не разрешение плагину, а агент — тот же пользователь, что может запустить любую программу сам | Принять; иначе — закрытый список настроек в `policy` |
| 4. Проверка слов (раздел 4 записи) может однажды задеть честный метод: слово «answer», «token» в свойстве входа | Исключение — только решением владельца, строкой в записи решения |

## 12. CI

`git merge main` — «Already up to date» (`main` = `38108eb`). `sh scripts/ci.sh` из корня:

| Прогон | Итог |
| --- | --- |
| 1 | Упали 4 теста приложения, к `control_api` не относящиеся: `application diff::ar4_show_diff_does_not_wait_for_git` (записан в `docs/backlog.md` как нестабильный под нагрузкой) и три `application npm_real::*` («no "ended Some(0)]" in 30 s» — настоящий скрипт через оболочку пользователя); загрузка машины 21 (рядом станции). Все пять тестов `npm_real` и `diff` отдельно — 5 из 5 за 4,4 с |
| 2 | **Все шаги прошли: 2578 тестов, 11 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли. Загрузка 22–49 |

`npm_real::*` в `docs/backlog.md` как нестабильные не записаны: под нагрузкой полного прогона они ждут настоящую оболочку больше 30 с. Строку не добавлял — не моя задача; оркестратору стоит знать.

Процессов станции после прогонов нет: `ps` по пути рабочей копии, `cargo` и `nextest` — пусто (наблюдатели `tail` остановлены).
