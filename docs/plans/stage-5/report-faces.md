# Этап 5, долг шагов 5–8: три лица

Дата: 2026-12-06. Ветка `s5-faces`, начата на `a289d32` (`main`); влит `main` `ada1752` (шаг 9, часть A — справочник точек, `contract.*`, `0099`): конфликт в `reading::ag1_ag7…` (вызовы `contract.*` из `main` и мои вызовы методов шага 5 вместо `OWED`), после слияния `sh scripts/update-plugin-api.sh` и `sh scripts/build-plugin-engine.sh` — выходы и модуль-движок не изменились. Требования: AG-1, AG-3, AG-4, AG-5, AG-6, AG-9, AG-11, REL-1, QA-1, QA-2. Записи решения нет: решений сверх исправлений не принималось, два исправленных класса и вопросы — ниже. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; загрузка во время работы 10–45 (соседние станции).

Нарушений правил запуска продукта нет: бинарник `webcyclone` запускался только тестами (`ctl` и мост MCP основы шага 4 — с `WEBCYCLONE_CONFIG_DIR` временного каталога теста), приложение целиком не запускалось ни разу; каталоги, связка ключей и буфер обмена владельца не трогались.

## Вывод

Каждый из 26 отвечающих методов (24 шагов 3–8 и `contract.list`, `contract.get` шага 9, влитые из `main`) `control_api::table::answering()` проверен через сокет, `webcyclone ctl` и мост MCP настоящего приложения на основе шага 4: ответ и отказ с одним кодом. Методы, которые пишут, — с одним следом на каждом лице (коммит с именем агента этого лица, уведомление человеку с ним же) и откатом через другое лицо, с файлами и поведением после отката. Список «метод → тесты» — в одном месте (`THROUGH` в `crates/app/tests/application/faces.rs`), сторож роняет CI на методе без теста. Приёмочная цепочка этапа идёт целиком через `ctl`. `OWED` удалён. Найдены и исправлены два класса расхождений: предел запроса зависел от лица; диапазоны чисел, которые схема входа называет агенту, сервер не проверял.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок), ядро (`core`, `ui`, `editor`, `plugin_api`) | Нет |
| Общие файлы (`Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs`, `scripts/ci.sh`, `deny.toml`) | Нет |
| `docs/backlog.md` | Удалена строка долга `OWED` (2026-12-06); две строки в конец (раздел 7) |
| `crates/control_api/src/server.rs` | Предел запроса метода меряет параметры без `_meta` одной строкой JSON (`size_of`), а не строку запроса; отказ `control.too-large` с местом `method <имя>, params` и размером (`too_large_for`). `_meta` читается до предела. Раздел 3, находка 2 |
| `crates/control_api/src/table.rs` | `parse` отказывает числу вне `minimum`/`maximum` схемы входа метода (`out_of_range`, таблица диапазонов строится один раз); описание `Limits::input`. Раздел 3, находка 1 |
| `crates/app/src/control/recording.rs`, `crates/app/locales/en.toml` | Предмет изменения `recording.stop` (его видит человек в уведомлении) — из ресурсов `agent_changes.recorded`, текст тот же (QA-4). Раздел 3, находка 5 |
| `crates/control_api/src/channel_tests/messages.rs` (тест шага 3) | `rel1_a_thousand_connections_…`: цикл повтора звал `Conn::call`, которая сама падает на ответе без `id`, — отказ `control.too-many-connections` до того, как сервер увидел закрытия, ронял тест вместо повтора (строка backlog о нестабильных под нагрузкой); теперь отказ читается как ответ и цикл повторяет до 5 с. Проверено порчей: с 16 открытыми подключениями цикл повторял 5,06 с и упал со своим отказом в сообщении |
| `crates/app/tests/control_calls/mod.rs` (основа шага 4) | `Face::agent()` (имя агента лица: `socket`, `ctl`, клиент MCP `test-client`), `Face::next()`, `CLIENT`, `Api::refused` (отказ, один на всех лицах); код выхода `ctl` при отказе сверяется с `ctl::exit_for` продукта (неизвестный метод — 2, «командная строка»), а не всегда 1 |
| Схемы, `API_VERSION`, `methods.stamp`, `docs/agent/methods.md` | Не менялись |

## 2. Метод → тест

