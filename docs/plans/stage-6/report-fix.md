# Этап 6, шаг 10: исправления по независимым проверкам А и Б

Дата: 2026-12-14. Ветка `s6-fixes` от `main` (`8f9f6807`). Требования: AG-13, AG-14, AG-15, AG-16, AG-5, SEC-1, AG-1, AG-7, AG-12. Решения — `docs/decisions/0135-stage-6-review-fixes.md`. Находки — `docs/plans/stage-6/review-a.md` (Н1–Н6, замечание, вопрос 4) и `docs/plans/stage-6/review-b.md` (Н1–Н19). Машина: macOS, Rust 1.100.0, тулчейн тестов `rust-1.100.0-aarch64-apple-darwin`; рядом работала станция «Приёмка», средняя загрузка 6–65.

Часть 1 — проверка А (продукт). Часть 2 — проверка Б (документация) и метод события окна плагина.

## Часть 1. Проверка А

### 1. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/core/src/error.rs` | Новый код `port.recording-of-other-code` (`ALL` — 257) |
| `crates/core/src/rust_build.rs`, `rust_build/sandbox.rs`, `rust_build/watchdog.rs` | Замок копии, `Built::sources`, `sources_fingerprint` и `read_within` в ядре; профиль: `/dev/fd`, часовой пояс; контрольный запуск — дескриптор; `Stop::stopped` |
| `crates/plugin_host/Cargo.toml`, `Cargo.lock` | `rand_core = "0.10.1"` (без возможностей по умолчанию) — уже в дереве через `wasmtime-wasi`; +1 строка в `Cargo.lock` (ребро хоста) |
| `crates/plugin_host/src/recording/clock.rs`, `replay/player.rs` | `SeedStream`; часы воспроизведения идут после записанных чтений |
| `crates/plugin_host/src/lifecycle/{port,replays,project,lazy}.rs` | `FELL_BACKS`, `recordings_of_other_code`, `ModuleTested::{not_of_the_snapshot, passed}`, отпечаток — правило ядра; удалён неиспользуемый `sources_unreadable` |
| `crates/app/src/control/plugins/{gate,check}.rs`, `crates/app/src/{port,plugin}.rs`, `crates/app/locales/en.toml` | Отказ ворот по записям другого кода, `failed_before`, уведомление `app.port-turned-on-failed-before` |
| `crates/control_api/src/{codes.rs,methods/plugins.rs}`, `methods.stamp` | Текст нового кода; поле `failed_before`, текст `plugins.port-activate`; штамп дополнен на 0.10.0 (версия поднималась на время `update-plugin-api.sh` и возвращена, как на шаге 6) |
| `crates/config_repository/src/rules.rs` | `port-fell-backs/` в комментарии и в тесте правила |
| `docs/agent/{port,errors,methods}.md`, `plugin-sdk/README.md` | Что проверяют ворота; страницы — скриптом |
| Тесты | Сняты три `#[ignore]` ядра и три хоста; утверждения Н1 и Н2 переписаны на `ModuleTested::passed` и `not_of_the_snapshot`; новые тесты — раздел 2; `fallback.rs` копирует и `port-fell-backs/` |

### 2. Находка → что сделано → тест → мутация

Мутации — копия файла, правка, прогон теста своего слоя на настоящем тулчейне, возврат из копии с новым временем (сценарий `mutate.py` в scratchpad станции, журнал `logs/mutations.log`); «красный» — тест упал.

