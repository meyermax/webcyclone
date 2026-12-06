# Этап 5, шаг 6: репозиторий конфигурации и откат

Дата: 2026-12-06. Ветка `s5-repository`, начата на `4f50433`. Требования: AG-3, AG-4, AG-5, AG-6, SEC-2, REL-1, AR-1, AR-4, UI-1, QA-1, QA-2. Запись решения — `docs/decisions/0094-configuration-repository.md`. Машина: M4 Pro, macOS 26.2, `git` 2.50.1, загрузка во время замеров и прогонов — 15–25 (рядом станции).

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок) | Нет |
| `crates/core/src/settings/mod.rs` | `SettingsStore::set_written` и `reset_written` — то же, что `set`/`reset`, но вызов отвечает текстом, который служба записала (`None` — файл не менялся); `hear_user_writes` (тип `HearWrites`) — слушатель записей файла пользователя через `set`/`reset` (окно Settings, команды), не через `set_written`. `Shared::write` возвращает записанный текст; проверки `set` вынесены в `checked` |
| `crates/core/src/settings/tests.rs` | Два теста (раздел 4) |
| `crates/core/src/permissions.rs` | `PERSON_ONLY_COMMANDS` 13 → 16: `app.roll-back-agent-change`, `app.undo-agent-changes`, `app.redo-agent-changes` (откат от имени человека) |
| `crates/editor` | `connect_saves` и тип `SavedFile`: после удачной записи документа редактор называет его путь тому, кого подключило приложение (`ForWindow`, `Services`, `Document::saved`) |
| `crates/control_api` | Зависимость от `config_repository`; в `methods/changes.rs` — чтение входа (`ChangesCommitInput::read`, `ChangesRollbackInput::target`, `ChangesListInput::count`), `Change::of`, `rfc3339`; запись шага 6 убрана из `NOT_YET`. Схемы и `API_VERSION` не менялись, `methods.stamp` тот же; изменён текст `changes.commit` (описания в форму не входят) |
| `Cargo.toml` корня | Член `crates/config_repository` и зависимость рабочего пространства — две строки |
| `Cargo.lock` | Пакет `webcyclone-config-repository` и строки зависимостей; новых сторонних пакетов нет |
| `crates/app/Cargo.toml` | Одна строка зависимости |
| `crates/app/src/application.rs` | Пять строк: запуск очереди в `run`, `connect_saves`, `hear_user_writes`, `tell_saves` окна Plugins, команды окна |
| `crates/app/tests/policy/architecture.rs` | `CONFIG_REPOSITORY => Only(&[CORE])`, `CONTROL_API` получает его |
| `crates/app/tests/application/{scenario,keymap,startup,main}.rs` | Три имени в `ways!` (502 пары), четыре строки `WITHOUT_SHORTCUT`, четыре названия действий ядра, модуль тестов |
| `docs/agent/methods.md` | Пересобран `sh scripts/update-plugin-api.sh`: методы `changes.*` |
| `docs/backlog.md` | Две строки в конце |
| `scripts/ci.sh`, `deny.toml` | Не менялись |

Новое: `crates/config_repository/` (крейт, тесты в `src/tests`, пример `examples/measure.rs`), `crates/app/src/agent_changes.rs`, обработчики `crates/app/src/control/changes.rs`, `crates/app/tests/application/agent_changes.rs`, строки `crates/app/locales/en.toml`, запись решения, этот отчёт.

## 2. Что сделано

