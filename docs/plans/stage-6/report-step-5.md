# Этап 6, шаг 5: SDK, закрытый набор и загрузка Rust-версии

Дата: 2026-12-13. Ветка `s6-guest`, начата на `main` (`f7c74da0`). Требования: AG-12…AG-14, AG-16, AG-17, AG-6, AG-9, PL-14, PL-16…PL-18, SEC-1, SEC-2, UI-10, AR-2, AR-4, QA-3. Запись решения — `docs/decisions/0126-rust-sdk-and-module-loading.md`. Основа: `0124` с дополнением, `0125`, план `docs/plans/stage-6.md`, пробы гостя и тулчейна. Код пробы взят из `s6-probe-guest` по частям, не вливанием: шва `lifecycle/ported.rs`, отката `lazy.rs::after_error` и выбора кода в `replays.rs` здесь нет.

## 1. Правки общих файлов

| Файл | Правка | Почему |
| --- | --- | --- |
| `Cargo.toml`, `Cargo.lock` | `wit-bindgen-core`, `wit-bindgen-rust` 0.63.0 — dev-зависимости `webcyclone-plugin-api-bindgen` (генератор привязок SDK); с ними в замке `wit-parser`, `wit-component`, `wasm-metadata`, `wasm-encoder`, `wasmparser` 0.262 и `prettyplease` 0.3. `cargo` при добавлении сдвинул `gix-imara-diff` с `hashbrown` 0.16.1 на 0.17.2 — вернула 0.16.1 руками, чтобы граф продукта не менялся; `--locked` замок принимает | Тест свежести привязок пишет их той же библиотекой, что и макрос |
| `crates/plugin_host/Cargo.toml` | `bytes`, `tokio` (только трейт `AsyncWrite`), `flate2`, `tar` — все уже в дереве, те же версии | Хвост stderr для `wasmtime-wasi`; архив набора |
| `crates/core/src/operations.rs`, `crates/ui/src/operations.rs`, `crates/ui/locales/en.toml` | `CoreText::CompilingPlugin { name }` — «Compiling the version in Rust of %{name}» | Индикатор операций при компиляции модуля (`0115`) |
| `crates/plugin_api/bindgen/tests/bindings/*` | Новый выход `sdk.rs` (обработчики и привязки SDK); `world::is_event` — правило «событие без слушателя», общее с генератором движка (его вывод не изменился); `engine::rust_type_in`; генератор моста пишет `impl Size` для каждого типа мира | AR-2 |
| `crates/plugin_host/src/generated.rs` | Перегенерирован: 141 реализация `Size` | `call.too-big` для модулей |
| `scripts/update-plugin-api.sh` | + архив набора и замок копии после привязок SDK | Как прочие выходы WIT |
| `scripts/ci.sh` | Шаг «modules in Rust of the tests (AG-13, QA-3)»: `scripts/build-rust-modules.sh --check`, если есть цель `wasm32-wasip2` и `wit-bindgen` 0.63.0 в реестре; иначе сообщение (тест отпечатков идёт всегда) | Как шаг модуля-движка |
| `crates/app/tests/policy/writes.rs` | `crates/plugin_host/src/set/mod.rs` в списке мест, что пишут мимо `core::writes`, с причиной: набор раскладывается из вшитого архива целиком или никак (одно переименование) и заново при следующей сборке — как кэш байткода (`lifecycle/bytecode.rs`) | Политика REL-1 нашла запись в первом прогоне `ci.sh` |
| `.gitattributes` | `crates/plugin_host/set/vendor/** -text` | Пакет crates.io побайтно |
| `crates/plugin_host/src/lifecycle/{mod,lazy,project}.rs` | Тестовый шов `ProcessPlugins::run_module_for_test`, `ProjectPlugins::running` (оба `#[doc(hidden)]`) | Раздел 7 записи решения; заменяет шаг 6 |

