# Отчёт шага 11 этапа 3: клавиши, настройки, замеры

Дата: 2026-12-01. Ветка `s3-keys`. Запись решения: `docs/decisions/0061-keys-settings-measures.md`.

## Сначала: контракт

Одна правка WIT: `icons.action-icon` — случаи `commit` и `history` (`icons.wit`, `sh scripts/update-plugin-api.sh`, `CHANGELOG.md`, `GUIDE.md`; тест значков ядра в обеих темах их видит). Сохранение перед операциями git, автоскрытие уведомлений, `TERM_PROGRAM` и блокировка загрузок — без правки контракта (`0061`, раздел 1).

## Что сделано

1. **Сочетания эталона** для действий этапа 3 из данных OpenIDEA (коммит `5006e19…`, `src/platform/keymaps`; смысл действий сверен по её исходникам). Git — вклад плагина (`crates/builtin/git/src/keys.rs`), терминал — `VIEW_KEYS`, редактор — `crates/core/keymaps`. Таблица, конфликты (Cmd+D, Cmd+T, Ctrl+Alt+Shift+↓) и как решены — `0061`, раздел 2. Сочетания шага 4 «по памяти» совпали с данными. **Найдена и исправлена ошибка**: `cmd-shift-]`/`cmd-shift-[` вкладок терминала на macOS не срабатывали никогда (система сообщает `cmd-}`), новый тест проверяет все привязки macOS на это. Чего нет в данных — в `WITHOUT_SHORTCUT` с причиной (npm, Fetch, Annotate, Stash, Continue/Abort, режим диффа и др.).
2. **Настройки терминала**: `terminal.shell-path`, `terminal.shell-arguments`, `terminal.font-family`, `terminal.font-size`, `terminal.option-as-meta` — страница Terminal окна настроек, поиск, применение без перезапуска. `git.path` — на странице Git, находится поиском (новый тест), смена без перезапуска проверена тестом шага 3. `TERM_PROGRAM=WebCyclone` и `TERM_PROGRAM_VERSION` ставит ядро.
3. **Сохранение перед операциями git**: Checkout, новая ветка от ревизии, Merge, Rebase, Update Project, Stash/Apply/Pop, Continue/Abort сохраняют все открытые документы (`open-documents` + `save`); незаписанный документ отменяет операцию с уведомлением `git.failed.not-saved`. Хватило `documents.save` — точка `save-all` не нужна.
3а. **Значки окон** Commit (`tool-commit.svg`) и Git (`tool-history.svg`), свои рисунки.
4. **Уведомления**: `information` без кнопок скрывается через 10 с, наведение — пауза, повтор — отсчёт заново; предупреждения, ошибки и с кнопками остаются; ядро хранит историю (100). **Show Diff без репозитория** — предупреждение без вкладки.
5. **Замеры приёмки** в `scripts/benchmark.sh`: набор в репозитории 50 тысяч коммитов (лог открыт, файл репозитория меняется дважды в секунду), набор при `yes` и при `cat` 100 МБ по кругу, старт в репозитории, память с логом и терминалом; пороги решения 2 этапа 2 (`0061`, раздел 7); 27 новых столбцов тренда, заголовок `trend.tsv` обновлён.
6. **Нестабильные тесты**: `lsp acceptance::*` в свежем `target` — причина найдена в ядре и исправлена (раздел ниже); три других не воспроизвелись.
7. **Хвосты**: Escape закрывает панель изменения на поле. Первый кадр окна терминала — не делал.
8. Справочник, журнал, ресурсы (QA-4), backlog (закрытые строки отмечены, три новые в конце).

Попутно: тесты `double_tap` и `interface` шли через место Diff без репозитория и держались на старой вкладке «not in a git repository» — теперь место готовит репозиторий (`Place::prepare`).

## Чем проверено

