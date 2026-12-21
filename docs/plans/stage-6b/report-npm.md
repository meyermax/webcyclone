# Отчёт станции «плагин npm убирается» (шаг 6б, решения 52–54)

Дата: 2026-12-20–21. Ветка `s6a-title` (до станции равнялась `main`, коммит `01955941`). Запись решения — `docs/decisions/0152-npm-plugin-removed.md`. План — `docs/plans/stage-6b.md`, дополнение от 2026-12-19 «плагин npm убирается».

## Что сделано

1. **Плагин убран целиком** (решение 52): крейт `crates/builtin/npm` (окно скриптов `npm.scripts`, кнопка на левой полосе, команды `npm.toggle`/`run`/`stop`/`refresh`, источник Search Everywhere, уведомления, обход проекта, чтение `package.json`, выбор менеджера по lock-файлу, тексты), признак `builtin-npm` и зависимость в `crates/app/Cargo.toml` и корневом `Cargo.toml`, регистрация в `crates/app/src/builtin.rs`, пример `crates/app/examples/npm`. Настроек и своих значков у плагина не было; клавиш тоже (ни в данных раскладок эталона, ни в плагине).
2. **`Cargo.lock`** — `cargo update --workspace --offline`: ушла одна запись, сам крейт. Он зависел только от `webcyclone-plugin-api`, поэтому граф сторонних зависимостей не изменился; `THIRD_PARTY_LICENSES.md` и `NOTICE` npm не называли — не менялись (шаг «third-party licenses» `ci.sh` это проверяет).
3. **Определение менеджера пакетов и запуск скриптов** ушли с плагином: никто другой их не брал (крейт зависел только от API плагинов, от него — только `crates/app`).
4. **Что осталось** (решение 53): терминал (RUN-1, RUN-3), служба `terminals` и её запуск программы по имени через оболочку пользователя (его берёт Agent — Claude Code, и сторонние плагины), плагин `lsp` со скачиванием TypeScript и Prettier из реестра npm.
5. **Коды ошибок** `npm.no-script`, `npm.unexpected-call` и область `npm` убраны из `crates/control_api` (`codes.rs`, `pages.rs`); `docs/agent/errors.md` пересобран `sh scripts/update-plugin-api.sh` — 329 кодов вместо 331, других изменений скрипт не дал.
6. **Тесты** — переведены и удалены, таблица ниже. Тесты службы `terminals`, названные по RUN-2, переименованы по тому, что держат.
7. **Пример приёмки этапа 3** (`crates/app/examples/acceptance_3`): вместо окна npm — линтер примера, набранный в оболочке терминала (Alt+F12), Cmd+click по пути в его выводе, Ctrl+C; снимок называется теперь `acceptance-terminal-<theme>.png`. Пример собирается (clippy), **не запускался** — см. «Не проверено».
8. **Документы**: `README.md` — строка о терминале вместо «npm scripts and a terminal»; `crates/plugin_api/GUIDE.md` — окно npm больше не названо заказчиком кнопок заголовка и примером службы `terminals` (блок кода раздела `terminals` остаётся: он из образца `mininpm`, тест `guide` требует его дословно); `docs/backlog.md` — строки о плагине npm отмечены снятыми решением владельца, строка о нестабильных `npm_real::*` — что они стали `terminal_real::*`. В `plugin-sdk` окно npm примером не названо — не менялся. Записи решений и планы прошлых этапов не тронуты.
9. **Снимок** — `docs/plans/stage-6b/evidence/stripe-without-npm-dark.png` (раздел «Снимок»).

## Тесты

### Переведены (держат то же, без npm)

