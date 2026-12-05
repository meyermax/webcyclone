# Этап 4, шаг 9, часть вторая: грамматика плагинов

Дата: 2026-12-05. Ветка `s4-grammar` (станция «Грамматика плагинов»), начата на `3730a26`. Решение — `docs/decisions/0080-plugin-grammar.md`. Требования: PL-11, PL-16, AR-4, AR-5, SEC-1, SEC-2, REL-1, UI-5, QA-3.

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT) не менялся**: вклада `language.grammar` 0.4.0 (`module`, `highlights`, `folds`) хватило. `update-plugin-api.sh` и `build-plugin-engine.sh` не нужны.
- **Ядро (`crates/core`) не менялось.**
- **`Cargo.toml`, `Cargo.lock`, `THIRD_PARTY_LICENSES.md` корня — коммит `6575d5e` станции заморозки перенесён как есть (`git cherry-pick`)**: wasmtime и wasmtime-wasi `=51.0.0` → `=51.0.1`. Причина: 2026-12-04 опубликованы RUSTSEC-2026-0633…0648 на wasmtime 51.0.0, `cargo deny --locked check` падал на `advisories` без моих правок (проверено до переноса: `advisories FAILED`, после — `advisories ok`). Правка та же, что в `s4-freeze`, при слиянии совпадёт; решает оркестратор.
- **`scripts/ci.sh`**: +13 строк — шаг «grammar modules of the tests (PL-11, QA-3)» после шага модуля-движка: с wasi-sdk и целью `wasm32-wasip1` — `sh scripts/build-grammar-modules.sh --check`, без них — сообщение (отметку входов сверяет тест в шаге «tests»).
- **`crates/app/src/application.rs`**: подключение грамматик к редактору (`PluginGrammars`, `connect_grammars`), `LateFolders` вместо `language_servers::no_folders()`, строка `projects::plugins(...)` поднята выше (до редактора: ей нужен хост грамматик процесса); `folders.set(third_party.folders())` после `ProjectPlugins::start`.
- **`crates/plugin_host`** (общий со станциями разрешений и заморозки): моё — новый модуль `src/grammar/` (`mod.rs`, `sandbox.rs`, `protocol.rs`), тесты `tests/grammar/`, данные `tests/grammars/`, пример `examples/grammar_measures.rs`. В чужих файлах — построчно: `lib.rs` (+1 строка `pub mod grammar`), `manifest/mod.rs` (+9 строк: проверка файлов грамматики в `read_folder`, только черновик), `lifecycle/mod.rs` (поле и метод `grammars()` у `ProcessPlugins`), `lifecycle/project.rs` (`folders()`, `grammars()`, тип `FolderOf`, `registered_folder`, отпечаток файлов грамматики: плагин с новой грамматикой регистрируется снова; заморозка читает файлы грамматик; `grammar_folder`), `lifecycle/frozen.rs` (после слияния заморозки: файлы грамматик в снимке, в отпечатке и в «черновик отличается»).
- **Слияние `main`** (влиты `s4-freeze` и `s4-permissions`): конфликты — `lifecycle/mod.rs` (поля `grammars` и `answers`, `bytecode` рядом), `lifecycle/project.rs` (регистрация: `set_granted` и отпечаток грамматики), `manifest/mod.rs` (заморозка вынесла `read_with_files`; проверка грамматики осталась в `read_folder`); имя `folder_of` заморозки совпало с моим — моё стало `registered_folder`. Перенесённый коммит wasmtime 51.0.1 совпал с коммитом заморозки, конфликта нет. После слияния разрешения требуют `processes` для программы сервера: тестовый плагин запрашивает `server.sh`, тест выдаёт запрошенное (`GrantAsked`).
- **`crates/editor`**: новый `plugin_grammar.rs` (+ `plugin_grammar_tests.rs`); `plugin_languages.rs` (владелец и вклад языка, фабрика с грамматикой), `document.rs` (фабрика при открытии и смене языка, сеанс уходит с документом), `services.rs`, `plugin.rs` (`connect_grammars`), `tabs.rs`, `lib.rs`; тесты — `tests/documents/grammar.rs`, обвязка `desk.rs` (`open_with`) и строка в `main.rs`.
- **`crates/app`**: новый `src/grammars.rs`; `language_servers.rs` (`LateFolders`), `lib.rs`; тесты — `tests/application/plugin_grammar.rs` и строка в `main.rs`; пример `examples/plugin_grammar`.
- **SDK**: `plugin-sdk/grammar/` (гость), `plugin-sdk/build-grammar.sh`, строка в `plugin-sdk/README.md`. **Справочник** `crates/plugin_api/GUIDE.md` — абзац о грамматике в разделе языков. `scripts/build-grammar-modules.sh` — новый. `docs/backlog.md` — 6 строк в конце.

