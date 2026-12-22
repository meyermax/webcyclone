# Этап R, станция R5 «Терминал»: модель без GPUI, вид на сетке Rune, нативный вид через шов R2 (RU-7)

Дата: 2026-12-22. Ветка `r5-terminal`, worktree `webcyclone.worktrees/r5-terminal`, начата от `main`, влита `rune` (фундамент R0). Решение — `docs/decisions/0160-rune-terminal.md`.

## 1. Итог

- **Модель терминала** (pty ядра, разбор `alacritty_terminal`, сетка, история, второй экран, выделение, ссылки на пути) — та же, что в `main`, без правок и без GPUI; её тесты на месте. Новое — **сравнение с `main` на одних и тех же байтах**: девять наборов байтов, эталоны которых написаны исходниками модели `main`, собранными отдельно (раздел 4).
- **Вид на Rune** вместо вида на gpui-kit (`crates/builtin/terminal/src/views`): вкладки с оболочкой человека, экран — сетка Rune `terminal-grid` (подошла: строки, закреплённые широкие ячейки, заливки, каретка доступности), цвета ролей `terminal-*`/`ansi-*` темы, курсор и его мигание, выделение, история и колесо, мышь программы, клавиши xterm, IME, ссылки с Cmd (путь — командой редактора `editor.open-file`, шов R3), буфер обмена через ядро, вопрос перед закрытием вкладки с программой, недоверенный проект, отметка `leaving`, REL-1. Зависимость плагина от gpui-kit заменена зависимостью от Rune (строка в `ALLOWED_TO_PLUGINS`).
- **Подключение** — нативный вид через шов R2: по сообщению станции R2 (`r2-tool-windows`, коммиты `9f958b07`, `16e252f8`) вид берёт звонок окна `NativeView::connect`, отдаёт фокус экрану `focus_key`, получает метод ввода `NativeView::ime`. Метод `ime` добавлен в `view-api` **одним текстом в обеих ветках** (у R2 — с хостом `tool_windows::ime` и строкой `.on_ime(...)` в `window.rs`); `views.rs` и `lib.rs` `view-api` в этой ветке байт в байт равны файлам `16e252f8`, так что R6 сольёт их без конфликта. Свой первый вариант шва (`Wake` в `NativeViews`) станция убрала.
- **Проверка — headless:** тесты `main` терминала перенесены на `rune::Runtime` (20 тестов в `crates/app/tests/terminal`, 1 — `terminal_model`, 12 — в модулях вида плагина), текстовые эталоны дерева вида в обеих темах, мутации, число R5 в headless-бенчмарке, PNG обеих тем.
- До слияния с R2 программа `webcyclone` этой ветки показывает окно Terminal без вида (хоста нативных видов в ветке нет); сцены `r5-terminal`, `r5-terminal-dark` готовы показать его после слияния. Вид сам по себе виден примером `terminal_view` (снимки ниже).

## 2. Что сделано, по файлам

