# Этап 4, шаг 4: жизненный цикл плагинов

Дата: 2026-12-05. Ветка `s4-lifecycle`, начата на `ca2dcbb`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0, wasi-sdk 34.0. Требования: PL-2, PL-3, PL-16, PL-18, PL-19, PL-20, PL-21, AG-6, AR-1, AR-4, AR-5, SEC-1, SEC-2, REL-1, QA-2. Решение: `docs/decisions/0076-plugin-lifecycle.md`.

## 1. Правки контракта, ядра, движка и общих файлов

- **Контракт (WIT `crates/plugin_api/wit`) не менялся.** Справочник `GUIDE.md`: правило отображения дополнено строкой «запись, все поля которой могут отсутствовать, может отсутствовать сама» (`[permissions]` без `files`); абзац о том, как плагин живёт в приложении; строка «Кто что реализует» шага 4 — «Готово»; про сверку методов с вкладами.
- **Мир движка** (`crates/plugin_engine/wit/engine.wit`, пакет `webcyclone:engine`, не контракт): `engine.links` — связи модулей, которые разрешил преобразователь TypeScript (без них `import "./scan"` не загружался движком), и `engine.handlers` — методы обработчиков загруженного плагина для `plugin.missing-handler`. Модуль пересобран `sh scripts/build-plugin-engine.sh`, отметка входов обновлена. Двоичный файл модуля конфликтует при слиянии с любой другой ветвью, менявшей движок или контракт: после слияния — пересборка скриптом.
- **Ядро** (новых служб нет): `core::contribution_place` (бывшая закрытая `check::place`: как ошибки реестра называют вклад — читатель кладёт их на строку вклада); `core::Seen` публичный (отсев событий наблюдателя глобальной папки, `0066`); `Paths::plugins` (каталог настроек), `Paths::project_plugins`, `Paths::plugin_cache` (каталог данных `0073`); `StatusItems` показывает `status-item.initial`, пока плагин сам не сказал о элементе.
- **Генератор**: новый выход `crates/plugin_api/bindgen/tests/bindings/manifest.rs` → `crates/plugin_host/src/manifest/generated.rs`, тест `ar2_pl2_plugin_toml_and_its_reader_match_the_wit_files`; строка в `scripts/update-plugin-api.sh`.
- **Общие файлы**: `Cargo.lock` (рёбра `plugin_host` → `toml`, `notify`, `webcyclone-core`, `webcyclone-plugin-typescript`; новых пакетов нет); `crates/app/Cargo.toml` — пример `plugin_reload`; `crates/app/src/application.rs` — `Startup.plugins`, `PluginStartup`, `Application.plugins`, запуск `ProjectPlugins` в `open_now`, первый кадр, `run(…, safe_mode)`; `crates/app/tests/policy/architecture.rs` — `plugin_host` → `plugin_typescript`; `docs/backlog.md` — четыре строки. `scripts/ci.sh`, `deny.toml`, корневой `Cargo.toml` не менял.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1. Читатель `plugin.toml` | `plugin_host::manifest`: `read_folder`, `parse`, `ReadManifest::locate`; генерируемый читатель всех 24 вкладов; ошибки `manifest.syntax`, `.unknown-key`, `.missing-key`, `.wrong-type`, `.unknown-value`, `.too-big`, `.not-utf8`, `.invalid-locale` с путём ключа, строкой и столбцом UTF-16; строки — `strings/<язык>.toml` (синтаксис проверяется с местом); `main` по умолчанию `src/main.ts`; три примера справочника — `crates/plugin_host/tests/folders` |
| 2. Поиск | `ProcessPlugins` (глобальная папка, `--safe-mode`), `ProjectPlugins` (проектная — по доверию, подписка на `ProjectTrust`); дубликат, `plugin.folder-mismatch`; состояния `PluginState` и `PluginStatus`; флаг `--safe-mode` в `cli.rs`, строка справки, сообщение в окне |
| 3. Регистрация и ленивая активация | `LazyHandlers` в реестре как `TrustLevel::ThirdParty`; что будит, что нет (`0076`); ворота первого кадра (`window.on_next_frame`); `activation.language` — встроенный плагин хоста `plugin-activation` со слушателем документов; `project-file` — наблюдатель проекта; `status-item.initial` в ядре |
| 4. Черновик | `lifecycle::draft`: чтение папки и преобразование на своих потоках, кэш wasmtime в `Paths::plugin_cache()`; движок и преобразователь — в фоне после первого кадра, если есть плагин с кодом; ошибки с `source`; сверка методов с вкладами (`plugin.missing-handler` у строки вклада) |
| 5. Горячая перезагрузка | Наблюдатель глобальной папки на процесс (`notify`, пауза 50 мс, `core::Seen`), проектные — через наблюдатель проекта; работник на плагин (одна версия в работе, одна в очереди), отпечаток исходников; прежняя версия при ошибке; правка `plugin.toml` — перерегистрация; удаление и появление папки; `frozen/frozen.toml` не перезагружается |
| 6. Место для шага 5 | `LoadDecision`, `AskedForNothing` (продукт), `GrantAsked` (тесты); `WaitsForPermissions` |
| 7. Подключение к приложению | Один `ProcessPlugins` на процесс (`projects::Process`), `ProjectPlugins` на окно проекта, закрытие в `teardown`; выход не ждёт; сборка без каждого встроенного плагина (шаги AR-1 `ci.sh`) |
| 8. Учёт | `Account`: вызовы, ошибки, время, последняя ошибка (ядро), память экземпляра (ограничитель wasmtime), перезагрузки, журнал `console` — 1000 строк и не больше 1 МиБ |
| 9. Тесты | Раздел 3; пример `crates/app/examples/plugin_reload` |
| 10. Решение | `docs/decisions/0076-plugin-lifecycle.md` |

