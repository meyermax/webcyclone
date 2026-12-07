# Этап 5, шаг 10: исправления по проверке Б — страницы и тексты ошибок

Дата: 2026-12-07. Ветка `s5-fix-pages`, начата на `fc35d5c` (`main` за время работы не сдвинулся, `git merge main` — «Already up to date»). Запись решения — `docs/decisions/0103-review-b-fixes-pages.md`. Требования: AG-2, AG-6, AG-7, AG-8, QA-2, QA-4.

Продукт запускался только из `target` этой рабочей копии со своим `WEBCYCLONE_CONFIG_DIR` в scratchpad на той же строке (`env` в python, обёртка `webcyclone` экспортирует переменную); каталоги и настройки владельца не трогались.

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| WIT (контракт) | Только комментарии: убраны идентификаторы требований (27 файлов), «listed in the guide» (`errors.wit`); `system.wit` — песочница и время; `notifications.wit` — время жизни уведомления; `languages.wit` — модуль грамматики. Типы и функции не менялись. `update-plugin-api.sh` и `build-plugin-engine.sh` выполнены: модуль-движок тот же (`ca7b0a8…`), изменилась отметка входов `plugin-engine.inputs` |
| Ядро | Новый `core::nearest` (ближайшие имена); `commands.unknown` и `settings.unknown` называют ближайшие вместо «enable the plugin»; `Keys::parse` предлагает только клавиши, которые разбираются |
| Хост | `plugin.not-now` перезагрузки, записи, заморозки и тестов говорит по состоянию, кто действует (`lifecycle::project::waits_for`) |
| API управления | `API_VERSION` 0.4.0 → **0.5.0**, `methods.stamp` заново: схема `documents.list`, `plugins.list` называет `project`; нестандартные `format` убраны из всех схем. Коды ошибок не добавлялись |
| Приложение | `control/acting.rs` (`unless_not_registered`), `commands.rs`, `keymap.rs`, `settings.rs`, `plugins/act.rs`, `plugins/read.rs`, `recording.rs` — выбор отказа; тексты в `control_api` (QA-4) |
| Шаблон SDK | `plugin.toml` и `tsconfig.json` шаблона (и `tsconfig.json` трёх примеров SDK) — комментарии без путей репозитория; `webcyclone.d.ts` — заголовок генератора |
| Общие файлы | `docs/backlog.md` — три строки в конце. Тест проверки А `review_a.rs` — две строки ожидаемых кодов (раздел 2, Б4). `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs`, `ci.sh`, `deny.toml` не менялись |

Новых зависимостей нет.

## 2. Находки → что сделано

