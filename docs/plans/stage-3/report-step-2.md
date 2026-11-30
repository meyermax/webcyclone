# Этап 3, шаг 2: контракт плагинов 0.3.0

Дата: 2026-11-30. Станция «Контракт 0.3.0», ветка `s3-contract`, коммит `6568b69` и коммит этого отчёта. Требования: PL-4, AR-1…AR-5, SEC-2, GIT-1…GIT-7, RUN-1…RUN-3, UI-7, QA-3, QA-4. Причины решений — `docs/decisions/0051-contract-0-3-0.md`; справочник — `crates/plugin_api/GUIDE.md`; журнал — `crates/plugin_api/CHANGELOG.md`.

## Сначала: меняет ли форму контракта ответ владельца

Нет. Каждый открытый вопрос `0050` (3, 7, 8, 9, 10) меняет поведение плагина или ядра либо данные раскладки (таблица в `0051`, «Ответы владельца и форма контракта»). Ближе всех к форме вопрос 9: если файл вне проекта отдавать системе, `system.open-url` начнёт принимать `file:` — это правило схем и его проверка безопасности, функция та же.

## Что сделано

1. **WIT 0.3.0** (`crates/plugin_api/wit`, 30 файлов вместо 24; новые `native-views.wit`, `vcs.wit`, `pick-lists.wit`, `dialogs.wit`, `terminals.wit`, `system.wit`): пять новых вкладов, шесть служб, три обработчика, изменения `tool-windows`, `processes`, `status-bar`, `icons`, `themes`, `keymap`, `menus`, `manifest`, `world`. Плагин для 0.2 ядром 0.3 не регистрируется. `generated.rs` — только через `scripts/update-plugin-api.sh`.
2. **Реестр** (`crates/core`): точки `EditorViews`, `VcsProviders`, `PickLists`, `TextPrompts`, `TerminalProviders` — только встроенным; доверие по вкладу (окно `native` — только встроенным при открытой сторонним точке окон); «один вклад в реестре» (`contribution.only-one`) для `vcs-provider` и `terminal-provider`; проверки ключа контекста окна, команд поставщика и подсказки, шаблонов `ignored`; обработчики по вкладам. Новые коды ошибок — 9 (`ErrorCode::ALL`).
3. **Сторона ядра, которую велело задание**: группа процессов (`process_group(0)` + `rustix::process::kill_process_group`, без `unsafe`), снятие переменных окружения, `argv0` (`core::processes`); `system.open-url` (`core::SystemService`); правило шаблонов `ignored` (`core::vcs`, для шага 3).
4. **Службы позже** — `NotConnected` в `application.rs`, `TestHost`, тестах; таблица ниже.
5. **Блокирующая работа** — правило для встроенных плагинов (не точка), обоснование и тест (`0051`, раздел 5; справочник, «Блокирующая работа»; строка в `world.wit`).
6. **Роли темы**: 36 новых ролей; обе встроенные темы задают все 63 роли своими цветами; в `ui` — `ThemeRoles` с запасными ролями, `muted-background` → `muted` gpui-kit; тест контраста покрывает новые роли.
7. **`ui`**: окно `native` показывает «нет представления» и не спрашивает содержимое; `refresh`/`select` ему — `tool-windows.wrong-content`; ключи `view` и `tool-window-content == native`, ключ окна из `key-context`; значки `run`…`script`; строка списка показывает `detail`, `icon`, `matches`.
8. **Встроенные плагины** переведены на 0.3.0 (`project_tree` ставит `tree-node.path`, `lsp` — `ProcessCommand::new`, `search`, `themes`).
9. **Справочник один**: `crates/plugin_api/GUIDE.md` (слиты справочники 0.1 и 0.2, добавлены разделы 0.3); прежние файлы — отсылки. Образцы 0.3 — `crates/app/tests/plugin_api/stage3.rs` (`minigit`, `miniterm`, `mininpm`) с тестами.
10. **Журнал** `CHANGELOG.md`: раздел 0.3.0 — что ломает и как перейти, что добавлено.
11. **Политика**: запрет Clippy на методы GPUI, меняющие процесс (`crates/builtin/clippy.toml`), и тест, что он там; `ProcessCommand::new` — не `std::process::Command` для текстовой проверки `policy/disk.rs`. Строки `ALLOWED_TO_PLUGINS` — обязательства шагов 3, 9 и станции представлений (`0051`, раздел 12).
12. `docs/backlog.md`: запись о роли `muted` отмечена сделанной; две новые строки в конце.

## Точка → файл WIT → тест реестра

