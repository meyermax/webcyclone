# Этап 5, шаг 3: канал API управления

Дата: 2026-12-06. Ветка `s5-channel`, начата на `4f50433` (`main`). Требования: AG-1, AG-5, AG-6, SEC-1, REL-1, AR-1, AR-4, QA-1, QA-3. Запись решения — `docs/decisions/0093-control-channel.md`. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; загрузка во время замеров 16–40 (рядом другие станции).

## 0. Нарушение правил этапа во время замера — прочтите первым

При замере памяти `ctl` я запустил в `zsh` цикл `for c in "--version" "ctl app.info"; do /usr/bin/time -l <выпускной webcyclone> $c; done` **без `WEBCYCLONE_CONFIG_DIR`**. `zsh` не разбивает переменную на слова, поэтому бинарник получил один аргумент `ctl app.info`, принял его за каталог проекта и **запустил приложение целиком с настройками и каталогом данных владельца** (`~/Library/Application Support/webcyclone`, `…/webcyclone-data`). Процесс (PID 4940, выпускная сборка ветки из моего scratchpad) работал 5 минут, с 15:35 до 15:40 (+05) 2026-12-06, до моей остановки по PID сигналом `SIGTERM`; `sample` показал полное приложение: главный поток AppKit, поток `control-api`, наблюдатели FSEvents, `plugin folders`, `watchdog`.

Что он мог сделать и чего я **не проверял**, чтобы не читать каталоги владельца ещё раз:

- открыть проекты прошлого запуска владельца (REL-3) — то есть прочитать файлы его проектов — и окно без проекта с ошибкой о каталоге `ctl app.info`; возможно, забрать фокус (`launch_any` делает `activate`);
- запустить глобальные сторонние плагины владельца;
- переписать в каталоге данных `session.toml` (набор открытых проектов) и список недавних проектов: при следующем запуске набор проектов может оказаться другим;
- оставить `…/webcyclone-data/control/4940.sock` и каталог `control/` (выход по `SIGTERM` не вызывает `on_app_quit`). Сборка владельца без API их не читает; сборка с API удалит мёртвый сокет при старте.

Ничего не удалял и не правил в каталогах владельца после этого. Предлагаю владельцу посмотреть время изменения `session.toml` и `recent-projects.toml` в `~/Library/Application Support/webcyclone-data` и удалить каталог `control/` там. Урок записан в память станций: продукт запускать только с `WEBCYCLONE_CONFIG_DIR` на той же строке и списком аргументов из python или `sh`. Остальные замеры шага шли со своим каталогом настроек.

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок), `crates/core` | Нет |
| `Cargo.toml` корня | Две зависимости рабочего пространства отдельным блоком: `tokio` (`rt`, `net`, `io-util`, `time`, `sync`), `rmcp =3.12.1` (`server`, `transport-io`, без признаков по умолчанию) |
| `Cargo.lock` | 4 новых пакета (раздел 6) и зависимости `webcyclone-control-api` |
| `THIRD_PARTY_LICENSES.md` | `sh scripts/update-licenses.sh`: те же 4 пакета |
| `crates/app/Cargo.toml` | Строка dev-зависимости `webcyclone-control-api` с признаком `testing` |
| `crates/app/src/application.rs` | `run`: подъём предела дескрипторов, запуск канала одновременно с переносом старых данных, ожидание перед `launch_any`; строка `use` |
| `crates/app/src/projects.rs` | Три строки `crate::control::projects_changed(cx)` в `add`, `add_waiting`, `teardown` |
| `crates/app/src/main.rs` | Ветка `ctl` до `cli::parse` |
| `crates/app/src/plugin.rs`, `crates/app/locales/en.toml` | Настройка `app.control-api` и её описание; раздел `[ctl]`; строка о `ctl` в `cli.help` |
| `crates/app/src/lib.rs` | `pub mod ctl;` |
| `crates/control_api` | Новые модули (раздел 2); `errors::unknown_method_among`; запись `app.info` убрана из `NOT_YET`; шапка справочника (раздел «Connecting») в `reference.rs`; признак `testing` |
| `docs/agent/methods.md` | `sh scripts/update-plugin-api.sh`: метод `app.info` и раздел «Connecting». `methods.stamp` и `API_VERSION` не менялись: формы методов те же |
| `crates/app/tests/policy/architecture.rs`, `scripts/ci.sh`, `deny.toml`, `docs/backlog.md` | Не менялись |