Не менялись: контракт и его версия, `CHANGELOG.md`, `GUIDE.md`, `control_api`, страницы `docs/agent`, модуль-движок, `deny.toml`, `about.toml`, `THIRD_PARTY_LICENSES.md`.

## 2. Что сделано

**А. SDK и набор**

1. **SDK** `crates/plugin_sdk` (`webcyclone-plugin-sdk` 0.1.0, вне рабочего пространства): `lib.rs` руками (313 строк: `Plugin`, `export!`, рукопожатие и мягкое истечение, журнал, `error`, `limits`, документация переноса), `handlers.rs` (генератор, 30 обработчиков, строитель и `Guest` 11 интерфейсов), `bindings.rs` (генератор библиотекой `wit-bindgen-rust` 0.63.0, 2,1 МБ, закрыт). Имена методов строителя совпадают с пробой — перенос `acme.todo` не менялся.
2. **Файл привязок и обработчиков** — в репозитории, тесты свежести `bindgen ar2_ag12_*`, обновление — `scripts/update-plugin-api.sh`.
3. **Закрытый набор** — `crates/plugin_host/set/` (`wit-bindgen` 0.63.0 без скрипта сборки, готовый объект, шаблоны копии) и SDK; едет архивом `crates/plugin_host/set.tar.gz` (261 321 байт) внутри хоста; `plugin_host::set::lay_out` раскладывает и проверяет побайтно. **Находка и правка:** SDK зависимостью по пути давал байты модуля, зависящие от каталога набора (3 каталога из 8); теперь SDK — пакет каталожного источника `vendor/`, 12 из 12 сочетаний каталогов дают один модуль (запись решения, раздел 2).
4. **Образцовые модули** — `crates/plugin_host/tests/rust_guest/modules/`: исходники и 7 модулей, `scripts/build-rust-modules.sh` (+`--check` в `ci.sh`), сборка `cargo` из архива набора без сети и без компоновщика машины.

**Б. Загрузка**

5. `Code::Module(Module { sha256, bytes })`, компиляция на своём потоке с операцией процесса, кэш по SHA-256; пределы, разрешения, запись, учёт — те же пути, что у движка.
6. **WASI закрыт хостом**: одно связывание для движка и модулей без `wasi:filesystem` и `wasi:sockets`; явные запреты в контексте экземпляра; модуль с такими импортами — `plugin.module-refused` с именем интерфейса.
7. **`call.too-big`** для модуля считает хост по правилам движка.
8. **Паника**: место — в `api-error.source` (`rust/src/…`, строка и столбец), в тексте — только строка паники («the plugin wrote»); stderr экземпляра — хвост 16 КиБ, запись не отказывает. Нехватка памяти — `plugin.out-of-memory`, как у JavaScript.
9. **Отказы**: не компонент, не плагин мира, чужие байты — `plugin.module-refused`; другая версия контракта или мира движка — `port.other-contract` (точное сравнение).
10. **Тестовый шов** (вместо ворот шага 6): `ProcessPlugins::run_module_for_test`; к нему `ProjectPlugins::running` и `PluginHost::compiled_modules` для проверок.

## 3. Что изменилось против пробы

| В пробе | Здесь | Почему |
| --- | --- | --- |
| Компиляция компонента в задаче экземпляра, без индикатора | Свой поток, операция `CompilingPlugin`, кэш 32 модулей | AR-4, `0115` |
| `add_to_linker_async` — весь WASI; закрыто умолчаниями | Связывание без файлов и сокетов, явные запреты | `0124`, решение 8 |
| stderr — первые 64 КиБ, в тексте ловушки до 2000 символов stderr | Хвост 16 КиБ, в тексте — только строка паники, место в `source` | `0125`; `eprintln!` за жизнь плагина больше не ломает экземпляр |
| `call.too-big` у модуля не считался | Считает хост | PL-16 |
| Модуль под 0.4.1 хост 0.4.2 принимал (семвер wasmtime) | `port.other-contract` | Риск 6 плана, `0125` |
| SDK по пути, привязки макросом или файлом пробы | Пакет источника, файл из генератора репозитория | Повторяемость байтов; AR-2 |
| `acme.wasi` с файлами и сетью | `wasi-probe` без них, `wasi-files` и `wasi-network` отказываются при загрузке | Связывание без файлов и сети |
| Шов `ported.rs` с откатом и памятью отката | Только выбор модуля для тестов | Откат — шаг 7 |

