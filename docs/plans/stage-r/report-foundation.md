# Этап R, станция R0 «Фундамент»: ветка без GPUI, окно проекта на Rune, швы для станций (RU-1, RU-2, основа RU-3 и RU-9)

Дата: 2026-12-21. Ветка `rune`, worktree `webcyclone.worktrees/r0-rune`. Решение — `docs/decisions/0155-rune-foundation.md`; раздел «Швы» — `docs/plans/stage-r.md`.

## 1. Итог

- После изменения 1 (слово владельца: «от GPUI в этой ветке мы должны избавиться», «теперь можно делать headless тесты») R0 строила фундамент уже по новой архитектуре; до него успела только разведку (план, Rune, прототип, `app`) — выносить логику ради приложения GPUI не начинала.
- **RU-1 выполнено.** В ветке нет GPUI: удалены `crates/editor`, `crates/app/benchmark`, `crates/app/examples`, тесты `crates/app/tests` на GPUI (кроме `policy`), `third_party` с правками, прототипы на GPUI, виды `git` и `terminal` на gpui-kit; `Cargo.lock` — 569 пакетов, ни одного `gpui*`. Тест `ru1_the_branch_has_no_gpui`.
- **RU-2 выполнено.** `webcyclone /путь` открывает окно на Rune: ядро, реестр, плагин `ui`, все восемь встроенных плагинов, настройки и тема человека, доверенные проекты из его файла; без пути — окно без проекта с кнопкой «Open Project…» (диалог системы, проект открывается в этом окне). Тесты `crates/app/tests/startup`.
- **Основа RU-3:** окно из прототипа — прозрачное, подложка — материал `Sidebar` с оттенком темы отдельным слоем, `ColorScheme` следует теме, острова `0142` обрезкой Rune, полосы с кнопками окон реестра, места с окнами, открытыми при старте, строка состояния. Всё это — заглушки R1, R2, R3 с тестами-образцами.
- **Основа RU-9:** общий headless-каркас тестов (`webcyclone_ui::testing`), сквозные сценарии `--script` с эталонами дерева доступности (`WEBCYCLONE_BLESS=1`), headless-бенчмарк с порогами в `ci.sh`.
- Раздел «Швы» плана: пути, подписи, что брать у ядра, как поднять ядро в тесте, сцены, сценарии, эталоны, бенчмарк, тесты `main` по станциям, команды, общие файлы.
- `ci.sh` переделан: без шагов GPUI, с бенчмарком. Полный прогон — раздел 6.

## 2. Что сделано, по крейтам

| Где | Что |
| --- | --- |
| `Cargo.toml` | Rune и rune-kit на ревизии `3ed4d2b…` с `version = "0.0.1"`; без gpui-kit, без `[patch]` копий, без `opt-level = 3` крейтов GPUI; зависимости в debug — `opt-level = 1` |
| `crates/view_api` | На Rune: `NativeView`, `NativeViews`, `Factory`, `MainThreadCommands`, `Look` |
| `crates/ui` | Заново: `project` (сборка ядра без GPUI), `runtime` (пул потоков ядра и таймеры, `ProjectRuntime`), `bell` (ядро будит окно), `theme`, `look`, `fonts`, `plugin` (тот же плагин `ui`), `commands` (тот же раннер), `messages` (та же очередь), `key_contexts`, `tool_windows/service.rs` (та же служба), `window` (корень), модули станций `shell`, `tool_windows`, `editor`, `palettes`, `terminal` с заглушками и тестами-образцами, `testing` |
| `crates/app` | `main.rs`, `cli.rs` (флаги Rune после `--`), `builtin.rs` (виды — `NativeViews` на Rune), `lib.rs` (`startup`, `window_state`, `run`), `ctl.rs` без изменений; признак `tooling`; тесты `policy` (архитектура с RU-1, строки, лицензии, диск, коды ошибок, записи, скрипт выпуска), `startup` (RU-2), `scenarios` (RU-9), помощник `support`, проект-образец `fixtures/sample`, эталоны `golden` |
| `crates/builtin/git`, `terminal` | Без gpui-kit; `views` — заглушки без фабрик (R2, R5); `CHANGES_KEY`, `SHELF_KEY` git выставлены наружу для будущих видов |
| `crates/plugin_host` | Образец записи `every-handler.json` перенесён из удалённого `crates/app/tests/application/port_gate` в `tests/recording/` |
| Строки (QA-4) | Тексты, которых больше никто не использует, удалены из `crates/{app,ui}/locales/en.toml` и `crates/builtin/{git,terminal}/locales/en.toml` (599 ключей: окна, виды, вопросы `main`); станции копируют нужные из `main` |
| `scripts` | `ci.sh` переделан, `benchmark.sh` — headless, `benchmark/r0.txt`; удалены `update-third-party.sh`, `window-pictures.sh` |
| `deny.toml`, `about.toml`, `THIRD_PARTY_LICENSES.md`, `NOTICE` | `allow-git` Rune, исключение OFL-1.1 для `rune-text-fonts`; убраны исключения и уточнения GPUI; список лицензий пересобран; из `NOTICE` убраны разделы значков Lucide (gpui-kit-assets) и копий `gpui-base`, `gpui-component`, `gpui-pre-macos` |
| `.config/nextest.toml` | Убрано правило времени для сценария приложения на GPUI |