## 3. Чем проверено

| Требование или пункт | Проверка | Результат |
| --- | --- | --- |
| PL-2, AR-2: читатель совпадает с WIT | `cargo test -p webcyclone-plugin-api-bindgen --test bindings` (`ar2_pl2_plugin_toml_and_its_reader_match_the_wit_files` и прежние) | ok |
| PL-2: три примера справочника читаются и регистрируются | `manifest::tests::pl2_the_three_examples_of_the_guide_are_read_and_registered` (порядок вкладов — порядок файла, разрешения, тексты на двух языках, значение настройки) | ok |
| PL-2: что отсутствует — по правилу | `pl2_what_is_absent_follows_the_rule_of_the_guide` | ok |
| PL-2: каждый вклад контракта — массив таблиц | `pl2_every_contribution_of_the_contract_is_an_array_of_tables` | ok |
| AG-6: ошибка файла — код, строка, столбец | `ag6_an_error_of_plugin_toml_has_a_code_and_a_place_in_the_file` (14 случаев) | ok |
| AG-6: ошибка реестра — строка вклада | `ag6_an_error_of_the_registry_points_at_the_line_of_its_contribution`; `lifecycle folders::pl2_ag6_what_cannot_be_registered_is_told_with_its_place` (`contribution.foreign-id` у `plugin.toml:6:1`) | ok |
| AG-6, QA-4: `strings/`, не UTF-8, больше 1 МиБ, нет файла | `ag6_the_files_of_the_folder_are_checked_with_their_places` | ok |
| PL-16, REL-1: враждебный `plugin.toml` | `pl16_a_hostile_plugin_toml_is_an_error_not_a_crash`: вложенность `[` ~0,5 млн, `{ b = ` ~87 000, ключ из ~0,5 млн сегментов, массив ~0,35 млн чисел, 30 000 ключей — ошибка за 38–137 мс (отладочная сборка), процесс жив | ok |
| PL-3: зарегистрирован — ни строки кода; команда — след и команда | `lifecycle activation::pl3_a_registered_plugin_runs_no_line_until_its_command` (команда, окно, настройка, `initial` элемента; первый кадр, изменение настройки, событие проекта — следа нет) | ok |
| PL-3: документы и файлы будят после первого кадра | `activation::pl3_documents_and_files_wake_plugins_after_the_first_frame` (открытый до кадра документ языка слушателя — после кадра; `activation.language` без слушателя — при открытии, без события документа; `project-file` — при появлении файла) | ok |
| PL-3, AG-6: недостающий обработчик | `activation::pl3_ag6_a_missing_handler_is_told_at_the_line_of_its_contribution` (`plugin.toml:10:1`) | ok |
| PL-3, PL-20 в приложении | `application third_party::pl3_pl20_a_global_plugin_is_in_the_window_before_its_code_runs` (команда в Find Action с текстом ресурса, `initial` в строке состояния, до команды — ни одного уведомления плагина, после — верхний уровень и команда) | ok |
| PL-15, шаг 5: ждёт разрешений | `lifecycle pl15_the_product_loads_only_a_plugin_that_asks_for_nothing`; `decision::tests::pl15_a_plugin_that_asks_for_permissions_waits_for_a_person` | ok |
| PL-20, SEC-2: недоверенный проект | `folders::pl20_sec2_a_plugin_of_an_untrusted_project_runs_no_line_until_it_is_trusted` (доверие дано позже — зарегистрирован, снято — снят); в приложении `third_party::pl20_sec2_…` | ok |
| PL-20: дубликат | `folders::pl20_the_global_plugin_is_taken_over_the_one_of_the_project_with_its_id` | ok |
| PL-19: `--safe-mode` | `folders::pl19_safe_mode_reads_and_runs_no_plugin_and_says_so`; `third_party::pl19_safe_mode_runs_no_plugin_and_the_window_says_so` (сообщение в окне); `cli::tests::pl19_cli_starts_in_safe_mode_when_it_is_asked_to` (флаг и справка) | ok |
| PL-2: занятый идентификатор, сломанный `plugin.toml`, папка не по идентификатору | `folders::pl2_ag6_what_cannot_be_registered_is_told_with_its_place` | ok |
| AG-6: сломанный исходник | `limits::ag6_a_broken_source_is_told_with_its_place` (`plugin.unsupported-syntax` у `src/main.ts:2:1`, уведомление) | ok |
| PL-16, REL-1, AR-4: бесконечный цикл на верхнем уровне | `limits::pl16_rel1_an_endless_loop_at_the_top_level_ends_with_the_limit_of_loading` (сосед отвечает во время цикла, повторный вызов — та же ошибка без новой загрузки); `third_party::pl16_ar4_an_endless_loop_at_the_top_level_does_not_keep_the_input` (во время цикла редактор принял набранное, окно показало ошибку с именем плагина) | ok |
| REL-1: падает при каждой загрузке | `limits::rel1_a_plugin_that_fails_at_every_load_does_not_reload_in_a_loop` (исключение с местом, рассказано один раз; исправление файла — новая версия) | ok |
| PL-21: правка исходника | `reload::pl21_an_edit_of_the_source_is_the_new_behaviour_without_a_restart` (новая версия; ошибка — прежняя отвечает, `typescript.syntax` у `src/main.ts:2:25`; исправление) | ok |
| PL-21: правка во время вызова | `reload::pl21_an_edit_during_a_call_leaves_the_call_with_its_version` | ok |
| PL-2, PL-20: правка `plugin.toml`, новая и удалённая папка | `reload::pl2_pl20_the_folders_and_the_manifests_are_followed_without_a_restart` (проектная папка, наблюдатель проекта) | ok |
| PL-1: связи модулей и методы обработчиков | `host sources::pl1_the_links_of_the_converter_lead_the_imports_and_the_methods_are_read` | ok |
| PL-3: `status-item.initial` | `core status_items::tests::pl3_an_item_shows_its_initial_status_until_the_plugin_speaks` | ok |
| PL-18: журнал с пределом размера | `log::tests::pl18_the_log_of_a_plugin_has_a_limit_of_size` | ok |
| PL-20: пути | `core paths::tests::pl20_the_folders_of_the_plugins_and_their_cache` | ok |
| UI-8, REL-1: сто циклов открыть—закрыть | `projects ui8_rel1_a_hundred_projects_opened_and_closed_leave_no_memory_and_no_threads` — теперь в каждом проекте будится глобальный плагин TypeScript: память 105 104 → 105 568 КиБ за 90 циклов, потоки 15 → 15 | ok |
| PL-13, `0073`: свои службы стороннего плагина | `third_party::pl13_a_third_party_plugin_keeps_its_own_data` | ok |
| AR-4: выход не ждёт | `third_party::ar4_quitting_does_not_wait_for_the_code_of_a_plugin` (выход во время бесконечного цикла команды, вызов ещё идёт) | ok |
| AR-1: ядро не видит хост; `plugin_host` → `plugin_typescript` | `cargo test -p webcyclone-app --test policy architecture` | ok |
| PL-21: перезагрузка за 1 с | `cargo run --release -p webcyclone-app --example plugin_reload -- <scratchpad> 20 -NSAppSleepDisabled YES`, раздел 5 | медиана 62 и 68 мс, худшая 75 мс в двух прогонах |