| Тест было → стало | Что брал у npm | На что переведён |
| --- | --- | --- |
| `application project_menu::ui23_a_window_without_items_opens_no_menu` (UI-23, PL-5) — имя то же | окно скриптов как дерево плагина без пунктов меню; тест был только в сборке с npm и терминалом | плагин теста `bare` (в файле теста) с деревом из двух строк и без пунктов меню; теперь в каждой сборке |
| `application npm::ui2_ui8_each_of_two_windows_runs_the_script_selected_in_it` → `project_window::ui2_ui8_each_of_two_windows_makes_the_new_file_where_its_selection_is` (UI-2, UI-8) | Run Script кнопкой окна в одном проекте и из Find Action в другом: `element` — из окна, где команда идёт | New File or Directory… окна Project: кнопкой заголовка в первом окне (выбрана `src`), из Find Action во втором (выбрана `lib`); файлы — в своих папках, во втором проекте в `src` ничего |
| `application npm_real::run1_run2_run3_acceptance_a_script_a_path_in_its_output_stop_and_a_shell` → `terminal_real::run1_run3_acceptance_a_program_a_path_in_its_output_ctrl_c_and_a_shell` (приёмка этапа 3) | скрипт из окна (Down, Enter), Stop из Find Action | Alt+F12, в настоящей оболочке `cd 'пакеты/веб сайт'`, после подсказки — `tool check`, Cmd+наведение подчёркивает путь, Cmd+click открывает файл на строке 2, столбце 5; Ctrl+C кончает программу — оболочка отвечает на следующую команду; Cmd+T — новая вкладка оболочки |
| `npm_real::run2_a_real_script_runs_through_the_shell_of_the_user_with_its_words_as_they_are` и `npm_real::run2_a_manager_that_is_not_there_says_so_in_the_tab` → `terminal_real::ag18_run1_a_program_by_its_name_runs_through_the_shell_of_the_user_with_its_words_as_they_are` | `pnpm` теста из `PATH` файлов оболочки, слова скрипта как есть, код 127 у `yarn`, которого нет | встроенный плагин теста `runner` зовёт `terminals.run` программы по имени, как Agent — `claude`: `PATH` из `.zshrc`, каталог с пробелом и кириллицей, слово `сборка 'x' "y"` целым, коды 0 и 3, у программы, которой нет, — 127 и «not found in the PATH of» (на 127 Agent показывает карточку, `0112`) |
| `npm_real::run2_rel1_a_real_script_ends_by_stop_and_by_ctrl_c` → `terminal_real::pl12_run1_a_real_run_ends_by_stop_and_by_ctrl_c` | Stop окна, Ctrl+C во вкладке скрипта | `terminals.stop` плагина теста и Ctrl+C во вкладке запуска |
| Место сценария `Place::Npm` (`support.rs`), его строки в `MAY_CHANGE_NOTHING_IN` (1 → 0) и `ALIKE` (20 → 19), поле `State::scripts`, `prepare_the_scripts` | фокус в окне скриптов; там проверялись команды npm (их условие — это окно) и все действия без условия | место убрано: его команды ушли, а общие действия в дереве плагина с кнопками заголовка проверяет место `ToolWindow` (дерево Project — тоже `ContentKind::Tree` плагина с кнопками). Вопрос 1 |
| `support::plugins_with_actions` (сценарий и `find_action::ui4_the_palette_lists_the_actions_by_their_titles`: «в палитре девять строк в виду, столько плагинов с действиями») | `npm` среди шести встроенных | `plugins` (окно Plugins): снова девять, проверка не ослабла |
| `startup::ar1_the_plugins_of_the_core_and_of_the_build_are_registered`, `builtin registration::…` | `npm` в списке плагинов сборки | строка убрана |
| `keymap::…` (`WITHOUT_SHORTCUT`, 102 → 98) | `npm.toggle`, `run`, `stop`, `refresh` без клавиш | строки убраны |
| `review_b::ag2_ag7_the_settings_the_examples_of_methods_name_exist` | `npm.` в списке пространств настроек | убрано: настроек у npm не было |
| `terminal::run2_sec2_a_run_of_another_plugin_has_a_tab_of_its_own` → `pl12_sec2_…` | плагин теста назывался `Npm` и запускал `npm run build` (проигранная оболочка) | `Runner`, программа `make build`; держит то же |