## 2. Что сделано

1. **Хвосты первой части.** (а) `plugin_host::manifest::read_folder` зовёт `core::check_grammar_files` для каждого `[[language]]` с грамматикой; ошибка `languages.invalid-grammar` — на строке вклада (`ReadManifest::locate`). (б) Приложение берёт папку стороннего плагина у хоста: `ProjectPlugins::folders()` (слабая ссылка на проект) через `LateFolders`; программа языкового сервера места `plugin` запускается из папки.
2. **Формат и гость.** Грамматика плагина — один модуль `wasm32-wasip1`: гость SDK на Rust (`unsafe_code = "forbid"`), tree-sitter 0.26.13 и грамматика автора; запросы — файлы папки плагина. Гость — команда WASI, обслуживает запросы stdin до конца stdin; предикаты запросов исполняет привязка Rust. Сборка автором — `plugin-sdk/build-grammar.sh <папка | crates.io:пакет@версия> <модуль>` (wasi-sdk и цель `wasm32-wasip1`); `unsafe` вызова функции языка остаётся в Rust-привязке грамматики (`tree-sitter init`), не в продукте. Тестовые модули JSON, CSS и враждебный собраны этим же скриптом (`scripts/build-grammar-modules.sh`), лежат с отметкой входов и перечнем лицензий.
3. **Хост.** Второй вид модуля: свой `Engine` с эпохами, стеком 2 МиБ, кэшем wasmtime в `<plugin_cache>/grammar`; импорты — только WASI, неизвестные функции WASI — ловушки с именем, импорт не WASI — отказ до экземпляра; компиляция раз на байты модуля в фоне; экземпляр на документ на своём потоке; пределы времени, памяти, стека, размеров. Враждебная грамматика — ошибка `grammar.*` и состояние `GrammarState::Failed`, пользователю — сообщение.
4. **Редактор.** `PluginHighlighter` через публичную фабрику gpui-kit: правка сдвигает цвета сразу, текст и правки уходят хосту, ответ сдвигается правками, сделанными после него, и применяется; набор не ждёт. Имена захватов → роли темы в момент отрисовки (смена темы перекрашивает). Правки форка не понадобились.
5. **Жизнь.** Плагин снят — подсветчика нет, экземпляр ушёл; файлы грамматики изменились — плагин регистрируется снова, документ получает новый сеанс; документ закрыт — сеанс уходит с ним, даже когда редактор закрытой вкладки жив (найдено: `EditorState` закрытого документа не освобождается — backlog). Замороженный плагин (заморозка влита во время работы) красит грамматикой своего снимка: заморозка кладёт модуль и запросы в `frozen/`, отпечаток их покрывает.
6. **Тесты, замеры, снимки** — разделы 3, 5, 6.
7. **CI** — шаг модулей грамматик; `cargo deny` из корня; лицензии модулей — `crates/plugin_host/tests/grammars/THIRD_PARTY_LICENSES.md`.
8. **Запись решения** `0080`.

## 3. Чем проверено

Новые тесты — 48: хост 18 (`cargo nextest run -p webcyclone-plugin-host --test grammar`) и 1 модульный (`--lib grammar`), гость 8 (`cd plugin-sdk/grammar && cargo test`), редактор 8 модульных (`cargo test -p webcyclone-editor --lib plugin_grammar`) и 3 на окне (`cargo nextest run -p webcyclone-editor --test documents grammar`), приложение 9 (`cargo nextest run -p webcyclone-app --test application -E 'test(/plugin_grammar/)'`). Все проходят.

