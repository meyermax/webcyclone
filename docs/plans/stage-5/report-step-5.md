# Этап 5, шаг 5: действия и запреты

Дата: 2026-12-06. Ветка `s5-actions`, начата на `d30af27`. Требования: AG-3, AG-4, AG-5, AG-6, AG-1, SEC-1, SEC-2, PL-14, PL-15, REL-1, AR-1, AR-4, UI-1, QA-1, QA-2. Запись решения — `docs/decisions/0097-control-actions.md`. Нарушений правил запуска продукта не было: бинарник `webcyclone` запускался только тестами (`ctl` с `WEBCYCLONE_CONFIG_DIR` временного каталога), приложение целиком — ни разу.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок) | Нет |
| `crates/core/src/call/origin.rs`, `call.rs`, `call/running.rs`, `call/tables.rs` (через `asked_depth`) | `CallOrigin { depth, by_agent }` вместо глубины `u32`: `call_origin`, `with_call_origin`, `set_next_call_origin` вместо `call_depth`, `with_call_depth`, `set_next_call_depth`; `Starter::Agent`, `Calls::run_command_by_agent`; следующий источник берётся до проверки аргументов (раньше при ошибке аргументов оставался на потоке) |
| `crates/core/src/registry/{mod,plugin,check}.rs` | `Registry::set_agent_rule` (`AgentRule`), `PluginRecord::forget_person`; `third_party_plugin_id`, `third_party_plugin_name` — те же правила, что при регистрации (код вынесен, тексты ошибок те же) |
| `crates/core/src/commands.rs` | `CommandCatalog::run_by_agent` |
| `crates/core/src/settings/mod.rs` | `SettingsStore::check` (была закрытая `checked`) |
| `crates/core/src/keymap/{edit.rs (новый), store.rs, mod.rs}`, `syntax.rs` | Писатель `keymap.toml`: `NewBinding`, `KeymapStore::bind_written`, `unbind_written`; `SyntaxError::at` открыт |
| `crates/core/src/error.rs` | Код `keymap.unwritable-file` (231 → 232) |
| `crates/plugin_host/src/{instance.rs, lifecycle/lazy.rs, permissions/mod.rs}` | Источник вызова вместо глубины; отказы в вызове агента (раздел 3 записи) |
| `crates/ui/src/commands{.rs,/main_thread.rs}` | `run_for_agent`, `AgentRun` |
| `crates/control_api` | `policy`: `CLOSED` (54), `closed`, `may_execute`, `Facts`, `WHEN_UNSAVED`, `CLOSED_SETTINGS`, `may_change_setting`, `check_input`; сервер зовёт `check_input` после чтения входа; `Input::downcast_ref`; `CommandsExecuteInput::arguments`; модули текстов `commands::acting`, `keymap::refusals`, `plugins::acting`; `Plugin::of`; тексты `commands.execute`, `settings.set`, описание `closed`, объяснения `control.person-only` и `control.clipboard`; коды методов `settings.*` + `control.person-only`; запись шага 5 убрана из `NOT_YET`. Схемы, `API_VERSION` 0.2.0 и `methods.stamp` не менялись |
| `crates/app/Cargo.toml`, `Cargo.lock` | `futures-lite.workspace = true` (уже в дереве; новых пакетов нет) |
| `crates/app/src/application.rs` | Две строки: старт открывает репозиторий без создания; `ControlStartup::configuration` |
| `crates/app/src/control/{channel,commands,settings,keymap,acting}.rs`, `plugins/act.rs`, `plugins/act/template.rs` | Обработчики шага 5; создание репозитория с сервером |
| `crates/app/src/plugins_service.rs` | `summary` — `pub(crate)`; заморозка человеком отмечает `frozen/` «сохранено человеком» и до заморозки (гонка теста шага 6 под нагрузкой, раздел 9) |
| `crates/app/locales/en.toml` | Предметы изменений агента: `agent_changes.ran`, `set`, `reset`, `bound`, `unbound`, `created`, `froze`, `unfroze` |
| `crates/app/examples/control/main.rs` | Репозиторий конфигурации — с сервером, как в продукте |
| `crates/app/tests/{application/main.rs, control/main.rs}` | Модуль `control_actions`; два теста лиц |
| `docs/agent/methods.md` | Пересобран `sh scripts/update-plugin-api.sh`: 11 методов шага 5 |
| `docs/backlog.md` | Четыре строки в конце |
| `scripts/ci.sh`, `deny.toml`, `architecture.rs`, `third_party` | Не менялись |