## 4. Новые тесты: что они говорят без правки

Проверено возвратом ошибки в код скриптом в scratchpad: правка, прогон названного теста, возврат файла из копии с новым временем изменения (чтобы `cargo` пересобрал); после прогона `git diff` продукта — только работа ветки.

| Правка | Что упало |
| --- | --- |
| `StatusItems` не показывает `initial` | `pl3_an_item_shows_its_initial_status_until_the_plugin_speaks`: «left: [], right: [("b.idle", "Title")]» |
| неизвестный ключ принимается | `ag6_an_error_of_plugin_toml_has_a_code_and_a_place_in_the_file` |
| ошибка реестра без строки вклада | `ag6_an_error_of_the_registry_points_at_the_line_of_its_contribution`: «the second [[command]]: plugin.toml:1:1» |
| вклады не по порядку файла (в сгенерированном читателе) | `pl2_the_three_examples_…`: «acme.todo: ["command", "command", "setting", "tool window", …]» |
| нет `main` по умолчанию | `pl2_what_is_absent_follows_the_rule_of_the_guide` |
| продуктовое решение грузит всё | `pl15_a_plugin_that_asks_for_permissions_waits_for_a_person` |
| журнал без предела байтов | `pl18_the_log_of_a_plugin_has_a_limit_of_size` |
| ворота открыты с начала | `pl3_documents_and_files_wake_plugins_after_the_first_frame`: «before the first frame: ["refresh top acme.listener", "refresh event opened"]» |
| изменение настройки будит | `pl3_a_registered_plugin_runs_no_line_until_its_command`: «no line of the plugin ran: ["refresh top acme.lazy"]» |
| недостающие обработчики не ищутся | `pl3_ag6_a_missing_handler_…` |
| доверие не спрашивается | `pl20_sec2_a_plugin_of_an_untrusted_project_…` |
| нет проверки дубликата | сначала тест прошёл: реестр сам отказывает вторым `plugin.duplicate`; тест дополнен проверкой текста («a global plugin has the same id») — теперь падает |
| безопасный режим молчит | `pl19_safe_mode_reads_and_runs_no_plugin_and_says_so` |
| папка не сверяется с идентификатором | `pl2_ag6_what_cannot_be_registered_is_told_with_its_place` |
| неудачная загрузка повторяется на каждом вызове | `rel1_…`: «told once, not loaded again: ["plugin.exception" ×4]» |
| те же файлы неудачной версии пробуются снова | `rel1_…`: «the same files fail the same way: ["plugin.exception"]» |
| правка не перезагружает | `pl21_an_edit_of_the_source_is_the_new_behaviour_…` |
| правка `plugin.toml` не перерегистрирует | `pl2_pl20_the_folders_and_the_manifests_are_followed_…` |
| нет первого кадра в приложении (`on_next_frame` убран) | `third_party::pl3_pl20_…`: «not done in time … state: Registered» |
| `--safe-mode` не разбирается | `cli::tests::pl19_cli_starts_in_safe_mode_when_it_is_asked_to` |