| Пункт | Проверка | Результат |
| --- | --- | --- |
| 1, UI-1 | `cargo nextest run -p webcyclone-app --test application -E 'test(/keymap::/)'` | 6 из 6: у каждой привязки есть действие, нет конфликтов, сочетания этапа 3 по данным, правило Shift на macOS |
| 1 | `scenario::ui1_ui4_every_action_has_a_title_of_its_own_and_may_have_a_shortcut` и все группы `ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_*` | прошли: каждое действие из Find Action и по своим сочетаниям во всех местах; Cmd+D окна Commit — `commit::git2_ui1_the_keys_of_show_diff_in_the_window_commit_show_its_change` |
| 1 | `webcyclone-builtin-git tests::ui1_every_binding_of_the_plugin_runs_an_action_of_it` | 27 привязок, каждая — действие плагина |
| 1 | `terminal::run1_rel1_tabs_and_a_shell_that_ended` с `cmd-{`/`cmd-}` | прошёл |
| 2, RUN-1 | `terminal::run1_the_settings_of_the_terminal_work_without_a_restart`, `settings::tests::run1_the_settings_and_their_defaults`, `shell::tests::run1_the_shell_of_the_settings_and_its_arguments` | прошли: меньший шрифт — больше колонок и строк сразу; Option+B — `\x1bb` после настройки; новая вкладка — `/bin/sh -x` с `argv0` `-sh` |
| 2, UI-6 | `settings_window::ui6_run1_git1_the_settings_of_the_terminal_and_of_git_are_on_their_pages` | страницы Terminal и Git, поиск находит |
| 2, вопрос 22 | `processes::terminal::tests::run1_the_environment_of_a_terminal`, настоящая оболочка `tests_terminal` (`<xterm-256color|truecolor|WebCyclone>`) | прошли |
| 3, GIT-4 | `branches::git4_a_checkout_saves_the_open_documents_first_and_git_keeps_what_it_would_overwrite`, `…_carries_a_saved_edit_of_a_file_both_branches_have_alike`, `git4_a_document_that_is_not_saved_stops_the_checkout` (отказ записи — `writes::refuse`), `operations::tests::git4_git7_what_changes_the_working_tree_saves_the_documents_first` | прошли |
| 3а, UI-5 | `icons::tests::ui5_every_icon_of_the_contract_has_a_picture_in_both_themes`, `tests::ui5_the_windows_commit_and_git_have_their_icons` | прошли |
| 4, вопрос 19 | `notifications::tests::pl9_what_only_informs_hides_by_itself_and_stays_in_the_history`, `shell status_bar::pl9_what_only_informs_hides_by_itself_unless_the_pointer_is_over_it` | прошли: 10 с, повтор, пауза при наведении, предупреждение и с кнопкой остаются, история |
| 4, вопрос 28 | `diff::git3_show_diff_without_a_repository_is_a_notification_and_no_tab` | прошёл |
| 5, QA-1 | `cargo nextest run -p webcyclone-app-benchmark` (70 тестов: сценарии, столбцы, пороги, запуски поддельного приложения), `cli::tests::qa1_cli_takes_what_to_measure` | прошли |
| 5 | `python3 scripts/make-big-repository.py <scratchpad>/repo50k --commits 50000` | 50 000 коммитов, 344 ветки, 43,6 с |
| 5 | `target/release/examples/git_log measure <config> <repo50k> -NSAppSleepDisabled YES` (окно без фокуса, загрузка ~45) | первые строки лога 618 мс, все 672 мс; кадры чтения p99 2,06 мс; прокрутка p99 2,61 мс; память с логом 309 МиБ |
| 5 | `MEASURE_PHASES=yes,cat target/release/examples/terminal measure <work> -NSAppSleepDisabled YES` (без фокуса, загрузка 34–40) | набор при `yes` p99 3,27 мс (макс 45 мс — первый кадр), при `cat` p99 6,86 мс; простоев нет |
| 5 | `cargo build --release -p webcyclone-app --bin webcyclone --example git_log --example terminal` | собрано |
| 6 | `downloads::tests::rel1_two_services_on_one_directory_download_a_package_once` | прошёл; без блокировки — «one download: left 2» |
| 6 | `--stress-count 20` трёх тестов (`ui9_…branches…`, `ar4_show_diff…`, `nav1_…restarts…`) при загрузке 47–61 | 60 из 60 прошли — не воспроизвелись |
| 7 | `vcs::git1_the_panel_without_a_command_of_the_difference` (Escape) | прошёл |
| Всё | `sh scripts/ci.sh` (после всех правок, `main` не сдвинулся — слияние не нужно) | `ci.sh: all steps passed` с первого прогона: 2002 теста прошли, 10 пропущены; `cargo deny`, лицензии, сборки и Clippy без каждого встроенного плагина (AR-1) |