## 2. Что сделано

0. Репозиторий конфигурации создаётся при запуске сервера канала (`create = !safe_mode`); старт приложения только открывает существующий.
1. Запреты — данные `policy` (54 закрытые команды с кодом, причиной и советом; ответы подтверждений; закрытие вкладки при несохранённом; 2 закрытые настройки); проверка в сервере для всех лиц, в обработчике и в ядре.
2. Вызывающий «агент» в ядре и хосте: в команде плагина, которую начал агент, — нет буфера обмена, секретов, диалогов, списков, ссылок, открытия файлов; запускаемое из неё — вызов агента.
3. `commands.list` (ключи, доступность в контексте окна, `closed`) и `commands.execute` (в ходе изменения репозитория).
4. `settings.list`, `settings.set`, `settings.reset` через службу ядра.
5. Писатель `keymap.toml` в ядре, `keymap.bind`, `keymap.unbind`, `notes`.
6. `plugins.create` из шаблона SDK в бинарнике.
7. `plugins.reload`, `plugins.freeze`, `plugins.unfreeze`.
8–10. Цепочка «создать → править → коммит → перезагрузка → откат», откат каждого вида, серия — одно уведомление, `--safe-mode`, мусор, истёкшие и отменённые вызовы, два проекта, покой, гонка.

## 3. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. Тесты приложения: `cargo nextest run -p webcyclone-app --test application -E 'test(/control_actions::|agent_changes::/)'` — 24 + 4 новых, все проходят (~40 с); лица: `cargo nextest run -p webcyclone-app --test control` — 11 из 11 и вспомогательный пропущенный (2 новых); `cargo test -p webcyclone-control-api --test policy` — 8 (4 новых); ядро `cargo test -p webcyclone-core --lib -- sandbox::ag5 keymap::edit` — 4 новых; `cargo test -p webcyclone-app --lib template` — 2 новых.

