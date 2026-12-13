# Этап 6, шаг 2: контракт и методы фиксации

Дата: 2026-12-13. Ветка `s6-contract`, начата на `main` (`5644823c`). Требования: AG-12…AG-17, AG-1, AG-5, AG-6, AG-7, QA-2. Запись решения — `docs/decisions/0125-port-contract-and-methods.md`. План — `docs/plans/stage-6.md`, решения владельца — `docs/decisions/0124`.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| `crates/plugin_api/wit/plugins.wit` | Вариант `port-state` (`none`, `suggested`, `project`, `active`, `stale(api-error)`, `fell-back(api-error)`); поле `port` у `plugin-summary`; поле `code-microseconds: option<u64>` у `plugin-account`. Версия контракта — 0.4.1 (служба только встроенным) |
| Сгенерированное (`plugin_api`, `plugin_engine`, `plugin_host`, запись) и модуль-движок | `sh scripts/update-plugin-api.sh`, `sh scripts/build-plugin-engine.sh`: модуль пересобран (1 868 599 → 1 870 376 байт), `plugin-engine.inputs` — новый отпечаток `plugins.wit` |
| `crates/plugin_api/CHANGELOG.md` | Правило для модулей Rust в шапке (новый обработчик — несовместимое изменение, `0124`); раздел «0.4.1 — дополнено 2026-12-13» |
| `crates/plugin_api/GUIDE.md` | Служба `plugins`: `port` и `code-microseconds` |
| `crates/core/src/error.rs` | 11 кодов: `port.*` (10) и `plugin.module-refused`; `ALL` 243 → 254 |
| `crates/control_api` | 4 метода и их типы (`methods/plugins.rs`), `Plugin::port`, `Account::code_microseconds`, `Port::of`; `NOT_YET` этапа 6; `Effect::Compile`; `API_VERSION` 0.9.0, `methods.stamp`; объяснения 11 кодов (`codes.rs`); «rust» разрешено (`text_problem`); `policy::CLOSED_ACTS` +4 слова; `table::find_answering` и `ctl` через него |
| `crates/plugin_host` | `lifecycle/port.rs` (новый, 32 строки): `rust/` → `project`; `PluginStatus::port`, `Account::code_time`; учёт времени опросов в `runtime::Busy`; счётчик у `Lazy` для всех версий (`Extras::code_time`) |
| `crates/app` | `plugins_service`: `port` и `code_microseconds` в сводке (у встроенных — `none` и отсутствует); `plugins.list` берёт `Plugin::of` (своя копия отображения удалена); места обработчиков `control/plugins/{port,check,gate}.rs` |
| `crates/builtin/plugins` | Окно Plugins: фиксация в столбце «Status», значок кода у работающей Rust-версии, строка подробностей с причиной и местом, время своего кода в учёте; тексты в `locales/en.toml` |
| `docs/agent/methods.md`, `errors.md` | Перегенерированы (версия 0.9.0, `port`, `code_microseconds`, 11 кодов); ждущие методы на страницах не названы |
| `docs/agent/recipes/*.md` (8 страниц) | Ответы методов в рецептах получили `port` и `code_microseconds` (`WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test -p webcyclone-app --test application recipes::`); строки времени и `reloads`, которые обновление переписало значениями этого прогона, возвращены как были — тест сравнивает их по виду |
| Тесты-списки приложения | `application acceptance::ag4_qa1_every_method_that_acts_has_its_row_in_the_rollback` и список сценариев `review_a_fixes` (метод главного потока — сценарий) идут по `table::answering()`: ждущий метод вызвать нельзя, строку отката и сценарий добавляет шаг его обработчика. `application recipes`: `code_microseconds` — измеряемое поле, как `total_microseconds` |
| `scripts/*`, `deny.toml`, `Cargo.lock`, `ci.sh` | Не менялись |

## 2. Что сделано

