# Этап 4, шаг 2: генератор и движок

Дата: 2026-12-05. Ветка `s4-engine`, начата на `3c65d5d`; работа — коммит `033bb47`, затем влит `main` с контрактом 0.4.0 и преобразователем TypeScript (`770a075`) и всё перегенерировано. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0, wasi-sdk 34.0. Требования: PL-1, PL-16, PL-17, PL-21, AR-2, AR-4, AR-5, SEC-1, REL-1, QA-2, QA-3. Решение: `docs/decisions/0071-plugin-engine.md`.

## 1. Правки контракта, ядра и общих файлов

- **Асинхронность — модель компонентов, как в `0069`; запасной путь на волокнах не понадобился.** Весь мир (импорты и обработчики контракта как есть) работает через `run_concurrent`, несколько вызовов в одном экземпляре сразу, у каждого свой срок.
- **WIT контракта не правил.** Генератор принял 0.4.0 без правок: после слияния — `sh scripts/update-plugin-api.sh`, таблица открытого сторонним (данные генератора) и сборка модуля. Предложение станции контракта (на 0.5): пометка «открыто сторонним» данными, а не прозой, на интерфейсе и на функции (`terminals.run/wait/stop` открыты, `terminals.ended` нет; у `language-handler` — только `code-actions` и `resolve-code-action`). Сейчас её держит таблица `THIRD_PARTY` генератора, тест хоста сверяет таблицу с `ExtensionPoint::required_trust`.
- **Ядро не правил.**
- **Общие файлы:** `Cargo.toml` корня — блок `wasmtime` (дословно согласован со станцией TypeScript) и строка `wasmtime-wasi`; `Cargo.lock`; `THIRD_PARTY_LICENSES.md` (`scripts/update-licenses.sh`); `crates/app/tests/policy/architecture.rs` — правило `plugin_host` → `plugin_api`, `core` и тест `ar1_the_core_does_not_see_the_host_of_plugins`; `scripts/ci.sh` — шаг «engine module of the plugins (PL-17, QA-3)»; `scripts/update-plugin-api.sh` — все выходы генератора; `docs/backlog.md` — две строки. `deny.toml`, `crates/app/Cargo.toml`, `application.rs` не менял.
- **Конфликты слияния** (`Cargo.toml`, `Cargo.lock`, `THIRD_PARTY_LICENSES.md`, `architecture.rs`) — объединены построчно, лицензии и `Cargo.lock` пересобраны.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1а. Привязки движка | `crates/plugin_engine/src/generated.rs` (6940 строк для 0.4.0): `IntoJs` на каждый тип мира, `from_js::*` со строгой проверкой и местом ошибки в значении, службы — объекты модуля `webcyclone:plugin`, обработчики — `Guest` `wit-bindgen`, зовущие методы объекта по умолчанию входного модуля. Соглашения объявлений: lowerCamelCase, `{ tag, val }`, `undefined`, `Uint8Array`, `ApiError`, `Promise`, 2^53 |
| 1б. Мост хоста | `crates/plugin_host/src/generated.rs`: пары `From` на тип, `Host`/`HostWithStore` `bindgen!` вызовами служб ядра, обработчики ядра, зовущие экспорт экземпляра, `HANDLERS` |
| 1в. Объявления | `plugin-sdk/webcyclone.d.ts`: только открытое сторонним (таблица `THIRD_PARTY`, функции поштучно), комментарии из WIT, `ApiError` — класс с полями записи `api-error` (с `source` 0.4.0), службы — объекты (`secrets.delete`), `console`. Проверка `tsc` 7.0.2 — `sh scripts/check-plugin-sdk.sh <каталог>` (качает пакет с registry.npmjs.org, сверяет sha512 из `crates/builtin/lsp/src/lib.rs`); тестом без сети в CI сделать нельзя — пакета нет в репозитории |
| 2. Мир движка | `crates/plugin_engine/wit/engine.wit`: `webcyclone:engine@0.1.0`, мир `plugin-engine` = `include webcyclone:plugin/plugin@0.4.0` + `engine-host` (`log`, `started`, `interrupted`, `exception`) + `engine` (`version`, `configure`, `load-source`, `compile`, `load-bytecode`; три последних — `async func`). `started` — добавлено к списку задания: номер вызова для срока на задачу (раздел 3 `0071`) |
| 3. Крейт движка | `crates/plugin_engine`: `rquickjs` 0.15.0, загрузчик над картой файлов (отказы с кодами `0070` и местом), `console`, исключение → `plugin.exception` с местом в `place` и `source`, мягкое прерывание по сроку вызова, предел ответа до копирования, стек 512 КиБ и куча QuickJS, байткод в контейнере `WCBC` с отказом суммы `0xFFFFFFFF`. `unsafe` — модуль привязок, `export!`, `load_module_bytecode` (места `0069`) |
| 4. Сборка | `scripts/build-plugin-engine.sh` и `--check`; модуль `crates/plugin_host/engine/plugin-engine.wasm` (1 706 785 байт для 0.4.0) и отметка `plugin-engine.inputs`; тест отметки; шаг `ci.sh`, где есть wasi-sdk; объект `libwit_bindgen_cabi_wasip3.a` сверяется с исходником на C при каждой сборке |
| 5. Хост | `crates/plugin_host`: `PluginHost` → `RunningPlugin` → `handlers()`; движок и компиляция при первом использовании в своём потоке, кэш wasmtime в каталоге настроек; экземпляр из исходников или байткода; задача экземпляра на пуле потоков хоста; срок на вызов (мягкий — QuickJS, жёсткий — эпоха по тикам исполнения), брошенный ждущий вызов, ловушка → новый экземпляр; плагин хоста в реестре ядра как `ThirdParty` |
| 6. Тесты | 24 теста хоста на заглушках в `crates/plugin_host/tests/plugins` (раздел 4) и пример-замер `examples/measures.rs` |
| 7. Политика | `plugin_host` → `plugin_api`, `core`; ядро от хоста не зависит (правило и тест); `cargo deny` из корня проходит |
| 8. Решение | `docs/decisions/0071-plugin-engine.md` |