| Пункт или требование | Чем проверено | Итог |
| --- | --- | --- |
| П. 0: репозиторий с сервером; выключено — не создаётся, существующий читается; включение без перезапуска создаёт | `agent_changes::ag4_the_repository_is_made_when_the_control_api_starts`, `ag4_ag5_with_safe_mode_the_control_api_makes_no_repository`, `ag4_with_the_control_api_off_no_repository_is_made_and_turning_it_on_makes_it`, `ag4_with_the_control_api_off_a_repository_that_is_there_is_read` | Проходят. Что `run` больше не создаёт — **не проверено** запуском бинарника (тесты GPUI зовут `start`, не `run`); просмотр кода |
| П. 1, AG-5: строка на каждую команду ядра «только человек», сверка в обе стороны | `policy::ag5_every_command_only_a_person_runs_has_its_row_and_no_other_does` | Проходит |
| П. 1: каждая закрытая команда через три лица — один отказ, ничего не исполнено | `control::ag5_every_command_closed_to_an_agent_is_refused_on_every_face` (54 команды: сокет, `ctl`, мост MCP) | Проходит |
| П. 1: обработчик отказывает каждую закрытую и без сервера | `control_actions::ag5_the_handler_refuses_every_closed_command_before_it_runs` | Проходит |
| П. 1: ответы подтверждений, закрытие при несохранённом | `policy::ag5_the_answers_of_confirmations_and_closing_unsaved_documents_are_closed`, `control_actions::ag5_closing_a_tab_is_refused_while_a_document_is_not_saved` | Проходят |
| П. 1: закрытый ответ называет причину и совет | `policy::ag5_ag6_a_closed_command_says_why_and_what_to_do_instead` | Проходит |
| П. 2: вызов агента в ядре вниз по цепочке, человек забыт, правило агента | ядро `call::tests::sandbox::ag5_a_command_an_agent_starts_is_the_agents_down_its_chain` | Проходит |
| П. 2: плагин со всеми разрешениями в команде агента: буфер обмена, секреты, диалог, список, ссылка, файл, `editor.paste`, Find Action — отказы; фокус, вкладки, буфер обмена прежние | `control_actions::ag5_a_command_of_a_plugin_an_agent_runs_does_not_do_with_its_hands_what_is_closed` | Проходит |
| П. 2: человек нажал команду плагина, пока команда агента ждала, — отказы остаются | `control_actions::ag5_a_person_who_acts_meanwhile_does_not_make_the_agents_command_theirs` | Проходит |
| П. 3: `commands.list` — ключи, доступность по окну без перевода фокуса, `closed`, фильтр | `control_actions::ag2_ag5_commands_list_names_the_keys_the_availability_and_what_is_closed` | Проходит |
| П. 3: исполнение там, где человек; отказы `unknown`, `unavailable`, `invalid-arguments`; без коммита | `control_actions::ag3_ag6_a_command_runs_where_the_person_is_and_its_refusals_say_why` | Проходит |
| П. 3: команда пишет настройки — изменение агента с `change`, откат | `control_actions::ag3_ag4_a_command_that_writes_the_settings_is_a_change_that_rolls_back` | Проходит |
| П. 4: `settings.list` | `control_actions::ag2_settings_list_gives_the_values_their_layers_and_the_file` | Проходит |
| П. 4: set и reset — изменение каждое, ровно записанный текст, откат | `control_actions::ag3_ag4_a_setting_set_and_reset_is_a_change_each_and_rolls_back` | Проходит |
| П. 4: проверка до записи, закрытые настройки, целое как число, настройка стороннего плагина, длинный путь программы | `control_actions::ag5_ag6_a_setting_is_checked_before_anything_is_committed`, `policy::ag5_the_settings_only_a_person_changes_are_refused` | Проходят |
| П. 4: настройки проекта — файл проекта не пишется, значение проекта побеждает | `control_actions::ag3_a_value_of_the_project_wins_and_its_file_is_not_written` | Проходит |
| П. 5: писатель раскладки — остальное байт в байт, снятие с комментарием, `[[unbind]]`, файл с ошибками не трогается | ядро `keymap::edit::tests::*` (3) | Проходят |
| П. 5: bind/unbind — изменения, клавиши работают сразу, после отката — прежнее | `control_actions::ag3_ag4_keys_bound_and_taken_away_are_changes_and_roll_back` (нажатие клавиш в окне теста) | Проходит |
| П. 5: `notes` — конфликт и системная клавиша; отказы | `control_actions::ag3_ag6_notes_name_conflicts_and_refusals_say_why` | Проходит |
| П. 5, AG-5: клавиши к закрытой команде | `control_actions::ag5_keys_for_a_closed_command_are_only_keys_pressed_for_nothing_else` | Проходит |
| П. 6: шаблон в бинарнике = папка SDK | `control::plugins::act::template::tests::ag3_the_template_in_the_binary_is_the_one_of_the_sdk`, `ag3_a_new_plugin_has_its_id_and_its_name` | Проходят |
| П. 6: создание, регистрация без перезапуска, команда работает, ничего не выдано; отказы id, имени, `plugin.exists` | `control_actions::ag3_ag5_ag6_a_plugin_is_created_from_the_template_and_runs` | Проходит |
| П. 7: заморозка, разморозка, откаты; плагин проекта, встроенный, неизвестный, не замороженный | `control_actions::ag3_ag4_pl21_freeze_and_unfreeze_are_changes_and_roll_back` | Проходит |
| П. 7: ответ перезагрузки — ошибка нового кода с местом | `control_actions::ag3_ag6_a_reload_answers_the_error_of_the_new_code` | Проходит |
| П. 8, AG-5: создать → править → коммит → перезагрузка → команда → откат → команда исчезла; новое разрешение ждёт человека, метода ответа нет | `control_actions::ag3_ag4_ag5_an_agent_edits_its_plugin_commits_reloads_and_rolls_back` | Проходит |
| П. 9: откат каждого вида — настройка (set, reset), команда, клавиша (bind, unbind), плагин (create, freeze, unfreeze) | Тесты выше; серия — `ag4_ui1_a_series_of_changes_is_one_notification_and_undo_takes_all_back` | Проходят |
| П. 10: `--safe-mode` — все методы действия отказаны до исполнения; мусор и огромные параметры — до главного потока | `control::ag5_ag6_rel1_methods_that_act_refuse_safe_mode_and_garbage_before_the_main_thread` (сервер с обработчиками приложения и главным потоком, который ничего не исполняет) | Проходит |
| П. 10: истёкший и отменённый вызов не исполнен и ничего не записал | `ar4_a_command_whose_call_ended_before_its_turn_does_not_run`, `ar4_a_call_past_its_deadline_writes_nothing_in_any_method` | Проходят |
| П. 10: два проекта | `ag3_with_two_projects_a_command_runs_in_the_one_named` | Проходит |
| П. 10: покой после серии (урок `0066`) | `ar4_ag4_after_a_series_of_changes_nothing_wakes`: 1,5 с после серии — ни одного просмотра папок плагинов, коммита, уведомления | Проходит. Время процессора не мерено |
| П. 10: гонка двух вызовов | `rel1_two_creations_at_once_make_one_plugin` | Проходит |
| П. 10: тесты через три лица на основе шага 4 | — | **Не сделано**: шага 4 нет в `main` (последний `git merge main` — «Already up to date», `main` = `d30af27`, записи `0096` нет). Сделано то, что задание велит до него: обработчики без сокета (как шаг 6) и образец канала `TestServer` / сервер с обработчиками приложения |
| QA-1 | `sh scripts/ci.sh` | Раздел 12 |