Все тесты — в бинарнике `webcyclone-app::application`. «Пишет» — `Faces::writes`: на каждом лице вызов → в истории сверху изменение агента этого лица этим методом, других коммитов нет → уведомление «`<агент>` changed the settings or plugins: `<предмет>`» → действие видно → откат через следующее лицо (сокет → `ctl` → MCP → сокет) с тем же следом отката → файлы конфигурации байт в байт как до вызова → поведение как до вызова; ответы трёх лиц одной формы (идентификаторы изменений, время, размер записи и учёт плагина замаскированы). «Действует» — `Faces::acts`: вызов каждым лицом, ответы одной формы, файлы не менялись. «Читает» — `Api::faces` основы: ответы равны. «Отказ» — `Api::refused`: одна ошибка (код, место, слова; у MCP — её текст) на каждом лице; после отказов история и файлы те же.

| Метод | Ответ тремя лицами | Отказ тремя лицами, код |
| --- | --- | --- |
| `app.info` | `control_calls::ag1_a_method_of_the_running_application_answers_through_the_three_faces` | `faces::ag1_ag2_what_reads_answers_alike_by_each_face`: `control.invalid-params` |
| `documents.list` | `reading::ag2_ag1_the_open_documents_their_selection_and_their_texts_by_each_face` | `faces::ag1_ag2_…`: `project.not-open` |
| `documents.text` | `reading::ag2_ag1_the_open_documents_…` | `reading::ag6_sec1_documents_text_refuses_…`: 5 видов |
| `diagnostics.list` | `reading::ag2_ag6_sec1_the_diagnostics_of_the_files_of_the_project` | там же |
| `plugins.list` | `reading::ag2_ag6_the_plugins_of_the_project_and_their_consoles`, `faces::ag1_ag2_…` | `faces::ag1_ag2_…`: `project.not-open` |
| `plugins.log` | `reading::ag2_ag6_the_plugins_…` | там же |
| `plugins.create` | пишет: `faces::ag1_ag3_ag4_a_plugin_created_reloaded_frozen_and_unfrozen_by_each_face` (зарегистрирован сразу, после отката — ушёл) | там же: `plugin.reserved-id` |
| `plugins.reload` | действует: там же (каждое лицо загружает код заново: `reloads` +1) | там же: `plugin.built-in` |
| `plugins.freeze` | пишет: там же (`frozen/`, статус «заморожен»; после отката — черновик) | там же: `plugin.already-frozen` |
| `plugins.unfreeze` | пишет: там же (после отката — снова заморожен) | там же: `plugin.not-found` |
| `plugins.test` | `replay::ag11_ag1_a_recording_of_the_application_replays_through_the_three_faces` (шаг 8) | там же: `recording.not-found` |
| `commands.list` | `faces::ag1_ag2_…` | там же: `project.not-open` |
| `commands.execute` | пишет: `faces::ag1_ag3_ag4_a_command_settings_and_keys_by_each_face` (`ui.select-theme`: тема; после отката — прежняя) | там же: `commands.unknown`, `control.person-only` |
| `settings.list` | `faces::ag1_ag2_…` | там же: `project.not-open` |
| `settings.set` | пишет: `faces::ag1_ag3_ag4_a_command_…` (значение в силе сразу; после отката — прежнее) | там же: `settings.wrong-kind` |
| `settings.reset` | пишет: там же (`origin: default`; после отката — значение файла) | там же: `settings.unknown` |
| `keymap.bind` | пишет: там же (клавиши работают сразу; после отката — прежние) | там же: `keymap.invalid-keys` |
| `keymap.unbind` | пишет: там же | там же: `keymap.invalid-keys` |
| `changes.list` | `faces::ag1_ag2_…` | там же: `control.invalid-params` (`limit: 0`, находка 1) |
| `changes.commit` | пишет: `faces::ag1_ag4_edits_committed_and_rolled_back_by_each_face` (правка агента на диске; откат возвращает файл до правки) | там же: `changes.nothing` |
| `changes.rollback` | пишет: там же (откат изменения сокета каждым лицом, откат отката — следующим; значение в силе каждый раз) и в каждом `writes` | там же: `changes.unknown-change` |
| `recording.start` | действует: `faces::ag1_ag9_ag4_a_recording_started_and_stopped_by_each_face` (человек видит уведомление записи, статус плагина — «идёт запись») | там же: `recording.invalid-name` |
| `recording.stop` | пишет: там же (файл записи с двумя вызовами; после отката — нет) | там же: `recording.not-on` |
| `recording.list` | `control_calls::ag1_a_method_…` | там же: `plugin.not-found` |
| `contract.list` | `contract_points::ag2_ag6_ag7_the_extension_points_by_each_face` (шаг 9, из `main`) | `faces::ag1_ag2_…`: `control.invalid-params` |
| `contract.get` | там же | `faces::ag1_ag2_…`: `contract.unknown-point` (у теста шага 9 отказ — через `match`, сторож его не видит) |

