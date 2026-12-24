# Этап R, станция R2 «Окна инструментов»: дерево, таблица, форма, заголовок окна, меню, хост нативных видов, окно Git (RU-4)

Дата: 2026-12-22. Ветка `r2-tool-windows` (от `rune`, `883e14ea`), worktree `webcyclone.worktrees/r2-tool-windows`. Решение — `docs/decisions/0157-rune-tool-windows.md`; швы — раздел «Швы» `docs/plans/stage-r.md`; эталон поведения — `crates/ui/src/tool_windows`, `crates/view_api`, `crates/builtin/git/src/views` и тесты `crates/app/tests` ветки `main`.

## 1. Итог

- **RU-4 выполнено на швах R2.** Декларативные окна плагинов рисуются и работают на Rune: дерево (ленивые уровни, раскрытие стрелкой, клавишами и двойным нажатием, выделение, Expand Selected / Collapse All, флажки, значки файлов, папок, символов и действий, «busy», совпадения поиска, статусы VCS цветом и словами, «library root», Cut), список, текст, таблица (страницы около видимых строк, сортировка по заголовку, ширина колонок, выделение, флажки, числа и значки в ячейках), форма (текст, число с пределами, флажок, выбор, обязательные поля, проверка при вводе, кнопка и Enter запускают команду плагина). Заголовок окна (`0138`): название, вкладки содержимого нативного вида, кнопки `tool-window.actions` (неактивные без контекста), «—». Меню правой кнопки (`0147`) с группами, линиями и клавишами.
- **Хост нативных видов** без GPUI: вид делается при первом показе окна, получает звонок окна, тексты своего плагина, вкладки в заголовке, команды от обработчика плагина и метод ввода (`ime`, по просьбе R5). Шов с R5 согласован перепиской: R5 взял `views.rs`/`lib.rs` из `16e252f8` байт в байт.
- **Project** (`project-tree`) на временном проекте: корень, папки, затем файлы по имени; двойное нажатие и Enter открывают файл командой `editor.open-file` (шов R3 через реестр — проверено тестовым плагином с этой командой); меню окна Project с пунктами всех встроенных плагинов и их клавишами; статусы настоящего репозитория `git`.
- **Окно Git** (`git.log`) на Rune — вид плагина: вкладки Log и Console в заголовке, дерево веток и тегов, коммиты всех веток настоящего репозитория с метками, авторами и датами, панель коммита (сообщение, автор, файлы), фильтр по ветке нажатием. Фильтры UI-26, меню строк, граф и дифф — не сделаны (раздел 8).
- **Проверки без окна:** 51 перенесённый тест моделей `main`, 12 headless-тестов окон и хоста в `crates/ui`, 8 тестов со встроенными плагинами в `crates/app/tests/tool_windows`, 3 сценария `--script` с эталонами, headless-бенчмарк прокрутки 100 тысяч строк; мутации — раздел 5.

## 2. Что сделано, по файлам

| Где | Что |
| --- | --- |
| `crates/ui/src/tool_windows/{elements,table,form,load}.rs` и их `tests.rs` | Модели `main` без GPUI (`SharedString` → свой `text.rs`); у дерева — `rows_version` для ключей виртуальных строк |
| `panel.rs` | Панель окна: запросы к плагину задачами проекта, ответы через ящик и звонок, действия, активация, флажки, Expand Selected, сохранение дерева, вкладки, форма |
| `view.rs`, `table_view.rs`, `form_view.rs`, `menu.rs` | Отрисовка на Rune: заголовок, строки (`El::virtual_rows`), таблица, форма, меню в слое окна (`El::portal`) |
| `native.rs` | Хост нативных видов, проверка видов по манифесту (`check_native_views`, при старте не вызывается — вопрос 2) |
| `icons.rs`, `statuses.rs` | Значки эталона (expui) для строк и кнопок; цвета и слова статусов VCS, «вне проекта» |
| `sample.rs` | Плагин-образец с окном каждого вида и, по просьбе теста, поставщиком VCS — для тестов и сцен |
| `mod.rs` | Швы корня (`content`, `requests`, `poll`, `on_key`, `run`), `context_keys`/`focused_context_keys` для R4, `ime`, сохранение деревьев, сцены `r2-*` |
| `crates/view_api/src/views.rs`, `lib.rs` | `NativeView`: `connect`, `texts`, `content_tabs`, `select_tab`, `element`, `focus_key`, `ime`; `ContentTab(s)`, `Texts`; `NativeViews::take_requests` |
| `crates/builtin/git/src/views/` | Окно Git на Rune: `window.rs` (общее состояние и потоки), `log.rs`, `console.rs`; `Cargo.toml` — `rune`; тексты окна в `locales/en.toml` (из `main`) |
| `crates/ui/locales/en.toml` | Раздел `[tool_windows]` (из `main`) и `[tool_windows.vcs]`, `[native_views]` |
| `crates/app/tests/tool_windows/main.rs` | Окно Project и окно Git со встроенными плагинами (закрыт признаками `builtin-project-tree` и `builtin-git`, AR-1) |
| `crates/app/tests/scenarios/r2-*`, `golden/scenario-r2-*` | Сценарии и эталоны |
| `scripts/benchmark/r2.txt`, `r2-scroll-{tree,table}.json` | Пороги и скрипты бенчмарка |
| `docs/plans/stage-r/evidence/r2-*.png` | Снимки (раздел 7) |

