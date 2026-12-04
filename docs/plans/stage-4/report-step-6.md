# Отчёт шага 6 этапа 4: службы плагинов

Дата: 2026-12-05. Станция «Службы плагинов», ветка `s4-services`. Запись решения — `docs/decisions/0073-plugin-services.md`. Требования: PL-9, PL-12, PL-13, PL-14, PL-15, AR-3, AR-4, AR-5, SEC-1, SEC-2, REL-1, QA-4.

## 1. Правки контракта, ядра и общих файлов

**Контракт (WIT, `generated.rs`, `PERMISSION_RULES`) не менялся.** Новые коды ошибок — в `core::ErrorCode` (9 штук, раздел «Новые коды ошибок» `0073`) и в перечне справочника.

**Ядро (`crates/core`):**
- `paths.rs`: каталог данных macOS — `~/Library/Application Support/webcyclone-data`; `Paths::old_data_dir`, `Paths::move_old_data`, `Paths::with_data`, `Paths::plugin_data`, `MOVED_DATA`. `writes.rs`: `rename_no_replace` (переименование без замены через `rustix::fs::renameat_with(…, NOREPLACE)`, иначе жёсткая ссылка и удаление; шов отказа `writes::refuse` действует и на него).
- Новые модули: `storage.rs` (`DataStores`, `StorageService`, `PluginStorage`), `secrets.rs` (`SecretService`, `PluginSecrets`, `keychain_service`), `clipboard.rs` (`ClipboardService`, `ClipboardRequests`), `leaving.rs` (`LeavingMarks`, `PluginLeaving`, `ShownMark`), `own.rs` (`OwnServices`, `NoCaller`).
- `registry/mod.rs`: `Registry::set_own_services`, `Registry::host_of`; `unregister` снимает отметку плагина и пишет его данные.
- `pick_lists.rs`: `dialogs.confirm` — `PickRequest::Confirm` (было `NotConnected`).
- `processes.rs`: `KEPT_VARIABLES`, `clean_environment`; `start` даёт процессу стороннего плагина чистое окружение. `terminals.rs`: `TerminalService::of(plugin)` — запуск стороннего с чистым окружением.
- `testing`: `secrets_in_memory()`.

**Интерфейс и редактор:** `ui::serve_clipboard`; `ui::pick_lists::confirm` — диалог подтверждения; строка «Asked by the plugin …» в списке, запросе текста и подтверждении стороннего плагина (`PickListView::asked_by`, `TextPromptView::asked_by`); `editor::ask_before_leaving` получил отметки плагинов (новый параметр `marks`), вопрос только об отметках и раздел отметок в вопросе о документах (`QUIT_MARKS_ID`, `LEAVE_ANYWAY_ID`).

**Встроенные плагины:** `git` — раскладка диффа в своём хранилище (`diff.layout`), подтверждения ядра вместо списков из одного пункта (stash, Stop, Abort); `terminal` — отметка, пока на переднем плане вкладки программа.

**Приложение:** `run` — перенос данных в фоне до чтения набора проектов; `projects::Process.data` (`DataStores` процесса на `GpuiRuntime` фона), запись всех хранилищ при выходе; `open_now` — `OwnServices`, `registry.set_own_services`, буфер обмена через главный поток, `NoCaller` вместо четырёх строк `NotConnected` (`decorations` после слияния с `main` — хранилище ядра шага 8, `0075`); `Startup.secrets`; `builtin.rs` — встроенные плагины получают хост из `registry.host_of` по имени; новые поля `Application.own`.

**Общие файлы (построчно):** `Cargo.toml` корня — две строки `keyring-core`, `apple-native-keyring-store` в `[workspace.dependencies]` с комментарием; `Cargo.lock` — два пакета; `crates/app/src/application.rs` — подключение служб; `docs/backlog.md` — три строки в конце; `THIRD_PARTY_LICENSES.md` пересобран скриптом. Новый пример `crates/app/examples/plugin_dialogs` (снимки диалогов в обеих темах, окно без фокуса). `crates/app/Cargo.toml`, `scripts/ci.sh`, `deny.toml`, `crates/app/tests/policy/architecture.rs`, `third_party` не менялись.