1. **Состояние фиксации** — одно определение: вариант контракта, его кладёт хост, передаёт служба приложения, читают окно и `plugins.list` (`{"state": "fell-back", "reason": {…}}`). Настоящий источник сейчас один — каталог `rust/` в папке плагина (`project`/`none`); `active`, `stale`, `fell-back`, `suggested` код не производит до шагов 6–8, таблица источников — в `lifecycle/port.rs` и в записи решения, раздел 1. Признак кандидата AG-17 — случай `suggested` того же варианта, его даёт служба `plugins` на шаге 8; контракт шагу 8 не менять.
2. **Время кода плагина** (мера порога владельца) — сделано, а не оставлено шагу 8: 31 строка продукта, как оценила проба. `code-microseconds` — время опросов задачи экземпляра, всех версий плагина в проекте вместе; ожидание служб не входит. Числа — раздел 9.
3. **Методы** `plugins.port` (шаг 3), `plugins.port-check` (шаг 4), `plugins.port-activate`, `plugins.port-info` (шаг 6) — со схемами, текстами, примерами, пределами, кодами и видом; ждут в `NOT_YET`. Выключателя Rust-версии нет (раздел 8, вопрос 4). Согласия человека через API не даются.
4. **Коды** — 11 новых с объяснениями для агента; где годился существующий, взят он (запись решения, раздел 4).
5. **Окно Plugins** — показывает фиксацию и причину отката; место команды человека — `actions.rs` (`Action::Port`), это шаг 3.
6. **Версии** — контракт 0.4.1 (дополнение, как `0095`, `0112`), API управления 0.9.0, страницы и отметка перегенерированы, правило `0124` для модулей Rust записано.
7. **Найдено попутно:** `webcyclone ctl <метод> --help` показывал справку любого метода таблицы, в том числе ждущего. Пока `NOT_YET` был пуст, это не проявлялось; теперь `ctl` ищет только отвечающие (`table::find_answering`). Мост MCP ждущий метод уже не пропускал: сервер отвечает −32601, мост превращает это в «Unknown tool» (мутация M3, раздел 5; моя правка `mcp.rs` ничего не меняла и снята).

## 3. Методы

| Метод | Вид: что читает или меняет | Область, где | Время | Шаг | Ошибки вызова | В ответе при неудаче |
| --- | --- | --- | --- | --- | --- | --- |
| `plugins.port` | действие: папка глобального плагина | проект, `Long` | 60 с | 3 | `plugin.not-found`, `.built-in`, `control.project-plugin`, `plugin.not-now`, `.freeze-failed` | — |
| `plugins.port-check` | действие: компиляция (`Effect::Compile`) | проект, `Long` | 120 с | 4 | `plugin.not-found`, `.built-in`, `.not-now`, `port.no-project`, `.toolchain-missing`, `.no-sandbox`, `.build-stopped` | `build.passed: false` и сообщения |
| `plugins.port-activate` | действие: компиляция, воспроизведение, папка плагина, код плагина | проект, `Long` | 360 с | 6 | те же, `control.project-plugin`, `plugin.not-frozen`, `recording.none` и `recording.*` | `active: false`, `refused`: `port.build-failed`, `.build-stopped`, `.uncovered-handlers`, `.replay-differs`, `plugin.module-refused` |
| `plugins.port-info` | чтение: процесс, плагины, записи | проект, `Long` | 10 с | 6 | `plugin.not-found`, `.built-in` | — |

Кто может звать: агент — каждый (это API агента); человек — те же действия командами окна и Find Action (шаги 3, 4, 6). Только человек: согласие на загрузку компилятора (и на любую установку на машину) — методов для этого нет, у методов фиксации нет иного входа, чем `plugin`, а слова `allow`, `consent`, `download`, `install` в имени или входе действия таблица не принимает (тест). `--safe-mode` отказывает трём действиям (`Effect`), `plugins.port-info` отвечает.

Вход и ответ — в типах `crates/control_api/src/methods/plugins.rs`; страницы методов появятся в `docs/agent/methods.md`, когда у них будут обработчики.