Не проверены возвратом ошибки: `pl21_an_edit_during_a_call_leaves_the_call_with_its_version` (правка «старая версия забывается сразу» не ломает поведение: начатый вызов держит свою версию сам, а способа остановить экземпляр при замене у хоста нет), `pl16_a_hostile_plugin_toml_is_an_error_not_a_crash` (разборщик — чужой), `pl2_every_contribution_…`, `pl16_rel1_an_endless_loop_…` (держится на пределе загрузки хоста, проверенном шагом 2), `ar4_quitting_does_not_wait_…`, `pl16_ar4_…_does_not_keep_the_input`, `pl20_the_folders_of_the_plugins_and_their_cache`, `pl1_the_links_of_the_converter_…` (без связи — `plugin.missing-file`, это и есть вторая половина теста), тест ста циклов (дополнен плагином; без `close` в `teardown` экземпляры уходят и так — вместе с проектом).

## 5. Числа

Перезагрузка — пример `plugin_reload` (`--release`, настоящее окно без фокуса, `-NSAppSleepDisabled YES`, свой `WEBCYCLONE_CONFIG_DIR` во временном каталоге scratchpad, процесс завершён сам, `DONE`). Время — от записи `src/main.ts` до первого запуска команды, который показал уведомление новой версии (команда запускается каждую миллисекунду): наблюдатель папки, пауза 50 мс, чтение, преобразователь, загрузка, команда.

