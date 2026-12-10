# Шаг 5а, дополнение: индикатор операций в строке состояния — отчёт

Дата: 2026-12-10. Ветка `s5a-operations` от `4aeb785`, с `main` слита `febd470` (повтор отказанной записи). Запись решения — `docs/decisions/0115-operations-in-the-status-bar.md`. Основание — просьба владельца (`0113`, дополнение к `docs/plans/stage-5a.md`, приходят в `main` при слиянии). Требования: UI-10 (новое), UI-7, AR-1, AR-3, AR-4, AR-5, REL-1, QA-1, QA-2, QA-4.

Правила запуска соблюдены: каждый запуск продукта — примеры `operations` и `benchmark_without_focus` из `target` этой рабочей копии, с `WEBCYCLONE_CONFIG_DIR` и каталогом настроек во временном каталоге scratchpad, аргументы списком из Python; окно открывалось без фокуса (`webcyclone_app::start`), процессы завершались сами. Каталоги, связка ключей, буфер обмена владельца не читались и не менялись.

## 1. Правка контракта и версия; правки ядра и общих файлов

**Контракт 0.4.1.** В `status-bar.wit` — функция `progress(report: option<progress-report>)` и запись `progress-report { title: option<label>, detail: option<label>, fraction: option<f64>, stoppable: bool }`; пакет `webcyclone:plugin@0.4.1`. Для существующих плагинов не меняется ничего: ядро 0.4.1 принимает `api-version = "0.4.0"` по правилу Cargo `^` (`0070`); примеры, шаблон SDK и тестовые плагины остались на 0.4.0 и проходят. Плагин, который зовёт `progress`, пишет 0.4.1 — приложение 0.4.0 откажет ему `plugin.incompatible-api` («плагин новее»), а не исключением посреди вызова. Разрешения не нужно (`Need::Nothing`), класс записи вызовов — `whole`. Выходы `update-plugin-api.sh` (четыре `generated.rs`, `points.rs`, `webcyclone.d.ts` SDK, шаблона и трёх примеров, `engine.wit`, страницы `docs/agent` — версия 0.4.1 в шапках, функция на странице `status-bar`) и `build-plugin-engine.sh` (модуль и `plugin-engine.inputs`); `GUIDE.md` (раздел «Ход вызова», строка правил), `CHANGELOG.md` (раздел 0.4.1). Новой точки и службы нет — новой страницы с примером не нужно.