1. **Крейт `config_repository`** (только `core`): из пробы — поиск `git` без заглушки, пустое окружение и настройки в командной строке, правило «что конфигурация», пометки сообщения, замок между процессами, пределы времени и размера; ошибки — `ApiError` с кодами `changes.*`. Новое: очередь `Changes` на одном потоке (порядок прихода, ушедший вызывающий — не начато, паника — ошибка), `git.path` из настроек, место каталога git одним решением (`Layout::of`), чтение истории по диапазону, откат нескольких — одним коммитом, `since` с откатами агентов, цель `Changes` для «Redo», список «сохранено человеком» (файлы и папки). Швы — только `cfg(test)`.
2. **Правило отката** — раздел 4 отчёта пробы целиком, кто что откатывает — как в пробе (запись решения, раздел 3).
3. **Каталог git** — `<данные>/configuration.git`; создаётся в фоне `agent_changes::start(paths, create, cx)`; пока сервера шага 3 нет, его зовёт `run` (в `--safe-mode` — без создания).
4. **Интерфейс для шага 5** — `agent_changes::change(cx, call, method, subject, declared, write)`; показан на службе настроек ядра (`set_written`) в крейте и в приложении, на создании плагина и на заморозке хоста.
5. **Методы** `changes.list`, `changes.commit`, `changes.rollback` — обработчики `Long`, вся работа в очереди.
6. **Сохранения**: редактор (`connect_saves`), запись настроек человеком (`hear_user_writes`), заморозка и разморозка в окне Plugins.
7. **Что видит человек**: уведомление с Undo и Show Changes, серия — одно уведомление, Rolled back с Redo, Find Action «Roll Back Last Agent Change» и ещё три команды кнопок, одно уведомление о неработающем репозитории после попытки агента.
8. **Жизнь плагина после отката** — хосту сообщаются записанные пути папок плагинов (`ProcessPlugins::saw`); тесты 6a–6d.
9. **Тесты** — раздел 4.

