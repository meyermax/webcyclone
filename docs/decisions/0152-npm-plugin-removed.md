# 0152. Встроенный плагин npm убран из продукта

Дата: 2026-12-20. Статус: сделано станцией «плагин npm убирается» шага 6б (ветка `s6a-title`) по слову владельца 2026-12-19 и решениям оркестратора 52–54 плана `docs/plans/stage-6b.md`. Отчёт станции — `docs/plans/stage-6b/report-npm.md`. Как плагин был сделан — `docs/decisions/0060` (шаг 10 этапа 3, RUN-2); эта запись её не переписывает.

## Слово владельца

«Я думаю, что плагин npm не нужен». На вопрос оркестратора с тремя вариантами (убрать целиком; убрать только окно; оставить) владелец выбрал: **убрать целиком**. Требование **RUN-2** ТЗ («окно npm со скриптами `package.json` корня и вложенных пакетов; запуск из окна и из Search Everywhere») **снято решением владельца**; код плагина остаётся в истории репозитория (последний коммит с ним — `01955941`).

## 1. Что убрано

| Что | Где было |
| --- | --- |
| Крейт `webcyclone-builtin-npm` целиком: окно `npm.scripts` (дерево пакетов и скриптов, кнопки Run, Stop, Reload Scripts), кнопка окна на левой полосе, команды `npm.toggle`, `npm.run`, `npm.stop`, `npm.refresh`, источник Search Everywhere `npm.scripts-search`, уведомления `npm.untrusted`, `npm.no-terminal`, обход проекта и чтение `package.json`, выбор менеджера по lock-файлу (`pnpm`, `yarn`, `bun`, иначе `npm`), тексты `locales/en.toml` | `crates/builtin/npm` |
| Признак `builtin-npm`, необязательная зависимость, строка в признаках по умолчанию; зависимость рабочего пространства | `crates/app/Cargo.toml`, `Cargo.toml` |
| Регистрация плагина | `crates/app/src/builtin.rs` |
| Пример `npm` (окно в настоящем окне) | `crates/app/examples/npm` |
| Коды ошибок `npm.no-script`, `npm.unexpected-call` и область `npm` страницы ошибок агентов | `crates/control_api/src/codes.rs`, `pages.rs`, `docs/agent/errors.md` (пересобрана: 329 кодов вместо 331) |
| Строка «npm scripts and a terminal» | `README.md` — теперь о терминале |
| Клавиши: в данных раскладок эталона у npm их не было, у плагина — тоже; в списке тестов «действия без клавиш» — четыре строки npm | `crates/app/tests/application/keymap.rs` |
| Настроек и своих значков у плагина не было | — |

`Cargo.lock` потерял одну запись (крейт зависел только от `webcyclone-plugin-api`): граф сторонних зависимостей не изменился, списки лицензий (`THIRD_PARTY_LICENSES.md`) и `NOTICE` npm не называли и не меняются.

Определение менеджера пакетов по lock-файлу и запуск скриптов `package.json` были только в плагине npm — ушли с ним. Никто другой их не брал: плагин зависел только от API плагинов (AR-3), и никакой крейт не зависел от него.

## 2. Что осталось (решение 53)

| Что | Почему остаётся |
| --- | --- |
| Терминал (RUN-1, RUN-3): окно Terminal, вкладки, оболочка пользователя, пути и ссылки в выводе | Решение 53 |
| Служба `terminals` (`run`, `wait`, `stop`) и её поставщик — встроенный `terminal`; запуск программы встроенного плагина по имени через оболочку входа пользователя (`0060`, раздел 4) и ответ 127 «not found in the PATH of …» | Её берут Agent (Claude Code, `0112`: карточка по коду 127) и сторонние плагины (PL-12, с 0.4) |
| Плагин `lsp`: скачивание TypeScript и Prettier из реестра npm, поиск TypeScript в `node_modules` (npm, pnpm, Yarn, Bun) | Решение 53: к плагину npm не относится |
| Слово «npm» там, где речь об инструменте и его реестре: `sha512` как `dist.integrity` npm (`downloads`), отказ преобразователя `plugin.npm-import` (у плагина нет пакетов npm), `registry.npmjs.org` в примерах `permissions.network`, `NPM_TOKEN`/`NPM_CONFIG_` в чистом окружении сторонних программ, значки `.npmrc`, `.npmignore`, `pnpm-lock.yaml` в дереве, `npm install` в комментариях о всплесках событий диска | Не о плагине |
| Образец контракта 0.3 `mininpm` (`crates/app/tests/plugin_api/stage3.rs`) и блок кода из него в `GUIDE.md` (раздел `terminals`) | Образец службы `terminals`, а не встроенный плагин; тест `guide` требует, чтобы блок был в образце дословно |
| Записи решений и планы прошлых этапов (`0049`, `0050`, `0060`, `0065`, `docs/plans/stage-3*`) | История не переписывается |

### Контракт сторонних плагинов не меняется

