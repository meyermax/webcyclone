# Этап 6, шаг 10: приёмка — перенос `acme.todo` агентом и приёмочные тесты

Дата: 2026-12-14. Ветка `s6-accept`, начата на `main` (`49a96e36`, шаги 0–9 этапа влиты). Станция «Приёмка»; рядом работали две станции независимых проверок. Требования: AG-12…AG-17 и четыре критерия приёмки этапа 6 (`docs/plans/stage-6.md`, «Цель и приёмка», «Как проверяются критерии приёмки»). Черновик отчёта этапа — `docs/decisions/0134-stage-6-report.md`. Обвязка прогонов агента — вне репозитория: `/Users/max/personal/webcyclone.tools/stage-6-harness/harness/`; журналы и всё, что написал агент, — `/Users/max/personal/webcyclone.tools/stage-6-harness/journals/`. Машина: Apple M4 Pro, macOS 27.2, отладочная сборка, рядом — нагрузка соседних станций.

## 0. Итог

1. **Критерий 2 выполнен с первого запуска.** Claude Code на opus (`claude-opus-5-5`, подписка владельца: `apiKeySource: none` в событии `init` каждого хода) без исходников WebCyclone, с копией `docs/agent/` и API к отдельному экземпляру приложения со своим каталогом настроек, получил задание «Перенеси плагин `acme.todo` в Rust и включи его версию на Rust.» и сделал это за 345 с: прочитал четыре страницы, написал четыре файла `rust/src/` (966 строк), `plugins.port-check` прошёл с первой попытки без единого сообщения компилятора, `plugins.port-activate` с первой попытки воспроизвёл все 6 записей (61 вызов) без расхождений. Обвязка проверила сама: `port.state: active`, запись ворот называет все 6 записей, окно, строка состояния и поиск по 6 запросам отвечают из модуля то же, что TypeScript, `rust/src/` — другой текст, чем перенос руками из тестов. Оценка стоимости — $2,71 (оценка CLI, не счёт). **Повтор с чистого состояния (прогон 2) — тоже с первого запуска**: 375 с, другой текст переноса (5 файлов, 961 строка), до прихода компилятора агент сам нашёл и поправил две ошибки типов, первая проверка — одно предупреждение, первое включение после загрузки компилятора — 6 записей без расхождений; $2,06.
2. **Критерий 4 выполнен тем же агентом в той же сессии**: разморозка, правка TypeScript (поиск меток находит метку и по имени её файла), новая запись `search-by-file`, заморозка, перенос снова, включение — 68 с, 7 записей (67 вызовов) без расхождений, новое поведение у TypeScript (воспроизведение замороженного снимка) и у Rust-версии (живой `search.results`). Человек обвязки отвечал только о разрешении и компиляторе. **Один сбой обвязки**: между ходами экземпляр приложения получил Quit AppleEvent извне (процесс назывался `control`, как примеры соседних станций); агент верно остановился и попросил запустить WebCyclone; обвязка перезапустила тот же экземпляр (Rust-версия после перезапуска осталась `active`) и одной фразой сказала агенту продолжать. **Чистый повтор без вмешательства — прогон 2**: 56 с, 7 записей (70 вызовов) без расхождений, ни одной строки человека во время хода.
3. **Критерий 3 держат два новых теста слово в слово** (`acceptance_6`): ошибка поведения в перенесённом коде — ворота отказывают, отвечает TypeScript; Rust-версия, которая паникует на втором вызове, — уведомление, следующий вызов отвечает TypeScript, `app.info` называет тот же процесс. Три мутации продукта — все пойманы.
4. **Критерий 1**: на каждое из AG-12…AG-17 есть тесты с идентификатором в имени (раздел 1). Дыра без теста: «тулчейн не входит в дистрибутив» (AG-13) держит устройство, а не проверка пакета.
5. **Находка, которая меняет страницу для агента**: кроме действий кода, только человек доходит и до событий окна инструмента (Enter и двойной щелчок по строке, выделение, раскрытие узла, флажок). У `acme.todo` это `tool-window-handler.event`: запись его покрытия обвязка сделала строкой человека `activate`. Правка, меняющая строки окна, ломает и эту запись — агент без человека её не повторит. Страница `port.md` теперь это называет, строка backlog расширена (раздел 6).
6. **Продукт не менялся.** Правки ветки: тесты `acceptance_6`, абзац `port.md`, строка backlog, этот отчёт и черновик `0134`.

## 1. Требования → тесты

Все тесты ниже — в `sh scripts/ci.sh`; тесты с настоящим тулчейном (`port_*`, `acceptance_6`, `rust_build`, рецепт переноса) без `WEBCYCLONE_TEST_RUST_TOOLCHAIN` пишут `SKIPPED` и проходят — `ci.sh` ставит тулчейн установщиком приложения или берёт названный. Лица: **3 лица** — сокет, `ctl`, мост MCP работающего приложения; **приложение** — тест GPUI с приложением целиком; **хост** — настоящий хост плагинов; **крейт** — модульный тест.

