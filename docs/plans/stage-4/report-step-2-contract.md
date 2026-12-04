# Отчёт шага 2 этапа 4: контракт 0.4.0

Дата: 2026-12-04. Станция «Контракт 0.4.0», ветка `s4-contract`. Запись решения — `docs/decisions/0070-contract-0-4-0.md`, журнал — `crates/plugin_api/CHANGELOG.md` (раздел 0.4.0), справочник — `crates/plugin_api/GUIDE.md` (контракт 0.4.0). Требования: PL-1…PL-14, AR-2, AR-3, AR-5, SEC-1, SEC-2, QA-4, AG-6.

## 1. Правки контракта, ядра и общих файлов

**Контракт (`crates/plugin_api/wit`, генератор не менялся — новые формы он принял как есть):**

- Версия `0.4.0`; правила в начале `world.wit` — идентификатор стороннего плагина, два уровня доверия, разрешения, необязательные обработчики; пометки «stage 4» во всех WIT заменены действующими правилами.
- `manifest`: поля `implementation` (`ts`, `rust`), `main`, `activation` (`language`, `project-file`), `permissions` (запись по видам: файлы чтение/запись — `project` или путь, сеть, процессы, буфер обмена чтение/запись, секреты, команды других плагинов); вклады `confirmation`, `language`, `language-server`, `decoration-source`.
- Новые интерфейсы: `storage`, `clipboard`, `secrets`, `leaving`, `decorations`, `language-servers` (вклад), в мир импортированы первые пять.
- `errors.api-error.source` — место в файлах плагина структурой (`source-place { path, position }`).
- `texts.label` вместо `pick-lists.pick-label`; им стали `tree-node.label`, `list-item.label`, ячейка, вариант поля.
- `tool-windows`: `location` → `dock`, `content-kind.table`/`form`, таблица и форма, флажки (`check`, событие `checked`), `tool-window-handler.table-rows`/`form`.
- `dialogs.confirm`, `status-item.initial`, `document-listener.selections`, `document-event.selection-changed`, `documents.language-of`, вклад `language` в `languages`; пустой `language-provider.languages` — все языки.

**Ядро (`crates/core`):** точки и доверие (`point.rs`: 24 точки, `contribution_trust` по возможностям поставщика), проверки реестра (`registry/check.rs`: идентификатор стороннего плагина, поля кода манифеста и разрешения, язык и занятость, языковой сервер, подтверждение, столбцы таблицы, `initial`; доверие всех вкладов — раньше остальных проверок), `PluginInfo.code`/`permissions`, `Registry::language_of`, `id::RESERVED` (`core::RESERVED_IDS`), таблица правил `permissions.rs` (`core::PERMISSION_RULES`, `Need`, `need_of`, `SHOWING_COMMANDS`), 48 новых кодов `ErrorCode`, `NotConnected` для пяти служб и `confirm`, `DocumentService::language_of`, склейка и адресация `selection-changed`, `TestHost` и `MemoryDocuments` (служба `language_of`, событие выделения), помощники вкладов 0.4 в `core::testing`.

**Интерфейс, редактор, плагины:** `ui` показывает подпись-сообщение узла и строки текстом ресурсов на языке интерфейса (`Level::of_nodes/of_items` с функцией текстов), `Dock`, ключи `table`/`form`, окно таблицы или формы до шага 7 пустое; `PickLabel` → `Label` в `ui`, `git` и тестах; окно npm — заметки «No package.json…» и «Only the first…» текстами ресурсов (вопрос 31); все встроенные плагины и образцы — `api_version: "0.4.0"`, новые поля в литералах; `editor` — подписи `Label`, новые обработчики.