## 2. Пункт задания → чем проверено

| Пункт задания / требование | Что сделано | Чем проверено (команда — результат) |
| --- | --- | --- |
| 1. Каталог данных macOS (вопрос 4 `0069`), SEC-2 | `~/Library/Application Support/webcyclone-data`; переменная — один каталог; перенос трёх файлов без замены, загрузки и замки не переносятся; ошибки — сообщением | `cargo test -p webcyclone-core --lib paths` — 18 прошли: `sec2_on_macos_the_data_has_a_directory_of_its_own`, `sec3_every_platform_has_its_data_directory`, `sec2_the_data_of_an_older_build_moves_once`, `sec2_a_move_cut_in_the_middle_goes_on_at_the_next_start` (перенос оборван), `sec2_an_older_build_next_to_the_new_one_loses_nothing` (старая сборка пишет рядом, 20 переносов, 40 проектов — ни один не потерян, новый файл не заменён), `sec2_two_processes_that_move_at_once_lose_nothing` (20 раз по два процесса), `rel1_a_refused_move_is_a_message_and_the_files_stay` (`writes::refuse`, EPERM); приложение: `recent::tests::sec2_the_list_is_among_the_files_that_move`, `session::file::tests::sec2_the_set_is_among_the_files_that_move`. Перенос в `application::run` (только продукт) тестом не проверен — см. раздел 6 |
| 2. Хранилище (PL-13), склейка, `flush`, «одна точка» кто зовёт | `DataStores`/`StorageService`/`PluginStorage`; `Registry::host_of` → `OwnServices::host_of`; запись при закрытии проекта и выходе | Ядро — 10 тестов `storage::tests::pl13_*` (между запусками, свои у плагина и проекта, пределы, сто перемен — одна запись, отказ записи, два процесса, `storage.not-read`, `storage.unreadable`, выход и снятие, без каталога), `own::tests::pl13_a_plugin_gets_its_own_services_from_the_registry`; приложение — `plugin_services::pl13_the_data_of_a_plugin_is_written_when_its_project_closes` (запись при закрытии проекта, следующий запуск читает), `plugin_api stage4_tests::pl13_pl14_pl9_the_sample_uses_the_services_of_the_core` |
| 2. `git` помнит режим диффа (вопрос 25 `0050`) | `diff.layout` в глобальном хранилище `git` | `builtin git::diff::pl13_the_layout_of_the_differences_is_kept_between_the_runs` (два «запуска» на одном каталоге данных) |
| 3. Буфер обмена (AR-4) | `core::ClipboardService` → `ui::serve_clipboard` в главном потоке, предел 4 МиБ | `clipboard::tests::pl14_the_clipboard_is_a_request_to_the_main_thread`, `rel1_without_the_main_thread_a_call_says_so`; приложение — `plugin_services::pl14_the_clipboard_of_a_plugin_goes_through_the_main_thread` (буфер тестовой платформы GPUI в памяти) |
| 4. Секреты | `SecretService` на `keyring-core`, служба `WebCyclone plugin <id>`, своя нить, предел 120 с; Linux/Windows и сборки тестов — `secrets.unsupported` | `secrets::tests::*` — 5 (свои секреты, пределы, отказ связки → `secrets.no-access`/`.failed`, связка, которая не отвечает, → `secrets.timeout` по пределу, сборка без связки); приложение — `plugin_services::pl14_the_secrets_of_a_plugin_are_its_own` (хранилище в памяти; `Startup::new` в сборке тестов — `secrets.unsupported`). Путь к настоящей связке собирает шаг CI «build of the app without …» (`cargo check` без dev-зависимостей) |
| 5. Подтверждение и диалоги сторонних (вопрос 13 `0069`) | `PickRequest::Confirm`, диалог `ui::pick_lists::confirm`, «Asked by the plugin …» в подтверждении, списке и запросе стороннего; `git` — подтверждения ядра (stash, Stop, Abort) | `pick_lists::tests::pl9_a_confirmation_goes_to_the_window_with_its_texts_and_arguments`; приложение — `plugin_services::pl9_a_confirmation_runs_its_command_only_from_its_button` (ни одна из клавиш `enter`, `space`, `a b c`, `escape`, `tab enter`, `tab space`, `shift-tab enter`, `cmd-enter`, `tab tab enter` не запускает команду; `tab tab space` и щелчок — запускают с аргументами; у встроенного имени нет; новое закрывает прежнее), `pl9_a_list_and_a_prompt_of_a_third_party_plugin_name_it`; `builtin git::stash::git7_stash_apply_pop_and_drop`, `git7_continue_and_abort_a_merge`, `review::*`, `review_c::*` (строки `confirm …`); снимки `step-6-confirm-*`, `step-6-prompt-*` |
| 6. «Есть что терять» (вопрос 51 `0050`, AR-4) | `LeavingMarks`; один вопрос с документами и отметками; `terminal` отмечает программу на переднем плане | `leaving::tests::ar4_each_plugin_has_one_mark_of_its_own`; приложение — `plugin_services::ar4_closing_a_project_asks_about_what_a_plugin_would_lose` (Return, Escape, Cancel оставляют проект, кнопка закрывает, без отметок не спрашивает), `ar4_quitting_asks_once_about_the_documents_and_the_marks`, `ar4_a_program_in_the_terminal_is_asked_about_before_the_project_closes` (сыгранная оболочка: `vim` на переднем плане → отметка «Terminal: vim running in a tab» → вопрос; снова оболочка → без вопроса); снимки `step-6-leaving-*`, `step-6-quit-*` |
| 7. Процессы сторонних (PL-12, SEC-1) | Чистое окружение `processes.start` и `terminals.run` стороннего | `processes::tests::pl12_a_process_of_a_third_party_plugin_gets_a_clean_environment` (настоящий `/usr/bin/env`), `terminals::tests::pl12_a_run_of_a_third_party_plugin_gets_a_clean_environment`; приложение — `plugin_services::pl12_a_run_of_a_third_party_plugin_in_the_terminal_gets_a_clean_environment` (через `registry.host_of` и сыгранные оболочки) |
| 8. `NotConnected` в `application.rs`, тексты в ресурсах (QA-4), снимки | Четыре строки заменены (`storage`, `secrets`, `leaving` — `NoCaller` общего хоста; `clipboard` — служба), `decorations` — хранилище ядра шага 8 (пришло слиянием); строки — `ui`, `editor`, `git`, `terminal` `locales/en.toml` | `services::tests::ag6_a_service_that_is_not_connected_says_so` (`NotConnected` остался для тестов и сборок без служб); снимки — 8 файлов `docs/plans/stage-4/evidence/step-6-*-{light,dark}.png` (`cargo run -p webcyclone-app --example plugin_dialogs -- <тема> …`, окно без фокуса, кадр рендера; фокус до и после — `nodeterm`) |
| 9. Запись решения | `docs/decisions/0073-plugin-services.md` | Чтение |