### Правки чужих файлов (по правилу 2 плана — с пометкой)

| Файл | Правка | Почему |
| --- | --- | --- |
| `crates/ui/src/window.rs` (R0) | `.on_ime(tool_windows::ime)` в `app()` | Метод ввода для вида терминала (просьба R5) |
| `crates/app/tests/scenarios/main.rs` (R0) | Путь проекта-образца в тексте эталона → `<sample>` | Окно Project пишет путь корня; эталон не должен зависеть от места репозитория (worktree R6 — другой путь) |
| `crates/app/tests/scenarios/r0-window{,-dark}.flags` (R0) | `--realtime` | В `r0-window` теперь строки дерева: ядро отдаёт их на своих потоках, а `--settle` под нагрузкой мог бы снять дерево до них |
| `crates/app/tests/golden/scenario-r0-window{,-dark}.txt` (R0) | Перезаписаны (`WEBCYCLONE_BLESS=1`) | В окне Project теперь его содержимое; diff просмотрен |
| `scripts/benchmark/r0.txt` (R0) | `animating-frames` 0 → 2 у `default`, `dark`, `flat` | Окно Project рисует строки, когда их даёт ядро, после первого кадра: корень, затем верх проекта (1 кадр в замерах). Потом окно в покое ничего не рисует |
| `crates/app/tests/policy/architecture.rs` | `("webcyclone-builtin-git", "rune")` в `ALLOWED_TO_PLUGINS` | Предусмотрено «Швами», раздел 9 |
| `crates/ui/src/tool_windows/tests.rs` (тест-образец R0) | `rt.state.tool_windows.native_views` сохранено; добавлена проверка, что вид нарисован | — |

## 3. Числа

| Что | Число |
| --- | --- |
| Прокрутка колесом дерева на 100 тысяч узлов, release, headless, 120 кадров (`scripts/benchmark/r2.txt`) | CPU кадра p95 1,4–2,9 мс, p99 3,6–9,8 мс (самый тяжёлый — кадр, в котором приходят 100 тысяч узлов); предел 16,7 мс |
| То же для таблицы на 100 тысяч строк | p95 1,1–1,9 мс, p99 2,8–9,3 мс |
| Таблица до исправления версии виртуальных строк (ключи всех 100 тысяч строк перебирались при каждой странице) | p95 5,1–5,6 мс |
| Окно R0 с содержимым окна Project | p95 0,13–0,35 мс (было 0,07–0,08 с заголовком-заглушкой), первый кадр 2,9–4,2 мс, кадров в движении 1 |
| Нагрузка машины во время замеров | 44–77 (другие станции собирают); при 85 и выше числа — планировщика: та же таблица давала p95 25 мс |

## 4. Тесты

### Новые и перенесённые (все с `ru4_`)

