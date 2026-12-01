# Этап 3, шаг 9: терминал

Дата: 2026-12-01. Станция «Терминал», ветка `s3-terminal`. Требования: RUN-1, RUN-3, AR-1, AR-3, AR-4, SEC-2, REL-1, UI-2, QA-3, QA-4. Причины решений — `docs/decisions/0055-terminal.md`.

## Правка контракта

**Нет.** WIT 0.3.0 и `generated.rs` не менялись. Вне WIT: ядру добавлен код ошибки `terminals.unknown-run` (`core::ErrorCode`, строка `ALL: [Self; 91]` → `92` — место возможного конфликта со станциями, которые тоже добавят коды); справочник (`GUIDE.md`) и журнал (`CHANGELOG.md`) говорят, что стороны ядра `processes.terminal` и `terminals` готовы.

## Что сделано

1. **Режим терминала службы `processes`** (`crates/core/src/processes/terminal.rs`, `child.rs`): `terminal`, `resize`, `foreground` по наброску пробы — `pty-process =0.5.4`, безопасный `rustix` (признак `termios`), `sysinfo =0.40.4` (имя и каталог процесса на macOS). Свой сеанс и управляющий терминал; оба вывода — `standard`; `close-input` — Ctrl+D; конец — SIGHUP группам **всего сеанса**, через 500 мс (при выходе приложения — 30 мс) SIGKILL; программа не снимается, пока её группы не получили сигналы; ошибки старта — `processes.cannot-start` из `start`; окружение терминала (`TERM`, `COLORTERM`, чужие переменные, `LANG`); Windows — понятный отказ.
2. **Служба `terminals`** (`crates/core/src/terminals.rs`, `Calls::terminal_run/terminal_stop`): доверие до поставщика, `terminals.no-provider`, номера запусков, `wait`, `stop`, `ended` только от своего поставщика, конец запусков снятого поставщика; подключена в `application.rs` и в `TestHost`.
3. **Плагин `crates/builtin/terminal`** (признак `builtin-terminal`, в `WITH_VIEWS`, строки `ALLOWED_TO_PLUGINS`): окно Terminal внизу, `native` с ключом `terminal`; `alacritty_terminal =0.26.0` без признаков по умолчанию.
4. **Вид**: кэш глифов в одном слое; кадр не ждёт модель (`try_lock`, копия от задачи разбора); цвета — роли `terminal-*`/`ansi-*`; курсор (блок, черта, подчёркивание, пустой без фокуса, мигание); выделение мышью (простое, слово, строка, прямоугольник с Alt); прокрутка назад колесом и Shift+Page Up/Down/Home/End; второй экран; режимы мыши программ (SGR, X10); скобочная вставка; размер за панелью; заголовок вкладки от программы (OSC 0/2); шрифт — моноширинный шрифт редактора (одно место `views::font`); роли доступности `TabList`, `Tab`, `Terminal`.
5. **Вкладки**: новая, закрыть, следующая, предыдущая — команды реестра с условием `terminal`; первая при первом показе; закончившаяся оболочка — «Process finished with exit code N», вкладка остаётся; закрытие вкладки, окна проекта и приложения завершает процессы; закрытие последней прячет окно, следующий показ открывает оболочку. Запуски других плагинов — свои вкладки с кодом в конце.
6. **Оболочка**: `$SHELL` (без него `/bin/zsh`) как оболочка входа (`-zsh`), каталог — корень проекта, без `/usr/bin/login`; работает и в недоверенном проекте. Одно место — `shell::command`.
7. **Клавиши**: xterm с режимами приложения; текст любой раскладки; Option на macOS — символы раскладки, Alt на Linux/Windows — Meta; Cmd+C/V/T/W, Cmd+Shift+]/[ — команды терминала; набор «что IDE оставляет себе» — таблица `KEPT_BY_THE_IDE` (Alt+F12, Shift+Escape, Ctrl+Tab, Ctrl+Shift+Tab); составной ввод — `EntityInputHandler` вида, без правки форка.
8. **RUN-3**: OSC 8, URL, пути с позицией (`:12:5`, `(12,5)`, `, line 12`, ESLint); каталоги — передний план при выводе строки, оболочка, корень; существование — `project.read-directory` с пределом 2 с, подчёркивание после ответа; файл проекта — `editor.open-file` на строке и столбце; `http`/`https`/`mailto` — `system.open-url`; файл вне проекта — не ссылка (одно место `links::in_project`).
9. **Тесты приложения**: подставные оболочки (`played_shells.rs`), место `Place::Terminal` сценарного теста и правило «в терминале IDE получает только свои клавиши», 31 группа `ways!` (после слияния с git — 213 пар места и действия).
10. **Документы**: `0055`, справочник, журнал, семь строк backlog; программа замеров и снимков `crates/app/examples/terminal`.

## Требование или пункт задания → чем проверено

Команды — из корня ветки; `cargo nextest run -p <пакет> <фильтр>`. Тесты приложения — `crates/app/tests/application/terminal.rs` (`application terminal::…`), подставные оболочки — `played_shells.rs`.

| Что | Чем проверено | Результат |
| --- | --- | --- |
| П.1, RUN-1. Псевдотерминал размера, все три потока — терминал, `TERM`/`COLORTERM`, ошибка — в `standard`, `resize` → `stty size`, конец с кодом, после конца `foreground` — `none`, `resize` — `processes.not-running` | `core processes::tests_terminal::run1_a_shell_runs_in_a_pseudoterminal_of_its_size` (`/bin/sh`) | Проходит |
| П.1, RUN-3. Группа переднего плана: программа (`sleep`), не лидер, её каталог после `cd sub/dir`; Ctrl+C снимает задание, оболочка снова лидер | `core …::run1_run3_the_group_in_the_foreground_its_program_and_its_directory` | Проходит |
| П.1, П.6. Оболочка входа `-zsh` (`[[ -o login ]]`), `HISTFILE` — во временном каталоге | `core …::run1_a_login_shell_gets_its_dash` (`/bin/zsh`, `HOME`/`ZDOTDIR` теста) | Проходит |
| П.1. `close-input` — Ctrl+D | `core …::run1_the_end_of_the_input_of_a_terminal_is_ctrl_d` | Проходит |
| П.1. Ошибки старта: `exec` отказан, нет программы (путь и имя), нет каталога — `processes.cannot-start` из `start`, процессов нет | `core …::ag6_a_terminal_that_cannot_start_says_why` | Проходит |
| П.1, SEC-2. Программа проекта не стартует в недоверенном проекте, оболочка — стартует | `core …::sec2_a_terminal_does_not_run_a_program_of_a_project_that_is_not_trusted` | Проходит |
| П.1, REL-1. `kill`, снятый вклад, выход приложения: оболочка с `trap '' HUP TERM`, фоновое задание (своя группа) и задание переднего плана исчезают; время — до 1,5 с (выход — до 1 с) | `core …::rel1_a_shell_that_ignores_the_hang_up_and_its_children_do_not_outlive_the_end` | Проходит (до правки «группы всего сеанса» падал: `kill: 82616 outlived the terminal`) |
| П.1, REL-1. Оболочка ушла от SIGHUP, её ребёнок с игнорируемым HUP — уходит с ней быстрее 500 мс | `core …::rel1_a_child_that_ignores_the_hang_up_goes_with_its_shell` | Проходит |
| П.1, REL-1. Упавшая оболочка (`kill -SEGV $$`) — конец без кода, служба работает дальше | `core …::rel1_a_shell_that_crashes_ends_without_a_code` | Проходит |
| П.1, AR-4. 1 МиБ в программу, которая не читает, — `write` не ждёт (< 500 мс на 1024 вызова), `kill` её завершает | `core …::ar4_typing_into_a_program_that_does_not_read_does_not_wait` | Проходит |
| П.1. Процесс без псевдотерминала — `processes.not-a-terminal`; чужой номер — `not-running` | `core …::run1_only_a_process_with_a_terminal_has_a_size_and_a_foreground` | Проходит |
| П.1. Окружение: чужие переменные снимаются, `TERM`, `COLORTERM`, `LANG` в UTF-8, локаль плагина побеждает; разбор `AppleLocale` | `core processes::terminal::tests::run1_the_environment_of_a_terminal`, `run1_the_language_and_the_region_of_the_user` | Проходят |
| П.1. Windows — понятная ошибка | Код `cfg(not(unix))` в `child.rs` и `processes.rs` | **Не проверено**: цели Windows в наборе инструментов нет (rustup запрещён) |
| П.2. Доверие и нет поставщика; номер, `wait`, `stop`, `ended` только своего поставщика; неизвестный номер — `terminals.unknown-run`; снятый поставщик заканчивает запуски | `core terminals::tests::*` (3) | Проходят |
| П.2. На образцах `miniterm`/`mininpm`: недоверенный — `terminals.untrusted`, поставщик не спрошен; доверенный — `npm run test` в псевдотерминале; `ended` → `wait`; сборка без терминала — `terminals.no-provider` | `app plugin_api stage3_tests::run2_sec2_ar1_a_plugin_runs_a_program_in_the_terminal_through_the_core` | Проходит |
| П.2. Подключена в приложении; запуск плагина — своя вкладка «build», программа `npm run build` прямо в псевдотерминале, конец с кодом слышит плагин, `stop` — конец без кода, вкладка остаётся; в недоверенном — ничего | `application terminal::run2_sec2_a_run_of_another_plugin_has_a_tab_of_its_own` | Проходит |
| П.3, AR-1, AR-3. Признак `builtin-terminal`, `WITH_VIEWS`, строки `ALLOWED_TO_PLUGINS`, GPUI только в `views`, диск только через ядро, тексты в ресурсах | `app policy` (43 теста: `architecture`, `views`, `disk`, `strings`) | Проходят |
| П.3, AR-1. Сборки без плагина и без всех | `sh scripts/ci.sh`, шаги «build/clippy of the app without …» | См. «Проверка рабочего пространства» |
| П.4, AR-4. Кадр не ждёт модель: занята — нет новой копии, просьба задаче разбора; изменение — после её части | `terminal session::tests::ar4_the_frame_and_the_changes_never_wait_for_the_model` | Проходит |
| П.4. Вывод → экран, ответы программе (DA) сразу, заголовок OSC, конец | `terminal session::tests::run1_the_output_is_parsed_into_the_screen_and_the_end_is_told` | Проходит |
| П.4. Выделение словом, копирование, прокрутка назад и к низу | `terminal session::tests::run1_a_selection_is_copied_and_the_scrollback_scrolls` | Проходит |
| П.4. Прокрутка назад Shift+Page Up / Shift+End, второй экран (`?1049h/l`) | `application terminal::run1_the_scrollback_and_the_second_screen` | Проходит |
| П.4, UI-5. Цвета: 256 xterm, роли темы в обеих темах, яркий при жирном, полный цвет, OSC-переопределения | `terminal views::palette::tests::*` (2) | Проходят |
| П.4. Сетка по месту панели | `terminal views::grid::tests::run1_the_grid_follows_the_size_of_the_panel`; размер оболочки = сетка панели (`144×8` в окне теста) — `application terminal::run1_the_first_tab_…` | Проходят |
| П.5. Первая вкладка при первом показе; Cmd+T, Cmd+Shift+[ / ] по кругу, конец оболочки с кодом 3 — вкладка остаётся и не берёт клавиш, Cmd+W ×3 прячет окно, Alt+F12 — новая оболочка | `application terminal::run1_rel1_tabs_and_a_shell_that_ended` | Проходит |
| П.5. Каждое действие меняет состояние в каждом месте; место `Place::Terminal`; палитра, клавиши пользователя и по умолчанию | `application scenario::ui4_different_actions_are_seen_to_do_different_things`, `ui1_ui4_every_action_runs_…_1…31`, `ui1_ui4_every_action_has_a_title_of_its_own_…` | Проходят (до и после слияния с `main`) |
| П.5. Закрытие вкладки и проекта завершает процессы (настоящая оболочка) | `application terminal::run1_rel1_the_real_shell_of_the_user` (`running_count` → 1 после Cmd+W, → 0 после Close Project) | Проходит |
| П.6. `$SHELL` как оболочка входа, корень проекта; работает в недоверенном проекте | `terminal shell::tests::run1_a_tab_runs_the_login_shell_of_the_user`; `application terminal::run1_the_first_tab_…` (`argv0`), `run1_rel1_the_real_shell_of_the_user` (недоверенный проект, `echo $((6*7))` → 42, `pwd -P` — корень) | Проходят |
| П.7. Байты xterm: Enter, Ctrl, Alt, стрелки с модификаторами, F-клавиши, режим курсора приложения; скобочная вставка без выхода из скобок; отчёты мыши SGR и X10 | `terminal views::keys::tests::*` (3) | Проходят |
| П.7. Оболочке — текст кириллицей, Ctrl+M, Escape, стрелки, F12, Ctrl+←; IDE — Shift+Escape, Alt+F12 (оба направления), двойной Shift | `application terminal::run1_the_first_tab_runs_the_shell_and_the_shell_gets_the_keys` | Проходит |
| П.7. Набор «что IDE оставляет себе» — одна таблица привязок с контекстом `terminal` | `terminal tests::run1_the_keys_the_ide_keeps_are_bindings_in_the_context_of_the_terminal` | Проходит |
| П.7. Cmd+C / Cmd+V с буфером платформы теста; скобочная вставка | `application terminal::run1_copy_and_a_bracketed_paste` | Проходит |
| П.7. Составной ввод: составляемое у курсора, готовое — оболочке, окно кандидатов у курсора | `application terminal::run1_the_input_method_composes_and_the_shell_gets_what_it_made` | Проходит; **с настоящим методом ввода не проверено** |
| П.7. Набранное до старта процесса не теряется | `terminal session::tests::run1_typing_before_the_start_reaches_the_program`; находка теста с настоящей оболочкой | Проходят |
| П.8, RUN-3. Форматы tsc, jest/node, Python, ESLint, URL, `mailto`, OSC 8 `file://`, не пути (версии, `node:`) | `terminal links::tests::*` (5) | Проходят |
| П.8. Каталоги: строки, оболочки, корня; вне проекта — не ссылка; строка и столбец с нуля | `terminal links::tests::run3_only_a_file_of_the_project_is_a_link`, `session::tests::run3_a_link_knows_the_directory_its_line_was_written_in` | Проходят |
| П.8. Подчёркивание пути — после ответа ядра, Cmd+щелчок — файл на строке 2, столбце 5 (смещение 11), `/etc/hosts` — не ссылка, URL — сразу | `application terminal::run3_a_path_in_the_output_opens_the_file_at_its_place` | Проходит |
| П.8. `system.open-url` по ссылке | Код (`open_link_at`); служба проверена шагом 2 (`stage3_tests::run3_a_link_of_the_terminal_opens_with_the_system`) | В приложении **не проверено**: настоящая служба открыла бы браузер |
| П.9, AR-4. Замеры | `cargo run --release -p webcyclone-app --example terminal -- measure <каталог>` | Раздел «Скорость» |
| П.10, QA-4. Строки в ресурсах; роли `TabList`, `Tab`, `Terminal`, подписи | `app policy strings::*`; код вида | Проходят; роли — по коду, чтение VoiceOver **не проверено** |
| П.10. Снимки обеих тем | `cargo run --release -p webcyclone-app --example terminal -- picture <каталог> <файл>` | `docs/plans/stage-3/evidence/step-9-terminal-light.png`, `…-dark.png` (кадр рендерера, раздел «Снимки») |
| Каждый новый тест падает, когда код сломан | Мутации | Раздел «Мутации» |

## Скорость (AR-4)

Изнутри процесса, программой `crates/app/examples/terminal` (`measure`): приложение запускается как в тестах (`start`), окно **не активно** и, вероятно, закрыто другими окнами — фокус у владельца не забирается. Кадры рисуются вызовом `Window::draw` изнутри, не экраном. Окно 1440×932 точек, Retina; загрузка машины — 17–62 (соседние станции). Числа — мс, p50 / p99 / максимум.

**Кадр сетки** (`measure3`, загрузка 45–49; каждый кадр — новый экран, у каждой клетки свой полный цвет, как в пробе):

| Сетка | Шрифт | `Window::draw` всего окна (редактор и терминал) | Сетка: копия и подготовка | Сетка: рисование |
| --- | --- | --- | --- | --- |
| 207×52 (≈200×50) | 9 | 4,67 / 5,30 / 5,43 | 1,65 / 1,88 / 1,93 | 1,69 / 1,75 / 1,78 |
| 339×82 (≈27,8 тыс. клеток, как 300×100 у пробы — 30 тыс.) | 5,5 | 10,23 / 11,16 / 11,82 | 3,76 / 4,16 / 4,31 | 4,40 / 4,69 / 5,55 |

Сетка сама — 3,6 мс на 10,8 тыс. клеток и 8,9 мс (p99) на 27,8 тыс.: на уровне пробы (300×100 — p99 7,29 мс всего окна при загрузке 53–56). Запаса до кадра 120 Гц (8,3 мс) у худшего случая (весь экран большого шрифта 5,5 в разных цветах каждый кадр) **нет** — риск, названный пробой, остаётся; обычный вывод (слова, одинаковые цвета) дешевле. Строка backlog.

**Набор в редакторе при потоке** (мера шага 5 этапа 2: ожидание главного потока + обработка + `Window::draw`; 250 нажатий через 30–50 мс; обработка — текст, который система отдаёт редактору, `replace_text_in_range`; файл TypeScript 5000 строк; поток — запуск `terminals.run` без оболочки):

| Поток | Прогон 2 (до ограничения пробуждений), загрузка | Прогон 3 (после), загрузка |
| --- | --- | --- |
| Нет | 3,58 / 7,48 / 18,3 (27) | 3,84 / 6,75 / 18,1 (59) |
| `yes`, вкладка на экране | 5,73 / 18,5 / 48,2 (22) | 6,19 / **4589** / **13 688** (52) |
| `yes`, окно терминала спрятано | 10,3 / 378 / 1342 (19) | 11,0 / 179 / 271 (42) |
| `cat` 100 МБ | 42,9 / **10 118** / **18 441** (62) | 8,0 / 651 / 950 (38) |

**Вывод: эти числа не годятся как замер AR-4, и причина простоев не установлена.** Длинные простои — и там, где вид терминала не рисуется (окно спрятано), и в обработке нажатия редактором (до 1,3 с), которая с терминалом не делит ни одного замка; главный поток не начинал работу до 4,8 с. Код вида не ждёт модель (тест `ar4_the_frame_and_the_changes_never_wait_for_the_model`, мутация 13). Похоже на неактивное приложение под загрузкой (App Nap, кадры GPUI окна, которое система не показывает), но это **не проверено**. Замер, которому нужно окно с фокусом, по правилам этапа не делал: **его повторяет шаг 11** на свободной машине с активным окном; если простои останутся — это вопрос к устройству разбора (задача фонового исполнителя GPUI вместо своей нити пробы, `0055`, раздел 3). Что сделано по ходу: вид будится потоком не чаще раза в 8 мс, последняя часть — сразу (было — после каждой части, до ~1600 раз в секунду).

**Отставание копии экрана при сплошном потоке**: кадры, которые застали модель занятой и нарисовали прошлую копию, — 1 из 250 (`yes`, возраст 359 и 363 мс в двух прогонах), 1 из 76–225 (`cat`, 67 мс; в прогоне 2 при загрузке 62 — 6,2 с, тот же случай простоя). Проба: до 142–209 мс.

## Мутации

Скрипт меняет строку продукта во временной копии, прогоняет названный тест (`cargo nextest run`), возвращает файл из копии; после всех — `git status` тот же. **27 из 27 пойманы**, каждый тест падает с сообщением, что не так. В первом прогоне не пойманы 5: три теста были слабы и усилены (9 — ждал конца блокирующе и при поломке висел до предела nextest, теперь спрашивает результат и падает с сообщением; 15 — не было индексного цвета с жирным; 18 — после конца подставная оболочка уже убрана, «ничего не набрано» ничего не различало, теперь проверяется, что Escape уходит к привязкам), одна мутация не собиралась (23: убранная строка меняла длину массива — теперь меняется клавиша), одна проверялась на одной группе сценария вместо всех (26).

| № | Поломка | Тест | Сообщение |
| --- | --- | --- | --- |
| 0 | Нет `TERM` | `core run1_the_environment_of_a_terminal` | `left: None` |
| 1 | Конец — только группа оболочки и переднего плана | `core rel1_a_shell_that_ignores_the_hang_up_…` | `kill: 20116 outlived the terminal` |
| 2 | Сигнал группам останавливается на первом отказе | `core rel1_a_child_that_ignores_the_hang_up_…` | `kill: 24108 outlived the terminal` |
| 3 | Нет SIGKILL после того, как оболочка ушла от SIGHUP | то же | `kill: 27957 outlived the terminal` |
| 4 | `close-input` без Ctrl+D | `core run1_the_end_of_the_input_…` | `neither a result nor an error` |
| 5 | Столбцы вместо строк в размере | `core run1_a_shell_runs_in_a_pseudoterminal_…` | экран с `100 30` вместо `30 100` |
| 6 | `leader` всегда `false` | `core run1_run3_the_group_in_the_foreground_…` | `$ is not in the foreground` |
| 7 | `terminals.run` без проверки доверия | `core sec2_ar1_a_run_needs_…` | `unwrap_err()` на `Ok(1)` |
| 8 | `ended` от любого поставщика | `core run2_a_run_is_waited_for_and_stopped` | `unwrap_err()` на `Ok(())` |
| 9 | Запуски снятого поставщика не кончаются | `core rel1_the_runs_of_a_removed_provider_end` | `the run of a provider that is gone has ended without a code` |
| 10 | Файл вне проекта — ссылка | `terminal run3_only_a_file_of_the_project_is_a_link` | `"/tmp/src/a.ts"` в списке |
| 11 | Строка с 1 | то же | `line: Some(12)` |
| 12 | Набранное до старта теряется | `terminal run1_typing_before_the_start_…` | `left: []` |
| 13 | Кадр не просит копию у занятой модели | `terminal ar4_the_frame_and_the_changes_never_wait_…` | `snapshot_wanted` не поставлен |
| 14 | Нет режима курсора приложения | `terminal run1_keys_as_xterm_sends_them` | `[27, 91, 65]` |
| 15 | Жирный не делает индексный цвет ярким | `terminal run1_ui5_the_colors_…` | `bold makes color 1 of the table bright as well` |
| 16 | Клавиши IDE без контекста `terminal` | `terminal run1_the_keys_the_ide_keeps_…` | `terminal.toggle on alt-f12` |
| 17 | Вкладки не по кругу | `application terminal::run1_rel1_tabs_…` | `round` |
| 18 | Закончившаяся оболочка берёт клавиши | то же | `an ended shell took Escape` |
| 19 | Последняя вкладка не прячет окно | то же | `the last tab hides the window` |
| 20 | Вставка без скобок | `application terminal::run1_copy_and_a_bracketed_paste` | `without brackets, lines as Enter` |
| 21 | URL не подчёркивается | `application terminal::run3_…` | `left: None` |
| 22 | Нет столбца у `editor.open-file` | то же | `("src/main.ts", 7)` вместо `11` |
| 23 | Shift+Escape уходит оболочке | `application terminal::run1_the_first_tab_…` | `Shift+Escape hides the window` |
| 24 | Составленный текст теряется | `application terminal::run1_the_input_method_…` | `left: ""` |
| 25 | Процесс не получает размер при старте | `application terminal::run1_the_first_tab_…` | `80×24` вместо сетки панели |
| 26 | Сценарий жмёт в терминале клавиши, которые берёт оболочка | `application scenario::ui1_ui4_every_action_runs_…` (все группы) | `ctrl-alt-f1 of ui.find-action in Terminal` |

## Снимки

`docs/plans/stage-3/evidence/step-9-terminal-light.png` и `step-9-terminal-dark.png`: редактор, окно Terminal с двумя вкладками («Local», «Local (2)», «×», «+»), в оболочке — цвета (красный, зелёный, синий, жирный жёлтый, инверсия), строка ошибки `tsc` с подчёркнутым под указателем с Cmd путём `src/main.ts(2,5)`, ссылка, вывод `ls`, приглашение. Оболочка — ваша `zsh` с `HOME` и `ZDOTDIR` во временном каталоге (приглашение `%1~ %#`, без истории).

Это **кадры рендерера GPUI** (`Window::render_to_image`), а не снимки экрана по PID: окно неактивного приложения под другими окнами не получает кадров экрана, и `screencapture -l <окно по PID>` давал кадр сразу после открытия («Loading…», без терминала) — проверено, файлы удалены. Карточка «The TypeScript language server is not found» — проект снимка без сервера. Кнопка окна на полосе — буква «T»: значка терминала в `icons.wit` нет (вопрос 6).

## Что нужно следующим шагам

- **Шаг 10 (npm)**: `host.terminals.run(title, command)` → номер; `wait(run)` — конец с кодом или `None`; `stop(run)`; в недоверенном проекте — `terminals.untrusted`. Запуск идёт **прямо** в псевдотерминале вкладки, не через оболочку пользователя: `PATH` приложения из Dock — системный (вопрос 8 `0050` открыт; если владелец выберет «через оболочку входа», это поведение поставщика: в `views::TerminalWindow::take_requests` обернуть команду в `shell -l -c`).
- **Шаг 11**: настройки шрифта (`views::font`), оболочки (`shell::program`/`shell::command`) и Option как Meta (`views::OPTION_AS_META`) — по одному месту; сочетания эталона для действий терминала (`VIEW_KEYS`, `KEPT_BY_THE_IDE` в `lib.rs`); **замер набора при потоке с активным окном** (раздел «Скорость»).
- **Шаг 12**: ручная проверка ниже.

## Новые зависимости

| Пакет | Версия | Лицензия | Кому / откуда |
| --- | --- | --- | --- |
| `pty-process` | 0.5.4 | MIT | ядро (Unix) |
| `sysinfo` (`default-features = false`, `system`) | 0.40.4 | MIT | ядро (macOS); рядом в `Cargo.lock` уже есть 0.31.4 (`zed-scap`, не собирается) |
| `objc2-io-kit` | 0.3.2 | Zlib OR Apache-2.0 OR MIT | `sysinfo` |
| `alacritty_terminal` (`default-features = false`) | 0.26.0 | Apache-2.0 | `builtin/terminal` |
| `vte` | 0.15.0 | Apache-2.0 OR MIT | `alacritty_terminal` |
| `cursor-icon` | 1.2.0 | MIT OR Apache-2.0 OR Zlib | `vte` |
| `home` | 0.5.12 | MIT OR Apache-2.0 | `alacritty_terminal` (`tty`, не вызывается) |
| `rustix-openpty` | 0.2.0 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | то же |
| `signal-hook` | 0.4.6 | MIT OR Apache-2.0 | то же (Unix) |
| `miow` | 0.6.1 | MIT OR Apache-2.0 | то же (Windows) |
| `windows-sys` | 0.59.0 | MIT OR Apache-2.0 | то же (Windows, вторая версия рядом с 0.61) |

`regex` и `gpui-kit` плагину — уже в графе (строки `ALLOWED_TO_PLUGINS`). `cargo deny --locked check`: `advisories ok, bans ok, licenses ok, sources ok`, исключений не добавлено; `THIRD_PARTY_LICENSES.md` пересобран `sh scripts/update-licenses.sh`.

## Что не сделано и не проверено

- **Не проверено в настоящем окне руками**: клавиши через ОС, мышь (выделение, колесо, щелчки программам), настоящий метод ввода и мёртвые клавиши, системный буфер обмена, открытие ссылки браузером, VoiceOver. Всё это проверено функциями вида и тестовой платформой GPUI; список для владельца — ниже.
- **Замер набора при потоке** с активным окном — не делал (правило этапа), прогоны в неактивном окне показали простои неясной природы (раздел «Скорость»).
- **Linux и Windows** не собирались. На Linux нить чтения мастера может ждать задание, которое держит терминал после конца оболочки (backlog); на Windows режим терминала — отказ.
- Каталог строки для RUN-3 точен, пока прокрутка назад не полна (backlog).
- Синхронное обновление (DECSET 2026), не законченное программой, рисуется с её следующим выводом (backlog).
- Заголовок вкладки — только тот, что задала программа (OSC 0/2); имя программы переднего плана в заголовок не идёт (служба его отдаёт, задача разбора спрашивает каталог; добавить — одна строка, но заголовок «Local — vim» не просили явно).
- Поиск в терминале, интеграция с оболочкой, разделение панели, восстановление и переименование вкладок — backlog.

## Вопросы владельцу

1. **Конец терминала — весь сеанс.** Закрытие вкладки, проекта и выход приложения завершают все группы сеанса оболочки, в том числе `nohup cmd &` и `trap '' HUP; cmd &` (задание требовало «ни оболочки, ни её потомков»; другие терминалы оставляют `nohup`). Так оставить? Альтернатива — для закрытия вкладки только SIGHUP (строка backlog).
2. **Набор, который IDE оставляет себе над терминалом** (вопрос 10 `0050`): сделано по рекомендации — Alt+F12, Shift+Escape, Ctrl+Tab, Ctrl+Shift+Tab, двойной Shift и всё с Cmd. Подтверждаете?
3. **Файл вне проекта** по ссылке (вопрос 9 `0050`): сделано по рекомендации — не ссылка. Подтверждаете?
4. **`TERM_PROGRAM`** (вопрос 4 пробы терминала): не ставится (чужие снимаются). Ставить `TERM_PROGRAM=WebCyclone` с версией?
5. **Option на macOS** — символы раскладки (как Terminal.app), не Meta: Option+B/F в zsh не ходят по словам, Option+←/→ — ходят (Esc-последовательности). Так оставить до настройки шага 11?
6. **Значок окна Terminal**: в `icons.wit` нет значка терминала, кнопка на полосе — буква «T». Добавить `terminal` в `action-icon` (правка WIT) — на шаге 10 или 11?

## Что проверить руками в установленном приложении

Синтетического ввода через ОС у станции нет, поэтому это — за владельцем, после пересборки `/Applications/WebCyclone.app`:

1. Alt+F12 (или кнопка Terminal внизу) — открылась вкладка «Local» с вашей оболочкой (`-zsh`, ваши `.zprofile`/`.zshrc`), каталог — корень проекта; приложение, открытое из Dock: есть ли `SHELL` и ваш `PATH` (`echo $SHELL $PATH`).
2. Набор: латиница, кириллица, Option+E E (é), Option+U U (ü), японский или китайский метод ввода, если он у вас есть: составляемое видно у курсора, окно кандидатов — рядом.
3. Ctrl+C снимает `sleep 100`; стрелка вверх — история; Ctrl+R; Ctrl+M и Escape уходят оболочке (vim: `vim -u NONE`, Escape выходит из вставки), Alt+←/→ — по словам (если у вас так настроен zsh).
4. Cmd+C при выделении мышью (протянуть, двойной щелчок — слово, тройной — строка, Alt+протянуть — прямоугольник) и Cmd+V — с настоящим буфером; вставка нескольких строк не выполняется до Enter.
5. Колесо и Shift+Page Up/Down — прокрутка назад после `seq 1 5000`; в `less` и `vim` колесо — внутри программы; `htop` или `vim` с `:set mouse=a` — щелчки доходят до программы.
6. Cmd+T, Cmd+Shift+[ / ], Cmd+W; кнопки «+» и «×» на вкладках; `exit 3` — вкладка говорит «Process finished with exit code 3» и остаётся; закрытие последней прячет окно, Alt+F12 открывает новую оболочку.
7. Shift+Escape прячет окно, фокус — в редактор; Ctrl+Tab — Switcher; двойной Shift — Search Everywhere; Cmd+Shift+A — Find Action.
8. Ссылки: `echo src/main.ts:3:5` (путь вашего проекта), строка `tsc` и `eslint`, `echo https://example.org` — подчёркивание при наведении с Cmd, Cmd+щелчок открывает файл на строке и столбце или браузер; `cd` в подкаталог и путь относительно него.
9. Поток: `yes` или `cat` большого файла — набор в редакторе не тормозит, Ctrl+C снимает поток сразу.
10. Изменение высоты и ширины панели — `stty size` следует; тема светлая и тёмная — цвета `ls -G`, `git diff --color`.
11. Закрытие проекта и выход из приложения при запущенном `sleep 1000 &` и `vim` — в Мониторе активности не остаётся ни оболочки, ни их (заодно и `nohup sleep 1000 &` — он теперь тоже завершается, вопрос 3).

## Проверка рабочего пространства

Загрузка машины всё время 20–106 (соседние станции).

1. Перед первым прогоном CI все тесты по отдельности: `core` (32 теста процессов, 3 службы `terminals`), плагин (19), приложение (785, затем 793 с тестами терминала) — проходят.
2. `sh scripts/ci.sh` №1 (до доработок замеров): тесты 1666 из 1666, `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`, лицензии третьих сторон — после `sh scripts/update-licenses.sh` проходят; прогон остановлен мной на шагах AR-1 (код менялся дальше).
3. `sh scripts/ci.sh` №2: упал `application project_switcher::ui9_the_rows_have_the_branches_of_their_repositories` (`a directory that is gone is not chosen`) — нестабильный под нагрузкой из backlog (2026-11-30); отдельно — 3 из 3 проходят.
4. `sh scripts/ci.sh` №3: тесты 1667 из 1667, `cargo deny` чист, лицензии — проходят; упал шаг «clippy of the app without the built-in plugin terminal (AR-1)»: пример `examples/terminal` собирался без плагина. Исправлено (`required-features = ["builtin-terminal"]` в `crates/app/Cargo.toml`); шаги AR-1 `ci.sh` (сборка и Clippy без каждого из пяти плагинов и без всех) прогнаны тем же кодом, что в `ci.sh` — все прошли. После этого — коммит работы.
5. `git merge main` (влиты «Основа git» и «Git в редакторе»): конфликты в `Cargo.toml`/`Cargo.lock`, списке лицензий, `crates/app/Cargo.toml`, `application.rs`, `scenario.rs`, `startup.rs`, `support.rs`, `architecture.rs` — взяты обе стороны; `Cargo.lock` — версия `main` и добавление наших пакетов cargo, лицензии — пересобраны. Сценарию понадобилась 31-я группа `ways!`. Тесты приложения после слияния — 837, все проходят.
6. `sh scripts/ci.sh` №4 на слитом дереве: `ci.sh: all steps passed` — 1764 тестов прошли, 9 пропущены; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`; лицензии третьих сторон совпадают; сборки и Clippy без каждого из шести встроенных плагинов (`git`, `lsp`, `project-tree`, `search`, `terminal`, `themes`) и без всех — проходят. Нестабильные тесты из backlog в этом прогоне не падали. После него — коммит слияния (`cffbc22`) и этот отчёт.

7. **Второе слияние** (`a809ec8`, по просьбе оркестратора: в `main` влита станция «Ветки и сеть», `6b1cc8f`): конфликты в `application.rs`, тестах приложения (`main.rs`, `scenario.rs`, `support.rs`), `stage3_tests.rs`, `call.rs`, `testing/host.rs`, `GUIDE.md` — взяты обе стороны (службы `pick-lists`, `dialogs` и `terminals` подключены все; `NotConnected` в приложении и в `TestHost` больше не нужен; в тесте «служба позднего шага» осталась одна `vcs`). Сценарию — 34 группы `ways!` (237 пар). После слияния новый порядок задач открыл гонку: `terminals.stop` приходил во вкладку раньше, чем ядро запускало программу запуска, и терялся (`application terminal::run2_sec2_…` падал 3 из 3). Правка: сессия помнит просьбу и завершает программу сразу после старта; тест `terminal session::tests::run2_a_stop_before_the_start_ends_the_program_at_its_start`, его мутация (`if false` вместо просьбы) поймана: `killed once, at its start`. `sh scripts/ci.sh` №5 упал на новом тесте ядра `sec2_a_terminal_does_not_run_a_program_of_a_project_that_is_not_trusted` по пределу 20 с: первый запуск только что записанной программы на этой машине бывает долгим — тест получил тот же прогрев, что у соседнего теста службы (отдельно 3 из 3). `sh scripts/ci.sh` №6: `ci.sh: all steps passed` — 1805 тестов прошли, 9 пропущены; `cargo deny` чист, лицензии совпадают, сборки и Clippy без каждого из шести плагинов и без всех проходят.

Своих процессов после работы не осталось (`ps`: ни примеров, ни оболочек, ни `nextest` этой станции; наблюдатели журналов CI остановлены).
