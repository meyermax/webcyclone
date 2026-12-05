# Отчёт шага 5 этапа 4: разрешения плагинов

Дата: 2026-12-05. Станция «Разрешения плагинов», ветка `s4-permissions`, начата на `16c3d6a`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0. Запись решения — `docs/decisions/0078-plugin-permissions.md`. Требования: PL-14, PL-15, PL-12, AG-5, AG-6, AR-4, SEC-1, SEC-2, REL-1, QA-4.

## 1. Правки контракта, ядра и общих файлов

**Контракт (WIT `crates/plugin_api/wit`) не менялся.** Модуль-движок не пересобирался (его входы — WIT и исходники движка — те же). Генератор пересылки хоста (`crates/plugin_api/bindgen/tests/bindings/bridge.rs`) пишет перед каждой службой вызов её проверки: сгенерированный трейт `Checks` (метод на функцию мира) и список `SERVICES`; `crates/plugin_host/src/generated.rs` перегенерирован `sh scripts/update-plugin-api.sh`.

**Ядро (`crates/core`):**
- новые модули: `callers.rs` — «кто вызвал»: обёртки служб, которые называют вклады и номера, в хосте плагина; `permissions/model.rs` — `Permission`, `Scope`, строки, отпечаток запроса, `allows_program`, `allows_host`, `host_of`, `allows_command`, `not_granted`, `INTERPRETERS`; `permissions/grants.rs` — `GrantsFile`, `Grant`, `GrantPlace`, `decide`, `Answer`;
- `permissions.rs` — `PERSON_ONLY_COMMANDS` (AG-5), экспорт модели; правила `PERMISSION_RULES` не менялись;
- `registry`: выданное у записи плагина (`Registry::set_granted`, `Registry::allowed`, `Allowed`), точка языковых серверов `Registry::may_run`, `Registry::may_reach`; `Registry::host_of` всегда ставит проверку «кто вызвал»;
- `own.rs`: поле `OwnServices.search` (номер поиска — источнику этого плагина); `search.rs`: `SearchResults::of`, `PluginSearch`;
- `paths.rs`: `Paths::plugin_permissions`; `error.rs`: код `permissions.unreadable`; `testing/host.rs`: `TestHost::at(корень)` — проект на диске для проверок по настоящему пути.

**Общие файлы:** `crates/app/src/application.rs` — `PluginStartup.decision: Option<…>` (`None` — ответы человека, `#[derive(Default)]` вместо ручного `impl`), `OwnServices.search`, уведомление и команды разрешений в окне проекта; `docs/backlog.md` — 4 строки в конце. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `scripts/ci.sh`, `deny.toml`, `architecture.rs` не менялись.

**Хост (`crates/plugin_host`):** `permissions/` (`Caller`, `ProjectFiles`, фильтр обработчиков, замер); `PluginHost::plugin(id, code, services, caller)` — новый параметр; `instance.rs` — `State.checks`, настоящие пути открытых документов перед каждым вызовом (`Bridge::call`); `lifecycle::decision` — `LoadDecision::decide(manifest, place)`, `Decision::Ask(Asking)`, `Answers` (продукт), `GrantAsked` (тесты), `AskedForNothing` снят; `ProcessSettings.data`, `ProcessPlugins::answers`; `PluginStatus.name`, `.requested`, `.place`, `.asking`; `Lazy` держит один хост на все версии.

**Приложение:** `app::permissions` (уведомление `app.plugins-ask`, диалог, команды `app.plugin-permissions`, `app.revoke-plugin-permissions`), вклады плагина `app`, строки `locales/en.toml` (`[permissions]`, `[notifications]`, две команды), пример снимков `crates/app/examples/plugin_permissions`. Новое действие Find Action «Review Plugin Permissions…» (кнопка уведомления) попало в приёмочные тесты этапа 1: в `keymap.rs` оно в списке «без сочетания» (как `app.trust-project`: кнопка уведомления), в `scenario.rs` — в списке «может ничего не менять» (в местах теста ни один плагин не спрашивает) и в `ways!` добавлена 59-я группа (412 пар места и действия при 7 на группу).