| Где | Тесты |
| --- | --- |
| `crates/ui/src/tool_windows/elements/tests.rs` | 35 тестов модели дерева `main` (`pl9_`, `ui2_`, `ui13_`, `rel1_`, `rel3_`, `ar4_`, `qa4_`) |
| `table/tests.rs`, `form/tests.rs`, `load.rs` | 11, 4 и 3 теста моделей `main` |
| `statuses.rs` | `ru4_ui19_what_is_not_of_the_project_is_found_by_its_path` |
| `crates/ui/src/tool_windows/tests.rs` | `ru4_a_tool_window_of_a_plugin_is_in_its_place_with_its_title` (R0, дополнен), `ru4_a_tree_asks_for_its_levels_and_tells_the_plugin_what_the_person_does`, `ru4_ui2_the_keys_of_a_tree_move_expand_collapse_activate_and_check`, `ru4_ar5_the_title_has_the_buttons_of_the_plugin_and_a_button_runs_its_command`, `ru4_ui23_the_menu_of_the_right_button_runs_a_command_on_the_row`, `ru4_pl9_a_table_draws_its_pages_sorts_and_tells_the_check_boxes`, `ru4_pl9_a_form_checks_its_fields_and_runs_the_command_with_their_values`, `ru4_ui2_a_text_and_a_list_show_what_the_plugin_gives`, `ru4_pl9_the_plugin_selects_a_node_and_the_ones_above_it_are_expanded`, `ru4_ru7_the_host_gives_a_view_its_texts_tabs_commands_and_input_method`, `ru4_git1_new_statuses_draw_the_tree_again` |
| `crates/app/tests/tool_windows/main.rs` | `ru4_ar5_the_project_is_a_tree_on_the_left`, `ru4_ui13_the_tree_is_the_root_and_then_directories_and_files_by_name`, `ru4_ar3_an_activated_file_is_opened_with_the_command_of_the_editor`, `ru4_ui23_the_right_button_opens_the_menu_of_the_window_project`, `ru4_ui23_a_file_that_cut_took_is_muted`, `ru4_git1_the_files_of_a_repository_have_their_statuses`, `ru4_git6_the_window_git_shows_the_log_of_a_real_repository`, `ru4_pl9_a_node_of_the_project_selected_by_the_core_is_shown_selected` |
| `crates/app/tests/scenarios` | `r2-project` (раскрыть `src`, выбрать файл), `r2-project-menu` (меню правой кнопки), `r2-kinds` (дерево, сортировка таблицы, флажок формы) |

### Тесты `main` поверхности R2 («Швы», 7): что перенесено и что нет

| Тесты `main` | Перенесено | Не перенесено и почему |
| --- | --- | --- |
| `crates/ui/src/tool_windows/{elements,table,form}/tests.rs`, `load.rs` | Все 53 | — |
| `crates/ui/src/tool_windows/panel.rs` (`ui25_the_next_and_the_previous_tab_go_round`) | Через `ru4_ru7_the_host_gives…` (вкладки по кругу) | — |
| `crates/view_api` (4 теста) | Фабрика по вкладу (R0), вкладки и команды вида (`ru4_ru7_the_host_gives…`) | Паника вида в обработчике (`rel1_a_panic_of_a_view_stays_in_the_view`): хост ловит панику фабрики, `poll` и `run` вида (`catch_unwind`), но теста нет |
| `shell/form.rs` (5) | Поля, проверка, кнопка, сохранение введённого (модель) | `pl9_rel1_a_form_that_contradicts_itself_says_why`, `ar4_a_form_whose_plugin_does_not_answer_keeps_the_window_alive`: нужен плагин-образец, который отвечает неверно или молчит, — не сделан |
| `shell/table.rs` (11) | Колонки и видимые строки, клавиши, сортировка, выбор плагином, миллион строк (модель), прокрутка (бенчмарк) | Ширина колонки перетаскиванием (сделано, не проверено тестом), кнопка заголовка таблицы с выбранной строкой, плагин, который не отвечает или отвечает мусором |
| `shell/actions.rs` (3) | Кнопки заголовка с выбранным узлом | Команда с `element` по клавишам и из Find Action — R4; «busy» — нарисован, тестом не проверен |
| `shell/contexts.rs` (5) | — | Ключи контекста фокуса — R4 (`focused_context_keys` дан, тест не написан); «что-то всегда в фокусе», «фокус уходит в редактор» — R1/R3 |
| `application/native_views.rs` (9) | Вид делается при показе, команды вида | Вкладки нативных видов в редакторе (R3, следующий этап), клавиши вида терминала (R5), кнопка вида, свои виды у каждого проекта (один проект в процессе на этапе R), «нет вида» (`NoFactory`, нарисован, теста нет) |
| `application/table_form.rs` (2) | — | Сторонние плагины в окне — следующий этап |
| `application/project_menu.rs` (27) | Меню файла с группами и клавишами, Cut | Copy/Paste/Rename/Delete/New, Reveal, Open in Terminal, Show Diff, Find in Directory: поля ввода и вопросы плагинов (R4), буфер обмена (R1), вкладки редактора (R3), корзина — без них пункты не проверить |
| `application/git_log.rs` (4), `git_log_filters.rs` (2), `git_branches.rs` (7), `git_console.rs` (12), `branches.rs` (4) | Журнал, панель коммита, фильтр ветки, вкладки (`ru4_git6`) | Фильтры UI-26, действия веток (UI-24), команды консоли, фокус во вкладках, узкое место, аннотации (blame — R3), checkout с документами (R3) |
| `application/vcs.rs` (19), `vcs/inline_blame.rs` (16) | Цвета статусов в дереве (`ru4_git1`) | Метки и аннотации редактора — R3 |
| `application/reading.rs` (16), `sample_vcs.rs` | — | Чтение окон агентом (API управления) — следующий этап |
| `builtin/project_tree.rs` (17) | Окно данных, корень, порядок, скрытые `.git` и `.DS_Store`, открытие файла и не-открытие папки | Логика плагина через `Calls` (перечитывание по наблюдателю, регистр имён, ссылки, исчезнувшая папка, зависший диск, работа без редактора, команда показа, сочетание): плагин тот же, что в `main`; их перенос — на общий каркас `support` `main`, которого на Rune нет |
| `builtin/project.rs` (14), `builtin/scale.rs` (1) | — | Служба проекта ядра и масштаб дерева проекта на 100 тысяч файлов: тесты ядра и плагина без окна, но на каркасе `support` `main` (GPUI); масштаб окна проверяет бенчмарк `r2-tree-100k` |
| `builtin/git.rs`, `builtin/git/*.rs` (около 190) | — | Тесты плагина `git` (ветки, коммит, дифф, полка, сеть, статусы, виды Commit и Diff) на каркасе `support` `main`; виды Commit и Diff — следующий этап. Логика плагина и его модульные тесты в `crates/builtin/git/src` не менялись и проходят |