| Где | Правка |
| --- | --- |
| `core` | Новый модуль `operations` (хранилище `Operations`, страж `Operation`, `CallOperation`, `CoreText`, `ShownOperation`); `Registry::set_operations`/`operations`; вызовы-операции в `call.rs` (команда, поиск источника, фоновая задача — `call_with`), `Running` держит и кончает операцию, `HandlerClock` несёт её на поток; `BackgroundTasks` — остановка задачи и отметка `finish-before-leaving` в операцию; `StatusItems::progress`, `NotConnected`, обёртка `Of<dyn StatusBar>`; `PERMISSION_RULES` 70; загрузка `downloads` — операция с кнопкой |
| `plugin_host` | Проверка `status_bar_progress` называет службе вызов (`report_for`), `Caller::set_operation`, `Deadlines::operations` в экземпляре; операция «Loading the plugin X» в `Lazy::step`; «Preparing the engine of plugins» в `Runtime::ready` (`PluginHost::set_operations`) |
| `ui` | Новый модуль `operations.rs` (индикатор, список, полоса); `status_bar.rs` — `OperationsBar`, `OpenOperations`; `main_window.rs` — поле `operations` в `MainWindowServices`, чтение по подписке, открытие и закрытие списка; команда `ui.show-background-operations` в плагине `ui`; строки `[operations]` |
| Приложение | `Process::operations` (одно хранилище на процесс), `registry.set_operations(of_project(root))` в `open_now`, хосту плагинов — `set_operations`; Run Plugin Tests — операция с кнопкой; сценарий замера `operations:` в `benchmark.rs`; пример `operations` (снимки и замер покоя) |
| Встроенные плагины | `lsp` — запуск и `$/progress` (`ServerWork`); `git` — слова операции, фаза и доля `--progress`; `search` — обход проекта; `npm` — поиск `package.json` с числом каталогов. Строки — в их `locales/en.toml` |
| Общие файлы | `docs/backlog.md` (строка в конце). `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `architecture.rs`, `ci.sh`, `deny.toml` — без правок; `application.rs` — три строки (хранилище проекта и поле окна) |
| Тесты, которые знали версию | `control::ag1_…` (`contract_version` 0.4.1), `recording entries` (`api` 0.4.1), пример ответа `contract.get` в `control_api` |

Новых зависимостей нет; `cargo deny check` — шаг `ci.sh` (раздел 6).

## 2. Перечень операций

Класс: всякая работа, которую человек ждёт или которая идёт за его спиной дольше порога. Ядро показывает вызов плагина и свою работу само; плагин добавляет ход своего вызова.

| Операция | Кто знает | Показана | Доля | Остановка | Тест |
| --- | --- | --- | --- | --- | --- |
| Команда плагина дольше 500 мс (в том числе ждущая экземпляра или загрузки кода, `0104`, `0109`) | ядро, `Calls::run` | да, заголовок команды | если плагин сообщает | нет: код команды кончится сам за 5 с | `core operations::ui10_a_command_longer…`, `…_that_ends_with_an_error…`, `…what_a_command_reports…`; `plugin_host lifecycle progress::ui10_ar5_…` |
| Поиск источника: Find in Files, Search Everywhere, `search.results` агента | ядро, `Calls::search_within` | да, «Searching for “…”» | если источник сообщает | да, отмена вызова | `core search::ui10_a_search_is_shown…` |
| Фоновая задача встроенного плагина | ядро, `BackgroundTasks` | пока сообщает ход или отмечена `finish-before-leaving` | по сообщению | если `stoppable` и не отмечена | `core operations::ui10_a_background_task…`, `…_that_changes_the_files…` |
| Загрузка кода стороннего плагина (`plugin.loading`: преобразование TypeScript, компиляция, верхний уровень; ожидание конвертера) | `plugin_host`, `Lazy::step` | да, «Loading the plugin X» | нет (фазы не измерены) | нет: работа на своих потоках не прерывается корректно | `plugin_host lifecycle progress::ui10_pl3_…` |
| Первая компиляция движка | `plugin_host`, `Runtime::ready` | да, операция процесса — в каждом окне | нет | нет | **не проверено тестом**: в тестах движок готов заранее (`prepare`); код — пять строк |
| Языковой сервер: запуск | `lsp`, задача `lsp.conversation` | да, «TypeScript: starting» до ответа на `initialize` | нет | нет: бросить разговор — остаться без сервера | `lsp protocol::ui10_the_start_and_the_work…` |
| Языковой сервер: `window/workDoneProgress`, `$/progress` | `lsp` | да, заголовок сервера, сообщение, процент | да (`percentage`) | нет | тот же |
| Загрузка пакета TypeScript (`downloads`) | ядро, `NetworkDownloads` | да, «Downloading typescript-….tgz» | нет: размер неизвестен (`curl --silent`), backlog | да, флаг отмены, `curl` убивается | `core downloads::ui10_a_download…` |
| git: Fetch, Pull, Push, Checkout, Create, Delete, Merge, Rebase, Commit, Stash, конфликты, починка индекса | `git`, задача `git.operations` | да, слова операции и фаза `--progress` | доля фазы (`45%`) | нет в списке: у git своя Cancel в его элементе (держит очередь и индекс); бросить задачу ядром — сломать очередь | **не проверено тестом** (сборка и старые тесты git проходят); backlog — кнопка через команду плагина |
| git: чтение статуса (`git.refresh`) | `git` | нет: фоновая сверка, не работа, которую ждут; в больших репозиториях — строка backlog | — | — | — |
| git: чтение журнала, содержимое окон инструментов | ядро (запросы окна) | нет: окно само говорит «Loading…» | — | — | — |
| Обход проекта поиском (`search.list`) | `search` | да, «Listing the files of the project» | нет: сколько всего, известно в конце | нет | **не проверено тестом** |
| Поиск `package.json` (`npm.scan`) | `npm` | да, «Looking for package.json files», «N folders read» | нет | нет | **не проверено тестом** |
| Ожидание скриптов npm (`npm.runs`), наблюдение агента (`agent.watch`), разговор языкового сервера | плагины | нет: ждут событий, видны вкладками терминала | — | — | `core …ui10_a_background_task…` (ждущая задача не показана) |
| Открытие и восстановление проекта | приложение | отдельной операции нет: ядро не обходит каталог (наблюдатель FSEvents); обходы делают задачи `search`, `npm`, `git` — показаны ими | — | — | — |
| Run Plugin Tests | приложение | да, «Running the tests of X», по плагину | нет | да, `Bounds::stop` | **не проверено тестом**; кнопка закрывает канал, который тесты уже слушают (`0098`) |
| Запись вызовов плагина | хост | нет: режим, а не работа; виден уведомлением со Stop (`0095`) — backlog | — | — | — |
| Запуск сессии агента (`agent.start-claude-code`, `0112`) | команда `agent` | как команда, если дольше 500 мс (обычно быстрее) | нет | нет | общий тест команды |
| Запись, которую система отказала и которая ждёт повтора (`0114`) | ядро, `core::writes` | да, операция процесса «Waiting to write X», «Tried N times» (раздел 7) | нет | нет: решает карточка отказа | `core operations::writes::tests::ui10_rel1_…` |

## 3. Числа и почему

| Число | Значение | Почему |
| --- | --- | --- |
| Порог показа `SHOWN_AFTER` | 500 мс | Предложение задания: короче полусекунды человек не ждёт, мигание хуже молчания |
| Не меньше на экране `SHOWN_AT_LEAST` | 1 с от показа | Короткое название читается за секунду; ошибка и остановка уходят сразу |
| Частота оповещений `TOLD_EVERY` | 100 мс (10 в секунду) | Плавно для полосы, далеко от кадра 60–120 Гц; тест: 257 305 сообщений стороннего плагина за 1,5 с — 11 оповещений окна |
| Анимация «идёт» | спрайт сцены, период 1,2 с, туда и обратно, `with_max_fps(30)` | Виды не перерисовываются (GPUI двигает спрайт в сцене перед показом кадра), кадров — не больше 30 в секунду |
| Какая в индикаторе | показанная дольше всех, «+N» остальных | Не прыгает, пока короткие приходят и уходят |
| Место | справа, дальше всех от края, после пунктов плагинов | Приходит и уходит, не сдвигая ни одного пункта |

## 4. Снимки

`docs/plans/stage-5a/evidence/`, пример `crates/app/examples/operations` (`render_to_image`, окно без фокуса, обе темы), посмотрены станцией:

| Файл | Что |
| --- | --- |
| `ui10-fraction-{light,dark}.png` | Одна операция с долей: «Fetching origin», 42 % |
| `ui10-going-on-{light,dark}.png` | Одна без доли: «Loading the plugin Todo Lines», отрезок полосы |
| `ui10-three-{light,dark}.png` | Три: первая показанная и «+2» |
| `ui10-list-{light,dark}.png` | Список: три операции, подробность «remote: Counting objects», полосы, кнопка остановки у загрузки |
| `ui10-window-{light,dark}.png` | Всё окно со списком |

## 5. Замеры

Набор текста (QA-1): пример `benchmark_without_focus`, **выпускная сборка** (собрана один раз, после замера `cargo clean --release`), окно без фокуса (`webcyclone_app::start`), кадры рисуются нарочно сразу после клавиши, `-NSAppSleepDisabled YES`; файлы — `webcyclone-app-benchmark --fixture` в scratchpad, 300 клавиш в `package-00/medium.ts` (5000 строк); новый префикс сценария `operations:` держит две операции — без доли (отрезок) и с долей, которая меняется 10 раз в секунду. Два круга попеременно, мс:

| Сценарий | p50 | p95 | p99 | max |
| --- | --- | --- | --- | --- |
| `typing:300:…` (без операций), круг 1 | 3,72 | 9,49 | 10,63 | 21,68 |
| `operations:typing:300:…`, круг 1 | 3,89 | 4,33 | 4,52 | 9,34 |
| `typing:300:…`, круг 2 | 3,86 | 10,01 | 10,70 | 20,11 |
| `operations:typing:300:…`, круг 2 | 3,85 | 6,66 | 10,03 | 10,53 |

С операциями не хуже (p99 4,52 и 10,03 против 10,63 и 10,70). Оговорка: сценарий `operations:` ждёт 1 с перед набором (пока операции станут показаны), и фоновые обходы старта проекта успевают кончиться — отсюда, вероятно, разница p95 не в пользу «без»; разницы в пользу «без» нет ни в одном числе. Кадры дисплея в этом режиме не идут: стоимость анимации отрезка на настоящем экране не измерена (раздел 8).

Покой (`0066`): пример `operations hold 60` (отладочная сборка), окно без фокуса, `-NSAppSleepDisabled YES`, время процессора процесса по `ps -o time=` на границах фаз; первые 10 с после старта не считаются:

| Фаза | Стена | Процессор | Доля ядра |
| --- | --- | --- | --- |
| Покой, операций нет | 60,3 с | 0,02 с | 0,03 % |
| Две операции (отрезок; доля меняется 10 раз в секунду) | 64,6 с | 0,18 с | 0,28 % |
| Покой после их конца | 60,3 с | 0,03 с | 0,05 % |

После конца операций процесс возвращается к покою: будильников хранилища не остаётся. «До шага» отдельно не мерилось (сборка `main` — лишняя нагрузка на машину владельца); покой без операций — 0,03 %, тот же порядок, что у `0066`.

## 6. Как проверено

| Требование или пункт задания | Чем проверено | Итог |
| --- | --- | --- |
| UI-10: короче порога не показано, длиннее — показано и снято по концу, ошибка уходит сразу | `cargo test -p webcyclone-core --lib ui10` (20 тестов ядра); `cargo nextest run -p webcyclone-app --test shell ui10` (6 GPUI-тестов, SEED 3, 7, 11, 29, 101) | прошли |
| Несколько операций — одна и число; список — все, с подробностью и долей; Escape и щелчок закрывают; клавиши (Tab, Enter) | `shell operations::ui10_several…`, `…_the_list_shows_every…`, `…_the_list_is_used_with_the_keys` | прошли |
| Остановка кончает операцию и её работу: поиск, загрузка, фоновая задача, кнопка в окне | `core search::ui10_…`, `core downloads::ui10_…`, `core operations::ui10_a_background_task…`, `shell operations::ui10_the_stop_button…` | прошли |
| Операция плагина кончается с выгрузкой, перезагрузкой, ловушкой, закрытием проекта | `core operations::ui10_the_operation_of_a_plugin_ends_when_the_plugin_goes`; `plugin_host lifecycle progress::ui10_rel1_…_trap…`, `…_reloaded_plugin…`, `…_goes_with_its_project` | прошли |
| Два проекта не видят операций друг друга, операция процесса видна в обоих | `core operations::ui10_a_window_sees_the_operations_of_its_project_and_of_the_process` (окно читает `shown` со своим проектом — GPUI-тесты идут через это же чтение) | прошёл |
| Сторонний плагин, который шлёт ход потоком, ограничен | `plugin_host lifecycle progress::ui10_rel1_a_flood…`: 257 305 сообщений за 1,5 с — 11 оповещений; ядро: 10 000 за 1 с — 10–11 | прошли |
| Ход вне вызова — ничего; после конца вызова — ничего | `core …ui10_a_report_outside_of_a_call_is_nothing`, `…_after_its_call_ended…`; сторонний плагин на верхнем уровне модуля — `plugin_host …ui10_ar5_…` | прошли |
| «Начал и не кончил» — сторож | `core …ui10_an_operation_ends_with_whatever_holds_it` (брошенное, паника, значение в структуре) | прошёл |
| Сторонний плагин сообщает ход, рисует ядро; имя плагина в списке | `plugin_host lifecycle progress::ui10_ar5_…`, `…ui10_pl3_the_loading…` | прошли |
| Языковой сервер: запуск и `$/progress` | `lsp protocol::ui10_the_start_and_the_work…` (SEED 3, 7, 11, 29, 101) | прошёл |
| Сообщение без строки плагина — отказ | `core …ui10_a_message_a_plugin_does_not_have_is_refused` | прошёл |
| Разрешение `nothing` — своя пара | `plugin_host host permissions::pl14_every_rule_has_its_pair_of_tests` (строка `NOTHING`, вызов из `probe`) | прошёл |
| Сценарные тесты новой команды | `application scenario` (`MAY_CHANGE_NOTHING`: в местах сценария нет операций), `keymap` (`WITHOUT_SHORTCUT`), `startup` (заголовок в списке ядра) | прошли |
| Три лица API управления не меняются | Нового метода нет; `application faces::*` в полном прогоне | прошли |
| Версия контракта 0.4.1, плагины 0.4.0 работают | `core registry::tests::pl4_…` (0.4.0 и 0.4.1 принимаются, 0.4.2 — нет); все тестовые плагины, шаблон и примеры остались на 0.4.0 | прошли |
| AR-1, AR-3 | Ядро не знает встроенных плагинов (`policy architecture`); встроенные сообщают ход только через `status-bar.progress` | прошли |
| QA-4 | `policy strings::qa4_every_used_string…` (строки `[operations]`, `[progress]` в ресурсах `ui`, `search`, `npm`) | прошёл |
| Весь CI | `sh scripts/ci.sh` после `git merge main` (load average 8–13): **все шаги прошли, `exit 0`**, тесты 3191 из 3191 (16 пропущено, как всегда). До слияния, при load average 16–34, полные прогоны останавливались на одном из нестабильных тестов ниже; копия `ci.sh` с `--no-fail-fast` тогда прошла все шаги, кроме тестов | прошёл |

Возврат ошибки (скрипт в scratchpad: подмена, прогон, восстановление файла с новым временем изменения). Каждая подмена поймана с понятным сообщением:

| Подмена | Что сказали тесты |
| --- | --- |
| Показ сразу, без порога | «an operation that ended before 500ms blinks», `left: ["short"]` (ядро) |
| Кончившаяся уходит сразу | «it ended 100 ms after it was shown: it stays» |
| Ошибка как обычный конец | «the notifications tell about the error, the indicator does not keep it» |
| Остановка не зовёт работу | «the future is dropped», «the call of the source is cancelled», загрузка — «neither a result nor an error» |
| Без склейки оповещений | «10 000 reports in a second told the subscribers 10000 times» |
| Без обрезки доли | «1.5», `Some(1.5)` |
| Без фильтра проекта | `["process", "first", "second"]` |
| Новые первыми | `["third", "second", "first"]` |
| Конец вызова не кончает операцию | «a plugin keeps the indicator after its call» |
| Ход не находит вызов на потоке | шесть тестов, в том числе «the call was an operation» |
| Отмеченная `finish-before-leaving` с кнопкой | «the core never cuts what changes the files» |
| Остановка задачи ничего не бросает | «the future is dropped», `left: 0` |
| Поиск без кнопки | «a search may always be stopped» |
| Загрузка без кнопки | `assertion failed: shown[0].can_stop` |
| Страж не кончает операцию | восемь тестов, в том числе `["held", "panicked"]` |
| Команда без заголовка | «the title of the command», `left: []` |
| Сообщение не проверяется | `unwrap_err()` на `Ok` |
| Индикатора нет | пять GPUI-тестов: `left: None`, «Show Background Operations opens the list» |
| Нет «+N» | `left: None` |
| Поповер не закрывается | «Escape closes the list» |
| Кнопка остановки ничего не делает | «the work is stopped», «Tab reaches the button of the first operation, Enter presses it» |
| Список не уходит, когда ничего не идёт | «the list goes when nothing runs any more» |
| Неверная подпись полосы | «a fraction that is not known», `Some("0% done")` |
| Нет отрезка «идёт» | «the segment that goes to and fro» |
| Проверка хоста не называет вызов; экземпляр не хранит операцию | `left: Text("Go")` (виден заголовок команды без отчёта), «not within 30 s: the command is shown» |
| Нет операции загрузки плагина | «not within 30 s: the loading is shown» |
| Ход сервера и его запуск не сообщаются | `left: 0`, `left: []` |
| Сценарий, клавиши, старт без новых строк | «ui.show-background-operations in Window changes nothing the test sees», «Macos: ui.show-background-operations has no shortcut», список действий ядра без «Show Background Operations» |

Полные прогоны `cargo nextest run --workspace` (3159–3164 тестов) при load average 16–34 (на машине работали соседние станции): кроме исправленных мест версии (раздел 1) в каждом прогоне падали один-два теста, каждый раз другие, и проходили по одному. Один известен (`application diff::ar4_show_diff_does_not_wait_for_git`, backlog от 2026-12-01 и 2026-12-09). Четыре в backlog не было, и у всех один признак — тест считает **все** дочерние процессы теста через `ps` и видит один лишний: `restore disk::rel3_sec2_a_project_of_the_set_that_is_not_trusted_runs_nothing` (3 из 6 полных прогонов), `lsp launched::ui8_nav4_two_projects_have_a_server_each…`, `lsp launched::rel3_nav4_after_a_restart…`, `application projects::ui8_closing_a_project_ends_what_is_its_own…` (по разу). По одному, `--stress-count 5` — 5 из 5; три набора вместе (`restore`, `projects`, `policy`; `restore`, `application`, `policy`) — проходят. Новый код этого шага процессов не запускает (ни `processes.start`, ни `Command` в нём нет); какой процесс лишний, поймать отладочной печатью не удалось — в прогоне с печатью тест не упал. **Связь с изменением не установлена и не исключена полностью**; строка `docs/backlog.md` с предположением (проба `PATH` оболочкой входа или неприбранный процесс под нагрузкой).

Одна подмена не поймана отдельно: «список открывается без операций» — его закрывает и второе правило (список уходит, когда операций нет), которое поймано своей подменой.

## 7. Запись, которая ждёт повтора

Ветка соседней станции пришла в `main` (`febd470`, решение `0114`) до конца этого шага; после `git merge main` (без конфликтов, WIT и движок не менялись) её наблюдаемое состояние показано операцией. `core::show_waiting_writes` (`crates/core/src/operations/writes.rs`) — задача, которая слушает `writes::subscribe_waiting()` и держит по операции **процесса** (видна в каждом окне) на каждый файл из `writes::waiting()`: «Waiting to write trusted-projects.toml», подробность — «Tried once» / «Tried N times». Запись прошла или её попытки кончились — операция кончается (об отказе говорит карточка `0114`); кнопки нет — решение о записи у карточки отказа. Между изменениями ничего не работает. Приложение запускает её один раз в `projects::start_process`. Тест — `core operations::writes::tests::ui10_rel1_a_write_that_waits_is_an_operation_of_the_process` (подмена `0114` `refuse_times`, часы теста); возврат ошибки: без операций — «an operation of the process: []», записанная остаётся — «written: it goes».

## 8. Что не показано, не сделано, не проверено

- Не проверено тестом: операция первой компиляции движка, операции git, обхода `search` и `npm`, Run Plugin Tests (код показан выше, сборка и прежние тесты проходят). Стоимость анимации на настоящем дисплее не измерена: окно станции открыто без фокуса и кадров экрана не получает (`0083`); по исходникам GPUI 0.3.14 (`elements/svg.rs`, `window.rs`: `with_timed_transformation`, `paint_animated_svg`) спрайт двигается сценой без перерисовки видов, не чаще `max_fps`.
- Не показано (раздел 2) — с причинами и строкой `docs/backlog.md`.
- Не входит (задание): чтение операций агентом через API, история, звуки и Dock.

## 9. Что нужно следующим шагам

- Новая работа продукта, которую ждут, — операция: свой вызов плагина ядро покажет само (команда, поиск), фоновая задача — `status-bar.progress` из своего вызова, работа ядра и хоста — `registry.operations()?.begin(…)` и значение-страж, держать его, пока работа идёт. Текст ядра — новый вариант `CoreText` и строка `[operations]` (проверку `match` даёт компилятор).
- Чтение операций агентом (backlog) — `Operations::shown` уже то, что рисует окно (правило `0107`).

## 10. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Версия контракта: 0.4.1 (новая функция открыта сторонним; плагины 0.4.0 работают, плагин 0.4.1 на старом приложении получает понятный отказ) или оставить 0.4.0, как правки только встроенным | 0.4.1 — так `^` правила `0070` и задумано |
| 2 | Фоновая задача показывается, пока сообщает ход или отмечена `finish-before-leaving`, а не всё время работы: задачи-слушатели (разговор с сервером) иначе висели бы в индикаторе вечно | Принять |
| 3 | Операции git в списке без кнопки остановки (Cancel — в элементе git): кнопка ядра ломала бы очередь операций. Нужна ли кнопка в списке? Тогда — поле команды остановки в `progress-report` (следующая правка контракта) | Пока не нужна; строка backlog |
| 4 | Числа: порог 500 мс, не меньше 1 с на экране, 10 оповещений в секунду, анимация отрезка 30 кадров в секунду | Принять |
| 5 | Запись вызовов плагина — показывать ли как операцию-режим с кнопкой Stop | Нет: она видна уведомлением со Stop; строка backlog |
| 6 | Проверить в настоящем окне: щелчок по индикатору, отрезок «идёт» на экране, загрузка TypeScript и первый запуск сервера в новом проекте | Нужно слово владельца после проверки |
