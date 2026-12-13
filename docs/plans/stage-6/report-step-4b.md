# Этап 6, шаг 4б: сборка в приложении и метод проверки

Дата: 2026-12-14. Ветка `s6-check`, начата на `main` (`0e40cb9c`). Требования: AG-13, AG-6, AG-17, AG-1, AG-5, AG-7, SEC-1, QA-3, AR-4, UI-10. Запись решения — `docs/decisions/0129-port-check-and-the-set.md`. Основа: `0127` (сборщик и тулчейн), `0126` (SDK и набор), `0125` (формы), `0128` (порог). Два коммита: первый — пункт 1 (соединение с набором и совпадение байтов, `d700b456`, его ждала станция шага 3), второй — остальное.

## 1. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/core/src/rust_build.rs` | `BuildSet` в запросе вместо каталога набора с шаблонами; `target/` копии — на одну версию набора (`target/webcyclone-set`); операция проверки — `CoreText::CheckingPort` |
| `crates/core/src/operations.rs`, `crates/ui/src/operations.rs`, `crates/ui/locales/en.toml` | `CoreText::CheckingPort { name }` — «Checking the version in Rust of X» |
| `crates/plugin_host/src/set/mod.rs` | `Set::build_set()`, `set::SETS` (`rust-sets`) |
| `crates/plugin_host/examples/build_port.rs` | Перенесён из ядра: раскладывает набор хоста и собирает |
| `crates/plugin_api/wit/plugins.wit` и всё, что из него | Поле `busiest-code-microseconds` у `plugin-account`; `update-plugin-api.sh`, `build-plugin-engine.sh` (модуль-движок), `build-rust-modules.sh` (7 модулей, `modules.inputs`); привязки SDK, `set.tar.gz`, `set/copy/Cargo.lock` |
| `crates/plugin_api/CHANGELOG.md`, `GUIDE.md` | Запись «0.4.1 — дополнено 2026-12-14» и строка о поле |
| `crates/control_api/src/not_yet.rs` | Запись шага 4 (`plugins.port-check`) убрана |
| `crates/control_api/src/methods/plugins.rs` | `Account::busiest_code_microseconds`; текст `plugins.list`; примеры ответов; `port.build-failed` в ошибках `plugins.port-check`, `since` 0.10.0; «(AG-6)» убрано из описания типа `Build` (агент не видит требований) |
| `crates/control_api/src/table.rs`, `methods.stamp`, `docs/agent/methods.md` | API управления 0.9.0 → 0.10.0 |
| `crates/control_api/tests/errors.rs` | «Ждущие методы не предлагаются» — сравнение имён целиком (`plugins.port` — начало `plugins.port-check`) |
| `crates/control_api/tests/port.rs` | `plugins.port-check` больше не ждёт |
| `crates/app/src/control/plugins/check.rs` | Обработчик `plugins.port-check` |
| `crates/app/src/plugins_service.rs`, `crates/builtin/plugins/src/{details,lib,table}.rs`, `crates/builtin/plugins/locales/en.toml` | Поле учёта; строка подробностей окна Plugins |
| `crates/app/examples/control/{person,main}.rs` | Строка человека `allow-rust-compiler` |
| `crates/app/tests/application/{faces,review_a_fixes,acceptance,reading,recipes,control_person}.rs`, `docs/agent/recipes/*.md` (8) | Новый метод в списках методов, новое поле в рецептах (`MEASURED`), человек и компилятор |
| `scripts/*`, `deny.toml`, `ci.sh` | Не менялись |

## 2. Что сделано