Перенос оставшихся тестов плагинов без окна упирается в одно: каркас `crates/app/tests/support` `main` (приложение, подделки хоста, `TestAppContext`) построен на GPUI. Предложение R6 — вопрос 3.

## 5. Мутации

Скрипт: одна правка в одном месте, тест, который идёт через это место, файл возвращён из копии с новым временем.

| № | Где | Мутация | Тест | Итог |
| --- | --- | --- | --- | --- |
| M1 | `native.rs` | хост не находит фабрику вида | `ru4_a_tool_window_of_a_plugin_is_in_its_place_with_its_title` | упал |
| M2 | `panel.rs` | показанное окно не просит содержимое | `ru4_a_tree_asks_for_its_levels…` | упал |
| M3 | `view.rs` | двойное нажатие считается тройным | `ru4_a_tree_asks_for_its_levels…` | упал |
| M4 | `view.rs` | Right сворачивает | `ru4_ui2_the_keys_of_a_tree…` | упал |
| M5 | `view.rs` | пробел не узнаётся | `ru4_ui2_the_keys_of_a_tree…` | упал |
| M6 | `view.rs` | кнопка активна без выбранного элемента | `ru4_ar5_the_title_has_the_buttons…` | упал |
| M7 | `menu.rs` | нет линий между группами | `ru4_ui23_the_menu_of_the_right_button…` | упал |
| M8 | `menu.rs` | правая кнопка не выбирает строку | `ru4_ui23_the_menu_of_the_right_button…` | упал |
| M9 | `table_view.rs` | нажатие на заголовок не сортирует | `ru4_pl9_a_table_draws…` | упал |
| M10 | `form_view.rs` | кнопка формы всегда активна | `ru4_pl9_a_form_checks…` | упал |
| M11 | `form_view.rs` | введённое не доходит до формы | `ru4_pl9_a_form_checks…` | упал |
| M12 | `panel.rs` | выбор плагина не применяется | `ru4_pl9_the_plugin_selects_a_node…` | упал |
| M13 | `mod.rs` | `ui.next-tool-window-tab` ничего не делает | `ru4_ru7_the_host_gives…` | упал |
| M14 | `mod.rs` | метод ввода не доходит до вида | `ru4_ru7_the_host_gives…` | упал |
| M15 | `native.rs` | вид не получает тексты плагина | `ru4_ru7_the_host_gives…` | упал |
| M16 | `native.rs` | команды видов не выполняются | `ru4_ru7_the_host_gives…` | упал |
| M17 | `view.rs` | строка дерева — не `treeitem` | `ru4_a_tree_asks_for_its_levels…` | упал |
| M18 | `statuses.rs` | `node_modules` не узнаётся | `ru4_ui19_what_is_not_of_the_project…` | упал |
| A1 | `view.rs` | читатель не слышит статус VCS | `ru4_git1_the_files_of_a_repository…` | упал |
| A2 | `mod.rs` | новости VCS не перерисовывают деревья | `ru4_git1_the_files_of_a_repository…` | **выжила**: на настоящем диске изменение файла приходит и событием проекта, `project-tree` перечитывает папку, и окно рисуется и без новостей VCS. Добавлен тест, где меняются только статусы (поставщик VCS плагина-образца), — A2b |
| A2b | `mod.rs` | то же | `ru4_git1_new_statuses_draw_the_tree_again` | упал |
| A3 | `panel.rs` | Enter и двойное нажатие говорят плагину «selected» вместо «activated» | `ru4_ar3_an_activated_file_is_opened…` | упал |
| A4 | `menu.rs` | ⌘ пишется иначе | `ru4_ui23_the_right_button_opens_the_menu…` | упал |
| A5 | `mod.rs` | `ui.show-cut` не запоминает путь | `ru4_ui23_a_file_that_cut_took_is_muted` | упал |
| A6 | `view.rs` | раскрытый узел говорит «свёрнут» | `ru4_ui13_the_tree_is_the_root…` | упал |
| A7 | `git/views/log.rs` | нажатие на ветку не фильтрует журнал | `ru4_git6_the_window_git…` | упал |
| A8 | `git/views/window.rs` | коммит не читается | `ru4_git6_the_window_git…` | упал |
| A9 | `git/views/window.rs` | вид Git не говорит окну о новом | `ru4_git6_the_window_git…` | упал |
| A10 | `view.rs` | вкладок содержимого нет в заголовке | `ru4_git6_the_window_git…` | упал |
| A11 | `panel.rs` | выбор ядра в окне Project не применяется | `ru4_pl9_a_node_of_the_project_selected…` | упал |
| S1 | `menu.rs` | линия меню — не `separator` | `ru9_every_scenario_ends_as_its_golden_text` (`r2-project-menu`) | упал (эталон разошёлся) |
| B1 | `scripts/benchmark/r2.txt` | предел `cpu-p95` таблицы 0,001 мс | `scripts/benchmark.sh` | шаг упал: `BEYOND r2-table-100k cpu-p95 4.809 limit 0.001` |