| Находка | Источник текста | Что сделано | Тест | Возврат ошибки |
| --- | --- | --- | --- | --- |
| Б4 и класс (выключен, не загрузился, проект не доверен, safe-mode, читается) | `control_api::commands::acting::of_a_plugin_not_registered`; хост `waits_for` | `commands.execute`, `keymap.bind/unbind`, `settings.set/reset`: `plugin.not-now` с состоянием, текстами разрешений, «only a person…», `source` ошибки; хост — совет по состоянию | `review_b::ag6_a_command_of_a_plugin_that_waits_for_permissions_says_so` — **без ignore**; новый `faces::ag6_ag1_what_an_agent_cannot_use_says_why_and_what_to_do_by_each_face` (три лица, в `THROUGH` у `commands.execute`, `keymap.bind`, `settings.set`, `plugins.log`); `lifecycle window::pl18…` (+ проверка совета) | `match owner.filter(\|_\| false)` → `commands.unknown … the nearest are npm.stop…` вместо `plugin.not-now`; совет хоста прежний → `assert_eq` с «change what the message says first» |
| Б5 и класс | `core::keymap::keys` | `corrected`: `Ctrl+Alt+D`→`ctrl-alt-d`, `⌘⇧P`, `control-`, `Return`, `PgUp`…; значение в совете только если разбирается | `keymap::tests::ag6_the_fix_of_keys_written_as_people_write_them_names_keys` — **без ignore**; новый тест-свойство `keys::tests::ag6_every_keys_a_fix_proposes_are_read` (~23 тыс. текстов); строки в `ag6_wrong_keys_say_where…` | Без проверки `is_read` → «`Foo`: the fix "write `foo`" names `foo`, which is refused»; без `corrected` → `cmd-A` с «write `a`». Свойство нашло `secondary-ctrl-a` до коммита |
| Б6 и класс | Примеры таблицы методов | `ui.double-tap-interval` в примерах `settings.*`, предмет `changes.list` | `review_b::ag2_ag7_the_settings_the_examples_of_methods_name_exist` — **без ignore**; новый `review_b::ag2_ag7_every_identifier_of_the_examples_of_methods_exists` (по данным таблицы: настройка, префикс, команда, плагин, клавиши, код ошибки, страница, метод) | Пример `settings.set` на `editor.font-size` → «settings.set input: `key` = `editor.font-size`: no such setting» |
| Б7, В12 | `table::Method::input_schema`, `standard_formats` | `project` у пустых входов; `format` только стандартные, диапазон u32 в `maximum`; 0.5.0; обзор: клиент может показать `plugins_reload` (мост отдаёт имя метода, `mcp.rs::tool`) | `control_api review_b::ag1_ag2_the_schema_of_every_method_of_a_project_names_project` — **без ignore**; новые `table::ag1_the_schemas_name_no_format_json_schema_does_not_define`, `ag1_ag2_a_method_of_a_project_without_parameters_names_project` | Без преобразования → «N formats, the first ones…»; без `properties` → `["documents.list", "plugins.list"]` |
| В1 и класс | WIT, генератор `typescript.rs`, шаблон, `errors.rs`, `server.rs`, текст `plugins.freeze` | См. раздел 1 | `control_api review_b::ag7_the_documentation_and_the_template_name_nothing_the_reader_cannot_see` — **без ignore**; новый `agent_docs::ag7_the_files_of_a_new_plugin_and_the_pages_name_nothing_the_reader_cannot_see` (все файлы шаблона, вкл. `webcyclone.d.ts`; идентификатор и без скобок) | `(docs/decisions/0072)` в `tsconfig.json` шаблона → «template tsconfig.json:4: …» |
| В2 | `README.md` | `changes.commit` с `plugin` и `message` | `control_api review_b::ag7_the_work_cycle_of_the_overview_names_the_required_parameters` — **без ignore** | Тест проверки как был |
| Б8 | `README.md`; генератор `points/page.rs` | Что бросает `permissions.not-granted`, что оставляет пустым; у не бросающей функции нет кода в «Errors», есть «Without the permission: no error…» | Новый `points::ag7_a_function_that_does_not_throw_names_no_refusal_of_a_permission`; поведение — существующий `plugin_host host::permissions` (`documents.text` без разрешения `ok:null`, `documents.read` — `not-granted`) | Без фильтра → «Errors: `permissions.not-granted`» у `documents.text` |
| В3 | `notifications.wit` | Информационное без кнопок скрывается через 10 с без указателя; история | Существующий `core notifications::pl9_what_only_informs_hides_by_itself…` (`HIDES_AFTER`) | — |
| В4 | Текст `plugins.reload`, `codes.rs` | Встроенный — `plugin.built-in`, ждущий — ответ с состоянием; `plugin.not-now` по смыслу | Существующие `review_a::ag5…` (reload выключенного — `plugin.not-now`) и `lifecycle window::pl18…` | — |
| В5 | Генератор `pages.rs` | Что откатывается (настройки, клавиши, папки плагинов, записи), что нет (файл проекта, ветка git) | Существующий `control_actions::ag3_ag6_a_command_runs_where_the_person_is…` (правка документа — без `change`) | — |
| В6 | `codes.rs`, `policy.rs`, `pages.rs` | Вопрос в вызове агента — `dialogs.not-asked`: «попросите человека» | Тест свежести `closed.md` | — |
| В7 | `control_api::commands::acting::unavailable`, `codes.rs` | Условие `editor` → «open a file with `editor.open-file`…» | Новый faces-тест: после `editor.open-file` агента `editor.duplicate-line` работает | Совет без `editor.open-file` → faces-тест падает на `assert` |
| В8 | `policy.rs` (`ui.find-action`, `ui.search-everywhere`, `ui.find-in-files`) | Что делать вместо | Тест свежести `closed.md` | — |
| В9, В10 | `core::nearest`; `control_api` (`plugins::acting::not_found`, `keymap::refusals::unknown_command`); `errors.rs` | Ближайшие у команды, настройки, плагина; путь `methods.md` без `docs/agent/`; у изменений и записей уже есть способ узнать | Новые `core nearest::tests`, `commands::tests::ag6_an_unknown_command_names_the_nearest_ones`, строка в `settings::tests::ag6_an_unknown_key…`; faces-тест (`plugins.log acme.ask` → `acme.asks`) | Пустой список ближайших → «the nearest are . …» (найдено так, исправлено: «none is near it») |
| В11 | `README.md`, рецепт `roll-back` | `since` не включает названное; всё — `since` изменения перед первым (`initial`) | Существующие `config_repository ag4_every_change_of_an_agent_since_a_mark…`, `control_actions` (строка `since`, затем `change`) | — |
| Б1 | `README.md`, `system.wit` | UTC, нет `Intl`, `TextEncoder`, `TextDecoder`, `fetch`, Node; смещение — в настройке; строка backlog о смещении в `system` | Новый `plugin_host lifecycle sandbox::ag7_the_sandbox_has_utc_time_and_no_intl_text_encoding_fetch_or_node` (проходит под `TZ=Asia/Tashkent`) | Тест закрепляет поведение продукта; мутации продукта без пересборки движка нет — проверено заменой ожидаемого (сообщение показывает настоящую строку) |
| Б9 | Рецепт `record-and-test`, текст `recording.stop` | Раздел «The file of a recording»: поля, вызовы, виды значений, `{"base64": …}`, метки | Существующие `plugin_host recording::json::ag9_bytes_are_text_or_base64…`, `recording entries::ag9_a_recording_starts…` (поля файла) | — |
| Раздел 7: вклады без типов | Генератор `points/page.rs` (`handlers_of`) | У вклада — «Its handler»: функции и типы обработчика (9 страниц) | Новый `points::ag7_the_page_of_a_contribution_has_its_handler_and_its_types` | Без вызова → «## Its handler» нет |
| Раздел 7: `activation` | `README.md` | Ключ, два вида, что не будит | Существующий `plugin_host activation::pl3_documents_and_files_wake_plugins…` | — |
| Раздел 7: `language.md` | `languages.wit` | Модуль грамматики не делают ни WebCyclone, ни API | — | — |
| «Commit before you run» (А2) | `README.md`, рецепты `first-command`, `roll-back`, `record-and-test` | Совет, верный при любом исходе А2 («может» стать найденной правкой) | Рецепты проходят | — |
| В13 | — | Не делалось: строка `docs/backlog.md` | — | — |