## 4. Требование → чем проверено

Новые тесты: `cargo test -p webcyclone-plugin-host --test rust_guest` (21), `--test recording rust_guest::` (2), `--lib set:: size:: stderr::` (8); `cargo test -p webcyclone-plugin-api-bindgen --test bindings ar2_ag12` (2). Все проходят.

| Требование | Тест | Что держит |
| --- | --- | --- |
| AR-2, AG-12: SDK из того же WIT | `bindgen ar2_ag12_the_handlers_of_the_rust_sdk_match_the_wit_files`, `…_the_bindings_…` | Файлы SDK — вывод генераторов |
| AG-13, QA-3: набор в приложении = репозиторий | `plugin_host set::tests::ag13_qa3_the_archive_of_the_set_is_the_files_of_the_repository` | Файл за файлом; `build.rs` и `target/` в наборе нет; замок копии называет SDK по контрольной сумме |
| AG-13, SEC-2: разложенное = вшитое | `set::tests::ag13_sec2_the_laid_out_set_is_byte_for_byte_the_archive` | Каждый файл побайтно; изменённый, удалённый, добавленный файл и ссылка найдены и разложены заново; прежний набор удалён; временных каталогов не остаётся |
| AG-13: копия собирается с набором | `set::tests::ag13_the_copy_is_built_with_the_set`, `…_the_archive_of_the_same_files_is_the_same` | Шаблоны копии, настройки `cargo`, флаги; детерминированный архив |
| QA-3: модули из исходников и набора | `rust_guest modules::qa3_ag13_the_modules_are_built_from_their_sources_and_the_set`; `scripts/build-rust-modules.sh --check` | Отпечатки; байты в новом каталоге |
| AG-14, PL-17: модуль — плагин хоста | `rust_guest ag14_pl17_a_module_in_rust_loads_and_answers_as_a_plugin_of_the_host` | Верхний уровень, методы, команда, событие без слушателя, `plugin.missing-handler`, журнал |
| PL-14, SEC-1: отказ разрешения | `rust_guest pl14_sec1_a_service_a_module_may_not_call_is_refused_as_for_its_typescript` | `permissions.not-granted` с местом, как у TS |
| UI-10, AR-4: компиляция | `rust_guest ui10_ar4_a_module_is_compiled_once_and_shown_meanwhile` | Операция во время компиляции, одна компиляция на байты |
| AG-14: отказ модуля | `rust_guest refusals::ag14_a_module_that_is_not_a_plugin_of_the_world_is_refused`, `…ag14_pl4_a_module_of_another_version_of_the_contract_is_refused` (0.4.0, 0.4.2, 0.5.0), `…ag14_sec2_a_module_whose_bytes_are_not_the_checked_ones_is_refused` | Код, текст, ноль экземпляров, каждый вызов — тот же отказ |
| SEC-1: WASI | `refusals::sec1_a_module_that_imports_files_or_sockets_of_wasi_is_refused`; `wasi::sec1_a_rust_guest_sees_no_environment_and_no_arguments`, `…starts_no_program_and_no_thread`, `…the_standard_streams_of_a_rust_guest_lead_nowhere`, `…has_the_clocks` | Нет файлов и сети (не связываются), окружения, аргументов, программ, потоков; stdin пуст, stdout — сток, stderr берёт всё |
| AG-6, AG-16: паника | `failures::ag6_ag16_a_panic_ends_the_instance_with_its_place_in_the_source`, `…ag6_the_error_of_a_panic_has_its_line_and_not_the_stderr_of_the_plugin`, `…ag6_a_module_that_writes_to_its_stderr_lives_on`, `wasi::ag16_temp_dir_of_the_standard_library_panics_in_a_rust_guest`; `stderr::tests::*` | Место, строка, память экземпляра потеряна; мегабайт stderr не в тексте; `eprintln!` не губит экземпляр; место в `std` — без `source` |
| PL-16: срок | `failures::pl16_a_module_that_computes_past_its_limit_is_stopped_with_a_trap`, `…waits_past_its_limit_is_stopped_softly` | Ловушка эпохи — новый экземпляр; ожидание — мягко на `.await` SDK, экземпляр жив |
| PL-18: память | `failures::pl18_a_module_that_takes_memory_past_its_limit_ends_with_out_of_memory`; `stderr::tests::pl18_…` | `plugin.out-of-memory`, память не выше предела |
| PL-16: стек | `failures::pl16_a_module_that_recurses_without_end_ends_with_a_trap` | Ловушка, новый экземпляр |
| PL-16: `call.too-big` | `failures::pl16_the_host_counts_what_a_module_answers`; `size::tests::pl16_…` | Ровно предел проходит, байт сверху — отказ с текстом движка, экземпляр жив |
| AG-14: запись TS на модуле | `recording rust_guest::ag14_the_recording_of_the_typescript_replays_against_the_module` | 10 из 10 без расхождений; паникующая и «считающая лишнюю» версии не проходят |
| AG-9, AG-17: запись и учёт модуля | `recording rust_guest::ag9_ag17_a_module_is_recorded_and_counted_as_its_typescript` | Модуль исполняет замороженный плагин; его запись воспроизводится на TS без расхождений; `calls` и `code_time` растут |

