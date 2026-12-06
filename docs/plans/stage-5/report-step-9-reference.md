# Этап 5, шаг 9, часть А: справочник точек расширения

Дата: 2026-12-06. Ветка `s5-reference`, начата на `6670363` (`main`). Требования: AG-7, AG-8, AG-2, AG-6, AR-2, QA-1, QA-2, PL-1…PL-21 как предмет справочника. Запись решения — `docs/decisions/0099-agent-reference.md`.

Итог: 46 точек расширения (всё, что открыто стороннему плагину) — данные из WIT новым выходом генератора, страница `docs/agent/points/<точка>.md` и указатель `README.md` из этих данных, настоящая папка плагина `docs/agent/examples/<точка>/` на каждую точку; каждая папка загружается настоящим хостом в CI и проверяется по поведению. Методы `contract.list` и `contract.get` исполнены и одинаково отвечают через сокет, `webcyclone ctl` и мост MCP (тест против работающего приложения). Шесть запусков агента-читателя: четыре плагина заработали без правок, два нашли пробелы справочника, оба исправлены в WIT; повторить эти два запуска лимит не дал.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| WIT контракта (`crates/plugin_api/wit`, 16 файлов) | Только документация (список — `0099`, раздел 5): правило `id` у 13 вкладов, свой текст у 5 записей вкладов из общего интерфейса, тексты `open-documents` и `hide`, убраны этапы и шаги плана и имя крейта, `some`/`none` → «absent», как объявить содержимое окна и столбцы таблицы (`tool-window-handler`), байты и отсутствие `TextDecoder` (`processes`), какие события будят плагин (`document-listener`, `project-listener`). Типы, функции и версия 0.4.0 — те же |
| Выходы генератора | `sh scripts/update-plugin-api.sh`: `crates/plugin_api/src/generated.rs`, `crates/plugin_engine/src/generated.rs` (тексты), `plugin-sdk/webcyclone.d.ts` и четыре копии (шаблон, три примера) — тексты и шапка (правило имён стало константой `NAMES`, переписано по ширине, «as in WIT» → «as the contract writes them»); новый `crates/plugin_api/src/points.rs`. `sh scripts/build-plugin-engine.sh`: байты модуля те же (`ca7b0a81…`), новая отметка входов `plugin-engine.inputs` |
| Ядро (`crates/core`) | Не менялось |
| `crates/plugin_api/src/lib.rs` | `pub mod points;` |
| `crates/plugin_api/bindgen` | Новый генератор `tests/bindings/points.rs` и два теста в `main.rs`; `typescript.rs` — объявление функции и типа по отдельности (`declared`, `Ts::service_function`, `handler_function`, `type_declaration`, `api_error_declaration`), выход `webcyclone.d.ts` по смыслу тот же |
| `crates/control_api` | `API_VERSION` 0.2.0 → 0.3.0 и `methods.stamp` (новые необязательные поля ответа `contract.get` и обязательный `example`); `methods/contract.rs` — поля ответа; модуль `points` (ответы и страницы), сгенерированный `points/examples.rs`; тест `tests/points.rs`; из `NOT_YET` убраны `contract.list` и `contract.get` (rustfmt свернул оставшуюся запись `docs.*` в одну строку) |
| `crates/app/src/control/contract.rs` | Обработчики `contract.list`, `contract.get` (`Runs::Server`) |
| `crates/app/tests/application/reading.rs` | Две строки: вызовы `contract.list` и `contract.get` в тесте «каждый метод отвечает по своей схеме» |
| `crates/app/tests/application/main.rs` | Строка `mod contract_points;` (новый файл теста по трём лицам) |
| `scripts/update-plugin-api.sh` | Третья команда (`-p webcyclone-control-api --test points match_the_contract`) и три строки шапки |
| `docs/backlog.md` | Две строки в конце |
| `Cargo.toml`, `Cargo.lock`, `deny.toml`, `scripts/ci.sh`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs` | Не менялись |

Новое: `crates/plugin_host/tests/points/` (4 файла), `docs/agent/points/` (47 страниц), `docs/agent/examples/` (46 папок), запись решения, этот отчёт.

## 2. Точки и их вид

| Вид | Точки |
| --- | --- |
| Вклад (19) | `command`, `key-binding`, `setting`, `tool-window`, `theme`, `menu-item`, `document-listener`, `project-listener`, `language-provider`, `search-source`, `status-item`, `notification`, `process`, `pick-list`, `text-prompt`, `confirmation`, `language`, `language-server`, `decoration-source` |
| Обработчик (8) | `command-handler`, `settings-handler`, `tool-window-handler`, `document-handler`, `project-handler`, `language-handler` (только `code-actions`, `resolve-code-action`), `search-handler`, `pick-list-handler` |
| Служба (19) | `documents`, `diagnostics`, `commands`, `settings`, `tool-windows`, `project`, `search`, `status-bar`, `notifications`, `processes`, `pick-lists`, `dialogs`, `terminals` (только `run`, `wait`, `stop`), `system`, `storage`, `clipboard`, `secrets`, `leaving`, `decorations` |
| Закрытые (13, `BUILT_IN_ONLY`) | `background-task`, `download`, `editor-view`, `vcs-provider`, `terminal-provider`, `background-handler`, `vcs-handler`, `terminal-handler`, `background`, `downloads`, `native-views`, `vcs`, `plugins` — указатель называет их одной строкой, `contract.get` отвечает `contract.unknown-point` «only built-in plugins use it» |

## 3. Что сгенерировано и что написано руками

Из данных (тест свежести у каждого): тексты точек и функций (WIT), схема записи вкладов и список её ключей (WIT по правилу читателя `plugin.toml`), объявления TypeScript функций, типов и `ApiError` (генератор SDK), разрешение и правило функции и код отказа (`core::PERMISSION_RULES`), коды ошибок (`core::ErrorCode`, которые называет текст), примеры (вставкой из папки), указатель.

Руками:

| Что | Почему не из данных |
| --- | --- |
| 46 примеров | Так задано (п. 4) |
| Рамка страницы: заголовки, одна фраза о виде точки, абзац «как поставить» и «разрешения даёт человек», набросок `import`/`export default` | Слова вокруг данных; имена и функции в них — из данных |
| `Need` → строка `[permissions]` (`control_api::points::asked`) | В ядре правило — перечисление, без синтаксиса `plugin.toml`; `match` без `_`: новый вариант `Need` не соберётся без строки |
| `BUILT_IN_CONTRIBUTIONS` генератора (5 вкладов) | Открытость вклада решает ядро, генератор ядра не видит; тест хоста сверяет список с `ExtensionPoint::required_trust` |
| Документация WIT, дописанная по разделу 1 | Правка в источнике, как велит задание |

## 4. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии.

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1, AR-2: данные точек из WIT, свежесть | `cargo test -p webcyclone-plugin-api-bindgen --test bindings` — `ar2_ag7_the_extension_points_match_the_wit_files`, `ag7_a_point_whose_text_names_the_code_of_the_core_stops_the_generation`, три теста генератора (`points::tests`) | Проходят; правка текста WIT без обновления поймана (раздел 5, № 1) |
| П. 1: разрешение из ядра, не из WIT | Страницы и ответ строят `permission` из `need_of`; мутация № 9 | Поймана |
| П. 1: `plugins` не в списке | `ag2_every_point_of_the_list_is_given_whole` (`control_api`) | Проходит |
| П. 2, AG-2: `contract.list`, `contract.get` | `cargo test -p webcyclone-control-api --test points` (каждая точка отдаётся целиком и читается обратно своим типом); `cargo test -p webcyclone-app --lib control` (метод отвечает ⇔ его нет в `NOT_YET`); `cargo test -p webcyclone-app --test application reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` (настоящий ответ через сокет и пример — по схеме ответа) | Проходят |
| П. 2, AG-2, AG-6: три лица | `cargo test -p webcyclone-app --test application contract_points` — `contract.list` и `contract.get` через сокет, `ctl` и MCP дают одно; ответ — то, что несёт бинарник; `commandHandler` — `contract.unknown-point` с советом `command-handler`; `vcs` — «only built-in plugins» | Проходит (9 с) |
| П. 2, AG-6: неизвестная точка с близкими именами | `points::tests::ag6_an_unknown_point_names_the_ones_near_it` (`commandHandler` → `command-handler`, опечатка, закрытая `vcs`, чужое имя) | Проходит |
| П. 2: версия API управления | `reference::ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table` | Проходит с 0.3.0; с 0.2.0 говорит «contract.get changed» |
| П. 3, AG-7: страница на точку, свежесть, руками не правится | `control_api --test points` — `ag7_ag8_the_pages_and_the_examples_of_the_points_match_the_contract` | Проходит; правка страницы руками поймана (№ 5) |
| П. 3: в текстах нет ссылок на ядро, решения, план, русского | Генерация отказывает с местом (`unseen`); тест с `core::NotificationStore` в тексте `notifications.show` | Проходит; 12 мест найдено и исправлено в WIT при первой генерации |
| П. 4: пример на каждую точку, страница показывает его файлы целиком | Тот же тест: страница — из папки, `examples.rs` бинарника — из папки | Проходит |
| П. 5, AG-8: каждый пример — настоящий хост и проверка поведения | `cargo test -p webcyclone-plugin-host --test points` — 46 тестов `ag8_<точка>` | 48 тестов проходят, 0,9 с при прогретом кэше движка |
| П. 5: новая точка без примера роняет CI | `ag8_every_point_has_a_page_an_example_and_a_check`, `ag7_sec1_the_contributions_of_the_reference_are_the_points_the_core_opens` | Проходят; убранные проверка, пример, вклад пойманы (№ 4, 12, 17, 18) |
| П. 5: разрешения — как выдаёт человек; страница говорит, что увидит агент | Основа теста ждёт `WaitsForPermissions`, затем `Answers::allow`; абзац о `waits-for-permissions` и `asking` на страницах с разрешениями | Проходит; загрузка без ожидания человека поймана (№ 13) |
| П. 6: проверка глазами читателя | Раздел 6 | 6 запусков |
| QA-1 | `sh scripts/ci.sh` | Раздел 9 |

## 5. Новые тесты и возврат ошибки

Сценарий в scratchpad: файл копируется, правится, запускается один тест, файл восстанавливается из копии с новым временем изменения. Пойманы все 19.

| № | Возвращённая ошибка | Тест | Что сказал |
| --- | --- | --- | --- |
| 1 | Текст `notifications.hide` в WIT изменён без обновления | `ar2_ag7_the_extension_points_match_the_wit_files` | `…/crates/plugin_api/src/points.rs does not match the WIT files` |
| 2 | Тексты функций не проверяются на то, чего читатель не видит | `ag7_a_point_whose_text_names_the_code_of_the_core_stops_the_generation` | `a text of the core` (генерация прошла) |
| 3 | Идентификаторы требований остаются в текстах | `ag7_prose_joins_the_lines_…` | `left: "Extension point \"x\": a thing (PL-9, UI-7)…"` |
| 4 | Вклад `theme` назван службой (справочник теряет вклад, открытый ядром) | `ag7_sec1_the_contributions_of_the_reference_are_the_points_the_core_opens` | `the reference has the contributions [...], the core opens [...]` |
| 5 | Страница `command.md` правлена руками | `ag7_ag8_the_pages_and_the_examples_…` | `docs/agent/points/command.md, line 7` |
| 6 | Бинарник несёт на файл примера меньше | то же | `crates/control_api/src/points/examples.rs, line 15` |
| 7 | Неизвестная точка не называет близких | `ag6_an_unknown_point_names_the_ones_near_it` | совет `call contract.list for the names` вместо `command-handler` |
| 8 | Кодом считается любое слово в обратных кавычках с точкой | `ag7_the_codes_of_a_text_are_…` | `left: ["permissions.not-granted", "editor.open-file"]` |
| 9 | Разрешение функции не из правила ядра | `ag7_ag8_the_pages_and_the_examples_…` | `expected: - Permission: none. found: - Permission: files = { read = ["project"] }` |
| 10 | Пример `command` показывает несуществующее уведомление | `ag8_command` | `command: author.hello.say: notifications.unknown: … there is no such notification` |
| 11 | У примера `document-listener` нет `files.read` | `ag8_document_listener` | `the example of document-listener registers with problems: [...]` |
| 12 | Убрана проверка точки `theme` | `ag8_every_point_has_a_page_an_example_and_a_check` | `theme: no check in crates/plugin_host/tests/points` |
| 13 | Плагин, который просит разрешений, загружается без человека (`GrantAsked`) | `ag8_secrets` | `secrets: asks for permissions and was not stopped until a person answers` |
| 14 | Форма `contract.get` изменена, версия нет (`methods.stamp` из `main`, `API_VERSION` 0.2.0) | `ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table` | `the methods changed and API_VERSION is still 0.2.0: contract.get changed` |
| 15 | Обработчики `contract.*` не зарегистрированы | `control::tests::ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait` | `contract.list has no handler and is not in NOT_YET` |
| 16 | Тест «каждый метод» не зовёт `contract.list` | `reading::ag1_ag7_every_method_answers_…` | `contract.list: answers and is not called here` |
| 17 | Нет папки примера `theme` (справочник) | сборка `control_api` | `couldn't read …/docs/agent/examples/theme/plugin.toml` (вложение в бинарник; тест не собирается) |
| 18 | Нет папки примера `theme` (хост) | `ag8_every_point_has_a_page_an_example_and_a_check` | `theme: no example …/docs/agent/examples/theme` |
| 19 | `contract.get` отвечает на неизвестное имя точкой `command` | `contract_points::ag2_ag6_ag7_the_extension_points_by_each_face` | `commandHandler is no point of the reference and was answered: {"name":"command",…}` (сначала тест говорил `unwrap_err() on an Ok value` — переписан, мутация повторена) |