1. **Сборщик и набор хоста — один контракт.** Ядро не знает файлов набора: запрос сборки несёт `BuildSet`, который приложение (и тесты хоста) заполняют `Set::build_set()`. `target/` копии — на одну версию набора. Набор раскладывается в `<данные>/rust-sets` в фоновой задаче, отказ системы — повтор раскладки (`0114`).
2. **Байты — как у репозитория**: сборщик приложения под песочницей с набором хоста даёт пять образцовых модулей байт в байт (те, что скрипт собирает без особых флагов). Расхождения не было — ни флаги, ни их порядок, ни каталоги на байты не влияют.
3. **Случаи чтения на наборе хоста** — тест хоста повторяет на настоящем наборе абсолютный путь, путь наверх, `#[path]`, ссылку в `src/`, записи учётных записей, `passwd`, настройки `cargo` в родительских каталогах и в `src/`, скрипты сборки, ссылку вместо `rust/src` и рекурсию макросов.
4. **`plugins.port-check`** отвечает: отказы до работы, тулчейн (вопрос человеку), песочница, `cargo check` на своём потоке с операцией и кнопкой, сообщения с местами, ошибки первыми, не больше 50 с `not_shown`. Три лица API.
5. **`plugins.port-info` ждёт шага 6** — честно ответить `uncovered` без ворот нельзя (решение, раздел 3).
6. **Мера порога** — поле учёта, строка окна, поле `plugins.list`; контракт 0.4.1 «дополнено», всё сгенерированное и модули пересобраны.
7. **Человек прогона** — строка `allow-rust-compiler`.
8. **Документация** — справочник, штамп, рецепты, «закрытое»; API 0.10.0.

## 3. Требование → чем проверено

Тулчейн: `WEBCYCLONE_TEST_RUST_TOOLCHAIN=/Users/max/personal/webcyclone.tools/rust/toolchains/rust-1.100.0-aarch64-apple-darwin`.

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: набор хоста в сборщике, те же байты | `plugin_host rust_guest build::ag13_qa3_the_builder_of_the_application_gives_the_modules_of_the_repository` (5 модулей, сравнение байтов с файлами репозитория) | Проходит |
| П. 1: `target/` на один набор | `core rust_build::tests::ag13_the_target_of_a_copy_is_for_one_version_of_the_set` | Проходит |
| П. 1: случаи чтения, ссылка, сборка без конца — на наборе хоста | `plugin_host rust_guest build::sec1_on_the_set_of_the_host_no_source_reads_a_file_of_the_person_while_it_compiles` | Проходит |
| П. 1: прежние тесты сборщика на тестовом наборе | 16 тестов `core rust_build::tests` (с переходом на `BuildSet`) | Проходят |
| П. 2, AG-13, AG-6, AG-1, AG-5: `plugins.port-check` по трём лицам | `application port_check::ag13_ag6_a_port_is_checked_by_each_face_with_the_messages_of_the_compiler`: `plugin.not-found`, `plugin.built-in`, `port.no-project`, `port.toolchain-missing` (совет «ask the person», уведомление человеку, ничего не скачано) — одинаково сокетом, `ctl`, мостом MCP; на тулчейне — E0308 с местом `rust/src/lib.rs:2:21–2:38` и подписью у каждого лица; после правки — `{"passed": true, "messages": []}`; в папке плагина ничего не записано, состояние порта прежнее | Проходит |
| П. 2: ошибки первыми, не больше 50, `not_shown`, обрезка | `app control::plugins::check::tests::ag6_the_errors_come_first_and_an_answer_has_at_most_fifty` | Проходит |
| П. 2: метод в списках | `application faces::ag1_qa1_…` (`THROUGH`), `review_a_fixes::ag5_every_method_that_acts_makes_code_run_as_the_agent` (`Runs::Nothing`), `acceptance::ag4_qa1_…` и `ag4_any_change_of_an_agent_rolls_back_with_one_command` (вызов в сцене: ни изменения, ни файла), `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` | Проходят |
| П. 2: ждущие методы не видны агенту | `control_api port::ag1_ag7_no_face_and_no_text_names_a_method_that_waits`, `errors::ag6_the_class_says_who_is_to_blame` (имена целиком) | Проходят |
| П. 3: `plugins.port-info` | Остаётся в `NOT_YET`; `control_api port::ag12_ag13_ag14_…` — шаг 6 | Проходит |
| П. 4: мера порога в `plugins.list` | `application reading::ag12_ag17_the_list_of_plugins_says_the_port_from_the_folder_and_the_time_of_the_code` (у сторонних есть и не больше `code_microseconds`, у встроенных нет) | Проходит |
| П. 4: строка окна Plugins | `app builtin plugins::ag14_ag16_ag17_the_window_says_the_port_of_a_plugin_and_why_it_fell_back` | Проходит |
| П. 4: модули пересобраны, отпечатки | `plugin_host rust_guest modules::qa3_ag13_…`, все 330 тестов хоста | Проходят |
| П. 5: строка человека | `application control_person::ag5_the_person_of_the_example_answers_what_no_face_of_the_api_reaches` (до вопроса — не нажимает; после — один раз; кнопка показала вопрос; вопрос снят) | Проходит |
| П. 6: справочник, штамп, рецепты | `control_api reference::ag1_ag7_…`, `agent_docs`, `review_b`, `application recipes::*` | Проходят |