| Находка | Что сделано | Тест | Мутация → итог |
| --- | --- | --- | --- |
| А-Н1, часы | `Player::reading`: после записанных чтений — последнее показание плюс прошедшее время | хост `port_review_a::ag14_review_a_a_module_that_passes_the_gate_does_in_its_work_what_its_typescript_does` (без `ignore`): двойник теперь расходится в воспроизведении, ворота отказывают | A8: прошедшее время × 0 (часы стоят) → красный, «every recording replayed against the module without a difference, and in its work it gives what its TypeScript never gives» |
| А-Н1, случайные байты | `SeedStream`: зерно, затем блоки SHA-256 | хост `recording::clock::tests::ag14_ag11_the_random_bytes_of_a_replay_begin_with_the_seed_and_do_not_repeat` (первые байты и числа — как у `Deterministic`; нет цикла 16/32/64; блоки не повторяются; одно зерно — один поток) | A9: байт после зерна — снова зерно по кругу → красный |
| А-Н1, прежние записи | — | хост `port_review_a::ag14_ag11_the_recording_of_the_repository_replays_as_before`: запись репозитория `port_gate/every-handler.json` на замороженном TypeScript, трижды, все 72 вызова, без расхождений; тест приложения `port_gate::ag14_ag1_ag4_sec1_…` включает `acme.todo` с этой записью | — |
| А-Н2 | `test_module`: сначала все записи на замороженном TypeScript; не прошедшие — `not_of_the_snapshot`, модуль не воспроизводится; ворота — отказ `port.recording-of-other-code` | хост `port_review_a::ag14_ag15_review_a_the_gate_takes_only_recordings_its_frozen_typescript_passes` (без `ignore`, + имя записи и «модуль не воспроизводился»); приложение `port_gate::ag14_ag1_ag4_sec1_…`: запись `other-code.json`, изменённая рукой, — отказ с её именем через сокет | A10: проверка снимка выключена → красный; A13: ворота отвечают `port.replay-differs` → тест приложения красный |
| А-Н3 | Профиль: `(deny … (subpath "/dev/fd"))`; контрольный запуск: `cat /dev/fd/0` с «чужим» файлом на входе должен получить отказ | ядро `review_a::sec1_review_a_a_build_reads_no_descriptor_the_application_holds` (без `ignore`); новый `review_a::sec1_the_control_run_refuses_a_sandbox_that_lets_a_descriptor_be_read` (песочница системы с профилем без этой строки — `port.no-sandbox` «…descriptor…») | A1: строка профиля убрана → красный; A2: проверка контрольного запуска убрана → красный |
| А-Н4 | Замок копии на всю сборку; `Built::sources` — отпечаток копии под замком; ворота записывают его | ядро `review_a::sec1_ag14_review_a_a_build_gives_the_module_of_its_own_sources` (без `ignore`, + отпечаток первой сборки = её исходники); новый `review_a::sec1_ag14_a_build_gives_the_fingerprint_of_the_sources_it_copied` (сборка ждёт замок, исходники меняются — она собирает и называет новые) | A4: замок убран → красный; A5 (отпечаток с папки сразу после копии) выжила на первой версии теста, правившей исходники во время компиляции: оба варианта снимают отпечаток в один миг. Тест переписан на правку во время ожидания замка; A5b (отпечаток до замка, как делали ворота) → красный («the sources when it was asked for are not what it built») |
| Замечание: огромный `.rs` | `read_within`: размер до чтения, читается не больше размера и байта — в копии и в отпечатке | ядро `review_a::sec1_the_sources_are_measured_before_they_are_read` (разреженный файл 128 МиБ без прав на чтение: отказ говорит о размере, значит файл не открывался) | A6: проверка размера до чтения убрана → красный («Permission denied» вместо размера) |
| А-Н5 | Профиль: `/private/etc/localtime`, `/private/var/db/timezone` | ядро `review_a::sec1_review_a_the_time_zone_of_the_person_does_not_reach_a_build` (без `ignore`) | A3: строки убраны → красный |
| А-Н6 | `port-fell-backs/<id>.toml` | хост `port_review_a::ag16_review_a_the_gate_of_another_plugin_does_not_take_the_memory_of_a_fall_back_away` (без `ignore`) | A7: память снова `port-gates/<id>.fell-back.toml` → красный |
| Вопрос 4 | `failed_before` в ответе; уведомление `app.port-turned-on-failed-before` | приложение `port_fallback::ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again`: тот же модуль включает агент — `failed_before.code` = `plugin.trap` с текстом паники, падает снова; включает человек — уведомление «…failed in its work before…»; исправленный — обычное | A11: `failed_before` всегда пусто → красный (`left: Null, right: "plugin.trap"`); A12: человеку обычное уведомление → красный («turned on again by the person, told why» не дождался) |

### 3. Числа

| Что | Итог |
| --- | --- |
| Цена проверки снимка (А-Н2), хост, `acme.todo` с записью «каждый обработчик» (72 вызова), тёплый кэш | воспроизведение ворот 0,63 с, из них модуль 0,32 с, замороженный TypeScript — остальное (около 0,3 с); одна запись на TypeScript отдельно — 0,05 с тёплой, 0,35 с холодной |
| `plugins.port-activate` `acme.todo` в приложении (тест `port_gate::ag14_ag1_ag4_sec1_…`, сборка + воспроизведение + запись) | до исправлений (`main`, нагрузка ≈29): 3,77 / 4,25 / 3,05 с по сокету, `ctl`, MCP; после (нагрузка ≈60): 9,04 / 8,67 / 8,72 с. Сравнивать нельзя — машина под нагрузкой соседней станции; добавка самой проверки снимка — порядка 0,3 с (строка выше) |
| Мутации части 1 | 14 (A1–A13, A5b); все дают красный тест; A5 выжила на первой версии теста и закрыта переписанным тестом (A5b) |