## 3. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. `cargo test -p webcyclone-config-repository` — 87 тестов и 2 дочерних, ~11 с; тесты приложения — `cargo nextest run -p webcyclone-app --test application -E 'test(/^agent_changes::/)'` — 11 тестов, ~35 с, и один в библиотеке (`--lib agent_changes::tests`).

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: крейт, `git` без заглушки, изоляция | 68 тестов пробы перенесены как есть (`src/tests/{attribution,directory,rollback,broken,isolation,find}.rs`, `rules`, `message`); 16 тестов изоляции каждый раз прогоняют случай без своей защиты и видят вред | Проходят |
| П. 1, AR-1: зависимость только от `core` | `policy architecture::ar1_ar3_our_crates_depend_on_each_other_only_as_the_architecture_allows` | Проходит |
| П. 1, AR-4: очередь, ничто не на главном потоке | `tests::queue::ar4_ag4_the_operations_run_in_the_order_they_were_asked`, `ar4_an_operation_whose_caller_is_gone_does_not_start`, `rel1_an_operation_that_panics_answers_and_the_queue_goes_on`, `ar4_callers_on_many_threads_share_one_queue` | Проходят |
| П. 1: швы только для тестов | `#[cfg(test)]` у `Git::skipping`, `inheriting_the_environment`, `Repository::before_writing`, `commits_read`; сборка `cargo build -p webcyclone-config-repository` без них | Просмотр кода, сборка |
| П. 2: правило отката | Тесты пробы `attribution` (12), `rollback` (14); новые `person.rs` (9) | Проходят |
| П. 3: место каталога git одним решением | `Layout::of` — единственное место; `tests::directory::*` (обе раскладки), тест приложения `ar4_ag4_…` в обеих | Проходят |
| П. 4: `change` на службе настроек ядра без сокета | `tests::settings::ag3_ag4_a_setting_changed_by_the_service_of_the_core_is_a_commit_and_rolls_back`, `ag4_a_write_of_a_person_right_after_the_service_is_not_the_agents`; в приложении `agent_changes::ag3_ag4_ui1_…`; ядро — `settings::tests::ag4_a_change_says_the_text_it_wrote` | Проходят |
| П. 4: путь-ссылка наружу — отказ до записи; запись вне объявленного | `tests::directory::ag4_ag6_a_symbolic_link_out_of_the_directory_is_refused`; `tests::person::ag4_ag5_a_method_that_writes_beyond_what_it_declared_is_refused` | Проходят |
| П. 5: методы через обработчики | `agent_changes::ag4_ag6_the_methods_of_the_repository_answer_through_their_handlers` (вызов `control::handlers()` как сервер, без сокета; отказы входа) | Проходит |
| П. 5: список — последние N, откат — `<цель>..HEAD` | `tests::history::rel1_ag4_an_operation_reads_only_the_history_it_needs`: на 250 коммитах список 20 читает 20, откат последнего ≤ 100, откат по идентификатору — 7, `since` — 11 | Проходит |
| П. 6: сохранения редактора | `agent_changes::ag4_a_file_of_the_settings_saved_in_the_editor_is_the_persons` (каталог настроек открыт проектом, сохранение в редакторе, ответ `found`); `tests::person::ag4_a_save_named_through_a_link_to_the_settings_is_the_persons`, `…_outside_of_the_configuration_is_left_alone`, `…_counts_until_the_next_operation`, `ag4_ag6_the_commit_names_the_files…`, `ag4_a_folder_written_for_a_person_is_theirs` | Проходят |
| П. 6, класс: настройки и заморозка человеком | `agent_changes::ag4_a_setting_the_person_changed_is_theirs`, `ag4_a_freeze_of_the_person_is_theirs`; ядро `settings::tests::ag4_a_write_of_the_user_file_that_is_not_an_agents_is_told` | Проходят |
| П. 7, UI-1: уведомления, серия, Undo, Redo, Show | `agent_changes::ag3_ag4_ui1_changes_of_an_agent_are_one_notification_and_undo_rolls_them_back` | Проходит |
| П. 7: без репозитория команды отвечают | `agent_changes::ui1_without_a_repository_the_commands_say_there_is_nothing_to_do` | Проходит |
| П. 7: репозиторий не работает — одно уведомление после попытки агента; нет `git` — отказ с советом, чтение работает | `agent_changes::ag6_ui1_a_repository_that_does_not_work_is_told_once_after_an_agent_tried`; `tests::search::ag6_a_git_path_that_is_not_git_is_a_refusal_and_nothing_is_made`, `sec2_the_git_of_git_path_runs_and_a_new_one_is_taken`; пробы `find::ag6_no_git_is_a_refusal_with_advice` | Проходят |
| П. 7: новая команда Find Action в сценарии, раскладке, старте | `cargo nextest run -p webcyclone-app --test application -E 'test(/^scenario::\|^startup::\|^keymap::\|^find_action::/)'` | 120 из 120 |
| П. 7, AG-5: команды отката — только человеку | `agent_changes::tests::ag5_the_commands_that_roll_back_as_the_person_are_the_persons_only` (приложение); песочница ядра и хоста перебирают весь список | Проходят |
| П. 8: жизнь плагина после отката (6a–6d) | `agent_changes::ag4_a_plugin_created_by_an_agent_and_rolled_back_is_gone`, `ag4_pl21_a_freeze_rolled_back_is_a_draft_again`, `ag4_ag5_a_rollback_of_plugin_toml_gives_nothing_a_person_did_not` | Проходят |
| П. 9, урок `0066`: коммит и `git status` не будят наблюдателей; покой после ста коммитов | `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests`: настоящий наблюдатель папки плагинов и опрос настроек; 100 `git status` и 100 коммитов — 0 просмотров папок и 0 чтений настроек, покой 3 с — 0 и 0, процессор меньше 60 мс; в конце правка файла плагина и настроек видна (наблюдатели живы); обе раскладки | Проходит, ~23 с |
| П. 9: ничего о владельце в коммитах | Пробы `isolation::ag4_the_name_of_the_configuration_is_not_the_author`, `sec2_ag4_the_environment_of_the_person_reaches_no_git` | Проходят |
| П. 9: ответы о разрешениях и данные — никогда в коммите | Проба `attribution::ag4_ag5_the_data_of_the_application_is_in_no_commit`; приложение: `changes.commit {paths: ["plugin-permissions.toml"]}` — `changes.not-configuration`, файл ответов после 6c/6d не тронут | Проходят |
| Известная граница | Проба `attribution::ag4_a_person_editing_the_same_file_of_the_scope_outside_of_webcyclone_is_not_seen`; текст `changes.commit` в справочнике | Проходит |
| QA-1 | `sh scripts/ci.sh` | Раздел 9 |

## 4. Новые тесты и возврат ошибки

Сценарий `mutate.py` в scratchpad: правка кода, прогон одного теста, восстановление копией с новым временем файла. Тесты пробы проверены возвратами ошибки в пробе (25 возвратов, раздел 8 её отчёта); 16 тестов изоляции проверяют себя при каждом прогоне.

Пойманы все 39: 19 новых тестов крейта (по одному возврату на каждый), 2 ядра, 12 приложения (каждый со своей пересборкой приложения) и 6 возвратов пробы на коде продукта — перенос сохранил силу её тестов. Строка 40 — что сказал сценарий этапа 1 о новых командах до правки списков. Две мутации сначала были неверными, не тесты: «поток на операцию» оставляла мьютекс и замок между процессами, которые и упорядочивают (тест многих вызывающих ловит только потерю всякого порядка — так мутация и сделана); «ссылка не разрешается» оставляла разрешение родителя в `or_else`. Одна попытка не собралась (ссылка на локальную переменную) — переделана, в счёт не шла.