| Требование или пункт | Чем проверено | Результат |
| --- | --- | --- |
| п. 1а, PL-11: читатель `plugin.toml` проверяет файлы грамматики, ошибка на строке вклада | `application plugin_grammar::pl11_a_folder_of_a_plugin_with_a_language_its_grammar_and_its_server_works`: плагин без файла модуля — `Failed(languages.invalid-grammar)`, `plugin.toml` строка 5 (`[[language]]`) | Проходит |
| п. 1б, PL-11: папка плагина у хоста, сервер места `plugin` | тот же тест: настоящая папка в каталоге глобальных плагинов, `server.sh` в ней, диагностика сервера пришла; язык `jsonl`; цвета — как у той же грамматики нативно | Проходит |
| п. 2: формат, гость на Rust, предикаты | гость: `pl11_the_predicates_of_a_query_are_checked`, `pl11_an_edit_inside_a_token_is_coloured_again_for_the_predicates`, `pl11_of_two_captures_that_start_together_the_later_one_wins`, `pl11_a_text_is_coloured_in_runs_that_do_not_overlap`, `pl11_an_edit_colours_again_what_changed_as_a_new_text_would`, `pl11_a_query_with_an_error_says_where`, `pl11_folds_are_the_nodes_of_their_query`, `pl11_ranges_grow_to_whole_lines_and_join`; хост: `colours::pl11_the_predicates_of_a_query_are_checked_in_the_module` (все шесть видов; без предикатов строка получает пять захватов) | Проходят |
| п. 2: сборка скриптом SDK, воспроизводимость | `sh plugin-sdk/build-grammar.sh crates.io:tree-sitter-json@0.24.8 <файл>` в каталоге сборки вне репозитория — те же байты (`cmp`); `sh scripts/build-grammar-modules.sh --check` — «the modules are what their sources build», `cargo deny` графа модулей — `advisories ok, bans ok, licenses ok, sources ok` | Совпадает |
| п. 2, QA-3: отметка входов | `modules::pl11_qa3_the_grammar_modules_are_built_from_their_sources` | Проходит |
| п. 3, PL-16, REL-1: бесконечный цикл, память, рекурсия | `hostile::pl16_rel1_a_grammar_that_never_returns_is_stopped_at_its_limit` (`grammar.too-slow` не раньше предела 1,5 с), `…_takes_memory_is_stopped_at_its_limit` (`grammar.too-big` при пределе 96 МиБ, процесс вырос меньше 160 МиБ), `…_recurses_without_end_is_stopped` (`grammar.too-deep`); в каждом: состояние `Failed { broken: false }`, сеанс отвечает той же ошибкой, новый экземпляр той же грамматики красит, пользователю сказано один раз, экземпляров не осталось | Проходят |
| п. 3, SEC-1: чужие импорты, файлы | `hostile::sec1_a_module_that_imports_what_a_grammar_is_not_given_is_refused` (`env::launch` — `grammar.imports`, экземпляров 0), `hostile::sec1_a_grammar_that_opens_a_file_is_stopped` (`fopen` — ловушка `fd_prestat_get`, `grammar.failed` с именем функции) | Проходят |
| п. 3: мусор вместо модуля, не команда, нет файла | `hostile::pl16_rel1_garbage_instead_of_a_module_is_an_error`, `…_a_module_without_a_start_is_no_grammar`, `…_a_module_that_is_not_in_the_folder_is_an_error` | Проходят |
| п. 3, REL-1: сломанный ответ модуля | `grammar::protocol::tests::rel1_a_broken_answer_is_an_error` | Проходит |
| п. 3, AR-4: зависшая грамматика не держит другие | `life::ar4_a_grammar_that_hangs_holds_no_other_document` | Проходит |
| п. 4, PL-11: цвета те же, что нативно, файл в тысячи строк | `application plugin_grammar::pl11_ui5_a_large_file_is_coloured_as_the_grammar_colours_it_natively`: 4000 строк, сравнение прогонов стиля по каждому байту с `SyntaxHighlighter` gpui-kit для `json` с той же грамматикой и тем же запросом, в светлой и тёмной теме и теме окна; правка в середине — снова равны | Проходит |
| п. 4: предикаты в окне | `application plugin_grammar::pl11_the_predicates_of_a_query_colour_as_natively`: тот же запрос с предикатами на нативной грамматике (`GrammarConfig` gpui-kit) | Проходит |
| п. 4, AR-4: набор не ждёт, цвета сдвигаются, ответ сдвигается правками после него | редактор: `documents grammar::pl11_ar4_the_colours_come_when_the_grammar_answers_and_typing_never_waits`, модульные `pl11_ar4_the_colours_move_with_the_edits_until_the_grammar_answers`, `pl11_ar4_an_answer_is_moved_by_the_edits_made_after_its_request`, `pl11_an_answer_replaces_the_runs_of_its_regions_only`; приложение: `pl16_rel1_ar4_a_grammar_that_never_returns_leaves_the_document_without_colours` (набор во время зависания) | Проходят |
| п. 4, UI-5: роли темы, неизвестный захват без цвета, смена темы | `plugin_grammar::tests::pl11_ui5_the_theme_colours_the_captures_and_an_unknown_one_has_none`; сравнение с нативным в обеих темах (выше) | Проходят |
| п. 4: свёртки | гость `pl11_folds_are_the_nodes_of_their_query`, хост `colours::pl11_the_folds_of_a_grammar_are_the_nodes_of_its_query`, редактор `pl11_the_folds_move_with_the_edits`, `pl11_the_folds_of_an_answer_replace_the_ones_of_its_regions` | Проходят; в окне не сняты |
| п. 5: плагин снят / перезагружен | редактор `documents grammar::pl11_a_plugin_registered_again_gives_a_new_session_and_one_that_goes_takes_it`; приложение `pl11_rel1_a_new_grammar_colours_the_document_again_and_a_plugin_that_goes_takes_it` (новый `highlights.scm` в папке плагина проекта — документ перекрашен, экземпляр один; папка удалена — простой текст, экземпляров 0) | Проходят |
| п. 5, REL-1: сто циклов открыть—закрыть | хост `life::pl11_rel1_a_hundred_documents_opened_and_closed_leave_no_instance` (процесс +<16 МиБ, сделано 110 экземпляров); приложение `pl11_rel1_a_hundred_documents_opened_and_closed_leave_nothing` — экземпляров 0 после каждого закрытия, процесс +1,9 МиБ за 100 циклов | Проходят |
| п. 5, PL-21: замороженный плагин берёт грамматику из снимка | `application plugin_grammar::pl11_pl21_a_frozen_plugin_colours_with_the_grammar_of_its_snapshot`: Freeze Plugin кладёт `grammar/module.wasm` и `highlights.scm` в `frozen/`; новый запрос в папке — «черновик отличается», документ, открытый снова, красится прежним; Unfreeze Plugin — новым | Проходит |
| п. 6: два языка двух плагинов | хост `life::pl11_two_grammars_of_two_plugins_colour_at_once`; приложение `pl11_two_languages_of_two_plugins_are_coloured_by_their_grammars` (JSON и CSS с внешним сканером, оба как нативно, два экземпляра) | Проходят |
| п. 6, SEC-2: недоверенный проект | `application plugin_grammar::sec2_the_grammar_of_a_plugin_of_an_untrusted_project_does_not_run`: плагин проекта не прочитан, файл — простой текст без подсветчика, экземпляров грамматики не сделано; после доверия — раскрашен | Проходит |
| п. 6: замеры, снимки | разделы 5, 6 | Получены |
| п. 7: CI | шаг `ci.sh`, раздел 9 | см. раздел 9 |