Сторож — `faces::ag1_qa1_every_method_that_answers_has_its_tests_through_the_three_faces` (обычный `#[test]`): у каждого метода `answering()` есть строка `THROUGH`; каждая строка — отвечающий метод; каждый названный тест есть в `tests/application/<модуль>.rs` с атрибутом теста; в их телах есть вызов метода по имени через три лица с ответом (`.faces(`, `.acts(`, `.writes(` без `unwrap_err`/`expect_err`) и с отказом (`.refused(` или `.faces(…)` с `unwrap_err`/`expect_err`). После слияния `main` (шаг 9, часть A) сторож сразу потребовал строк `contract.list` и `contract.get`: они добавлены. `docs.list` и `docs.get`, выйдя из `NOT_YET`, без строки — красный CI с текстом, что сделать.

## 3. Что нашлось

| № | Что | Класс | Исправлено | Тест |
| --- | --- | --- | --- | --- |
| 1 | `changes.list {"limit": 0}` отвечал изменением, хотя схема входа, которую читает агент, говорит 1–1000 (`count()` молча зажимал) | Диапазоны схемы входа проверял не сервер, а отдельные обработчики (шаг 4 — `diagnostics.list`, `plugins.log`), третий — нет | `table::parse` (через неё читает вход каждый обработчик) отказывает числу вне `minimum`/`maximum` параметра схемы метода, теми же словами, что шаг 4 (`` `limit` is 0, not 1 to 1000 ``) | `control_api table::ag6_ag1_a_number_outside_the_range_its_schema_names_is_refused` (каждый диапазон каждого метода: ниже, выше — отказ, границы — читаются; диапазонов 3), `faces::ag1_ag2_…` (отказ тремя лицами) |
| 2 | Те же параметры `settings.reset` длиной на 59 байт меньше предела 4 КиБ: сокет — `settings.unknown`, `ctl` и мост MCP — `control.too-large` | Предел запроса метода мерил строку JSON-RPC, а строку `ctl` и моста пишут они сами и добавляют `_meta` агента; агент на сокете пишет свою, с пробелами или без — ответ зависел от лица и от записи | Сервер меряет параметры без `_meta` одной строкой JSON (счётчик байт без копии); отказ — `control.too-large` с местом `method <имя>, params`, размером и пределом. Предел строки (1 МиБ) не менялся | `faces::ag1_ag6_rel1_the_limit_of_a_request_is_the_same_by_each_face` (короче предела на обёртку JSON-RPC, ровно на пределе — метод отказывает сам одинаково на всех лицах; на байт больше — `control.too-large` на всех) |
| 3 | Основа шага 4 ждала код выхода `ctl` 1 у любого отказа; неизвестный метод `ctl` отказывает с 2 («командная строка», `ctl::exit_for`) | Основа, не продукт | Основа сверяет код выхода с `ctl::exit_for` | Все тесты лиц |
| 4 | Неизвестный инструмент MCP — ошибка протокола −32602 «Unknown tool», сокет и `ctl` — `control.unknown-method` | Решение `0093` по спецификации MCP, тест канала `tests/control` | Не расхождение, не менялось | — |
| 5 | Предмет изменения `recording.stop` — литерал `format!("recording {plugin}")`; человек видит его в уведомлении (QA-4: строки интерфейса — в ресурсах) | Единственный предмет изменения агента вне `agent_changes.*` | Ключ `agent_changes.recorded`, текст тот же | `policy qa4_every_used_string_has_an_english_text_and_every_text_is_used` (ключ есть и используется); своего теста на «литерал» нет — строка backlog |
| 6 | `plugins.freeze` агента в проекте, окно которого не нарисовало первого кадра, ждёт ворота PL-3 до срока метода: `call.timeout` через 60 с (тест `reading::ag1_ag7…` кадра не рисовал) | Методы, исполняющие код стороннего плагина (заморозка, команда плагина, запуск записанного), ждут первого кадра окна | Не исправлено: поведение для ждущего проекта (REL-3) — решение владельца (вопрос 2); тест `reading::ag1_ag7…` рисует первый кадр, как настоящее окно | Строка backlog |