## 4. Мутации

| № | Слой | Правка | Тест, который упал |
| --- | --- | --- | --- |
| B1 | `target/` на одну версию набора | удаляется только без метки (другая версия не удаляет) | `core rust_build::tests::ag13_the_target_of_a_copy_is_for_one_version_of_the_set` |
| B2 | Переназначение каталога набора | из флагов набора убрано `--remap-path-prefix` | `plugin_host rust_guest build::ag13_qa3_…` (байты другие) |
| B3 | Настройки `cargo` набора | `--config` набора не передаются | тот же (сборка не находит SDK) |
| C1 | Нет проекта порта — `port.no-project` | проверка состояния `port` выключена | `application port_check::ag13_ag6_…` |
| C2 | Ошибки первыми | сортировка убрана | `app control::plugins::check::tests::ag6_…` |
| C3 | Не больше 50 | `truncate` убран | тот же |
| C4 | Тулчейн — `require()` (вопрос человеку) | корень без проверки | `application port_check::ag13_ag6_…` |
| C5 | Мера порога в учёте | служба даёт `None` | `application reading::ag12_ag17_…` |
| C6 | Строка окна Plugins | строка не выводится | `app builtin plugins::ag14_ag16_ag17_…` |
| C7 | Человек нажимает, только когда спрашивают | условие `asking` убрано | `application control_person::ag5_…` |

Все десять упали (6–38 с каждая); файлы возвращены из копий, проверено сравнением строк. Тест `rust_guest build::sec1_on_the_set_of_the_host_…` держит те же слои, что тесты ядра шага 4а (песочница, ссылка, сторож, их мутации M3, N4, M8 там), отдельной мутацией на наборе хоста не проверялся.

## 5. CI

Первая часть (`d700b456`): `WEBCYCLONE_TEST_RUST_TOOLCHAIN=<общий каталог> CARGO_INCREMENTAL=0 sh scripts/ci.sh` — все шаги, 3313 тестов. Вторая: первый прогон остановился на политике `application policy strings::qa4_the_errors_the_application_shows_are_texts_of_its_resources` — тексты трёх отказов были в коде приложения; они перенесены в ядро (`rust_build::no_port`, `set_not_laid_out`, `no_data_directory`), второй прогон — **все шаги прошли**: 3315 тестов, 19 пропущены (прежние), тесты сборки шли на общем тулчейне, нестабильных падений не было. До `ci.sh`: `control_api` 112 из 112, хост 330 из 330, списки методов приложения и рецепты.

## 6. Числа

Нагрузка машины 9–16 (рядом станции). Тулчейн — общий каталог.