## 4. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. Новые тесты: `cargo test -p webcyclone-control-api --test port` (4), `--test policy ag5_ag13` (1); `cargo test -p webcyclone-plugin-host --test lifecycle port::` (2); `cargo test -p webcyclone-app --test builtin plugins::ag14` (1), `--test application reading::ag12_ag17` (1), `--test control ag1_ag12` (1). Все проходят.

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: одно определение состояния; «проект есть» читается из папки | `plugin_host lifecycle port::ag12_the_project_of_a_port_is_read_from_the_folder` (каталог → `project`, удалён → `none`, файл `rust` и ссылка на каталог → `none`, плагин работает); `control_api port::ag14_ag16_the_port_an_agent_reads_is_the_one_of_the_contract` (каждый случай с причиной); `app application reading::ag12_ag17_…` (`plugins.list` тремя лицами: `project` у плагина с `rust/`, `none` у прочих и у встроенных) | Проходят |
| П. 1: состояния, которых ещё нет, не производятся | Чтение кода: хост даёт `None`/`Project` (`port::of_folder`) и `None` у недоверенного; приложение даёт хостовое и `None` встроенным | Просмотр |
| П. 2, AG-17: учёт времени кода | `plugin_host lifecycle port::ag17_the_account_has_the_time_of_the_code_without_the_waits_for_services` (ожидание службы 600 мс почти не прибавляет, цикл 300 мс прибавляет ≥ 250 мс, перезагрузка не обнуляет); `app application reading::ag12_ag17_…` (у сторонних есть, у встроенных нет) | Проходят |
| П. 3, AG-1: у каждого метода схема, текст, пример его типами, пределы | Существующий `control_api table::ag1_every_method_has_a_text_object_schemas_limits_and_an_example_its_types_read` идёт по `table::all()`, ждущие методы в нём | Проходит |
| П. 3: методы, виды, шаги, только `plugin` на входе | `control_api port::ag12_ag13_ag14_the_methods_of_the_port_wait_for_their_steps` | Проходит |
| П. 3, AG-5: согласия только у человека | `control_api policy::ag5_ag13_a_method_added_to_download_the_compiler_or_install_tools_is_caught` (3 добавленных метода пойманы, 4 метода фиксации — нет); `policy::ag5_the_closed_lists_are_the_ones_the_owner_allowed` (с `Compile`) | Проходят |
| П. 3, AG-1, AG-7: ждущие методы не видны ни в одном лице | `control_api port::ag1_ag7_no_face_and_no_text_names_a_method_that_waits` (страницы `docs/agent`, справочник, ошибки, закрытое, скилл, тексты и схемы отвечающих методов, объяснения кодов; `ctl` — вызов и справка; MCP — список); `app control ag1_ag12_a_method_that_waits_for_its_handler_is_unknown_on_every_face` (настоящий сервер с обработчиками приложения: сокет, бинарный `ctl`, мост MCP — список и вызов); `app lib control::tests::ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait` | Проходят |
| П. 4, AG-6: каждый новый код объяснён | `control_api port::ag6_ag12_every_code_of_the_port_says_what_happened_and_what_to_do`; существующие `agent_docs` (страница ошибок, `codes::problems`) | Проходят |
| П. 4: «rust» в текстах для агента | `control_api agent_docs::ag6_a_text_about_the_sources_is_found` (две строки с Rust приняты, «wasmtime» и прочее — нет) | Проходит |
| П. 5: окно показывает состояние и причину отката | `app builtin plugins::ag14_ag16_ag17_the_window_says_the_port_of_a_plugin_and_why_it_fell_back` (статус каждого случая, значок `active`, строка подробностей с местом паники, Enter открывает `rust/src/lib.rs` 32:31, время своего кода; без переноса — ни слова) | Проходит |
| П. 6: тесты свежести (страницы и отметка совпадают с таблицей), правило `CHANGELOG.md` | `control_api reference::ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table`, `agent_docs` (страницы), `plugin_api` (`pl4_the_changelog_begins…`), сверка входов модуля-движка; `ci.sh` | Раздел 6 |

## 5. Мутации

Сценарий `mutations.py` (scratchpad станции): файл читается в память, правится, запускается тест, файл восстанавливается из копии и получает новое время изменения. Ни одна мутация не сломала сборку — каждая поймана упавшим тестом, а не ошибкой компиляции.

