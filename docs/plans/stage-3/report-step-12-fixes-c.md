# Этап 3, шаг 12: исправления находок третьей проверки (C)

Дата: 2026-12-01. Ветка `s3-review-c`. Находки — `docs/plans/stage-3/review-c-findings.md` (отчёт проверки как есть), решения и где их менять — `docs/decisions/0064-review-c-fixes.md`, вопросы владельцу — 62–68 в `0050`. Исправлены находки 1–12; находка 12 (гипотеза) закрыта общим средством и проверена тестом на слушателе, который паникует. Требования: GIT-2, GIT-4, GIT-5, REL-1, AR-3, AR-4, UI-1, RUN-1.

## Первым пунктом: правка контракта

1. **WIT, `background.wit`: одна функция** `finish-before-leaving(task: string, doing: option<message>) -> result<_, api-error>` — идущая фоновая задача плагина говорит, что меняет файлы, и снимает это; ядро ждёт её перед закрытием проекта и выходом по команде в том же диалоге, что процессы `processes.finish-before-leaving`. `generated.rs` — `sh scripts/update-plugin-api.sh`; журнал (`CHANGELOG.md`, 0.3.0, «Ломает» и «Добавлено»), справочник (`GUIDE.md`, «Фоновая работа»). Реализации — `core::BackgroundTasks` (и `finishing()`), `NotConnected`; других реализаций службы `background` нет.
2. Вне WIT: `webcyclone-view-api` — средство слушателей (`guarded`, `guarded_listener`, `guarded_subscribe`, глобальная `ViewFailures`); `webcyclone-ui` — `native_views::connect` получил `Messages` окна (одна строка в `crates/app/src/application.rs`), `install_failures`; `crates/builtin/clippy.toml` — 118 строк ограды; тест политики `view_listeners` (одна строка в `crates/app/tests/policy/main.rs`); в `crates/app/tests/application/support.rs` подготовка места Terminal выводит две строки над приглашением второй вкладки (чтобы Clear менял видимое).

## Находка → правка → тест → что говорит тест без правки

Тесты плагина git — `crates/app/tests/builtin/git/review_c.rs` (пробы c1, c1b, c2, c5–c9 проверки стали тестами) (временные репозитории, `git` теста, обвязка станций). Проверка «падает без правки» — мутацией: правка возвращалась к прежнему поведению скриптом в scratchpad (`mutate.py`, `run.sh`), тест собирался и запускался, файлы возвращались из копий; `git status` после каждой — чист. **19 мутаций, все пойманы**; две в первом прогоне не собрались (ошибка самой мутации) и повторены. Сырые выводы — scratchpad станции, `mut/results.txt`, `results2.txt`.