| № | Возвращённая ошибка | Тест | Что сказал |
| --- | --- | --- | --- |
| 1 | Очередь исполняет набранное в обратном порядке | `queue::ar4_ag4_the_operations_run_in_the_order_they_were_asked` | `left: ["k11", "k10", …]` |
| 2 | Операция ушедшего вызывающего начинается | `queue::ar4_an_operation_whose_caller_is_gone_does_not_start` | «the write of a caller that left ran» |
| 3 | Паника операции убивает очередь | `queue::rel1_an_operation_that_panics_answers_and_the_queue_goes_on` | «the queue answers again» |
| 4 | Никакого порядка: поток на операцию, без мьютекса и замка | `queue::ar4_callers_on_many_threads_share_one_queue` | `changes.git-failed … could not lock config file` |
| 5 | Последнее изменение читает всю историю | `history::rel1_ag4_an_operation_reads_only_the_history_it_needs` | «the last change read 250 commits» |
| 6 | Сохранение через ссылку на каталог настроек не узнаётся | `person::ag4_a_save_named_through_a_link_to_the_settings_is_the_persons` | `unwrap_err()` на `Ok` с `main.ts` в коммите агента |
| 7 | Сохранения не-конфигурации считаются, и любое сохранение делает область чужой | `person::ag4_a_save_outside_of_the_configuration_is_left_alone` | `changes.nothing … committed as found edits` |
| 8 | Список сохранений не опустошается | `person::ag4_a_save_of_a_person_counts_until_the_next_operation` | `changes.nothing` на следующей правке агента |
| 9 | Ответ не называет сохранённое человеком | `person::ag4_ag6_the_commit_names_the_files…` | `left: [] right: ["plugins/acme.mine/README.md"]` |
| 10 | Изменение и его откат после отметки не гасят друг друга | `person::ag4_a_change_and_its_rollback_after_a_mark_cancel_each_other` | `unwrap_err()` на `Ok`: «Roll back 2 changes» |
| 11 | `since` берёт только изменения вида `agent` (как проба) | `person::ag4_undo_since_a_mark_brings_back…` | откат одного вместо двух |
| 12 | Агент откатывает откат человека | `person::ag4_ag5_a_person_rolls_back_their_rollback` | `unwrap_err()` на `Ok` |
| 13 | Записанное вне объявленного коммитится | `person::ag4_ag5_a_method_that_writes_beyond_what_it_declared_is_refused` | `paths: ["settings.toml", "keymap.toml"]` |
| 14 | Сохранённая папка — не префикс | `person::ag4_a_folder_written_for_a_person_is_theirs` | `frozen/…` в коммите агента |
| 15 | `git.path` не читается | `search::ag6_a_git_path_that_is_not_git…` | `unwrap_err()` на `Ok(())` |
| 16 | Новое значение `git.path` не берётся | `search::sec2_the_git_of_git_path_runs…` | журнал второго `git` не появился |
| 17 | Служба настроек не говорит, что записала | `settings::ag3_ag4_a_setting_changed_by_the_service…` | `expect("a commit")` |
| 18 | Коммит метода — файл с диска, а не байты записи | `settings::ag4_a_write_of_a_person_right_after_the_service…` | «# the person» в коммите агента |
| 19 | Код теста не равен коду ядра | `codes::ag6_the_codes_of_the_tests_are_the_ones_of_the_core` | `"changes.locked"` ≠ `"changes.busy"` |
| 20 | `set_written` отвечает `None` | ядро `settings::tests::ag4_a_change_says_the_text_it_wrote` | `Ok(None)` ≠ `Ok(Some(…))` |
| 21 | Слушатель слышит и запись агента | ядро `settings::tests::ag4_a_write_of_the_user_file…` | три пути вместо двух |
| 22 | Каждое изменение — новое уведомление | `agent_changes::ag3_ag4_ui1_…` | «not done in time: the series» |
| 23 | Ответ отката не называет плагины | `agent_changes::ag4_ag6_the_methods…` | `left: [] right: ["acme.hello"]` |
| 24 | Без репозитория команда молчит | `agent_changes::ui1_without_a_repository…` | уведомления нет |
| 25 | О неработающем репозитории говорится и после команды человека | `agent_changes::ag6_ui1_…` | `notification(…CONFIGURATION_REPOSITORY).is_none()` |
| 26 | Редактор не сообщает о сохранении | `agent_changes::ag4_a_file_of_the_settings_saved_in_the_editor…` | `main.ts` в `paths`, `found` пуст |
| 27 | Хосту не сообщается записанное | `agent_changes::ag4_a_plugin_created_by_an_agent…` | «not done in time: acme.made registered» |
| 28 | Хосту не сообщается `frozen/` | `agent_changes::ag4_pl21_a_freeze_rolled_back…` | «not done in time: acme.hello a draft» |
| 29 | Хосту не сообщается `plugin.toml` | `agent_changes::ag4_ag5_a_rollback_of_plugin_toml…` | «not done in time: acme.todo narrowed» |
| 30 | Копии коммита пишутся в папку плагина | `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher…` | «a folder of a plugin was read again» |
| 31 | Записи настроек человеком не слышны | `agent_changes::ag4_a_setting_the_person_changed_is_theirs` | `unwrap_err()` на `Ok` с `change` |
| 32 | Заморозка человеком не сообщается | `agent_changes::ag4_a_freeze_of_the_person_is_theirs` | `frozen/…` в `paths` агента |
| 33 | `app.redo-agent-changes` убран из `PERSON_ONLY_COMMANDS` | `agent_changes::tests::ag5_…_persons_only` | паника с именем команды |
| 34–39 | Пробы: метод не коммитит найденное; `changes.commit` берёт всё; конфликт не распознан; найденное откатывается; `index.lock` не смотрится; откат через `read-tree --reset` | `attribution::ag4_edits_found…`, `…changes_commit_takes…`, `rollback::ag4_ag6_a_rollback_whose_lines…`, `attribution::ag4_ag5_edits_an_agent_did_not_commit…`, `broken::ag6_an_index_lock…`, `rollback::ag4_rel1_a_rollback_does_not_write_over…` | `[Agent, Initial]`; `keymap.toml` в коммите агента; `changes.git-failed`; `Ok` вместо `not-rollable`; `index.lock: File exists`; `Ok` вместо `changed-meanwhile` |
| 40 | Тест сценария: новые команды Find Action без строк в `ways!`, `WITHOUT_SHORTCUT`, списке старта | `scenario::*`, `keymap::*`, `startup::*` | «502 pairs of a place and an action: one more test in `ways!`»; «Undo и Roll Back look the same in Window» — отсюда уведомление на каждый ответ |