Перенесённые без изменений тесты моделей `main` (`elements`, `table`, `form`, `load`) мутациями заново не проверялись: их код и утверждения те же, что в `main`, где они были проверены.

## 6. Прогоны

`WEBCYCLONE_TEST_RUST_TOOLCHAIN=…/rust-1.100.0-aarch64-apple-darwin CARGO_INCREMENTAL=0 caffeinate -i sh scripts/ci.sh` на коммите `e335b184`, 2026-12-22, рядом собирали другие станции: **все шаги прошли**.

| Шаг | Время |
| --- | --- |
| clippy, no warnings | 13 + 4 с |
| tests (`cargo nextest`: 1685 прошли, 8 пропущены — как у R0: им нужна сеть или настоящий сервер языка) | 275 с |
| модуль конвертера TypeScript, тесты документации | 88 + 9 с |
| dependency policy, third-party licenses | 26 + 31 с |
| модуль движка, модули на Rust, модули грамматик | 33 + 27 + 70 с |
| сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) | 2–26 с каждая |
| headless benchmark: R0 — кадров в движении 1, первый кадр 3,2 мс, p95 0,16–0,27 мс; R2 — дерево p95 1,39 / p99 3,10 мс, таблица p95 1,08 / p99 2,95 мс | 26 с |

Первый прогон того же дня упал на шаге clippy: лишний `use` в тесте приложения (`e335b184` его убрал). Отдельно: `cargo test` модулей и тестов станции — после каждого изменения; мутации — раздел 5.

## 7. Снимки

`docs/plans/stage-r/evidence/` (release, `--snap` без окна; материал — плоский оттенок):