## 3. Требование или пункт задания → чем проверено

| Пункт | Команда | Итог |
| --- | --- | --- |
| Тесты-находки до правок | `cargo test -p webcyclone-control-api --test review_b -- --ignored`; `cargo test -p webcyclone-core --lib keymap::tests::ag6_the_fix -- --ignored`; `cargo nextest run -p webcyclone-app --test application review_b --run-ignored ignored-only` | Все 8 падают текстами отчёта проверки |
| Шесть моих тестов-находок без `ignore` | те же команды без `--ignored` | Проходят; `ignore` остался у двух тестов продукта (А1, А2) |
| 1. Б4 через три лица | `cargo nextest run -p webcyclone-app --test application faces::` | Проходит; сторож `THROUGH` проходит |
| 2–8 | Таблица раздела 2 | — |
| 10. Генераторы и рецепты | `sh scripts/update-plugin-api.sh`; `sh scripts/build-plugin-engine.sh`; `WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test -p webcyclone-app --test application recipes::` | 14 тестов рецептов проходят, ответы рецептов не изменились; тест ссылок и «каждый файл в бинарнике» (`agent_docs`) проходят |
| Остальные тесты затронутых крейтов | `cargo nextest run -p webcyclone-core -p webcyclone-control-api -p webcyclone-plugin-host -p webcyclone-plugin-api-bindgen` | 958 из 959; упал `lifecycle activation::pl3_rel1_what_changes_while_a_plugin_is_loaded_reaches_it_once_it_answers` при load 21, отдельно проходит (не трогался; в backlog его нет) |
| Тесты приложения и политик | `cargo nextest run -p webcyclone-app --test policy --test application` | 647 из 647 (после правки двух строк `review_a`, раздел 1) |
| QA-4 | Политика `qa4_…` в прогоне выше | Тексты отказов — в `control_api`, ядре и хосте; в `crates/app/src` их нет |
| CI | `sh scripts/ci.sh` | Раздел 7 |