| Файл | Что |
| --- | --- |
| `crates/builtin/terminal/src/views/mod.rs` | Вид: `views()` — фабрика окна `terminal.window`; `TerminalView` (`NativeView`: `title`, `view`, `poll`, `run` — команды вида, `connect`, `focus_key`, `ime`); состояние на главном потоке (вкладки, размер, шрифт, палитра, курсор, выделение, ссылки, вопрос закрытия, уведомление, отказ); обработчики Rune без состояния окна (`on_key_any`, `on_drag_any`, `on_pointer_move_any`, `on_wheel_any`, `on_layout_any`, `on_focus_change_any`), каждый под `catch_unwind` (REL-1) |
| `views/grid.rs` | Метрики ячейки, шрифт, строки экрана как `GridRow` (текст, спаны, заливки, закреплённые ячейки, зачёркивание, перенос, блок курсора), хранение строк по ячейкам |
| `views/palette.rs` | Палитра из `Look` (sRGB), разрешение цвета ячейки с переопределениями программы, таблица ответов OSC |
| `views/keys.rs` | Клавиши Rune → байты xterm (те же, что в `main`), клавиши, которые IDE держит над терминалом, вставка, отчёты мыши |
| `views/tasks.rs` | `block_on`, потоки вида, ящик событий со звонком окна, ворота с пределом, вопрос с пределом |
| `views/texts.rs` | Тексты ресурсов плагина (`locales/en.toml`) и сообщения с аргументами |
| `crates/builtin/terminal/locales/en.toml` | Тексты окна, вкладок и `leaving` возвращены из `main` (R0 их убрал как неиспользуемые) |
| `crates/view_api/src/views.rs`, `lib.rs` | Файлы R2 (`16e252f8`): `connect`, `content_tabs`, `select_tab`, `element`, `focus_key`, `ime`, `take_requests` |
| `crates/ui/src/terminal/mod.rs` | Функции корня пусты (почему — в решении, раздел 3); сцены `r5-terminal`, `r5-terminal-dark`, `show(s, dark)` |
| `crates/app/tests/terminal/` | `host.rs` — хост вида, как окно через шов R2; `played.rs` — сыгранные оболочки `main`; `main.rs` — тесты |
| `crates/app/tests/terminal_model/main.rs` | Сравнение модели с `main`; эталоны `crates/app/tests/golden/r5-model-*.txt` |
| `crates/app/tests/golden/r5-terminal{,-dark}.txt` | Эталоны дерева доступности вида в обеих темах |
| `crates/app/examples/terminal_view.rs` | Вид на временном проекте с цветным выводом, для `--snap` |
| `crates/app/tests/policy/architecture.rs` | `("webcyclone-builtin-terminal", "rune")` в `ALLOWED_TO_PLUGINS` |
| `scripts/benchmark.sh` | Шаг числа R5 (короткая правка общего файла, разрешённая «Швами», раздел 6) |

## 3. Числа

| Число | Получено | Предел |
| --- | --- | --- |
| Вывод 10 000 цветных строк — до кадра с последней строкой (release, headless, Apple Silicon под нагрузкой соседних станций) | **6,4 мс**, 279 кадров по дороге | 1 с |
| Самый долгий кадр по дороге | **0,98 мс** | 16,7 мс |
| Пример `terminal_view`, 90 кадров в покое (debug) | 0 кадров в движении; CPU кадра p95 0,97 мс (светлая), 1,27 мс (тёмная) | — |
| Терминал без фокуса и вывода, 1,5 с | 0 пробуждений окна | 0 |
| С фокусом, 1,6 с | 3 пробуждения (мигание раз в 500 мс) | ⌊t/500⌋ − 1 … + 2 |

## 4. Сравнение с `main` на одних и тех же байтах

Тест `ru7_the_model_draws_the_screen_of_main_for_the_same_bytes` (`crates/app/tests/terminal_model`): наборы `colors` (16, 256 и 24 бита, жирный, курсив, подчёркивания, зачёркивание, инверсия, тусклый, скрытый), `cursor` (CUP, EL, ED, CR/LF, табуляция, BS), `wide` (CJK, комбинируемый знак, эмодзи), `wrap`, `scroll` (25 строк в 10, область прокрутки, IND/RI), `second-screen`, `title-and-links` (OSC 0/2, OSC 8, путь), `modes` (2004, DECCKM, мышь 1000/1006, скрытый курсор, DECSCUSR), `ten-thousand-lines`. Экран сессии 40×10 после байтов — текст, цвета и флаги ячеек прогонами, курсор и его форма, режимы, смещение и история, что модель сказала — сравнивается с `crates/app/tests/golden/r5-model-<набор>.txt`.