| Прогон | Загрузка машины | Первая команда (движок, преобразователь, активация) | Перезагрузка: медиана / p95 / худшая, 20 правок | Перезагрузок по счёту хоста |
| --- | --- | --- | --- | --- |
| 1 (кэш wasmtime пуст), до слияния | 72 | 213,0 мс | 62,1 / 70,5 / 70,5 мс | 20 |
| 2 после слияния `main` (кэш преобразователя есть, модуль-движок новый) | 51 | 166,4 мс | 67,6 / 75,1 / 75,1 мс | 20 |

Порог приёмки — 1 с. Тесты CI проверяют порядок событий, не время.

Прочее (отладочная сборка, не замер): враждебный `plugin.toml` до 1 МиБ — ошибка за 38–137 мс; сто циклов открыть—закрыть проекта с разбуженным плагином — +464 КиБ памяти процесса, потоков столько же.

## 6. Что нужно следующим шагам

- **Шаг 5 (разрешения)**: своя реализация `lifecycle::LoadDecision` (хранение выданного, диалог, отказ, расширение запроса) в `Startup.plugins.decision`; после ответа человека — перепроверка ждущих плагинов (сейчас решение спрашивается при поиске и при каждом изменении папки плагина: нужен вызов `ProjectPlugins`, который проходит ждущих снова); выданное — `PluginStatus::granted`, проверка вызовов — в пересылке служб хоста (`generated.rs`, `0071`).
- **Шаг 9 (языки)**: язык плагина в редакторе; `activation.language` и слушатели документов будятся по языку из события ядра — для языков плагинов это начнёт работать само.
- **Шаг 10 (заморозка)**: признак `frozen/frozen.toml` уже есть в состоянии и не даёт перезагружать; загрузка из байткода (`PluginHost::compile`, `Code::Bytecode`) и связи модулей для `load-bytecode` (`engine.links` сейчас применяются к `load-source` и `compile`).
- **Шаг 11 (окно Plugins)**: `ProjectPlugins::statuses()`/`subscribe()` (состояние, место, версия, проблемы, учёт, журнал); команды Reload/Disable лягут на `Lazy` (`reload`, `close`).
- **Шаг 13 (замеры)**: сценарий перезагрузки — `crates/app/examples/plugin_reload`.

## 7. Новые зависимости и `cargo deny`