## 5. Мутации

Каждая мутация: копия файла, одна правка, один тест, возврат файла из копии и `touch` (скрипт `mutate.py` в scratchpad станции; M28 — своим скриптом: правка SDK, архив и модули пересобраны из неё, затем архив, замок и модули возвращены из копий и сверены по SHA-256). Все 29 пойманы; две потребовали второго круга (ниже).

| № | Слой | Правка | Тест, который упал |
| --- | --- | --- | --- |
| M1 | `handlers.rs` SDK = генератор | `API_VERSION` → `0.4.9` | `bindgen ar2_ag12_the_handlers_…` |
| M2 | `bindings.rs` SDK = генератор | строка заголовка `wit-bindgen` 0.63.1 | `bindgen ar2_ag12_the_bindings_…` |
| M3 | архив = репозиторий | `VERSION` SDK → `0.1.1` | `set::tests::ag13_qa3_…` |
| M4 | целостность: лишний файл | `found.len() != files.len()` → `<` | `set::tests::ag13_sec2_…` (во втором круге: в первом лишний `build.rs` ловило сравнение путей, тест получил файл, который сортируется последним) |
| M5 | старые наборы удаляются | условие удаления `&& false` | `set::tests::ag13_sec2_…` |
| M6 | флаги набора | `-L native=` на `vendor/` | `set::tests::ag13_the_copy_…` |
| M7 | архив детерминирован | без сортировки путей | `set::tests::ag13_the_archive_of_the_same_files_…` |
| M8 | правила размера | 8 на элемент списка → 0 | `size::tests::pl16_…` |
| M9 | последняя паника | `rfind` → `find` | `stderr::tests::ag6_the_place_…` |
| M10 | хвост stderr | без обрезки | `stderr::tests::ag6_the_stderr_keeps_its_end` |
| M11 | загрузка модуля | `load-source` → `load-bytecode` | `rust_guest ag14_pl17_…` |
| M12 | кэш по SHA-256 | поиск в кэше никогда не находит | `rust_guest ui10_ar4_…` |
| M13 | операция компиляции | операция не начинается | `rust_guest ui10_ar4_…` |
| M14 | версия контракта | сравнение версий выключено | `refusals::ag14_pl4_…` |
| M15 | проверенные байты | сравнение SHA-256 выключено | `refusals::ag14_sec2_…` |
| M16 | отказ импортов WASI по имени | список интерфейсов — чужие имена | `refusals::sec1_a_module_that_imports_…` (отказ остаётся — связывание, — но без имени интерфейса) |
| M17 | место паники в `source` | `source` не ставится | `failures::ag6_ag16_…` |
| M18 | в тексте только строка паники | в текст весь stderr | `failures::ag6_the_error_of_a_panic_…` |
| M19 | запись в stderr не отказывает | хвост отказывает, когда полон (как прежний буфер 64 КиБ) | `failures::ag6_a_module_that_writes_…` (во втором круге: в первом моя мутация заперла мьютекс дважды и повесила тест; его процесс я сняла по PID, результат не засчитан) |
| M20 | нехватка памяти | строка аллокатора не читается | `failures::pl18_…` |
| M21 | предел ответа | `>` → `>=` | `failures::pl16_the_host_counts_…` |
| M22 | нет окружения | `inherit_env()` | `wasi::sec1_…no_environment…` |
| M23 | stdin закрыт | stdin с байтом | `wasi::sec1_the_standard_streams_…` |
| M24 | место только в файлах плагина | любое место — плагина | `wasi::ag16_temp_dir_…` |
| M25 | отпечатки модулей | строка в `acme-todo/src/scan.rs` (во втором круге: якорь первого был не единственным) | `modules::qa3_ag13_…` |
| M26 | шов теста выбирает модуль | модуль не выбирается | `recording rust_guest::ag9_ag17_…` (модуль не работает) |
| M27 | учёт времени кода модуля | счётчик не дан модулю | `recording rust_guest::ag9_ag17_…` (`code_time` не растёт) |
| M28 | мягкий срок SDK на `.await` | проверка `interrupted` при опросе убрана из SDK | `failures::pl16_…stopped_softly` (вызов снял хост: «waited past its limit») |
| M29 | правило «событие без слушателя» генератора SDK | событие → `None` | `bindgen ar2_ag12_the_handlers_…` |