Эталоны написаны `main`: отдельный крейт в рабочей папке станции из `git show main:crates/builtin/terminal/src/{signal,limits,links,session}.rs` (main `a95c65d3`) с именем библиотеки `webcyclone_builtin_terminal` и `webcyclone-plugin-api` рабочей копии `main`, тот же файл теста, запуск с `WEBCYCLONE_BLESS=1` (toolchain 1.100.0). Ветка проходит его без единого различия. Повторить: собрать такой крейт снова и сравнить его эталоны с файлами ветки.

## 5. Тесты и мутации

Тесты станции (имя — прежнее требование и `ru7_`):

| Где | Тесты |
| --- | --- |
| `crates/builtin/terminal/src/views` (12) | `run1_ru7_keys_as_xterm_sends_them`, `run1_ru7_the_keys_the_ide_keeps`, `run1_a_bracketed_paste_cannot_end_its_bracket`, `run1_mouse_reports`, `run1_ru7_the_256_colors_of_xterm`, `run1_ui5_ru7_the_colors_of_the_theme_and_of_the_program`, `ru7_ui5_the_terminal_roles_of_the_theme`, `run1_ru7_the_grid_follows_the_size_of_the_panel`, `ru7_a_row_of_cells`, `ru7_ar4_unchanged_rows_are_kept`, `ar4_ru7_gates_and_limits`, `qa4_ru7_the_texts_of_the_resources` (+ 27 тестов модели и плагина `main` на месте) |
| `crates/app/tests/terminal` (20) | первая вкладка и клавиши; настройки без перезапуска; вкладки, заголовок программы, конец оболочки, последняя вкладка прячет окно; копирование и вставка в скобках; история и второй экран (Shift+PageUp, колесо); запуск другого плагина во вкладке (PL-12); путь в выводе, URL, адрес OSC 8, файл вне проекта; IME; Clear; вопрос перед закрытием; недоверенный проект ждёт человека; человек показывает окно недоверенного проекта; закрытая вкладка читает конец программы; OSC 52 только по настройке; вставка, которую программа не взяла; тишина и отметка `leaving`; настоящая оболочка `/bin/sh`; дерево в обеих темах; 10 000 строк до кадра; сцены окна |
| `crates/app/tests/terminal_model` (1) | сравнение с `main` |

Мутации — скриптом: одна правка в одном месте, файл возвращён из копии с новым временем.