## 3. Тесты и возврат ошибки

Каждый новый тест проверен возвратом ошибки в код (скрипт мутаций в scratchpad: правка, прогон названного теста, восстановление с новым временем файла; после прогона `git diff` совпал с сохранённой копией). 31 мутация, все пойманы:

| Порча | Тест, который её ловит, и его сообщение |
| --- | --- |
| `rename_no_replace` → `rename` | `paths::sec2_a_move_cut_in_the_middle_…`: «not replaced», left "old recent-projects.toml"; `sec2_an_older_build_next_to_the_new_one_loses_nothing`: «the new file stays the new one» |
| Данные macOS — в каталоге настроек | `sec2_on_macos_the_data_has_a_directory_of_its_own`: «the settings and the data are apart» |
| Отказ переноса молчит | `rel1_a_refused_move_…`: left [] right ["paths.data-not-moved" ×3] |
| Перемены до чтения теряются | `pl13_a_store_that_is_not_read_says_so`: left Some("old") right Some("new") |
| `get` до чтения отвечает | тот же: «called unwrap_err on Ok: None» |
| Запись без слияния с диском | `pl13_two_processes_lose_neither_keys`: «what another process wrote comes into memory with a write» |
| Запись без склейки | `pl13_changes_are_written_together`: «one write for a hundred changes», left 2 |
| Предел ключа 257 | `pl13_keys_values_and_stores_have_limits`: «257 bytes of key … are refused» |
| Отказ записи теряет перемены | `pl13_a_refused_write_…`: в файле нет `second`, `third` |
| Одна служба связки на всех | `secrets::pl14_a_plugin_keeps_its_own_secrets`: «another plugin, another service» |
| Предел связки ×100 | `ar4_a_keychain_that_does_not_answer_ends_in_the_limit`: «ended by the limit» |
| Сборка тестов берёт связку | `pl14_a_build_without_a_keychain_says_so`: «a build of the tests answered from a keychain: it must not reach one» |
| Две отметки у плагина | `leaving::ar4_each_plugin_has_one_mark_of_its_own`: три строки вместо двух |
| Буфер без предела | `clipboard::pl14_…`: «a text over the limit is not written» |
| Окружение стороннего процесса не чистится | `processes::pl12_…`: «a third-party program got <переменная>» |
| Окружение запуска в терминале не чистится | `terminals::pl12_…`: «<переменная> is not removed» |
| Одно хранилище на всех | `own::pl13_…`: «of its own» |
| Снятие плагина не снимает отметку | `own::pl13_…`: «the mark ends with the plugin» |
| Подтверждение не в очереди | `pick_lists::pl9_…`: left [] |
| Cancel запускает команду | `plugin_services::pl9_a_confirmation_…`: «… ran the command» |
| Имя у встроенного, нет у стороннего | `pl9_a_list_and_a_prompt_…`: left (None, None) |
| Отметки не спрашиваются | `ar4_closing_a_project_…`: «enter: the project closed without asking about the marks» |
| После «Save All» отметки спрашиваются снова | `ar4_quitting_asks_once_…`: «one question», left 0 |
| Терминал отмечает и оболочку | `ar4_a_program_in_the_terminal_…`: «the shell waits for a command» |
| Плагины с видами — общий хост | тот же: left [] right ["Terminal: vim running in a tab"] |
| `terminals` не привязан к плагину | `pl12_a_run_of_a_third_party_plugin_in_the_terminal_…`: «<переменная>: left false right true» |
| Буфер не обслуживается | `pl14_the_clipboard_of_a_plugin_…`: `clipboard.unavailable` |
| Данные не пишутся при закрытии проекта | `pl13_the_data_of_a_plugin_is_written_…`: «the data is written when the project closes» |
| `git` забывает раскладку | `git::diff::pl13_the_layout_…`: «assertion failed: !git.diffs_are_split()» |
| `git` удаляет stash без вопроса | `git::stash::git7_stash_apply_pop_and_drop`: `show-list git.stashes …` вместо `confirm git.stash-confirm-drop …` |