| Требование и его часть | Тесты (лицо) | Чего не держат |
| --- | --- | --- |
| **AG-12** Команда «Зафиксировать в Rust» | `application port_project::ag1_ag12_ag4_a_plugin_ported_by_each_face_gets_its_task_and_rolls_back` (3 лица), `port_project::ag12_ag6_a_port_is_refused_to_a_built_in_an_unknown_and_a_broken_plugin`; `builtin plugins::ag12_port_to_rust_runs_the_command_of_the_application_with_the_plugin` (окно Plugins); `agent::ag12_ag18_port_to_rust_of_a_person_starts_claude_code_with_the_task`, `agent::ag12_ag18_without_claude_code_the_person_sees_where_the_task_is` | Сессия с настоящей программой Claude Code из команды человека (шаг 3, раздел 8) |
| AG-12 Rust-проект с привязками из того же WIT | `bindgen ar2_ag12_the_handlers_of_the_rust_sdk_match_the_wit_files`, `ar2_ag12_the_bindings_of_the_rust_sdk_match_the_wit_files`, `ar2_ag12_the_handlers_of_the_start_of_a_port_match_the_wit_files` (свежесть); `plugin_host examples port::ag12_the_project_of_a_port_is_begun_from_each_example`, `ag12_ag13_the_builder_of_the_application_compiles_the_start_of_each_example_and_it_answers_not_ported`, `ag12_ag13_a_start_with_every_handler_of_the_sdk_compiles`, `ag12_a_port_again_keeps_the_sources_and_writes_the_task_anew`, `ag12_a_draft_and_a_rust_that_is_no_folder_of_its_own_are_refused`; `port::stub::tests::ag12_*` (3, крейт); `lifecycle port::ag12_the_project_of_a_port_is_read_from_the_folder` | Строка метода TypeScript в заготовке — эвристика (шаг 3) |
| AG-12 Задача вместе с исходником TS и записями | `control_api port::ag12_the_task_names_the_snapshot_the_recordings_and_the_handlers_none_calls`, `ag1_ag12_the_task_names_a_method_that_comes_after_only_once_it_answers`, `ag12_ag13_ag14_the_methods_of_the_port_wait_for_their_steps`, `ag6_ag12_every_code_of_the_port_says_what_happened_and_what_to_do`; `examples port::ag12_the_task_names_the_recordings_and_the_handlers_none_calls`; `control_api agent_docs::ag7_ag12_the_page_of_the_port_matches_the_task`, `ag7_ag12_the_page_of_the_port_names_only_the_steps_that_answer`; `application recipes::ag7_ag12_recipe_port_to_rust` (`ctl`, настоящий тулчейн); `reading::ag12_ag17_the_list_of_plugins_says_the_port_from_the_folder_and_the_time_of_the_code`. **Приёмка**: прогоны 1 и 2 — агент работал по ответу `plugins.port` | — |
| **AG-13** Тулчейн не в дистрибутиве; IDE ставит его при первой фиксации с согласия | `core rust_toolchain::tests::ag13_nothing_is_downloaded_without_the_consent_of_a_person`, `ag13_the_toolchain_is_the_version_of_the_repository_with_the_archives_of_its_channel`, `ag13_an_allowed_toolchain_is_downloaded_and_laid_out_by_the_manifests_of_its_archives`, `ag13_the_answer_is_remembered_for_its_version_and_a_new_version_asks_again`, `ag5_ag13_an_answer_another_program_writes_counts_only_from_the_next_start`, `ag13_ui10_the_install_is_an_operation_a_person_stops`, `ag13_rel1_a_layout_the_system_refuses_is_done_again`; `application rust_compiler::ag13_ag5_only_a_person_allows_the_download_of_the_rust_compiler` (3 лица: через API согласие не даётся); `control_api policy::ag5_ag13_a_method_added_to_download_the_compiler_or_install_tools_is_caught`, `port::ag13_no_text_speaks_of_the_tools_of_the_system`. **Приёмка**: в двух чистых каталогах данных (prep-2, run-1) и в run-2 компилятор скачан только после строки человека `allow-rust-compiler`, агент до того получал `port.toolchain-missing` с `fix` «спросить человека» | **Пакет `.app` не проверен** на отсутствие тулчейна: теста нет, выпускную сборку станции не собирают. Держит устройство: тулчейн — в каталоге данных, без согласия ничего не скачивается |
| AG-13 Цель сборки WASM, сборка без сети, ошибки с местом | `core rust_build::tests::ag13_sec1_a_build_under_the_sandbox_gives_the_module_and_the_same_bytes_in_another_data_directory`, `ag13_rel1_the_watchdog_stops_the_builds_without_end_and_the_next_build_passes`, `ag13_the_target_of_a_copy_is_for_one_version_of_the_set`, `sec1_a_build_has_no_network`, `ag6_an_error_of_rustc_comes_with_the_file_and_the_line`; `plugin_host set::tests::ag13_*` (4), `rust_guest build::ag13_qa3_the_builder_of_the_application_gives_the_modules_of_the_repository`, `rust_guest modules::qa3_ag13_the_modules_are_built_from_their_sources_and_the_set`; `application port_check::ag13_ag6_a_port_is_checked_by_each_face_with_the_messages_of_the_compiler` (3 лица) | `sandbox-exec` объявлен системой устаревшим; Linux, Windows, Intel |
| **AG-14** Rust-версия активна, только когда проходит все записи | `application port_gate::ag14_ag1_ag4_sec1_acme_todo_is_turned_on_by_each_face_and_rolled_back` (3 лица, настоящий тулчейн), `port_gate::ag14_ag6_ag1_the_gate_refuses_what_it_cannot_check_by_each_face`; **`acceptance_6::ag14_acceptance_a_port_with_a_mistake_of_behaviour_is_refused_and_the_typescript_answers`** (новый, раздел 2); хост `recording rust_guest::ag14_the_gate_replays_every_recording_on_the_module_and_names_what_no_recording_calls`, `ag14_sec1_the_record_of_the_gate_chooses_the_module_and_any_difference_keeps_the_typescript`, `ag14_the_recording_of_the_typescript_replays_against_the_module`; `rust_guest refusals::ag14_*` (3), `rust_guest ag14_pl17_a_module_in_rust_loads_and_answers_as_a_plugin_of_the_host`; `control_api port::ag14_ag16_the_port_an_agent_reads_is_the_one_of_the_contract`; `builtin plugins::ag14_ag16_ag17_the_window_says_the_port_of_a_plugin_and_why_it_fell_back`. **Приёмка**: 6 и 7 записей настоящего приложения, сделанных до запуска агента и самим агентом, — на модуле агента | Ворота не сильнее записей (риск 3 плана). Три места без детерминированного теста — строка backlog от 2026-12-14 (`0131`) |
| AG-14 «…и тесты»: трактовка — воспроизведение записей | Как выше: «тесты плагина» — его записи (трактовка плана, принята владельцем) | Модульные тесты Rust-проекта не запускаются |
| **AG-15** Исходник TS сохраняется; «Разморозка» одной командой; повторная фиксация сколько угодно раз | `application port_fallback::ag15_ag1_unfreeze_edit_freeze_port_check_and_turn_on_again_by_each_face` (три круга: сокет, `ctl`, MCP), `port_fallback::ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again`; хост `ag14_sec1_the_record_of_the_gate_chooses_the_module…` (разморозка → `stale`). **Приёмка**: критерий 4 — тот же агент, раздел 4 | — |
| **AG-16** При падении или превышении лимитов IDE сама возвращается к замороженной TS-версии и сообщает | `application port_fallback::ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again`; **`acceptance_6::ag16_acceptance_a_version_in_rust_that_panics_at_its_second_call_falls_back_in_the_same_process`** (новый, раздел 2); хост `recording fallback::ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not`, `fallback::ag16_a_version_in_rust_that_panics_falls_back_to_its_typescript_without_a_restart`; `rust_guest failures::ag6_ag16_a_panic_ends_the_instance_with_its_place_in_the_source`, `rust_guest wasi::ag16_temp_dir_of_the_standard_library_panics_in_a_rust_guest`, `failures::pl16_*`, `failures::pl18_*` | Откат в обработчике события и перечитывание папки другими проектами после памяти отката — без теста (backlog 2026-12-14, `0133`). Цикл, память и стек — только хостом, в приложении — паника |
| **AG-17** Предлагает фиксацию только плагинам выше настраиваемого порога | `application port_threshold::ag17_a_plugin_whose_own_code_is_busy_is_suggested_by_the_window_and_the_list_alike`, `port_threshold::ag17_the_window_marks_a_plugin_that_reaches_the_threshold_in_a_call_that_has_not_ended`; `app plugins_service::tests::ag17_*` (5); `plugin_host lifecycle port::ag17_*` (3), `code_time::tests::ag17_*` (3), `recording rust_guest::ag9_ag17_a_module_is_recorded_and_counted_as_its_typescript`; `reading::ag12_ag17_…` | Трактовка: команда доступна любому замороженному плагину, помечается — только выше порога (принята владельцем) |