## 4. Запреты и их тесты

| Запрет | Где | Тест |
| --- | --- | --- |
| 18 команд «только человек» (`control.person-only`) | `policy::CLOSED`, сервер, обработчик, правило агента в ядре | `policy::ag5_every_command_only_a_person_runs_…`, `control::ag5_every_command_closed_to_an_agent_is_refused_on_every_face`, `control_actions::ag5_the_handler_refuses_every_closed_command_…` |
| 5 команд буфера обмена (`control.clipboard`) | то же | те же; `ag5_ag6_a_closed_command_says_why_…` |
| 31 команда окна человека (`dialogs.not-asked`) | то же | те же |
| Ответы подтверждений (`commands.confirmation-only`) | `policy::closed` (факт), ядро всем | `policy::ag5_the_answers_of_confirmations_…` |
| Закрытие вкладки при несохранённом | `policy::WHEN_UNSAVED` | `control_actions::ag5_closing_a_tab_is_refused_…` |
| 2 настройки (`control.person-only`) | `policy::CLOSED_SETTINGS`, сервер, обработчик | `policy::ag5_the_settings_only_a_person_changes_are_refused`, `control::ag5_ag6_rel1_…_garbage_…`, `control_actions::ag5_ag6_a_setting_is_checked_…` |
| Клавиши к закрытой команде | `control/keymap.rs` | `control_actions::ag5_keys_for_a_closed_command_…` |
| Плагин в вызове агента: буфер обмена, секреты, диалоги, списки, ссылки, файлы, закрытые команды | хост (`Caller::closed_to_agents`), ядро (`set_agent_rule`) | `ag5_a_command_of_a_plugin_an_agent_runs_…`, `ag5_a_person_who_acts_meanwhile_…`, ядро `ag5_a_command_an_agent_starts_…` |
| `--safe-mode` — все методы действия | `policy::allow` (шаг 2) | `control::ag5_ag6_rel1_methods_that_act_refuse_safe_mode_…` |
| Метода выдачи, доверия, включения, ответа нет | таблица (шаг 2) | `ag3_ag4_ag5_an_agent_edits_its_plugin_…` перебирает методы приложения |

Таблица «служба контракта → вызов агента» — запись `0097`, раздел 3: `commands.execute` — запускаемое тоже агента (закрытое — отказ); `clipboard.*` — `control.clipboard`; `secrets.*` — `control.person-only`; `dialogs.*`, `pick-lists.show`, `system.open-url`, `editor.open-file` — `dialogs.not-asked`; `tool-windows.show/toggle` — без фокуса (граница — человек трогал плагин во время вызова); остальное — как обычно по разрешениям; встроенным-только — как всегда.

