# Шаг 5а, дополнение: языковые серверы по одному и только для проекта на экране — отчёт

Дата: 2026-12-10. Ветка `s5a-language-servers` от `1960043` (`main`). Запись решения — `docs/decisions/0119-language-servers-one-at-a-time.md`. Основание — решение владельца `0118` («запускай серверы по одному только для проекта который на экране»; запись и дополнение к плану приходят в `main` при слиянии). Требования: NAV-1, REL-1, AR-1, AR-3, AR-4, PL-11, UI-10, QA-2, QA-4.

Правила запуска соблюдены: продукт запускался только примером-замером (раздел 6), собранным в `target` этой рабочей копии, с `WEBCYCLONE_CONFIG_DIR` во временном каталоге scratchpad на той же командной строке, аргументы списком из Python (`subprocess.run([...], env=...)`), окно без фокуса (`webcyclone_app::start` и `open_project`, приложение не активируется). Проекты, каталоги настроек и данных, связка ключей и буфер обмена владельца не открывались и не читались.

## 1. Правка контракта и версия; правки ядра и общих файлов

**Контракт: версия 0.4.1 не меняется.** В `background.wit` — три функции, только встроенным (`Need::BuiltInOnly`): `take-turn(task)` (async: ждать и взять ход запуска), `end-turn(task)` (старт кончился), `want-turn(task)` (человек или агент ждёт). Для существующих плагинов не меняется ничего: сторонний плагин получает `permissions.not-granted` (как на весь `background`), SDK функций не объявляет, `webcyclone.d.ts` не изменился; плагины для 0.4.0 и 0.4.1 регистрируются как прежде (тесты `registry`, `plugin_host`, примеры SDK — в `ci.sh`). Так в 0.4.0 добавлялись служба `plugins`, запись вызовов и `agent-session` (`0081`, `0095`, `0112`, `CHANGELOG.md`). Вопрос «показан ли проект» и событие «показан/скрыт» **не добавлены** — почему, в `0119` §1 (очередь решает это по устройству; событие требовало бы правила совместимости; строка backlog).

Выходы генераторов: `sh scripts/update-plugin-api.sh` (`generated.rs` контракта, движка, хоста и записи; `docs/agent/errors.md`, `methods.md`), `sh scripts/build-plugin-engine.sh` (`plugin-engine.wasm`, `plugin-engine.inputs`); `recording-classes.txt` (`whole` ×3); `GUIDE.md` — раздел «Очередь тяжёлых запусков», `CHANGELOG.md` — дополнение к 0.4.1. Новой точки и службы, открытой сторонним, нет — новой страницы `docs/agent/points` не нужно.