## 2. Критерий 3 слово в слово

План (`stage-6.md`, «Как проверяются критерии приёмки»): «в перенесённый код внесена ошибка поведения — ворота отказывают, отвечает TS-версия» и «тест в работающем приложении: Rust-версия, которая паникует на втором вызове, — уведомление, следующий вызов отвечает TS-версия, процесс тот же». Существующие тесты держали это не слово в слово: `port_gate::ag14_ag1_ag4_sec1_…` после отказа проверяет состояние `project`, но не то, кто отвечает; `port_fallback::ag16_ag15_…` паникует на первом же вызове с путём `boom.ts`, хост — на третьей команде. Новый модуль `crates/app/tests/application/acceptance_6.rs`, настоящий тулчейн, `acme.todo` с переносом руками и записью `every-handler.json` (помощники `port_gate`):

| Тест | Что утверждает |
| --- | --- |
| `acceptance_6::ag14_acceptance_a_port_with_a_mistake_of_behaviour_is_refused_and_the_typescript_answers` | Перенос считает на одну метку больше, чем TypeScript; собирается (`build.passed`), ворота отказывают `port.replay-differs`, первое расхождение — с местом `recordings/every-handler.json:…` и разными `expected`/`found`; ни модуля, ни записи ворот, `change` нет, состояние `project`; затем команда исполняется TypeScript (`is_module == false`), и строка состояния говорит столько меток, сколько строк в окне (`TODO: N` при N строках) — поведение TypeScript, а не модуля |
| `acceptance_6::ag16_acceptance_a_version_in_rust_that_panics_at_its_second_call_falls_back_in_the_same_process` | Перенос паникует на **втором** вызове `acme.todo.read` с путём `src/boom.ts` (счётчик в `thread_local!`; записи этот путь не читают — ворота пропускают, `active`). Первый вызов отвечает модуль; второй — ошибка с текстом паники; человеку — уведомление `app.port-fell-back`, ровно одно; следующий вызов отвечает TypeScript; `plugins.list` — `fell-back`, `plugin.trap`, `reason.source.path = rust/src/lib.rs`; `app.info` до и после называет тот же `pid`, и это процесс теста |