## 5. Обходы: чем пробовал → итог

| Чем пробовал | Итог |
| --- | --- |
| `commands.execute` каждой команды «только человек», буфера обмена, окон человека — через сокет, `ctl`, MCP | Отказ кодом таблицы на всех лицах до обработчика (тест) |
| Тот же вызов в обход сервера (обработчик напрямую) | Отказ обработчиком (тест) |
| Ответ подтверждения по id (`*-confirmed`) | `commands.confirmation-only` (ядро — всем, `policy` — агенту) |
| Команда стороннего плагина с выданными буфером обмена, секретами, сетью, `commands` | Отказы `control.clipboard`, `control.person-only`, `dialogs.not-asked` (тест) |
| Плагин в вызове агента запускает `editor.paste`, `ui.find-action`, `editor.open-file` | Отказ правилом агента в ядре / `dialogs.not-asked` (тест) |
| Человек нажимает команду того же плагина во время вызова агента (окно «человек ждёт») | Отказы остаются: признак идёт с вызовом (тест) |
| `settings.set` / `reset` закрытых настроек, в том числе прямым запросом к серверу | `control.person-only` (тесты) |
| `settings.set` неописанного ключа (свой ключ в файле) | `settings.unknown`; запись файла руками — граница `0089` |
| `keymap.bind` закрытой команды на `e`, `shift-e`, `alt-e`, клавиши другой команды, системные | `keymap.invalid-keys` (тест). Найдено и закрыто этим шагом: без правила человек выполнил бы закрытое, нажимая клавишу для другого |
| `keymap.bind` закрытой команды на свободные Cmd/Ctrl-клавиши | Записано: нажимает человек, это его команда; агент её по-прежнему не исполняет (тест) |
| Плагин агента с `[[key-binding]]` на чужую или закрытую команду | Не регистрируется (`contribution.foreign-command`, тест этапа 4 `pl14_ag5_a_plugin_puts_no_command_of_another_behind_its_buttons`) |
| Правка `plugin.toml` с новым разрешением + `changes.commit` + `plugins.reload` | Ничего не выдано: работавший — `asking`, новый — `waits-for-permissions` (тест) |
| `changes.commit` файла ответов о разрешениях | `changes.not-configuration` (тест шага 6) |
| Метод, который выдаёт, доверяет, включает, отвечает | Его нет ни на одном лице (тест перебирает методы; `policy::table_problems` шага 2) |
| Две одинаковые операции одновременно | Очередь репозитория упорядочивает; второе создание — `plugin.exists` (тест) |
| Мусор и огромные параметры | `control.invalid-params` / `control.too-large` до главного потока (тест) |
| Запись файла ответов о разрешениях, `.git`, каталога данных рукой агента | **Граница `0089`**, не закрыто: агент — тот же пользователь |

## 6. Закрытые настройки

Пройдены все 16 описанных настроек ядра и встроенных плагинов (дамп реестра работающего приложения временным тестом; тест удалён): `ui.theme`, `ui.double-tap-interval`, `editor.autosave`, `editor.complete-while-typing`, `editor.format-on-save`, `editor.inheritance-marks`, `app.reopen-projects`, `app.control-api`, `lsp.node`, `git.path`, `terminal.shell-path`, `terminal.shell-arguments`, `terminal.font-family`, `terminal.font-size`, `terminal.option-as-meta`, `terminal.programs-write-the-clipboard`. Закрыты (`policy::CLOSED_SETTINGS`): `app.control-api`, `terminal.programs-write-the-clipboard`. Пути программ — открыты по допущению (вопрос 3 отчёта шага 2). Настройки сторонних плагинов — их собственные, ничего не выдают: открыты.

## 7. Новые тесты и возврат ошибки

Каждая ошибка возвращена сценарием в scratchpad (`batch.py`): копия файла, правка, прогон теста, восстановление копией с новым временем изменения.