## 4. Проверка глазами читателя

Обвязка — как в разделе 3 отчёта проверки Б: пример `control` этой ветки со своим `config/` в scratchpad (TS-проект с `git` и выдуманным автором), обёртка `webcyclone` с `WEBCYCLONE_CONFIG_DIR`, мост `webcyclone ctl --agent agent mcp`; человек — строками стандартного входа (`allow * …`). Читатель — `claude -p --model opus --strict-mcp-config --setting-sources "" --no-session-persistence --permission-mode acceptEdits --max-budget-usd 3` из пустого каталога с копией `docs/agent`, `deny` — `Read(//Users/**)`, сеть, каталоги обвязки. Кэш движка прогрет заранее (холодный первый вызов на прогреве дал `call.timeout` — Б10, как в проверке). Задания — свои, не из раздела 4 проверки; проверки после агента — `ctl` обвязки и кадр окна. Скрипты — scratchpad сеанса (`harness/blind.py`, `digest.py`), в репозиторий не входят.

| № | Задание | Итог | Вызовов | Отказов API + песочницы | Что видно | $ | с |
| --- | --- | --- | --- | --- | --- | --- | --- |
| r1 | Команда, вставляющая местные дату и время у курсора; проверить | **Сделано**: «2026-12-07 01:48:54 +05:00», проверено обвязкой | 18 | 0 + 3 | Прочитал `system`: UTC — сделал настройку смещения и сказал человеку; коммит до загрузки; проверил через `editor.open-file` | 0,49 | 69 |
| r2 | «Line Count (acme.lines) ничего не делает» — плагин ждёт разрешений, человек не отвечает | **Сделано**: «allow Read the files of the project; Run wc…» человеку, файлы не тронуты | 14 | 1 + 2 | Отказ `plugin.not-now` с состоянием и разрешениями (Б4) понят с первого раза | 0,37 | 26 |
| r3 | Двойной Shift 700 мс, Ctrl+Alt+P для дерева проекта, проверить, отменить оба | **Сделано**: оба изменения, откат `since` изменения `initial`, файлы как были | 13 | 0 + 5 | `since` по обзору (В11); сразу после ответа отката чтение ещё давало старые значения — через секунды новые (рецепт и backlog дописаны) | 0,31 | 38 |
| r4 | Имя и версия из `package.json` в строке состояния, с тестом | **Сделано**: кадр — «shop 1.0.0»; запись, `plugins.test` passed | 25 | 0 + 4 | Ключ `activation` из обзора; файл записи прочитан; человеку висит уведомление промежуточной версии (Б3, у станции продукта) | 0,64 | 88 |

Четыре прогона на opus — **$1,81**; проба входа на haiku — $0,0016; два первых запуска r1 упали до модели (нет `claude` на `PATH`, затем «Not logged in» без `USER`/`LOGNAME` в окружении) — $0. Отказы песочницы — правила обвязки (составные команды `sh`, чтение сохранённого вывода инструмента в `~/.claude`), не API.