Без возврата ошибки: проверка `commit == None` в `changes.commit` (защитная: файлы отличаются от `HEAD`, а байты нет — случай не воспроизведён); `Written::now` (пользуется шаг 5).

## 5. Числа в продукте

`cargo run -p webcyclone-config-repository --example measure -- <каталог> 30`, отладочная сборка, через очередь, как зовёт приложение; три примера SDK — глобальные плагины; загрузка 23–25.

| Операция | Медиана | Наибольшее | Проба (медиана, загрузка 7–41) |
| --- | --: | --: | --: |
| Первый коммит (`init` и все файлы) | 150 мс | — | 54–115 мс |
| `settings.set` (метод) | 108 мс | 152 мс | 41–58 мс |
| `changes.commit` плагина | 76 мс | 110 мс | 31–43 мс |
| Откат последнего | 141 мс | 180 мс | 61–96 мс |
| Список 50 на истории в 1030 | 15 мс | 17 мс | 16–248 мс |
| Откат последнего на истории в 1030 | 61 мс | 84 мс | 139–636 мс (читал всю историю) |

Каталог git после 1060 изменений — 816 КиБ. Метод и откат медленнее пробы примерно вдвое при втрое большей загрузке; число процессов `git` то же (метод — 4, откат — 6 и одно чтение истории). Главный поток в цене не участвует: операция на потоке очереди.

## 6. Что нужно следующим шагам