## 4. Мутации: что говорят новые тесты без правки

Скрипт мутаций вне репозитория (scratchpad): правка — прогон названных тестов — восстановление из копии с `utime`. Первый проход нашёл 5 мутаций, которые тесты не ловили; после усиления тестов (отмечено *) пойманы все, кроме двух, о которых ниже.

| Мутация | Какой тест падает и что говорит |
| --- | --- |
| Срок запроса не назван «too-slow» | `hostile::…never_returns…`: left `grammar.failed`, right `grammar.too-slow` |
| Отказ в памяти не запомнен | `hostile::…takes_memory…`: `grammar.too-slow` вместо `grammar.too-big` |
| Переполнение стека не названо | `hostile::…recurses…`: `grammar.failed` вместо `grammar.too-deep` |
| Импорты не из WASI приняты | `hostile::sec1_a_module_that_imports…`: код не `grammar.imports` |
| Не данные функции WASI не определены ловушками | `hostile::…never_returns…`, `sec1_a_grammar_that_opens_a_file…`: модуль не инстанцируется, «a text that is not hostile» |
| Нет проверки `_start` | `hostile::pl16_a_module_without_a_start…`: `Failed { … "failed to find function export `_start`" }` |
| Сломанная грамматика пробуется снова | `colours::pl11_a_query_with_an_error…`: «no new instance for a broken grammar» |
| Пользователю говорится на каждую ошибку * | `hostile::…never_returns…`: «told once» (третий документ с тем же текстом) |
| Место ошибки запроса без строки | `colours::pl11_a_query_with_an_error…`: left `(0, 3)`, right `(2, 3)` |
| Протокол принимает прогон вне области | `protocol::tests::rel1_a_broken_answer_is_an_error`: «a run outside its region» |
| Прогоны не сдвигаются правкой | `plugin_grammar::tests::pl11_ar4_the_colours_move…` |
| Ответ не сдвигается правками после запроса | `…pl11_ar4_an_answer_is_moved…` |
| Старый прогон на краю области выброшен целиком | `…pl11_an_answer_replaces_the_runs_of_its_regions_only` |
| Грамматика с ошибкой оставляет цвета | `…pl11_rel1_a_grammar_that_failed…` |
| Два запроса сразу | `…pl11_ar4_an_answer_is_moved…`: «one request at a time» |
| Позднее свойство стиля не побеждает * | `…pl11_ui5_the_theme_colours…`: «the number over the keyword» |
| Свёртки не сдвигаются | `…pl11_the_folds_move_with_the_edits` |
| Плагин, зарегистрированный снова, оставляет прежний сеанс | приложение `pl11_rel1_a_new_grammar_colours_the_document_again…`: «not in time: coloured by the new version» (на уровне редактора не ловится — его тест снимает плагин между регистрациями) |
| Нет подсветчика грамматики | `documents grammar::pl11_ar4_the_colours_come…` и `…registered_again…`: «a session for the document» (сеансов 0) |
| Гость: тот же узел не берёт имя предыдущего | гость `pl11_a_text_is_coloured_in_runs_that_do_not_overlap`: у ключа разные имена вместо `["property", "property"]` |
| Гость: правленые места не перекрашиваются * | гость `pl11_an_edit_inside_a_token_is_coloured_again_for_the_predicates`: регион не содержит правку |
| Гость: области не до целых строк | гость `pl11_ranges_grow_to_whole_lines_and_join` |
| Гость: при равном начале старше найденный раньше * | гость `pl11_of_two_captures_that_start_together…`: `["inner","outer"]` |
| Читатель `plugin.toml` не проверяет файлы грамматики | приложение `pl11_a_folder_of_a_plugin…`: плагин без модуля `Registered` |
| Приложение не знает папки плагина | тот же: «not in time: the colours of the grammar» |
| Новые файлы грамматики не регистрируют плагин снова | приложение `pl11_rel1_a_new_grammar…`: «coloured by the new version» |
| Сеанс остаётся с редактором закрытого документа | приложение `pl11_rel1_a_hundred_documents…`: «the instance is gone» |
| Замороженный берёт грамматику из папки | приложение `pl11_pl21_a_frozen_plugin…`: «the grammar of the snapshot» |
| В снимок не пишутся файлы грамматики | тот же: «grammar/module.wasm in the snapshot» |