Часть 1 сдана коммитом `10ff8458` (`ci.sh` с тулчейном: все шаги, 3364 из 3364; первый прогон остановился на `app-benchmark launch qa1_what_the_application_measures_itself_becomes_numbers` — «no language server next to it» под нагрузкой; отдельно он прошёл, второй прогон — копией `ci.sh` с `--no-fail-fast`) и влита оркестратором в `main` (`8d1ba190`). Часть 2 — коммитами поверх слитого `main`.

## Часть 1б. Сторож сборки по времени процессора (дополнение оркестратора)

| Что | Сделано | Тест | Мутация |
| --- | --- | --- | --- |
| Предел 60 с — время процессора группы | `watchdog::group_look`: `/bin/ps -axo pid=,pgid=,rss=,stat=,time=`; у каждого процесса — последнее показание, сумма по всем, что были в группе; `Watched::processor`, `Built::processor` | ядро `rust_build::tests::rel1_the_watchdog_ends_the_whole_group_for_time_memory_and_a_person`: два процесса, которые жгут процессор, — `Stopped::Time`, процессора ≥ предела; группа, которая ждёт (`sleep`), с тем же пределом процессора не снимается им — её снимает настенный предел; `ag13_rel1_the_watchdog_stops_the_builds_without_end_…` (цикл в константе снят по процессору, «more than 60 s of the processor», 89,9 с на весь тест под нагрузкой) | B6: предел процессора сравнивается с часами → красный (ждущая группа снята как `Time`); B7: настенный предел убран → красный |
| Запасной настенный предел — 10 минут | `Limits::wall`, `Stopped::Wall`; текст: «ran longer than 600 s on the clock with N s of the processor … the computer gave it too little of its processor», совет — повторить, когда машина свободнее | тот же тест (случай `wall`) | B7 |
| Тексты | `port.build-stopped` (`codes.rs`) называет три предела и совет по каждому; `plugins.port-check` — «60 seconds of the processor, 1 GiB of memory or 10 minutes on the clock» | — | — |

Предложение лучше не нашёл: `getrusage(RUSAGE_CHILDREN)` считает детей процесса приложения в целом и только дождавшихся, а `ps` уже читается сторожем десять раз в секунду. Пределы методов не менялись (`plugins.port-check` 120 с, `plugins.port-activate` 360 с) — на очень занятой машине раньше настенного предела сработает предел метода; это сказано в `0135`, раздел 8.

## Часть 2. Проверка Б и метод события окна

### 4. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/control_api/src/table.rs`, `tests/policy.rs` | Новый `Effect::WindowEvent` (без файлов конфигурации) — «новое действие — решение владельца»: вопрос 1 раздела 7 |
| `crates/control_api/src/methods/tool_windows.rs` | Метод `tool-windows.event`, его типы и отказы |
| `crates/app/src/control/tool_windows.rs` | Обработчик метода |
| `crates/control_api/methods.stamp`, `docs/agent/methods.md` | Штамп 0.10.0 дополнен формой нового метода и примерами (`plugins.freeze`, `plugins.port`) тем же способом, что в части 1 |
| `crates/plugin_sdk/src/lib.rs` → `crates/plugin_host/set.tar.gz`, `set/copy/Cargo.lock`, модули тестов `tests/rust_guest/modules/*.wasm`, `modules.inputs` | Документация крейта SDK (Н4, Н8, Н13) входит в набор: набор и модули тестов собраны заново (`update-plugin-api.sh`, `build-rust-modules.sh`) |
| `crates/control_api/src/{documentation,pages,reference,codes,port_task}.rs`, `points/page.rs`, `methods/plugins.rs`, `crates/plugin_api/bindgen/tests/bindings/sdk_pages.rs` | Тексты у источника, метки страниц |
| `docs/agent/*` | Страницы; `port.md`, `README.md`, `recipes/port-to-rust.md`, `recipes/record-and-test.md` руками, остальное скриптом |
| `plugins/examples/*` | Номера требований и пути репозитория убраны из комментариев, README и манифестов (строки и номера строк кода те же) |
| `crates/core/src/rust_build{.rs,/watchdog.rs,/tests.rs}`, `crates/app/src/control/plugins/check.rs` | Сторож по процессору (часть 1б) |
| Тесты приложения | Новый `window_events.rs`; строки `THROUGH` (`faces.rs`), `WRITES_NOTHING` и шаг метода в `acceptance::ag4_any_change_…` (плагин `acme.rows`), сценарий `review_a_fixes::ag5_every_method_that_acts_…`, вызов в `reading::ag1_ag7_every_method_…`, `replay::ag11_ag4_an_agent_deletes_a_recording_and_commits_it` |
| `docs/backlog.md` | Две строки: нестабильные под нагрузкой тесты; правило агента до первого `commands.execute` |