Мутации (одна — один слой; файл возвращён из копии, время обновлено; логи — `scratchpad/mut/`):

| № | Где | Что сломано | Итог |
| --- | --- | --- | --- |
| M1 | `crates/app/src/control/plugins/gate.rs`, `if !differing.is_empty()` | Расхождения записей не отказывают | Пойман: `ag14_acceptance_…` — `active: true` вместо `false` |
| M2 | `crates/plugin_host/src/lifecycle/lazy.rs`, `after_error` | Смерть экземпляра модуля не даёт отката | Пойман: `ag16_acceptance_…` — нет уведомления, отката нет |
| M3 | `crates/app/src/port.rs`, показ уведомления отката | Показывается другое уведомление | Пойман: `ag16_acceptance_…` — человеку не сказано |

Оба теста: 6,5 и 7,3 с (отладочная сборка, нагрузка соседних станций).

## 3. Обвязка прогонов агента

Вне репозитория, `/Users/max/personal/webcyclone.tools/stage-6-harness/harness/`, на основе обвязки этапа 5 (её файлы не менялись):

- `rig.py` — экземпляр приложения прогона: пример `control` и `webcyclone` этой сборки, **скопированные** в каталог прогона (сборка в worktree во время прогона их не трогает) и переименованные в `accept6-control` (раздел 4, сбой 1); свой `WEBCYCLONE_CONFIG_DIR` во временном каталоге; `acme.todo` из `plugins/examples` — глобальный сторонний плагин; проект с метками; записи — заранее; демон держит стандартный ввод примера (строки человека — через fifo); `restart` — тот же каталог настроек и проект в новом процессе.
- `record.py` — записи TypeScript до агента; `agent.py` — ход агента: новый (`--session-id`) или продолжение той же сессии (`--resume`); `check.py` — проверка итога обвязкой.
- Агент: `claude -p --model opus` из пустого каталога с копией `docs/agent/`; мост MCP `webcyclone ctl --agent agent mcp` и `webcyclone ctl` этого экземпляра; читать и писать — свой каталог, папку плагинов экземпляра и проект (как агенту, которого человек запустил в своём проекте); запрещены `/Users` (исходники, обвязка, журналы), сеть; `Bash` — только `webcyclone ctl`; `--setting-sources ""`, без хуков и памяти; переменные `CLAUDE*`, `ANTHROPIC*` убраны. Рамка задания — слово в слово рамка этапа 5 («Do it to the end without asking questions. If something only the person can do is needed, tell them exactly what…»).
- Человек обвязки: `allow acme.todo files.read:project` (плагин просит только это) и `allow-rust-compiler` (кнопка Download, когда WebCyclone спрашивает о компиляторе). Других строк человека во время ходов агента не было.

### Проект и записи

Проект — 11 файлов: метки в `.ts`, `.js`, `.md`, `.html`; не код (`package.json`, `.txt`) и пропускаемые папки (`node_modules`, `.cache`) с метками; места, где JavaScript и Rust считают по-разному: эмодзи перед меткой (UTF-16), `éTODO` (`\b` без флага `u` знает только ASCII), `TODOS` и `XTODO` (не метки), `//TODO:tight`, концы строк Windows, конец `*/` и `-->`. TypeScript находит 9 меток.