Не пойманы: (1) убрать `jobs.close()` из `Drop` сеанса — равносильная мутация: сброс единственного отправителя закрывает канал сам; (2) проверка версии протокола модуля — нет модуля другой версии, тест не написан (раздел 9).

## 5. Замеры

`--release`, изнутри процесса. Окно — `crates/app/examples/plugin_grammar` (`measure <config> <project> -NSAppSleepDisabled YES`), приложение не активно и фокуса не берёт; хост — `crates/plugin_host/examples/grammar_measures`. Текст окна — JSON Lines 10 000 строк, 1041 КиБ, тот же текст встроенным JSON (`.json`) и языком плагина (`.jsonl`, модуль `json.wasm` и запрос JSON gpui-kit). Загрузка машины 8–18 (рядом станции).

| Что | Язык плагина | Встроенный JSON |
| --- | --- | --- |
| Набор: ввод символа на потоке окна (медиана / 95% / худший из 200) | 0,30 / 0,73 / 0,80 мс | 0,11 / 0,18 / 0,31 мс |
| Набор: ввод и кадр | 2,54 / 5,62 / 7,89 мс | 2,97 / 7,22 / 8,40 мс |
| Кавычка перед числом — до цвета строки на экране (из 20) | 7,9 / 18,0 / 18,0 мс | 5,8 / 7,4 / 7,4 мс |
| Первые цвета 10 000 строк после Open File, первый документ (модуль компилируется) | 441 мс | 77 мс |
| То же, следующие документы (медиана из 5) | 321 мс | 82 мс |
| Память процесса на документ 10 000 строк (5 документов) | 86 МиБ | 41 МиБ |