## 2. Что сделано

- **Сервер сокета** (`control_api::server`, `socket`, `wire`): всё, что перечислено в пункте 1 задания; подробности и отвергнутое — в `0093`, раздел 1. Сервер обобщён по тому, чем владеет главный поток, поэтому проверяется без GPUI (образец `control_api::testing`).
- **В приложении** (`crates/app/src/control/channel.rs`, `app.rs`): обработчик `app.info` (`Snapshot`), снимок корней проектов, подписка на настройку в сторах проектов, запуск и остановка в фоне, одно сообщение о сбое, выход.
- **Включение**: `app.control-api` (по умолчанию `true`) в схеме настроек плагина `app`; смена без перезапуска; `--safe-mode` — только чтение.
- **`webcyclone ctl`** (`control_api::ctl`, `client`; справка — `crates/app/src/ctl.rs` из ресурсов): флаги `--pid`, `--project`, `--agent`; параметры по схеме; коды выхода 0/1/2/3; выбор процесса.
- **Мост MCP** (`control_api::mcp`, `rmcp =3.12.1`): инструменты из таблицы с `readOnlyHint`, `isError` с текстом AG-6, `structuredContent` и текст, `resultType`, отмена до начала работы; места для ресурсов шага 9 — `ServerHandler` моста.
- **Предел дескрипторов**: 4096 при старте приложения, 16 подключений.
- **Имя агента**: `_meta.agent` у сокета, `--agent`/`WEBCYCLONE_AGENT` у `ctl`, `clientInfo.name` у MCP (таблица в `0093`, раздел 5; шапка `docs/agent/methods.md`).
- **Пример** `crates/app/examples/control` — приложение с проектом и сокетом в настоящем окне без фокуса, для замеров и клиента MCP.