Новых пакетов нет. `plugin_host` стал зависеть от `webcyclone-core` (было только в тестах), `webcyclone-plugin-typescript`, `toml` 1 и `notify` 8.2 — все уже в графе рабочего пространства. `cargo deny --locked check` — раздел 9.

## 8. Что не сделано и не проверено

- Окно, которое не нарисовало ни одного кадра (свёрнутое, за другим окном, процесс в App Nap), не открывает ворота: код плагинов не исполняется, пока окно не покажут (backlog). В тестах GPUI кадр даёт `simulate_next_frame`; в примере `plugin_reload` ворота открыты вызовом `first_frame()` — в неактивном процессе окно может не рисовать.
- Глобальный плагин читается и преобразуется в каждом проекте отдельно (backlog).
- Событие документа, которое разбудило плагин и не дождалось загрузки, плагину не доставляется (backlog; плагин читает открытые документы сам).
- Загрузка замороженного плагина — шаг 10; признак есть, загрузка — из исходников.
- Предупреждение компоновщика в отладочной сборке приложения: «`__eh_frame` section too large (max 16MB)» (`linker_messages`) — wasmtime теперь связывается в приложение по-настоящему; в `--release` его нет; сборку и тесты не роняет (backlog).
- Не проверено: Windows и Linux (наблюдатель глобальной папки — `notify`, как у наблюдателя проекта); память на экземпляр движка в продукте (в тесте — 1,4 МиБ у `memory_bytes` малого плагина); перезагрузка в окне, которое рисует кадры само (в примере ворота открыты вызовом).

## 9. CI и слияние

- До слияния: `sh scripts/ci.sh` из корня — `ci.sh: all steps passed`, шаг тестов 328 с, `2209 tests run: 2209 passed, 10 skipped`; шаг модуля-движка пересобрал его и сравнил (`plugin-engine.wasm is built from its sources: 4f95f18f…`); `cargo deny --locked check` — `advisories ok, bans ok, licenses ok, sources ok`; сборка и Clippy приложения без каждого встроенного плагина и без всех — прошли. Нагрузка машины 57–72, повторов нестабильных тестов не понадобилось. Коммит `9cb4c1b`.
- `git merge main` (влиты «Таблица и форма» `0074` и «Плагины в редакторе» `0075`): конфликт только в модуле-движке (`plugin-engine.wasm`, `plugin-engine.inputs`) — решён перегенерацией `sh scripts/update-plugin-api.sh` и пересборкой `sh scripts/build-plugin-engine.sh`. При слиянии нашлась ошибка ветки: тест читателя назывался `…matches_the_wit_files`, а скрипт обновления запускает тесты по `match_the_wit_files` — читатель не перегенерировался. Тест переименован в `ar2_pl2_plugin_toml_and_its_reader_match_the_wit_files`; перегенерированный читатель получил новый вид ячейки таблицы `icon` из контракта ветки «Таблица и форма» — ровно то, для чего читатель генерируется.
- После слияния: `sh scripts/ci.sh` — `ci.sh: all steps passed`, шаг тестов 361 с, `2268 tests run: 2268 passed, 10 skipped`; модуль-движок собран из своих исходников (`7b5c8b76…`), модуль преобразователя — тоже (`49543afd…`); `cargo deny` — ok; шаги AR-1 прошли. Нагрузка 37–55. Пример `plugin_reload` пересобран и прогнан снова (раздел 5).
- Мутации раздела 4 прогнаны до слияния; две правки после них (дубликат, те же файлы неудачной версии) проверены отдельно.
- **Второе слияние `main`** (влиты «Службы плагинов», `0073`), по просьбе оркестратора. Конфликты:
  - `crates/core/src/paths.rs` — сохранены и `Paths::plugins`/`project_plugins`/`plugin_cache`, и каталог данных `0073` (`with_data`, `plugin_data`, перенос старых данных). Кэш компиляции движка и преобразователя — `Paths::plugin_cache()` = `<каталог данных>/plugin-cache`, то есть на macOS теперь в `~/Library/Application Support/webcyclone-data`, не в каталоге настроек; каталог плагинов — `<каталог настроек>/plugins`. Тест `pl20_the_folders_of_the_plugins_and_their_cache` переписан на `Paths::with_data("/config", "/data", …)`: плагины — в `/config/plugins`, кэш — в `/data/plugin-cache`.
  - `crates/core/src/lib.rs` — `pub use seen::Seen` рядом с `pub use secrets::…`.
  - `crates/app/src/application.rs` — `Startup` получил оба поля (`secrets`, `plugins`), `Application` — оба (`own`, `plugins`); `run` взят из `main` (перенос старых данных до первого окна), `--safe-mode` вставлен в его `opening`.
  - `crates/app/src/projects.rs` — `Process` получил оба поля (`data`, `plugins`), импорты объединены.