## 3. Числа

| Что | Число |
| --- | --- |
| Тесты workspace (`cargo nextest run --workspace` в `ci.sh`) | 1613 прошли, 8 пропущены (как в `main`: тесты, которым нужна сеть или настоящий сервер языка) |
| `Cargo.lock` | 569 пакетов (было больше: −9700 +3751 строк), `gpui*` — 0 |
| Сборка | `target/debug` около 4 ГБ (ветка целиком); release с `tooling` — 2,2 ГБ, 3 мин 42 с с нуля, 10 с повторно |
| Окно в покое (release, headless, 120 кадров) | Кадров в движении 0; CPU кадра p50 0,03 мс, p95 0,07–0,08 мс; первый кадр 2,5 мс (11 мс в самом первом запуске после сборки) |
| Тот же замер в debug | p95 36 мс — debug не для чисел |

## 4. Тесты и мутации

Тесты R0 (`ru1_…`, `ru2_…` и образцы станций). Мутации — скриптом: одна правка в одном месте, файл возвращён из копии с новым временем (`touch`), не `git checkout`.

| Тест | Мутация | Итог |
| --- | --- | --- |
| `ru1_the_branch_has_no_gpui` | строка `gpui-kit = "0.11"` в `crates/plugin_engine/Cargo.toml` (отдельный workspace) | упал |
| `ru1_gpui_in_a_manifest_a_lock_file_or_third_party_is_found` | `is_gpui` узнаёт только `gpui` | упал |
| `ru2_the_project_opens_with_the_built_in_plugins_and_the_theme_of_the_person` | `theme::current` не читает настройку (всегда `themes.light`) | упал |
| `ru2_the_window_follows_the_theme_of_the_settings` | `poll` не слушает изменений темы | упал |
| `ru2_the_program_opens_the_project_of_its_command_line` | программа не регистрирует встроенные плагины с видами (`startup` без `register_builtin_views`) | **выжила** в первом прогоне: тест программы не смотрел на эти плагины. Тест дополнен кнопками окон `git.log` и `terminal.window` в полосах — упал |
| то же | путь командной строки открывает окно без проекта | упал |
| `ru2_a_project_that_cannot_be_read_is_said_in_the_window` | проверка проекта не говорит о нечитаемом каталоге | упал |
| `ru2_ru9_cli_passes_what_follows_two_dashes_to_rune` | `--` пропускается, флаги Rune не собираются | упал |
| `ru3_the_window_asks_the_appearance_of_its_theme` | `poll` всегда считает оформление светлым | упал |
| `ru3_the_underlay_is_one_system_material_with_the_tint_above_it` | нет `system_material`; оттенок под другим ключом | упал оба раза |
| `ru3_the_islands_have_the_colors_of_the_roles_of_the_theme` (`view-api`) | `vcs-added` берёт `error`; подложка — `panel-background` | упал оба раза |
| `ru2_a_change_of_the_core_rings_the_window_and_waits_in_its_inbox` | `forward` не звонит | упал |
| `ru2_ui8_closing_the_runtime_of_a_project_ends_its_waiting_tasks` | закрытие не помечает проект закрытым | упал |
| `ru2_ar4_tasks_run_off_the_main_thread_and_timers_wait_their_time` | таймеры закрываются, не дожидаясь срока | упал |
| `ru2_a_window_without_a_project_offers_to_open_one` | кнопка под другим ключом | упал |
| `ru4_a_tool_window_of_a_plugin_is_in_its_place_with_its_title` | оболочка не показывает окна, открытые при старте | упал |
| то же | заголовок окна — ключ строки, а не текст плагина | до прогона тест смотрел на всё дерево, где название есть и у кнопки полосы, — мутация выжила бы; тест сужен до элемента заголовка (`testing::element_text`) — упал |
| `ru4_ru7_a_factory_makes_the_view_of_its_contribution` (`view-api`) | `NativeViews::factory` ничего не находит | упал |
| `ru7_the_views_of_a_plugin_reach_the_window` | виды плагинов не доходят до окон инструментов | упал |
| `ru5_the_layer_of_documents_has_the_side_of_the_editor` | сторона редактора сохраняет «не открытый» документ | упал |
| `ru6_a_command_of_the_window_reaches_it_on_the_main_thread` | окно делает команду, но не отвечает (ответ брошен) | **выжила**: у брошенного ответа тот же код и место `ui.no-window`, что у отказа окна. Тест сравнивает ошибку целиком с `window::not_yet` — упал |
| `ru9_every_scenario_ends_as_its_golden_text` | кнопка проекта без подписи | упал (эталон разошёлся) |
| `scripts/benchmark.sh` | предел `cpu-p95` сцены `default` 0,001 мс | шаг упал: `BEYOND default cpu-p95 0.105 limit 0.001` |