| Шаг | Что |
| --- | --- |
| 3 (канал) | При запуске сервера звать `agent_changes::start(paths, create, cx)` с `create = API включено && !safe_mode` и убрать вызов из `run` (одна строка в `application.rs`); имя агента — из `Call` |
| 5 (действия) | Каждый метод, что пишет каталог настроек, — через `agent_changes::change` (раздел 5 записи решения): `settings.set`/`reset` — `SettingsStore::set_written`/`reset_written`; `keymap.bind`/`unbind` — писатель раскладки должен вернуть записанный текст; `plugins.create` — `write_file` в `write`; `plugins.freeze`/`unfreeze` — заморозка хоста внутри `write` и файлы `frozen/` (как тест 6b); `commands.execute` — `Written::now` для `settings.toml`/`keymap.toml` после команды. Ответ `change` — `applied.commit`. `policy::may_execute` откажет и трём новым командам (они в `PERSON_ONLY_COMMANDS`) |
| 9 (документация) | Страница о репозитории: найденное — не агента, коммит сразу после правки (граница «другой редактор»), `since` и кто что откатывает, коды `changes.*` и что делать |
| 10 (приёмка) | «После каждого вида изменения `ctl rollback` возвращает файлы и поведение» — тесты 6a–6d и настройки через настоящий сокет и `ctl`; повторить замер покоя на настоящем приложении |

## 7. Что не сделано и не проверено

- **Не проверено**: настоящее окно (уведомления видны только как данные `NotificationStore` в тестах GPUI); два открытых проекта — уведомление показывает проект впереди, Undo из другого окна не проверялось; без открытого проекта уведомления нет (backlog); машина без инструментов разработчика, `git` старше 2.41, Windows и Linux — как в пробе.
- **Не сделано**: настройка «API выключено» — её даёт шаг 3; до него репозиторий создаётся у всех, кроме `--safe-mode`. Show Changes — уведомление со списком серии, не окно (вне этапа, backlog).
- **Граница `commands.execute`**: команда пишет настройки сама, коммит берёт файл мгновением позже (`Written::now`); правка человека в те же миллисекунды попадёт в изменение агента.
- Замок между процессами проверен двумя процессами теста (проба), а не двумя процессами WebCyclone.

## 8. Новые зависимости

Сторонних нет: `config_repository` берёт `async-channel`, `toml` (уже в дереве, рабочее пространство), в тестах `futures-lite`, `tempfile` и `core` с `testing`. `cargo deny --locked check` — раздел 9.

## 9. CI

`git merge main` — «Already up to date» (`main` = `4f50433`; записей решений после `0092` нет, ответа владельца на вопросы 1–3 `0091` нет — сделано по рекомендациям). `sh scripts/ci.sh` из корня:

| Прогон | Итог |
| --- | --- |
| 1 | Упал шаг clippy: `type_complexity` у поля слушателя в `SettingsStore` — введён псевдоним `HearWrites` |
| 2 | Упал мой тест `agent_changes::ag4_a_file_of_the_settings_saved_in_the_editor_is_the_persons`: тест ждал `configuration.git/HEAD`, а он есть до первого коммита, и сохранение попадало в первый коммит. Тест ждёт очередь (`changes.list`), как остальные; 2 прогона по 11 из 11 |
| 3 | Упали два теста из `docs/backlog.md` (нестабильны под нагрузкой): `plugin_host lifecycle sandbox::pl16_pl14_diagnostics_are_about_files_the_plugin_reads_and_have_a_limit` и `activation::rel1_an_event_the_core_ends_while_the_plugin_is_loaded_is_told_lost` («refresh heard lost» не пришло за 30 с); загрузка 61. Отдельно — 3 из 3; хост плагинов шаг не менял |
| 4 | **Все шаги прошли: 2698 тестов, 13 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; лицензии, модули преобразователя, движка и грамматик, сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли. Загрузка 25 → 23 |

Процессов станции после прогонов нет (`ps` по пути рабочей копии; см. конец работы).

## 10. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1–3 `0091` (каталог git в данных; откат расчётом без записи файлов; репозиторий при запуске API) — ответа к последнему слиянию нет | Принять; ответ меняет `Layout::of` или вызов `start` — одно место каждый |
| 4. Откат нескольких изменений — один коммит (его откат возвращает все) | Принять |
| 5. Undo серии откатывает и откаты агентов после отметки (возвращает изменение, которое агент откатил в серии) | Принять: Undo возвращает конфигурацию к моменту до серии |
| 6. Запись настроек человеком (окно Settings, команды) и заморозка в окне Plugins — «сохранено человеком», как сохранение редактора | Принять: иначе `changes.commit` агента забирает их |
| 7. Три команды отката от имени человека — в `PERSON_ONLY_COMMANDS`; Show Agent Changes — нет | Принять |
| 8. В `--safe-mode` репозиторий не создаётся, но открывается и читается | Принять |
