# Этап 6, шаг 4а: тулчейн и сборщик под песочницей

Дата: 2026-12-13. Ветка `s6-build`, начата на `main` (`f7c74da0`). Требования: AG-13, AG-5, AG-6, SEC-1, SEC-2, SEC-3, REL-1, AR-4, UI-10, QA-2. Запись решения — `docs/decisions/0127-rust-toolchain-and-build.md`. Основа: план `docs/plans/stage-6.md` (решение 3), решения владельца `0124` с дополнением, формы `0125`, проба `docs/plans/stage-6/probe-toolchain.md`.

## 1. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/core/Cargo.toml`, `Cargo.lock` | Зависимость `serde_json` (сообщения `cargo`); примеры `install_rust_toolchain`, `build_port` (признак `testing`) |
| `crates/core/src/processes/tests.rs` | Одна аннотация типа `Vec<u8>`: с `serde_json` в графе ядра `assert_eq!(Vec<u8>, Vec<_>)` стал неоднозначным |
| `crates/core/src/downloads.rs` | Вход без вклада плагина `NetworkDownloads::fetch_pinned` и `pinned_place`; ожидание чужой загрузки вынесено в `Inner::turn` (поведение `fetch` то же); `on_thread`, `unique`, `RemoveOnDrop`, base64 — `pub(crate)` |
| `crates/core/src/operations.rs`, `crates/ui/src/operations.rs`, `crates/ui/locales/en.toml` | `CoreText::InstallingRust { version }`, `CoreText::BuildingPort { name }` и их строки индикатора |
| `crates/core/src/permissions.rs` | `PERSON_ONLY_COMMANDS` 19 → 20: `app.download-rust-compiler` |
| `crates/control_api/src/policy.rs`, `docs/agent/closed.md` | Строка `person(...)` для той же команды (`CLOSED` 55 → 56); страница «закрытое» перегенерирована |
| `crates/core/src/lib.rs` | Модули `rust_toolchain`, `rust_build` (публичные) |
| `crates/app/src/projects.rs` | В `Process` — `rust_toolchain` и `rust_fetch` (`LateFetch`): ответы человека читаются при запуске процесса вместе с доверием и разрешениями; `rust_build::begin()` при запуске; `rust_build::quit()` и `rust_toolchain.quit()` в `on_app_quit` |
| `crates/app/src/application.rs` | `Application::rust_toolchain`; на проект — уведомление и команда вопроса |
| `crates/app/src/plugin.rs`, `crates/app/locales/en.toml` | Команда `app.download-rust-compiler` («Download the Rust Compiler…»), уведомление `app.rust-compiler-needed` с кнопкой, тексты диалога `[rust_compiler]` |
| `crates/app/tests/application/{keymap,startup,scenario}.rs` | Новая команда Find Action: строка «без клавиш» с причиной, строка списка действий ядра, ещё одна группа `ways!` (538 пар места и действия) |
| `scripts/ci.sh` | Шаг «toolchain of Rust for the tests of the builds of ports (AG-13)» и строка в конце, если тесты на настоящем тулчейне пропущены (раздел 6) |
| `.config/nextest.toml` | Свой предел времени для теста двух сборок без конца (раздел 5) |
| `deny.toml`, контракт, API управления, `docs/agent` кроме `closed.md` | Не менялись |

Новые файлы: `crates/core/src/rust_toolchain.rs` и `rust_toolchain/{consent,install,tests}.rs`, `toolchain.toml`, `channel-rust.toml`; `crates/core/src/rust_build.rs` и `rust_build/{sandbox,watchdog,messages,tests}.rs`; `crates/core/examples/{install_rust_toolchain,build_port}.rs`; `crates/app/src/rust_compiler.rs`; `crates/app/tests/application/rust_compiler.rs`; `scripts/update-rust-toolchain.sh`, `scripts/rust_toolchain.py`.

## 2. Что сделано