## 3. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. `cargo nextest run -p webcyclone-control-api` — 56 тестов (28 новых тестов канала в `src/channel_tests`), все проходят; `cargo nextest run -p webcyclone-app --test control` — 9 из 9 (+1 вспомогательный `#[ignore]`); `--test application -E 'test(/^control::/)'` — 5 из 5; `--lib` — тест справки `ctl` и тест шага 2 о `NOT_YET` проходят.

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1, SEC-1: место, `0700`, `0600`, ссылка на короткий путь, мёртвые сокеты | `ag1_sec1_the_socket_is_named_…`, `sec1_the_directory_is_closed_…`, `sec1_a_control_directory_that_is_a_link_is_refused`, `ag1_a_data_directory_too_deep_…`, `ag1_a_socket_path_that_fits_nowhere_…`, `rel1_a_socket_left_by_a_crashed_process_…`; вручную: настоящее приложение с каталогом в scratchpad (путь длиннее 103) — ссылка `…/control/87837.sock -> $TMPDIR/webcyclone-502/87837.sock`, `drwx------`, `srw-------`; после выхода нет ни ссылки, ни сокета | Проходят |
| SEC-1: процесс другого пользователя отклонён | `sec1_a_peer_of_another_user_is_refused_and_nothing_it_sends_runs` — **подмена ожидаемого пользователя (uid+1) на настоящем подключении**, вживую другой пользователь без `sudo` не запускается; `sec1_the_comparison_admits_the_same_user_only` | Проходят; живой чужой процесс — **не проверено** |
| П. 1: кадры, пакеты, уведомления, отмена | `rel1_ag6_garbage_…` (7 видов мусора и вложенность 200 000 скобок), `rel1_a_notification_is_not_answered_…`, `rel1_a_cancelled_request_is_answered_once_…` | Проходят |
| П. 1: пределы строки, входа, ответа, запросов, подключений, сообщения, записи | `rel1_a_message_over_the_limit_…` (8 МиБ и строка целиком в одном чтении при пределе 1 КиБ; 5 КиБ у `docs.get`), `rel1_an_answer_over_the_limit_…`, `rel1_requests_of_a_connection_run_at_once_up_to_the_limit`, `rel1_a_thousand_connections_…` (16 обслужены, 984 отказа, затем новые), `rel1_a_slow_client_…`, `rel1_a_client_that_does_not_read_…` | Проходят |
| П. 1, AR-4: главный поток, «истёк/отменён/закрыто — не сделан» | `ar4_a_call_the_main_thread_did_not_take_in_time_…` (главный поток занят 3 с: `app.info` отвечает сразу, `documents.list` — `call.timeout` за 2 с и не исполняется после), `ar4_a_request_cancelled_before_…` (отмена и закрытое подключение), `ag1_a_long_method_answers_later_…` | Проходят |
| П. 1: выход и закрытие проекта отвечают запросам в полёте | `rel1_quitting_answers_the_requests_in_flight_…` (останов < 500 мс), `rel1_a_request_of_a_project_that_closes_…`, `rel1_a_main_thread_that_is_gone_…`; в приложении `ag1_the_socket_of_the_application_answers_with_its_open_projects` (выход убирает сокет) | Проходят |
| П. 1: `app.info` по снимку | `ag1_the_socket_of_the_application_answers_with_its_open_projects` (GPUI: корень проекта, второй проект появляется) | Проходит |
| П. 2: включено по умолчанию, настройка без перезапуска, `--safe-mode` | `ag1_the_setting_turns_the_control_api_off_and_on_without_a_restart`, `ag1_with_the_setting_off_no_socket_is_made`, `ag5_the_safe_mode_of_the_application_reaches_its_socket`, `ag5_safe_mode_refuses_a_method_that_acts_before_it_runs`; вручную — процесс с `app.control-api = false` печатает `off`, каталога `control/` нет | Проходят |
| П. 2: сбой запуска — одно уведомление, приложение работает | `rel1_a_server_that_cannot_start_is_told_once_and_the_application_works` (путь не помещается нигде; затем выключение и включение — сообщение одно) | Проходит |
| П. 3: `ctl`, коды, параметры по схеме, справка из таблицы, тексты из ресурсов | `ag1_ctl_takes_parameters_by_the_schema_and_names_the_agent` (7 неверных командных строк — код 2), `ag1_qa4_the_help_of_ctl_names_the_methods_that_answer_from_the_table`; политика QA-4 (`policy strings`) | Проходят |
| П. 3: выбор процесса, без приложения | `ag1_two_processes_have_two_sockets_and_ctl_takes_the_one_named` (два процесса — этот же тестовый бинарник с сервером и обработчиками приложения), `ag1_ctl_without_a_running_application_says_so_and_starts_nothing` (код 3, ничего не создано) | Проходят |
| П. 3: путь `ctl` не поднимает GPUI, wasmtime, окна — числом | Раздел 5: время и память выпускного `ctl` против `--version` | См. раздел 5 |
| П. 4: мост MCP, схемы, `readOnlyHint`, `isError`, `structuredContent`, обе эпохи, отмена | `ag1_mcp_serves_a_client_of_either_era`, `ag1_mcp_a_cancelled_call_gets_no_answer_…`, `ag1_mcp_a_call_cancelled_together_with_its_sending_…`, `ag1_every_face_lists_exactly_the_methods_with_a_handler`; Claude Code (раздел 4) | Проходят |
| П. 5: предел дескрипторов 4096, подключений 16 | `rel1_the_soft_limit_of_descriptors_is_raised_without_going_down`, `rel1_a_thousand_connections_…` | Проходят |
| П. 6: три лица — один ответ | `ag1_three_faces_give_one_answer` (8 случаев: 4 ответа, 4 ошибки; имена агентов `socket`, `ctl`, `test-client`) | Проходит |
| П. 6: сокет в покое не будит процесс | `rel1_ar4_an_idle_socket_does_not_wake_the_process` (изнутри процесса: 0 пробуждений потока сервера за 3 с с молчащим подключением и за 3 с без него); вручную — раздел 5 | Проходит |
| П. 6: запреты и `--safe-mode` одинаковы на всех лицах | `ag5_safe_mode_refuses_every_method_that_acts_on_every_face`; запреты `commands.execute` — шаг 5 (метод не исполняется на этом шаге) | Проходит |
| П. 6: каждое лицо перечисляет ровно методы с обработчиком | `ag1_every_face_lists_exactly_the_methods_with_a_handler` (ошибка неизвестного метода сокета, `ctl --help`, `tools/list` = обработчики приложения = `table::answering()`) | Проходит |
| П. 7, QA-3: зависимости | `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; раздел 6 | ok |
| AR-1 | `crates/app/tests/policy/architecture.rs` (`control_api` → только `core`) | Проходит |
| QA-1 | `sh scripts/ci.sh` | Раздел 9 |

## 4. Настоящий клиент MCP

Как проба: Claude Code 2.1.327 из временного каталога scratchpad, `claude -p --model haiku --strict-mcp-config --mcp-config <файл в scratchpad> --setting-sources "" --settings '{"disableAllHooks":true}' --no-session-persistence --tools "" --allowedTools "mcp__webcyclone__*"`; сервер MCP — обёртка `sh`, которая пишет вход и выход моста в файлы и запускает `webcyclone ctl mcp` с `WEBCYCLONE_CONFIG_DIR` примера; приложение — пример `control` (настоящее окно без фокуса, `-NSAppSleepDisabled YES`). Два запуска, модель `claude-haiku-5-5`, $0,0012 и $0,0011.

| Запуск | Что клиент прислал | Итог |
| --- | --- | --- |
| 1 | `server/discover` (2026-07-28, `clientInfo.name` = `claude-code`) → `tools/list` → `tools/call app.info` → `tools/call app.info {"project": "/nope"}`, все с `_meta` 2026-07-28 | Модель назвала pid 87837 и проект, процитировала `control.invalid-params`. **В трассе у `tools/list` и `tools/call` не было `resultType`**, обязательного в 2026-07-28: мост собирал результаты из JSON без поля, `rmcp` его не добавляет. Исправлено (`0093`, раздел 4), тест `ag1_mcp_serves_a_client_of_either_era` проверяет поле у новой эпохи и его отсутствие у старой |
| 2 (исправленный мост) | `server/discover` → `initialize` 2025-11-25 → `notifications/initialized` → `tools/list` → два `tools/call` | Модель назвала версию API 0.1.0, `safe_mode: false` и процитировала `fix` ошибки. Почему клиент во втором запуске выбрал старую эпоху — **не проверено** (возможно, его собственный кэш) |

`~/.claude/settings.json` не изменился (время и размер те же: `1796385028 9779`), в `~/.claude.json` нет ни каталога запуска, ни сервера (`grep -c` — 0).

Спецификация MCP сверена заново (страницы `modelcontextprotocol.io/specification/versioning` и `…/2026-07-28/{changelog,server/tools,server/discover,basic/transports/stdio,basic/patterns/cancellation}.mdx`): действующая версия — 2026-07-28, есть черновик следующей; `initialize` убран, `server/discover` обязателен; имена инструментов 1–128 знаков `A-Za-z0-9_.-`; отказ исполнения — `isError`, неизвестный инструмент — −32602; `structuredContent` по `outputSchema` и тот же JSON текстом; `resultType` обязателен в каждом результате; отмена — `notifications/cancelled {requestId}`. Определение `ToolAnnotations` в схеме спецификации прочитать не удалось (страница обрезана); поля и умолчания аннотаций взяты из исходников `rmcp` 3.12.1 (`model/tool.rs`).

## 5. Числа

**Покой** (урок `0066`). Изнутри процесса — тест `rel1_ar4_an_idle_socket_does_not_wake_the_process`: 0 пробуждений потока сервера за 3 с с молчащим подключением и 0 за 3 с без подключений; возврат ошибки (опрос раз в секунду) — 9 и 10. Снаружи — два процесса примера `control` с окном без фокуса и `-NSAppSleepDisabled YES`, A с API, B с `app.control-api = false`, `ps -o time` и `top -stats csw` на 65-й и 125-й секунде:

| Процесс | Процессор за минуту после первой | Переключений контекста за ту же минуту | Потоки |
| --- | --- | --- | --- |
| A, API включено | 0,33 → 0,35 с (+0,02) | 5588 → 6352 (+764) | 15, среди них `control-api` |
| B, API выключено | 0,33 → 0,35 с (+0,02) | 5528 → 6327 (+799) | 15, без `control-api` |

Разницы нет; переключения обоих — то, что уже было в приложении (наблюдение файлов настроек раз в 500 мс и др.). `sample` процесса A: поток `control-api` все 780 отсчётов ждёт в `kevent` (`mio` → `Poll::poll`).

**`ctl`** (выпускная сборка ветки, 30 запусков вперемешку против процесса A, `scripts` в scratchpad):

| Команда | Медиана | p90 | Первый запуск нового бинарника | Пик памяти |
| --- | --- | --- | --- | --- |
| `webcyclone --version` | 6,8 мс | 7,2 мс | 1628 мс (агенты защиты) | 11,4 МиБ |
| `webcyclone ctl --help` | 6,7 мс | 7,0 мс | — | 11,4 МиБ |
| `webcyclone ctl app.info` | 7,2 мс | 7,6 мс | — | 12,0 МиБ |

`ctl app.info` дороже `--version`, который тоже не поднимает GPUI, на 0,4 мс и 0,6 МиБ: GPUI, wasmtime и окна на этом пути не поднимаются (оценка пробы 9–10 мс). Время до `main` — загрузка связанных фреймворков и конструкторов `gpui-pre-macos`, как у `--version`.

**Бинарник**: `main` 92 610 848 → ветка 98 659 488 байт, **+6,05 МБ (+6,5 %)** — больше, чем у пробы (+2,81 МБ за пустой мост на `rmcp`): в бинарник впервые попала таблица шага 2 (до этого её никто не вызывал) и сервер. По символам кода (`nm -n`, расстояния между адресами): `serde_json` +1,27 МБ, `rmcp` +0,67, `control_api` +0,56, `tokio` +0,23, `schemars` +0,23, остальное +0,04. Выпускные сборки — одна в моём `target` (`main` из `git archive` и ветка), удалены `cargo clean --release` (3,1 ГиБ).

**Вызов через главный поток в приложении** — не мерил: на этом шаге в приложении нет методов `Main` (проба: медиана 0,25–0,37 мс).

## 6. Новые зависимости и `cargo deny`

| Пакет | Лицензия | Откуда |
| --- | --- | --- |
| `rmcp` 3.12.1 | Apache-2.0 | мост MCP |
| `pastey` 0.2.3 | MIT OR Apache-2.0 | `rmcp` (`server`) |
| `tokio-macros` 2.7.2 | MIT | `rmcp` требует `tokio/macros` |
| `unicode-general-category` 1.1.0 | Apache-2.0 | `rmcp` |

`Cargo.lock`: 1069 → 1073 пакета, как в пробе. `tokio` 1.54.1, `rustix` 1.1.6, `futures-lite` 2.6 — уже в дереве. `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; `sh scripts/update-licenses.sh --check` — после обновления файла проходит.