Прогоны `scripts/ci.sh` по порядку: №1 — Clippy (`type_complexity` таблицы клавиш, исправлено); №2 — три теста, которые ходили в место Diff без репозитория (моя правка Show Diff; исправлено `Place::prepare`); №3 — шесть `lsp acceptance::*` с `curl: (56)` в свежем `target` (нестабильный из задания; бинарники собраны до правки загрузок — исправлено в ядре); №4 — все шаги прошли.

## Проверка возвратом ошибки

Тринадцать мутаций разом (независимые места), одна сборка, целевые тесты, затем файлы возвращены из копий с новым временем изменения (`git status` чист). Упали все 15 тестов, каждый по своей причине:

| Мутация | Тест и его сообщение |
| --- | --- |
| Вкладка терминала снова `cmd-shift-]` | `keymap::ui1_no_binding_on_macos_…`: «terminal.next-tab on cmd-shift-]: macOS reports Shift with `]` as the character it types» |
| Commit на `cmd-j` | `keymap::ui1_every_action_…`: «git.commit left: ["cmd-j"]» |
| Checkout не сохраняет документы | `operations::…saves_the_documents_first`: «Checkout { branch: … }»; `branches::git4_a_checkout_saves…`: «git refuses did not happen» |
| Сведения не скрываются | ядро `pl9_…stays_in_the_history`: «[false, false, false]»; оболочка `pl9_…pointer_is_over_it`: «hidden by itself» |
| Show Diff без проверки репозитория | `diff::git3_show_diff_without_a_repository…`: вкладка «… NoRepository» вместо уведомления |
| Option как Meta не читается | `settings::run1_…defaults`; `terminal::run1_the_settings…`: «Meta now» |
| Путь оболочки из настройки не берётся | `shell::run1_the_shell_of_the_settings…`: «/bin/zsh» |
| Нет `TERM_PROGRAM` | `run1_the_environment_of_a_terminal`: `Some(None)` |
| Escape не закрывает панель | `vcs::git1_the_panel_without…`: «Escape closes it» |
| У окна Commit нет значка | `ui5_the_windows_commit_and_git_have_their_icons`: `[None]` |
| Cmd+D окна Commit в другом окне | `commit::git2_ui1_the_keys_of_show_diff…`: «the difference of the change did not happen» |
| Сценарий репозитория без `git:` | `qa1_the_scenarios_of_stage_3…`: первый сценарий `typing:5:…` |
| Загрузка без блокировки (отдельно) | `rel1_two_services_on_one_directory…`: «one download, left: 2» |

## Нестабильные тесты