**Крейт преобразователя TypeScript** (пришёл из `main` при слиянии, станция `s4-typescript`): `Problem::api_error` в `crates/plugin_typescript/src/problem.rs` заполняет новое поле `api-error.source` из своего `Place` (файл и начало диапазона; файл без диапазона — его начало; плагин целиком — без места), как и предусматривал комментарий крейта; без этого он не собирался с контрактом 0.4.0. Тест крейта `ag6_the_place_is_a_file_of_the_plugin_with_a_line_and_a_column_from_one` дополнен тремя проверками `source`; порча (`source` всегда пусто) даёт «left: None, right: Some(SourcePlace { path: "src/parse.ts", … })». Его коды (`plugin.not-text`, `.too-big`, `.too-deep`, `.too-slow`, `.unreadable-file`, `.converter-failed`) добавлены в перечень кодов справочника.

**Общие файлы (построчно):** `Cargo.toml` корня — одна строка `result_large_err = "allow"` в `[workspace.lints.clippy]` с комментарием (вопрос владельцу 1); `Cargo.lock` — ребро `wit-parser` для dev-зависимости ядра, новых пакетов нет; `crates/app/src/application.rs` — пять строк `NotConnected` для новых служб; `docs/backlog.md` — три строки в конце. `scripts/ci.sh`, `deny.toml`, `crates/app/Cargo.toml`, `architecture.rs` не менялись; `third_party` не трогался.

## 2. Пункт задания → чем проверено

| Пункт задания / требование | Что сделано | Чем проверено |
| --- | --- | --- |
| 1. Версия 0.4.0, правило `^`, сообщения (PL-4) | `world.wit` `@0.4.0`; `PluginInfo::new` говорит, старше плагин или новее, и что делать | `registry::tests::pl4_a_plugin_for_another_api_version_is_rejected` (8 версий, текст `expected`/`fix`); `bindgen pl4_the_changelog_begins_with_the_version_of_the_package` |
| 2. Манифест, виды активации и разрешений (PL-2, PL-3) | Четыре поля, `implementation`, `activation-event`, `permissions`, `file-scope`, `clipboard-access`; формат `plugin.toml` и три примера ТЗ — `GUIDE.md` | `registry::tests::stage4::pl2_pl3_the_code_of_a_plugin_is_in_the_manifest_of_a_third_party_plugin` (10 отказов с кодом и местом, хранение в `PluginInfo`), `pl14_a_permission_names_what_it_is_about` (6 отказов); `stage4_tests::pl2_pl14_the_samples_of_0_4_are_third_party_plugins` |
| 3. Что открыто сторонним (AR-5, SEC-1) | `required_trust`, `contribution_trust` по возможностям поставщика, доверие — первой проверкой | `registry::tests::ar5_the_points_that_are_not_in_the_specification_are_for_built_in_plugins_only` (каждая из 24 точек: регистрирует или отказ, список закрытых явный), `pl8_a_third_party_language_provider_gives_quick_fixes_only`, `stage3::…` (списки и запрос текста открыты), `contract::ar5_a_third_party_plugin_cannot_contribute_to_the_closed_points`, `stage3_tests::pl4_the_samples_of_0_3_are_built_in_plugins` |
| 4. Идентификаторы (PL-2, PL-20) | `plugin.short-id`, `plugin.reserved-id`, `core::RESERVED_IDS`; строка backlog закрыта | `registry::tests::stage4::pl2_a_third_party_plugin_has_an_author_and_not_a_name_of_the_product` (все 19 имён), `pl2_the_reserved_names_are_the_ones_of_the_product` (сверка с `crates/builtin`), `ag6_the_id_of_a_plugin_does_not_continue_the_id_of_another_one` |
| 5. Новые службы и точки | `storage`, `clipboard`, `secrets`, `leaving`, `decorations`, `confirm`, `language-of`, выделение, `initial`, `call.too-big`, `permissions.not-granted`; `NotConnected` | `services::tests::ag6_a_service_that_is_not_connected_says_so` (+11 вызовов), `stage4_tests::pl13_pl14_the_services_of_stage_4_say_that_their_step_has_not_come`, `call::tests::notices::pl6_a_listener_that_asked_hears_where_the_user_is`, `stage4::pl9_a_confirmation_names_a_command_of_its_plugin`, `pl9_a_table_has_columns_and_a_status_item_its_first_texts`, `stage4_tests::pl8_pl6_…` |
| 6. Таблица и форма, `texts.label` (PL-9, QA-4) | Виды содержимого, обработчик, флажки; подпись-сообщение показывается на языке интерфейса; встроенные плагины и ядро приведены | `stage4_tests::pl9_a_table_gives_its_rows_in_pages_and_a_form_its_fields`, `ui tool_windows::elements::tests::qa4_a_label_may_be_a_text_of_the_resources`, `plugin_api conversions::tests::pl9_a_label_is_data_unless_it_is_a_message`, тесты npm (`tree.empty`, `tree.more` текстами ресурсов) |
| 7. Языки (PL-11) | Вклады `language`, `language-server`; `Registry::language_of`; тип языка редактора — шагу 9 | `registry::tests::stage4::pl11_a_language_of_a_plugin_takes_nothing_of_another_one`, `pl11_a_contribution_names_a_language_that_there_is`, `pl11_a_language_server_names_its_program_and_its_download_is_pinned`; `stage4_tests::pl11_the_language_of_a_plugin_is_the_one_of_its_files` |
| 8. Ошибки (AG-6) | `api-error.source`, `ApiError::new`/`.at`, 48 кодов в `ErrorCode`, перечень в справочнике | `conversions::tests::ag6_an_error_in_the_source_of_a_plugin_says_where_as_a_person_counts`, `error::tests::ag6_codes_are_unique_and_look_like_area_and_reason` |
| 9. Имена типов, необязательные обработчики | `location` → `dock`; правило хоста записано в `world.wit`, `GUIDE.md`, `0070` | `bindgen names::pl1_ar2_the_names_of_the_types_are_unique_in_the_package`, `pl1_a_name_of_two_interfaces_is_found` |
| 10. Правила разрешений как данные (PL-14) | `core::PERMISSION_RULES` (58), `Need`, `need_of`, `SHOWING_COMMANDS` | `permissions::tests::pl14_every_function_of_the_world_has_a_rule` (читает WIT через `wit-parser`), `pl14_the_rules_use_every_kind_of_permission`, `pl14_the_commands_that_only_show_something_are_the_ones_of_the_contract`; `guide::pl14_the_guide_has_the_rule_of_every_function` |
| 11. Генерация, журнал, справочник (AR-2, PL-4) | `sh scripts/update-plugin-api.sh`; раздел 0.4.0 «Ломает» (19 строк с шагами перехода) и «Добавлено»; `GUIDE.md` 0.4.0 (12 новых разделов, таблица «Кто что реализует» 0.4) | `bindgen ar2_the_rust_types_match_the_wit_files`, `guide::ag8_*` (блоки кода дословно из образцов, вклад в каждую из 24 точек, каждая из 23 служб и 11 обработчиков) |
| 12. Запись решения | `docs/decisions/0070-contract-0-4-0.md` с разделом «Что оставлено шагам 3–12» | Чтение |