### 5. Находка → что сделано → тест → мутация

| Находка | Что сделано (где) | Тест | Мутация → итог |
| --- | --- | --- | --- |
| Б-Н1, Б-Н12: событие окна только у человека | Метод `tool-windows.event` (решение — `0135`, раздел 9); `port.md`, шаг 1 — как записать каждое событие | приложение `window_events::ag2_ag5_ag1_what_a_person_does_in_a_window_is_told_to_the_plugin_as_the_agents_call` (три лица; `activated`, `selected`, `checked`; открытие файла — `dialogs.not-asked`, `editor.cut` — `control.clipboard`; выделение окна не тронуто), `…ag11_ag14_a_recording_holds_the_event_of_a_window_an_agent_tells` (в записи два `tool-window-handler.event`, `plugins.test` проходит), `…ag6_ag1_an_event_that_does_not_fit_is_refused_by_each_face`; `review_a_fixes::ag5_…` (буфер обмена у обработчика события — вызов агента) | B1 (вызов «от человека») выжила на первой версии теста — вызов и так идёт в области агента, пометка «человек ждёт» видна только позже; тест дополнен проверкой `asked_by_person` после события агента, B1b → красный («an event of the agent is no act of a person»); B2 (без проверки «окно открыто») → красный; B3 (текстовое окно как список) → красный; B4 (ошибка обработчика — ошибкой метода) → красный; B8 (правило агента не ставится) → красный (`editor.cut` прошёл) |
| Б-Н1: ветки | Правило не меняется; `port.md` шаг 1, правило 12 задачи, `fix` `port.uncovered-handlers` | свежесть страниц и задачи (`agent_docs`, `port`) | — |
| Б-Н2 | `port.md`, `plugins.port-activate`, `closed.md` | — | — |
| Б-Н3 | Один рецепт `stale` (`port.md`, `port.stale`, `port.other-contract`, `plugins.unfreeze`) | — | — |
| Б-Н4, Н6, Н5 | `plugin.trap`, `plugin.module-refused`; канал отказа ворот: коды вердикта убраны из «Errors:» `plugins.port-activate`, правило в тексте метода и шаге задачи | `control_api port::…` | — |
| Б-Н7 | Рецепт показывает заготовку `rust/src/lib.rs` | хост `examples port::ag7_ag12_the_recipe_shows_the_start_as_the_port_writes_it` (блок страницы = то, что пишет порт) | тест сам и есть сверка: заготовка на странице, которой порт не пишет, — красный (так он и получил первый текст) |
| Б-Н8, Н13 | SDK, `rust-api.md` (правило владения), README агента, правило 10 задачи | — | — |
| Б-Н9 | Действительный залог | — | — |
| Б-Н10 | Проверено: удаление файла записи и `changes.commit` работают; страницы говорят как | приложение `replay::ag11_ag4_an_agent_deletes_a_recording_and_commits_it` | без мутации: поведение было, тест его держит |
| Б-Н11, Н14 | `port.md`, `port.fell-back`, `record-and-test.md`, правило 8 | — | — |
| Б-Н15 | Пример `plugins.freeze` — `frozen: true` | `reading::ag1_ag7_every_method_…` (пример по схеме) | — |
| Б-Н16, Н17, Н19 | `port.md`; рецепт коммитит `rust/src/` дважды (ответы — по-настоящему, тест рецепта) | приложение `recipes::ag7_ag12_recipe_port_to_rust` | — |
| Б-Н18 | `documentation::for_agent`; «do not edit» — комментарием; примеры SDK | `control_api agent_docs::ag7_no_page_an_agent_reads_has_a_comment_for_the_people_who_keep_it`; `ag7_every_file_of_the_folder_is_in_the_binary_as_it_is` (теперь — «без комментариев») | B5 (страница как есть) → красный |
| Пример `plugins.port` | Заменён ответом рецепта (`acme.letters`, правила задачи целиком) | `reading::ag1_ag7_…` | — |