Обработчики и приложение в остальном не разошлись: те же отказы и следы, что в тестах шага 5 без сокета (`control_actions.rs`), на всех трёх лицах.

## 4. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. `cargo nextest run -p webcyclone-app --test application --locked -E 'test(/^faces::|^reading::|^control_calls::|^recording::|^replay::/)'` — все проходят (раздел 8); `cargo nextest run -p webcyclone-control-api --locked` — все проходят (после слияния — 32 теста пакета в прогоне CI). Время тестов `faces::*` в последнем прогоне CI — 0,07–5,9 с каждый (под загрузкой 25 при первых прогонах — 10–13 с).

| Пункт или требование | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: каждый отвечающий метод — ответ и отказ тремя лицами настоящего приложения | Таблица раздела 2 | Проходят |
| П. 1: пишущие — тот же след на каждом лице (коммит с именем агента лица, уведомление) и откат через другое лицо | `Faces::writes` в 4 тестах: `commands.execute`, `settings.set/reset`, `keymap.bind/unbind`, `plugins.create/freeze/unfreeze`, `changes.commit/rollback`, `recording.stop`; `recording.start` — `acts` с уведомлением записи | Проходят |
| П. 1, «форма и поведение» | Ответы сравниваются по форме (`shape`), действие проверяется после вызова и после отката (значение настройки, клавиши, тема, регистрация плагина, заморозка, файл записи) | Проходят |
| П. 1а: `OWED` — вызовы 11 методов, список удалён, строка backlog убрана | `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` (26 методов после слияния: ответ и пример — по схеме ответа); первый кадр окна рисуется (находка 6) | Проходит |
| П. 2: сторож | `faces::ag1_qa1_every_method_that_answers_has_its_tests_through_the_three_faces` | Проходит |
| П. 3: цепочка через `ctl` | `faces::ag1_ag3_ag4_ag5_the_chain_of_the_stage_through_ctl`: `plugins.create` → правка `plugin.toml`, `strings/en.toml`, `src/main.ts` на диске → `changes.commit` (3 пути, агент `ctl`) → `plugins.reload` (`running`) → `commands.execute` новой команды («Counted 3») → `plugin.toml` с `[permissions] clipboard` → `changes.commit` → `plugins.reload`: `asking: true`, разрешение `granted: false, new: true`, человеку — вопрос (`PLUGINS_ASK`); в таблице, из которой каждое лицо строит свой список, нет метода ответа; `commands.execute` `app.plugin-permissions` и `plugins.review-permissions` — `control.person-only` на всех лицах; плагин всё ещё ждёт → `changes.rollback {since}` (2 изменения, `plugins: ["acme.chain"]`) → файлы шаблона байт в байт, `asking: false`, команды нет (`commands.unknown`), команда шаблона говорит «Hello from acme.chain» → `changes.rollback` создания → папки нет, плагин ушёл; история — 5 изменений агента `ctl`, найденного нет | Проходит |
| П. 4: расхождения — класс | Раздел 3, находки 1 и 2 | Исправлены |
| Правило: ни сна, ни опроса в тестах GPUI | Новые тесты ждут только основу (задачу сервера или ответ) и `Faces::until` (сигнал статусов плагинов проекта или уведомлений; `LIMIT` 120 с превращает зависание в отказ с текстом, ожидая на канале, а не опросом); `advance_clock` не нужен | — |
| AG-1 | Раздел 2 | Проходят |
| AG-3, AG-4, AG-9 | Пишущие и цепочка | Проходят |
| AG-5 | Цепочка; `control.person-only` тремя лицами в `faces::ag1_ag3_ag4_a_command_…` | Проходят |
| AG-6 | Каждый отказ сравнивается целиком (код, место, что, ожидалось, совет) на сокете и `ctl`, у MCP — текст | Проходят |
| AG-11 | `replay::ag11_ag1_…` (шаг 8) в `THROUGH` | Проходит |
| REL-1 | Находка 2; отказы ничего не пишут и не коммитят (сравнение истории и файлов после отказов в 4 тестах) | Проходят |
| QA-1 | `sh scripts/ci.sh` | Раздел 8 |
| QA-2 | Идентификаторы требований в именах тестов и в сообщении коммита | — |

