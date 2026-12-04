# Этап 4, шаг 2: преобразователь TypeScript

Дата: 2026-12-04. Ветка `s4-typescript`, начата на `3c65d5d`. Станция «Преобразователь TypeScript». Требования: PL-1, PL-16, PL-21, AG-6, AR-4, SEC-1, REL-1, QA-3. Запись решения — `docs/decisions/0072-plugin-typescript.md`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0; загрузка во время замеров 21–49 (рядом станции «Контракт 0.4.0» и «Генератор и движок»).

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT)** — не менялся. Нужно от 0.4.0: структурное место в `api-error` (путь от папки плагина, строка и столбец UTF-16). До него место — строкой `plugin <id>, file <путь>:<строка>:<столбец>`; переезд — одна функция `Problem::api_error` в `crates/plugin_typescript/src/problem.rs`.
- **Ядро** (`core`, `ui`, `editor`, `plugin_api`) — не менялось.
- **Общие файлы** (построчно, без переформатирования соседнего):
  - `Cargo.toml` корня: член `crates/plugin_typescript`, строка `webcyclone-plugin-typescript` в `[workspace.dependencies]`, блок `wasmtime = "=51.0.0"` с признаками пробы движка после строки `wit-parser` — текст и место согласованы со станцией «Генератор и движок» сообщением; она берёт блок дословно и ставит `wasmtime-wasi` строкой сразу после него (при слиянии это соседние вставки — возможен тривиальный конфликт).
  - `Cargo.lock`: +48 пакетов (wasmtime 51 и его граф) и +50 пакетов dev-зависимости `swc_ts_fast_strip` (только тесты).
  - `crates/app/Cargo.toml`: `webcyclone-plugin-typescript.workspace = true`. Политика архитектуры требует, чтобы приложение зависело от каждого крейта; поэтому wasmtime с этого шага в графе приложения (у станции движка он придёт туда же через `plugin_host`). Код приложения преобразователь не вызывает — это шаг 4; чтобы `cargo` 1.100 не предупреждал о неиспользуемой зависимости (`cargo::unused_dependencies`, `ci.sh` считает предупреждение ошибкой), в `crates/app/src/lib.rs` добавлена строка `use webcyclone_plugin_typescript as _;` рядом с такими же для `plugin_host` и `control_api`.
  - `crates/app/tests/policy/architecture.rs`: `PLUGIN_TYPESCRIPT => Allowed::Only(&[PLUGIN_API])`, крейт добавлен в проверку «ядро не зависит от встроенного плагина», новый тест `ar1_the_converter_of_typescript_and_the_core_do_not_see_each_other`.
  - `scripts/ci.sh`: шаг `sh scripts/build-plugin-typescript.sh --check` там, где установлена цель `wasm32-wasip1`.
  - `THIRD_PARTY_LICENSES.md` — пересобран `scripts/update-licenses.sh` (wasmtime, cranelift и др.); `NOTICE` — раздел о модуле и его `module/THIRD_PARTY_LICENSES.md`.
  - `docs/backlog.md` — две строки в конце.