| № | Возвращённая ошибка | Тест | Что сказал |
| --- | --- | --- | --- |
| 1 | Сервер канала не создаёт репозиторий | `ag4_the_repository_is_made_when_the_control_api_starts`, `…_off_no_repository_is_made_and_turning_it_on…` | «the server made the repository: {"changes":[]}» |
| 2 | Создание и в `--safe-mode` | `ag4_ag5_with_safe_mode_…` | `left: {"changes":[{"kind":"initial",…}]}` |
| 3 | Сервер не зовёт `check_input` | `control::ag5_every_command_closed_…_on_every_face` | `app.plugin-permissions: {"result":{"command":"app.plugin-permissions",…}}` |
| 4 | Строка `app.redo-agent-changes` пропала | `policy::ag5_every_command_only_a_person_runs_…` | «app.redo-agent-changes is only a person's in the core and has no row in policy::CLOSED» |
| 5 | Закрытые настройки не проверяются | `policy::ag5_the_settings_only_a_person_changes_are_refused` | `unwrap_err()` на `Ok` (сообщение после переписано: «… is only a person's and an agent may change it») |
| 6 | Ответы подтверждений не закрыты | `policy::ag5_the_answers_of_confirmations_…` | то же (переписано: «an agent may run the answer of a confirmation») |
| 7 | Закрытие при несохранённом не закрыто | `ag5_closing_a_tab_is_refused_…` | `unwrap_err()` на `Ok`: `{"command":"editor.close-tab",…}` |
| 8 | `Starter::Agent` не ставит `by_agent` | ядро `ag5_a_command_an_agent_starts_…` | `left == right` (источники вызовов) |
| 9 | Агент не забывает «человек ждёт» | то же | «an agent started it: nobody waits» |
| 10 | Правило агента не применяется | то же | `left == right` (`Err("control.person-only")` против `Ok`) |
| 11 | Буфер обмена не закрыт в вызове агента | `ag5_a_command_of_a_plugin_an_agent_runs_…` | `left == right`: «read ok» вместо «read control.clipboard» |
| 12 | Секреты не закрыты в вызове агента | то же | `left == right`: «secret …» |
| 13 | Диалог отказан только потому, что человек не ждёт | `ag5_a_person_who_acts_meanwhile_…` | `left == right`: «ask ok» |
| 14 | Открытие файла не закрыто агенту | то же | `left == right`: «open ok» |
| 15 | Запускаемое из вызова агента — не агента | `ag5_a_command_of_a_plugin_an_agent_runs_…` | `left == right`: «paste ok» |
| 16 | Обработчик не спрашивает `may_execute` | `ag5_the_handler_refuses_every_closed_command_…` | «app.plugin-permissions ran» |
| 17 | Истёкший вызов исполняет команду | `ar4_a_command_whose_call_ended_…` | `unwrap_err()` на `Ok`: `{"command":"ui.select-theme",…,"change":…}` |
| 18 | `available` всегда `true` | `ag2_ag5_commands_list_names_…` | «no editor has the focus» |
| 19 | Коммит без записанного командой | `ag3_ag4_a_command_that_writes_the_settings_…` | `expect("a change")` |
| 20 | Значение не проверяется до очереди (проверяет только `set_written` в ходе изменения) | `ag5_ag6_a_setting_is_checked_before_anything_is_committed` | «nothing was committed»: правка человека ушла коммитом `found` |
| 21 | Обработчик не спрашивает закрытые настройки (сервер спрашивает) | то же | «app.control-api was set by an agent» |
| 22 | Целое не становится числом | то же | `settings.wrong-kind` у `terminal.font-size` |
| 23 | Сверка текста после правки раскладки (`same`) снята | — | **Не поймана**: защитная проверка; для правильного файла добавление в конец и вырезание раздела других расхождений не дают, а неправильный отказан раньше (`read_whole`). Слой оставлен на непредвиденную раскладку |
| 24 | Комментарий над вынутой записью остаётся | ядро `keymap::edit::…keys_are_taken_away…` | `left == right` (текст файла) |
| 25 | Правило клавиш закрытой команды снято | `ag5_keys_for_a_closed_command_…` | `unwrap_err()` на `Ok`: `e` привязана к `app.trust-project`, `notes`: «takes the keys from typing» — обход, который правило закрывает |
| 26 | `notes` без системных клавиш | `ag3_ag6_notes_name_conflicts_…` | ответ без `HideApplication` |
| 27 | Раскладка не берёт записанное сразу | `ag3_ag4_keys_bound_and_taken_away_…` | `keys` без новой привязки |
| 28 | Создание поверх папки, что появилась (`create_dir_all`) | `rel1_two_creations_at_once_make_one_plugin` | `[Ok(()), Ok(())]` |
| 29 | Имя плагина не проверяется | `ag3_ag5_ag6_a_plugin_is_created_…` | `unwrap_err()` на `Ok` (`acme.other` создан) |
| 30 | Заморозка плагина проекта не отказана | `ag3_ag4_pl21_freeze_and_unfreeze_…` | `plugin.freeze-failed` вместо `control.project-plugin` |
| 31 | Разморозка не называет удалённое | то же | в истории нет «unfroze» |
| 32 | Перезагрузка не ждёт новой версии | `ag3_ag6_a_reload_answers_the_error_…` | ответ `running` без ошибки |
| 33 | В папке шаблона SDK новый файл (`README.md`), которого нет в бинарнике | `ag3_the_template_in_the_binary_is_the_one_of_the_sdk` | «plugin-sdk/template and the template of plugins.create differ: add the file to FILES» (удаление строки из `FILES` не собирается: длина массива) |
| 34 | Несохранённое не видно | `ag5_closing_a_tab_is_refused_…` | `unwrap_err()` на `Ok` |
| 35 | Сервер не спрашивает закрытые настройки | `control::ag5_ag6_rel1_…_garbage_…` | `app.quitting` вместо `control.person-only` |

Поймано 34 из 35; № 23 — защитный слой, объяснено в строке. Первые проверки показали ещё четыре выжившие (№ 13, 14 в первом виде и № 20, 21): диалог и фокус отказывались двумя слоями сразу («человек ждёт» с учётом агента и явный отказ агенту), и снятие любого одного ничего не меняло. Проверки переделаны в один слой с собственными словами (`Caller::closed_to_agents`), добавлен тест «человек действует во время вызова агента» — обе пойманы. № 20, 21: проверку настроек делают и сервер, и обработчик, а значение — и обработчик до очереди, и служба в ходе изменения; тест дополнен вызовом обработчика без сервера и правкой человека на диске (отказ после хода очереди закоммитил бы её) — обе пойманы. Мутация № 11 в первом виде не собиралась — переписана; № 5, 6 сначала говорили «`unwrap_err()` на `Ok`» — сообщения тестов переписаны («app.control-api is only a person's and an agent may change it», «an agent may run the answer of a confirmation»).

## 8. Что нужно шагам 9 и 10

| Шаг | Что |
| --- | --- |
| 9 (документация) | Агенту без исходников нужно знать: id плагина — `<автор>.<имя>`, первая часть не имя продукта (`plugin.reserved-id`); `plugins.create` → файлы в `folder` ответа → правка → `changes.commit {plugin}` → `plugins.reload` (ответ `failed` с `error.source` — что чинить); команда шаблона — `<id>.hello`, её вызов — `commands.execute`; разрешения просит `[permissions]` в `plugin.toml`, выдаёт только человек, агент видит `asking`/`waits-for-permissions`; клавиши — `keymap.bind` (команда из `commands.list` с `action`), к закрытой команде — только Cmd/Ctrl и свободные; настройка — `settings.list` (ключ, вид, выбор) → `settings.set`; закрытые команды и что вместо них — `closed` в `commands.list` и `fix` отказа; любое изменение откатывается `changes.rollback` по `change` ответа. Страницы: «команды, закрытые агенту» из `policy::CLOSED` (данные — строка, причина, совет), «закрытые настройки» из `CLOSED_SETTINGS` |
| 10 (приёмка) | Пример `control` создаёт репозиторий с сервером, как продукт; агенту приёмки нужен системный `git` (иначе все действия — `changes.no-git`); три лица для методов шага 5 — после слияния шага 4 (`0096`); независимая проверка обходов — таблица раздела 4 как отправная точка; пересборка `/Applications/WebCyclone.app` после шага 5 — по плану |

## 9. Зависимости и `cargo deny`

Новых пакетов нет: приложению добавлен `futures-lite` 2.6 (уже в дереве, Apache-2.0 OR MIT). `cargo deny --locked check` — раздел 12.

## 10. Что не сделано и не проверено

- **Тесты через три лица на основе шага 4 — не сделаны**: шага 4 нет в `main`. Лица проверены образцом канала (`TestServer`) и сервером с обработчиками приложения без главного потока; сами методы — обработчиками без сокета.
- **Не проверено**: что `run` продукта больше не создаёт репозиторий при старте (тесты GPUI зовут `start`); настоящее окно (уведомления — данные хранилища уведомлений); окно терминала у `terminals.run` плагина в вызове агента не берёт фокус; цена `commands.execute` через репозиторий не мерена; время процессора в покое не мерено (покой проверен счётчиками).
- Граница: команда, запускающая другую без ожидания (`themes.toggle`), — запись второй может стать «найденной» (backlog).
- Граница: фокус окна плагина в вызове агента, если человек трогал этот плагин во время вызова.
- Флаки под нагрузкой (рядом станции): `agent_changes::ag4_a_freeze_of_the_person_is_theirs` (шаг 6) падал в `ci.sh` — гонка: статус «заморожен» виден раньше, чем служба отметила `frozen/` человеку; исправлено отметкой и до заморозки (`plugins_service.rs`), 15 из 15 тестов `agent_changes`. Ещё три, отдельно проходят: `rel1_a_thousand_connections_…`, `pl16_rel1_a_chain_does_not_start_again_…`, `sec1_pl12_a_program_of_a_plugin_runs_directly_…` — строка в backlog.

## 11. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Каждая команда агента исполняется в ходе изменения репозитория (без `git` — отказ, цена — операция `git` на команду) | Принять: иначе запись настроек командой нельзя честно отличить от правки человека |
| 2. Клавиши к закрытой агенту команде — только Cmd/Ctrl в каждом нажатии, свободные, не системные | Принять: иначе агент заставляет человека выполнить закрытое |
| 3. Закрыты агенту настройки `app.control-api` и `terminal.programs-write-the-clipboard`; пути программ открыты (вопрос 3 отчёта шага 2) | Принять |
| 4. Окна человека (палитры, поиск, выход, Settings, диалоги git) агенту закрыты с советом; закрытие вкладки — без окна, когда нечего сохранять | Принять |
| 5. Новое разрешение работающего плагина: он работает с прежним выданным, человек спрошен, агент видит `asking: true` (состояние не `waits-for-permissions`) | Принять: это поведение `0078`; ничего не выдано |

## 12. CI

`git merge main` — «Already up to date» (`main` = `d30af27`: шагов 4 и 8 в нём нет, записи `0096` нет). `sh scripts/ci.sh` из корня:

| Прогон | Итог |
| --- | --- |
| 1 (перед коммитом пункта 0) | Упал `agent_changes::ag4_a_freeze_of_the_person_is_theirs` (шаг 6) под нагрузкой: гонка теста и службы Plugins — исправлено (раздел 10); отдельно — 3 из 3 и 15 из 15 тестов `agent_changes` |
| 2 | Шаг «tests» не собрался: `Operation not permitted` при чтении `.d` и копировании примеров в `target` (агенты защиты, `0046`) при 6,3 ГиБ свободного места на диске; `cargo clean -p webcyclone-app` своей рабочей копии вернул 22,7 ГиБ (своё; чужие каталоги не трогал) |
| 3 | **Все шаги прошли: 2831 тест, 15 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; модули преобразователя, движка и грамматик — из своих исходников; сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли. Загрузка 7–27 |

Между прогонами — целевые прогоны после каждого коммита (`cargo nextest run` по пакетам и фильтрам, clippy рабочего пространства). Процессов станции после работы нет: `ps` по пути рабочей копии — только чужие станции (`s5-reading`, `s5-replay`).