## 3. Новые тесты и что они говорят без правки

Каждый новый тест проверен порчей кода (скрипт применял правку, запускал тест, возвращал файл; после прогона в исходниках порчей нет — `grep`). Все 22 порчи тесты поймали:

| Порча | Тест | Что он сказал |
| --- | --- | --- |
| `dock` снова `location` | `names::pl1_ar2_the_names_of_the_types_are_unique_in_the_package` | rename one of each: ["`location` in languages, tool-windows"] |
| Нет правила `leaving.mark` | `permissions::tests::pl14_every_function_of_the_world_has_a_rule` | functions without a rule in core::permissions::RULES: ["leaving.mark"] |
| Текст `Need::Secrets` другой | `guide::pl14_the_guide_has_the_rule_of_every_function` | no row `` | `secrets.get` | secret keys | `` |
| Фоновые задачи открыты сторонним | `ar5_the_points_that_are_not_in_the_specification_are_for_built_in_plugins_only` | assertion failed: background tasks, left: ThirdParty |
| Поставщик с любыми возможностями открыт | `pl8_a_third_party_language_provider_gives_quick_fixes_only` | acme.a was registered; expected contribution.trust: a language provider with features other than code-actions |
| Нет проверки занятых имён | `pl2_a_third_party_plugin_has_an_author_and_not_a_name_of_the_product` | ui.extra was registered; expected plugin.reserved-id: ui |
| `npm` убран из списка | `pl2_the_reserved_names_are_the_ones_of_the_product` | npm is not reserved |
| Встроенному можно поля кода | `pl2_pl3_the_code_of_a_plugin_is_in_the_manifest_of_a_third_party_plugin` | acme.hello was registered; expected manifest.built-in-fields: a built-in plugin names |
| Любой путь активации | тот же | acme.hello was registered; expected manifest.invalid-activation: `./package.json` |
| Имя встроенного языка свободно | `pl11_a_language_of_a_plugin_takes_nothing_of_another_one` | `the name `json` is taken by a built-in language` is not in: … `.json` is taken by the built-in language `json` |
| Любая программа системы | `pl11_a_language_server_names_its_program_and_its_download_is_pinned` | acme.a was registered; expected language-servers.invalid-program: `bin/taplo` |
| Подтверждение без команды | `pl9_a_confirmation_names_a_command_of_its_plugin` | acme.a was registered; expected dialogs.invalid-confirmation: no command `acme.a.drop-stash` |
| Таблица без столбцов | `pl9_a_table_has_columns_and_a_status_item_its_first_texts` | acme.a was registered; expected tool-windows.invalid-table: no columns |
| Любой узел сети | `pl14_a_permission_names_what_it_is_about` | acme.a was registered; expected permissions.invalid-host: `https://example.com` |
| Выделение всем слушателям | `notices::pl6_a_listener_that_asked_hears_where_the_user_is` | left: ["selection a.ts 1:0", "b: selection a.ts 1:0", "selection a.ts 3:0"] |
| Выделения не склеиваются | тот же | assertion failed: the last one, left: ["b: selection a.ts 2:0"] |
| `language_of` без языков плагинов | `pl11_a_language_of_a_plugin_takes_nothing_of_another_one` | left: "plaintext" |
| Совет «update the plugin» для новой версии | `pl4_a_plugin_for_another_api_version_is_rejected` | 0.4.1: … which is older; … fix: update the plugin, left: false |
| `Display` без места в исходнике | `conversions::tests::ag6_an_error_in_the_source_of_a_plugin_says_where_as_a_person_counts` | left: "plugin.exception: plugin acme.hello: boom; …" |
| Доверие не первой проверкой | `stage3_tests::pl4_the_samples_of_0_3_are_built_in_plugins` | left: "contribution.foreign-id" (`contract::ar5_…` этой порчи не замечает: первый закрытый вклад образца стоит раньше открытых) |
| Подпись-сообщение не разрешается | `ui …::qa4_a_label_may_be_a_text_of_the_resources` | left: "" |
| npm пишет заметку данными | `builtin npm::run2_a_broken_package_and_one_without_scripts_and_none_at_all` | left: Data("No package.json in the project") |