Не мутировались, и почему:

- Явные запреты WASI в контексте (`allow_tcp(false)`, `allow_udp(false)`, `allow_ip_name_lookup(false)`, проверка адресов): модуль с сокетами не связывается, до них не доходит — второй слой, тестом не виден.
- `stdout` — сток: мутация на `inherit_stdout()` не уронила бы тест (запись проходит и так).
- Отказ разрешения (`pl14_sec1_…`): слой проверки разрешений — общий с TypeScript (мост), его держат тесты хоста этапов 4–5.
- Ловушка эпохи, глубина стека: слои хоста, общие с движком.
- Запись TS на модуле (`recording rust_guest::ag14_…`): отрицательные примеры встроены — две сломанные версии порта отказаны тем же тестом.

## 6. CI

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` — **пятый прогон: все шаги прошли** (тесты 3273 из 3273, 17 пропущены как всегда; шаг «modules in Rust of the tests» — 23 с, байты 7 модулей совпали). Средняя загрузка машины 17–46 от соседних станций. Прогоны до него:

| Прогон | Чем кончился | Что сделано |
| --- | --- | --- |
| 1 | `application examples::pl16_qa2_ar4_the_examples_follow_typing_in_a_long_file_within_the_limit`: событие `acme.todo` вышло за 50 мс (загрузка 46) | Известный нестабильный под нагрузкой (`backlog.md`, 2026-12-11); отдельно 3 из 3 прошёл |
| 2 | `app policy writes::rel1_every_write_of_the_product_goes_through_the_core`: раскладка набора пишет мимо `core::writes` | **Моя ошибка**; `set/mod.rs` внесён в исключения политики с причиной (раздел 1); затем все 3273 теста рабочего пространства с `--no-fail-fast` прошли |
| 3 | `plugin_host points ag8_project_handler`: пункт строки состояния не появился за 30 с | Известный нестабильный под нагрузкой (`backlog.md`, 2026-12-09); отдельно 3 из 3 прошёл |
| 4 | Тесты прошли; на шаге «clippy of the app without the built-in plugin terminal» система отказала в записи `.rmeta` в `target` («Operation not permitted») | Отказ средства защиты машины, не кода; повторила ту же команду — прогон 5 |
| 5 | Все шаги прошли | — |

Не запускались: `--benchmark` (тесты в настоящих окнах и замер) — как обычно для станции.

## 7. Числа

Машина разработки, нагрузка соседних станций — средняя загрузка 17–32 (`uptime`), поэтому времена — верхние оценки.

| Что | Число | Как получено |
| --- | --- | --- |
| Набор внутри приложения | Архив `set.tar.gz` — **261 321 байт**, вшивается одним куском (`include_bytes!`): на столько вырастет бинарник, когда приложение начнёт раскладывать набор (шаг 4); код раскладки — сотни строк, `flate2` и `tar` в приложении уже были (`core::archive`). **Сейчас рост 0**: в продукте `plugin_host::set` ещё никто не зовёт, и компоновщик архив выбрасывает — в отладочном `target/debug/webcyclone` (326 МБ) его байтов нет, модуль-движок есть | Поиск байтов архива: в тестовом бинарнике `plugin_host` — есть, со смещения 38 566 179; в бинарнике приложения — нет |
| Набор в развёрнутом виде | 2,5 МБ, 56 файлов: SDK 2,2 МБ (из них `bindings.rs` 2,1 МБ), `wit-bindgen` 0,43 МБ, объект 500 байт, шаблоны копии | `du`, `find` по разложенному архиву |
| Холодная сборка образцового плагина (`acme-todo`) из разложенного набора | 4,1 / 5,6 / 10,2 с (три новые копии подряд; первая — с первым запуском `rustc` после паузы) | `cargo build --offline --locked --release` как в скрипте модулей |
| Сборка после правки `src/lib.rs` | 2,5 / 3,1 / 3,8 с | то же, в тех же копиях |
| Все 7 модулей скриптом (каждый — холодная копия) | 25 с | `time sh scripts/build-rust-modules.sh` |
| Байты модуля в разных каталогах | один SHA-256 (`2aaa6f17…`) в 12 сочетаниях каталога набора и копии; до правки SDK-пакета — 3 варианта на 8 каталогов набора | `one.sh` в scratchpad |
| Компиляция компонента wasmtime, `acme_todo.wasm` (384 093 байта) | первый экземпляр вместе с компиляцией 0,45–0,93 с; следующий плагин тех же байтов 3–5 мс; другой хост с кэшем wasmtime на диске 26–35 мс | `rust_guest measures::measure_the_compilation_of_a_module` (`--ignored --nocapture`), **отладочная сборка тестов**, три прогона |
| То же, `faults.wasm` (267 803 байта) | 0,30–0,35 с; 2–3 мс; 18 мс | то же |
| Размеры модулей | `acme_todo` 384 КБ, `faults` 268 КБ, `wasi_probe` 312 КБ | `ls -l` |
| Генератор привязок SDK в тестах | +5 пакетов семейства `wit-parser` 0.262 и `prettyplease`, сборка теста `bindgen` +9 с с нуля | `cargo test` после добавления |

## 8. Не сделано и не проверено

- **Лицензии набора.** Набор несёт исходник `wit-bindgen` 0.63.0 с его файлами лицензий (`LICENSE-APACHE`, `LICENSE-MIT`, `LICENSE-Apache-2.0_WITH_LLVM-exception`), а модули, которые соберёт человек, — его скомпилированный код. `cargo about` видит только граф рабочего пространства (dev-зависимости он пропускает): ни `wit-bindgen` 0.63.0 набора, ни крейты модуля-движка (QuickJS, `rquickjs`, тот же `wit-bindgen`) в `THIRD_PARTY_LICENSES.md` нет — это и прежде было так для движка. Вопрос 3.
- **Аргументы служб модуля** под `call.too-big` не считаются (у движка считались). Вопрос 4.
- **Явные запреты WASI в контексте** (`allow_tcp(false)` и прочие) тестом не ловятся: модуль с сокетами отказывается раньше, при связывании; это второй слой, мутация его не видна (раздел 5).
- **stdout «никуда»** проверен только тем, что запись проходит; что байты не попали в поток приложения, тест не видит.
- **Числа компиляции wasmtime** — в отладочной сборке тестов (раздел 7); в выпуске приложения не мерила (выпуск не собирала).
- **Рост бинарника** не измерен сравнением двух сборок приложения: пока набор в продукте никто не раскладывает, архива в бинарнике нет; число раздела 7 — размер архива, который вшивается одним куском (проверено на тестовом бинарнике хоста).
- **Сборка под песочницей** здесь не проверялась: это шаг 4; скрипт модулей собирает без песочницы (свои исходники).
- **Проба «горячего» включения** (команды верхнего уровня новой версии уходят старой) — здесь обойдена в тесте (версия успокоена перед перезагрузкой), как в пробе; правило «включение сначала снимает прежнюю версию» — шаг 6.
- Не переносила тесты замеров пробы (`measures.rs`, `table_of_faults`) и тест «0.4.1 в хосте 0.5.0 со стабами» — их заменил тест версий выше.
- Полный Xcode вместо CLT, Linux, Windows, Intel — не проверялось.

## 9. Вопросы оркестратору и владельцу

1. **Сборщик и смена набора.** `cargo` считает пакет источника неизменным по его версии; SDK нового набора — та же 0.1.0 (с другой контрольной суммой). Чтобы копия плагина не собралась со старым скомпилированным SDK, сборщик шага 4 должен держать `target/` копии на один набор: (а) **рекомендую**: каталог `target` копии с именем по `set::sha256()` (или удалять `target/`, когда набор сменился); (б) версия SDK из SHA набора (`0.1.0+<sha>`) — метаданные версии `cargo` не различает, не поможет; (в) положиться на контрольную сумму в замке — не проверено, что `cargo` пересобирает по ней.
2. **Имя SDK как пакета crates.io.** Пакет каталожного источника называется `webcyclone-plugin-sdk` и в замке копии отмечен как пакет crates.io. Сборка всегда офлайн и с заменой источника, поэтому настоящий crates.io не читается никогда. Варианты: (а) **рекомендую**: так и оставить, проверка — тест копии и `--offline --locked` сборщика; (б) занять имя на crates.io пустым пакетом, чтобы его не занял другой (сеть и учётная запись владельца — только его словом); (в) вернуть путь — и с ним зависимость байтов от домашнего каталога.
3. **Лицензии гостевого кода.** Набор несёт исходник `wit-bindgen` 0.63.0 с его лицензиями, модуль-движок — QuickJS, `rquickjs`, `wit-bindgen`; `THIRD_PARTY_LICENSES.md` их не называет (его делает `cargo about` по графу рабочего пространства). Варианты: (а) **рекомендую**: отдельной задачей — раздел «код в модулях WASM и наборе» в `THIRD_PARTY_LICENSES.md` из `Cargo.lock` модуля-движка и набора (`cargo about` в их каталогах) и проверка в `update-licenses.sh --check`; (б) оставить как есть — лицензии `wit-bindgen` лежат в наборе рядом с исходником.
4. **`call.too-big` и аргументы служб.** У движка предел ответа держал и то, что плагин даёт службе. Для модуля хост считает только ответ обработчика. Варианты: (а) **рекомендую**: так оставить — у служб свои пределы (`storage.too-big`, `documents.too-big`…), память модуля ограничена его пределом; (б) считать и аргументы служб модуля — правка генератора моста, по проверке на вызов службы.
5. **Точная версия контракта.** Модуль 0.4.1 хост 0.4.2 не берёт (`port.other-contract`), хотя wasmtime связал бы его по semver. Так велит риск 6 плана и `0124` (новый обработчик несовместим), но и чисто добавочное изменение контракта (новая служба) потребует повторной фиксации всех плагинов. Варианты: (а) **рекомендую**: точное сравнение — повторная фиксация проверяет записи заново; (б) принимать модули той же младшей версии без новых обработчиков — сложнее и в воротах (шаг 6), и в тексте для агента.
6. **WASI движка.** Движок связан с тем же узким WASI, что и модули (без файлов и сокетов) — он их и не импортировал. Если оркестратор хочет держать движок на прежнем связывании, это одна строка; рекомендую оставить одно.

## 10. Что нужно шагам 3, 4, 6, 7

| Шаг | Что взять | Где |
| --- | --- | --- |
| 3 (проект и задача) | Документация SDK для агента — `//!` и `///` в `crates/plugin_sdk/src/lib.rs` и `handlers.rs` (соответствие TypeScript → Rust, отличия, правило «исключение → `Err`»); имена методов строителя — из WIT, `Handlers::new().command_run(run)`; заготовка `src/lib.rs`: `use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError}`, тип с `impl Plugin`, `webcyclone_plugin_sdk::export!(…)`. Исходник SDK для чтения агентом — `Set::sdk()` после `set::lay_out` (`bindings.rs` 2,1 МБ читать не нужно: тексты служб — в `api`, это WIT) | `crates/plugin_sdk`, `plugin_host::set` |
| 4 (сборка) | `plugin_host::set::lay_out(<данные>/…)` → `Set`; `Set::cargo_toml()`, `cargo_lock()` — в копию как есть; `Set::cargo_config()` — аргументы `--config`; `Set::rustflags()` — в `build.rustflags` вместе с `--remap-path-prefix` копии; модуль — `set::MODULE` (`target/wasm32-wasip2/release/plugin.wasm`). Профиль песочницы читает каталог набора (`Set::dir()`); исполнять из `target` нечего — набор не компилирует ничего для машины (проверено скриптом модулей: компоновщик машины — несуществующий путь). `target/` копии — на один набор (вопрос 1). Образец вызова `cargo` — `scripts/build-rust-modules.sh` | `crates/plugin_host/src/set/mod.rs` |
| 6 (ворота) | `Code::Module(Module::new(<SHA-256 из записи ворот>, <байты из папки>))`; отказы хоста — `plugin.module-refused`, `port.other-contract` (их коды — причина `stale`); выбор кода — в `Lazy::make_frozen` вместо `ProcessPlugins::run_module_for_test` (удалить шов и `lifecycle::TestModules`); воспроизведение на модуле — `Replays { code: Code::Module(…), … }`, как тест `recording rust_guest::ag14_…`; при включении сначала снимать прежнюю версию (проба гостя, вопрос 7) | `crates/plugin_host/src/lifecycle/lazy.rs`, `replays.rs` |
| 7 (откат) | Ошибки модуля в работе: `plugin.trap` с `source` (место паники в `rust/src/…`) — причина `fell-back`; `plugin.out-of-memory`, `call.timeout` (ловушка эпохи), `plugin.stack-overflow`/`plugin.trap` (стек); экземпляр после них новый (`RunningPlugin::instances`), признак модуля — `RunningPlugin::is_module()`. Отказ модуля при загрузке (`failed` плагина) — тоже повод вернуться к TS | `crates/plugin_host/src/instance.rs` (`trap_error`), `lib.rs` |