Сначала две мутации не применились (текст изменён `cargo fmt`) — переписаны и пойманы; три теста давали «unwrap_err on Ok» и одно «window not found» — сообщения сделаны прямыми (`expect_err` с текстом, проверка «проект открыт»), мутации повторены.

## 4. Новые зависимости и `cargo deny`

| Крейт | Версия | Лицензия | Где |
| --- | --- | --- | --- |
| `keyring-core` | 1.1.0 (точно) | MIT OR Apache-2.0 | `webcyclone-core`; зависит только от `log`, он уже в дереве |
| `apple-native-keyring-store`, признак `keychain` | 1.0.3 (точно) | MIT OR Apache-2.0 | `webcyclone-core` только на macOS; `security-framework` 3.7.0 и соседи уже в дереве |

`cargo deny --locked check` из корня (шаг `ci.sh` «dependency policy»): `advisories ok, bans ok, licenses ok, sources ok`, исключений не добавлялось; единственное предупреждение — отозванный `pin-project-lite` 0.2.18, он уже в `Cargo.lock` `main` (через `zbus` GPUI под Linux), не от этого шага. `THIRD_PARTY_LICENSES.md` пересобран `scripts/update-licenses.sh` (два новых пакета; без этого шаг `ci.sh` «third-party licenses» падал — первый прогон).