| № | Файл | Что сломано | Тест | Итог |
| --- | --- | --- | --- | --- |
| M1 | `crates/control_api/src/not_yet.rs` | Ждущий метод `plugins.port-info` убран из `NOT_YET` (обработчика нет) | `app lib control::tests::ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait` | поймана |
| M2 | `crates/control_api/src/ctl.rs` | `ctl <метод> --help` ищет во всей таблице | `control_api port::…` | поймана |
| M3 | `crates/control_api/src/mcp.rs` | Мост MCP ищет вызванный инструмент во всей таблице | `app control ag1_ag12_…` | **выжила** |
| M4 | `crates/control_api/src/codes.rs` | «rust» снова запрещено в текстах | `control_api agent_docs::ag6_a_text_about_the_sources_is_found` | поймана |
| M5 | `crates/control_api/src/codes.rs` | Нет объяснения `port.fell-back` (`port.stale` дважды) | `control_api port::…` | поймана |
| M6 | `crates/control_api/src/codes.rs` | Совет кода называет ждущий `plugins.port` | `control_api port::…` | поймана |
| M7 | `crates/control_api/src/policy.rs` | «install» не закрытое слово | `control_api policy::ag5_ag13_…` | поймана |
| M8 | `crates/control_api/src/methods/plugins.rs` | `stale` читается как `project` | `control_api port::…` | поймана |
| M9 | `crates/control_api/src/methods/plugins.rs` | Проверка объявляет `PluginCode` вместо `Compile` | `control_api port::…` | поймана |
| M10 | `crates/control_api/src/not_yet.rs` | `plugins.port-check` ждёт шага 5 | `control_api port::…` | поймана |
| M11 | `crates/plugin_host/src/lifecycle/port.rs` | Ссылка на каталог — проект (`metadata` вместо `symlink_metadata`) | `plugin_host lifecycle port::…` | поймана |
| M12 | `crates/plugin_host/src/lifecycle/port.rs` | `rust/` никогда не проект | `plugin_host lifecycle port::…` | поймана |
| M13 | `crates/plugin_host/src/lifecycle/project.rs` | Хост не кладёт прочитанное в статус | `plugin_host lifecycle port::…` | поймана |
| M14 | `crates/plugin_host/src/runtime.rs` | Время опросов не считается | `plugin_host lifecycle port::…` | поймана |
| M15 | `crates/plugin_host/src/runtime.rs` | Опрос считает на 400 мс больше, чем шёл (как ожидание) | `plugin_host lifecycle port::…` | поймана |
| M16 | `crates/plugin_host/src/lifecycle/lazy.rs` | Версии плагина не получают счётчика | `plugin_host lifecycle port::…` | поймана |
| M17 | `crates/plugin_host/src/lifecycle/lazy.rs` | Перезагрузка обнуляет счётчик | `plugin_host lifecycle port::…` | поймана |
| M18 | `crates/app/src/plugins_service.rs` | Приложение отдаёт `none` вместо состояния хоста | `app application reading::ag12_ag17_…` | поймана |
| M19 | `crates/app/src/plugins_service.rs` | У стороннего плагина нет времени кода | `app application reading::ag12_ag17_…` | поймана |
| M20 | `crates/app/src/plugins_service.rs` | У встроенного плагина есть время кода (0) | `app application reading::ag12_ag17_…` | поймана |
| M21 | `crates/control_api/src/methods/plugins.rs` | `Plugin::of` теряет `port` | `app application reading::ag12_ag17_…` | поймана |
| M22 | `crates/builtin/plugins/src/table.rs` | Окно говорит об `active` словами `project` | `app builtin plugins::ag14_ag16_ag17_…` | поймана |
| M23 | `crates/builtin/plugins/src/details.rs` | Enter на строке фиксации не открывает место причины | `app builtin plugins::ag14_ag16_ag17_…` | поймана |
| M24 | `crates/builtin/plugins/src/table.rs` | Значок кода работающей Rust-версии говорит «снимок» | `app builtin plugins::ag14_ag16_ag17_…` | поймана |
| M25 | `crates/builtin/plugins/src/details.rs` | Подробности не показывают время кода | `app builtin plugins::ag14_ag16_ag17_…` | поймана |

**Поймано 24 из 25.** M3 выжила: мост MCP и без моей правки не пропускал ждущий метод — сервер отвечает на него −32601, а мост превращает −32601 в «Unknown tool» (`mcp::tool_result`). Правка `mcp.rs` ничего не меняла и снята; тест `app control ag1_ag12_…` проверяет само поведение. M12 и M13 сначала падали с общими словами `eventually` («the condition did not become true»): тест получил своё ожидание с сообщением «rust/ was made: the port is None, not Project», обе мутации повторены — пойманы с ним. Каждый прогон — отладочная сборка под нагрузкой соседних станций (`uptime` 7–20).

## 6. CI

`CARGO_INCREMENTAL=0 sh scripts/ci.sh`, отсоединённо, без `--benchmark`.

- **Первый прогон** остановился на шаге «tests»: `application acceptance::ag4_qa1_every_method_that_acts_has_its_row_in_the_rollback` требовал строку отката у каждого действующего метода таблицы, ждущих тоже. Затем отдельный `cargo nextest run --workspace --no-fail-fast`: 3231 из 3239, упали 8 рецептов `docs/agent/recipes` (в ответах методов появились `port` и `code_microseconds`). Список сценариев `review_a_fixes` шёл по тому же `table::all()` (методы `Main | Long`); я поправил его заодно, до отдельного прогона, так что упал ли бы он — не проверено. Правки — раздел 1.
- **Второй прогон — все шаги прошли**: формат, clippy, 3239 тестов (`nextest`, 406 с, 16 пропущены как всегда), модуль преобразователя TypeScript и модуль-движок пересобраны и сверены побайтно, тесты документации, политика зависимостей и лицензий, модули грамматик, сборки приложения без каждого встроенного плагина и без всех. Нагрузка машины во время прогона — 7–21 (соседние станции).