Первый прогон сценария дал 13 из 18: в № 7, 10, 11 тест падал, но я ждал другой текст; № 14 я сначала сделал понижением версии (тест сказал `went back`, а не то, что проверялось); № 17 падает при сборке. Ожидания исправлены, № 14 сделан как в таблице, пять повторены — пойманы.

Не проверены возвратом ошибки: что разбиение текста WIT на абзацы и списки верно для каждого текста контракта (тест — на образце); что схема записи принимает ровно то, что читатель `plugin.toml` (проверено только тем, что 19 примеров вкладов с их ключами читаются и регистрируются).

## 6. Запуски агента-читателя

Способ: Claude Code `claude -p --model haiku --strict-mcp-config --setting-sources "" --settings '{"disableAllHooks":true}' --no-session-persistence --tools "" --output-format json` из пустого временного каталога (`mktemp -d`, после запуска удалён), в нём только копия страницы; страница и задание — на стандартном вводе, инструментов нет, поэтому ни репозиторий, ни что-либо на диске агенту недоступны. Перед запусками проверено, что в контексте такого запуска только системный промпт: `/context` — 3,2 тыс. токенов, ни памяти, ни CLAUDE.md, ни MCP. Запрос: «You write plugins for WebCyclone, an IDE. All you know about it is the reference page below… Task: … Answer with every file of the folder of the plugin… id of the form `author.<name>`», затем страница; ничего о владельце и проекте сверх страницы. Ответ разложен в папку и загружен тем же тестом хоста (`WEBCYCLONE_POINT`, `WEBCYCLONE_POINT_FOLDER`) с проверкой задания (временный файл проверок, не в коммите). Настройки владельца не менялись (`~/.claude/settings.json` не трогался; отдельный каталог конфигурации `CLAUDE_CONFIG_DIR` пробовался один раз — «Not logged in», запроса не было).