Тесты реестра 0.3 — `crates/core/src/registry/tests/stage3.rs` (имя модуля `registry::tests::stage3::`); общие по всем точкам — `registry::tests::` (принятие всех 20 точек `ar3_contributions_of_a_registered_plugin_are_found_in_every_point`, отказ стороннему `ar5_the_points_that_are_not_in_the_specification_are_for_built_in_plugins_only`, обработчики `ag6_a_contribution_without_its_handler_is_refused`, тексты `qa4_every_text_of_a_contribution_must_be_in_english`, `qa4_…has_something_to_see`, версия `pl4_a_plugin_for_another_api_version_is_rejected`).

| Точка | WIT | Принят верный | Отказ неверному (код) | Отказ стороннему |
| --- | --- | --- | --- | --- |
| Окно `native` | `tool-windows.wit` | `ar5_a_tool_window_that_the_plugin_draws_is_for_built_in_plugins_only` (без обработчика окон) | `run1_the_key_context_of_a_native_window_is_not_one_of_the_core` (`tool-windows.invalid-key-context`); `ui1_the_context_keys_of_the_core_are_the_ones_of_the_contract` | Тот же первый тест (`contribution.trust`, и через `contribute`) |
| Кнопки окна `actions` | `tool-windows.wit` | `ui2_the_buttons_of_a_tool_window_name_commands` | Там же (`contribution.invalid-id`) | Открыто: там же принят сторонний |
| `editor-view` | `native-views.wit` | `git3_an_editor_view_is_for_built_in_plugins_only` | Там же (`contribution.foreign-id`) | Там же |
| `vcs-provider` | `vcs.wit` | `git1_a_provider_of_version_control_is_checked` (в манифесте и через `contribute`, с командами и без) | Там же: 5 случаев `vcs.invalid-provider`, команда чужого плагина, `plugin.missing-handler`; `git1_run2_a_registry_has_one_provider_…` (`contribution.only-one`); шаблоны — `vcs::tests::git1_…` | Первый тест |
| `pick-list` | `pick-lists.wit` | `git4_a_pick_list_is_checked` | Там же (`strings.missing-text` для заголовка и подсказки, `plugin.missing-handler`) | Там же |
| `text-prompt` | `dialogs.wit` | `git4_a_text_prompt_names_the_command_that_gets_the_text` | Там же: 3 случая `dialogs.invalid-prompt`, `strings.missing-text` | Там же |
| `terminal-provider` | `terminals.wit` | `run2_a_terminal_provider_is_checked` | Там же (`plugin.missing-handler`); `git1_run2_…` (`contribution.only-one`) | Там же |
| `processes` (группа, окружение, `argv0`, терминал) | `processes.wit` | `processes::tests::git5_a_grandchild_does_not_outlive_the_end_of_the_process`, `git5_a_variable_of_the_environment_is_removed`, `run1_a_program_gets_the_first_word_it_is_given` | `run1_a_process_without_a_pseudoterminal_has_no_size_and_no_foreground` (`host.not-connected`, `processes.not-a-terminal`) | Прежний (`process` только встроенным) |
| `system.open-url` | `system.wit` | `system::tests::run3_only_links_of_the_browser_and_the_mail_are_opened`; образец `stage3_tests::run3_a_link_of_the_terminal_opens_with_the_system` | Там же (`system.unsupported-url`, 10 ссылок); `ag6_a_link_the_system_cannot_open_is_an_error` (`system.cannot-open`) | Служба без вклада; проверка разрешения — PL-14 этапа 4 |
| Службы 0.3 до своих шагов | все новые | `services::tests::ag6_a_service_that_is_not_connected_says_so`; `stage3_tests::git1_run2_a_service_of_a_later_step_says_that_it_is_not_connected` | `host.not-connected` | — |
| Роли темы | `themes.wit` | `builtin themes::ui5_a_theme_has_one_opaque_color_for_each_role` (63), `ui5_text_stands_out_from_what_is_behind_it`; `shell themes::ui5_the_roles_of_stage_3_have_their_colors_or_the_ones_they_fall_back_to`, `ui5_every_role_has_colors_of_its_own` | — | — |
| Значки | `icons.wit` | `ui icons::tests::ui5_every_icon_of_the_contract_has_a_picture_in_both_themes` | — | — |
| Строка списка | `tool-windows.wit` | `ui …elements::tests::ui2_an_item_of_a_list_has_a_detail_an_icon_and_matches` | — | — |
| Ключи контекста | `keymap.wit` | `shell contexts::ui1_the_names_of_the_key_contexts_are_in_the_contract` (с `view`) | — | — |
| Блокирующая работа | `world.wit` (правило) | `background::tests::blocking::ar4_blocking_work_of_a_plugin_runs_on_a_thread_of_its_own` | Там же: блокирующая задача — команде `call.busy` | — |
| Справочник | — | `plugin_api guide::*` (5 тестов: блоки по трём образцам, 20 точек, 18 служб и 11 обработчиков, один справочник) | — | — |