## 7. Не сделано и не проверено

- Обработчиков методов фиксации нет — шаги 3, 4, 6; методы ждут в `NOT_YET` и агенту не видны.
- Случаи `suggested`, `active`, `stale`, `fell-back` никто не производит (шаги 6–8); окно их показывает — проверено на данных теста, не на настоящем плагине.
- Команды человека в окне и Find Action — шаг 3 (место названо: запись решения, раздел 6).
- Текст `plugins.unfreeze` о том, что разморозка выключает Rust-версию, не менялся: до шага 7 это было бы неправдой.
- Время кода — настенное время опросов, не время процессора: под нагрузкой машины оно больше. У встроенных плагинов его нет.
- Окно не сортирует столбец «Code» по фиксации; столбца для времени кода нет (оно в подробностях).
- Картинок окна не снимал: правка — тексты строк и узлов, которые тест проверяет дословно.

## 8. Вопросы оркестратору и владельцу

Каждый сделан по рекомендации; другой ответ — правка этой ветки или следующего шага.

| № | Вопрос | Варианты | Рекомендация |
| --- | --- | --- | --- |
| 1 | Новое действие закрытого перечня `Effect::Compile` (перечень — решение владельца, `0092`) | а) `Compile`: компилирует копию в песочнице, конфигурацию не пишет; б) проверка как чтение (`Kind::Read`) — тогда она шла бы в `--safe-mode`; в) описать прежним действием (`PluginCode`, `Replay`) — неправда | **а** |
| 2 | Имена методов | а) `plugins.port`, `.port-check`, `.port-activate`, `.port-info`; б) группа `port.*` (`port.start`, `port.check`…); в) `plugins.check-port`, `plugins.activate-port` | **а**: владелец назвал `plugins.port`, общий префикс; «enable» в имени запрещён политикой AG-5 |
| 3 | Где признак кандидата AG-17 | а) случай `suggested` состояния фиксации, его даёт служба `plugins` (шаг 8); б) поле `port-candidate: bool`; в) окно и метод вычисляют из учёта и настройки | **а**: одно место правила, контракт шагу 8 не менять |
| 4 | Выключить Rust-версию, оставив плагин замороженным | а) отдельного метода нет: откат `change` ответа `plugins.port-activate` убирает модуль и отметку (плагин заморожен, работает TypeScript), разморозка — черновик; б) `plugins.port-deactivate` сейчас (папка плагина: убирает отметку) и команда человека | **а** сейчас; **б** — совместимым методом на шаге 7, если владелец хочет кнопку для человека |
| 5 | Неудача включения | а) ответ `active: false` с `refused` и подробностями (как `plugins.test`); б) ошибка JSON-RPC с первым сообщением | **а**: сообщений и расхождений много, у каждого место |
| 6 | Исходники `rust/src/` правили после включения | а) `stale`: Rust-версия выключена до нового включения (план: «активна, только пока всё сходится с папкой»); б) работает дальше с признаком «исходники отличаются», как `draft-differs` — тогда нужно поле в контракте | **а**; форма поддерживает только её |
| 7 | **Отметку и модуль в папке плагина может написать сам агент** (он пишет файлы папки и коммитит их): поддельная отметка с верными отпечатками включила бы непроверенный модуль. Решает шаг 6 | а) ворота доверяют только своей записи о пройденных воротах в каталоге данных (SHA-256 модуля + отпечатки снимка и исходников); отметка в папке — для человека и переноса, на другой машине — новое воспроизведение перед включением; б) отметка с кодом подлинности (ключ в каталоге данных); в) доверять отметке в папке | **а** |
| 8 | Ждущие методы не называются в текстах отвечающих (тест). Текст `plugins.port` называет `plugins.port-check` и `plugins.port-activate` | а) влить шаги в порядке 4, 3, 6 — или шаг, чей метод заговорит первым, переписывает упоминания; б) ослабить тест до лиц API без текстов | **а**: тест скажет, какой текст и какой метод |
| 9 | Мера времени кода | а) настенное время опросов (сделано); б) время процессора потока | **а**: дешевле; под нагрузкой меняются и числа порога, это шаг 8 |
| 10 | Версия контракта при правке записей службы `plugins` | а) 0.4.1 «дополнено», как `0095`, `0112`, `0119`; б) 0.4.2 | **а**: сторонний плагин службы не получает; правило для модулей Rust записано |