### Переименованы (держали службу `terminals` под RUN-2; содержание не менялось)

| Было | Стало |
| --- | --- |
| `plugin_api stage3_tests::run2_sec2_ar1_a_plugin_runs_a_program_in_the_terminal_through_the_core` | `pl12_sec2_ar1_…` |
| `core terminals::tests::run2_a_run_is_waited_for_and_stopped` | `pl12_…` |
| `core registry::tests::stage3::run2_a_terminal_provider_is_checked` | `pl12_…` |
| `core registry::tests::stage3::git1_run2_a_registry_has_one_provider_of_version_control_and_one_of_the_terminal` | `git1_run1_…` |
| `builtin-terminal session::tests::run2_a_stop_before_the_start_ends_the_program_at_its_start` | `pl12_…` |
| `builtin-terminal shell::tests::run2_a_run_goes_through_the_login_shell_with_its_words_as_they_are` | `ag18_…` |
| `core commands::tests::ui2_a_command_with_the_parameter_element_gets_the_selected_node_of_the_context` | имя то же; в описании «UI-2, PL-5» вместо «UI-2, RUN-2» |

### Удалены (держали только RUN-2)

| Тесты | Почему не переведены |
| --- | --- |
| 15 модульных крейта (`ignore`, `json`, `manager`, `package`, `scan`, `search`, `texts`, `tree`) | Код ушёл с плагином (`rel1_an_object_of_many_names_takes_no_square_time` и `qa4_the_texts_are_the_ones_of_the_resources` — о его разборе JSON и его текстах) |
| `builtin npm::*` — 9: вложенные пакеты и рабочие пространства, сломанный `package.json`, менеджер по lock-файлу, «идёт», только скрипт запускается, события проекта, поиск, `sec2_ar1_a_script_runs_only_in_a_trusted_project_with_a_terminal`, `ar4_run2_thousands_of_packages` | SEC-2, AR-1, AR-4 там — для скриптов npm. SEC-2 и AR-1 службы `terminals` держат `pl12_sec2_ar1_…` (`plugin_api`), `pl12_sec2_a_run_of_another_plugin_has_a_tab_of_its_own`, `ag18_ar1_without_the_terminal_a_card_says_so`; AR-4 обхода тысяч `package.json` больше нечему держать |
| `application npm::*` — 8: окно со списком пакетов, проект без пакетов, запуск во вкладке и «идёт», `sec2_a_script_of_a_project_that_is_not_trusted_does_not_run`, `ar1_without_the_terminal_a_script_says_that_it_cannot_run`, Search Everywhere, изменения `package.json` на диске, два Enter | То же |

## Мутации

Скрипт станции: правка одного места, прогон одного теста (`cargo nextest`), возврат файла из копии с новым временем; ни одна мутация не «не собралась». Пути — от `crates/`.