1. **Состояние тулчейна** — `RustToolchain::state()`: `Installed(root)`, `Missing`, `Downloading`; корень `<данные>/toolchains/rust-1.100.0-aarch64-apple-darwin/`. Три архива с адресами, sha256, sha512, размерами — `toolchain.toml`; строки манифеста канала — `channel-rust.toml`. Тест свежести сверяет версию с `rust-toolchain.toml`, данные — со строками манифеста; сверку с сервером делает `scripts/update-rust-toolchain.sh` (запущенный на архивах пробы `--from`, он дал те же данные).
2. **Вопрос человеку** — уведомление с кнопкой и диалог (как доверие проекту): версия, три файла, сервер, 138 MB загрузки, 432 MB на диске, полный путь. Отвечает только человек: команда — «только человек», у API нет ни метода, ни входа. `require()` — то, что позовёт сборка: `port.toolchain-missing` с советом; ответ «да» запоминается на версию (файл ответов, правило `0108`), после сбоя загрузка повторяется без вопроса, новая версия спрашивает снова.
3. **Загрузка и установка** — служба загрузок ядра (`fetch_pinned`), sha512 приложения, распаковка, раскладка по `manifest.in` жёсткими ссылками в частичный каталог, одно переименование в корень, повтор отказанной раскладки (`writes::write`), операция процесса с кнопкой, удаление загрузок и старых версий; обрыв — с начала.
4. **Песочница** — профиль `build-cargo.sb` без исполнения из `target` и без каталога разработчика, строкой через `sandbox-exec -p`; контрольный запуск перед каждой сборкой; не macOS, нет программы, профиль не принят или не запрещает — `port.no-sandbox`.
5. **Сборщик** — копия `rust/src` (только обычные `.rs`, без ссылок), шаблоны набора, пустые `HOME`, `CARGO_HOME`, `TMPDIR`, очищенное окружение, `cargo build`/`check` `--offline --locked --release --target wasm32-wasip2 --message-format=json`, переназначение путей копии и набора; модуль с SHA-256 только при коде 0; сообщения в форме `0125`; «нет `lib.rs`» — до `cargo`.
6. **Сторож** — группа процессов, `/bin/ps` раз в 100 мс, 60 с / 1 ГиБ, причина и число в `port.build-stopped`; человек (кнопка операции) и конец приложения снимают так же; после снятия процессов не остаётся (проверяется), следующая сборка в той же копии проходит.
7. **Вне главного потока** — загрузка, раскладка и сборка идут на своих потоках и в задачах, ответ «Download» пишется в фоновой задаче; главный поток смотрит только в память (`known_state`, `is_asking`). Тест показывает, что будущее сборки отвечает `Pending` сразу.
8. **Настоящий набор**: набор пробы `nohost` (SDK, `wit-bindgen` без скрипта сборки, `native/`), разложенный по контракту раздела 8 решения, собирает перенос `acme.todo` из ветки `s6-probe-guest` этим сборщиком под песочницей: модуль 383 659 байт, `c88a7d09…`, одинаковый в трёх раскладках (раздел 7).

## 3. Требование → чем проверено

Команды — из корня рабочей копии; тесты на настоящем тулчейне — с `WEBCYCLONE_TEST_RUST_TOOLCHAIN=<корень тулчейна>` (на этой машине — `/private/tmp/wc-cargo/rust3` пробы и тулчейн, который поставил из сети установщик продукта; все 21 тест ядра прошли на обоих). Ядро: `cargo nextest run -p webcyclone-core --lib -E 'test(/rust_build::|rust_toolchain::/)'` — 21 тест (13 сборщика, 8 тулчейна); приложение: `cargo nextest run -p webcyclone-app --test application -E 'test(/rust_compiler::/)'` — 1.