| № | Страница (вид) | Задание | Итог | Стоимость |
| --- | --- | --- | --- | --- |
| 1 | `tool-window` (вклад) | Окно справа со списком Red, Green, Blue | Работает: окно зарегистрировано, `list-items` — три элемента | $0,0031 |
| 2 | `document-handler` (обработчик) | «Lines: N» последнего открытого Markdown в строке состояния | Работает: «Lines: 3» | $0,0027 |
| 3 | `dialogs` (служба) | Команда спрашивает имя и приветствует уведомлением | Работает: вопрос, затем «Hello, Ada!» | $0,0016 |
| 4 | `tool-window-handler` (обработчик) | Таблица из трёх файлов, столбцы Name и Size, сортировка по Size | **Не работает:** `manifest.wrong-type: tool-window[0].content: table needs a value`. Агент сам написал: «the reference does not show how a table declares its columns» и придумал `[[tool-window.column]]` | $0,0035 |
| 5 | `processes` (служба) | Команда запускает `git rev-parse --abbrev-ref HEAD` и показывает ветку | **Не работает:** `plugin.exception: ReferenceError: TextDecoder is not defined` | $0,0033 |
| 6 | `key-binding` (вклад) | «Say Hi» на Ctrl+Alt+Shift+K только в редакторе TypeScript | Работает: привязка без проблемы (`editor && editor-language == typescript`), команда показывает «Hi» | $0,0019 |