| № | Правка (`0064`) | Тест | Без правки (мутация → сообщение) |
| --- | --- | --- | --- |
| 1 | Задача операций помечена `background.finish-before-leaving` на всё время записи; приложение ждёт и задачи, и процессы | плагин `review_c::rel1_git2_a_project_that_closes_waits_for_the_whole_commit`; приложение `finishing::rel1_ui8_close_project_waits_for_a_task_that_changes_the_files`; ядро `background::tests::rel1_a_task_that_changes_the_files_is_waited_for_until_it_says_so_or_ends` | задача не помечена → «the wait ended before the commit did: the real index has the files of before the commit, `MM a.txt`…»; приложение без задач → «the project closed at once: it did not wait for the task that changes the files»; ядро без пометки → `left: []`, `right: [Finishing { plugin: "a", … }]` |
| 1 | Метка `WEBCYCLONE_COMMIT_HEAD` вокруг `git commit`; починка индекса при следующем открытии | `review_c::rel1_git2_a_commit_cut_before_the_index_is_set_is_set_at_the_next_opening` (и первый коммит), `review_c::git2_a_commit_cut_before_it_was_made_leaves_nothing_to_set`; юнит `repair::tests::git2_the_records_of_a_tree_and_of_the_index_are_read` | задача не ставит починку при открытии → «first commit false: the user is told: []» |
| 2 | Ключи оставшихся групп после коммита части файла (`after_commit`); группа с теми же строками на другом месте — её выбор | `review_c::git2_a_group_left_out_stays_out_after_a_commit_of_the_group_above_it`; юнит `choice::tests::git2_a_left_out_group_stays_out_after_a_commit_of_a_group_above_it` (вставка, замена, удаление; с ключами после коммита и без) | без правила «те же строки» → юнит «an insertion: left: Partial, right: Unchecked»; без него и без ключей после коммита → сквозной тест: коммит отказывает `GroupsChanged` (третий рубеж — «исключённая исчезла бесследно»), а не уносит строку |
| 3 | `!terminal` у каждой привязки git; `keys::WRITES`; `terminal.clear` на Cmd+K | приложение `keymap::ui1_run1_no_binding_writes_from_the_terminal`, `terminal_keys::ui1_run1_cmd_k_in_the_terminal_clears_it_and_commits_nothing` (проба k1: настоящий git, сыгранная оболочка, upstream на голом репозитории); терминал `session::tests::run1_ui1_clear_empties_the_scrollback_and_keeps_the_line_of_the_cursor`; сценарий (место Terminal, группа 53) | привязки git без `!terminal` → «Macos: git.toggle-commit-window on cmd-0 is an action of git in the terminal»; приложение → «alt-cmd-k in the terminal committed», `left: "wip: half done \| first"`; Clear пустой → «Clear leaves the line of the cursor as the first one and nothing else», `left: "three\nfour\nfive\n$ ls"` |
| 4 | Вторая фаза при `pull.rebase` — `git rebase --onto <upstream> <точка развилки>` | `review_c::git5_update_project_is_git_pull_also_after_a_force_push` (false, true, merges, interactive против `git pull` соседнего клона) | вторая фаза как раньше (`git pull . <tracking>`) → «pull.rebase=true: Update Project is not what git pull does: the commit the upstream dropped came back?», `left: ("L: local work \| B: add the secret \| C: work \| first", …)` |
| 5 | Автомат фильтра OSC = `vte` в состоянии Escape | терминал `limits::tests::rel1_the_filter_cuts_the_osc_sequences_that_vte_sees_and_nothing_else` (фазз против `vte`, 40 000 потоков), `…::rel1_an_osc_after_esc_and_a_byte_that_is_not_ascii_is_cut_too` | прежнее правило Escape → «[27, 128, 93, 48, 59]: the parser got 2097158 bytes of an OSC of 2097158»; фазз → «case 5833: the parser ended an OSC of 51 bytes over the limit 48 after the filter» |
| 6 | Общий конец операции снимает её отметки, «занято» окна Commit тоже | `review_c::git2_rel1_a_stopped_commit_leaves_the_window_commit_free`, `review_c::rel1_the_push_after_a_commit_is_not_waited_for` | без снятия «занято» → «the window Commit stays busy after a stopped commit: Commit, Cmd+K and Commit and Push do nothing»; без снятия пометки задачи → `review_c::rel1_the_push_after_a_commit_is_not_waited_for`: «the commit is over, the push only sends…», `left: ["git progress.commit"]` |
| 7 | Ограда `Context`, `Window`, `AsyncApp`, `AsyncWindowContext`, `VisualContext`; тест полноты по всем типам | политика `gpui_fence::ar3_every_method_of_app_is_fenced_or_allowed_with_a_reason`; Clippy на пробе проверки C | строка `Context::observe_keystrokes` убрана из ограды → «GPUI has methods of Context that crates/builtin/clippy.toml neither forbids nor this test allows: ["observe_keystrokes"]»; проба ограды проверки C (`fence_probe_snippet.rs`) теперь даёт 7 ошибок `use of a disallowed method` (`Context::observe_keystrokes`, `Context::on_app_quit`, `AsyncApp::update_global`, `AsyncApp::open_window`, `Window::dispatch_keystroke`, `Window::dispatch_action`, `Window::remove_window`) — до правки ни одной |
| 8, 10 | `git push` без своего refspec при `remote.<имя>.push`, `nothing`, `upstream` в треугольнике | `review_c::git5_a_push_is_git_push_in_every_configuration_of_the_review` (15 случаев против `git push --dry-run --porcelain`) | без «как `git push`» при `remote.origin.push` → «remote.origin.push of a review server: git push --dry-run ["origin refs/heads/for-review"], the application ["origin refs/heads/main"]»; при треугольнике → «upstream in a triangle: git push --dry-run [], the application ["fork refs/heads/main"]» |
| 9 | Слитая группа исключённой и выбранной — «не решено»: отказ `GroupsChanged`, дифф файла открывается | `review_c::git2_a_left_out_group_joined_with_a_chosen_one_is_chosen_again_by_the_user`; юнит `choice::tests::git2_a_group_of_a_left_out_and_a_chosen_one_is_undecided_until_the_user_chooses` (слияние, разделение, обе стороны) | слитая группа — «исключена» → «the commit decided for the user: Some(Committed { … subject: "fix five" })… c.txt» |
| 11 | `git.not-pushed-yet` для ветки, которой нет на удалённом | `review_c::git5_update_project_of_a_branch_not_pushed_yet_says_what_to_do`; обновлён `network::git5_update_project_with_branches_that_diverged` | в `Git::no_upstream` ветка не на удалённом снова получает `git.no-upstream` (мутация M11-message) → тест падает с текстом прежнего уведомления: «git.no-upstream: The branch feature has no upstream, so there is nothing to update it from. Push it first, or set one in a terminal: git branch --set-upstream-to=origin/feature» (проверка «не `git.not-pushed-yet`, совет, который не сработает») |
| 12 | `view_api::guarded…`, все слушатели видов git и терминала через них; ограда `Context::listener` и прочих; политика | view-api `listeners::tests::rel1_a_panic_of_a_listener_stays_in_the_view`; политика `view_listeners::rel1_every_listener_of_a_view_of_a_plugin_is_guarded` | `guarded_listener` без `catch_unwind` (мутация M12-guard) → view-api: «a panic of a listener left it: in the application it ends every project»; в `views/diff.rs` у кнопки «предыдущее различие» `.on_click(run(PREVIOUS_DIFFERENCE))` без `guarded` (мутация M12-policy; первый вариант этой мутации не собрался, повторён) → политика: «listeners of views of plugins set without webcyclone_view_api::guarded or guarded_listener: a panic in them ends the application with every project: ["git/src/views/diff.rs:535 .on_click("]» |