Перенесённые без изменений тесты (раннер, служба `tool-windows`, `MainThreadCommands`, командная строка, `ctl`, встроенные плагины, ядро, хост плагинов) мутациями заново не проверялись: их код и утверждения те же, что в `main`.

## 5. Снимки

`docs/plans/stage-r/evidence/`:

| Файл | Что |
| --- | --- |
| `r0-window-light.png`, `r0-window-dark.png` | Окно с проектом-образцом без окна (`--snap`, release): острова, полосы, место Project, центральный остров, строка состояния; материал без окна — плоский оттенок |
| `r0-without-project.png` | Окно без проекта: кнопка «Open Project…» |
| `r0-real-window-light.png`, `r0-real-window-dark.png` | Настоящее окно macOS (release, `screencapture -l` по номеру окна процесса): «светофор» поверх заголовка, нарисованного окном, оформление окна тёмное в тёмной теме и светлое в светлой (`ColorScheme`), подложка — материал с оттенком |

## 6. Прогоны

`WEBCYCLONE_TEST_RUST_TOOLCHAIN=…/rust-1.100.0-aarch64-apple-darwin CARGO_INCREMENTAL=0 caffeinate -i sh scripts/ci.sh` на коде этого коммита, 2026-12-21, нагрузка машины 8–10: **все шаги прошли** за 9 минут.

| Шаг | Время |
| --- | --- |
| format, clippy, no warnings | 1 + 20 + 3 с |
| tests (1613 прошли, 8 пропущены) | 128 с |
| модуль конвертера TypeScript (PL-1), тесты документации | 50 + 6 с |
| dependency policy, third-party licenses | 16 + 21 с |
| модуль движка, модули на Rust, модули грамматик | 26 + 24 + 46 с |
| сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) | 2–22 с каждая |
| headless benchmark (QA-1) | 4 с (release собран заранее; с нуля — около 4 минут) |

Шаги, которых больше нет: копии `third_party` (их нет), их предупреждения и уязвимости, тесты окон macOS и прежний бенчмарк (`--benchmark`). Свободно на диске после всех сборок — 93 ГБ.

## 7. Что удалено из ветки и кто вернёт