## 5. Что нужно следующим шагам

- Шаг 4 (жизненный цикл): перед пробуждением стороннего плагина ждать `PluginStorage::read` его хранилищ (иначе первый `get` — `storage.not-read`); хост стороннего плагина брать из `Registry::host_of(host, id)` и только потом оборачивать проверкой разрешений.
- Шаг 5 (разрешения): обёртка служб поверх хоста из `Registry::host_of` — в нём уже правильные `storage`, `secrets`, `leaving`, `terminals`; проверка программы `processes`/`terminals.run` по разрешению — шаг 5, окружение уже чистое.
- Шаг 7: имя стороннего плагина в списке, запросе и подтверждении уже пишется — повторять не нужно.
- Шаг 11 (окно Plugins): «Forget Data» может удалять `plugin-data/<id>` (после `write_soon` и снятия плагина).

## 6. Что не сделано и не проверено

- **Один раз тест обратился к настоящей связке ключей владельца.** Первая версия шва закрывала связку признаком `testing`, а юнит-тесты ядра (`cargo test -p webcyclone-core --lib`) собираются без него: тест `pl14_a_build_without_a_keychain_says_so` сделал один поиск записи `WebCyclone plugin acme.todo` / `token` в связке входа, получил «нет записи» и упал на первой же проверке — запись, удаление и окно системы не вызывались (`set` в тесте идёт после упавшей проверки). Исправлено: связка закрыта при `any(test, feature = "testing")`, мутация «сборка тестов берёт связку» ловится. Поиск записи не создаёт (по исходникам `apple-native-keyring-store` 1.0.3: `get_secret` — только `find_generic_password`), поэтому в связке после него ничего не появилось — сам я связку не открывал, не проверено.
- **Настоящая связка ключей — не проверено** (ни разу не вызвана намеренно). Что проверить владельцу на собранном приложении (`/Applications/WebCyclone.app` после пересборки, не из тестов): (1) плагин с разрешением `secrets` (на шаге 6 — только встроенный код; сторонний появится с шагом 3–5) вызывает `secrets.set("token", "x")` — в Keychain Access появляется пароль «WebCyclone plugin <id>», учётная запись `token`; (2) `get` возвращает `x`; если система показывает окно доступа — разрешить, вызов не должен оборваться раньше 120 с; (3) пересобранное неподписанное приложение снова спрашивает доступ — ожидаемо, зафиксировать; (4) `delete` убирает запись; (5) заблокированная связка даёт `secrets.no-access`.
- **Настоящий буфер обмена системы — не проверено** (тесты — буфер тестовой платформы GPUI в памяти, пример снимков буфер не трогает).
- **Перенос каталога данных на настоящем `~/Library/Application Support` — не проверено**: каталог владельца не трогался; перенос проверен на временных каталогах тестами ядра. Вызов переноса в `application::run` (только продукт, перед `launch_any`) тестом не проверен: `run` запускает GPUI приложения целиком; путь собирается и проверен clippy.
- Запись всех хранилищ при выходе приложения (`on_app_quit`) в тестах приложения не наблюдаема (тестовая платформа не выходит); проверено на уровне ядра (`pl13_the_quit_and_the_removal_write_at_once`).
- Нативные представления (терминал) по-прежнему зовут буфер обмена GPUI сами — по заданию, запись в backlog.
- Linux и Windows — не проверено (сборки нет); на них `secrets.unsupported` по коду.
- Перевод интерфейса на другие языки — нет: тексты в ресурсах (`en`).

## 7. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Каталог загрузок старой сборки (`~/Library/Application Support/webcyclone/downloads`) остаётся и занимает место | Удалить руками после перехода; автоматически — нет (им может пользоваться старая сборка); строка backlog |
| 2 | Предел ожидания связки ключей — 120 с | Принять; уточнить после проверки на настоящей связке |
| 3 | Терминал запускает программу стороннего плагина через интерактивную оболочку пользователя (`zsh -i -c`): её файлы могут вернуть переменные в окружение | Принять: это настройки самого человека |
| 4 | Один случайный поиск в связке ключей тестом (раздел 6) | Принять к сведению; шов исправлен, повтор ловится мутацией |