## 3. Чем проверено

| Требование или пункт | Проверка | Результат |
| --- | --- | --- |
| AR-2, PL-1: выходы генератора совпадают с WIT | `cargo test -p webcyclone-plugin-api-bindgen --test bindings` (`*_match_the_wit_files`, 5 тестов) | ok |
| Генератор принимает 0.4.0 без переписывания | слияние `main`, `sh scripts/update-plugin-api.sh` | 5 выходов перегенерированы; менялась только таблица `THIRD_PARTY` (данные) и пределы двух новых обработчиков `tool-window-handler.table-rows`/`form` |
| PL-1: объявления — настоящий TypeScript | `sh scripts/check-plugin-sdk.sh <scratch>` (`tsc` 7.0.2) | образец проходит; 9 ошибок использования ловятся (опечатки в службе, объекте, обработчике, методе, поле; закрытые обработчик и служба; лишний вариант; недостающий аргумент); `secrets.delete` проходит. До перехода на объекты `tsc` поймал `function delete` |
| SEC-1: объявлено ровно открытое ядром | `pl1_sec1_the_sdk_declares_what_the_core_opens_to_third_party_plugins` | ok |
| PL-1, PL-17: плагин из двух модулей, службы в обе стороны | `calls::pl1_a_plugin_of_two_modules_calls_services_and_answers` | ok |
| AR-5, SEC-1: плагин хоста в реестре ядра как сторонний; команда через `Calls` читает настройку службой и меняет окно, текст окна возвращается через `Calls` | `registry::pl1_sec1_a_plugin_of_the_host_is_a_third_party_plugin_of_the_registry` | ok |
| PL-16: бесконечный цикл в событии (50 мс) и в команде | `limits::pl16_an_endless_loop_in_an_event_*`, `*_in_a_command_*`, `pl16_the_interrupt_cannot_be_caught_through_a_promise`, `registry::pl16_a_plugin_of_the_host_that_loops_*` | ok; экземпляр тот же |
| PL-16, REL-1: жёсткий срок эпохи, новый экземпляр | `pl16_rel1_code_out_of_reach_of_the_interrupt_*` | ok, `instances() == 2` |
| PL-16: рост памяти, рекурсия, ответ больше предела | `pl16_memory_*`, `pl16_deep_recursion_*`, `pl16_an_answer_larger_than_the_limit_*` | ok |
| REL-1: авария внутри движка | `rel1_an_abort_inside_the_engine_*` — код Rust движка исчерпал память экземпляра, `abort`; паника Rust в WASM кончается тем же `unreachable` (видел при отладке: «RefCell already borrowed» — ловушка с текстом из stderr движка) | ok |
| PL-17: изоляция | `pl17_two_plugins_do_not_see_the_globals_of_each_other` | ok |
| AR-4: сосед на одном потоке | `ar4_a_plugin_that_computes_does_not_keep_the_thread_of_its_neighbour` (`threads: 1`) | ok |
| Срок на задачу при нескольких вызовах | `pl16_each_of_two_calls_in_one_instance_has_its_own_limit` | ok: событие прервано по своему сроку, следующий вызов отвечает раньше, чем просыпается ждущая команда |
| PL-21: байткод, испорченный, подделанный | `sources::pl21_*` (3 теста) | ok |
| SEC-1, AG-6: `import` внутри плагина, коды и место | `pl1_sec1_imports_stay_inside_the_plugin` (`plugin.outside`, `plugin.npm-import`, `plugin.missing-file` с `source`) | ok |
| AG-6: исключение с местом | `pl16_an_exception_ends_the_call_with_its_place` (`place`, `source` в UTF-16 с нуля, стек в журнале) | ok |
| PL-16: пределы хоста = ядра; у каждого обработчика предел | `pl16_the_limits_of_the_host_are_the_ones_of_the_core`, `limits::tests::pl16_every_handler_of_the_world_has_a_limit` | ok |
| PL-17, QA-3: модуль собран из текущих исходников | `pl17_qa3_the_engine_module_is_built_from_the_current_sources`; `sh scripts/build-plugin-engine.sh --check` | ok |
| QA-3: воспроизводимость | копия входов в другом каталоге scratchpad, свой `target`, `--check` | те же байты; `strings` модуля: 0 путей `/Users`, `/private` |
| Вопрос 14 `0069` | сборка `wit_bindgen_cabi_wasip3.c` clang wasi-sdk 34 `-O2 -fPIC`, `llvm-objdump -s` по секциям | TYPE, IMPORT, FUNCTION, CODE, DATA, linking, reloc.CODE совпадают с готовым объектом; без `-fPIC` CODE иной (проверено дизассемблером) |
| AR-1: ядро от хоста не зависит | `cargo test -p webcyclone-app --test policy architecture` | ok |
| QA-3: лицензии | `cargo deny --locked check` из корня; `cargo deny` по `crates/plugin_engine` с `deny.toml` корня | ok, ok |
| Устойчивость под нагрузкой | `cargo nextest run -p webcyclone-plugin-host` 6 раз подряд при загрузке 10–30; тест промиса — 300 раз отдельно | 24/24 каждый раз; до правок срока по тикам и порядка «причина раньше закрытия канала» было 1–2 падения на прогон и зависание 1 из ~160 |
| Весь CI | `sh scripts/ci.sh` до слияния (2119 тестов) и после (2176) | ok, все шаги |