| Было в `main` | Кто |
| --- | --- |
| Оболочка, места, полосы, строка состояния, уведомления, операции, отказ записи, значки | R1 |
| Окна инструментов (дерево, таблица, форма, текст), меню окна Project, хост нативных видов, окно Git | R2 |
| Редактор (форк gpui-kit): вкладки, разделения, подсветка, грамматики плагинов, метки VCS, blame, LSP-попапы, поиск в файле | R3 (LSP-попапы — по возможности) |
| Раскладка клавиш в окне, Find Action, Search Everywhere, Find in Files, Recent Files, Structure, навигация, списки выбора и диалоги плагинов, двойной Shift | R4 |
| Вид терминала | R5 |
| Дифф, окно Commit, журнал и ветки git как виды, полка | следующий этап |
| Сторонние плагины и их хост в окне, окно Plugins, разрешения, записи, порты на Rust, API управления для агентов (`control`), откат изменений агентов | следующий этап |
| Несколько проектов в процессе, восстановление проектов, список недавних, окно приветствия, окно настроек, меню и вкладки системы, вопрос доверия | следующий этап |
| Бенчмарк с экраном (`crates/app/benchmark`), тесты окон macOS (`system_tabs`, `system_keys`) | следующий этап; headless-часть — `scripts/benchmark.sh` |

## 8. Что не сделано и что не проверено

- **Материал в настоящем окне** снят, но размытие того, что за окном, по снимку на ровном фоне рабочего стола не видно: проверено только, что окно прозрачное, подложка лежит слоем и оформление следует теме. Проверка с окном над пёстрым фоном — у R1.
- **Сторонние плагины** окно ещё не запускает; `--safe-mode` принимается и ничего не меняет.
- **Буфер обмена для плагинов**: запросы приходят в оболочку, чтение отвечает «пусто», запись пропадает — R1 подключает буфер Rune.
- **Списки выбора и диалоги плагинов** копятся в `palettes.waiting`, им никто не отвечает: плагин, который спросил, ждёт — R4.
- **Команды окна** (`ui.*` из `MAIN_THREAD`) отвечают плагину `ui.no-window`, пока станция не сделает свою.
- **Служба `native-views` ядра** (вкладки видов плагинов в редакторе) и **служба `plugins`** отвечают ошибкой `native-views.not-open`.
- **`crates/plugin_api/GUIDE.md`** ссылается на образцы и тесты `crates/app/tests/plugin_api` и `application/native_views.rs`, которых в ветке нет; тест `guide`, который сверял блоки кода руководства с образцами, удалён вместе с ними. Контракт не менялся; руководство и его тест — следующему этапу (вопрос 3).
- Проверка `cargo deny` предупреждает о трёх отозванных версиях (`pin-project-lite 0.2.18`, `serde`/`serde_core`/`serde_derive 1.0.229`): это предупреждения политики (`yanked = "warn"`), не ошибки; версии закреплены в workspace до этапа R.

## 9. Вопросы владельцу

1. **Тема при пустой настройке.** В `main` пустая `ui.theme` давала светлый вид gpui-kit, которого в ветке нет. Сейчас пустая настройка — встроенная светлая тема `themes.light` (острова `0142` подбирались к ней), без неё — свой нейтральный светлый вид. Варианты: (а) так и оставить (рекомендую); (б) свой «стандартный вид» как отдельный набор цветов; (в) по оформлению системы — светлая или тёмная встроенная.
2. **Лицензия шрифтов Rune.** `rune-text-fonts` (Inter, IBM Plex Mono внутри Rune) — MIT и OFL-1.1; добавлено исключение OFL-1.1 для этого крейта в `deny.toml` и `about.toml`, как у наших шрифтов. Мы даём Rune свои Inter и JetBrains Mono, но крейт его шрифтов всё равно в графе. Оставить исключение (рекомендую) или искать сборку Rune без встроенных шрифтов?
3. **Руководство по контракту плагинов** (`crates/plugin_api/GUIDE.md`) описывает виды на gpui-kit и ссылается на удалённые образцы и тест `guide`. Переписать раздел о нативных видах под Rune и вернуть тест — после R2 и R5 (у них появятся настоящие виды на Rune) или в следующем этапе?