Хост (`grammar_measures`): компиляция модуля 111 мс без кэша, из кэша wasmtime 6,8 мс; новый экземпляр с запросом 0,12 мс; цвета всего текста — 806 КиБ (JSON, один объект в корне) 170 мс, 200 005 прогонов; JSON Lines 1041 КиБ 277 мс, 300 000 прогонов; символ в середине (правка, весь текст в экземпляр, разбор с прежним деревом, цвета изменившегося) — 5,5 мс JSON, 5,1 мс JSON Lines, худший 6,9 мс; память процесса на экземпляр с раскрашенным текстом 49,7 МиБ; грамматика, которая не возвращается, остановлена через 501 мс при пределе 500 мс.

Что видно: набор грамматику не ждёт (ввод на 0,2 мс дороже встроенного — правка сдвигает прогоны и уходит в очередь), цвета после правки приходят за единицы миллисекунд. На символ нативный tree-sitter того же текста тратит ~4 мс (разбор с прежним деревом ~2 мс и `changed_ranges` ~2 мс по 10 000 детей корня — замер гостя нативно), в WASM ~5 мс. Первые цвета в 4 раза дольше встроенных: гость красит весь текст и передаёт все прогоны (3,6 МБ), встроенный разбирает в фоне и запрашивает только видимое (backlog: сначала видимое). Память — дерево и копия текста в линейной памяти экземпляра.

Найдено замером и исправлено: запрос свёрток гость сначала исполнял по всему документу на каждой правке — 65 мс на символ в окне при 5 мс у хоста без свёрток; теперь свёртки ищутся в областях ответа, редактор заменяет свёртки этих строк.

## 6. Снимки

`docs/plans/stage-4/evidence/plugin-grammar-light.png`, `plugin-grammar-dark.png` — `cargo build -p webcyclone-app --example plugin_grammar && target/debug/examples/plugin_grammar pictures <light|dark> <config> <project> docs/plans/stage-4/evidence`: окно без фокуса, кадры рисуются явно, снимок — `render_to_image`. Файл `example.jsonl` языка плагина `jsonl`: числа, строки, `true`/`false`/`null`, экранирования раскрашены грамматикой плагина в WASM ролями темы. Процессы завершились сами (`DONE`); обёртка завершила бы зависший по PID.

## 7. Новые зависимости и `cargo deny`

- Граф приложения: **новых крейтов нет**; `Cargo.toml`/`Cargo.lock` корня изменились только переносом wasmtime 51.0.1 (раздел 1). `cargo deny --locked check` — шаг `ci.sh`, прошёл.
- Гость SDK (`plugin-sdk/grammar`, вне рабочего пространства): `tree-sitter =0.26.13` (MIT; с ним `regex` 1.13.2, `regex-automata`, `regex-syntax` — MIT OR Apache-2.0; `aho-corasick`, `memchr` — Unlicense OR MIT; `streaming-iterator` — MIT OR Apache-2.0; `tree-sitter-language` 0.1.9 — MIT; сборочные `cc`, `serde_json` и др. в модуль не входят); для тестов гостя — `tree-sitter-json =0.24.8` (MIT). Грамматики тестовых модулей — `tree-sitter-json` 0.24.8 и `tree-sitter-css` 0.23.2 (MIT, crates.io). Перечень лицензий кода внутри модулей — `crates/plugin_host/tests/grammars/THIRD_PARTY_LICENSES.md` (cargo-about с настройками корня). `cargo deny --config deny.toml check` графа модулей — шаг `build-grammar-modules.sh --check`: `advisories ok, bans ok, licenses ok, sources ok`.
- Сеть: только crates.io (пакеты уже были в кэше). Инструменты не ставились: wasi-sdk 34.0 машины (только чтение), цель `wasm32-wasip1` уже была.