## 4. Новые тесты: что они говорят без правки

Проверено возвратом ошибки в код (временные правки сняты, модуль пересобран, байты совпали с прежними):

| Правка | Что упало |
| --- | --- |
| строка в каждом из трёх сгенерированных файлов, версия в `engine.wit` | 4 теста `*_match_the_wit_files`: «… does not match the WIT files, run `sh scripts/update-plugin-api.sh`» с первой разной строкой |
| `interrupted` хоста всегда «нет» | 3 теста циклов: «left: 2/3, right: 1» (экземпляр потерян ловушкой) и место ошибки |
| срок общий на экземпляр (самый поздний) | `pl16_each_of_two_calls_in_one_instance_has_its_own_limit` |
| `Continue` вместо `Yield` на тике | `ar4_a_plugin_that_computes_does_not_keep_the_thread_of_its_neighbour`: «a still runs when b has answered» |
| движок: принять сумму `0xFFFFFFFF`, разрешить голые имена, выключить предел ответа, убрать место исключения (одна сборка) | `pl21_forged_*`, `pl1_sec1_imports_*`, `pl16_an_answer_larger_*`, `pl16_an_exception_*` |
| строка в `crates/plugin_engine/src/lib.rs` без пересборки | `pl17_qa3_*`: «not built from the current sources: run sh scripts/build-plugin-engine.sh» и строки «now/recorded» |
| `notifications` убран из объявлений | `pl1_sec1_the_sdk_declares_*`: «namespace notifications: expected declared = true» |

Не проверены возвратом ошибки: `pl17_two_plugins_*`, `pl16_memory_*`, `pl16_deep_recursion_*`, `pl21_a_plugin_is_activated_from_bytecode_*`, `pl21_broken_bytecode_*`, `rel1_an_abort_*`, тесты реестра, `pl16_the_limits_of_the_host_are_the_ones_of_the_core`, `pl16_every_handler_*`, `ar1_the_core_does_not_see_the_host_of_plugins`.

## 5. Числа (`--release`, `examples/measures.rs`, загрузка машины 38, контракт 0.3.0)

| Что | Получено |
| --- | --- |
| Первое использование движка без кэша / из кэша wasmtime | 140,2 мс / 7,0 мс |
| Активация из исходника (новый экземпляр, модули исполняются), 100 раз | медиана 0,347 мс, худшая 0,584 |
| Активация из байткода | 0,264 / 0,348 мс |
| Перезагрузка: новый текст → первый ответ | 0,363 / 1,112 мс |
| Команда туда и обратно (с `console.log`), 1000 раз | 0,017 / 0,067 мс |
| Бесконечный цикл в событии при пределе 50 мс: вызов кончился через | 50,067 / 50,093 мс; экземпляр тот же |