## Служба → шаг со стороной ядра

| Служба или часть | Сторона ядра | До неё |
| --- | --- | --- |
| `system.open-url`; `processes`: группа, снятие переменных, `argv0`; строка списка; роли темы | Сделано здесь | — |
| `processes`: `terminal`, `resize`, `foreground` | Шаг 9 | `host.not-connected` у `start`; `processes.not-a-terminal` |
| `native-views`; панель окна `native`, вкладка `editor-view`; ключи `view` и окна в фокусе; Page Up/Down/Home/End в окнах | Станция нативных представлений | `host.not-connected`; панель пишет «This build has no view for the window» |
| `vcs.watch`, `vcs-handler.event` | Шаг 3 | `host.not-connected` |
| `vcs.set-statuses`, `vcs.bases-changed`, `vcs-handler.base`, `status.icon`, цвета статусов в дереве и на вкладках | Шаг 4 | `host.not-connected`; значок и цвета не показываются |
| `vcs-handler.annotations`, колонка аннотаций | Шаг 8 | Не спрашивается |
| `pick-lists`, `dialogs` | Шаг 7 | `host.not-connected` |
| `terminals`, `terminal-handler` | Шаг 9 | `host.not-connected` |
| `tool-window.actions`, `tree-node.busy`, `element` по клавише, кнопке и Find Action | Шаг 10 (шаг 8 пользуется) | Не показываются |

## Что должна соблюсти станция нативных представлений

1. Крейт `webcyclone-view-api` по образцу `prototype/stage3/views/src/view_api.rs`: фабрики по идентификатору вклада (`tool-window` с `ContentKind::Native` и `editor-view`), `NativeView { view, focus, title, commands }`, `ViewHost`; `MainThreadCommands` переезжает сюда из `ui`. Плагин не зависит от `webcyclone-ui`.
2. Правила зависимостей в `crates/app/tests/policy/architecture.rs`: `view_api` зависит только от `plugin_api` (и gpui-kit); от него — `ui`; встроенному плагину разрешены `plugin_api` и `view_api`; строки `ALLOWED_TO_PLUGINS` для `gpui-kit` у `builtin-git` и `builtin-terminal` — когда эти крейты появятся. GPUI в плагине — только в модуле `views`.
3. Ограда Clippy уже в `crates/builtin/clippy.toml` (20 путей, проверена; тест `policy/disk.rs`); новых путей в неё не убирать. Если представлению нужен метод из списка — расширяется `ViewHost`, а не снимается запрет.
4. Панель окна `native`: зовёт фабрику в главном потоке, когда окно показывают впервые; не спрашивает содержимое (`Content::Native` в `crates/ui/src/tool_windows/panel.rs` сейчас пишет «нет представления» — заменить); нет фабрики — так и сказать (AR-1: сборка без плагина). `tool-windows.refresh`/`select` уже отвечают `tool-windows.wrong-content`.
5. Ключи контекста: в окне — `tool-window == id`, `tool-window-content == native` и ключ `native-content.key-context` (уже ставит `key_contexts::tool_window`); во вкладке — `view == <id>` (`key_contexts::VIEW`), `editor` не ставить. Правило «вид берёт клавиши» (перехватчик `App::intercept_keystrokes`, кроме Cmd и привязок с ключом окна) — сторона шага 9, но перехватчик — ядра, не плагина (запрет `intercept_keystrokes` в Clippy).
6. Служба `native-views`: `open(view, key, focus)` из любого потока, одна вкладка на вид и ключ, повторный — вывести вперёд; `close`; неизвестный вид — ошибка с кодом области `native-views`; вкладки не восстанавливать после перезапуска; заголовок вкладки даёт представление. Подключить в `application.rs` вместо `NotConnected`.
7. По окну на проект (этап 2а): фабрики — на окно (`per_window`), отпускаются с окном; команды представлений — команды окна (`add_window_command`), условие и учёт как у всех.
8. Роли темы 0.3 представления читают из `webcyclone_ui::ThemeRoles` — через `view_api` (плагин не зависит от `ui`): статусы, линии графа, терминал.
9. Page Up/Down, Home, End в декларативных окнах — привязки к действиям gpui-kit `SelectPageUp/Down/First/Last` для `tool-window` и шаг на страницу в `Elements` (строка backlog от 2026-11-30).
10. AR-4: фабрика и представление не ждут ни диска, ни плагина; тяжёлое — в фоне.