| Что | Число |
| --- | --- |
| `plugins.port-check` через сокет, плагин в 4 строки, свежий каталог данных (раскладка набора, контроль песочницы, `cargo check` с зависимостями) / повторно | 1,43 с / 0,18 с |
| Проверка `acme.todo` путём сборщика (`build_port … check`), свежий каталог данных: время процесса / `cargo` | 1,99 и 1,08 с / 1,47 и 0,99 с, пик группы 236–244 МиБ |
| То же, повторно (копия `src/` переписана) | 0,34–0,44 с / 0,24–0,25 с, пик 140–144 МиБ |
| Сборка модуля `acme.todo` сборщиком приложения: холодная / повторная | 3,59 с (пик 269 МиБ) / 2,11 с |
| Пять образцовых модулей сборщиком приложения подряд, свежие копии | 15 с (тест `ag13_qa3_…`) |
| Байты модуля после правки контракта | `acme_todo.wasm` 384 093 байта (как прежде по длине), отличаются 39 байт — контрольная сумма SDK в наборе |

## 7. Не сделано и не проверено

- **`plugins.port-info`** — ждёт шага 6 (решение, раздел 3).
- **Сборка в настоящем окне** приложения (не в тестах) не запускалась: правило станции — приложение и `ctl` только с временным каталогом настроек; проверено тестами приложения на `TestAppContext` и тестами хоста на настоящем тулчейне.
- **Сломанные версии `acme_todo`** (`--cfg …`) сборщиком приложения не собираются и не сравниваются: им нужен флаг, которого у сборщика нет и не должно быть.
- **Цикл в константе и окружение приложения на наборе хоста** не повторены (свойства сторожа и `env_clear`, не набора; на тестовом наборе — проходят).
- **Отказ раскладки набора системой** (повтор `0114`) тестом не проверен: раскладка — функция хоста, повтор — обёртка `writes::write` обработчика.
- Под нагрузкой соседних станций числа шумные (раздел 6).

## 8. Что нужно шагу 6

| Что | Где |
| --- | --- |
| Сборка модуля | `rust_build::build_in_background(BuildRequest::new(id, &rust_src, set.build_set()?, &root, &<данные>/builds, Mode::Build), name, operations)` → `Built::module` (`path`, `sha256`, `bytes`); набор — как в `check.rs` (`laid_out_set`, `<данные>/rust-sets`) |
| Ответ `build` | `check::build(built)` — та же форма для `plugins.port-activate` |
| Тулчейн | `app.rust_toolchain.require()` (фоновая задача) |
| `plugins.port-info` | Выход из `NOT_YET` вместе с воротами: `uncovered` — то же правило, что отказ `port.uncovered-handlers`; `checked` — из записи ворот; `machine.compiler` — `RustToolchain::state()`, `machine.sandbox` — `rust_build::sandbox_works(&<данные>/builds)` |
| Версия набора в записи ворот | `set::sha256()` (она же метка `target`) |

## 9. Вопросы оркестратору и владельцу

| № | Кому | Вопрос | Варианты | Сделано по рекомендации |
| --- | --- | --- | --- | --- |
| 1 | Оркестратору | `plugins.port-info` до шага 6 | а) **ждёт шага 6** (форма требует `uncovered`, пустой список — неправда); б) отвечает сейчас, а `uncovered` в форме `0125` становится необязательным (отсутствует, пока не посчитано) — правка формы и `0125`; в) считать `uncovered` сейчас своим правилом — второе место правила ворот | а |
| 2 | Оркестратору | Проверка порта не требует заморозки | а) **не требует**: агент проверяет перенос, пока пишет; включение (шаг 6) требует; б) требовать `plugin.not-frozen`, как включение | а |
| 3 | Оркестратору | API 0.10.0 и соседняя станция шага 3 | Шаг 3 тоже выводит метод из `NOT_YET` и, вероятно, поднимет версию: при слиянии — одна версия 0.10.0 для обоих (новые методы в одной младшей версии) или 0.11.0 для второго. Рекомендую одну 0.10.0 и общий `since` | — |