**Тесты прежних шагов, которые изменились по существу:** плагин `tests/plugins/hello` читает свою настройку `acme.hello.name` (чужая теперь `permissions.foreign-setting`), его чтение файла без разрешения отвечает `permissions.not-granted` вместо `documents.not-found`; тестовые плагины хоста получают службы от `Registry::host_of` и свой `Caller`; тест жизненного цикла `reload::pl21_an_edit_during_a_call_…` просит `files.write` и пишет файл на диск; тесты жизненного цикла работают на проекте во временном каталоге (`TestHost::at`); `pl15_the_product_loads_only_a_plugin_that_asks_for_nothing` — на продуктовом решении `Answers`.

**Слияние `main`** (`git merge main` → `bdc95b8`, влита ветка «Языки плагинов», `0077`): конфликтов нет. После слияния точка языковых серверов `app::language_servers::clients::permitted` зовёт `Registry::may_run`/`may_reach` (была «разрешить всё»); тесты ветки, которые регистрировали сторонний плагин сервера прямо в реестр, теперь дают ему то, что просит его манифест (`described.rs` — `Plugged::register`, разрешения манифеста выводятся из программы сервера; `plugin_language.rs` — `with_toml`), и добавлен тест отказа через настоящую точку. Модуль-движок не менялся ни веткой, ни слиянием (`7b5c8b76…`).

**Второе слияние `main`** (по сообщению оркестратора: в `main` влиты заморозка, `0079`, и `wasmtime` 51.0.1 вместо 51.0.0). Конфликты: `core/src/error.rs` (число кодов: 151 и 156 → 157), `plugin_host/src/instance.rs` (поля `links` заморозки и `caller` разрешений), `lib.rs` (`Plugin::new(id, code, links, services, caller, runtime)`; `compile` — со связями и `Caller::nobody`), `lifecycle/mod.rs` (экспорт команд заморозки и `Answers`; поля `bytecode`, `freeze_seam` и `answers` процесса), `lifecycle/status.rs` (`draft_differs` рядом с полями разрешений), `lifecycle/lazy.rs` (замороженный плагин из байткода берёт тот же хост и `Caller`, что черновик: `Lazy::services()`, `Lazy::caller()`), `lifecycle/project.rs` (решение по ответам человека и `draft_differs` в состоянии ожидания), тесты приложения `keymap.rs` (48 действий без сочетания), `startup.rs` (действия ядра: и разрешения, и заморозка), `scenario.rs` (424 пары — 61 группа). Тесты заморозки: своё решение `Asked` — по новой подписи `decide(manifest, place)`, пример `freeze` — с `ProcessSettings.data`. После слияния `sh scripts/update-plugin-api.sh` и `sh scripts/build-plugin-engine.sh`: модуль-движок совпал с `main` байт в байт (`f1bdb076…`), `generated.rs` отличается от `main` только проверками этого шага.

## 2. Что сделано и чем проверено

Тесты запускались `cargo nextest run` и `cargo test` из корня; «ok» — прошёл. Плагины-пробы — настоящий JavaScript (`crates/plugin_host/tests/plugins/probe/main.js`) и настоящий TypeScript в папках на диске (`crates/plugin_host/tests/lifecycle/permissions.rs`, `crates/app/tests/application/permissions.rs`) через движок, преобразователь и жизненный цикл шага 4.