| № | Мутация | Тест | Итог |
| --- | --- | --- | --- |
| M1 | Shift+Tab шлёт `\t` вместо `CSI Z` (`keys.rs`) | `run1_ru7_keys_as_xterm_sends_them` | упал |
| M2 | вид берёт и клавиши, которые держит IDE (`is_kept_by_the_ide` всегда «нет») | `run1_ru7_the_keys_the_ide_keeps`; `run1_ru7_the_first_tab_…` | упали оба |
| M3 | жирный не делает именованный цвет ярким (`palette.rs`) | `run1_ui5_ru7_the_colors_of_the_theme_and_of_the_program` | **выжила** в первом прогоне: у стандартного вида red и bright red одного цвета. Тест взял палитру из 16 разных цветов — упал |
| M4 | символ под блоком курсора — не цветом фона (`grid.rs`) | `ru7_a_row_of_cells` | упал |
| M5 | строки не берутся из хранимых по ячейкам | `ru7_ar4_unchanged_rows_are_kept` | упал |
| M6 | широкий символ закрепляется только по диапазонам строки (`wide ||` убрано) | `ru7_a_row_of_cells` | **выжила**: широкие символы вне диапазонов строки, условие лишнее — убрано из кода |
| M7 | ключ текста без таблицы (`tab.local` → `local`) | `qa4_ru7_the_texts_of_the_resources` | упал |
| M8 | закрытые ворота не кончают ожидание (`tasks.rs`) | `ar4_ru7_gates_and_limits` | завис, снят вручную — не прошёл |
| M9 | копия экрана всегда со скрытым курсором (`session.rs`, модель) | `ru7_the_model_draws_the_screen_of_main_for_the_same_bytes` | упал |
| M10 | колесо крутит историю в обратную сторону | `run1_ru7_the_scrollback_and_the_second_screen` | упал |
| M11 | путь под указателем не проверяется у ядра (нет подчёркивания) | `run3_ru7_a_path_in_the_output_…` | упал |
| M12 | `editor.open-file` без строки | `run3_ru7_a_path_in_the_output_…` | упал |
| M13 | составленное методом ввода не уходит программе | `run1_ru7_the_input_method_composes_…` | упал |
| M14 | поток мигания не смотрит фокус после паузы | `ar4_run1_ru7_a_terminal_nobody_uses_wakes_nothing_…` | **выжила**: без фокуса поток ждёт у ворот фокуса и до этой проверки не доходит, а мигание без фокуса вид не рисует — проверка лишняя, убрана из кода |
| M15 | вкладка с программой не спрашивает перед закрытием | `run1_ru7_a_tab_with_a_running_program_asks_…` | упал |
| M16 | недоверенный проект запускает оболочку сам | `sec2_ru7_the_terminal_of_an_untrusted_project_waits_…` | упал |
| M17 | OSC 52 пишет буфер без настройки | `sec5_ru7_programs_write_the_clipboard_…` | упал |
| M18 | отказ ядра во вставке не сказан | `run1_ru7_a_paste_the_program_does_not_take_is_said` | упал |
| M19 | заголовок программы (OSC 0) не становится названием вкладки | `run1_rel1_ru7_tabs_and_a_shell_that_ended` | упал |
| M20 | новый размер панели не доходит до pty ядра | `run1_ru7_the_first_tab_…` | упал |

Не покрыто детерминированным тестом: Cmd+щелчок, пока модель занята разбором, открывает ссылку, над которой был указатель (`Tab::pointed`; без этого щелчок в такой миг терялся, как в `main`, — так тест `run3` падал под нагрузкой). Занятость модели в тесте не воспроизвести без хрупкой гонки.

## 6. Снимки

Без окна (`terminal_view --scene <тема> --realtime --at 1.5 --snap …`, пример этой ветки; свидетельства, не эталон):

- `docs/plans/stage-r/evidence/r5-terminal-light.png`, `r5-terminal-dark.png` — вкладка «Local», вывод `ls` и `cargo test` в цветах ANSI темы, фоны 8 цветов, яркие, курсив, подчёркивание, зачёркивание, инверсия, цвет 208 и полный цвет, `日本語` и эмодзи закреплёнными ячейками, курсор без фокуса пустым блоком. На светлой теме «white» (ярко-белый `ansi-bright-white` темы) не виден на белом — так его даёт тема, как в `main`.

## 7. Прогоны

| Прогон | Итог |
| --- | --- |
| `CARGO_INCREMENTAL=0 sh scripts/ci.sh`, первый, на `dd09739d` | упал на шаге «tests»: текстовая политика AR-3 (`ar3_the_plugin_search_reads_the_disk_only_through_the_core`) нашла `.add(` в `views.add(WINDOW, …)` — запись по методу `add`. Исправлено вызовом функции `NativeViews::add(&mut views, …)`, как в `main` (`d44ca668`) |
| `CARGO_INCREMENTAL=0 sh scripts/ci.sh`, второй, на `d44ca668` | **все шаги прошли** (EXIT 0): format, clippy, no warnings, tests — 1646 тестов, 1646 прошли, 8 пропущены (nextest, 140 с), документация, `cargo deny`, лицензии, модули конвертера, движка, Rust и грамматик, AR-1 без каждого из восьми встроенных плагинов и без всех (сборка и clippy), headless-бенчмарк: R0 — покой 0 кадров в движении, первый кадр 2,63 мс, CPU p95 0,142 / 0,109 мс; **R5 — 10 000 строк до кадра 7,1 мс, 282 кадра, самый долгий 0,78 мс** |
| `cargo test -p webcyclone-app --test terminal` ×3 и `cargo nextest run … --test terminal --test terminal_model` ×2 после правок нестабильных мест | 20/20 и 21/21 каждый раз |
| `cargo test --release … ar4_ru7_ten_thousand_lines_reach_the_frame` | 10 000 строк до кадра 6,4 мс, самый долгий кадр 0,98 мс |