## 5. Новые тесты и проверка возвратом ошибки

Порча — в рабочей копии, файл возвращался копией с новым временем изменения (`touch`), `git diff` после — пуст.

| Тест | Порча | Что сказал |
| --- | --- | --- |
| `faces::ag1_qa1_…` (сторож) | Строка `settings.set` убрана из `THROUGH`; у `keymap.unbind` назван тест, который его не вызывает | «settings.set answers and has no test through the three faces: call it by each face with an answer (`faces`, `acts`, `writes`) and a refusal (`refused`) … name the test in THROUGH»; «keymap.unbind: […] do not call it by each face with an answer» и «… with a refusal» |
| `faces::ag1_ag2_what_reads_…` | Убрана проверка диапазонов в `table::parse` | «changes.list {"limit":0}: answered {"changes":[…]}, where each face must refuse» |
| `control_api table::ag6_ag1_a_number_outside_…` | То же | «diagnostics.list took limit 0 outside 1 to 10000» |
| `faces::ag1_ag3_ag4_a_command_settings_and_keys_…` | `agent_changes::change` пишет агента `socket` при любом лице | «commands.execute by Ctl: the latest change is not a change of agent by ctl with 0a3ddcc…: {…"agent":"socket"…}» |
| `faces::ag1_ag4_edits_committed_and_rolled_back_…` | Откат агента не говорит человеку (`finish(asked, None, cx)` в `changes.rollback`) | «changes.rollback by Ctl: the notification of the person; left: None; right: Some("ctl changed the settings or plugins: Roll back: format on save")» |
| `faces::ag1_ag3_ag4_a_plugin_created_…` | `plugins.reload` не перезагружает (убран `plugins.reload(&id).await?`) | «each face loads it anew: [0, 0, 0]» |
| `faces::ag1_ag9_ag4_a_recording_…` | `recording.stop` пишет файл вне изменения (коммит пуст) | «Socket: the file of the recording is no change: {…}» (первый вид проверки падал на откате помощника с `changes.nothing-to-roll-back` — сообщение переписано) |
| `faces::ag1_ag3_ag4_ag5_the_chain_…` | `changes.rollback {since}` откатывает только последнее | «both commits of the edits since the creation are rolled back: {…"rolled_back":["ab602c1…"]…}; left: Some(1), right: Some(2)» (первый вид — без пояснения; дописано) |
| `faces::ag1_ag6_rel1_the_limit_…` | Прежний сервер (предел по строке) — тест написан до исправления | «settings.reset {"key":"k…k"}: ctl and the socket; left: Err(control.too-large …); right: Err(settings.unknown …)» |
| `reading::ag1_ag7_…` (без `OWED`) | Убран вызов `commands.list` | «commands.list: answers and is not called here» (первый вид порчи — убран `plugins.freeze` — уронил следующий вызов `plugins.unfreeze` с `plugin.not-frozen`: тоже красный, но не тем словом; заменён) |

## 6. Что нужно шагам 9 и 10

| Шаг | Что |
| --- | --- |
| 9 | Методы `docs.list`, `docs.get`, выйдя из `NOT_YET`, роняют сторож, пока у них нет строки `THROUGH` и теста с ответом и отказом тремя лицами (`Faces` в `faces.rs`); их вызов — и в `reading::ag1_ag7…` (уже падает без него). В справочнике сказать, что предел запроса метода — параметры без `_meta` одной строкой JSON (находка 2; текст справочника не менял, чтобы не пересекаться со станцией документации) |
| 10 | Цепочка через `ctl` есть: `faces::ag1_ag3_ag4_ag5_the_chain_of_the_stage_through_ctl`; агент `ctl` без `--agent` и `WEBCYCLONE_AGENT` называется `ctl`, моста MCP — именем клиента. Агент, работающий с ждущим проектом прошлого запуска, может упереться в находку 6 (не проверено в настоящем окне). Помощники: `Faces::writes`, `acts`, `until`, `Api::refused`, `Face::agent`, `Face::next` |

## 7. Строки backlog

- Находка 6: методы, исполняющие код стороннего плагина в проекте без первого кадра окна.
- Находка 5: нет проверки, что каждый предмет изменения агента берётся из ресурсов.