## 7. Новые тесты и проверка возвратом ошибки

Сценарий `mutations.py` в scratchpad станции: копия файла, правка, один тест, файл восстанавливается с новым временем изменения; результат «поймано», только если тест упал (а не сборка). **53 разных возврата ошибки, пойманы 51**:

| Где | Сколько | Пойманы |
| --- | --- | --- |
| `socket.rs` (сравнение пользователя ×2, сужение прав, мёртвый сокет, ссылка вместо каталога, ссылка на короткий путь, предел дескрипторов) | 7 | 7 |
| `wire.rs` (пакет, уведомление как запрос, имя агента) | 3 | 3 |
| `server.rs`: права сокета, порядок проверок, предел входа метода, предел строки, ответ отмены, запросы в полёте, повтор `id`, таймер начатого сообщения, таймаут записи, предел подключений, предел ответа, «истёк — не сделан», «отменён — не сделан», ответ при выходе, закрытие проекта, нет главного потока, `--safe-mode` (×2 лица), опрос в покое | 19 | 19 |
| `channel.rs` и `projects.rs` (снимок при добавлении проекта, чтение настройки ×2, подписка на настройку, сообщение о сбое, `--safe-mode`, остановка при выходе) | 7 | 7 |
| `mcp.rs` (неизвестный инструмент, имя клиента, `readOnlyHint`, перечень инструментов, отмена ×4, `resultType` ×2) | 10 | 8 |
| `ctl.rs`, `client.rs`, `main.rs`, `crates/app/src/ctl.rs` (тип параметра, код выхода, выбор по каталогу, `--pid`, параметр `project`, ветка `ctl`, справка) | 7 | 7 |
| Две мутации первого прогона не собирались — переписаны (закрытие проекта, опрос в покое) и пойманы; они в строке `server.rs` | — | — |