| Требование или пункт задания | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: версия, три архива, данные, тест свежести без сети | `rust_toolchain::tests::ag13_the_toolchain_is_the_version_of_the_repository_with_the_archives_of_its_channel` (версия = `rust-toolchain.toml`; `rustc`/`cargo` машины, `rust-std` wasip2; адрес и sha256 = строки манифеста; один коммит компилятора; sha512 — 64 байта; 138 и 432 МБ) | Проходит |
| План, шаг 4: без согласия ничего не скачивается | `rust_toolchain::tests::ag13_nothing_is_downloaded_without_the_consent_of_a_person` (`require` → `port.toolchain-missing`, просьба спросить, ноль запросов загрузчику, нет каталогов загрузок, тулчейнов и файла ответов; «Don't Download» — тоже) и тест приложения ниже | Проходит |
| План, шаг 4: через API согласие не даётся (три лица) | `application rust_compiler::ag13_ag5_only_a_person_allows_the_download_of_the_rust_compiler`: `commands.execute app.download-rust-compiler` отказан `control.person-only` сокетом, `ctl` и мостом MCP (`Faces::refused`), вопрос не открылся; клавиши `space`, `a b c`, `escape`, `enter` не скачивают; Tab+Space («Don't Download») снимает уведомление; щелчок «Download» пишет ответ и начинает загрузку | Проходит |
| П. 2: вопрос говорит, что, сколько, куда | Тот же тест читает текст диалога: 138 MB, сервер, три имени файлов, 432 MB, полный путь корня | Проходит |
| П. 2: запомненное «да» — для той же версии, новая версия — новый вопрос | `rust_toolchain::tests::ag13_the_answer_is_remembered_for_its_version_and_a_new_version_asks_again` (сбой загрузки → `downloads.failed`; новый процесс качает без вопроса; версия 9.9.10 спрашивает; после её установки 9.9.9 удалена) | Проходит |
| П. 2, `0108`: ответ, дописанный другой программой | `rust_toolchain::tests::ag5_ag13_an_answer_another_program_writes_counts_only_from_the_next_start` | Проходит |
| П. 3: загрузка, sha512, раскладка по `manifest.in`, одно переименование | `rust_toolchain::tests::ag13_an_allowed_toolchain_is_downloaded_and_laid_out_by_the_manifests_of_its_archives` (строки `file:` и `dir:`, программа остаётся программой, загрузки удалены, частичных каталогов нет, ответ в файле) | Проходит |
| П. 3: индикатор операций, остановка, конец приложения | `rust_toolchain::tests::ag13_ui10_the_install_is_an_operation_a_person_stops` (операция «Installing the Rust compiler 9.9.9» с кнопкой; кнопка снимает загрузку, загрузчик видит отмену, ничего не осталось; `quit` снимает и запрещает новую) | Проходит |
| П. 3: повтор отказанной записи (`0114`) | `rust_toolchain::tests::ag13_rel1_a_layout_the_system_refuses_is_done_again` (`writes::refuse_times` — EPERM на первую запись в `toolchains/`; запись ждёт в `writes::waiting()`, через 5 с проходит) | Проходит |
| SEC-3: чужой архив, путь наружу | `rust_toolchain::tests::sec3_an_archive_that_is_not_the_one_of_the_application_installs_nothing` (`downloads.checksum`; `file:../../../../outside` — отказ, снаружи ничего) | Проходит |
| Служба загрузок не сломана | 16 прежних `downloads::tests::*` | Проходят |
| П. 4: нет песочницы — нет сборки | `rust_build::tests::sec1_without_a_sandbox_that_refuses_there_is_no_build` (нет программы; «песочница», которая ничего не запрещает; программа, не принявшая профиль — `port.no-sandbox`, `cargo` не запускался, копии нет; настоящая работает; контроль ничего не оставляет) | Проходит |
| План, шаг 4: сеть при сборке не нужна; SEC-1: сети нет | `rust_build::tests::sec1_a_build_has_no_network` (локальный порт отвечает `nc` снаружи и не отвечает под профилем) и сборки всех тестов ниже — под песочницей | Проходит |
| П. 5: модуль, SHA-256, байты не зависят от каталогов | `rust_build::tests::ag13_sec1_a_build_under_the_sandbox_gives_the_module_and_the_same_bytes_in_another_data_directory` (второй каталог данных и набор в другом месте — тот же SHA-256; ни один каталог не попал в модуль; место паники набора — `set/helper/src/lib.rs`; проверка не даёт модуля) | Проходит |
| План, шаг 4, AG-6: ошибка `rustc` с файлом и строкой | `rust_build::tests::ag6_an_error_of_rustc_comes_with_the_file_and_the_line` (E0308 в `rust/src/other.rs:2:21–2:38` с подписью; E0425 с подсказкой-заменой `answer`; итоги компилятора отброшены; в обоих режимах; прежний модуль удалён, нового нет) и `ag6_the_lines_of_cargo_are_messages_with_places_in_the_sources_of_the_plugin` (без тулчейна: место в макросе набора → вызов в плагине, чужой пакет — только ошибки) | Проходят |
| П. 5: нет `src/lib.rs` | `rust_build::tests::ag6_sources_without_their_root_are_said_before_cargo_runs` (нет файла и ссылка вместо файла; место `rust/src/lib.rs:1`; `cargo` не запускался) | Проходит |
| П. 5: только обычные `.rs`, ссылки не копируются; верх копии чистый | `rust_build::tests::sec1_the_copy_has_only_the_plain_rust_files_of_the_sources` | Проходит |
| Проверки: случаи чтения чужого файла на настоящем тулчейне | `rust_build::tests::sec1_no_source_reads_a_file_of_the_person_while_it_compiles`: `include_str!` абсолютного пути, пути наверх, `include_bytes!` через `macro_rules!`, символическая ссылка в `src/`, `#[path]` — сборка не проходит; `build.rs` в `src/`, `Cargo.toml` и `.cargo/config.toml` в `src/` — проходит без них; `build.rs` в корне копии, `.cargo/config.toml` в двух родительских каталогах копии (с `rustc-wrapper` и `[env]`) — проходит, обёртка не запускалась, значения нет. Секрет — ни в модуле, ни в сообщениях | Проходит |
| То же: переменные окружения приложения | `rust_build::tests::sec1_the_environment_of_the_application_does_not_reach_the_build` (дочерний процесс теста с `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`, `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_HOME`, `RUSTC_BOOTSTRAP` и переменной человека) | Проходит |
| Проверки: два случая без конца; П. 6 | `rust_build::tests::ag13_rel1_the_watchdog_stops_the_builds_without_end_and_the_next_build_passes` (пределы владельца: `recursion_bomb` снят по памяти — 1024–1536 МиБ, `const_eval_loop_allowed` — по времени после 60 с; процессов копии нет; следующая сборка проходит) | Проходит |
| П. 6: вся группа, время, память, человек | `rust_build::tests::rel1_the_watchdog_ends_the_whole_group_for_time_memory_and_a_person` (без тулчейна: группа из трёх процессов) | Проходит |
| П. 6: конец приложения | `rust_build::tests::rel1_quitting_ends_the_builds_that_run_and_starts_none` (в своём процессе: `quit()` снимает идущую, новая отказана, `begin()` разрешает снова) | Проходит |
| П. 7, AR-4; UI-10 | `rust_build::tests::ar4_ui10_a_build_waits_on_a_thread_of_its_own_and_its_operation_stops_it` (первый опрос будущего — `Pending` меньше чем за 200 мс, пока `cargo` работает; операция видна, её кнопка снимает сборку, процессов нет) | Проходит |
| Новая команда Find Action | `application keymap::*`, `startup::ar1_the_application_starts_without_built_in_plugins`, `scenario::*` (77 групп, 123 теста вместе со `startup`, `find_action`, `menu`) | Проходят |

## 4. Мутации

Каждая — одна правка одного слоя, запуск теста, файл возвращён из копии с новым временем (`scratchpad/mutate.py`).

| № | Слой | Правка | Тест, который упал |
| --- | --- | --- | --- |
| M1 | Контрольный запуск: запрещённое прочитано | проверка второго запуска `/bin/cat` → `if false` | `sec1_without_a_sandbox_that_refuses_there_is_no_build` |
| M2 | Сеть закрыта | `(deny network*)` → `(allow network*)` | `sec1_a_build_has_no_network` |
| M3 | Песочница целиком | `(deny default)` → `(allow default)` | `sec1_no_source_reads_a_file_of_the_person_while_it_compiles` |
| M4 | Очищенное окружение | убран `.env_clear()` | `sec1_the_environment_of_the_application_does_not_reach_the_build` |
| M5 | «Нет `lib.rs`» до `cargo` | `no_root` никогда не говорит | `ag6_sources_without_their_root_are_said_before_cargo_runs` |
| M6 | Ссылки не копируются | `entry.file_type()` → `fs::metadata(…)` (за ссылкой) | `sec1_the_copy_has_only_the_plain_rust_files_of_the_sources` |
| M7 | Верх копии чистый | лишние имена не удаляются | тот же |
| M8 | Сторож: память | сравнение с пределом памяти выключено | `rel1_the_watchdog_ends_the_whole_group_for_time_memory_and_a_person` |
| M9 | Конец приложения | `quit()` не снимает идущие сборки | `rel1_quitting_ends_the_builds_that_run_and_starts_none` |
| M10 | Байты не зависят от места набора | убрано `--remap-path-prefix=<набор>=set` | `ag13_sec1_a_build_under_the_sandbox_gives_the_module_and_the_same_bytes_in_another_data_directory` |
| M11 | Место в макросе набора → вызов в плагине | без подъёма по `expansion` | `ag6_the_lines_of_cargo_are_messages_with_places_in_the_sources_of_the_plugin` |
| M12 | Путь места от папки плагина | `rust/src/…` → `src/…` | `ag6_an_error_of_rustc_comes_with_the_file_and_the_line` |
| M13 | Кнопка операции сборки | `set_stop` убран | `ar4_ui10_a_build_waits_on_a_thread_of_its_own_and_its_operation_stops_it` |
| M14 | `sandbox-exec` только по известному пути | поиск ещё и в `PATH` | `sec1_without_a_sandbox_that_refuses_there_is_no_build` |
| M15 | Сборка на своём потоке | `on_thread` убран: сборка в опросе будущего | `ar4_ui10_…` |
| M16 | Предел памяти владельца | 1 ГиБ → 2 ГиБ | `ag13_rel1_the_watchdog_stops_the_builds_without_end_and_the_next_build_passes` |
| T1 | Тест свежести | `version = "1.100.1"` в `toolchain.toml` | `ag13_the_toolchain_is_the_version_of_the_repository_with_the_archives_of_its_channel` |
| T2 | Без согласия — без загрузки | `if self.is_allowed()` → `if true` | `ag13_nothing_is_downloaded_without_the_consent_of_a_person` |
| T3 | Строки `dir:` манифеста | `link_tree` не зовётся | `ag13_an_allowed_toolchain_is_downloaded_and_laid_out_by_the_manifests_of_its_archives` |
| T4 | Ответ пишется в файл | попытка записи ничего не пишет | `ag13_the_answer_is_remembered_for_its_version_and_a_new_version_asks_again` |
| T5 | `0108`: только известное процессу | `known = true` | `ag5_ag13_an_answer_another_program_writes_counts_only_from_the_next_start` |
| T6 | Установка — операция | операции нет | `ag13_ui10_the_install_is_an_operation_a_person_stops` |
| T7 | Повтор отказанной раскладки | `Patience::Again` → `Once` | `ag13_rel1_a_layout_the_system_refuses_is_done_again` |
| T8 | Путь манифеста наружу | проверка `..` снята | `sec3_an_archive_that_is_not_the_one_of_the_application_installs_nothing` |
| T9 | После конца приложения установка не начинается | `quitting` не ставится | `ag13_ui10_the_install_is_an_operation_a_person_stops` |
| A1 | «Don't Download» первой по Tab | кнопки переставлены | `application rust_compiler::ag13_ag5_only_a_person_allows_the_download_of_the_rust_compiler` |
| A2 | Уведомление, пока спрашивают | `show` → `hide` | тот же |

Все 27 упали (`scratchpad/mutations.log`: время от 13 до 97 с); после каждой файл возвращён из копии, проверено сравнением с копиями. Слой «команда — только человек» (`PERSON_ONLY_COMMANDS` и `CLOSED`) мутацией не проверялся: он общий с прежними командами, и тест-сравнение двух списков (`control_api policy`) поймал бы расхождение раньше; тест приложения проверяет итог по трём лицам.

## 5. CI

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` без `WEBCYCLONE_TEST_RUST_TOOLCHAIN` — **все шаги прошли** (код 0), с первого полного прогона (первый был остановлен мной на шаге установки ради исправления ниже, до тестов). Новый шаг поставил тулчейн установщиком приложения из сети за 24 с (вместе со сборкой примера) в `target/tmp/rust-toolchain`; тесты: 3263 прошли, 16 пропущены (прежние), 4 медленных; ни одного SKIPPED у тестов сборки — шли на этом тулчейне. Под нагрузкой полного прогона `sec1_no_source_reads_…` шёл 59 с, `ag13_rel1_the_watchdog_stops_…` — 129 с при пределе nextest 180 с: ему дан свой предел (`.config/nextest.toml`, период 120 с — до 360 с), проверено отдельным запуском (66 с, без пометки SLOW). Изменение конфигурации после прогона — только этот предел.

Отдельно до `ci.sh`: сценарные тесты (`scenario`, `startup`, `find_action`, `menu`) — 123 из 123; `control_api` — 112 из 112 (страница `closed.md` совпала с генератором).

Найдено при проверке своего кода перед `ci.sh` и исправлено: кнопка «Download» звала запись ответа прямо в обработчике щелчка, и первая попытка записи шла на главном потоке (AR-4); теперь — в фоновой задаче, как доверие проекту.

## 6. Как `ci.sh` получает тулчейн (вопрос оркестратору 1)

Тесты на настоящем тулчейне находят его по `WEBCYCLONE_TEST_RUST_TOOLCHAIN` (корень, где `bin/cargo`) и без неё пишут `SKIPPED …` и проходят. Сделано так: если переменной нет и не `WEBCYCLONE_OFFLINE=1`, `ci.sh` перед тестами ставит тулчейн **установщиком самого приложения** (`cargo run -p webcyclone-core --features testing --example install_rust_toolchain -- target/tmp/rust-toolchain`: служба загрузок, sha512 приложения, раскладка) и экспортирует переменную; при следующих прогонах установка ничего не делает. В конце прогона — строка, если тесты пропущены. На этой машине станция ставила переменную на тулчейн пробы.

## 7. Числа

Машина: Apple M4 Pro, 12 ядер; рядом работали две станции — нагрузка 13–39 во время замеров. Тулчейн — поставленный этим установщиком из сети (`scratchpad/net-install`), если не сказано иначе.

| Что | Число |
| --- | --- |
| Установка из сети установщиком продукта (`curl` системы, 3 архива, sha512, распаковка, раскладка) | 31,3 с (8,8 с процессорного) |
| Установка из готовых архивов (`--from`, копия архива, sha512, распаковка, раскладка; нагрузка 35–39) | 10,0 с и 9,1 с; проба на `tar` — 3,9 с без sha512 и без копии |
| Тулчейн на диске | 147 файлов, 432 418 970 байт по размерам файлов, 441 784 КиБ по `du`; загрузки после установки удалены |
| Первый запуск свежей копии `rustc --version` / следующий | 1,63 с / 0,03 с (`cargo --version` впервые — 0,39 с) |
| Тестовый пакет (одна зависимость по пути), холодная сборка под песочницей | 0,62–0,64 с, пик группы 148 МиБ, 2–3 процесса |
| Перенос `acme.todo` с набором пробы `nohost`, холодная сборка | 4,49–5,36 с, пик 273–288 МиБ, 3–4 процесса |
| То же, повторная сборка (копия `src/` переписана) | 2,51–2,91 с, пик 237–243 МиБ |
| То же, проверка (`cargo check`) после сборки | 1,09 с первая, затем 0,24–0,25 с, пик 131 МиБ |
| Цена песочницы: та же команда `cargo` с `sandbox-exec` и без, по очереди, 5 пар (повторная сборка `acme.todo`) | с песочницей 2,57–2,88 с (медиана 2,60), без 2,53–3,24 с (медиана 2,75): в пределах шума |
| Контрольный запуск песочницы перед сборкой | два запуска `/bin/cat`; тест «без песочницы» с ними — 0,4–0,6 с вместе со сборкой отказов |
| `recursion_bomb` (предел 1 ГиБ) | снята по памяти через 1,5 с при 1097 и 1241 МиБ (два прогона) |
| `const_eval_loop_allowed` (предел 60 с) | снята через 60,0–60,1 с, пик около 0,3 ГиБ |
| Модуль `acme.todo` | 383 659 байт, `c88a7d09…`: один и тот же у тулчейна пробы и у тулчейна продукта, в трёх каталогах копий и с набором в двух местах. От `caf79313…` пробы отличается — другой шаблон и путь SDK; сравнимо только внутри одного способа сборки (как сказала проба) |

## 8. Не сделано и не проверено

- **Настоящий набор и SDK** — у станции `s6-guest`; проверен только набор пробы `nohost`, разложенный по контракту `0127` руками (`scratchpad/realset`). Где набор лежит в приложении и в сборке для разработки — не решено.
- **Обработчики методов** `plugins.port-check`, `plugins.port-activate`, `plugins.port-info` и команда человека «Port to Rust» — не входили.
- **Конец приложения во время сборки и загрузки в настоящем приложении**: `on_app_quit` зовёт `rust_build::quit()` и `rust_toolchain.quit()`, но тестом приложения это не проверено — проверены сами `quit()` в ядре. Сборок в приложении пока нет (их начнут обработчики).
- **Загрузка в тестах приложения** не идёт в сеть: тест приложения проверяет, что «Download» начинает загрузку и её неудача сказана (`downloads.failed`). Настоящая загрузка из сети проверена отдельно, установщиком продукта (`install_rust_toolchain`, 31,3 с), и на этом тулчейне прошли все 21 тест ядра.
- **Обрыв загрузки посредине и докачка** — докачки нет по решению; что оборванная загрузка начинается с начала — свойство прежней службы загрузок (её тесты), отдельно для тулчейна не проверялось. Если приложение падает посреди загрузки, `curl` может доработать сиротой (так и было у службы загрузок).
- **Отказ средств защиты машины** при `cargo`, запущенном приложением с окном, — не проверялся: сборки шли из тестов и примеров (процесс без окна). Отказов «Operation not permitted» вне песочницы не было ни одного.
- **Каталог данных под настоящим домашним каталогом** (`~/Library/Application Support/webcyclone-data`) — сборки шли во временных каталогах (правило станции: каталог владельца не трогать). Метаданные предков копии песочница разрешает; домашний каталог человека — нет.
- **Полный Xcode, Linux, Windows, Intel** — не проверялись. На не-macOS сборка отвечает `port.no-sandbox`; данные тулчейна — только `aarch64-apple-darwin`.
- **Подписи `.asc` архивов** — скрипт обновления их не проверяет (gpg на машине нет); проверка руками описана в его шапке.
- **`sandbox-exec` объявлен системой устаревшим** — по-прежнему риск: если его не станет, контрольный запуск скажет `port.no-sandbox`, TS-версия работает.

## 9. Что нужно следующему заданию

Обработчики `plugins.port-check` (вторая половина шага 4) и `plugins.port-activate`, `plugins.port-info` (шаг 6) соединяют эти службы с набором станции `s6-guest`.

| Что | Где и как |
| --- | --- |
| Тулчейн процесса | `Application::rust_toolchain` (он же `projects::process(cx).rust_toolchain`): один на процесс, ответы человека прочитаны при запуске, качает загрузчиком первого проекта |
| «Есть ли компилятор» для сборки | `RustToolchain::require()` → `Ok(root)` или `Err(port.toolchain-missing)`; сам просит окно спросить человека или, если «да» уже было, начинает загрузку снова. Читает диск: не на главном потоке (обработчик `Long`) |
| `machine.compiler` в `plugins.port-info` | `RustToolchain::state()`: `Installed(_)` → `installed`, `Missing` → `missing`, `Downloading` → `downloading`; на главном потоке — только `known_state()` |
| `machine.sandbox` | `rust_build::sandbox_works(&builds).is_ok()` (два коротких процесса) |
| Каталог копий | `paths.data_dir().join(rust_build::BUILDS)` (`<данные>/builds`) |
| Сборка | `rust_build::build_in_background(BuildRequest::new(id, &rust_src, &set, &root, &builds, Mode::Check или Mode::Build), name, Some(&operations))` — на своём потоке, с операцией и кнопкой; блокирующий вариант — `rust_build::build(&request, &Stop::new())` |
| Ответ `build` | `Built { passed, messages: Vec<Message>, module: Option<Module { path, sha256, bytes }>, took, peak_memory, most_processes }`. `Message` → `CompilerMessage` один к одному (`Level` → `CompilerLevel`, `Place.path` уже от папки плагина: `rust/src/lib.rs`); порядок «ошибки первыми» и предел 50 с `not_shown` — дело обработчика |
| Ошибки до и вместо сборки | `port.no-sandbox` (нет песочницы), `port.build-stopped` (сторож: время или память с числом; человек; конец приложения), `port.build-failed` (диск, шаблон набора, запуск `cargo`, оставшиеся процессы — не исходники; вопрос 2) |
| Набор | Каталог по разделу 8 решения `0127`: `template/Cargo.toml` с `@SET@`, `template/Cargo.lock`, необязательные `vendor/` и `native/`. Где он лежит в приложении и в сборке для разработки — решает следующее задание вместе с `s6-guest`; проверка набора пробы — раздел 7 |
| Человек в прогоне агента (шаг 10) | Пример `crates/app/examples/control/person.rs` пока не умеет «разрешить загрузку компилятора»: ему нужна строка вроде `allow-rust-compiler` — кнопка уведомления `DOWNLOAD_RUST_COMPILER`, затем `RUST_COMPILER_DOWNLOAD_ID` (как `press_trust`) |
| Тексты для агента | Метод, который начнёт отвечать, может советовать «ask the person to allow the download of the compiler of Rust in WebCyclone» — тот же совет, что у `port.toolchain-missing` и строки `closed.md` |

## 10. Вопросы оркестратору и владельцу

| № | Кому | Вопрос | Варианты | Сделано по рекомендации |
| --- | --- | --- | --- | --- |
| 1 | Оркестратору | Как `ci.sh` получает тулчейн для тестов на настоящем тулчейне | а) **как сделано**: переменная `WEBCYCLONE_TEST_RUST_TOOLCHAIN`, иначе установщик приложения ставит его в `target/tmp/rust-toolchain` (138 МБ сети и 432 МБ диска на каждый новый `target`, без сети — SKIPPED); б) один общий каталог вне рабочих копий (например `/private/tmp/wc-test-rust/`), переменная в окружении станций и оркестратора — без повторных загрузок и без 432 МБ на каждый `target`; в) без установки в `ci.sh`: только переменная, иначе SKIPPED | а; на машине разработки рекомендую дополнительно б (переменная в профиле оболочки, каталог ставит тот же пример) |
| 2 | Оркестратору | Код для отказа сборки не по исходникам (диск, шаблон набора, запуск `cargo`, оставшиеся процессы) | а) **`port.build-failed`** со своим «почему» и советом «это дефект WebCyclone, не исходников»; б) новый код `port.build-broken` (`0125` не менять — дополнить) | а |
| 3 | Оркестратору / владельцу | Копировать ли подкаталоги `rust/src/` | а) **да**: обычные `.rs` в подкаталогах, которые не ссылки и не скрытые (модули `src/a.rs` + `src/a/b.rs` для больших переносов); б) только `src/*.rs` верхнего уровня, буквально как в `0124` | а |
| 4 | Оркестратору | Повторная сборка без правок | а) **как сделано**: копия `src/` пишется заново, `cargo` пересобирает крейт плагина (2,4–2,7 с на `acme.todo`); б) не трогать неизменённые файлы (время), тогда без правок — около 0,1 с | а: проверка агента (`port-check`) всё равно идёт после правки |
| 5 | Владельцу | Размеры в вопросе | **десятичные мегабайты, как показывает система**: «138 MB», «432 MB»; «413 МБ» пробы и задания — МиБ (`du`) | Так |
| 6 | Владельцу | Return в вопросе о компиляторе | а) **закрывает без ответа** (как Escape), уведомление остаётся; «Don't Download» — первая по Tab; б) Return = «Don't Download», как в вопросе о разрешениях | а |

## 11. После проверки оркестратора

Оркестратор влил `main` (шаг 8) в ветку, поставил тулчейн установщиком продукта в общий каталог (`/Users/max/personal/webcyclone.tools/rust/toolchains/rust-1.100.0-aarch64-apple-darwin`) и проверил свои случаи через `build_port` с набором `realset`. Ответы на вопросы раздела 10: 1 — а (на этой машине переменная указывает на общий каталог), 2 — а, 3 — а, 4 — а, 5 и 6 — как сделано, передаст владельцу. Три находки:

| № | Находка | Что сделано | Чем проверено | Мутация |
| --- | --- | --- | --- | --- |
| 1 | `rust/src` — ссылка на чужой каталог: сборка проходила, компилятор читал чужие `.rs` | `rust/` и `rust/src/` должны быть каталогами самого плагина: ссылка или не каталог — отказ `port.no-project` до любого чтения, копии и `cargo` (код и правило — как у хоста для `rust/`, `0125`; нет `rust/src` — по-прежнему сообщение «нет `lib.rs`») | `rust_build::tests::sec1_a_link_in_place_of_rust_or_rust_src_is_refused_before_anything_is_read` (`rust/src` → чужой каталог, `rust` → чужой каталог, `rust/src` — файл; `cargo` не запускался, копии нет) | N3 (проверка только `rust/src`, без `rust/`), N4 (проверки нет) — пойманы |
| 2 | `system.sb` разрешает читать записи учётных записей и прочие файлы системы | Явные запреты после `(import "system.sb")`: `/private/var/db/DarwinDirectory`, `/private/etc/passwd`, `/private/etc/master.passwd`, `/private/etc/protocols`, `/private/etc/services`, `/private/var/db/eligibilityd/eligibility.plist`, `/Library/Preferences/Logging`. Позднее правило сильнее импортированного (проверено `/bin/cat` под профилем: отказ; без запрета — 9 350 байт `passwd`). По журналу системы `cargo` и `rustc` сами трогают из этого только `…/Logging/com.apple.diagnosticd.filter.plist` (проверка существования при старте журнала системы, 46 раз за прогон тестов); без него все сборки проходят, модуль `acme.todo` тот же (`c88a7d09…`). `/System`, `/usr/lib`, `/usr/share`, `/private/var/db/timezone` остаются | В `sec1_no_source_reads_…` пять новых случаев: `include_bytes!` записей учётных записей, `include_str!` `passwd`, `services`, `protocols`, `include_bytes!` файла `…/Logging` — сборка не проходит | N1 (запрет `DarwinDirectory` перенаправлен на несуществующий путь), N2 (строка `passwd` убрана) — пойманы |
| 3 | `env!("CARGO_MANIFEST_DIR")`, `env!("CARGO")`, `HOME`, `PATH` дают исходнику настоящие пути копии и тулчейна, в каталоге данных — с именем учётной записи | Не закрыто, записано пределом в `0127`, раздел 10, с вариантами и ценой. Запрет `env!` по тексту не закрыл бы: `include_str!` файла `target/…/plugin.d` прежней сборки (песочница разрешает читать копию) кладёт тот же путь. Закрыть можно переносом копий, тулчейна и `HOME` в кэш пользователя системы (`/private/var/folders/…/C/`, без имени) — около дня и смена места тулчейна, вопрос 7 | `rust_build::tests::sec1_the_paths_of_the_build_reach_a_module_through_env_a_known_limit` держит предел: три пути доводят путь копии и тулчейна до модуля; упадёт — предел закрыт | Не к чему: тест держит то, что есть |

Числа после правок (тулчейн общего каталога): тестов сборщика 15, тулчейна 8 — все проходят; `acme.todo` с новым профилем — 3,6 с холодная сборка, пик 280 МиБ.

**CI после правок.** `WEBCYCLONE_TEST_RUST_TOOLCHAIN=<общий каталог> CARGO_INCREMENTAL=0 sh scripts/ci.sh` — все шаги прошли с первого прогона: 3277 тестов прошли, 18 пропущены (прежние); тесты сборки шли на общем тулчейне (шаг установки в `ci.sh` не запускался — переменная задана), два теста без конца — 68,8 с в нагрузке полного прогона. Нестабильных падений не было.

**Вопрос владельцу 7.** Имя учётной записи в модуле через `env!` или файл `target` (`0127`, раздел 10): а) предел, записанный в решении (рекомендую: имя — не тайна того же рода, что файлы; агент и плагин с разрешением на файлы видят те же пути); б) закрыть переносом копий, тулчейна и `HOME` в кэш пользователя системы без имени — около дня, тулчейн уходит из каталога данных, в модуле вместо имени — постоянный случайный идентификатор пользователя машины.