Найдено по дороге: в рецепте `plugin-error.md` и `roll-back.md` прогон обновления переписал счётчик перезагрузок и время — это значения этого прогона, файлы возвращены как были.

### 6. Числа и прогоны

| Что | Итог |
| --- | --- |
| Мутации части 2 | 9 (B1–B8, B1b): все дают красный тест; B1 — после дополнения теста |
| Мутации части 1б (сторож) | B6, B7 — красный |
| `ci.sh` части 2 (копия с `--no-fail-fast`, тулчейн тестов) | первый прогон: 3370 из 3371, упал `plugin-host points ag8_document_handler` («no status item "Words: 3"», 30 с ожидания под нагрузкой; отдельно прошёл за 0,8 с) — прогон остановился на шаге тестов; второй прогон: **все шаги, 3371 из 3371** |
| `acceptance_6` (тесты приёмки, где сборку снимал настенный предел) | в обоих прогонах `ci.sh` прошли (9,8–14,2 с) |
| `application agent::ag12_ag18_port_to_rust_of_a_person_starts_claude_code_with_the_task` (пункт 3 дополнения оркестратора) | у меня падал так же («0 of 1 runs of the program in 30 s») 4 раза при нагрузке 13–64, в том числе отдельно и на исходниках `main` `8f9f6807` — значит, не от правок станции; во всех трёх полных прогонах `ci.sh` (часть 1 и дважды часть 2) прошёл |
| Нестабильные под нагрузкой и отдельно проходящие | `docs/backlog.md`, строка от 2026-12-14 станции |

### 7. Вопросы владельцу

| № | Вопрос | Варианты | Рекомендую и сделано |
| --- | --- | --- | --- |
| 1 | Новое действие таблицы методов `WindowEvent` для `tool-windows.event` (тест политики: «a new effect is a decision of the owner») | а) своё действие, ничего не пишет; б) `Command` — «запускает команду», обработчик события может запустить команду; в) `PluginCode` | а — так и сделано: метод сам ничего не пишет, а команда, которую запустит обработчик, идёт после ответа и подчиняется правилу агента |
| 2 | Ворота — проверка честного переноса, не доказательство (А-Н1): что ещё закрывать | а) как сделано: часы и случайные байты как в работе, тексты; б) сверх того воспроизводить по нескольку раз в изменённом окружении | а: остаток (входы вне записей, дата) не закрывает ничто |
| 3 | Правило агента до первого `commands.execute` в процессе не задано (замечено по коду) | а) ставить при старте сервера API; б) ставить в каждом методе, который будит код плагина | а — в `docs/backlog.md`, не сделано |

### 8. Что не сделано и не проверено

- **Окно приложения вживую** не запускал (правило станций): уведомление `app.port-turned-on-failed-before`, кнопка Turn On, метод события на настоящем окне — только тестами приложения.
- **Есть ли у настоящего процесса дескрипторы без `close-on-exec`** во время сборки (А-Н3) — не проверял; профиль закрывает путь к ним.
- **Два `plugins.port-activate` разом через сокет** (А-Н4) — тестом не гонялись; показано на сборщике.
- **Начало `rust/TASK.md`** в рецепте не показано (Б-Н7): только сказано, что это задача ответа в Markdown; показ `rust/src/lib.rs` сверяется тестом.
- **`insecure-seed`** равен началу потока случайных байтов; достижимо ли это из стабильной стандартной библиотеки Rust для сравнения двух источников — не проверял (исходников стандартной библиотеки на машине нет).
- **Время включения `acme.todo` до и после** под одинаковой нагрузкой не мерил: числа раздела 3 сняты при нагрузке 29 и 60; добавка проверки снимка измерена в хосте отдельно.
- **Сторож по процессору на настоящей медленной машине** — только тестами (жгущий и ждущий процессы, цикл в константе); тесты приёмки `acceptance_6`, где сборка снималась, прошли в двух прогонах `ci.sh` части 2; под той нагрузкой, что была у оркестратора (40–46), отдельно не повторял.