Запуски 1–3 почти повторили примеры — задачи были к ним близки; поэтому 4–6 даны на то, что требует читать ключи и функции страницы. Исправления в источнике: интерфейс `tool-window-handler` говорит, как объявить каждый вид содержимого, столбцы таблицы и ячейку по виду столбца; интерфейс `processes` — что ввод и вывод — байты, `TextEncoder`/`TextDecoder` в движке нет, как перевести ASCII. **Запуски 4 и 5 после исправления не повторены: лимит шести исчерпан.** Вместо них проверено, что новый текст верен: в копиях ответов 4 и 5 исправлено ровно то, что теперь пишет страница (`content = { table = { columns = [...] } }` вместо придуманных таблиц, `String.fromCharCode` вместо `TextDecoder`), — таблица отдаёт три строки в порядке размера, команда показывает «Current branch: main». Это не запуск читателя.

Ещё один пробел найден при написании примеров, не читателем: события проекта не будят спящий плагин — без `activation` или команды слушатель проекта ничего не слышит молча. Дописано в документацию `project-listener` (и что документ своего языка будит — в `document-listener`).

## 7. Что нужно части Б и шагу 10

- **Часть Б.** Обзор ссылается на `docs/agent/points/README.md`; страницы точек ссылаются на `../errors.md` (без якорей) и на `../examples/<точка>/`. Страницы и примеры попадут во вложение `docs/agent/**` обходом каталога. В обзоре нужно сказать о среде кода плагина то, чего нет в контракте: нет `TextEncoder`/`TextDecoder` (проверено запуском 5), что ещё есть и чего нет в движке (не проверено мной). При слиянии: `NOT_YET` — запись шага 9 (у меня осталась `docs.*` одной строкой, после части Б записи не останется), `reading.rs` — соседние строки вызовов `docs.*` и `contract.*`, `API_VERSION` и `methods.stamp` — если часть Б меняла форму `docs.*`, нужна 0.4.0 и новая отметка (`update-plugin-api.sh`).
- **Шаг 10.** `WEBCYCLONE_POINT=<точка> WEBCYCLONE_POINT_FOLDER=<папка> cargo test -p webcyclone-plugin-host --test points ag8_<точка>` проверяет папку, которую написал агент, проверкой примера точки (ожидания проверок — о примере, для другого плагина нужна своя проверка). Примеры вложены в бинарник дважды (строка в `docs/backlog.md`). Повторить запуски 4 и 5 при независимой проверке документации.