Тесты образцов 0.4 (`stage4_tests`) проверены прогоном: службы шага 6 отвечают `host.not-connected` с местом `service <служба>`, таблица и форма отдают данные, поставщик без языков спрошен о `.ts`, сообщение `status-item` после выделения — «Ln 2, Col 5».

## 4. Что нужно следующим шагам

Таблица «Что оставлено шагам 3–12» — в `0070`; кратко: шаг 3 — `call.too-big`, `plugin.exception` с `source`, `plugin.missing-handler` у отсутствующего метода; шаг 4 — читатель `plugin.toml` по правилу справочника, активация, показ `status-item.initial`; шаг 5 — проверка вызовов по `core::PERMISSION_RULES`; шаг 6 — заменить `NotConnected` у `storage`, `clipboard`, `secrets`, `leaving` в `application.rs` и `PickListService::confirm`; шаг 7 — таблица, форма, флажки (`Calls::table_rows`, `Calls::form` ещё нет), имя плагина в диалогах; шаг 8 — `decorations`, событие выделения из редактора, слияние действий; шаг 9 — сервер по вкладу, грамматика, язык плагина в редакторе (тип `&'static str` не менялся). Станции генератора: имена типов уникальны (тест `names.rs`), правила разрешений и открытые точки — данные ядра.

