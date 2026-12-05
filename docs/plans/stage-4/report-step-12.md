# Отчёт шага 12 этапа 4: SDK и примеры

Станция «SDK и примеры», ветка `s4-sdk`, 2026-12-05. Решение — `docs/decisions/0082-plugin-sdk-and-examples.md`. Требования: PL-1, PL-2, PL-3, PL-5…PL-10, PL-13, PL-14, PL-21, QA-2, QA-4, AG-6, AG-7 (в части примеров).

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT), ядро, хост плагинов, движок — не менялись.** Модуль-движок не пересобирался. Новых зависимостей нет.
- `crates/plugin_api/bindgen/tests/bindings/main.rs` — генератор: тест `ar2_pl1_the_sdk_declarations_match_the_wit_files` сверяет с WIT и пишет (`sh scripts/update-plugin-api.sh`) кроме `plugin-sdk/webcyclone.d.ts` его копии в `plugin-sdk/template/` и в каждой папке `plugins/examples/*` с `plugin.toml`. `scripts/update-plugin-api.sh` — строка комментария об этом.
- `scripts/check-plugin-sdk.sh` — проверяет настоящим `tsc` ещё три примера и шаблон как они есть и четыре ошибки в них (опечатка в модуле примера, неверный случай варианта, опечатка в шаблоне, `enum`).
- `crates/plugin_api/GUIDE.md` — две строки: строка таблицы «Где что лежит» о `plugin-sdk/` и `plugins/examples/`; фраза у трёх манифестов ТЗ: это наброски, сами примеры — в `plugins/examples/`.
- `crates/app/tests/application/main.rs` — одна строка `mod examples;`.
- `crates/app/tests/lsp/real.rs` — конструктор `Real::new` разделён на `bare` (проект без файлов и скачанный пакет) и запись файлов; два новых теста.
- `crates/plugin_host/tests/folders/README.md` — ссылка на примеры вместо «шаг 12».
- `docs/backlog.md` — две строки в конце.
- `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `crates/app/src/application.rs`, `scripts/ci.sh`, `deny.toml`, `architecture.rs`, `third_party` — не менялись. Пример `crates/app/examples/plugin_examples` подхватывается cargo по каталогу.

## 2. Находки сквозного прохода

Главное: **ни одна часть этапа, сделанная шагами 2–10, не отказала на настоящих плагинах.** Три примера на TypeScript прошли весь путь — папка в каталоге пользователя, чтение `plugin.toml`, регистрация до кода, ленивая активация, разрешения и вопрос человеку, преобразователь, движок, службы, горячая перезагрузка, заморозка и разморозка — с первой сборки; все расхождения ниже — в тестовой обвязке или в моём коде.

Впервые в окне приложения плагином из папки (TypeScript в WASM); до шага это проверялось кодом Rust, зарегистрированным как сторонний (`console.rs`, `0075`), или вызовами заглушки тестов хоста без окна (`crates/plugin_host/tests/plugins/probe`):

| Что | Чем проверено |
| --- | --- |
| Быстрое исправление и значок на поле от плагина на TypeScript: слияние действий поставщиков, применение одной транзакцией, одна отмена; диагностика в Problems | `examples::pl3_pl7_pl8_…`, `pl21_…diagnostics…`; до шага — `console.rs` на Rust (`0075`) |
| Окно со списком стороннего плагина, `activated` → `editor.open-file` с выделением слова, кнопка заголовка, `statusBar.update` поверх `status-item.initial` | `examples::pl3_pl6_pl9_pl10_…`, кадры `plugin-example-list-*.png` |
| Источник Search Everywhere стороннего плагина (вид `symbols`) | там же: «FIXME: from the disk» найдено в Go to Symbol |
| События проекта (`files-changed` от наблюдателя) и документов (правка до сохранения) у одного плагина; долгая работа из события — своей командой | там же |
| Пункт меню редактора и сочетание клавиш стороннего плагина; хранилище плагина записано на диск | `examples::pl3_pl5_pl13_…` |
| Ошибка разрешения возвращается в код плагина с кодом и показывается им | `examples::pl14_…` |
| Горячая перезагрузка модуля, который импортирует вход; заморозка и разморозка плагина из трёх модулей | `reload::pl21_qa2_an_edit_of_an_imported_module…`, `examples::pl21_qa2_the_list_example_frozen…` |
| Языковой сервер редактора в папке плагина: типы из `webcyclone.d.ts` рядом, без npm | `lsp real::pl1_the_language_server_checks_an_example_with_the_types_of_its_folder`; отчёт пробы TypeScript (вопрос 6) писал «внутри WebCyclone не проверено» |

Расхождения:

| № | Что | Воспроизведение | Что сделано | Кому |
| --- | --- | --- | --- | --- |
| 1 | Помощники тестов приложения `Running::rows`, `row_descriptions`, `selected_row`, `click_row` ищут строки с ролью `TreeItem`; окно со списком рисует `ListItem` — помощник молча отвечает `Some([])` при показанном окне со строками | `running.rows("acme.todo.list")` после показа окна `acme.todo` | В `examples.rs` свои помощники по `Role::ListItem`; общий `support.rs` не трогал (его правят другие станции) | backlog; правка — две строки в `row_elements` |
| 2 | Мой тест блоков README находил блок в самом README и не ловил расхождение | Мутация M7 (раздел 5) выжила | Исправлено: README исключены из файлов, где ищется блок; мутация убита | — |
| 3 | `PluginStatus.account.reloads` сразу после ответа первого вызова замороженного плагина ещё 0, через миг — 1: состояние пишется после ответа вызова | Проба: заморозить, вызвать, прочитать состояние | Не дефект: тесты ждут состояния (`wait_until`), а не читают его сразу после вызова | — |

Замечено, не дефект: первый вызов примера в отладочной сборке с пустым кэшем — 3,7–4,9 с (компиляция модуля-движка wasmtime в отладке; из кэша — 96 мс; в выпускной сборке компиляция 83 мс по `0069`).

## 3. Что сделано

| Пункт задания | Результат |
| --- | --- |
| 1. Три примера | `plugins/examples/acme.hello` — команда (Find Action, Ctrl+Alt+H, пункт меню редактора, настройка `acme.hello.name`, уведомление, счётчик в хранилище, без разрешений); `acme.todo` — окно со списком пометок TODO/FIXME файлов проекта (события документов и проекта, Enter открывает файл на месте, кнопка «обновить», «TODO: N» в строке состояния, источник Search Everywhere вида `symbols`, настройка-список слов, три модуля; чтение файлов проекта); `acme.no-console` — `console.log` в открытых TS/JS: диагностика, «Remove console.log» одной отменой, значок на поле с подсказкой и командой, настройка с выбором (чтение и запись файлов проекта). У каждого `plugin.toml`, `src/*.ts`, `strings/en.toml`, `README.md`, `tsconfig.json`, `webcyclone.d.ts` |
| 2. SDK | `plugin-sdk/README.md` — плагин с нуля за десять минут (папка и где лежат плагины, манифест, код, типы в редакторе, запуск, правка, заморозка, где смотреть ошибки, разрешения, примеры); `plugin-sdk/template/` — `author.my-plugin`; объявления по-прежнему генерируются, копии пишет генератор |
| 3. Тесты на примерах | Раздел 4; `crates/app/tests/application/examples.rs` (10), `crates/plugin_host/tests/examples` (7), `crates/app/tests/lsp/real.rs` (2), генератор (копии объявлений), `scripts/check-plugin-sdk.sh` |
| 4. Настоящее окно | `crates/app/examples/plugin_examples`: кадры шести снимков в `docs/plans/stage-4/evidence/plugin-example-{command,list,fix}-{light,dark}.png`, замер правки исходника — раздел 6 |
| 5. Находки | Раздел 2 |
| 6. Решение | `docs/decisions/0082` |

## 4. Требование или пункт → чем проверено

Все тесты ниже прошли; команды — `cargo nextest run -p <пакет> --test <тест> <фильтр>`.

| Требование, пункт | Тест или команда | Результат |
| --- | --- | --- |
| Черновик, команда: вклады до кода, Ctrl+Alt+H дважды и Find Action, настройка, счётчик на диске (PL-3, PL-5, PL-13) | `application examples::pl3_pl5_pl13_qa2_the_command_example_as_a_draft_greets_by_its_keys_and_counts` | PASS |
| Замороженная команда: тот же сценарий, правка исходника не видна, Unfreeze — видна (PL-21) | `application examples::pl21_qa2_the_command_example_frozen_greets_the_same_and_keeps_to_its_snapshot` | PASS |
| Черновик, список: окно из Find Action, строки, «TODO: 2», двойной щелчок открывает файл на пометке, набранная пометка, файл с диска, Search Everywhere (PL-3, PL-6, PL-9, PL-10) | `application examples::pl3_pl6_pl9_pl10_qa2_the_list_example_as_a_draft_lists_opens_and_follows` | PASS |
| Замороженный список: тот же сценарий, Unfreeze возвращает черновик | `application examples::pl21_qa2_the_list_example_frozen_lists_opens_and_follows` | PASS |
| Черновик, диагностика: спит до документа своего языка; предупреждение, значок с текстом плагина, Alt+Enter → Remove console.log, строка удалена, одна отмена возвращает (PL-3, PL-7, PL-8) | `application examples::pl3_pl7_pl8_qa2_the_diagnostics_example_as_a_draft_marks_fixes_and_undoes` | PASS |
| Замороженная диагностика | `application examples::pl21_qa2_the_diagnostics_example_frozen_marks_fixes_and_undoes` | PASS |
| Пример без выданных разрешений не загружается (PL-15) | `application examples::pl15_qa2_the_examples_that_ask_for_permissions_wait_for_a_person` | PASS: `acme.todo`, `acme.no-console` — `WaitsForPermissions`, не в реестре; `acme.hello` работает; уведомление называет оба |
| Вызов без разрешения — ошибка с кодом (PL-14, приёмка этапа) | `application examples::pl14_qa2_a_call_of_an_example_without_its_permission_is_an_error_with_a_code` | PASS: копия `acme.todo` без `[permissions]`, уведомление примера «… (permissions.not-granted)» |
| Проектный пример в недоверенном проекте не исполнил ни строки (PL-20, SEC-2) | `application examples::pl20_sec2_qa2_an_example_of_an_untrusted_project_runs_no_line` | PASS: `UntrustedProject`, нет в реестре и Find Action, Ctrl+Alt+H ничего не показал |
| Плагин с бесконечным циклом прерван по пределу, следующий вызов работает, набор не ждёт (PL-16, AR-4) | `application examples::pl16_ar4_a_plugin_that_loops_is_stopped_by_its_limit_while_the_editor_takes_the_keys` | PASS: «abc» в документе, пока команда крутится (ни ошибки, ни сообщения), затем сообщение об ошибке плагина, затем «Answered after 1 spins» — тот же экземпляр |
| Папки примеров и шаблона целы (PL-1, PL-2) | `examples folders::pl1_pl2_qa2_every_example_and_the_template_is_a_whole_folder_of_a_plugin` | PASS |
| Каждый пример и шаблон будятся своими вкладами без проблем (PL-3) | `examples folders::pl3_qa2_every_example_and_the_template_wakes_by_what_it_contributes` | PASS |
| Правка исходника черновика — новое поведение без перезапуска (PL-21) | `examples reload::pl21_qa2_an_edit_of_the_source_of_an_example_is_its_new_behaviour_without_a_restart`, `…_of_an_imported_module_…` | PASS, порядок событий; время — раздел 6 |
| Правка замороженного не видна до Unfreeze, с наблюдателем диска (PL-21) | `examples reload::pl21_qa2_an_edit_of_the_source_of_a_frozen_example_waits_until_it_is_unfrozen` | PASS |
| Блоки кода README — файлы примеров (AG-7, AG-8) | `examples readmes::ag7_ag8_every_block_of_code_of_the_readmes_is_a_part_of_a_file_of_an_example`, `readmes::ag7_the_blocks_of_a_readme_are_read_whole` | PASS |
| Объявления примеров и шаблона = WIT (AR-2, PL-1) | `bindings ar2_pl1_the_sdk_declarations_match_the_wit_files` | PASS |
| Примеры и шаблон проходят `tsc` 7.0.2 (PL-1, AG-8) — в CI | `lsp real::pl1_ag8_the_examples_and_the_template_pass_the_compiler_of_typescript` | PASS |
| Типы в редакторе WebCyclone без npm (PL-1) | `lsp real::pl1_the_language_server_checks_an_example_with_the_types_of_its_folder` | PASS: «Did you mean 'readDirectory'?», после исправления ошибок нет |
| Ошибки использования API ловятся | `sh scripts/check-plugin-sdk.sh <каталог>` (сеть: registry.npmjs.org, sha512) | 19 строк `ok`, ни одной `UNEXPECTED`: 11 прежних, 3 примера и шаблон проходят, 4 мутации — ошибки TS2551, TS2820, TS2551, TS1294 |
| Окно, кадры обеих тем, замер | `cargo run -p webcyclone-app --example plugin_examples -- pictures <тема> …`, `… reload …` | Раздел 6 |
| Несколько значений SEED | `SEED=1`, `7`, `42` для `application examples::` | 10 из 10 каждый раз |

## 5. Что говорит каждый новый тест без правки (мутации)

Скрипт мутаций — в scratchpad станции (правка, прогон, восстановление из копии с новым временем файла); после каждой — `git status` без следов.

| № | Мутация | Тест | Что сказал |
| --- | --- | --- | --- |
| M1 | `acme.hello` не пишет счётчик в хранилище | `examples::pl3_pl5_…` | `not greeted twice in time` |
| M2 | `acme.todo` открывает строку после пометки | `examples::pl3_pl6_…` | `not the file opened at the mark in time` |
| M3 | у `acme.todo` нет `searchHandler` | `folders::pl3_…` | `assertion left == right failed: acme.todo` (проблема `plugin.missing-handler`) |
| M4 | `acme.no-console` не считает вызов одним в строке | `examples::pl3_pl7_…` | `assertion left == right failed` у значков: подсказка «console.log is left in the code» без команды вместо подсказки исправления |
| M5 | `acme.todo` глотает ошибку каталога | `examples::pl14_…` | `not the error told in time` |
| M6 | `tsconfig.json` примера без `webcyclone.d.ts` | `lsp real::pl1_the_language_server…` | `the condition did not become true` (сервер не знает модуля) |
| M7 | блок README не совпадает с файлом | `readmes::ag7_ag8_…` | `README.md:35: the block of toml is in no file of […acme.hello]` (до исправления теста — выжила, раздел 2) |
| M8 | хост не делает новую версию черновика (`draft.rs`: любой прежний отпечаток — «без изменений») | `reload::pl21_qa2_an_edit_of…` | прогон упал; первое сообщение — `acme.todo is not reloaded` |
| M9 | замороженный читается как черновик (`project.rs`: `frozen = false`) | `reload::pl21_…frozen…` | `acme.hello is not a frozen plugin whose draft differs` |
| M10 | продукт выдаёт запрошенное без человека (`Answers::decide` — `Load`) | `examples::pl15_…` | `not the answer asked for in time` |
| M11 | плагин недоверенного проекта читается (`project.rs`: проверка доверия выключена) | `examples::pl20_…` | `not found in the project in time` |
| M12 | QuickJS не прерывается по сроку (`instance.rs`: `interrupted` — нет): цикл кончает ловушка, экземпляр новый | `examples::pl16_…` | `not the next call answered in time` (новый экземпляр не помнит `spins`) |
| M13 | Unfreeze ничего не делает (`commands.rs`: работа `plugins.unfreeze-confirmed` — `Ok(())`) | `examples::pl21_qa2_the_command…` | `not unfrozen in time`. Первая мутация (`drop` ожидания) выжила: задача проекта уже запущена и доходит до конца — мутация была слабой, не тест |
| — | копия `webcyclone.d.ts` в примере правлена руками | `bindings ar2_pl1_the_sdk_declarations…` | `…/acme.todo/webcyclone.d.ts: only the ends of the files differ` |
| — | `check-plugin-sdk.sh` | — | четыре мутации — ошибки `tsc` (раздел 4) |

## 6. Числа

Окно без фокуса, отладочная сборка (выпускная не собиралась — диск машины почти полон, а отладочная и так укладывается), `-NSAppSleepDisabled YES`, нагрузка машины 32–47 (рядом работали другие станции):

| Замер | Прогон 1 | Прогон 2 |
| --- | --- | --- |
| От записи `src/main.ts` `acme.hello` до первой команды с новым поведением, 20 правок: медиана / p95 / худшее | 79,0 / 462,9 / 471,4 мс | 125,9 / 519,9 / 638,5 мс |
| Перезагрузок, учтённых хостом | 20 | 20 |
| Первый вызов (движок, преобразователь, активация) | 4583,9 мс (пустой кэш) | 95,7 мс (кэш) |

Порог приёмки — 1 с: выдержан в каждой из 40 правок. Кадры: `docs/plans/stage-4/evidence/plugin-example-command-{light,dark}.png` (уведомление Say Hello и «TODO» в строке состояния до пробуждения `acme.todo`), `plugin-example-list-{light,dark}.png` (окно TODO с двумя пометками, кнопка обновления, «TODO: 2», предупреждение и значок `acme.no-console`), `plugin-example-fix-{light,dark}.png` (Alt+Enter: «Remove console.log»).

## 7. Что нужно следующим шагам

- Шаг 13 (замеры): задержку набора во время бесконечного цикла мерить на `crates/app/tests/application/plugins/acme.endless` (команда и слушатель каждой правки крутятся вечно); время правки — `plugin_examples reload` в выпускной сборке.
- Этап 5: создание плагина копирует `plugin-sdk/template` и меняет `author.my-plugin` в `plugin.toml` и `src/main.ts`; `docs/agent/` ссылается на файлы примеров; тест блоков README — образец теста документации агента (AG-8).
- Окно Plugins (шаг 11): примеры — готовые плагины для его снимков.

## 8. Зависимости

Новых нет. `cargo deny --locked check` (шаг `scripts/ci.sh`): `advisories ok, bans ok, licenses ok, sources ok`.

## 9. Что не сделано и не проверено

- Замер правки исходника в выпускной сборке — не проверено (отладочная укладывается в порог с запасом).
- Unfreeze в тестах примеров — командой кнопки вопроса (`plugins.unfreeze-confirmed`), сам диалог подтверждения проверяют тесты шага 10; вопрос о разрешениях для примеров — уведомлением, диалог проверяют тесты шага 5.
- Каталоги плагинов в Linux и Windows в руководстве — по коду `core::paths`, не проверено на этих системах.
- `scripts/check-plugin-sdk.sh` требует сети и в `scripts/ci.sh` не входит; проверка «примеры проходят `tsc`» входит в CI тестом `lsp real::pl1_ag8_…` (без сети он пропускается, как тесты языкового сервера).

## 10. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Копия `webcyclone.d.ts` (60 КБ) в каждой папке примера и в шаблоне, её пишет генератор | Принять: скопированный плагин не теряет типов |
| 2 | Идентификаторы примеров — `acme.hello`, `acme.todo`, `acme.no-console`, как наброски ТЗ в справочнике | Принять |

## 11. Проверки перед коммитом

`main` не сдвинулся с начала шага (`6ff1bdd`): `git merge main` — «Already up to date».

`sh scripts/ci.sh` — три прогона при нагрузке машины 30–66 (рядом работали другие станции):

| Прогон | Итог |
| --- | --- |
| 1 | Шаг tests: 11 тестов встроенного git (`builtin git::look_c::*`, `git::commit::ar4_a_slow_hook…`, `git::commit::git2_the_refusals…`, `git::network::ar4_the_list…`, `git::branching::git4_no_git…`) — «the operation did not end» через 20–30 с. Те же 11 отдельно — 11 из 11 за 6 с при нагрузке 61. Шаг не трогает git; в списке нестабильных их нет — записываю здесь |
| 2 | Шаг tests: `projects ui8_rel1_a_hundred_projects_opened_and_closed_leave_no_memory_and_no_threads` — команда плагина `acme.cycle` теста не уложилась в 5 с (`call.timeout`) при нагрузке 64–66; отдельно — PASS за 20 с |
| 3 | `ci.sh: all steps passed`: tests 2395 из 2395 (221 с), модуль преобразователя, документация, `cargo deny`, лицензии, модуль-движок, сборки и clippy без каждого встроенного плагина |

Отдельно: `SEED=1`, `7`, `42` для `application examples::` — 10 из 10 каждый раз; `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` — чисто; `sh scripts/check-plugin-sdk.sh <каталог>` — 19 `ok`, 0 `UNEXPECTED`. Процессов станции после работы не осталось (`ps`).