## 8. Что не сделано и не проверено

- Повтор запусков 4 и 5 после исправления — не сделан (лимит).
- Примеры в настоящем окне приложения — не проверены: проверка идёт в хосте со службами ядра для тестов (`TestHost`). Тема в окне Settings, нажатие клавиш, настоящий терминал, настоящий `marksman` (пример `language-server` проверяет регистрацию и `may_run`), настоящий `uname`/`wc`/`npm` (поддельные программы теста) — не проверены.
- Размер ответов не измерен: самая большая страница (`tool-window`) — 27 КиБ, предел ответа `contract.get` — 1 МиБ, `contract.list` — 256 КиБ; ответ по размеру того же порядка, что страница (не проверено).
- Что `--setting-sources ""` не загружает `~/.claude/CLAUDE.md` — проверено только `/context` (категории памяти нет), не по коду Claude Code.

## 9. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. `API_VERSION` 0.3.0: `contract.get` получил поля `script`, `types`, `errors`, `example` и у функций `rule`, `errors`, `throws` — без них ответ не равен странице | Принять |
| 2. Закрытые стороннему точки названы в указателе и в ответе `contract.get` («only built-in plugins use it»), `plugins` среди них | Принять: агент узнаёт, что задание невыполнимо, а не ищет |
| 3. Идентификаторы требований ТЗ генератор убирает из страниц, в WIT они остаются | Принять |
| 4. Дать движку `TextEncoder`/`TextDecoder` (строка в `docs/backlog.md`) | Сделать до приёмки шага 10: задание с программой упрётся в это |
| 5. Два запуска читателя сверх шести, чтобы проверить исправления 4 и 5 | Отдать независимой проверке документации шага 10 |