Что сказали тесты — по одному примеру: чужой пользователь — «`{"result":{"command":"sample.go"…}}` вместо `control.foreign-user`»; истёкший вызов — «timed out means not done: `["documents.list /project/a by socket"]`»; опрос в покое — «wakeups with a silent connection, then without one: `(9, 10)`»; лишний инструмент — «MCP: …`tools`…»; лица — «`documents.list /project/a by mcp`» вместо имени клиента.

Не пойманы и почему:

- Мост: начальный флаг отмены и вторая проверка после подключения подстраховывают друг друга и первую проверку в потоке — по отдельности их удаление тест не видит; без всех трёх `ag1_mcp_a_call_cancelled_together_…` падает («`["sample.go"]`»).
- Сначала не пойманы и закрыты дополнением тестов: предел строки при строке целиком в одном чтении (тест с пределом 1 КиБ), `settings.set` через MCP (метод таблицы без обработчика — −32602).

Не проверено возвратом ошибки: что не читающий клиент держит не больше 16 ответов в памяти процесса (тест смотрит на закрытие и на число полученных байтов, не на память); вложенность JSON (предел глубины — `serde_json`, не наш код).

## 8. Самопроверка: чем пробовал обойти

| Попытка | Итог |
| --- | --- |
| Подключение «чужого» пользователя с запросом, который исполняет команду | Отказ до чтения, команда не исполнена (тест) |
| Ссылка на месте `control/`; каталог `0777`; чужой каталог `$TMPDIR/webcyclone-<uid>` | Отказ / сужение до `0700` / отказ по владельцу (тесты и код `private_dir`) |
| 7 видов мусора, 200 000 открывающих скобок, 8 МиБ без перевода строки, строка больше предела в одном чтении | Ответ с кодом, подключение живо (тесты) |
| Уведомление метода без `id`; `rpc.cancel` неизвестного `id` | Не исполнено, ответа нет (тест) |
| 9-й запрос в полёте, повтор `id`, 1000 подключений, побайтовый клиент, клиент без чтения с 5000 запросами | Отказы, закрытия, сервер продолжает (тесты) |
| `_meta.agent` с переводом строки, пустой, числом; `_meta.face` чужой; `_meta` строкой; `project` у метода приложения; параметры массивом | Отказы с местом и советом (тесты) |
| Метод действия в `--safe-mode` через сокет, `ctl` и MCP | `control.safe-mode` везде, ничего не исполнено (тесты) |
| Вызов MCP и его отмена в одной записи при занятом главном потоке | Не исполнено (тест) |
| Метод таблицы без обработчика через `ctl` и MCP | Ответ сервера `control.unknown-method` / −32602 (тесты) |
| 16 молчащих подключений одной программы | **Занимают все места**, пока она их держит: известная граница (`0093`, раздел 7) |