## 8. CI

`sh scripts/ci.sh` из корня. Загрузка машины 13–45 (соседние станции).

| Прогон | Дерево | Итог |
| --- | --- | --- |
| 1 | Работа до слияния (коммит `4604ea0`) | **Все шаги прошли**: 2894 теста, 16 пропущено |
| 2 | Слияние `main` `ada1752` | Упал `lsp launched::rel3_nav4_after_a_restart_…`: «a server for each project», 3 процесса вместо 2. Тест считает всех прямых детей процесса теста (`ps -o pid,ppid`); третьим под нагрузкой может быть не сервер — гипотеза, **не проверено**. Отдельно 3 из 3 |
| 3 | То же | Упал `application agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` (шаг 6): «the condition did not become true» — срок `testing::eventually` 20 с при загрузке 25. Отдельно 3 из 3 (23–28 с) |
| 4, 5 | То же | Упал `control-api channel_tests::messages::rel1_a_thousand_connections_…` (строка backlog о нестабильных): цикл повтора не повторял — исправлено (раздел 1), отдельно 3 из 3, порча — раздел 1 |
| 6 | С исправлением теста шага 3 | Упал `plugin-host recording replay::examples::ag11_qa2_no_console_replays_without_a_difference` (шаг 8): `other-answer` на `calls[219]` при загрузке 45 — тот же вид, что строка backlog о пределах по стенным часам при воспроизведении. Отдельно 2 из 2. Остальные 2954 теста прошли |
| 7 | То же (итоговое, без отчёта) | **Все шаги прошли**: 2955 тестов, 16 пропущено; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; модули преобразователя, движка и грамматик — из своих исходников; сборка и clippy без каждого встроенного плагина и без всех (AR-1) |

Отчёт добавлен после прогона 7: тесты его не читают; строки backlog были в дереве прогонов 2–7.

## 9. Зависимости и `cargo deny`

Новых зависимостей нет. `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok (прогоны 1 и 7).

## 10. Что не сделано и не проверено

- Настоящее окно продукта: всё проверено тестами GPUI с настоящими сокетом, бинарником `ctl` и мостом MCP; уведомления — данные хранилища уведомлений.
- Находка 6 в продукте (ждущий проект REL-3, собранный вызовом, и окно фоновой вкладки) — **не проверено**: среда тестов GPUI рисует окна по просьбе теста и не говорит, рисует ли настоящее окно фоновой вкладки кадр; механизм найден чтением `Lazy::make` (`gate.wait()`) и тестом без кадра.
- Под нагрузкой первого прогона (шесть тестов разом, холодный кеш движка) команда плагина `acme.counter.go` агента один раз не уложилась в 5 с (`call.timeout` обработчика); отдельно и в следующих прогонах — проходит. Тот же вид, что строки backlog о нестабильных под нагрузкой.
- Имя агента из `--agent`, `WEBCYCLONE_AGENT` и `_meta.agent` через три лица этими тестами не проверялось (проверено тестами канала шага 3 `tests/control`).
- Предел строки 1 МиБ и предел ответа через `ctl` и MCP — не трогались и не проверялись заново.
- Цена новой проверки диапазонов: таблица диапазонов строится из схем всех методов один раз на процесс, при первом вызове, на потоке сервера — 1,2 мс в выпускной сборке (проба тестом, выпускная сборка удалена `cargo clean --release`), дальше — десятки наносекунд; в отладочной сборке не мерено.
- Причина 3 процессов в `lsp launched::rel3_nav4…` под нагрузкой — **не проверено** (прогон 2 раздела 8).

## 11. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Предел запроса метода — параметры без `_meta` одной строкой JSON (было: вся строка запроса, разная у лиц) | Принять: одни параметры — один ответ на каждом лице; предел строки (1 МиБ) по-прежнему защищает от длинных сообщений |
| 2. Метод агента, исполняющий код стороннего плагина в проекте, окно которого не нарисовало первого кадра (ждущий проект REL-3): ждать до срока метода (сейчас), отказывать сразу `plugin.not-now` с советом «попросите человека перейти к проекту» или открыть ворота PL-3 вызову агента | Отказывать сразу: PL-3 («ничего стороннего до первого кадра») остаётся, агент не ждёт 60 с и знает, что делать |