## Что не исправлено полностью и почему

- **Задачи представлений** (`cx.spawn`) и `render`/`paint`: паника там по-прежнему роняет процесс (GPUI зовёт их из `extern "C"`); `render`/`paint` — backlog `0063`, задачи — новая строка backlog. Паника подписки (`guarded_subscribe`) останавливается, но ядру не сказана: у подписки нет окна.
- **Выход, начатый системой**, и «не ждать»: работа обрывается; коммит окна чинится при следующем открытии по метке, другие операции (checkout, merge) остаются как раньше — `SIGTERM`, без замков, файлы могут быть наполовину (backlog `0062`).
- **Задача, помеченная и зависшая навсегда**, держит диалог до предела 30 с, как процесс.
- **`push.default=matching`** — только текущая ветка (решение `0062`); `git push` отправил бы все совпадающие.
- **Clear на Windows и Linux** — без сочетания (backlog).

## Вопросы владельцу

1. Правка контракта `background.finish-before-leaving` и метка `WEBCYCLONE_COMMIT_HEAD` с починкой индекса при следующем открытии — принять? (вопрос 62)
2. Слитая группа исключённой и выбранной — отказ коммита и дифф файла, пока пользователь не отметит; принять? (63)
3. В терминале ни одно сочетание git не действует, Cmd+K — очистить терминал; принять? (64)
4. Update Project при `pull.rebase` — `git rebase --onto <upstream> <точка развилки>`, как `git pull`; принять? (65)
5. Push при `remote.<имя>.push`, `nothing`, треугольнике — сам `git push`; принять? (66)
6. Ограда AR-3 по `Context`, `Window`, асинхронным контекстам и всем методам, что ставят слушателя; принять? (67)
7. Паника слушателя — сообщение окна; задачи и кадр — backlog; принять? (68)

## CI

| Что | Команда | Итог |
| --- | --- | --- |
| Наборы крейтов | `cargo nextest run -p webcyclone-builtin-git -p webcyclone-builtin-terminal -p webcyclone-view-api -p webcyclone-core -p webcyclone-builtin-npm` | 632 из 632 |
| Плагины и политика | `cargo nextest run -p webcyclone-app --test builtin --test policy` | все прошли (обновлён `network::git5_update_project_with_branches_that_diverged`: ветке, которой нет на удалённом, теперь сообщение `git.not-pushed-yet`) |
| Приложение | `cargo nextest run -p webcyclone-app --test application` | 1-й прогон: сценарная группа 53 — `terminal.clear` из палитры в месте Terminal: обработчик команд плагина не передавал её виду («the plugin has no such command»); исправлено; 2-й: 399 из 399 |
| Ограда на пробе проверки C | `fence_probe_snippet.rs` в конце `terminal/src/views/mod.rs`, `cargo clippy -p webcyclone-builtin-terminal --lib -- -D warnings` | 7 вызовов + контроль — `use of a disallowed method`; файл возвращён из копии |
| `sh scripts/ci.sh` перед коммитом (`main` уже слит: fast-forward на `844872c`) | — | с первого прогона `ci.sh: all steps passed`: 2074 теста прошли, 10 пропущены; `cargo deny`, лицензии, сборки и Clippy без каждого встроенного плагина (AR-1); загрузка машины 15–45 |

## Что нужно следующим шагам

- Приёмка (станция `s3-review-a`): сочетания git в редакторе и окнах git не менялись; в терминале их больше нет, Cmd+K там — Clear. Если её тесты жмут сочетания git при фокусе в терминале — это больше не работает намеренно.
- Ручная проверка владельцем: Cmd+K и Alt+Cmd+K в терминале настоящего окна (Clear, никакого коммита), закрытие проекта во время коммита с хуком (диалог «Committing…», после — `git status` чистый).

## Новые зависимости

Нет.