## 9. CI

`git merge main` — «Already up to date» (`main` = `4f50433`, новых записей решений после `0092` нет: ответа владельца, меняющего вопрос 13 `0091`, нет). `sh scripts/ci.sh` из корня:

| Прогон | Итог |
| --- | --- |
| 1 | Упали 7 тестов `webcyclone-app::builtin git::*` (`git::look_c::*` ×4, `git::commit::*` ×2, `git::branching::git4_no_git_or_an_old_one_says_so`): «the plugin is still busy» по пределу 20–35 с, загрузка 21. Отдельно 7 из 7 прошли (один со второго раза, 3 с). `git::look_c::*` и `git::commit::git2_the_refusals_…` записаны в `docs/backlog.md` как нестабильные под нагрузкой; `git4_no_git_or_an_old_one_says_so` там не записан — строку не добавлял, оркестратору стоит знать |
| 2 | Упал `webcyclone-plugin-host::lifecycle sandbox::pl16_pl14_diagnostics_are_about_files_the_plugin_reads_and_have_a_limit` (`call.timeout` 5 с) — в `docs/backlog.md` как нестабильный под нагрузкой; `plugin_host` шаг не менял |
| 3 | **Все шаги прошли: 2637 тестов, 12 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли |

## 10. Что нужно шагам 4, 5, 9 и 10