## 9. Числа

Учёт времени кода (`lifecycle port::ag17_…`, отладочная сборка, три прогона, нагрузка машины 10):

| Вызов | Общее время | Время кода |
| --- | --- | --- |
| Первая команда с загрузкой из байткода | — | 2,2–3,2 мс |
| `await background.sleep(600)` | 607,8–609,1 мс | 0,58–1,40 мс |
| Цикл 300 мс по `Date.now()` | 299,5–299,8 мс | 298,5–299,0 мс |

Учёт — одно `Instant::now()` и одно атомарное сложение на опрос задачи экземпляра; у задач без счётчика (воспроизведение) — ни одного.

## 10. Правка после ответа оркестратора

Второе задание станции (2026-12-13). В ветку влит `main` (`481621c4`): дополнение к `0124` — базовый набор собирается `cargo` без компоновщика системы, вопроса человеку о Command Line Tools на этапе 6 нет, тулчейн — три архива.

**Убрано.** Код `port.no-linker` — из `core::ErrorCode` (`ALL` 255 → 254), его объяснение из `codes::CORE`, со страницы `docs/agent/errors.md`, из ошибок `plugins.port-check` и `plugins.port-activate`, из теста кодов фиксации, записи `0125` и этого отчёта. Признак `linker` — из `machine` ответа `plugins.port-info`, из его текста и примера. Слова о Command Line Tools и компоновщике системы — из текста `plugins.port-check`, из описания места сообщения компилятора (там был компоновщик сборки модуля, слово заменено), из комментариев политики и её теста. Слова `install` и `download` в закрытом перечне политики остались. В `0125` одной строкой сказано, где код и поле вернутся: с первым пакетом набора, которому нужен компоновщик машины, тем же дополнением к `0124`.

**Держится тестом** `control_api port::ag13_no_text_speaks_of_the_tools_of_the_system`: у `machine` ровно `compiler` и `sandbox`; ни страница `docs/agent`, ни страница ошибок, ни скилл сессии агента, ни сводка, текст, схемы и пример любого метода таблицы (ждущие тоже), ни объяснение кода, ни тексты окна Plugins (`locales/en.toml`) не говорят «command line tools» и «linker». Вернуть код целиком не даст и `port::ag6_ag12_…` (список кодов фиксации — точный). Мутации, каждая поймана новым тестом:

| № | Что сломано | Итог |
| --- | --- | --- |
| N1 | Признак `linker: bool` снова в `PortMachine` | поймана |
| N2 | Текст `plugins.port-check` снова говорит о command line tools | поймана |
| N3 | Объяснение `port.toolchain-missing` говорит о компоновщике | поймана |
| N4 | Строка окна Plugins говорит о command line tools | поймана |

**Ответы оркестратора на раздел 8.** 1 — `Effect::Compile` остаётся, оркестратор выносит его владельцу. 2, 3, 5, 6, 9, 10 — как сделано. 4 — выключателя нет, вернёмся на шаге 7. 7 — вариант (а): записан в `0125` (раздел 8, «Решение оркестратора для шага 6») как решение для шага 6; таблица источников `active` и `stale` в `0125` и в `lifecycle/port.rs` говорит теперь о записи ворот в каталоге данных, сверенной с папкой; текст `plugins.port-activate` — что включается только пройденное своими воротами, принесённый модуль воспроизводится заново. **Формы контракта и методов от этого не меняются**: запись ворот приложение пишет само, как кэш байткода заморозки (`0079`), это не файл конфигурации, а откат `change` включения по-прежнему выключает Rust-версию. 8 — порядок слияния берёт на себя оркестратор.

**Версия API.** Форма `plugins.port-info` изменилась, а 0.9.0 ещё не в `main`: отметка `methods.stamp` пересчитана от отметки `main` (0.8.0) — версия 0.9.0 та же, без лишней 0.10.0.

**CI.** `CARGO_INCREMENTAL=0 sh scripts/ci.sh` на ветке со слиянием и правкой — все шаги прошли: 3240 тестов (на один больше — новый), сверка модуля-движка и модуля преобразователя, политика зависимостей и лицензий, сборки приложения без каждого встроенного плагина.