| Где | Правка |
| --- | --- |
| `core` | Новый модуль `turns.rs` (`Turns` — одна на процесс, `ProjectTurns` — у проекта, страж `Turn`, ожидание `Taking`, `TURN_LIMIT` 30 с) с тестами; `BackgroundTasks` — `connect_turns`, `turns`, ход в ячейке идущей задачи (`Running::turn`), реализация трёх функций; обёртка `callers` (задача — своя); `NotConnected`; `PERMISSION_RULES` 73 |
| `plugin_host` | Проверки трёх функций — `built_in` (сгенерированный мост — генератором) |
| `builtin/lsp` | Разговор берёт ход перед поиском программы, отдаёт по концу старта (ответ на `initialize` + первая диагностика или конец `$/progress`; без документов — ответ; конец процесса); пункт «waiting to start» и пустой ход вызова, пока ждёт; `want-turn` в `lsp.restart`, после Download и в запросах человека (`server(true)`: переход, Find Usages, Rename, символы), отметки строк — без (`server(false)`). Строки — `locales/en.toml`, `server.toml` |
| Приложение | `Process::turns` (`projects.rs`), `connect_turns` при сборке проекта и `on_screen::follow` у его окна (`application.rs`, 7 строк), `turns.close()` в `teardown`; новый модуль `on_screen.rs`; `diagnostics.list` (`control/diagnostics.rs`): ждущие серверы — в очередь, ответ ждёт до 4 с, иначе `project.opening`; пока вкладки проекта прошлого запуска открываются — тоже `project.opening`; `control::DIAGNOSTICS_WAIT` |
| `control_api` | Слова метода `diagnostics.list` и его список ошибок (`project.opening`), место и смысл кода `project.opening`, отказ `project::starting`. Форма методов (отпечаток `methods.stamp`) и версия API управления не менялись; три лица — те же |
| Общие файлы | `crates/app/src/application.rs` (+7 строк), `docs/backlog.md` (2 строки в конце). `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `architecture.rs`, `ci.sh`, `deny.toml` — без правок |
| Тесты, которые знали старое поведение | `lsp launched::ui8_nav4_…`, `…rel3_nav4_…` (раздел 5); образец `plugin_api/language.rs` получил ход (блоки `GUIDE.md` берутся из образцов) |

Новых зависимостей нет.

## 2. «На экране» и «старт кончился»

**На экране** — система рисует хотя бы часть окна проекта (`Window::is_visible()`, перекрытие AppKit) **или** окно активно (`is_window_active()`). Сверено по исходникам GPUI 0.3.14, не по памяти: `gpui-pre-0.3.14/src/window.rs` — `is_visible` («a shown window that is fully behind another window, minimized, or on a sleeping display is not visible here»), `observe_window_visibility`; `third_party/gpui-pre-macos/src/window.rs` — `fn visibility` (`occlusionState` содержит `Visible`) и `window_did_change_occlusion_state`; `app/context.rs` — `observe_window_activation`. Вопросов «свёрнуто ли» и «какая вкладка выбрана» в 0.3.14 нет (`tabbed_windows()` выбранную не называет) — перекрытие покрывает оба. Следствия: выбранная вкладка — да; вкладка за другой, свёрнутое, на другом столе, спящий дисплей, целиком под чужими окнами — нет; два окна рядом — оба, первым активное. Почему так: это и есть «на экране»; активность добавлена, потому что о перекрытии AppKit сообщает на оборот цикла позже активации (`unseen.rs`, `0104`).

**Старт кончился** — сервер ответил на `initialize` и сказал первую диагностику (ответ на `textDocument/diagnostic` или `publishDiagnostics`) либо кончил всю работу `$/progress`, начатую после ответа; без документов его языков — ответ на `initialize`; или процесс кончился; или прошёл предел **30 с** (`core::TURN_LIMIT`). Почему 30 с: половина минуты, за которую сервер обязан ответить на `initialize` (`0025`) — молчащий сервер не держит очередь до своего убийства; старт TypeScript 7 на проекте замера — раздел 6, с запасом на загруженную машину. Предел — у ядра: плагин не может держать ход дольше, что бы ни делал. Перезапуск упавшего сервера (паузы 0,5…8 с, `0025`) идёт через ту же очередь.

## 3. Запрос к проекту не на экране → что происходит

| Вид запроса | Что происходит |
| --- | --- |
| Открытие документа, правка, вопрос диагностики после паузы | Сервер ждёт; ничего не стартует; ни поиска программы, ни вопроса «скачать», ни уведомления о доверии |
| Автодополнение, подсказка, сигнатура, действия, форматирование | Сразу `lsp.not-running`, как во время старта; ввод не ждёт |
| Отметки строк (редактор сам) | Ждут готовности в своём пределе; сервер не просят |
| Restart Language Server (человек; агент — `commands.execute`) | Сервер стартует в свою очередь, как если бы проект показали (`want-turn`) |
| Переход к определению, типу, реализации, Find Usages, Rename, символы Search Everywhere (человек; агент — `commands.execute`, `search.results`) | То же, и ожидание готовности в пределах вызова; по истечении — существующая ошибка ядра (`call.timeout`) |
| Download из уведомления | После загрузки — перезапуск, как Restart |
| Агент: `diagnostics.list` | Ждущие серверы проекта — в очередь; ответ ждёт конца их старта до 4 с; не кончился — существующий `project.opening` («call again in a moment»), повтор после старта отдаёт диагностику. Пока открываются вкладки проекта прошлого запуска — тоже `project.opening` (раньше — пустой ответ, похожий на «ошибок нет»). Не зависает: ожидание ограничено и снимается отменой вызова |
| Агент: `documents.*`, `status_bar`, `app.info` | Как было, сервер не просят; пункт строки состояния говорит «waiting to start» |

Три лица API управления (сокет, `ctl`, MCP) не менялись: тест `restore servers::ag2_nav1_…` спрашивает `diagnostics.list` через все три (`faces`).

## 4. Требование или пункт задания → чем проверено

Команды: `cargo test -p webcyclone-core --lib turns` (ядро: 11 тестов очереди и 4 — службы `background`), `cargo nextest run -p webcyclone-app --test lsp turns:: described::pl11_nav1 launched::` (плагин: 10 новых с сыгранными серверами, 2 перестроенных с настоящим `tsc`), `cargo nextest run -p webcyclone-app --test restore servers::` (4 новых: окна GPUI, API управления); тесты GPUI — с `SEED=1,2,3` (все прошли). Полный `sh scripts/ci.sh` — раздел 8.

| Требование / пункт | Тест | Результат |
| --- | --- | --- |
| Восстановление набора из нескольких проектов с TypeScript: стартует один сервер — проекта на экране; остальные (собранные агентом за вкладкой) — нет, хотя ход свободен; показанный — стартует | `restore servers::nav1_rel3_a_restored_set_starts_the_server_of_the_project_on_the_screen_only` (сыгранные процессы по проектам); настоящий `tsc`: `lsp launched::rel3_nav4_nav1_…` | проходит, SEED 1–3 |
| Переключение стартует сервер другого проекта; возврат ничего не останавливает и не стартует заново | `restore servers::nav1_ui8_switching_to_a_project_starts_its_server_and_coming_back_starts_nothing`; `lsp turns::nav1_a_running_server_goes_on_when_its_project_leaves_the_screen` | проходит |
| Два проекта показаны почти одновременно: второй — после конца старта первого или предела | `restore servers::nav1_ui8_two_projects_shown_at_once_start_one_after_the_other` (три окна: второй после старта первого, третий — по пределу второго); `lsp turns::nav1_rel1_two_projects_on_the_screen_start_their_servers_one_at_a_time` | проходит |
| Порядок: активный первым, дальше по приходу | `lsp turns::nav1_the_active_project_starts_first`; `core turns::tests::nav1_the_active_project_goes_first_then_the_order_of_arrival` | проходит |
| Сервер, который не отвечает на `initialize`, — не дольше предела; падающий при старте — сразу отдаёт ход; перезапуск — через очередь | `lsp turns::rel1_a_server_that_does_not_answer_holds_the_turn_for_the_limit_only`, `…rel1_a_server_that_fails_at_its_start_gives_the_turn_back_and_starts_again_through_the_queue`; `core turns::tests::rel1_the_limit_takes_the_turn_back_from_a_task_that_keeps_it` | проходит |
| Закрытый проект уходит из очереди, его сервер не стартует; плагин снят или перезагружен в очереди — то же | `lsp turns::rel1_a_closed_project_and_a_removed_plugin_leave_the_queue`; `core turns::tests::rel1_a_closed_project_leaves_the_queue_with_its_turn`, `background::tests::turns::rel1_a_plugin_removed_with_its_task_leaves_the_queue`, `…rel1_a_dropped_wait_leaves_the_queue_and_gives_back_what_it_got` | проходит |
| «Взял и не отдал» невозможно: конец задачи, снятие плагина, закрытие проекта, предел отдают ход; ход только у идущей задачи | `background::tests::turns::nav1_rel1_a_running_task_holds_the_turn_until_it_gives_it_back_or_ends`, `…rel1_only_a_running_task_takes_a_turn`, `core turns::tests::nav1_rel1_one_task_of_the_process_holds_the_turn_at_a_time` | проходит |
| Сервер плагина (PL-11) — по тем же правилам; два сервера одного проекта — по одному | `lsp described::pl11_nav1_servers_of_plugins_start_one_at_a_time_and_only_on_the_screen` | проходит |
| Запрос агента к проекту не на экране — не зависает и не «ошибок нет» | `restore servers::ag2_nav1_the_diagnostics_of_a_project_off_the_screen_start_its_server_and_then_are_given` (три лица), `…nav1_rel3_…` (`diagnostics.list` собираемого проекта — `project.opening`); Restart: `lsp turns::nav1_a_restart_that_somebody_asks_for_starts_a_project_off_the_screen_in_its_turn`; ядро: `core turns::tests::nav1_a_task_somebody_waits_for_gets_the_turn_off_the_screen`, `…ag2_a_project_settles_when_its_starts_are_over`, `…ag2_ar4_a_wait_within_a_limit_…`, `background::tests::turns::nav1_a_task_that_is_wanted_takes_its_turn_off_the_screen` | проходит |
| Текст пункта строки состояния в ожидании; индикатор операций пуст, пока сервер ждёт | `lsp turns::nav1_ui10_a_project_off_the_screen_starts_its_server_only_when_it_is_shown` (текст, уровень, пусто; после хода — «starting» как было), `…rel1_a_server_that_fails…` (после сбоя в ожидании — пусто), `described::pl11_nav1_…` («Taplo: waiting to start») | проходит |
| В покое нет таймеров; очередь не будит процесс | `core turns::tests::ar4_no_timer_waits_while_nobody_holds_the_turn` (таймеры рантайма: 0 в ожидании скрытого, 1 у держателя, 0 после), `…ag2_ar4_a_wait_within_a_limit_…_leaves_no_timer`; политика `application reading::ar4_the_methods_that_read_start_nothing_that_stays` | проходит |
| Ввод и отрисовка не ждут очередь (AR-4) | `lsp turns::ar4_typing_in_a_project_whose_server_waits_does_not_wait` | проходит |
| Сторонний плагин функций не получает (контракт) | `plugin_host host permissions::pl14_sec1_…` (новые пары `background.take-turn`, `end-turn`, `want-turn`), `…pl14_every_rule_has_its_pair_of_tests`; `plugin_api guide::pl14_the_guide_has_the_rule_of_every_function` | проходит |
| Плагины для 0.4.0 и 0.4.1 работают | Весь `ci.sh`: регистрация плагинов `api-version = "0.4.0"` (`registry`, `plugin_host`, примеры SDK, тестовые плагины) | раздел 8 |
| Сценарные тесты (`scenario`, `keymap`, `startup`) | Новых действий нет — не менялись, проходят в `ci.sh` | раздел 8 |

## 5. Перестроенные тесты

| Тест | Проверял | Проверяет теперь |
| --- | --- | --- |
| `lsp launched::ui8_nav4_two_projects_have_a_server_each_and_a_rename_stays_in_its_project` → `…ui8_nav4_nav1_two_projects_get_a_server_each_once_shown_and_a_rename_stays_in_its_project` | Два доверенных проекта: у каждого свой настоящий `tsc` сразу (оба стартовали разом); Rename остаётся в своём проекте; закрытие проекта кончает его сервер | Второй проект — вкладка за первым (окно не рисуется, не активно): пока он скрыт, сервер один, пункт второго — «waiting to start»; показан — у него свой сервер; дальше — как было |
| `lsp launched::rel3_nav4_after_a_restart_…_a_waiting_project_has_no_server` → `…rel3_nav4_nav1_…_a_project_behind_has_no_server` | После перезапуска: Go to Declaration во вкладке переднего; у ждущего (не собранного) проекта нет сервера, пока его не показали | И ещё: собранный «как вкладка за передней» (скрыт, собран как это делает API управления) — тоже без сервера; показан — сервер стартует |
| `server_processes()` в `launched.rs` | Дети процесса теста по `ps` | Дети процесса теста **с программой сервера** (`tsc`): под нагрузкой короткий процесс приложения виден лишним (строка backlog 2026-12-10 — два этих теста там названы) |
| Образец `plugin_api/language.rs` (блоки `GUIDE.md`) | Запуск сервера образца | Тот же, с ходом: `take-turn` перед запуском, `end-turn` по ответу; блок `GUIDE.md` о процессах обновлён |

Других тестов, которые считали серверы нескольких проектов, нет (поиск `open_another`, `open_project`, `open_in` в `tests/lsp`, тестов приложения с `lsp`).

## 6. Замер до и после

**Чем.** Пример-обвязка (не часть продукта, не закоммичен: временный `crates/app/examples/language_servers_measure`, удалён после замера): один процесс приложения без фокуса — `webcyclone_app::start` и три `open_project`, то есть четыре проекта собраны (как после того, как человек прошёл по вкладкам или агент прочитал проекты), в каждом открыт `package-00/probe.ts` с ошибкой типа. Каждый проект — копия проекта `webcyclone-app-benchmark --fixture` (1003 файла `.ts`) с `tsconfig.json` на все `**/*.ts`, настоящий `tsc --lsp` 7.0.2 проекта (пакет загрузки тестов в `node_modules`, проекты доверены в своём временном каталоге настроек). Считались дети процесса с программой `tsc` (`ps` раз в секунду на своём потоке) и время от запуска до первой диагностики (ошибка `probe.ts`) у проекта, открытого последним, — выбранной вкладки. Окна процесса без фокуса оказались под окнами владельца: GPUI сказал «не рисуется» у всех четырёх во всех прогонах, поэтому в прогоне «после» обвязка говорила очереди, что выбранная вкладка на экране (как сказало бы её окно у человека), а в прогоне «после, без отметки» — нет. Обе версии собраны отладочно в одном `target`: «до» — файлы продукта из `main` временно в рабочей копии (затем `git checkout HEAD`, рабочая копия чиста), «после» — ветка.

| | До (`main`) | После | После, без отметки |
| --- | --- | --- | --- |
| Процессов сервера через 5 с | **4** | **1** | 0 |
| через 15 с | 4 | 1 | 0 |
| через 60 с | не измерено | не измерено | не измерено |
| Больше всего одновременно за прогон | 4 (все — через 2–3 с после запуска) | 1 | 0 |
| От запуска до первой диагностики проекта на экране | 1,87 с | 1,71 с | — (на экране нет) |

**Не измерено и почему.** Отметка 60 с: машина была на батарее и уходила в сон (`pmset -g log`: Maintenance Sleep, пробуждения DarkWake); монотонные часы процесса во сне стоят, и 60 с бодрствования за 15 минут настенного времени не набралось — прогоны завершались по PID сигналом TERM, их вывод — выше. Выпускная сборка не делалась: начатая сборка `main` подняла load average до 240, пока владелец работал, и была остановлена по PID, её каталог удалён; на этом проекте время до диагностики задаёт `tsc`, а не сборка приложения, и 1,87 → 1,71 с — в пределах шума одного прогона на загруженной засыпающей машине. Главное число — серверы: 4 → 1. Что правка даёт с агентом защиты на проектах владельца — не проверено.

**Восстановление набора.** Задание называет причиной открытие вкладок во всех проектах сразу при восстановлении. По коду `main` (`session::restore`, `0041`) и по тесту `lsp launched::rel3_nav4_…` (на `main`: после перезапуска — один сервер) восстановление собирает только передний проект, остальные ждут в окнах `Waiting` без плагинов и серверов. Четыре сервера разом получались, когда собирались все: человек прошёл по вкладкам, агент прочитал проекты через API управления, проекты открыты командами. Этот случай и мерился; правка закрывает его и для собранных проектов не на экране.

## 7. Новые тесты: что говорят без правки

Каждая правка возвращалась в код по одной скриптом (`scratchpad/mutate.py`), прогонялись тесты её уровня, файл восстанавливался с новым временем изменения; после всех — `git diff --stat` тот же. 34 правки, все пойманы:

| Возврат ошибки | Какие тесты падают, с чем |
| --- | --- |
| Очередь не смотрит, на экране ли проект | 5 тестов ядра: «a task that waits off the screen», «it came again after the second one» |
| Ход у нескольких сразу | 6: «the second waits» |
| Активный не первым | `…the_active_project_goes_first…` |
| Предел не кончает ход / таймер переживает ход | «the limit took it back» / «the start is over: the timer is gone» |
| Брошенный `Turn` не отдаёт ход | 10 тестов |
| Закрытый проект держит ход; брошенное ожидание держит выданный ход | «the turn of the closed project ended»; «given back with the wait» |
| Скрытый проект хранит место; `want` не действует; `settled` не видит держателя | «it came again after the second one»; «wanted: its turn»; «it holds the turn» |
| Предел ожидания `settled_within` не срабатывает | «not within the limit» |
| `end-turn` не отдаёт; ход не в ячейке задачи; метка до ожидания теряется; ход задаче, что не идёт; метка ждущего билета не ставится | `background::tests::turns::*`: «marked before it waited», `unwrap_err` на `Ok`, «marked while it waits» |
| `lsp` не берёт ход | 9 тестов `lsp turns::*` |
| Ответ на диагностику не кончает старт / ответ на `initialize` кончает | «the active one, though it came last»; «it answered, but has not loaded its project» (и `described::pl11_nav1_…`) |
| Конец процесса не отдаёт ход | «the failure gave the turn back» |
| Restart без `want-turn` | «asked for: it starts off the screen» |
| Нет текста ожидания; индикатор не очищен | 4 теста со строкой состояния; «while it waits nothing goes on: [… "TypeScript: starting" …]» |
| Событие открытия ждёт сервер (AR-4) | `ar4_typing…`: «the call ended» |
| Сервер останавливается через 5 с работы | `nav1_a_running_server_goes_on…`: «it is not stopped» |
| Окно не говорит очереди ничего / только активность / без наблюдения видимости | `restore servers::*`: 4, 1 («then the next: [0, 0, 1]»), 2; настоящий `tsc`: оба `launched` — «the server says hello: not in 30 s» |
| `diagnostics.list` не ставит в очередь / не ждёт / отвечает во время открытия вкладок | «the call started the server of B off the screen»; `unwrap_err` на `Ok({"files":[], …})` (то самое «ошибок нет») — дважды |
| Хост пропускает `take-turn` стороннего плагина | `plugin_host permissions::pl14_sec1_…` |

## 8. Прогоны `ci.sh` и что падало

| Прогон | Итог | Что и что сделано |
| --- | --- | --- |
| 1 | clippy | `duplicate_mod`: `control_calls` подключён в бинарнике `restore` дважды — берётся из `control.rs` |
| 2 | tests | `application reading::ar4_the_methods_that_read_start_nothing_that_stays`: политика запрещает методам чтения `timer(` — предел ожидания перенесён в ядро (`ProjectTurns::settled_within`, таймер уходит с ожиданием; тест `ag2_ar4_…_leaves_no_timer`) |
| 3 | tests | Под нагрузкой (load ≈ 21): `lsp launched::ui8_nav4_nav1_…` («a server for each project», 3 вместо 2) и `lsp plugin_language::pl11_rel1_closing_the_project_ends_the_server_of_a_plugin` (3 вместо 1) — класс из backlog (дети процесса по `ps`); мои `launched` считают теперь только процессы программы сервера; `plugin_language` не мой — перезапуск, прошёл |
| 4 | tests | `plugin_api guide::*`: блок `GUIDE.md` цитировал изменённый образец; нет строк правил новых функций — исправлено |
| 5 (`--no-fail-fast`) | 2 теста | Заголовок журнала должен начинаться с «## 0.4.1 »; у новых правил нет пары тестов разрешений — пары и вызовы зонда (`probe/main.js`) добавлены |
| 6 | убит | Среда оборвала ожидание (отказ чтения файла вывода) вместе с прогоном (`SIGTERM` у тестов) — запуск в своей сессии процессов |
| 7 | **все шаги прошли** | 3221 тест; сборки и clippy без каждого встроенного плагина; модули движка и грамматик; `cargo deny`; `ci.sh --benchmark` не запускался (правила шага) |

| 8 (после замера, перед коммитом отчёта) | tests | Машина на батарее засыпала, load average 100–240: `application agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` (известный по backlog) и `application examples::pl16_qa2_ar4_the_examples_follow_typing_in_a_long_file_within_the_limit` (одно событие примера `acme.todo` вышло за свои 50 мс; правка не меняет ни доставку событий, ни пример: обработчик события `lsp` по-прежнему только ставит задачу разговора и возвращается) — отдельно оба 3 из 3 прошли; второй записан в backlog; перезапуск — прогон 9 |
| 9 | **все шаги прошли** | 3221 тест и все остальные шаги, на дереве этого коммита (код — как в прогоне 7, плюс отчёт, `0119`, строка backlog) |

`git merge main` перед финальным коммитом: «Already up to date» (`main` не двигался с `1960043`).

## 9. Что не сделано и не проверено

- **Настоящий агент защиты и проекты владельца** в тестах недоступны: снижение шторма отказов на машине владельца **не проверено**; замер (раздел 6) показывает число одновременно стартующих серверов на копиях тестового проекта.
- **Настоящее окно с системными вкладками** (перекрытие AppKit у вкладки за другой вкладкой, свёрнутого окна) — **не проверено** в этом шаге: окна в тестах GPUI видимы всегда, «на экране» в тестах — тот же вызов наблюдателя видимости продукта (`simulate_window_visibility_change`); то, что AppKit объявляет вкладку за другой вкладкой невидимой, — по исходникам и наблюдению `0104` («a tab behind another tab» в `unseen.rs`), не по замеру этого шага. Тесты настоящих окон (`system_tabs`) идут в `ci.sh --benchmark` — не запускались по правилам шага.
- Восстановление набора (`launch_any`) в настоящем окне — не запускалось: путь активирует приложение (забирает фокус).
- Сервер, описанный плагином, который не говорит диагностику и не сообщает `$/progress`, держит очередь до предела 30 с (так по правилу «старт кончился»); у серверов, которые проверялись (TypeScript 7.0.2, сыгранные), так не бывает — **не проверено** на настоящих серверах плагинов.
- `project.is-shown` и событие «показан/скрыт» — не сделаны (решение, строка backlog).
- Документы при восстановлении (сначала видимая вкладка) — не менялось (не заказано, строка backlog).

## 10. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| Окно WebCyclone целиком под окнами других программ — ни один проект не на экране, серверы ждут, пока его не покажут. Считать на экране выбранную вкладку активного окна приложения, даже закрытую другими программами? | Нет: так и задумано — «только для проекта, который на экране»; человек, вернувшийся к окну, получает сервер в ту же секунду |
| Предел хода 30 с: сервер, который грузит проект дольше, отдаёт ход следующему и грузится одновременно с ним | Оставить 30 с; если на больших проектах владельца старт дольше — поднять до 60 с (числом в `core::TURN_LIMIT`) |
| `project.is-shown` и событие для плагинов (git, npm откладывали бы свою работу у скрытого проекта) | Отложить до заказа (строка backlog) |