- **Все шаги.** Обработчик — по разделу 6 отчёта шага 2; сервер берёт только `Handlers` приложения, лишнего не исполняет. Метод `Main` получает `&mut App` в `cx.update` задачи GPUI; `Long` отдаёт `Pending`, который ждёт поток сервера (будущее не должно ждать задач GPUI, которые будит поток сервера: тесты на платформе GPUI этого не терпят — отвечать через `Pending::reply` из задачи GPUI). Снимок проектов — корни `projects::roots_in_open_order` (как открыт, абсолютные), в том числе ждущих проектов (REL-3): обработчик метода проекта находит проект по корню и строит ждущий (`projects::build`).
- **Тесты методов против приложения** (шаги 4, 5): `webcyclone_app::control::start(ControlStartup::new(data, Some(settings), safe_mode), cx)` после `start` в тестах `crates/app/tests/application` (пример — `control.rs`); `control::socket_path(cx)`; вызывать с потока теста. Методы `Main`/`Long` в таком тесте будят задачу GPUI из потока сервера — понадобится насос задач по шагу теста (не сделан: на этом шаге таких методов нет). Образец без GPUI — `control_api::testing::TestServer` (признак `testing`).
- **Шаг 5.** Запреты `commands.execute` — в `policy::may_execute`, вызов из обработчика; тест «каждая команда только человека через все лица» — по образцу `ag5_safe_mode_refuses_every_method_that_acts_on_every_face` (сокет, `ctl`, мост в одном тесте).
- **Шаг 9.** Ресурсы MCP — `list_resources` и `read_resource` в `ServerHandler` моста (`control_api::mcp`), `capabilities.resources`; не забыть `resultType: "complete"` в результатах, собранных из JSON.
- **Шаг 10 (агент приёмки на отдельном экземпляре).** Приложение со своим каталогом: `WEBCYCLONE_CONFIG_DIR=<каталог> webcyclone <проект>` или пример `cargo run -p webcyclone-app --example control -- <каталог работы> [секунды]` (окно без фокуса, `listening <сокет>`). Файл `--mcp-config` с командой `webcyclone ctl --project <корень> --agent <имя> mcp` и `env` `WEBCYCLONE_CONFIG_DIR`; `--strict-mcp-config`. Длинный путь каталога (больше 103 байт до сокета) работает через ссылку в `$TMPDIR`.

## 11. Что не сделано и не проверено

- Живой процесс другого пользователя (нужен `sudo`) — **не проверено**; подмена ожидаемого пользователя.
- Вызов через главный поток в приложении и его время — нет методов `Main` на этом шаге; механизм проверен образцом.
- Правка `app.control-api` в файле без открытого проекта видна, когда откроется проект (`0093`, раздел 7).
- Ответы в полёте при выходе — в пределах 200 мс GPUI; при выходе по сигналу сокет остаётся до следующего старта (уберётся как мёртвый).
- Другие клиенты MCP, кроме Claude Code; почему Claude Code во втором запуске выбрал `initialize` — **не проверено**.
- Windows и Linux.

## 12. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Рост выпускного бинарника +6,05 МБ (+6,5 %), а не +2,8 МБ пробы: в бинарник вошла таблица методов и сервер | Принять: таблица и сервер нужны при любом мосте; доля `rmcp` с его типами — около половины |
| 2. Имя агента — `_meta.agent` у сокета, `--agent`/`WEBCYCLONE_AGENT` у `ctl`, `clientInfo.name` у MCP; без имени — `socket`/`ctl`/`mcp` | Принять |
| 3. Настройка называется `app.control-api` (ключ вклада обязан начинаться с id плагина), а не `control-api.enabled` пробы | Принять |
| 4. 16 молчащих подключений одной программы держат все места | Оставить границей: таймер бездействия будил бы процесс; программа того же пользователя может и завершить приложение |
| 5. Каталог `control/` и, возможно, `session.toml` в каталоге данных владельца после случайного запуска (раздел 0) | Проверить время изменения `session.toml` и `recent-projects.toml`, удалить `control/` |