Машина всё время была под нагрузкой соседних станций (load average 35–95). Под ней нашлись и исправлены две гонки тестов: оболочка запускается на потоке вида — тест ждёт её приглашения, прежде чем «говорить» за неё; запуск другого плагина — тест ждёт его процесс, а не только вкладку. И одна в продукте: Cmd+щелчок в миг, когда модель занята разбором, терял ссылку (`main` так же) — теперь открывает ссылку под указателем.

## 8. Тесты `main` поверхности: что перенесено и что нет

| Тест `main` | Здесь |
| --- | --- |
| `terminal.rs`: `run1_the_first_tab_runs_the_shell_and_the_shell_gets_the_keys` | перенесён; клавиши IDE проверены тем, что доходят до окна (раскладка и двойной Shift — R4) |
| `run1_the_settings_of_the_terminal_work_without_a_restart`, `run1_rel1_tabs_and_a_shell_that_ended`, `run1_copy_and_a_bracketed_paste`, `run1_the_scrollback_and_the_second_screen`, `run3_a_path_in_the_output_opens_the_file_at_its_place`, `run1_the_input_method_composes_and_the_shell_gets_what_it_made`, `run1_rel1_the_real_shell_of_the_user` | перенесены; команды вида — командами ядра (`terminal.new-tab`…), а не их клавишами: клавиши команд — раскладка окна (R4) |
| `pl12_sec2_a_run_of_another_plugin_has_a_tab_of_its_own` | перенесён без первой части (недоверенный проект: ядро отказывает и говорит карточкой) — это служба `terminals` ядра (её тесты в `crates/core`) и карточки R1 |
| `terminal_keys.rs`: `ui1_run1_cmd_k_in_the_terminal_clears_it_and_commits_nothing` | Clear перенесён (`ui1_run1_ru7_clear_…`); Cmd+K как клавиша и окно Commit — R4 и следующий этап |
| `terminal_safety.rs`: `sec5_programs_write_the_clipboard…`, `run1_a_tab_with_a_running_program_asks…`, `sec2_a_restored_terminal_of_an_untrusted_project_waits…`, `sec2_the_user_shows_the_terminal_of_an_untrusted_project`, `rel1_a_closed_tab_reads_the_end_of_its_program`, `sec5_the_address_of_a_link_is_shown_under_the_screen`, `run1_a_paste_the_program_does_not_take_is_said`, `ar4_run1_a_terminal_nobody_uses_wakes_nothing…` | перенесены |
| `sec2_a_restored_terminal_of_a_trusted_project_starts` | покрыт: доверенный проект открывает вид с оболочкой (все тесты с `open`) |
| `rel1_cmd_over_a_cell_of_a_size_the_model_did_not_make_yet` | не перенесён: граница проверяется в модели (`Session::link_at`), гонка размера вида и модели в Rune — та же, что в `main`; отдельного теста вида нет |
| `ar4_the_frame_does_not_reflow_the_scrollback` | не перенесён: мерил кадр GPUI во время перекладки истории; перекладка — задача разбора (модель `main`), кадр не ждёт модель (`try_lock`) — то же; число R5 мерит кадры при выводе |
| `ar4_rel1_the_output_cannot_make_the_frame_or_the_memory_grow_without_end` | частично: пределы вывода — тесты модели (`limits`); кэш глифов GPUI (`GLYPH_CACHE`) у Rune не нужен — строки формирует и хранит Rune |
| `terminal_real.rs` (`ag18_run1_a_program_by_its_name…`, `pl12_run1_a_real_run_ends_by_stop_and_by_ctrl_c`, `run1_run3_acceptance_…`) | не перенесены: настоящие программы через оболочку человека — служба процессов и `terminals` ядра (их тесты в `crates/core`); путь вида тот же, что с сыгранными оболочками; настоящая оболочка — `run1_rel1_ru7_the_real_shell_of_the_user` |
| `played_shells.rs` | перенесён (`crates/app/tests/terminal/played.rs`) |
| `agent.rs` (AG-18) | не перенесён: Claude Code во вкладке — плагин `agent`, его карточки (R1), API управления (следующий этап); запуск во вкладке — тот же путь `terminals.run`, что PL-12 (перенесён) |
| Тесты `crates/builtin/terminal/src/views` `main` (сетка, палитра, клавиши) | перенесены в новые модули |