- **`lsp acceptance::*` (7 тестов) в свежем `target`** — исправлено в ядре. `downloads` удалял каталоги `.partial-<имя>-*` других загрузок как остатки; параллельные процессы nextest качали TypeScript в один `target/tmp/lsp-downloads` и стирали друг другу файл — `curl: (56) Failure writing output to destination`. Воспроизвёл сам `scripts/ci.sh` этой станции до правки: 6 тестов с этим текстом (лог сохранён в scratchpad станции). Теперь `flock` на каталоге загрузок (через `rustix`, без `unsafe`): вторая загрузка ждёт и берёт готовое. Проверить на настоящих тестах ещё раз нельзя без удаления `target/tmp/lsp-downloads` (правило «в target ничего не удалять»); проверено тестом ядра с двумя службами на одном каталоге.
- **`branches::git4_a_checkout_keeps_the_edits…`** — закрыт шагом 8; тест переписан под сохранение перед операцией (раздел 3), прошёл.
- **`project_switcher::ui9_the_rows_have_the_branches_of_their_repositories`**, **`launched::nav1_…restarts_the_language_server`**, **`diff::ar4_show_diff_does_not_wait_for_git`** — не воспроизвелись (60 из 60 под нагрузкой 47–61); не исправлены. Гипотеза по `ui9` (не проверено): `ProjectList::saw` переносит индекс выделенной строки палитры, который относится к строкам последнего кадра, на новые группы после запроса; поздний ответ диска между вводом запроса и кадром мог бы выделить чужую строку. Предел 20 с в `ar4` не увеличивал: доказательства, что дело во времени машины, нет.

## Замеры: что запустить оркестратору

Когда владелец разрешит экран (после слияния ветки):

```sh
sh scripts/benchmark.sh --quick   # 3–4 минуты: проверка, что всё запускается (репозиторий 2000 коммитов), без строки тренда
sh scripts/benchmark.sh           # около 22–25 минут: этап 2 (~14 мин) + этап 3 (~8 мин) и один раз ~45 с на репозиторий 50 тысяч коммитов в target/benchmark
```

Или `sh scripts/ci.sh --benchmark` (то же плюс тесты настоящих окон, ещё ~2 мин). Строка тренда с новыми столбцами появится этим прогоном. Риск: память «с логом и терминалом» — порог 300 МиБ, пример `git_log` в неактивном окне показал 309 МиБ с открытым логом 50 тысяч коммитов (способ счёта другой, не проверено тем же способом, что `benchmark.sh`).

## Не сделано и не проверено

- Прогон `scripts/benchmark.sh` — не делал (правило этапа); новые случаи в настоящем активном окне — **не проверено**.
- Первый кадр окна терминала (54–86 мс) — не делал.
- Три нестабильных теста из шести — не воспроизведены и не исправлены.
- Сочетания на Windows и Linux — только тестом раскладки; система не проверена.
- Окна истории уведомлений нет (история только в ядре) — backlog.
- Клавиши в настоящем окне через AppKit (`system_keys`) — в `ci.sh --benchmark`, **не проверено**.

## Что нужно следующим шагам

- Шаг 12: Cmd+K — коммит выбранного, Alt+Cmd+K — коммит и push, Cmd+0 — окно Commit, Alt+Cmd+N — новая ветка, Cmd+Shift+K — push: сценарий критерия 2 проходит клавишами. Перед Checkout/Merge/Pull документы сохраняются — правка файла, который другая ветка меняет, теперь даёт отказ git «local changes», а не полосу конфликта в редакторе.
- Оркестратору: прогон замеров выше; новые настройки терминала в установленной сборке.

## Новые зависимости

Нет. `rustix` уже был в ядре (признак `fs` включён в корне). `cargo deny --locked check` в `ci.sh` — прошёл.

## Вопросы владельцу

1. **Cmd+K**: эталон открывает окно Commit с фокусом в сообщении, у нас Cmd+K коммитит выбранное (с пустым сообщением — окно и причина). Оставить или сделать «фокус в сообщение, коммит — Cmd+Enter»? (строка backlog)
2. **Сочетания Windows и Linux у вкладок терминала** взяты из данных: закрыть — Ctrl+F4, следующая/предыдущая — Alt+→/←; Alt+стрелки до оболочки больше не доходят. Подходит?
3. **Окно истории уведомлений**: ядро хранит 100 последних, окна нет. Нужно ли оно на этапе 3?
4. **Сохранение перед операциями сохраняет и документы вне проекта** (как Save All эталона). Так?
5. **Порог памяти** «с логом 50 тысяч коммитов и терминалом» — 300 МиБ, как «проект с файлом 5 тысяч строк» этапа 2; пример показал 309 МиБ с открытым логом. Оставить порог или назначить свой для этого числа?