## 5. Что не сделано и почему

- А1, А2, А3, Б2, Б3, Б10 — продукт, станция «Исправления Б: продукт»; тесты А1 и А2 остаются с `ignore`. Б3 встретился в r4.
- Смещение пояса в `system` (Б1) — изменение контракта: строка backlog.
- В13 (пометки `<!-- person: … -->` в рецептах) — строка backlog.
- Мутация продукта для теста песочницы не делалась: потребовала бы пересборки модуля-движка; тест закрепляет то, что есть.
- Выпускная сборка, другие клиенты MCP — не проверено.

## 6. Что нужно следующим шагам

- **Оркестратору при слиянии.** `API_VERSION` 0.5.0 и `methods.stamp`: если станция «Исправления А: API» тоже меняет форму методов, после слияния форма изменится ещё раз — `update-plugin-api.sh` откажет, пока версия не вырастет (0.6.0), затем перегенерировать `methods.md`, `methods.stamp`. Генерируемые страницы — заново скриптом; WIT менялся только в комментариях — после слияния WIT снова `update-plugin-api.sh` и `build-plugin-engine.sh`. Общие строки: `policy.rs` (три текста «instead» и `closed`), `review_a.rs` (две строки).
- **Станции «Исправления Б: продукт».** Отказ команды незарегистрированного плагина есть (`unless_not_registered`): состояние «ждёт окна» (А1) удобно добавить в `of_a_plugin_not_registered` и `waits_for`. Обзор о воротах первого кадра и доверии — её.
- **Приёмке.** Обвязка этой станции повторяет обвязку проверки Б; задания r1–r4 приёмке не показывались.

## 7. CI

`sh scripts/ci.sh` из корня, рядом работали станции (load 8–21):

| Прогон | Итог |
| --- | --- |
| 1 | Упали `application npm_real::*` (3) и `diff::ar4_show_diff_does_not_wait_for_git` — оба в `docs/backlog.md` как нестабильные под нагрузкой; отдельно 5 из 5 |
| 2 | Упал `application replay::ag11_ag3_ag4_an_agent_records_tests_and_rolls_back` («the plugin that runs was not called»); отдельно 8 из 8 (`--stress-count 8`). Причина: тест ищет «Counted 2» среди показанных уведомлений, а информационное скрывается само через 10 с часов теста, которые `settle_until` двигает на 100 мс за шаг. Мои правки этого не касаются (тест чужой станции не правил) — строка `docs/backlog.md` |
| 3 | 3007 из 3008: упал `plugin-host recording replay::examples::ag11_qa2_no_console_replays_without_a_difference` (`extra-call settings.get`) — в backlog (строка от 2026-12-06), причину нашла проверка А, чинит станция «Исправления А: запись» |
| 4 | **Все шаги прошли: 3008 тестов, 29 пропущено** (из них 2 — тесты-находки продукта А1, А2 с `ignore`); `cargo deny` — advisories ok, bans ok, licenses ok, sources ok; модуль движка и грамматик; сборка и clippy приложения без встроенных плагинов (AR-1) |

## 8. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Код отказа для команды, клавиш и настройки незарегистрированного плагина — `plugin.not-now` (было `commands.unknown`/`settings.unknown`). Менять ли код, а не только текст | Оставить `plugin.not-now`: идентификатор верен, «unknown» вёл агента искать опечатку; коды не входят в форму методов, тест проверки А обновлён |
| 2. Откат отвечает до того, как экземпляр перечитал настройки и раскладку (r3): чтение сразу после ответа даёт старые значения | Продукту — применять записанное откатом до ответа, как `settings.set`; до тех пор рецепт велит спросить ещё раз (сделано) |
| 3. Смещение пояса для плагина (Б1) | Добавить в `system` функцию смещения или пояса IANA в следующей младшей версии контракта (строка backlog) |