| № | Тест | Мутация (файл: было → стало) | Итог |
| --- | --- | --- | --- |
| M1 | `project_menu::ui23_a_window_without_items_opens_no_menu` | `ui/src/tool_windows/panel/menu.rs`, `open_menu`: `if lines.is_empty() { return; }` → `if lines.is_empty() && false` | убита: открыто пустое меню (`Some([])`) |
| M2 | то же | там же: строка `self.act(cx, \|elements\| elements.select(row));` убрана | убита: строка не выбрана (`None` вместо `"test"`) |
| M3 | `project_window::ui2_ui8_each_of_two_windows_makes_the_new_file_where_its_selection_is` | `core/src/commands.rs`, `with_element`: `args.push(Argument::new(ELEMENT, element))` → `let _ = element` | убита: в первом окне (кнопка) `src/one.ts` не сделан |
| M9 | то же | `ui/src/find_action.rs`, `run`: контекст палитры `self.context.clone()` → `ContextKeys::default()` | убита: во втором окне (Find Action) `lib/two.ts` не сделан |
| M4 | `terminal_real::ag18_run1_a_program_by_its_name_runs_through_the_shell_of_the_user_with_its_words_as_they_are` | `builtin/terminal/src/shell.rs`, `POSIX`: `exec "$@"` → `exec $@` | **выжила — равнозначна**: оболочка пользователя здесь zsh, а zsh без `SH_WORD_SPLIT` не делит `$@` и без кавычек. Заменена M4b |
| M4b | то же | там же: `exec "$@"` → `eval "$@"` (слова читаются как код) | убита: `сборка 'x' "y"` распалось на `сборка`, `x`, `y` |
| M5 | то же | там же: `exit 127` → `exit 1` | убита: нет `[missing* ended Some(127)]` |
| M6 | `terminal_real::pl12_run1_a_real_run_ends_by_stop_and_by_ctrl_c` | `core/src/terminals.rs`, `stop`: `self.inner.calls.terminal_stop(provider, run).detach()` → `let _ = (provider, run)` | убита: нет `[sleep* ended None]` |
| M7 | `terminal_real::run1_run3_acceptance_a_program_a_path_in_its_output_ctrl_c_and_a_shell` | `builtin/terminal/src/views/mod.rs`, `mouse_down`: строка `self.open_link_at(line, column, cx);` под Cmd убрана | убита: «the file is not open at its place: None» — и на прежней версии приёмки, и на нынешней (`cd` отдельно); первый прогон под нагрузкой упал раньше, на подчёркивании, — не засчитан, повторён |
| M8 | то же | `builtin/terminal/src/views/keys.rs`, `control_byte`: `c as u8 - b'a' + 1` → `+ 2` (Ctrl+C шлёт `^D`) | убита: нет `после-2` за 30 с — программа не кончилась (на обеих версиях приёмки) |

Сбой хода станции, о котором надо знать: я поправил скрипт мутаций (`--test application`, чтобы не собирать всю рабочую область) **во время** прогона M7; `sh` читает скрипт по смещению, и после M7 возврат файла не выполнился — `views/mod.rs` остался с мутацией M7 на время прогона M8. Заметил по `git diff`, вернул файл из копии (сверена с `HEAD`: совпадает) и прогнал M7 и M8 заново новым скриптом; в таблице — итоги повторных прогонов.

Изменение `support::plugins_with_actions` (`npm` → `plugins`) мутацией не проверялось: это нижняя граница (`>=`), и убрать из неё плагин тест не заметит — так было и до станции. Переименованные тесты не менялись по содержанию — их не мутировал.

## Оставшиеся вхождения `npm`

Поиск `npm` без учёта регистра по `crates/`, `scripts/`, `docs/agent/`, `README.md` после правок. Каждое — о самом инструменте npm, о его реестре, о службе `terminals` или ссылка на это решение:

| Где | Что | Почему остаётся |
| --- | --- | --- |
| `crates/builtin/lsp` (`lib.rs`, `locate.rs`, `locales/en.toml`), `crates/app/tests/lsp/*`, `crates/app/benchmark/src/{fetch,language_server}.rs` | скачивание TypeScript и Prettier с `registry.npmjs.org`, «Download TypeScript … from npm», поиск в `node_modules` (npm, pnpm) | Решение 53: плагин `lsp` к npm не относится |
| `crates/core/src/downloads.rs`, `downloads/tests.rs`, `crates/plugin_api/wit/{downloads,language-servers}.wit` и сгенерированное из них (`generated.rs`, `points.rs`, `plugin_sdk/src/bindings.rs`, `docs/agent/points/language-server.md`, `docs/agent/rust-api.md`), `control_api/src/codes.rs` (`downloads.checksum`), `docs/agent/errors.md` | `sha512` «как `dist.integrity` npm» | Формат суммы реестра npm, контракт |
| `crates/plugin_typescript` (`graph.rs`, `problem.rs`, тесты, пример `measure.rs`), `crates/core/src/error.rs`, `crates/plugin_engine/src/{errors,plugin}.rs`, `crates/plugin_host/tests/host/sources.rs`, `control_api/src/codes.rs`, `docs/agent/errors.md`, `docs/agent/README.md`, `crates/plugin_host/engine/plugin-engine.wasm` (строки в модуле) | отказ `plugin.npm-import`: у плагина нет пакетов npm | Правило сторонних плагинов (PL-1) |
| `crates/core/src/registry/check.rs`, `registry/tests*.rs`, `permissions/tests.rs`, `crates/app/tests/lsp/described.rs`, `plugin_api/wit/manifest.wit` и сгенерированное, `control_api/src/codes.rs` (`permissions.invalid-host`), `docs/agent/recipes/permissions.md`, `docs/agent/errors.md` | `registry.npmjs.org` как пример хоста `permissions.network` | Пример хоста |
| `crates/core/src/processes.rs` | `NPM_TOKEN`, `NPM_CONFIG_`, `.npmrc` — что не получает сторонняя программа | Чистое окружение (SEC-1) |
| `crates/ui/src/icons.rs`, `icons/seen.rs`, `icons/tests.rs` | значки `.npmrc`, `.npmignore`, `pnpm-lock.yaml` в дереве | Типы файлов (UI-18) |
| `crates/core/src/watcher.rs`, `call/notices.rs`, `crates/editor/src/tabs.rs` | `npm install` как пример всплеска событий диска | Комментарий о нагрузке |
| `crates/config_repository/src/rules.rs`, `crates/plugin_api/bindgen/tests/bindings/main.rs`, `crates/plugin_host/tests/examples/folders.rs`, `scripts/check-plugin-sdk.sh` | у SDK и примеров плагинов нет пакетов npm; `tsc` с `registry.npmjs.org` | О SDK |
| `crates/plugin_api/wit/{leaving,processes}.wit` и сгенерированное (`docs/agent/points/{leaving,processes}.md`, `rust-api.md`), `crates/core/src/leaving.rs` (тест) | «npm run dev runs in the terminal», «`zsh`, `npm`, `vim`» — примеры в тексте контракта | Контракт не меняется (п. 5 задания) |
| `docs/agent/examples/terminals/*`, `docs/agent/points/terminals.md` (из контракта и примеров точек), `crates/plugin_host/tests/points/services.rs` | пример стороннего плагина «Tests: Run» запускает `npm test` во вкладке терминала | Пример службы `terminals` для стороннего плагина — программа npm, не встроенный плагин |
| `crates/core/src/{services,terminals}.rs`, `crates/core/src/testing/plugins.rs`, `crates/builtin/terminal/src/shell.rs` (тесты) | `npm test`, `pnpm run …` как имена программ в модульных тестах запуска | Имена программ, которые человек запускает; поведение тех же функций |
| `crates/app/tests/plugin_api/stage3.rs`, `stage3_tests.rs`, `stage3.en.toml`, `guide.rs`, `crates/plugin_api/GUIDE.md` (раздел `terminals` и строка образцов) | образец контракта 0.3 `mininpm` | Образец службы `terminals`; из него блок кода `GUIDE.md` (тест `guide`) |
| `crates/plugin_host/tests/lifecycle/activation.rs` | сторонний плагин теста `acme.npm` | Имя плагина теста активации, не встроенный |
| `crates/app/tests/shell/views.rs`, `crates/app/examples/shell/sample.rs`, `crates/app/examples/window_pictures/languages/project/README.md` | строки образца списка «npm/build», «npm run …», `npm start` в README проекта снимков | Данные образцов |
| `crates/core/src/id.rs` | `npm` в `RESERVED` | Вопрос 2 |
| `crates/plugin_api/CHANGELOG.md`, `crates/plugin_api/GUIDE.md` (строка 0.3) | история контракта 0.3 | История |
| `crates/app/Cargo.toml`, `examples/acceptance_3/main.rs`, тесты `interface.rs`, `project_menu.rs`, `project_window.rs`, `scenario.rs`, `support.rs`, `terminal.rs`, `terminal_real.rs` | ссылка «было у npm до `0152`» | Объясняет, откуда тест |