| Файл | Что |
| --- | --- |
| `r2-project-light.png`, `r2-project-dark.png` | Окно Project проекта-образца: корень жирным с путём, папка и файлы со значками эталона, кнопки заголовка, «—» |
| `r2-project-menu-light.png`, `r2-project-menu-dark.png` | Меню правой кнопки на файле: группы с линиями, клавиши справа, поверх всего окна |
| `r2-kinds-light.png`, `r2-kinds-dark.png` | Окна плагина-образца: дерево (совпадение поиска, «busy», флажок, деталь), форма (обязательное поле, число, флажок, выбор, кнопка неактивна), таблица (числа справа, флажки) |
| `r2-git-light.png`, `r2-git-dark.png` | Окно Git на репозитории самого проекта: вкладки Log и Console, ветки, коммиты с меткой ветки и датой «Today» |
| `r2-tree-100k.png` | Дерево на 100 тысяч узлов после прокрутки колесом |

## 8. Что не сделано и что не проверено

- **Окно Git — каркас:** нет фильтров «Text or hash», пользователя, даты и путей (UI-26), меню строк коммитов и веток и их действий (UI-24), кнопок панели коммита, двойного нажатия на файл (дифф — следующий этап), графа ветвлений, аннотаций; клавиши — только вверх, вниз, Home, End в списке коммитов. Команды видов окна Git, кроме Clear консоли и Expand/Collapse All веток, отвечают «вид не открыт».
- **Окно Commit** (`git.commit-window`) и вкладка диффа (`git.diff`) — следующий этап: их окно говорит «This build has no view for the window».
- **Не проверено тестом:** ширина колонки перетаскиванием, клавиши Page Up/Down в таблице, клавиши меню (стрелки, Enter), меню корня под строками, паника вида в `poll`/`run`, «нет вида», «busy», выбор в форме из списка, отмена запроса страницы, ушедшей из вида.
- **Сохранение деревьев между запусками** (REL-3): `kept_trees`/`restore_tree` есть, но восстановления проектов на этапе R нет — никто их не зовёт.
- **Подсказки клавиш** на кнопках заголовка (`main` писал «Title (⌘X)»): нет — подсказка только название.
- **Шов с R1 по «—»:** кнопка ставит `s.tool_windows.focused` и запускает `ui.hide-active-tool-window`; R1 прячет `places.last()`, которое ведёт фокус внутри карточки места, — в нашем случае это то же окно (нажатие даёт окну фокус). У двух станций два «последних окна»: свести к одному — R6.
- **Слой для меню:** без `overlay_target` в корне окна Rune кладёт меню в корневой слой и пишет диагностику (вопрос 4).
- **Настоящее окно** (материал, меню и вкладки системы, IME, перетаскивание) — у окон инструментов своих проверок только для окна не требуется; IME вида терминала — у R5 и R6.

## 9. Вопросы владельцу

1. **Окно Git на этапе R.** План («Что входит и что нет») относит журнал и ветки как нативные виды к следующему этапу, «Швы» дают R2 окно Git. Сделан каркас на настоящем репозитории (журнал, ветки, коммит, консоль) без фильтров и действий. Варианты: (а) оставить каркас, остальное — следующим этапом (рекомендую); (б) довести до паритета с `main` отдельной станцией этапа R; (в) убрать окно Git из этапа R.
2. **Проверка нативных видов по манифесту при старте.** В переходной ветке у `git.commit-window`, `git.diff` и `terminal.window` (до R5) фабрик нет, и проверка `main` показывала бы карточку ошибки при каждом запуске. Варианты: (а) включить у R6 после слияния R5, когда отсутствие останется только у видов следующего этапа, и до него исключить их по списку (рекомендую); (б) не включать до следующего этапа; (в) включить сейчас.
3. **Тесты плагинов без окна** (`builtin/project_tree`, `builtin/project`, `builtin/git/*` — около 220): их каркас в `main` на GPUI. Варианты: (а) перенести их на `webcyclone_ui::testing` — подъём ядра без окна там уже есть — отдельной работой следующего этапа (рекомендую); (б) перенести у R6; (в) оставить эталоном в `main`.
4. **Слой оверлеев в корне окна.** Одна строка `overlay_target` в `window::view` (файл R0) — меню окон инструментов (и другие всплывающие) лягут в объявленный слой, без диагностики Rune. Сделать у R6 (рекомендую) или оставить корневой слой по умолчанию.