Повтор после слияния 0.4.0 — раздел 9.

## 6. Что нужно следующим шагам

- Шаг 3–4: преобразователь TypeScript (`0072`) перед `load-source`; сверка методов объекта с вкладами при загрузке (`plugin.missing-handler`); учёт PL-18 из `RunningPlugin::log`/`last_exception`; `plugin.toml`, поиск, ленивая активация, перезагрузка (новый `RunningPlugin` с новым кодом — 0,36 мс). `plugin_host` тогда зависит от `plugin_typescript` — строка в `architecture.rs`.
- Шаг 5: проверка разрешений — в сгенерированной пересылке служб (`bridge.rs`, одно место на функцию).
- Шаг 10: заморозка — `PluginHost::compile`, `engine_sha256()`; `source` ошибок по снимку исходников.
- Шаг 13: замеры — сценарии из `examples/measures.rs`.

## 7. Новые зависимости и `cargo deny`

| Пакет | Версия | Лицензия | Кому |
| --- | --- | --- | --- |
| `wasmtime` | 51.0.0 | Apache-2.0 WITH LLVM-exception | хост (общая строка со станцией TypeScript) |
| `wasmtime-wasi`, `wasmtime-wasi-io` | 51.0.0 | Apache-2.0 WITH LLVM-exception | хост: WASI 0.2 без прав |
| `rustix-linux-procfs` | 0.1.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | через `wasmtime-wasi` |
| `async-executor` 1.14, `futures-util` 0.3.34, `sha2` | — | MIT OR Apache-2.0 | уже в графе |
| `rquickjs` (+`-core`, `-sys`) | 0.15.0 | MIT | модуль-движок (WASM) |
| `wit-bindgen` | 0.63.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | модуль-движок (WASM) |

Над `main` в графе рабочего пространства — 3 новых пакета; от начала ветки (до станции TypeScript) — 47. `cargo deny --locked check` из корня — `advisories ok, bans ok, licenses ok, sources ok`; граф движка (50 пакетов) — тоже ok.

## 8. Что не сделано и не проверено

- Пакеты модуля-движка не перечислены в `THIRD_PARTY_LICENSES.md` (он строится по графу рабочего пространства) — строка в backlog.
- `list<u8>` из `Uint8Array` читается по байту (быстрое чтение — `unsafe`) — backlog.
- `source` у ошибок плагина из байткода пуст (нет текстов).
- Объект `libwit_bindgen_cabi_wasip3.a` не подменён своим, а проверен (раздел 3): подмена требует управлять порядком связывания `wasm-ld`.
- Брошенный вызов, ждущий промис, который никогда не разрешится, остаётся задачей в экземпляре до его конца: wasmtime 51 не отменяет задачу гостя при сбросе `call_concurrent`.
- Не проверено: другая машина (воспроизводимость — только другой каталог на этой), Windows и Linux; память на экземпляр после слияния (проба: 0,40–0,46 МиБ); проверка `tsc` в CI (нужна сеть).

## 9. Проверка после слияния

- `sh scripts/ci.sh` из корня после `git merge main` и перегенерации: все шаги, 2176 тестов прошли, 10 пропущены (как в `main`), повторных прогонов не было; до слияния — так же, 2119 тестов. Шаг «engine module of the plugins» пересобрал модуль и сравнил байты.
- `sh scripts/check-plugin-sdk.sh` на объявлениях 0.4.0 — раздел 3.
- Замеры на 0.4.0 (`--release`, загрузка 11): без кэша 167,1 мс, из кэша 7,7 мс; активация из исходника 0,344 / 0,664 мс, из байткода 0,276 / 0,385 мс; перезагрузка 0,349 / 0,513 мс; вызов 0,016 / 0,036 мс; цикл в событии при пределе 50 мс — 50,066 / 50,085 мс, экземпляр тот же.

## 10. Вопросы владельцу

1. Пакеты внутри модуля-движка (`rquickjs`/quickjs-ng, `wit-bindgen`) — добавить их лицензии в `THIRD_PARTY_LICENSES.md` вторым прогоном `cargo about` по `crates/plugin_engine`? Рекомендую да (QA-3).
2. Готовый объект `libwit_bindgen_cabi_wasip3.a` проверяется своим исходником при каждой сборке, но связывается готовый. Достаточно ли этого вместо подмены? Рекомендую да: код совпадает побайтно.
3. Импорт `engine-host.started` (рукопожатие номера вызова) добавлен к списку задания — без него срок был бы общим на экземпляр. Принять?