- Сверх конфликтов: службы, которые действуют за один плагин (`0073`: хранилище, секреты, отметки, терминал), сторонний плагин теперь получает через `Registry::host_of` — как встроенный (`lifecycle::lazy`, `Context::registry`). Без этого его `storage` отвечал бы `host.not-connected` (`NoCaller`). Новый тест `application third_party::pl13_a_third_party_plugin_keeps_its_own_data` (команда пишет и читает своё хранилище) — без правки падает: «not done in time … state: Running».
- **`application npm::run2_two_enters_on_a_script_run_it_once`** после второго слияния падал всегда (`left: ["dev", "dev*"]`). Разобрано: на чистом `main` (`64b027f`, временная рабочая копия в scratchpad) тест проходит с порядком задач по умолчанию, но падает с `SEED` 1, 3 и 8 из восьми; на ветке — с порядком по умолчанию. Отладочный вывод в плагине npm (временный, снят) показал: служба `terminals` даёт номер запуска раньше, чем программа стартует, и когда исполнитель заканчивает запуск первого Enter до второго, второй Enter законно запускает скрипт заново (первая вкладка кончилась). Задержка старта оболочки в тесте не помогает — ждёт не она. Суть теста (находка 6 ревью B: никогда не две программы на скрипт, Stop кончает запуск) сохранена; проверка вкладок сделана независимой от порядка: одна вкладка идёт (`dev*`), она последняя. 12 значений `SEED` — 12 прошли. Строка в backlog: тест ловит возврат находки 6 только при некоторых порядках задач.
- После второго слияния: `sh scripts/ci.sh` — `ci.sh: all steps passed`, шаг тестов 252 с, `2309 tests run: 2309 passed, 10 skipped`; модуль-движок — те же байты (`7b5c8b76…`: WIT не менялся слиянием), `cargo deny` — ok, шаги AR-1 прошли; нагрузка 6–22. Первый прогон после слияния упал только на тесте npm выше.

## 10. Вопросы владельцу

1. **Правка мира движка** (`engine.links`, `engine.handlers`): без связей модулей движок не загружал `import "./scan"` из TypeScript, без списка методов хост не мог сверить их с вкладами. Контракт не тронут, модуль пересобран. Рекомендую принять; двоичный модуль при слиянии с другой ветвью, менявшей движок или контракт, пересобирается скриптом.
2. **Встроенный плагин хоста `plugin-activation`** в реестре проекта — слушатель документов для языков `activation.language`, регистрируется, только когда такой плагин есть. Так хост узнаёт об открытии документа без новой службы ядра. Рекомендую принять; окно Plugins (шаг 11) может его не показывать.
3. **Плагин, который просит разрешений, до ответа не регистрируется** (его команды не видны в Find Action), а не регистрируется без кода. Рекомендую так: иначе его команда кончалась бы ошибкой «ждёт разрешений».
4. **Окно без кадра** не будит плагины (раздел 8). Рекомендую оставить до жалобы: код плагинов не нужен, пока окно не видно; запасной срок — строка backlog.
5. **Правило TOML расширено**: запись, все поля которой могут отсутствовать, может отсутствовать сама. Рекомендую принять: иначе `[permissions] secrets = true` требовал бы `files = {}`.