`README.md` — вхождений нет.

## Снимок

`docs/plans/stage-6b/evidence/stripe-without-npm-dark.png` — левая колонка главного окна в тёмной теме, вырезана из кадра отрисовщика (`render_to_image`) примера `crates/app/examples/theme_pictures` (`dark`, свой каталог настроек и домашний каталог в scratchpad станции; окно не становится активным, экран не снимается). Сверху: Project (с фокусом — подложка акцента), Plugin, Commit, Structure и «…» (More Tool Windows); снизу: Find, Problems, Plugins, Git, Terminal. Кнопки окна npm (значок «пакет», вторая сверху на снимке шага 6а `docs/plans/stage-6a/evidence/icons-dark-stripe.png`) нет; остальные — на своих местах.

## ci.sh

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` с тулчейном тестов (`WEBCYCLONE_TEST_RUST_TOOLCHAIN`), через `caffeinate -i`, копией с `--no-fail-fast` у `cargo nextest` (других отличий нет, копия убрана):

| Прогон | Итог |
| --- | --- |
| 1 | шаг «tests»: 3591 из 3593. Упали `terminal_real::run1_run3_acceptance_…` (каталог строк вывода, «Найдено в терминале» ниже; тест поправлен) и `plugin-host lifecycle port::ag17_the_statuses_tell_when_the_code_of_a_plugin_reaches_the_level` (отдельно прошёл) |
| 2 | шаг «tests»: 3591 из 3593. Упали `plugin-host recording fallback::ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not` и `fallback::ag16_a_version_in_rust_that_panics_falls_back_to_its_typescript_without_a_restart`; отдельно первый упал один раз из двух, второй прошёл. Это тесты версий плагинов на Rust под нагрузкой соседней станции, к npm не относятся — строка бэклога 2026-12-21 |
| 3 (на коммите `f8e58b3f`) | **все шаги зелёные**: 3593 теста из 3593, 19 пропущено (настоящие окна и бенчмарк — только с `--benchmark`, не запускались); сборка и clippy приложения без каждого из восьми встроенных плагинов (`agent`, `git`, `lsp`, `plugins`, `project-tree`, `search`, `terminal`, `themes` — цикл берёт их из `crates/builtin`) и без всех |

## При слиянии с «фильтрами журнала Git»

В общих списках убраны только строки npm, чужие строки не переставлены. Спор будет в строках длины массивов, если соседняя станция их тоже меняла: `keymap.rs` — `WITHOUT_SHORTCUT` (у меня 102 → 98, минус четыре строки npm), `scenario.rs` — `ALIKE` (20 → 19) и `MAY_CHANGE_NOTHING_IN` (1 → 0); длина после слияния — их число плюс её. `ways!` сценария не тронут: пар места и действия стало меньше (ушло место `Npm`), лишние группы просто легче.

## Не проверено

- **Пример `acceptance_3` не запускался**: он открывает настоящее окно и проходит весь сценарий этапа 3; проверено только, что он собирается (clippy). Часть с терминалом в нём (Alt+F12, `stylelint` из `PATH` файлов оболочки, Cmd+click, Ctrl+C, `echo конец-$((2+3))`) повторяет тест `terminal_real::run1_run3_acceptance_…`, который проходит.
- **Найдено в терминале (не исправлялось, строка бэклога 2026-12-21).** Каталог строк вывода терминал узнаёт не чаще раза в 200 мс (`DIRECTORY_INTERVAL`): то, что программа печатает сразу после `cd папка && программа`, приписывается прежнему каталогу, а каталог оболочки, пока программа идёт, не обновляется — относительный путь не становится ссылкой. Первая версия приёмки набирала именно `cd 'пакеты/веб сайт' && tool check` и в полном прогоне `ci.sh` под нагрузкой упала на «the path is not a link» (на свободной машине проходила). Приёмка теперь набирает `cd` отдельно, ждёт подсказки и 0,5 с, затем программу — как человек; три захода по 3 теста — зелёные. Прежний тест npm этого не встречал: запуск скрипта получал каталог явно.
- **Нестабильность настоящих тестов терминала под нагрузкой.** Под нагрузкой соседней станции (средняя загрузка до ~140) прежняя версия приёмки падала на подчёркивании пути («the path is not a link»), в том числе в первом прогоне мутации M7 — до мутированного места. Главная причина — каталог строк (пункт выше); вторая возможная — предел проверки ссылки `LINK_CHECK` (2 с, AR-4): не успевшая проверка запоминается как «не файл». Новая версия под такой нагрузкой не проверялась. Тот же вид, что строка бэклога о `npm_real::*`; на свободной машине 5 прогонов из 5 зелёные. Не исправлялось: это поведение терминала, не задание станции.
- **Перенесённые строки экрана.** Первая версия приёмки печатала длинные строки (подсказка zsh по умолчанию и `cwd=…`), и номер строки текста `describe()` разошёлся с рядом сетки: путь подчёркивался, а `link_at` той же клетки давал `None`, Cmd+click ничего не открывал. Тест теперь печатает короткие строки (подсказка `%# ` в `.zshrc` теста). Открывается ли путь из перенесённой строки в настоящем окне, не выяснял.
- **Мутация «палитра берёт контекст другого окна»** одной правкой не делается: контекст окна строится в нескольких местах. Путь палитры проверен мутацией M9 (палитра отдаёт команде пустой контекст), путь кнопки — M3; что элемент берётся именно из своего окна, держат утверждения теста (во втором проекте файл в `lib`, в `src` — нет).
- **Снимок только один** — левая полоса в тёмной теме, как просило задание; окна в светлой теме и других полос не снимал.
- Сборки без каждого встроенного плагина проверены шагами `ci.sh` (раздел «ci.sh»); приложение целиком (`webcyclone`) вручную не запускал.