## 8. CI

| Прогон | Загрузка (`uptime`) | Итог |
| --- | --- | --- |
| `cargo nextest run --workspace`, до переделки хранилища | 73 | Около 60 тестов `application` упали «Detected activity on thread Some("plugin-data") … Your test is not deterministic»: своя нить диска хранилища будила задачи исполнителя GPUI (в том числе бросая последний конец канала). Прогон остановлен; диск хранилища переведён на задачи `GpuiRuntime` процесса, секреты тестов — в задаче вызывающего (`0073`, раздел 2) |
| `cargo nextest run --workspace` | 73 | `2187 tests run: 2186 passed, 1 failed`: `plugin_api stage4_tests::pl13_pl14_the_services_of_stage_4_say_that_their_step_has_not_come` ждал «не подключено» от служб этого шага — заменён на `pl13_pl14_pl9_the_sample_uses_the_services_of_the_core` |
| `sh scripts/ci.sh` № 1 | 24–43 | Тесты `2187 passed`; упал шаг «third-party licenses»: `THIRD_PARTY_LICENSES.md` без двух новых пакетов — пересобран `scripts/update-licenses.sh` |
| `sh scripts/ci.sh` № 2 | 24 | Тесты `2187 passed`; упал «clippy of the app without the built-in plugin terminal (AR-1)»: тест ссылался на крейт терминала — константа под `cfg` |
| `sh scripts/ci.sh` № 3 | 42–56 | `2187 tests run: 2187 passed, 10 skipped`, `ci.sh: all steps passed` |
| `git merge main --no-commit` (влита станция «Генератор и движок», `0071`); конфликт только в `THIRD_PARTY_LICENSES.md` — пересобран `scripts/update-licenses.sh`; `sh scripts/ci.sh` № 4 | 40–60 | `2216 tests run: 2216 passed (1 slow), 10 skipped`, `ci.sh: all steps passed` |
| Второе слияние `main` (влиты «Таблица и форма», `0074`, и «Плагины в редакторе», `0075`), `sh scripts/ci.sh` № 5 | 40 | Упал `application diff::ar4_show_diff_does_not_wait_for_git` («Some("HEAD WORKING src/main.ts split Modified -/1")»: разница готова раньше, чем ждёт тест); тест записан в backlog как нестабильный под нагрузкой (2026-12-01); отдельно — 5 из 5 прошли |
| `sh scripts/ci.sh` № 6 | 23–33 | `2275 tests run: 2275 passed, 10 skipped`, `ci.sh: all steps passed` |

## 9. Второе слияние `main`

По просьбе оркестратора: `git merge main --no-commit`. Конфликты и как разрешены — сохранено и своё, и пришедшее:

| Файл | Своё | Пришло | Итог |
| --- | --- | --- | --- |
| `crates/app/src/application.rs` | `terminals` — служба, привязываемая к плагину; `storage`, `secrets`, `leaving` — `NoCaller`, `clipboard` — служба | `decorations` — хранилище ядра (`services.decorations`, шаг 8) | Мои строки и `decorations: Arc::new(services.decorations.clone())`; импорт `NotConnected` из `application.rs` убран (больше не нужен) |
| `crates/core/src/lib.rs` | `pub use clipboard::{…}` | `ACTIONS_PATIENCE` в `pub use call::{…}` | Оба |
| `crates/plugin_api/GUIDE.md`, таблица «Кто что реализует» 0.4 | Строка шага 6 «Готово» с реализациями | Строки шагов 7 и 8 «Готово» | Все три «Готово» |
| `crates/plugin_api/GUIDE.md`, помощники тестов | Строка 0.3 с журналом `confirm …`; строка 0.4 с настоящими службами шага 6 | `decorations` в `TestHost` — настоящее хранилище ядра | Мои строки с `decorations` из пришедшего |

Остальное слилось само (`crates/editor/src/lib.rs`, `tabs.rs`, `crates/ui`, тесты приложения, `docs/backlog.md`). После слияния: `cargo clippy --workspace --all-targets -- -D warnings` чист, `ci.sh` — строки 5 и 6 таблицы выше.