## Как проверено

Всё — из корня ветки, машину делили другие станции.

| Что | Команда | Результат |
| --- | --- | --- |
| Типы Rust совпадают с WIT | `cargo test -p webcyclone-plugin-api-bindgen --test bindings` | 8 из 8: типы совпадают, журнал начинается с `## 0.3.0`, единица позиций одна (у аннотации — `text.range`), каждый обработчик `async` с `api-error` |
| Тесты ядра | `cargo nextest run -p webcyclone-core --features testing` | 432 из 432 |
| Процессы на настоящих программах | там же, `processes::tests::` | Внук (`sleep 30 &` оболочки) исчезает после `kill`, снятия вклада и выхода приложения, без ожидания трубы; `HOME` и переменная, заданная и снятая, не видны `sh`, снятый `PATH` — «нет программы»; `$0` — `webcyclone-shell` |
| Мутации: каждый новый тест падает, когда код сломан | Правка во временной копии файла, прогон теста, возврат из копии (`git diff` после — только настоящие правки) | Ядро, 13 из 13: доверие окна `native` и вида `editor-view`, ключ контекста, `only-one`, команды поставщика и подсказки, обработчики списка и терминала, команды кнопок, шаблон `!`, схема `file:`, предел потоков плагина, псевдотерминал — тест падает с сообщением, что именно не так («the plugin a was registered; expected the error contribution.trust: …», «file:///etc/passwd was opened; expected a refusal», «while the task blocks the thread of the plugin, its command does not start»). Процессы, 3 из 3: сигнал одному процессу — «the grandchild … outlived the process; its group was not ended»; снятие переменной пропущено — `"/Users/max|a|b"` вместо `"none|none|b"`; без `arg0` — `"/bin/sh"`. `ui` и тема, 3 из 3: строка списка без `detail`, запасная роль `vcs-modified`, светлый `vcs-deleted` — «themes.light: VcsDeleted on PanelBackground: 2.61 instead of 4.5» |
| Ограда Clippy | временный крейт `crates/builtin/zz_guard` с вызовами, `cargo clippy -p webcyclone-builtin-zz-guard -- -D warnings`; крейт удалён, `Cargo.lock` из копии | 10 ошибок `disallowed_methods` из 10, в том числе через типаж `BorrowAppContext`; на четырёх плагинах без GPUI — ни одного предупреждения |
| Тест политики ловит удаление запрета | строка `gpui::App::quit` убрана из `clippy.toml` на время прогона `policy disk` | «clippy.toml does not forbid gpui::App::quit»; файл возвращён |
| Справочник | `cargo nextest run -p webcyclone-app --test plugin_api guide stage3` | 5 тестов `guide` и 3 теста образцов проходят: 66 блоков кода дословно в образцах |
| Локальный CI | `sh scripts/ci.sh` (дважды: до последней правки сообщений тестов и перед коммитом `6568b69`) | `ci.sh: all steps passed` оба раза: 1591 тест прошёл, 8 пропущены; `cargo deny` чист (новых пакетов нет: у `rustix` добавлен признак `process`); сборки и Clippy без каждого встроенного плагина и без всех (AR-1) прошли. Перед коммитом отчёта — третий прогон, тот же итог |

Нестабильные тесты из записи backlog от 2026-11-30 (`lsp launched::nav1_…`, `project_switcher::ui9_…`) в моих прогонах не падали; причину не искал.

## Что не сделано и не проверено

- Стороны ядра служб из таблицы выше — их шаги (так велит задание).
- Page Up/Down, Home, End — станции нативных представлений (нужен код `ui` больше пары строк).
- `foreground-group` и режим терминала не проверены на псевдотерминале: его нет до шага 9.
- `system.open-url` с настоящим браузером не открывался (тест подменяет программу системы): машина владельца, окно браузера посреди работы. Поиск `/usr/bin/open` и отказ программе проекта — прежние тесты `system_programs`.
- Новые роли темы видны только в `ThemeRoles` и в тестах: рисуют их шаги 4, 8, 9 и станция представлений; снимков окна этот шаг не делал.

## Вопросы владельцу

Новых нет. Открытые вопросы `0050` форму контракта не меняют (первый раздел).