## 5. Зависимости

Новых пакетов нет. `wit-parser` (уже в `Cargo.lock`, dev-зависимость `bindgen`) стал dev-зависимостью `webcyclone-core` для теста правил разрешений. `cargo deny` (шаг «dependency policy» `scripts/ci.sh`): `advisories ok, bans ok, licenses ok, sources ok`.

## 6. Что не сделано и не проверено

- Поведение новых служб, хост, читатель `plugin.toml`, выходы генератора — не делались (вне задания).
- `Calls::table_rows`/`form` и отрисовка таблицы и формы — шаг 7; до него окно такого вида пусто (проверено только сборкой, не в окне).
- Подпись-сообщение узла в настоящем окне — не проверено в окне (проверено тестом `ui` на `Level` и тестами npm).
- JSON `initialization`/`settings` языкового сервера реестр не разбирает (в ядре нет `serde_json`); разбирает клиент шага 9.
- Проверка, что программа сервера названа в `permissions.processes`, — шаг 5 (записано правилом).

## 7. CI

`sh scripts/ci.sh` из корня до слияния (`main` тогда не двигался с `3c65d5d`):

| Прогон | Загрузка (`uptime`) | Итог |
| --- | --- | --- |
| 1 | 60 в конце | 499 из 2115: 9 тестов `builtin git::look_c::*`, `git::commit::git2_the_refusals…`, `git::network::ar4_…` — «the condition did not become true» за 20 с; отдельно 9 из 9 прошли за 3–8 с |
| 2 (после правки `world.wit` и теста выделения) | 46 | 1982 из 2116: `core processes::tests_terminal::rel1_a_shell_that_ignores_the_hang_up_and_its_foreground_end_with_the_tab` — `kill` 11,9 с (запись backlog 2026-11-24 о `kill` в первые миллисекунды); отдельно прошёл |
| 3 | 27–34 | 230 из 2116: `application diff::ar4_show_diff_does_not_wait_for_git` — «git works for 20 s» (запись backlog 2026-12-01 о нестабильности под нагрузкой); отдельно 3 из 3 прошли |
| 4 | 14–32 | `2116 tests run: 2116 passed, 10 skipped`, все шаги AR-1, `ci.sh: all steps passed` |

После сообщения оркестратора — `git merge main` (`92c9657`, станция «Преобразователь TypeScript»: крейт `crates/plugin_typescript`, `wasmtime` в `Cargo.toml` корня, шаг в `scripts/ci.sh`), без конфликтов, слияние — `f2ccfbd`; затем правка крейта преобразователя (выше) и прогон 5 на слитом коде при загрузке 10–24: `2147 tests run: 2147 passed, 10 skipped`, `advisories ok, bans ok, licenses ok, sources ok`, `ci.sh: all steps passed`.

Тесты прогона 1 в backlog как нестабильные записаны не были — строка добавлена (2026-12-04); код, который они проверяют, этот шаг не менял, кроме имени `Label` в импортах `git`. Код между прогонами 2, 3 и 4 не менялся. Коммит работы — `6792076`. Своих процессов после прогонов нет (`ps`). Шаги `--benchmark` и тесты в настоящих окнах не запускались (правила этапа).

## 8. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | `clippy::result_large_err` разрешён во всём пространстве: `api-error` с местом в исходнике — 152 байта | Принять; иначе `Box` во всех подписях контракта |
| 2 | Список занятых имён (19): ядро, все встроенные плагины продукта, `webcyclone`, `plugins`, `plugin`, `host`, `sdk`, `core`, `settings`, `system` | Принять |
| 3 | `detail` узла остаётся данными; подробности npm английские | Позже, с переводом интерфейса (backlog) |