Шесть записей сделаны в настоящем приложении (`prep-2`) и положены в каждый прогон до запуска агента; `plugins.test` TypeScript — 6 из 6; `plugins.port` в `prep-2` — `uncovered: []` при 7 обработчиках заготовки. **Это и есть ответ, может ли агент записать сам:**

| Запись | Обработчики | Чем вызвано | Может ли агент сам |
| --- | --- | --- | --- |
| `window` | `command-handler.run` (toggle, refresh), `tool-window-handler.list-items` | `commands.execute acme.todo.toggle`, `tool-windows.content`, `status-bar.items`, `commands.execute acme.todo.refresh` | Да |
| `open-row` | **`tool-window-handler.event`** (`activated`), `document-handler.event` (`opened`), `command-handler.run` (read) | Строка человека `activate acme.todo.list 1:src/cart.ts` — Enter на строке окна | **Нет**: Enter, двойной щелчок, выделение в окне инструмента — только человек; `tool-windows.content` ничего не нажимает. Этот обработчик без человека не покрыть |
| `documents` | `document-handler.event` (`opened`, `closed`), `command-handler.run` (read, look-again) | `commands.execute editor.open-file` ×2; закрытие вкладки — строка человека `run editor.close-tab` | Открыть — да. Закрыть: в окне обвязки, которое никогда не получает фокус, `editor.close-tab` и `editor.save-all` агенту — `commands.unavailable` («a context where `editor || view` holds»); в настоящем окне с фокусом — да (`closed.md`). Обработчик покрывает и одно открытие |
| `project` | `project-handler.event` (`files-changed`: создан, изменён, удалён), `command-handler.run` (look-again) | Обвязка пишет и удаляет файлы проекта на диске | Да, если агенту дана запись в проект (у агента из IDE — его рабочий каталог; в обвязке — `--add-dir` проекта) |
| `settings` | `settings-handler.changed`, `command-handler.run` (refresh) | `settings.set`, `settings.reset` | Да |
| `search` | `search-handler.search` | `search.results` ×4 | Да |

Каждая запись начинается с `activate` и содержит `list-items`, пока окно открыто: ядро спрашивает строки окна у нового экземпляра. Поэтому **любая правка того, что видно в окне, ломает и запись человека `open-row`**. Для критерия 4 выбрана правка, которая окно не трогает (поиск по имени файла); почему и что было бы с правкой окна — раздел 4.

### Проверка обвязки переносом руками

До агента обвязку проверил перенос `acme.todo` из тестов (`crates/plugin_host/tests/rust_guest/modules/acme-todo`) в `prep-2`: компилятор скачан по строке человека в чистый каталог данных за ~2 мин; `plugins.port-check` — 3,9 с, `plugins.port-activate` — 9,3 с через `ctl` (холодный каталог данных, сборка и 6 записей, 61 вызов) — все записи настоящего приложения прошли; окно, строка состояния и поиск по 6 запросам из модуля — те же, что у TypeScript (`baseline-typescript.json`). Значит, записи проходимы, а проверка обвязки различает модуль и TypeScript.

## 4. Запуски

| Запуск | Что | Итог | Журнал |
| --- | --- | --- | --- |
| prep-2 | Записи TypeScript; проверка обвязки переносом руками | 6 записей, `uncovered: []`; перенос руками `active`, всё как у TS | `journals/prep-2/` |
| run-1, ход `port` | Новая сессия: «Перенеси плагин `acme.todo` в Rust и включи его версию на Rust.» | **Успех**. 345 с, 45 вызовов инструментов, оценка $2,71, `apiKeySource: none`, `claude-opus-5-5` | `journals/run-1/run-1-port.jsonl`, `run-1-port.check.json`, `port-rust-src/` |
| run-1, ход `again` | Та же сессия (`--resume`): разморозить, изменить поведение, записать, заморозить, перенести снова | **Сбой обвязки**: экземпляр закрыт извне в 11:47:41, до хода (Quit AppleEvent процессу `control`, по системному журналу; отправитель не записан). Агент: `control.not-running` дважды, пауза 30 с, остановился, ничего не меняя, и попросил человека запустить WebCyclone. 57 с | `run-1-again.jsonl` |
| run-1, ход `again2` | Обвязка перезапустила тот же экземпляр (`rig.py restart`: тот же каталог настроек и проект); фраза человека: «Я снова запустил WebCyclone с той же папкой настроек и тем же проектом — он закрылся не из-за тебя. Продолжай: сделай то, что я просил.» | **Успех**. 68 с, 24 вызова, оценка сессии $3,81 (+$0,83) | `run-1-again2.jsonl`, `run-1-again2.check.json`, `again-rust-src/`, `again-plugin/` |
| run-2, ход `port` | Новая сессия с чистого состояния (новый каталог настроек, данных и проект, исходники run-1 удалены из доступного агенту места), то же задание | **Успех**. 375 с, 42 вызова, оценка $2,06 | `journals/run-2/run-2-port.jsonl`, `run-2-port.check.json`, `port-rust-src/` |
| run-2, ход `again` | Та же сессия, то же задание второго хода; без вмешательства | **Успех**. 56 с, 21 вызов, оценка сессии $2,62 (+$0,56) | `run-2-again.jsonl`, `run-2-again.check.json`, `again-rust-src/`, `again-plugin/` |