| Требование или пункт задания | Что сделано | Чем проверено | Результат |
| --- | --- | --- | --- |
| 1. Проверка каждого вызова в сгенерированном коде (PL-14, SEC-1) | Трейт `Checks` и `SERVICES` генерирует генератор пересылки; `Caller` решает по `PERMISSION_RULES` | `host permissions::pl14_every_rule_has_its_pair_of_tests` (счётчик: у каждого из 58 правил — пара или вызов «ничего»); `plugin_host --lib permissions::tests::pl14_every_function_of_the_bridge_is_checked_by_a_rule`; `bindings ar2_pl1_the_conversions_of_the_host_match_the_wit_files` | ok |
| 1. Без разрешения — ошибка, с ним — работает, на каждое правило, которому нужно разрешение (17 правил с разрешением и 10 «только встроенным») | — | `host permissions::pl14_sec1_a_call_without_its_permission_ends_with_an_error_and_with_it_works` | ok |
| 1. Файлы по настоящему пути: 12 случаев пробы шага 1 с настоящими ссылками, ссылка в никуда, каталог данных | `ProjectFiles`, своя нить диска | `host permissions::pl14_a_file_is_checked_by_its_real_path` | ok |
| 1. «Из памяти» — по пути, найденному при открытии; события документов, выделения, файлов проекта и вопросы поставщику — только о читаемых; правки быстрого исправления — только записываемых файлов | `Caller::prepare` в `Bridge::call`, `permissions::filtered` | `host permissions::pl14_events_and_questions_are_only_about_what_the_plugin_may_read` | ok |
| 1. Сеть: узел, `*.домен`; ссылка без узла | `allows_host`, `host_of` | `core permissions::tests::pl14_a_host_is_allowed_as_written_or_by_its_domain` (13 ссылок, в том числе `example.com.evil.org`, `evil.org/?registry.npmjs.org`) | ok |
| 1. Процессы: точное совпадение программы; SEC-2 — служба | `allows_program` | пара `processes.start`, `terminals.run` в таблице | ok |
| 1. Настройки: свои и ядра; чужая — `permissions.foreign-setting` | `Caller::settings_get` | пара `settings.get` | ok |
| 1. Встроенные не проверяются | `Allowed::Everything`; проверка только у кода в WASM | `core permissions::tests::pl11_pl14_a_language_server_runs_what_a_person_allowed` (встроенному можно всё); все тесты встроенных плагинов (раздел 10) | ok |
| 2. Кто вызвал: вклад свой, номер выдан ему; и у встроенных | `core::callers`, `SearchResults::of` | `core callers::tests::pl14_a_plugin_names_its_own_contributions_and_numbers_built_in_ones_too`; `host permissions::pl14_a_call_names_only_what_is_the_plugins_own` (22 пары: окна, диагностика, поиск, строка состояния, уведомления, 7 функций процессов, список, вопрос, подтверждение, ожидание и остановка запуска, декорации; хранилище и отметка — «свои по тому, кто зовёт») | ok |
| 3. Выданное: каталог данных, запись целиком под замком, ключ — идентификатор и место, выданное и отпечаток отказа; правка `plugin.toml` ничего не выдаёт; испорченный или чужой файл — сообщение | `core::GrantsFile`, `Answers` | `plugin_host --lib lifecycle::decision::tests::pl15_rel1_a_broken_or_foreign_file_grants_nothing_and_is_kept` (не TOML, без `format`, чужая строка, символическая ссылка); `…::pl15_writers_of_the_answers_lose_none` (6 потоков × 5 ответов — 30 из 30, временных файлов нет); `lifecycle permissions::pl14_pl15_a_plugin_reads_a_file_once_a_person_allows_it` (правка `plugin.toml` — отказ, файл ответов в каталоге данных, не в папке плагина) | ok |
| 4. Первая установка — не загружается до ответа; уведомление с кнопкой; диалог; «Don't Allow» по умолчанию и под Return; «Allow» — только явно | `Decision::Ask`, `app::permissions` | `application permissions::pl15_a_person_answers_in_the_window_and_only_on_purpose` (уведомление «Plugins ask for permissions: Asker», вопрос сам не всплывает; строки и пометки; `space`, `a b c`, `escape` — без ответа; `enter` — отказ записан; `enter`, `space`, `tab space`, `tab enter`, `shift-tab enter`, `cmd-enter`, `tab tab enter` — не разрешают; `tab tab space` — разрешает); `…::pl15_a_click_on_allow_is_remembered` (щелчок; следующий запуск помнит) | ok |
| 4. Расширение, отказ по отпечатку, вопрос снова командой, сужение, отзыв | `core::decide`, `Grant::{allow, refuse, revoke, ask_again}`, команды `app.plugin-permissions`, `app.revoke-plugin-permissions` | `plugin_host --lib …::pl15_a_person_answers_once_and_for_each_extension`, `…::pl15_writing_a_place_gives_reading_it`; `lifecycle permissions::pl15_a_refusal_is_not_asked_again`, `…::pl15_a_permission_taken_back_ends_with_the_next_call` (тот же экземпляр, без перезагрузки) | ok |
| 5. AG-5: ничто, доступное плагину, не выдаёт разрешений | `PERSON_ONLY_COMMANDS`; каталог данных недоступен | `host permissions::ag5_no_call_of_a_plugin_gives_permissions` (плагин с разрешением на обе команды и на запись каталога данных — отказ; файл ответов не изменился) | ok |
| 6. Языковой сервер по вкладу | `Registry::may_run`, `Registry::may_reach`; ветка `s4-languages` влита в `main` во время шага — точка `app::language_servers::clients::permitted` теперь зовёт их | `core permissions::tests::pl11_pl14_a_language_server_runs_what_a_person_allowed`; `lsp described::pl14_a_server_of_a_plugin_runs_only_what_a_person_allowed` (программа без разрешения не запускается, уведомление `…refused` «may not run the program taplo»; загрузка с `registry.npmjs.org` при разрешённом `npmjs.org` не идёт); прежние тесты `described::*` и `plugin_language::*` — плагин получает то, что просит его манифест (как от человека) | ok |
| 7. Сквозные случаи на TypeScript; SEC-2 | — | `lifecycle permissions::*` (4 теста: без разрешения — `caught permissions.not-granted`; после «Allow» — читает; расширение; отказ; отзыв во время работы); `lifecycle permissions::sec2_a_plugin_of_an_untrusted_project_runs_nothing_and_asks_nothing` | ok |
| 7. Снимки диалога и уведомления в обеих темах без фокуса | Пример `plugin_permissions` | раздел 4 | 6 файлов |
| 8. AR-4: медленный диск держит вызов, не нити | Шов `ProjectFiles::with_delay` | `host permissions::ar4_a_slow_disk_keeps_the_call_not_the_threads` (задержка 2 с, хост с одной нитью: сосед ответил раньше медленного чтения) | ok |
| 8. Цена проверки | — | раздел 5 | числа |
| 9. Запись решения | `docs/decisions/0078-plugin-permissions.md` | — | — |
| QA-4: строки диалога и уведомления — ресурсы | `crates/app/locales/en.toml` | `policy strings::qa4_*` | ok |