- `third_party` не тронут; правки форка не нужны.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1. Гостевой крейт | `crates/plugin_typescript/guest` (свой `[workspace]` и `Cargo.lock`, `unsafe_code = "forbid"`): `oxc_*` =0.161.0 (только разборщик), отказ того, что не стирается (`check.rs`), стирание (`erase.rs`), список `import` / `export … from` / `import("…")` с местами и видом (`static`, `type`, `dynamic`), ответ полями с длиной (`output.rs`). Стиратель вырос из пробы; исправлено против неё: `export … from` с типами и `export type … from`, `export as namespace`, `import type x = require()`, комментарии между модификаторами, `;` после `x as T` / `f<T>` перед `(`/`[`/`` ` `` на новой строке, астральный символ в стираемом месте (2 пробела), линейное применение правок (в пробе поиск `)` был квадратичным) |
| 1. Форма модуля | Ядро `wasm32-wasip1`, команда WASI, пять импортов, которые хост даёт сам; компонент и ядро со своими экспортами требуют `unsafe` в продукте (решение `0072`, раздел 1) |
| 2. Сборка | `scripts/build-plugin-typescript.sh` и `--check`; `module/typescript.wasm` (1 067 942 байта), `module/inputs.txt`, `module/THIRD_PARTY_LICENSES.md`; тест отметки; шаг в `ci.sh` |
| 3. Крейт хоста | `crates/plugin_typescript` (`webcyclone-plugin-typescript`): `Converter::start(кэш)`, `convert(карта, вход, пределы)`, `convert_file`, `convert_folder`, `read_folder`; всё асинхронно на своём потоке; новый экземпляр на файл; пределы файла, плагина, числа файлов, памяти, стека, времени |
| 4. Ошибки | `Problem`/`Place`/`Code`, `Problem::api_error` → `ApiError` контракта; 11 кодов (решение, раздел 6) |
| 5. Столбцы QuickJS | `position::of_engine` |
| 6. Тесты | 12 тестов гостя на машине (1 игнорируемый), 11 модульных тестов хоста, 19 интеграционных (`tests/converter`), 1 тест политики |
| 7. Числа | Раздел 4 |
| 8. Политика архитектуры | Раздел 1; `cargo deny` — раздел 6 |
| 9. Запись `0072` | `docs/decisions/0072-plugin-typescript.md` |

## 3. Требования и пункты задания → чем проверено

Команда тестов хоста — `cargo nextest run -p webcyclone-plugin-typescript` (30 тестов, все прошли); гостя — `cargo test --manifest-path crates/plugin_typescript/guest/Cargo.toml` (11 прошли, 1 игнорируемый).

| Требование / пункт | Чем проверено | Результат |
| --- | --- | --- |
| PL-1: строки и столбцы JS = TS на всех образцах | `pl1_every_sample_that_erases_keeps_its_lines_and_places` (11 образцов `features`), `ag6_errors_of_the_samples_…` (`runtime.ts`, `reference.ts`), `pl1_the_plugin_of_five_files_…` (4 файла графа): каждая единица UTF-16 либо та же, либо пробел, `;` или `)`, переводы строк те же | прошли |
| PL-1: разностный тест против `swc_ts_fast_strip` strip-only | `pl1_the_eraser_gives_what_swc_strip_only_gives_on_the_corpus`: 34 файла (19 `features`, 4 `errors`, 5 плагина, 6 своих на ASI, `export … from`, обобщения, `?`/`!`, Юникод); 24 преобразуют оба — текст совпал до `;` против пробела; 8 отказывают оба; только наш отказ — декораторы и `accessor` | прошёл |
| PL-1: отказ того, что не стирается, с местами | `pl1_samples_that_cannot_be_erased_are_refused_at_their_places` (8 образцов, 10 мест), тесты гостя `check::*` | прошли |
| PL-1: правила `import` | `pl1_imports_name_files_of_the_plugin_by_the_rules`, `pl1_imports_that_name_no_file_…`, `pl1_imports_from_npm_node_missing_and_outside_are_refused_all_at_once` (4 ошибки за раз, места `2:26`, `3:26`, `4:24`, `5:24`), `pl1_an_import_cycle_converts_and_has_an_order`, `pl1_the_entry_must_be_a_file_of_the_plugin` | прошли |
| Цикл импортов в QuickJS | Пробный крейт в scratchpad на `rquickjs` 0.15.0: два модуля друг на друга — `"baa"`; кольцо из трёх — `"cb"`; модуль импортирует себя — `"object"`; чтение `const` до инициализации — `Error: x is not initialized at <anonymous> (src/b.js:1:49)` | исполняет — цикл не отказываем |
| PL-16, REL-1: вредный ввод | `pl16_harmful_sources_are_errors_and_the_next_conversion_works`: `[` ×100 000, `?:` ×100 000, вызовы ×100 000 → `plugin.too-deep`; файл 64 МиБ, 100 000 файлов (картой), 9 файлов по 2 МиБ → `plugin.too-big`; NUL → `plugin.not-text` на `2:13`; после каждого следующее преобразование работает, каждое меньше 20 с (в release — 1–2 мс, раздел 4) | прошёл |
| PL-16: память и время экземпляра | `pl16_the_memory_and_the_time_of_a_conversion_are_limited`: 12 МиБ на 20 000 строк → `plugin.too-big` за 57–101 мс; срок 1 мс на 80 000 строк → `plugin.too-slow` за 19 мс — прерывание эпохой во время работы модуля (отладочная сборка хоста) | прошёл |
| PL-16: нормальная глубина проходит | `pl16_the_stack_takes_a_nesting_deeper_than_people_write` (1000 уровней скобок, `?:`, вызовов) | прошёл |
| PL-16: неверный UTF-8, ссылка наружу, много записей | `pl16_a_file_that_is_not_utf8_is_refused_at_its_place` (`2:13`), `sec1_a_symbolic_link_out_of_the_folder_…`, `pl16_a_folder_with_too_much_…` (60 файлов при пределе 50; 10 001 запись; файл 64 МиБ без чтения) | прошли |
| PL-16: в процессе тот же ввод роняет процесс | `cargo test --manifest-path crates/plugin_typescript/guest/Cargo.toml -- --ignored`: `thread '…pl16_in_process_a_deep_source_aborts_the_process' has overflowed its stack`, `fatal runtime error: stack overflow, aborting`, процесс теста — `SIGABRT` (запускалось вручную, не в CI) | см. раздел 5 |
| SEC-1: модулю нечего взять | `sec1_the_module_imports_nothing_but_stdio_its_environment_and_its_exit` (ровно 5 импортов); `sec1_a_symbolic_link_out_of_the_folder_is_refused_and_one_inside_is_read` | прошли |
| AR-4 | `ar4_the_conversion_runs_on_a_thread_of_its_own`: первый опрос будущего — ещё не готово, вызов занял меньше четверти времени; компиляция — `Converter::start` на своём потоке | прошёл |
| AG-6 | `ag6_the_place_is_a_file_of_the_plugin_…`, `ag6_codes_are_unique_…`, `ag6_errors_of_the_samples_have_their_places_after_non_ascii_text` (`src/parse.ts:5:40` после «ё🌍», как в пробе) | прошли |
| PL-21: столбцы QuickJS и отпечаток | `pl21_a_byte_column_of_quickjs_becomes_utf16_after_cyrillic_and_emoji`, `pl21_the_place_of_a_throw_in_the_sample_of_the_probe` (11:57 → 11:54, как в пробе), `pl21_the_fingerprint_is_the_one_shasum_gives_…` | прошли |
| Кэш компиляции без `unsafe` | `pl16_the_compiled_module_is_kept_in_the_cache_the_caller_names`; `grep -rn unsafe crates/plugin_typescript` — только `unsafe_code = "forbid"` и комментарии | прошёл |
| QA-3: модуль из исходников, воспроизводимо | `pl1_the_module_is_built_from_the_sources_of_the_repository`; `sh scripts/build-plugin-typescript.sh --check` — сборка в `target/plugin-typescript-check` дала те же байты, что `target/plugin-typescript` (`49543afd…`); `strings module/typescript.wasm \| grep -c '/Users\|/private\|\.cargo'` → 0 | прошли |
| AR-1: ядро не зависит от крейта | `ar1_the_converter_of_typescript_and_the_core_do_not_see_each_other` и `ar1_ar3_our_crates_depend_on_each_other_only_as_the_architecture_allows` (`cargo nextest run -p webcyclone-app --test policy`) | прошли |
| `cargo deny` | `cargo deny check` из корня | `advisories ok, bans ok, licenses ok, sources ok` |

## 4. Числа (`--release`)

`cargo run --release -p webcyclone-plugin-typescript --example measure -- <пустой каталог кэша>` и то же с `memory`. Время — от вызова до ответа, как видит вызывающий: поток, сторож, новый экземпляр на файл. Загрузка 21–49.

| Что | Медиана | Худшее |
| --- | --- | --- |
| Компиляция модуля без кэша | 77 мс (71–103 в трёх) | — |
| Компиляция в пустой кэш | 88 мс | — |
| Старт из кэша | 4,3 мс | 4,3 мс |
| 100 строк (3,8 КБ) | 0,15 мс | 0,20 мс |
| 1000 строк (38 КБ) | 0,69 мс | 0,76 мс |
| 10 000 строк (387 КБ) | 6,2 мс | 6,5 мс |
| Плагин из пяти файлов (4 в графе) из памяти | 0,19 мс | 0,33 мс |
| То же из папки на диске | 1,2 мс | 1,6 мс |
| `[` ×100 000 / `?:` ×100 000 / вызовы ×100 000 / стрелки ×100 000 → `plugin.too-deep` | 1,0 / 1,6 / 0,8 / 1,9 мс | — |
| Самая глубокая вложенность, что преобразуется: скобки / `?:` / вызовы / стрелки | 3848 / 6885 / 2043 / 5030 | — |

Память процесса (`ps -o rss`), процесс только стартует из кэша и преобразует: старт 1,8 МиБ → готов 15,7 МиБ. 1000 строк: после первого преобразования 16,2 МиБ, после каждой следующей тысячи — 16,9 / 16,9 / 16,9. 10 000 строк: 18,7 → 20,3 / 18,1 / 18,1 МиБ. Память преобразований не остаётся. (В процессе, который перед этим трижды компилировал модуль без кэша, RSS 108–114 МиБ — пик параллельной компиляции Cranelift; в приложении она одна и в фоне.)

Против пробы (Т3, 3,6–3,9 мс на 10 000 строк): здесь 6,2 мс — другой созданный исходник (классы с модификаторами, больше аннотаций на строку), поток и сторож на каждый вызов, загрузка 21–49 против 11–41. Порог правки — 1 с; запас в сотни раз.

## 5. Новые тесты и возврат ошибки

Каждый тест проверен правкой кода, которая его ломает (скрипт в scratchpad вне репозитория: правка, прогон, восстановление из копии; для правок гостя — пересборка модуля). Итог — в таблице; «сообщение» — первая строка падения.

G — гость на машине (`cargo test` гостя), H — хост (`cargo nextest run -p webcyclone-plugin-typescript`), R — правка гостя с пересборкой модуля и прогоном тестов хоста, A — тест политики (`cargo nextest run -p webcyclone-app --test policy`), I — правка гостя без пересборки модуля. Все 38 правок уронили названные тесты; после каждой файл восстановлен из копии, модуль — тоже (SHA-256 `49543afd…` на месте).

Две правки сначала прошли незамеченными, и это исправлено в тестах: «комментарии не пропускаются» — тест ставил комментарий перед членом класса, вне диапазона модификаторов (теперь между `private` и `readonly`); «срок не прерывает» — при сроке 1 мс ошибку давала проверка срока до запуска экземпляра, а не эпоха (проверка убрана, тест берёт 80 000 строк, которые модуль преобразует ~50 мс). Ещё одна правка («пробел на заменённый символ») показала, что астральный символ в стираемом типе не проверялся — добавлен случай `let a: "🌍ё" = 1;`.

| Правка | Упавшие тесты | Сообщение |
| --- | --- | --- |
| G: no `;` for a declaration that is only a type | `pl1_exports_from_with_types_are_erased` | left: "export {         b } from \"./x.ts\";\n                                \n" right: "…\n;                               \n" |
| G: comments are not skipped | `pl1_a_comment_between_modifiers_is_not_taken_for_one` | left: "…/*          */ readonly x = 1;…" right: "…/* readonly */          x = 1;…" |
| G: the `)` of an arrow is not moved | `pl1_a_multiline_return_type_of_an_arrow_moves_its_paren`, `pl1_a_replaced_character_keeps_its_utf16_length` | left: "const f = (a  \n     => a;" |
| G: no `;` after an assertion TypeScript ended | `pl1_an_assertion_that_typescript_ended_keeps_its_end` | left: "const a = b       \n[1].forEach(f)" right: "const a = b;      \n[1].forEach(f)" |
| G: a blanked character is one blank | `pl1_a_replaced_character_keeps_its_utf16_length` | left: "let a       = 1;" right: "let a        = 1;" |
| G: decorators pass | `pl1_what_cannot_be_erased_is_refused_with_its_place` | refused: Converted { javascript: "@sealed class A {}", imports: [] } |
| G: a declared enum is refused | `pl1_what_only_declares_types_is_not_refused` | declare enum Mode { Fast } |
| G: dynamic imports are not listed | `pl1_the_imports_are_listed_with_their_places` | right: […, (Dynamic, "./d.ts", "'./d.ts'")] |
| G: types are not blanked | `pl1_types_become_blanks_and_places_stay` и ещё 3 | left: "const a: number = 1;…" |
| G: a hundred problems are not the limit | `pl1_problems_past_the_limit_are_counted` | 23:webcyclone-typescript/1,8:problems,3:105,… |
| G: the protocol has another name | `pl1_the_answer_is_fields_with_their_lengths`, `pl1_problems_past_the_limit_are_counted` | left: "23:webcyclone-typescript/2,…" |
| H: bytes after the answer pass | `pl16_a_broken_answer_is_an_error_not_a_panic` | 23:webcyclone-typescript/1,9:converted,1:x,1:0,junk |
| H: a count is not checked against the answer | `pl16_a_broken_answer_is_an_error_not_a_panic` | SIGABRT: memory allocation of 112000000000000 bytes failed |
| H: the fingerprint depends on the order | `pl21_the_fingerprint_is_the_one_shasum_gives_and_does_not_depend_on_the_order` | assertion 'left == right' failed left: "d469a4475bfd273dc5c6bff329ef83dba8fd11524c818ee470c874d35f181a3f" right: "e78f2416457061010cf7231a93 |
| H: `.js` does not name `.ts` | `pl1_imports_name_files_of_the_plugin_by_the_rules`, `pl1_the_plugin_of_five_files_converts_with_its_imports_and_its_order` | assertion 'left == right' failed: ./util.js left: Err((MissingFile, "'./util.js' names no file of the plugin: tried src/util.js.ts, src/util |
| H: `..` past the folder is not refused | `pl1_imports_from_npm_node_missing_and_outside_are_refused_all_at_once`, `pl1_imports_that_name_no_file_of_the_plugin_are_refused` | assertion 'left == right' failed left: MissingFile right: Outside |
| H: the order is reversed | `pl1_an_import_cycle_converts_and_has_an_order`, `pl1_the_order_puts_a_module_after_its_imports_and_the_entry_last`, `pl1_the_plugin_of_five_files_converts_with_its_imports_and_its_order`, `sec1_a_symbolic_link_out_of_the_folder_is_refused_and_one_inside_is_read` | assertion 'left == right' failed left: ["main", "b", "a", "c"] right: ["c", "a", "b", "main"] |
| H: `..` in a key of the map passes | `pl1_a_key_of_the_map_is_a_path_inside_the_folder` | "../main.ts" |
| H: the column of QuickJS is taken from zero | `pl21_a_byte_column_of_quickjs_becomes_utf16_after_cyrillic_and_emoji`, `pl21_the_place_of_a_throw_in_the_sample_of_the_probe` | assertion 'left == right' failed left: Some(Position { line: 1, character: 4 }) right: Some(Position { line: 1, character: 3 }) |
| H: a code with `_` | `ag6_codes_are_unique_and_look_like_area_and_reason`, `pl16_a_folder_with_too_much_is_refused_without_reading_it_all` | plugin.too_big |
| H: the line of a place from zero | `ag6_errors_of_the_samples_have_their_places_after_non_ascii_text`, `ag6_the_place_is_a_file_of_the_plugin_with_a_line_and_a_column_from_one`, `pl16_a_file_that_is_not_utf8_is_refused_at_its_place` и ещё 3 | assertion 'left == right' failed left: "plugin acme.sample, file src/parse.ts:4:40" right: "plugin acme.sample, file src/parse.ts:5:40" |
| H: a link out of the folder is read | `sec1_a_symbolic_link_out_of_the_folder_is_refused_and_one_inside_is_read` | refused: {"src/lib/other.ts": "export const other = 2;\n", "src/main.ts": "import { util } from './util.ts';\nexport const x = util;\n", "sr |
| H: the entries of a folder are not counted | `pl16_a_folder_with_too_much_is_refused_without_reading_it_all` | refused: {} |
| H: a file that is not UTF-8 is read lossily | `pl16_a_file_that_is_not_utf8_is_refused_at_its_place` | refused: {"src/main.ts": "const a = 1;\nconst b = \"ё�\";\n"} |
| H: the folder frozen is read | `pl1_hidden_folders_and_the_frozen_plugin_are_not_read` | assertion 'left == right' failed left: ["frozen/src/main.ts", "src/frozen/main.ts", "src/main.ts"] right: ["src/frozen/main.ts", "src/main.t |
| H: the deadline does not interrupt | `pl16_the_memory_and_the_time_of_a_conversion_are_limited` | refused: Converted { entry: "src/big.ts", modules: {…} } |
| H: the memory is not limited | `pl16_the_memory_and_the_time_of_a_conversion_are_limited` | refused: Converted { entry: "src/big.ts", modules: {"src/big.ts": "export function add(a        , b        )         {\n  return a + b;\n}\n |
| H: a stack overflow is a failure | `pl16_harmful_sources_are_errors_and_the_next_conversion_works` | [[[… of depth 100 000: expected plugin.too-deep, got [ Problem { code: ConverterFailed, |
| H: the stack of WASM is 256 KiB | `pl16_the_stack_takes_a_nesting_deeper_than_people_write` | brackets nested 1000 deep: Err([Problem { code: TooDeep, place: Some(Place { file: "src/nested.ts", range: None }), message: "the file is ne |
| H: the conversion runs in the calling thread | `ar4_the_conversion_runs_on_a_thread_of_its_own`, `pl16_harmful_sources_are_errors_and_the_next_conversion_works` | the conversion was done before it was polled |
| H: no cache | `pl16_the_compiled_module_is_kept_in_the_cache_the_caller_names` | nothing is in the cache /var/folders/pb/t02x_4xd7476jl1vlk07n6xh0000gp/T/.tmpxRpdtF |
| H: the entry is not checked | `pl1_the_entry_must_be_a_file_of_the_plugin` | no entry found for key |
| I: a source of the guest changed, the module did not | `pl1_the_module_is_built_from_the_sources_of_the_repository` | assertion 'left == right' failed: crates/plugin_typescript/module is not built from the sources as they are: run sh scripts/build-plugin-typ |
| R: the guest reads the clock (модуль пересобран) | `ag6_errors_of_the_samples_have_their_places_after_non_ascii_text`, `ar4_the_conversion_runs_on_a_thread_of_its_own`, `pl16_a_file_that_is_not_utf8_is_refused_at_its_place` и ещё 13 | assertion 'left == right' failed left: ["wasi_snapshot_preview1::environ_get", "wasi_snapshot_preview1::environ_sizes_get", "wasi_snapshot_p |
| R: `implements` stays (модуль пересобран) | `pl1_every_sample_that_erases_keeps_its_lines_and_places`, `pl1_the_eraser_gives_what_swc_strip_only_gives_on_the_corpus` | 04-class-modifiers.ts: ["character 161: 'i' against ' '", "character 162: 'm' against ' '", "character 163: 'p' against ' '", "character 164 |
| R: a syntax error has no place (модуль пересобран) | `ag6_errors_of_the_samples_have_their_places_after_non_ascii_text` | assertion 'left == right' failed left: ["src/parse.ts:1:1 [typescript.syntax]"] right: ["src/parse.ts:5:40 [typescript.syntax]"] |
| A: the converter may depend on the core | `ar1_the_converter_of_typescript_and_the_core_do_not_see_each_other` | right: ["webcyclone-plugin-typescript must not depend on webcyclone-core; allowed: webcyclone-plugin-api"] |
| A: the converter has no rule | `ar1_ar3_our_crates_depend_on_each_other_only_as_the_architecture_allows`, `ar1_the_converter_of_typescript_and_the_core_do_not_see_each_other` | assertion failed: direction_violations(&[converter(&[PLUGIN_API])]).is_empty() |

Игнорируемый тест гостя `pl16_in_process_a_deep_source_aborts_the_process` (тот же `[` ×100 000, но разбор в процессе, на потоке теста): `cargo test --manifest-path crates/plugin_typescript/guest/Cargo.toml -- --ignored` → `thread '…' has overflowed its stack`, `fatal runtime error: stack overflow, aborting`, `process didn't exit successfully … (signal: 6, SIGABRT)`. В модуле тот же ввод — `plugin.too-deep` за 1 мс.

## 6. Зависимости и `cargo deny`

| Пакет | Версия | Лицензия | Где | Новых пакетов в `Cargo.lock` корня |
| --- | --- | --- | --- | --- |
| `wasmtime` (признаки пробы движка) | =51.0.0 | Apache-2.0 WITH LLVM-exception | хост, граф приложения | 48 (wasmtime-*, cranelift-*, pulley-*, regalloc2, zstd, …; станция движка добавит те же) |
| `swc_ts_fast_strip`, `swc_common` | =61.0.0, =28.0.0 | Apache-2.0 (граф: Apache-2.0, MIT, BSD-3-Clause, Unicode-3.0, BSL-1.0 по выбору) | dev-зависимость хоста, разностный тест | 50 — меньше сотни, поэтому разностный тест в крейте хоста, на настоящем модуле |
| `oxc_allocator`, `oxc_ast`, `oxc_ast_visit`, `oxc_diagnostics`, `oxc_parser`, `oxc_span` | =0.161.0 | MIT | только гость (`Cargo.lock` гостя, 79 крейтов, в граф приложения не входят) | 0 |

`cargo deny check` из корня: `advisories ok, bans ok, licenses ok, sources ok`, исключений в `deny.toml` не добавлено. `sh scripts/update-licenses.sh --check` — после пересборки файла проходит. Перечень лицензий кода внутри модуля — `module/THIRD_PARTY_LICENSES.md` (cargo-about по графу гостя: 32 Apache-2.0, 27 MIT, 20 Unicode-3.0), сверяется в `--check`.

## 7. Что нужно следующим шагам

- **Шаг 4**: подключить крейт к `plugin_host` (правило архитектуры `plugin_host` сейчас `Only(&[])` — добавить `PLUGIN_TYPESCRIPT`); наблюдатель папок, пауза 50 мс, склейка правок, прежняя версия работает при ошибке; `Converter::start` при первом черновике в фоне с каталогом кэша в каталоге данных; `position::of_engine` для мест в стеке QuickJS; ошибки — `Problem::api_error(plugin_id)`.
- **Шаг 10**: `fingerprint` (формат в решении, раздел 8), снимок исходников — `Converted::modules`, порядок — `Converted::order`.
- **Контракт 0.4.0**: после слияния — структурное место в `Problem::api_error`.
- **Движок**: загрузчик модулей по таблице `Converted::imports`; динамический `import()` с вычисляемым именем — среди модулей карты.

## 8. Не сделано и не проверено

- Разностный тест — только на корпусе образцов (34 файла), большого чужого корпуса нет (как и у пробы).
- Подключение к приложению и хосту плагинов — шаг 4; в окне ничего не проверялось (задача без интерфейса).
- Прирост бинарника приложения от wasmtime не мерился: приложение зависит от крейта, но не вызывает его, и неиспользуемый код может быть выброшен компоновщиком — не проверено. Проба движка: +14–20 МБ.
- Воспроизводимость модуля на другой машине — не проверено (на этой: два каталога `target`, одни байты).
- Если для какой-то конструкции первым кончится стек Rust в линейной памяти, а не стек WASM, ошибка будет `plugin.converter-failed` (выход за память), а не `plugin.too-deep`: на четырёх видах вложенности и всех тестах первым кончается стек WASM, другие пути не проверены.
- Windows и Linux — не проверено; `read_folder` и тест ссылок — Unix (`std::os::unix::fs::symlink` в тесте).
- В отладочной сборке первая компиляция модуля в процессе теста — около 10 с (Cranelift без оптимизаций), потом кэш в `target/tmp/plugin-typescript-cache`; запись в backlog.

## 9. Проверки перед коммитом

- `git merge main`: `main` (`3c65d5d`) — начало ветки, слияние ничего не меняет (`git merge-base --is-ancestor main HEAD`).
- `sh scripts/ci.sh` из корня: `ci.sh: all steps passed`; `2122 tests run: 2122 passed, 10 skipped` (пропуски — прежние игнорируемые), шаг тестов 360 с, новый шаг `the module of the converter of TypeScript (PL-1)` — 14 с; загрузка 23–30. Первый прогон упал на шаге `warnings of the third-party copies`: `cargo` 1.100 предупреждает о неиспользуемой зависимости приложения (`cargo::unused_dependencies`) — исправлено строкой `use webcyclone_plugin_typescript as _;`, второй прогон прошёл. Повторов нестабильных тестов не понадобилось.
- `sh scripts/build-plugin-typescript.sh --check` отдельно: формат, Clippy и тесты гостя, пересборка в `target/plugin-typescript-check` — `the module is what its sources build (49543afd…)`.
- `cargo test --manifest-path crates/plugin_typescript/guest/Cargo.toml`: 11 прошли, 1 игнорируемый (он же вручную — `SIGABRT`, раздел 5).
- `cargo deny check`: `advisories ok, bans ok, licenses ok, sources ok`.

## 10. Вопросы владельцу

1. **wasmtime в графе приложения уже на шаге 2.** Политика архитектуры требует, чтобы приложение зависело от каждого крейта рабочего пространства, поэтому `webcyclone-app` зависит от преобразователя, а с ним от wasmtime, раньше, чем хост плагинов его вызывает. Рекомендация — принять: станция движка приносит wasmtime туда же через `plugin_host`. Иначе — правило «через другой крейт» в политике.
2. **Синтаксис плагинов** — как в `0069` (вопрос 7): отказ `enum`, пространствам имён со значениями, свойствам-параметрам, `<T>x`, `import =`/`export =`, декораторам и `accessor`; `declare enum` и `import type x = require()` стираются. Рекомендация — принять.
3. **Пределы** (`Limits::default`): файл 4 МиБ, плагин 16 МиБ и 1000 файлов, память 256 МиБ, время 10 с, стек WASM 2 МиБ. Рекомендация — принять; поменять можно в одном месте.