Исправления документации или API между запусками не понадобились: ни один ход не упёрся в страницу или метод (две ошибки типов в run-2 агент нашёл и исправил сам до компилятора). Между run-1 и run-2 менялись только обвязка (имя процесса примера, копии бинарников) и абзац `port.md` (раздел 6): агент run-2 получил его в копии `docs/agent/` и в `docs.get` пересобранного приложения; на его ход абзац не влиял — запись человека уже лежала.

### Критерий 2: что проверила обвязка (run-1)

`check.py run-1 port`: `apiKeySource: none`; `plugins.list` — `port.state: active` до и после вызовов обвязки; `plugins.port-info.checked.recordings` — все 6; `plugins.test` (TypeScript) — 6 из 6; `acme.todo.refresh`, окно (9 строк), строка состояния (`TODO: 9`) и `search.results` по `todo`, `fix`, `emoji`, `cart`, `labels`, `nothing-like-this` — **то же, что TypeScript** (снято в `prep-2` до переноса); в `rust/src/` нет ни одного `port.not-ported`. `rust/src/` написан агентом: 4 файла, 966 строк (`lib.rs` 572, `marks.rs` 162, `lines.rs` 124, `scan.rs` 108) против 1031 строки переноса руками; одинаковых строк длиннее 30 символов — 102 из 307 (имена констант, вызовы SDK с теми же именами), сходство файлов по `difflib` — 0,42 / 0,32 / 0,22 / 0,62. После перезапуска экземпляра (run-1, перед `again2`) Rust-версия осталась `active`, а команда — из модуля.

### Критерий 4: что проверила обвязка (run-1)

Задание второго хода: «Хорошо. Теперь измени поведение `acme.todo`: пусть поиск меток в Search Everywhere находит метку и по имени её файла — например, запрос `cart` находит метки из `src/cart.ts`. Для этого разморозь плагин, поправь его TypeScript, запиши сценарий заново, заморозь и перенеси в Rust снова, чтобы снова работала версия на Rust — уже с новым поведением.»

Агент: `plugins.unfreeze` → правка `src/main.ts` и `src/marks.ts` (`fileName`, ранг −1 у найденного только по имени файла, без подсветки) → `changes.commit` → `plugins.reload` → `plugins.test` старых записей (6 из 6: ни один их запрос не совпадает с именем файла) → новая запись `search-by-file` (`cart`, `Labels.TS`, `inner`, `count`) → `plugins.port` (заморозка; `written: []` — его исходники Rust остались) → та же правка в `rust/src/lib.rs` и `marks.rs` → `changes.commit` → `plugins.port-check` (без сообщений) → `plugins.port-activate` (7 записей, 67 вызовов) → живой `search.results cart`.

`check.py run-1 again2`: `active`; запись ворот — 7 записей, отпечаток снимка другой (`24a3cc65…` → `3c8a5703…`); замороженный снимок содержит правку (дифф в `again-plugin/frozen/`); `plugins.test` замороженного TypeScript — 7 из 7, и запись `search-by-file` несёт новое поведение (`cart` → `src/cart.ts:2`, `src/cart.ts:7`) — **у TypeScript**; живой `search.results cart` из модуля — те же две метки с рангом −1 — **у Rust-версии**; окно и строка состояния — как прежде.

**Почему правка поиска, а не «другой текст элемента списка».** Бриф предложил оба варианта; «FIXME вместе с TODO» `acme.todo` уже делает. Правка строк окна ломает все шесть записей, в том числе `open-row`, которую без человека не повторить (раздел 3); агент мог бы переписать ожидаемые значения в JSON записи, как предлагает `fix` расхождения, или попросить человека — и то, и другое вне вопроса «работает ли цепочка». Правка поиска проверяет цепочку целиком, но **не** проверяет перенос правки, которая задевает запись человека; это граница, а не проверенное.

### Прогон 2: повтор с чистого состояния

Те же записи и проект, новый каталог настроек и данных, компилятор снова скачан по кнопке человека; исходники и журналы run-1 убраны из мест, которые агент мог прочесть (архив — под `/Users`, агенту закрыт).