## 3. Новые тесты: что они говорят без правки

Скрипт в scratchpad (`mutate.py`, 30 правок в трёх партиях и одна после слияния): правка одного места кода, прогон названного теста (`cargo test --locked …`), возврат файла из копии в памяти с новым временем изменения; после прогона `git status` — только работа ветки. Первая партия — 21 правка, 19 пойманы сразу; две не пойманные (ниже) — тесты усилены и правки прогнаны снова во второй партии.

| Правка | Тест | Что сказал |
| --- | --- | --- |
| «кто вызвал»: любой вклад свой (`callers.rs`) | `core callers::tests::pl14_a_plugin_names_its_own_contributions_and_numbers_built_in_ones_too`; `host permissions::pl14_a_call_names_only_what_is_the_plugins_own` | паника у `unwrap_err`; «tool-windows.refresh foreign: … → ok:null, expected error:permissions.foreign-contribution» и ещё 8 строк |
| любой номер процесса и запуска выдан | `host …::pl14_a_call_names_only_what_is_the_plugins_own` | «processes.write foreign: processes.write\|1 → ok:null …», 9 строк |
| номер поиска не сверяется | то же | «search.add foreign: search.add\|1 → ok:true …» |
| файл всегда в разрешённом месте | `host …::pl14_a_file_is_checked_by_its_real_path` | «a link that leads out: … → ok…» и ещё 5 случаев |
| без `canonicalize` (путь как написан) | то же | «through a link to the root …», «a link that leads out …» |
| каталог данных не защищён | `host …::ag5_no_call_of_a_plugin_gives_permissions` | «documents.read\|…/data/plugin-permissions.toml: left: error:documents.not-found, right: error:permissions.not-granted» — проверка пропустила, ответила служба |
| команды выдачи не отказаны | то же | «app.plugin-permissions: left: error:commands.unknown, right: error:permissions.not-granted» — проверка пропустила |
| программа по окончанию строки (`ends_with`) | `host …::pl14_sec1_…` | **не поймано** первым тестом (отказ был только для `lint-other`); тест: `lint` не разрешает `/usr/local/bin/lint` — вторая партия |
| `*.домен` — любой суффикс | `core permissions::tests::pl14_a_host_is_allowed_as_written_or_by_its_domain` | «https://example.com/: left: true, right: false» |
| «из памяти» всегда читаемо | `host …::pl14_events_and_questions_are_only_about_what_the_plugin_may_read` | «nothing about files it may not read: left: ok:[\"opened a.ts\",\"opened …/outside.txt\",\"selection-changed …/outside.txt\", …]» |
| фильтр событий снят | то же | то же |
| «только встроенным» открыто | `host …::pl14_sec1_a_call_without_its_permission_ends_with_an_error_and_with_it_works` | 20 строк вида «background.start without: … → error:background.unknown, expected error:permissions.not-granted» — проверка пропустила |
| первая установка грузится | `plugin_host --lib …::pl15_a_person_answers_once_and_for_each_extension` | «asked first: Load(…)» |
| отказ не помнится | `lifecycle permissions::pl15_a_refusal_is_not_asked_again` | «not asked again: left: Some(Asking…)» |
| файл без `format` принимается | `plugin_host --lib …::pl15_rel1_a_broken_or_foreign_file_grants_nothing_and_is_kept` | «without the format: nothing granted: Load(…)» |
| выданное не обновляется в реестре | `lifecycle permissions::pl15_a_permission_taken_back_ends_with_the_next_call` | «the same instance, refused from its next call: left: [\"refresh file: read a note\", …]» |
| проверка диска в нити плагина | `host …::ar4_a_slow_disk_keeps_the_call_not_the_threads` | **не поймано** первым тестом: медленным было первое нахождение корня в нити вызывающего; тест сначала прогревает корень — вторая партия |
| `Registry::may_run` разрешает всё | `core permissions::tests::pl11_pl14_a_language_server_runs_what_a_person_allowed` | паника у `unwrap_err` |
| Return разрешает | `application permissions::pl15_a_person_answers_in_the_window_and_only_on_purpose` | «left: Some(Permissions { …, secrets: true }) right: Some(Permissions { … })» |
| уведомление не показывается | то же | «not done in time … notifications []» |

Вторая партия (после усиления тестов) — все пойманы:

| Правка | Тест | Что сказал |
| --- | --- | --- |
| программа по окончанию строки | `host …::pl14_sec1_…` | «processes.start without: …\|/usr/local/bin/lint → error:processes.cannot-start, expected error:permissions.not-granted» |
| проверка диска в нити плагина | `host …::ar4_a_slow_disk_keeps_the_call_not_the_threads` | «the neighbour answered before the slow disk did» |
| у правила `secrets.delete` нет пары в таблице | `host …::pl14_every_rule_has_its_pair_of_tests` | «rules without their pair of tests» (`secrets.delete` без пары, у `secrets.get` — две; строки по коду теста, прогон показал панику на этом `assert`) |
| правило `secrets.delete` удалено из `PERMISSION_RULES` | — | не собирается (`RULES: [_; 58]`), как и новая функция контракта без правила |
| правило `documents.read` стало `Nothing` | `host …::pl14_sec1_…` | «documents.read with: … → error:permissions.not-granted»: проверка, которой правило не подходит, отказывает |
| секреты не опасны | `core permissions::tests::pl14_a_permission_is_one_line_and_some_are_dangerous` | «secrets: left: false, right: true» |
| «Allow» записывает отказ | `application permissions::pl15_a_click_on_allow_is_remembered` | **не поймано** первым тестом (и отказ, и разрешение дают `Registered` без вопроса); тест проверяет выданное — третий прогон: «allowed: Permissions { … secrets: false … }» |
| запись файла ответов без замка | `plugin_host --lib …::pl15_writers_of_the_answers_lose_none` | «permissions.unreadable … No such file or directory» (писатели затёрли друг другу временный файл) |
| расширение работавшего плагина — как первая установка | `lifecycle permissions::pl14_pl15_a_plugin_reads_a_file_once_a_person_allows_it` | «it runs with what it had: left: None» |
| плагин недоверенного проекта читается и спрашивает | `lifecycle permissions::sec2_a_plugin_of_an_untrusted_project_runs_nothing_and_asks_nothing` | состояние `UntrustedProject` не наступает (`eventually`) |

Не проверены возвратом ошибки: `pl14_a_plugin_is_granted_nothing_until_it_is_said` (держится на том же месте, что `files-covered` и `rule`), `pl15_writing_a_place_gives_reading_it` (держится на `Permission::is_in`; без него падает и пара `documents.read` с записью — по коду, не прогонялось), `pl11_pl14_…` проверен только правкой `may_run`.

## 4. Снимки

`docs/plans/stage-4/evidence/step-5-permissions-{notification,first,more}-{light,dark}.png` — `cargo run -p webcyclone-app --example plugin_permissions -- <тема> <config> <project> <pictures>`: окно без фокуса (`webcyclone_app::start`, не `launch`), кадр рендера GPUI (`render_to_image`), процесс завершается сам (`DONE`). `notification` — уведомление «Plugins ask for permissions: Style Check, Notes Sync» с кнопкой «Review…»; `first` — первая установка: все строки «New», опасные цветом предупреждения и «Caution»; `more` — расширение: новыми помечены только `*.eslint.org` и запись в буфер.

## 5. Цена проверки

`cargo test --release -p webcyclone-plugin-host --lib measure -- --ignored --nocapture` (`crates/plugin_host/src/permissions/measure.rs`), три прогона подряд, загрузка машины 26–37 (рядом работали другие станции). «Без проверки» — служба, как её зовёт встроенный плагин; «с проверкой» — метод `Checks` и служба, как их зовёт сгенерированная пересылка стороннего плагина; «из JavaScript» — 1000 вызовов в цикле плагина в движке, проверка внутри (время — `Date.now()`, точность 1 мс на 1000 вызовов, то есть 1 мкс на вызов). Медиана / p95 из 2000 вызовов, мкс.

| Вызов | Без проверки | С проверкой | Из JavaScript, с проверкой |
| --- | --- | --- | --- |
| `documents.read`, файл проекта на глубине 4 по настоящему пути (`MemoryDocuments`: текст из памяти) | 0,25 / 0,25–0,29 | 18,1–24,3 / 20,2–63,8 | 24–70 |
| `commands.execute` своей команды (вызов запускается, не ждётся) | 9,3–10,5 / 14,3–16,6 | 11,3–12,3 / 16,6–16,8 | 10–16 |
| `settings.get` своей настройки | 0,04 / 0,08 | 0,08 / 0,08 | 1 |

Проверка файла — это переход на нить диска проекта и `canonicalize` (~18 мкс); у документа «из памяти» (`text`, `open-documents`) диск не читается: путь найден заранее. Проверка команды — поиск владельца в реестре, настройки — то же для настройки.

## 6. Что нужно следующим шагам

- **Шаг 10 (заморозка)**: `frozen/frozen.toml` закрепляет запрошенные разрешения; решение и отпечаток отказа — те же (`Answers`, `core::fingerprint`). Компиляция в байткод идёт с `Caller::nobody`: ни одна служба при ней недоступна.
- **Шаг 11 (окно Plugins)**: данные — `PluginStatus.name`, `.requested`, `.granted`, `.asking` (что нового спрашивается, `meanwhile`), `.place`; кнопки — команды `app.plugin-permissions` и `app.revoke-plugin-permissions` с аргументом `plugin` (идентификатор). Строки разрешений человеческим языком — `webcyclone_app::permission_lines` (тот же текст, что в диалоге).
- **Этап 5 (API управления, AG-5)**: ни одной функции, которая выдаёт разрешения; команды `core::PERSON_ONLY_COMMANDS` не должны быть доступны агенту. Подпись файла ответов — вместе с подписью приложения (`0069`, вопрос 6).
- **Шаг 14 (приёмка, независимая проверка разрешений)**: точки, которые стоит ломать, — раздел 3 (каждая правка там должна ронять названный тест).

## 7. Новые зависимости

Нет. `rustix` (уже зависимость ядра, признак `process` уже включён в пространстве) — `getuid` для «файл ответов другого пользователя».

## 8. Что не сделано и не проверено

- Ответ, данный в другом процессе WebCyclone, этот процесс видит при своей следующей записи ответа или после перезапуска (backlog).
- Между проверкой файла и службой путь может стать символической ссылкой (backlog; `0078`, раздел 7).
- Номер поиска встроенного плагина без `OwnServices` реестра (тесты ядра) не проверяется.
- Плагин, который работал, ничего не прося, и в этом запуске попросил, — расширение (работает дальше ни с чем, вопрос уведомлением); после перезапуска он «первая установка» и не загружается до ответа: ответа о нём ещё не было.
- Не проверено: Windows и Linux (`uid` файла ответов — только Unix; на Windows проверка владельца не делается); настоящий медленный или сетевой диск (изображён швом задержки `ProjectFiles::with_delay`); снимки — кадры рендера, не экран (окно без фокуса).
- Шаг «читатель `plugin.toml` проверяет форму разрешений» (`permissions.invalid-*`) — шага 2 и 4, здесь не трогался.

## 9. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 0 | ~~13 советов RustSec на `wasmtime` 51.0.0~~ — снято: `main` перешёл на 51.0.1 (станция заморозки), ветка влила его | — |
| 1 | «Don't Allow» на первой установке: плагин загружается и работает ни с чем (его вызовы с опасным — `permissions.not-granted`), а не остаётся незагруженным | Принять: так отказ — ответ, а не вечное ожидание; окно Plugins покажет, что выдано |
| 2 | Каталог данных приложения недоступен плагину, даже если человек разрешил его путь (там ответы, доверенные проекты, данные других плагинов) | Принять: иначе плагин с записью в `~/Library/Application Support` выдаёт разрешения себе (AG-5) и доверяет проектам (SEC-2) |
| 3 | «Кто вызвал» проверяется и у встроенных плагинов (`Registry::host_of`); полный прогон тестов нарушений не нашёл | Принять |
| 4 | Опасным помечается любая запись файлов (и проекта), чтение вне проекта, секреты, программа-интерпретатор (`sh`, `bash`, `zsh`, `node`, `python`, `osascript` и др.); команды других плагинов — нет | Принять; список интерпретаторов — `core::INTERPRETERS` |
| 5 | Return в вопросе — «Don't Allow» с записью отказа (а не просто закрыть, как у вопроса о доверии); Escape и щелчок мимо — без ответа | Принять: так «Don't Allow — под Return» из задания |

## 10. CI

- **Итог, после второго слияния `main` (с `wasmtime` 51.0.1 и заморозкой): `sh scripts/ci.sh` — `ci.sh: all steps passed`**; шаг тестов 342 с, `2376 tests run: 2376 passed, 11 skipped`; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`; модуль-движок собран из своих исходников (`f1bdb076…`), модуль преобразователя — тоже; сборки и Clippy приложения без каждого встроенного плагина и без всех — прошли. Загрузка машины 9–57, диск занят на 98 % (свободно 8–12 ГБ). Предыдущий запуск того же состояния упал на сборке тестов: «could not parse/generate dep info … commands-….d» (файл на месте после сбоя) — повтор прошёл.
- До этого шаг `cargo deny` падал на 13 советах RustSec для `wasmtime` 51.0.0 (опубликованы 2026-12-04, база обновилась во время шага). Станция версию не поднимала; оркестратор поднял её в `main` до 51.0.1 (станция заморозки), второе слияние её принесло. На первых двух коммитах ветки (`660bb98`, `f47e7cb`) красным был только этот шаг: тесты `2332/2332` и `2357/2357`, остальные шаги — копией `ci.sh` с `cargo deny check bans licenses sources` — прошли.
- Повторы: один прогон до этого (загрузка ~30) уронил пять тестов `builtin git::run::*` и `git::review_c::rel1_git2_a_commit_cut_…` по сроку «the condition did not become true» (20 с); одни — 8 из 8 прошли, следующие полные прогоны — все прошли. Их нет в списке нестабильных backlog; связи с веткой не нашёл (у `git` один хост от `host_of`, его процессы стартуют и читаются через одну обёртку) — нестабильность под нагрузкой, глубже не проверено.
- Ранние прогоны падали на моих правках, исправлено: Clippy (`type_complexity` в замере, `derivable_impls` у `PluginStartup`), `policy strings::qa4_the_errors_the_application_shows_are_texts_of_its_resources` (строки ошибки команды — в ресурсы, ключ на одной строке), `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform`, `scenario` (группы `ways!`), `startup::ar1_the_application_starts_without_built_in_plugins` (новое действие ядра в списке).
- Процессы: перед отчётом `ps` — своих процессов нет (пример снимков завершался сам, `DONE`).