| Что в контракте | Чьё теперь |
| --- | --- |
| `tool-window.actions` (кнопки заголовка), параметр `element` | Окна Project, Plugins, команды дерева проекта |
| `icons.action-icon`: `package`, `script`, `run`, `stop`, `refresh`, `terminal` | `package` — Turn On the Rust Version окна Plugins; `script` — окно Plugin и Show Log; `run`, `stop` — таблица Plugins; `refresh` — окна Git, Commit, Plugins; `terminal` — окно Terminal |
| `tree-node.busy` («что-то идёт, например скрипт») | **Встроенных пользователей нет**: ставил только npm. Ядро его рисует и тестирует (`crates/app/tests/shell/actions.rs`), стороннему плагину оно доступно. Вопрос владельцу — в отчёте |
| Тексты WIT с примерами про скрипты `package.json` (`terminals.wit`, `icons.wit`, `tool-windows.wit`, `texts.wit`, `leaving.wit`) | Примеры остаются верными для стороннего плагина; правка текста WIT — правка контракта, не сделана |
| `core::RESERVED_IDS` — `npm` среди имён, которые сторонний плагин не может взять первым сегментом | **Оставлено** с комментарием: в раскладках людей могут остаться команды `npm.*`; освободить имя — правило id сторонних, вопрос владельцу |

## 3. Что стало с тестами

Тесты самого плагина (RUN-2) удалены: 15 модульных в крейте, 9 в `crates/app/tests/builtin/npm.rs`, 8 в `crates/app/tests/application/npm.rs` (девятый переведён). Тесты других требований, которые брали окно или команды npm примером, переведены и держат то же:

| Тест | Что брал у npm | На что переведён |
| --- | --- | --- |
| `project_menu::ui23_a_window_without_items_opens_no_menu` (UI-23, PL-5) | окно скриптов — дерево плагина без пунктов меню | тестовый плагин `bare` с деревом из двух строк и без пунктов меню; теперь без признаков сборки |
| `npm::ui2_ui8_each_of_two_windows_runs_the_script_selected_in_it` (UI-2, UI-8) | Run Script кнопкой и из Find Action в двух окнах | `project_window::ui2_ui8_each_of_two_windows_makes_the_new_file_where_its_selection_is`: New File or Directory… кнопкой заголовка в одном окне и из Find Action в другом, файл — в выбранной папке своего окна |
| `npm_real::run1_run2_run3_acceptance_…` (приёмка этапа 3) | скрипт из окна, Stop | `terminal_real::run1_run3_acceptance_a_program_a_path_in_its_output_ctrl_c_and_a_shell`: Alt+F12, программа набрана в оболочке в папке проекта, Cmd+click по пути, Ctrl+C, Cmd+T |
| `npm_real::run2_a_real_script_runs_through_the_shell_…`, `run2_a_manager_that_is_not_there_…` | настоящий запуск `pnpm` через оболочку | `terminal_real::ag18_run1_a_program_by_its_name_runs_through_the_shell_of_the_user_with_its_words_as_they_are`: плагин теста зовёт `terminals.run` программы по имени, как Agent — `claude`; слова как есть, каталог, коды 0, 3 и 127 |
| `npm_real::run2_rel1_a_real_script_ends_by_stop_and_by_ctrl_c` | Stop окна, Ctrl+C во вкладке | `terminal_real::pl12_run1_a_real_run_ends_by_stop_and_by_ctrl_c`: `terminals.stop` и Ctrl+C |
| Сценарий «каждое действие в каждом месте» (`scenario.rs`, `support.rs`) | место `Place::Npm` (фокус в окне скриптов), его исключения в `MAY_CHANGE_NOTHING_IN` и `ALIKE`, поле `State::scripts` | место убрано вместе с командами, ради которых оно было (их условие — это окно); общие действия в дереве плагина с кнопками заголовка держит место `ToolWindow` (дерево Project). Вопрос владельцу — в отчёте |
| `support::plugins_with_actions` (палитра Find Action: девять строк в виду) | `npm` среди плагинов с действиями | `plugins` (окно Plugins) — снова девять |
| `startup::ar1_…`, `builtin registration::…` | `npm` в списке плагинов сборки | строка убрана |
| `keymap::…` (`WITHOUT_SHORTCUT`) | четыре команды npm без клавиш | строки убраны |
| `review_b::ag2_ag7_…` | `npm.` среди пространств настроек | убрано: у npm не было настроек |

Тесты службы `terminals`, названные по RUN-2, переименованы по тому, что держат: `pl12_` (служба для других плагинов) и `ag18_` (запуск по имени через оболочку, на который опирается Agent) — список в отчёте.

## 4. Снимок

Левая полоса окон без кнопки npm в тёмной теме — `docs/plans/stage-6b/evidence/stripe-without-npm-dark.png` (описание — в отчёте).

## Проверка и решения оркестратора (2026-12-21)

- Владелец сказал: «я думаю, что плагин npm не нужен»; на вопрос оркестратора с тремя вариантами выбрал «убрать целиком» (решения 52–54 плана `docs/plans/stage-6b.md`).
- Отчёт `docs/plans/stage-6b/report-npm.md` прочитан: крейт, признак, окно, команды, источник Search Everywhere, коды ошибок убраны; тесты других требований переведены на другие окна; контракт сторонних плагинов не тронут; имя `npm` остаётся занятым для сторонних плагинов.
- `CARGO_INCREMENTAL=0 sh scripts/ci.sh` оркестратора на ветке (равной `main` с этой работой; копия с `--no-fail-fast`, с запретом сна): **3593 из 3593, все шаги**, с первого прогона.
- Влито в `main` коммитом слияния `aad2cf85`.
- Вопросы отчёта (место сценария для второго дерева плагина; имя `npm` в занятых; поле `tree-node.busy`; примеры про `package.json` в текстах контракта) оставлены по рекомендациям станции и переданы владельцу.
- Вернуть плагин можно из истории репозитория: последний коммит с ним — родитель этого слияния по линии `main`.