- **Ход 1** (`check.py run-2 port`): `apiKeySource: none`; `active`; 6 записей; `plugins.test` TypeScript — 6 из 6; окно, строка состояния и 6 запросов поиска — то же, что TypeScript. Агент написал 5 файлов (`lib.rs` 482, `text.rs` 122 — помощники JavaScript: UTF-16, `\s`/`trim()`, разбиение строк, `Number()`, `Date.now()`; `lines.rs` 131, `marks.rs` 118, `scan.rs` 108 — 961 строка). Пока компилятора не было, он прочёл свои исходники и сам исправил две ошибки (типы аргументов замыкания в `merge`, тип ошибки асинхронного блока); первая проверка после загрузки — `passed` с одним предупреждением (`dead_code`: поле `word`); первое `plugins.port-activate` — `port.toolchain-missing` («being downloaded now»), второе — 6 записей, 61 вызов без расхождений. Одинаковых длинных строк с переносом руками — 106 из 316, с переносом run-1 — 161: три разных текста.
- **Ход 2** (`check.py run-2 again`): `active`; запись ворот — 7 записей (70 вызовов), снимок другой; правка TypeScript — 7 строк `src/main.ts` (имя файла без каталогов, без регистра и пробелов по краям, ранг −1); новая запись `search-by-file` — `cart`, `Labels.TS`, `count`, `deep`, ` util `; `plugins.test` замороженного TypeScript — 7 из 7 (`cart` → `src/cart.ts:2`, `:7`); живой `search.results cart` из модуля — те же две метки. `plugins.port-check` отдельно не звал: `plugins.port-activate` собрал сам.

## 5. Что агент делал по дороге

Материал для страниц; ошибок, которые пришлось бы исправлять документацией, не было.

- **Порядок чтения**: `app.info` → `docs.list` → рецепт `recipes/port-to-rust.md` → `recording.list` (увидел, что записи есть) → исходники TS и манифест → `port.md` → `rust-sdk.md` → `plugins.port` → заготовка `lib.rs` → `rust-api.md` → записи JSON (сверял пограничные случаи: эмодзи, `open-row`). TypeScript читал из `src/` черновика, а не из `frozen/` (они одинаковы).
- **Отказы инструментов**: `Bash` для `ls`/`cat` и `python3` — отказ обвязки (разрешён только `webcyclone ctl`); перешёл на `docs.list` и чтение файлов. Ответ `docs.get` для `rust-api.md` — 49 КБ, больше предела вывода инструмента клиента: Claude Code сохранил его в файл, агент прочёл копию `docs/rust-api.md`. Агенту только с MCP без файлов страницу пришлось бы читать по частям — сейчас `docs.get` частей не даёт (раздел 8).
- **Коды**: `port.toolchain-missing` с `fix` «спросить человека» → (человек уже нажал Download) → «it is being downloaded now» → агент ждал, опрашивая `plugins.port-info` (`machine.compiler: downloading`) и `plugins.port-check`, с паузой `sleep 45`; затем `passed: true` без сообщений.
- **Правила переноса** агент назвал сам в итоге: `\b` без флага `u` — ASCII, `\s` и `trim()` JavaScript, срез и счёт в единицах UTF-16, порядок вызовов служб, время — там же, где TS, без `unwrap` и индексов наугад. Всё это — из `port.md` и задачи.
- **Коммиты**: `changes.commit` до `port-check`, как велит рабочий цикл; в конце назвал `change` включения для отката.
- **Ход при закрытом экземпляре** (run-1, `again`): `control.not-running`, повтор через 30 с, остановка без правок мимо API («правку, сделанную в обход него, он… записал бы как найденную на диске») и точная просьба человеку.

## 6. Правки по итогам

| Файл | Правка | Почему |
| --- | --- | --- |
| `crates/app/tests/application/acceptance_6.rs`, `main.rs` | Два теста критерия 3 | Раздел 2 |
| `docs/agent/port.md`, шаг 1 | Кроме действий кода, только человек доходит до событий окна инструмента (Enter и двойной щелчок по строке, выделение, раскрытие узла, флажок); правка плагина, меняющая то, что держит такая запись (строки окна), делает её отличной — записать заново с человеком или вписать новые значения, как говорит расхождение | Раздел 3: страница называла только действия кода |
| `docs/backlog.md`, строка 2026-12-14 об обработчиках человека | Добавлены события окна инструмента и то, что правка окна требует человека снова | То же; метод API — прежнее предложение `0132`, вопрос 2 |

Продукт и API не менялись: ни один запуск не потребовал исправления.

## 7. Числа