## Вопросы владельцу

1. **Место сценария для второго дерева плагина.** `Place::Npm` убрано вместе с окном: его команды ушли, а все действия без условия проверялись там второй раз — с фокусом в дереве плагина, кроме дерева Project. Варианты: (а) так и оставить — общие действия в дереве плагина с кнопками держит место `ToolWindow` (**рекомендую**: сценарий короче на одно место из шести); (б) завести место «фокус в окне Plugin» (`plugins.details`, дерево с кнопками) — ещё одна проверка всех действий в другом дереве, сценарий снова длиннее.
2. **Имя `npm` в списке занятых** (`core::RESERVED_IDS`). Оставлено: сторонний плагин не может назваться `npm.…`. Варианты: (а) оставить (**рекомендую**: в раскладках и настройках людей могут остаться команды `npm.*`, и сторонний `npm.something` их перехватил бы; вернуть встроенный плагин позже можно без конфликта); (б) освободить — правило id сторонних плагинов меняется, это контракт.
3. **`tree-node.busy`** («что-то идёт, например скрипт») — ставил только npm, у встроенных плагинов пользователей нет. Ядро его рисует, тест ядра его держит, сторонний плагин может ставить. Варианты: (а) оставить в контракте как есть (**рекомендую**: убрать поле — несовместимая правка контракта); (б) пометить в тексте WIT, что встроенные его не ставят — правка текста контракта.
4. **Тексты WIT с примерами про скрипты `package.json`** (`terminals.wit`: «such as a script of `package.json`», `icons.wit`: `package`, `script`, `tool-windows.wit`, `texts.wit`: «No package.json in the project», `leaving.wit`: «npm run dev»). Верны и для стороннего плагина, поэтому не тронуты (правка WIT — правка контракта, `update-plugin-api.sh`, новые страницы). Варианты: (а) оставить (**рекомендую**); (б) заменить примеры при следующей правке контракта.
