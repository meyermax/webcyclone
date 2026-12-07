# Этап 5, шаг 10: исправления по проверке Б — продукт и API

Дата: 2026-12-07. Ветка `s5-fix-product`, начата на `62d1d4f` (`main`). Требования: AG-2, AG-3, AG-4, AG-6, PL-3, REL-1, REL-3, AR-4, QA-2. Запись решения — `docs/decisions/0104-review-b-fixes-product.md`. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; загрузка во время работы 5–29 (рядом станции).

Нарушений правил запуска нет: пример `control`, `webcyclone ctl` и пробы запускались только из `target` этой рабочей копии из python со списком аргументов и `WEBCYCLONE_CONFIG_DIR` каталога в scratchpad; приложение целиком не запускалось; каталоги, связка ключей и буфер обмена владельца не трогались. Процессов станции после работы нет (`ps` по имени исполняемого файла).

## 1. Правки контракта, ядра и общих файлов

| Где | Правка |
| --- | --- |
| Контракт (WIT) | `plugins.wit`: вариант `waits-for-window` у `plugin-state` службы `plugins` (только встроенные плагины). `update-plugin-api.sh`, `build-plugin-engine.sh`: `generated.rs` трёх крейтов, `recording/generated.rs`, отметка входов и модуль-движок (байты модуля не изменились, sha `06c03879…`) |
| Ядро `core` | `call/clock.rs` (новый): часы вызова — `handler_clock`, `HandlerClock::code_starts`, `PREPARING_LIMIT` 30 с; `call/running.rs`: предел обработчика стартует заново от начала кода, держится, пока обработчик ждёт, поколения тревог. `error.rs`: код `plugin.loading`. `processes.rs`, `terminals.rs`, `testing/processes.rs`: совет недоверенного проекта — `UNTRUSTED_FIX`. `testing/host.rs`: `TestHost::at_with_limits` |
| Хост `plugin_host` | `limits.rs`: `Limits::waking` 5 с; `lifecycle/mod.rs`: `FRAME_PATIENCE` 3 с, `Gate::open` говорит, был ли закрыт; `lifecycle/lazy.rs`: ожидание ворот и версии под своими сроками, часы в `waking!`, `Context::tell_about`; `lifecycle/project.rs`: `ProjectParts::withdraw`, `gate_is_open`, оповещение статусов при открытии ворот; `lifecycle/status.rs`: что сказано человеку и снятие неверного |
| Репозиторий настроек `config_repository` | `repository.rs`: правки агента в его плагине (`agents_own`, `agent_of_plugin`, `commit_agents_own`), откат берёт их с изменением плагина, исполнимый совет `rollback-conflict`, `log_of` |
| API управления `control_api` | `API_VERSION` 0.6.0, `methods.stamp`; `app.info` — поле `trusted`, `Snapshot::trusted`, `Running::publish_trusted`; `State::WaitsForWindow` и текст `plugins.list`; ветка «ждёт окна» в `of_a_plugin_not_registered`; `codes.rs`: `plugin.loading`, советы `processes.untrusted`/`terminals.untrusted` |
| Окно `ui` | `messages.rs`: `MessageKind::NotTrue`, `Messages::withdraw`, карточка «не используется» снимает неверное |
| Приложение | `application.rs` (общий файл): `withdraw` в `ProjectParts` (2 строки) и — коммитом 1(б) — одна строка `unseen::follow`; новый `unseen.rs`; `control/channel.rs` (доверие для `app.info`), `control/app.rs`, `control/acting.rs`, `control/plugins/{act,read}.rs`, `plugins_service.rs` (`waits-for-window`), `welcome.rs`; встроенный плагин `plugins`: состояние в таблице и действиях, строка `state.waits-for-window` в ресурсах (QA-4) |
| Тесты, общий файл | `crates/app/tests/application/main.rs` — две строки `mod` (`not_true`, `window_gate`); `crates/plugin_host/tests/lifecycle/main.rs` — `mod withdrawn`, свой каталог кэша и пределы ядра в обвязке; `withdraw` в семи местах, где тесты и пример `freeze` собирают `ProjectParts` |
| `docs/backlog.md` | Убраны три строки, которые закрыты: окно без кадра (`0076`), метод агента до первого кадра (долг трёх лиц 6), нестабильный тест воспроизведения; добавлена строка А3 (методы чтения) |
| Не менялись | `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `ci.sh`, `deny.toml`, `architecture.rs`, `third_party` |

Новых зависимостей нет.

## 2. Вывод

Все находки задания в продукте исправлены и закреплены тестами, проверенными возвратом ошибки; два теста-находки проверки Б (`review_b::ag6_a_command_whose…`, `review_b::ag4_an_agents_edit…`) проходят без `ignore` с прежними утверждениями. Агент больше не получает «do less work in the handler» за ожидание окна и загрузку движка: предел обработчика считается от начала его кода, ожидание окна (3 с) и загрузка (5 с) кончаются своими отказами; окно, которое экран не рисует, отпускает плагины через секунду (отдельный коммит). Правка агента в его плагине до `changes.commit` остаётся его и откатывается с ним. `app.info` говорит о доверии, отказы недоверенного проекта советуют спросить человека. Ошибка промежуточной версии уходит с экрана человека, когда следующая загрузилась.

## 3. Находка → причина → что сделано → тест → возврат ошибки

| Находка | Причина | Что сделано | Тест | Возврат ошибки (что говорит тест) |
| --- | --- | --- | --- | --- |
| А1(а) | Предел ядра стартовал до `wake()` ленивого обработчика; `step` ждал ворот без срока | Часы обработчика (ядро); `FRAME_PATIENCE` 3 с → `plugin.not-now` «waits for the first frame of the window»; `waits-for-window` в `plugins.list`/окне Plugins | `review_b::ag6_a_command_whose_plugin_waits_for_the_window_is_not_refused_as_a_slow_handler` (снят `ignore`); `window_gate::ag2_ag6_pl3_a_plugin_waits_for_the_window_until_its_first_frame_and_says_so` (команда и заморозка — класс находки 6 трёх лиц); `core call::tests::ar4_ag6_the_limit_of_a_handler_counts_from_the_start_of_its_code` | Без удержания предела в `HandlerClock::made` — «the time the handler waits for its code is past the limit… and is not in it»; без вида `waits-for-window` — `assert_eq` «sleeping»/«waits-for-window»; ожидание ворот без срока — отказ `plugin.loading` вместо отказа об окне |
| А1(б) | Скрытое окно не получает кадров (`start_display_link` только при `Visible`); у окна, уже нарисованного (ждущий проект), `on_next_frame` ждёт следующего кадра | `unseen::follow`: одноразовый таймер `UNSEEN_AFTER` 1 с после открытия и после каждого скрытия до кадра; открывает, только если `Window::visibility()` — `Hidden` | `window_gate::pl3_ag6_a_window_the_screen_does_not_show_lets_its_plugins_run_a_second_after`; `restore control::rel3_pl3_a_waiting_project_put_together_out_of_sight_lets_its_plugins_run` | Без `follow` — оба: «hidden without a frame: its plugins may run»; без проверки видимости — «a window in sight waits for its frame» (видимое окно открыло бы ворота сроком) |
| А1(в) | Ждущий проект REL-3 и фоновая вкладка — то же скрытое окно | Тот же код (`open_now` для нового и ждущего окна) | `restore control::rel3_pl3_…` (собран вызовом агента за окном впереди, команда глобального плагина исполняется) | См. выше |
| Б10 | Загрузка и холодная компиляция внутри предела команды | `Limits::waking` 5 с после ворот → `plugin.loading` «run it again»; загрузка идёт дальше | `lifecycle limits::ar4_ag6_compiling_the_engine_is_not_in_the_limit_of_the_first_command` (свой пустой кэш wasmtime, предел команды 200 мс), `limits::ag6_rel1_a_loading_past_its_limit_says_so_and_goes_on` | Без часов в `waking!` — первая команда `call.timeout`; без предела `waking` — «the condition did not become true» (вызов ждёт загрузку) |
| А2 | Каждая операция коммитила всё найденное как `found`, в том числе правку агента | `agents_own`: правки в папке плагина агента без сохранения человеком не найденные; откат берёт их с изменением плагина; совет конфликта исполним. Тест шага 6 `attribution::ag4_ag5_edits_an_agent_did_not_commit_are_found_and_cannot_be_rolled_back_by_an_agent` закреплял прежнее правило — заменён тестом нового (решение А2); тесты шага 6 о правках человека не менялись | `review_b::ag4_an_agents_edit_of_its_plugin_before_its_commit_rolls_back_with_the_rest` (снят `ignore`); `config_repository attribution::ag4_an_edit_an_agent_did_not_commit_in_its_plugin_stays_its_own_and_rolls_back_with_the_plugin`, `…a_file_the_person_saved_in_the_plugin_of_an_agent_is_found_and_no_rollback_takes_it`, `…an_edit_in_a_plugin_the_person_made_is_found`, `…ag4_ag6_a_rollback_conflict_with_a_later_change_of_an_agent_says_how_to_roll_back_both` | Правка агента снова `found` — тест проверки Б: `changes.rollback-conflict … edits found`, плагин на месте |
| Б2 | `app.info` не знал доверия; советы называли закрытую команду | `trusted` в `app.info` (0.6.0); `UNTRUSTED_FIX` | `control::ag2_sec2_app_info_says_which_open_projects_are_trusted` (сокет); `core processes::tests::ag6_sec2_a_refusal_of_an_untrusted_project_says_to_ask_the_person`, утверждение в `terminals::tests::sec2_ar1_…` | Без подписки на доверие — `trusted` не следует; прежний текст совета — тест ядра падает |
| Б3 | Хост говорил ошибки и не забирал их; карточка копила до закрытия | `Statuses::told` + снятие при смене статуса; `Messages::withdraw` | `lifecycle withdrawn::ag6_pl18_an_error_of_a_version_is_taken_back_when_the_next_one_loads_without_it`, `withdrawn::ag6_an_error_of_a_manifest_is_taken_back_when_it_is_fixed`; `application not_true::ag6_pl18_the_card_of_an_error_of_a_version_goes_when_the_next_version_loads` (два плагина, «сломал → сломал иначе → починил») | Снятие выключено в хосте — «taken back when it is fixed»; в приложении — карточка остаётся |
| А3 | Ядро спрашивает строки окна инструмента при рисовании | Методов нет (вопрос владельцу); строка backlog с предложенными методами | — | — |
| Нестабильный `replay::ag11_ag3_ag4…` | Ждал «Counted 2» среди показанных, а информационное скрывается через 10 с часов теста | История уведомлений, смысл тот же (последнее «Counted …» — «Counted 2») | Тот же тест | Часы теста +11 с перед проверкой: показанное скрыто, проверка по истории проходит (прежняя упала бы) |

Возвраты делались правкой одной строки и восстановлением файла копией с новым временем изменения (`os.utime`); после всех — `git diff` без остатков (скрипт `scratchpad/mutate.py`).

## 4. Отдельный коммит 1(б)

Хеш: `6fc11fd`. Отменить: `git revert 6fc11fd` — уходят `unseen.rs`, строка в `open_now`, два теста, строка обзора, правка примера `control` и строка backlog; остаётся 1(а): отказ с кодом через 3 с и `waits-for-window`.

## 5. Замеры

| Что | Число | Чем |
| --- | --- | --- |
| Видимость окна примера без активации | `Hidden` от создания до 8 с, 4 запуска из 4 | Проба `probe_visibility` (не в репозитории): `Window::visibility()` на 0, 0,05…8 с |
| Первый кадр такого окна | 5–8 мс после создания, 4 из 4 (кадр при показе слоя) | Та же проба |
| Кадр на `on_next_frame`, запрошенный через 2 с, в скрытом окне | Не пришёл за 8,3 с, 3 из 3 | Проба `probe_frames` — состояние ждущего проекта |
| Пример `control` без ручного кадра | «plugins run after 26 ms»; `listening` через 8,1 с от запуска (отладочная сборка) | `scratchpad/harness/run_control.py` |
| Первая команда стороннего плагина, холодный кэш движка (отладочная сборка, под нагрузкой соседних станций) | 4480 мс, ответ без ошибки (до исправления предел команды 5 с был бы почти исчерпан); вторая — 0 мс | `webcyclone ctl commands.execute` из того же скрипта; `plugins.log` — две строки «probe ran» |
| `app.info` настоящего процесса | `api_version` 0.6.0, `trusted: []` (проект не доверен) | Тот же скрипт |

Обычный холодный старт с видимым окном в настоящем процессе не проверен: окно с активацией забрало бы фокус у владельца. Окно без активации получает кадр при создании, ворота открывает он (26 мс), не срок; видимое окно без кадра срок не открывает (тест возвратом). Замеры старта этапа 4 не повторялись (`benchmark.sh` запрещён).

## 6. Требование или пункт задания → чем проверено

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1(а) ошибка и состояние, без молчаливого ожидания | Тесты раздела 3; число 3 с — раздел 0104 | Проходят |
| 1(б) окно без кадров | Тесты, возвраты, пробы раздела 5 | Проходят; отдельный коммит |
| 1(в) ждущий проект, фоновая вкладка | `restore control::rel3_pl3_…`; проба `probe_frames`; фоновая вкладка — не проверено настоящим окном (тот же `Hidden` по коду GPUI) | Проходит |
| 2 Б10 | Тесты на своём пустом каталоге кэша; настоящий процесс 4480 мс | Проходят |
| 3 А2, согласование с «Исправлениями А: API» | `git log main..s5-fix-api` (`26e7b1f`, не влита в `main`): её отметки сохранений на диске идут через `take_saved`, это решение строится на нём же | Проходят; тесты шага 6 о правках человека — без изменений |
| 4 Б2 | Тесты раздела 3; `methods.stamp`, `methods.md` — скриптом | Проходят |
| 5 Б3 | Тесты раздела 3: серия «сломал → иначе → починил», два плагина | Проходят |
| 6 А3 | Строка backlog; строки окна инструмента в окне без кадров не спрашиваются — человек их тоже не видит; пример рисует окно только для снимка | — |
| 7 Страницы | Обзор: доверие, окно, предел загрузки, «Commit before you run» по правде; рецепты `first-command`, `permissions`, `roll-back`; `WEBCYCLONE_UPDATE_PLUGIN_API=1 cargo test … recipes::` — 14 проходят | Проходят |
| 8 Пример `control` | Ручной кадр и перерисовка раз в 500 мс убраны, рисует только `picture`; `control_person::ag5_…` проходит | Проходит |
| Три лица | `app.info` и `plugins.list` — методы со строкой `THROUGH`; их тесты трёх лиц прошли в CI с новым полем и значением | Проходят |
| REL-1, AR-4 | Сроки ворот и загрузки, сетка ядра 30 с; ничего нового не будит в покое (таймеры одноразовые, наблюдатель видимости — событие AppKit) | — |

## 7. Что стало границей

- Правка человека в другом редакторе в папке плагина агента станет правкой агента (та же граница, что у `changes.commit`, `0094`).
- Ответ `plugins.reload` плагина, который был `failed`, может прийти до чтения новых файлов (гонка проверки Б, раздел 4); тест Б3 ждёт `plugins.list`.
- `account.last_error` — последняя ошибка вызова, в том числе прежней версии.

## 8. Что не проверено

- Обычный холодный старт с видимым (активным) окном в настоящем процессе; замеры старта этапа 4.
- Фоновая вкладка и Space в настоящем окне.
- Ждущий проект REL-3 в настоящем процессе (только тест GPUI и проба механизма).
- Под нагрузкой выше 20 загрузка дольше 5 с даст `plugin.loading` на первой команде — по замыслу; не воспроизводилось.

## 9. Что нужно следующим шагам

- **Оркестратору при слиянии с `s5-fix-api`** (`26e7b1f`, не в `main`): пересекаются `core/src/call/running.rs`, `call.rs`, `lib.rs`, `plugin_host/src/lifecycle/{lazy,project,mod}.rs`, `control_api/src/{server,handler,table}.rs`, `config_repository/src/repository.rs`, `app/src/agent_changes.rs`, `docs/agent/README.md`, страницы. Версия API: эта ветка 0.6.0; если соседняя тоже меняет форму — после слияния 0.7.0, `update-plugin-api.sh`, `build-plugin-engine.sh`. В `repository.rs` правило А2 вызывает `take_saved` в `change`/`commit_agent`/`rollback` — её устройство отметок ему подходит.
- **Приёмке:** пример `control` больше не рисует кадр руками; строка «plugins run after N ms» говорит, когда код плагинов может исполняться.

## 10. CI

Все прогоны — `sh scripts/ci.sh` из корня, загрузка 4–29 (рядом станции).

| Прогон | Итог |
| --- | --- |
| 1 (перед коммитом `1419496`) | **Все шаги прошли: 3039 тестов, 23 пропущено**; `cargo deny` — advisories ok, bans ok, licenses ok, sources ok; модули движка и грамматик; сборка и clippy без каждого встроенного плагина (AR-1) |
| 2 (1(б)) | Упал `application after_quit::rel1_the_tasks_of_an_application_that_is_gone_end_quietly` — моя ошибка: таймер `unseen` после ухода приложения звал `cx.update` («app was released before async operation completed»). Исправлено: `window.update(cx, …)`, который отвечает ошибкой |
| 3 | Упал мой `restore control::rel3_pl3_…`: под нагрузкой холодная компиляция движка (кэша в тестах восстановления нет) дольше 5 с — `plugin.loading`, как задумано. Тест следует совету ошибки: повторяет вызов (не больше 12 раз) |
| 4 | Упал `application control_actions::ag4_ui1_a_series_of_changes_is_one_notification_and_undo_takes_all_back` (`NotFound` при чтении `settings.toml`) — нестабильный из `docs/backlog.md`, поручен станции «Исправления А: API»; перезапуск |
| 5 (перед коммитом `6fc11fd`) | **Все шаги прошли: 3041 тест, 23 пропущено**; `cargo deny` — ok |
| 6 (перед коммитом отчёта, `main` не сдвинулся с `62d1d4f` — слияния не было) | **Все шаги прошли: 3041 тест, 23 пропущено**; `cargo deny` — ok |

## 11. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. 1(б) — открывать ворота окну, которое экран не рисует, через 1 с (отдельный коммит, отменяется сам) | Оставить: кадров нет — задерживать нечего; видимое окно ждёт кадра, как раньше |
| 2. А2 — незакоммиченная правка агента в его плагине — его; откат изменения плагина берёт её с собой | Оставить; обзор по-прежнему советует коммитить до запуска |
| 3. А3 — методы чтения (`tool-windows.content`, `search.results`, `notifications.list`, `status-bar.items`) | Добавить до приёмки, только чтение; иначе агент проверяет такие плагины журналом |