## 8. Что нужно следующим шагам

- **Шаг 11 (окно Plugins).** Состояние грамматики — `Grammar::state()` (`GrammarState`), его ошибки пользователь видит сообщением окна; в `PluginStatus::problems` грамматика пока не пишет — окну стоит показать их (метод `ProjectPlugins` поверх `PluginGrammars`). Экземпляры и их память — `ProjectPlugins::grammars().instances()`, `made()`; память по плагину не считается.
- **Шаг 12 (SDK и примеры).** `plugin-sdk/build-grammar.sh` и гость готовы; пример плагина языка с грамматикой (папка грамматики с `tree-sitter init`) и руководство — шаг 12.
- **Шаг 13 (замеры).** `crates/plugin_host/examples/grammar_measures.rs`, `crates/app/examples/plugin_grammar` (`measure`).
- **Заморозка** (влита): грамматика в снимке сделана здесь; раздел 5 `0079` не перечисляет файлы грамматик в снимке — оркестратору дописать строку или оставить ссылку на `0080`.

## 9. Что не сделано и не проверено

**CI.** `sh scripts/ci.sh` до слияния `main` — «all steps passed», 2370 тестов прошли, 10 пропущены (nextest 169 с); шаг «grammar modules of the tests» пересобрал три модуля и сравнил байты (83 с). После слияния `main` (заморозка и разрешения): первый прогон остановлен по просьбе оркестратора (диск полон; `cargo clean -p webcyclone-app` освободил 54,1 ГиБ); второй — 4 падения не моих тестов под нагрузкой: три `shell status_bar::ui7_*` — `documents.unreadable … Operation not permitted (os error 1)` при чтении только что записанного файла (агент защиты, `0046`), `projects ui8_rel1_a_hundred_projects…` — `call.timeout` команды плагина за 5 с; все четыре прошли по отдельности; третий прогон — «all steps passed», 2414 тестов прошли, 11 пропущены (nextest 231 с), модули грамматик пересобраны и совпали (56 с), `cargo deny` — прошёл. Загрузка машины 7–25.

- Готовые `tree-sitter-*.wasm` чужой сборки, инъекции языков, контекст набора по дереву, подсветка языков плагинов в предпросмотре поиска — backlog.
- Свёртки в окне не сняты (проверены тестами гостя, хоста и редактора).
- Проверка версии протокола модуля не покрыта тестом: модуля другой версии нет.
- `EditorState` закрытого документа не освобождается (не моя правка, найдено пробой): сеанс грамматики от этого защищён, сам редактор — backlog.
- Первые цвета файла 10 000 строк в 4 раза дольше встроенного языка (раздел 5) — backlog: сначала видимое.
- Память на документ 10 000 строк — 86 МиБ против 41 МиБ встроенного.
- Windows и Linux — не проверено. Другие грамматики, кроме JSON и CSS, — не проверено.

## 10. Вопросы владельцу

1. **Тестовые модули в репозитории** — три файла по 1,3–1,4 МБ (`json.wasm`, `css.wasm`, `hostile.wasm`), как модуль-движок и модуль преобразователя. Принять? Иначе тесты хоста и приложения требуют wasi-sdk на каждой машине.
2. **Новая версия только файлов грамматики** регистрирует плагин снова — заодно перезапускается его языковой сервер. Принять до отдельного сигнала (backlog)? Рекомендую принять: это цикл автора грамматики, не пользователя.
3. **Пределы грамматики**: 2 с на запрос, 256 МиБ памяти, текст до 16 МиБ (больше — без цвета). Рекомендую оставить.
4. **wasmtime 51.0.1** — перенесён коммит станции заморозки (теперь он и в `main`): решение оркестратора, вопрос снят слиянием.