## 10. Зависимости, `cargo deny`, CI

Новых пакетов и зависимостей нет (`Cargo.toml`, `Cargo.lock` не менялись). `cargo deny` — в шаге «dependency policy» `ci.sh` (раздел ниже).

Прогоны 1–3 — на `6670363`; затем закоммичено и слито `main` = `a289d32` (шаг 8, воспроизведение): конфликт в `reading.rs` — соседние вызовы `plugins.test` и `contract.*`, оставлены оба; `API_VERSION` шаг 8 тоже поднял до 0.3.0, отметка `methods.stamp` слилась сама, `sh scripts/update-plugin-api.sh` после слияния ничего не изменил; WIT и движок шаг 8 не трогал. `sh scripts/ci.sh` из корня:

| Прогон | Итог |
| --- | --- |
| 1 | Упал шаг «format»: псевдоним типа `Carried` в `points/mod.rs` не по rustfmt (10 с) |
| 2 | **Все шаги прошли**: 2914 тестов, 15 пропущено (238 с); `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; модуль-движок и отметка его входов сошлись; сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли; 15 мин 50 с |
| 3 | После теста по трём лицам и отчёта — **все шаги прошли**: 2914 тестов, 15 пропущено (218 с); `cargo deny` — advisories ok, bans ok, licenses ok, sources ok; 9 мин 3 с |
| 4 (после слияния) | Упал один тест шага 8: `plugin-host::recording replay::examples::ag11_qa2_no_console_replays_without_a_difference` — лишний `settings.get` в `document-handler.event` при воспроизведении записи `acme.no-console` (загрузка машины 17). Отдельно — 3 из 3 (по 23 с); в папке этого примера я менял только комментарий шапки `webcyclone.d.ts`. Записан в `docs/backlog.md` как нестабильный под нагрузкой |
| 5 (после слияния) | **Все шаги прошли**: 2946 тестов, 16 пропущено (226 с); `cargo deny` — advisories ok, bans ok, licenses ok, sources ok; 7 мин 58 с (загрузка 16) |

Нестабильные тесты из `docs/backlog.md` в прогонах 2, 3 и 5 не падали. Процессов станции после прогонов нет: `ps` по агентам-читателям и тестам — пусто; временные каталоги читателей удалены.