## 9. Что не сделано и что не проверено

- **Хост вида в окне — R2**, его слияние — R6. До слияния программа ветки не показывает вид; сцены `r5-terminal`/`r5-terminal-dark` после слияния — первая проверка вида в программе (`--scene r5-terminal --realtime --at 2 --snap …`).
- **Сквозной сценарий `--script` терминала не добавлен**: в программе ветки нет вида (нет хоста R2), а с хостом сценарий играл бы настоящую оболочку человека с её приглашением и временем — дерево в конце менялось бы от прогона к прогону. Сквозные проверки поверхности — тесты на `Runtime` с сыгранными оболочками (раздел 5). Для R6: детерминированный сценарий возможен с оболочкой, заданной настройками проекта-образца (`terminal.shell-path` на скрипт с постоянным выводом).
- **Клавиши команд вида** (Cmd+T, Cmd+W, Cmd+}, Cmd+C, Cmd+V, Cmd+K) — раскладка окна R4 с контекстом `terminal`, который R2 кладёт в `tool_windows::context_keys`: в этой ветке проверено только, что вид их не берёт и они доходят до окна.
- **Отчёты мыши средней и правой кнопок** программе с мышью (`main` их слал): не сделаны — у Rune обработчики этих кнопок (`on_button`, `on_secondary_press_local`) без типа состояния окна есть только в стёртой форме с типом `S`; вид его не знает. Левая кнопка, движение и колесо — сделаны.
- **Буфер обмена** проверен через службу ядра и хост тестов; ответ окна (R1) — заглушка R0 (чтение даёт пусто) до слияния с R1.
- **В настоящем окне не проверено** (headless не показывает): методы ввода macOS (мёртвые клавиши ⌥E, японский, эмодзи), Option как Alt (`ime_option_as_alt`), фокус и мигание при смене активного окна, перетаскивание файла из Finder в терминал. Снимков `screencapture` нет: без хоста R2 в ветке вида в окне нет — короткий список для R6 выше.

## 10. Вопросы владельцу

1. **Rune:** нет обработчика нажатия для вида, который не знает типа состояния окна (`TxHandler::new::<S>`; стёртая форма `TxHandler(PressFn)` принимает `States`, которых `rune` не экспортирует). Кнопки вкладок сделаны через `on_drag_any` (щелчок — отжатие внутри элемента): мышью работают, но действие доступности «нажать» до них не доходит; то же мешает отчётам средней и правой кнопок. Завести issue в Rune (стёртый конструктор без `S`) — или виду плагина знать тип состояния окна?
2. Тусклый цвет (SGR 2) — ⅔ светлоты, как в `main`: на светлой теме тусклый текст темнее обычного, а не бледнее. Оставить как в `main` или бледнить к фону?
3. Руководство по контракту (`crates/plugin_api/GUIDE.md`, вопрос 3 R0): нативные виды на Rune теперь есть у R2 и R5 — переписать раздел о них у R6 или в следующем этапе?