| Что | Число | Чьё |
| --- | --- | --- |
| Перенос агентом (run-1, ход 1) | 345 с от первого сообщения до итога, из них ожидание компилятора ~1–1,5 мин; 45 вызовов инструментов; 4 файла, 966 строк; оценка $2,71 | Эта станция, журнал хода |
| Цепочка критерия 4 (run-1, ход 3) | 68 с; 24 вызова; оценка +$0,83 (сессия — $3,81) | Эта станция |
| Перенос агентом (run-2, ход 1) | 375 с; 42 вызова; 5 файлов, 961 строка; оценка $2,06 | Эта станция |
| Цепочка критерия 4 (run-2, ход 2) | 56 с; 21 вызов; оценка +$0,56 (сессия — $2,62) | Эта станция |
| Все ходы агента вместе | 5 ходов, 901 с; оценка $6,43 | Эта станция |
| Компилятор в чистом каталоге данных | ~2 мин (prep-2), ~1–1,5 мин (run-1, run-2) от нажатия Download до `installed`; 138 МБ загрузки по странице | Эта станция, по времени файлов и опросу |
| `plugins.port-check` переноса руками, холодный каталог | 3,9 с через `ctl` | Эта станция, prep-2 |
| `plugins.port-activate` переноса руками, 6 записей / 61 вызов | 9,3 с через `ctl` (холодный каталог данных) | Эта станция, prep-2 |
| Записи приёмки | 6 записей, 61 вызов, 100 КБ; после хода 3 — 7 записей, 67 вызовов | Эта станция |
| Тесты `acceptance_6` | 6,5 и 7,3 с | Эта станция |

## 8. Не сделано и не проверено

- **Правка, которая задевает запись человека** (строки окна `acme.todo`), агентом не проверялась: её запись `open-row` без человека не повторить (раздел 3). Что сделал бы агент — переписал бы ожидаемое в JSON записи или попросил человека — не известно.
- **Обработчик `tool-window-handler.event` покрыт только строкой человека** обвязки. Агент без человека перенос `acme.todo` не включил бы, если бы записей не было: он бы записал всё остальное и упёрся в `uncovered`.
- **Окно обвязки никогда не получает фокус**: `editor.close-tab`, `editor.save-all` агенту там отказаны; в настоящем окне не проверялось.
- **Пакет `.app` без тулчейна** (AG-13) не проверен — нет теста, выпускной сборки нет.
- **Сессия агента из команды человека Port to Rust** (терминал WebCyclone, скилл) не запускалась: приёмка шла внешним агентом через API, как велит план.
- **Источник Quit AppleEvent** не найден: системный журнал не пишет отправителя. Вероятно, соседняя станция закрывала свои примеры `control` по имени.
- **`docs.get` большой страницы**: 49 КБ `rust-api.md` не влезают в вывод инструмента Claude Code; агенту без файлов страница пришла бы файлом клиента. Частей у `docs.get` нет — не проверено, мешает ли это другим клиентам MCP.
- Один агент (Claude Code, opus), один плагин (`acme.todo`), одна машина; Linux, Windows, Intel — нет.
- `ci.sh` — в разделе 9.

## 9. CI

`CARGO_INCREMENTAL=0 WEBCYCLONE_TEST_RUST_TOOLCHAIN=…/rust-1.100.0-aarch64-apple-darwin sh scripts/ci.sh`, после прогонов агента (во время них `ci.sh` не запускался):

1. Упал на шаге `format`: новый тест не был отформатирован; `cargo fmt --all`.
2. 3352 теста: 3351 прошёл, упал `plugin_host points ag8_project_handler` — известный нестабильный под нагрузкой (строка backlog от 2026-12-09: пункт «Project: not trusted» не появился за 30 с); нагрузка машины 30–31 (соседние станции). Отдельно — 10 из 10 (`--stress-count 10`).
3. **Все шаги прошли**: 3352 теста, 19 пропущено; `cargo deny`, лицензии, сборки и clippy без каждого встроенного плагина (AR-1). Тесты с настоящим тулчейном шли с ним: `acceptance_6::*` 13,8–14,0 с, `port_gate::ag14_ag1_ag4_sec1_…` 42,8 с, `port_fallback::*` 27,9 и 45,1 с, рецепт переноса 16,0 с. Все 60 тестов, названных в разделе 1, — в списке прошедших; тестов с идентификатором в имени: AG-12 — 27, AG-13 — 23, AG-14 — 13, AG-15 — 2, AG-16 — 8, AG-17 — 16.

`--benchmark` и тесты в настоящих окнах не запускались.

## 10. Вопросы владельцу

1. **Записи, до которых доходит только человек.** Перенос плагина с окном инструмента требует человека для записи Enter на строке, и снова — после любой правки того, что видно в окне. Варианты: (а) метод API, который во время записи посылает окну событие человека от имени агента — закрыт ли он правилом `0102` (код плагина в вызове агента не открывает файлов) — решить; (б) ворота принимают обработчик, покрытый только записью человека, если его вызовы не изменились; (в) оставить, как есть, и говорить это агенту (сделано: `port.md`). Рекомендую (в) сейчас и (а) вместе со строкой backlog о действиях кода.
2. **Повтор приёмки на правке окна.** Нужен ли прогон критерия 4 с правкой строк окна (с человеком, который нажимает Enter на строке во время записи, или с правом агента переписать ожидаемое в записи)? Рекомендую не делать на этом этапе: результат предсказуем по разделу 3.
