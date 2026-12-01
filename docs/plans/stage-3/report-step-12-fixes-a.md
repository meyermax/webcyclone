# Этап 3, шаг 12: исправления находок проверки A

Дата: 2026-12-01. Ветка `s3-review-a`. Находки — `docs/plans/stage-3/review-a-findings.md` (отчёт проверки как есть), решения — `docs/decisions/0062-review-a-fixes.md`. Исправлены все 19 находок; находка 19 сначала подтверждена тестом.

## Первым пунктом: правки контракта и ядра

1. **WIT, `processes.wit`: одна функция** `finish-before-leaving(process: u32, doing: message) -> result<_, api-error>` — процесс, который меняет файлы пользователя, приложение ждёт (до 30 с, с диалогом и кнопкой «не ждать») перед закрытием проекта и выходом по команде. `generated.rs` — `sh scripts/update-plugin-api.sh`; журнал (`CHANGELOG.md`, 0.3.0, «Ломает» и «Добавлено»), справочник (`GUIDE.md`, раздел «Процессы»). Реализации службы — `SystemProcesses` (настоящая), `NotConnected`, `MemoryProcesses`, подделки тестов и примеров (пустые).
2. **Ядро, `crates/core/src/processes/child.rs` — для второго проверяющего (его исправления уже в `main`, слиты сюда)**: конец процесса без псевдотерминала теперь `SIGTERM` группе, `SIGKILL` через 300 мс (при выходе — 30 мс); после конца лидера группе даётся остаток этого времени, пока она есть (`terminate`, `wait_for_the_group`; `has_exited` не ждёт процесс, получивший `SIGTERM`, как терминал). Было — сразу `SIGKILL`, `git` не успевал убрать `index.lock`. `crates/core/src/processes.rs`: `SystemProcesses::finishing()` и тип `Finishing`. Терминал не менялся.
3. **Ядро, `crates/core/src/line_changes.rs`**: `shift` расширяет старую сторону группы на неизменённые строки, которые правка забрала над первой задетой группой и под последней (находка 19); ожидания юнит-теста `git1_an_edit_moves_the_groups_at_once` поменялись — прежние закрепляли ошибку.
4. **Приложение**: `crates/app/src/finishing.rs` (диалог ожидания), по строке в `close_project` и `quit_all` (`projects.rs`), строки `[finishing]` в `crates/app/locales/en.toml`.

Новых зависимостей нет (`gix::utils::str::precompose`, `rustix::process::test_kill_process_group` уже в графе).

## Находка → правка → тест → что говорит тест без правки

Тесты плагина — `crates/app/tests/builtin/git/review.rs` (на временных репозиториях с `git` теста, по образцу `crates/app/tests/builtin/git/*`); проверка «падает без правки» — мутацией: правка возвращалась к прежнему поведению, тест собирался и запускался, файл восстанавливался из копии (скрипт в scratchpad, не в репозитории).

| № | Правка | Тест | Без правки |
| --- | --- | --- | --- |
| 1 | `branches::push_target` по `pushRemote`/`pushDefault`/`push.default`; `simple` и upstream другого имени — своя ветка с `-u`; New Branch from удалённой — `--no-track` | `git5_a_branch_made_from_a_remote_branch_is_pushed_to_its_own_name`, `git5_a_push_goes_where_git_push_goes` | «origin/main is not the upstream of feature: left Some(…)»; «Pushed other to origin/main» вместо `origin/other`; «Pushed main to upstream/main» вместо `origin/main` |
| 2 | Имя фильтра или драйвера не в UTF-8 — чтение системным `git` недоверенного проекта отказывает | `sec2_a_driver_whose_name_is_not_unicode_runs_nothing_in_an_untrusted_project` | «no program of an untrusted repository runs; the annotations: Ok([…])» |
| 3 | Pull в две фазы; слияние останавливается только после вопроса; `SIGTERM` | `git5_a_pull_is_not_cut_in_its_merge_without_a_question`, `git5_a_pull_stopped_in_its_merge_leaves_no_lock` | «the merge of the pull did not start» (подсказка «Click to cancel» во время слияния); «git removed its lock: left [.git/index.lock]» |
| 4 | Записи помечены `finish-before-leaving`; приложение ждёт их с диалогом; `SIGTERM` | `git4_a_checkout_is_waited_for_before_the_project_closes`, `git4_a_checkout_ended_by_force_leaves_no_lock`, приложение `finishing::rel1_ui8_close_project_waits_for_a_write_and_says_so`, ядро `rel1_a_process_gets_sigterm_first_and_cleans_up`, `rel1_a_process_to_finish_is_listed_until_it_ends` | «the checkout is waited for, and says what it does: left []»; «SIGTERM: git removed its lock: left [index.lock]»; «the project closed at once: it did not wait for the write that runs»; «kill: the process got SIGTERM and cleaned up before it ended»; «only the one that was asked for: left []» |
| 5 | Откат неоткрытого файла сверяет текст, по которому считались строки | `git3_a_revert_of_a_file_that_changed_meanwhile_changes_nothing` | «a revert of lines counted in another text must be refused; the file now: "// header\n// added\n1\n2\n5\n4\nFIVE\n6\n"» |
| 6 | Apply по id; Drop сверяет id удалённой записи и возвращает чужую | `git7_drop_drops_its_entry_while_a_terminal_stashes` | «the entry of the terminal stays: left "On main: old work, to drop"» |
| 7 | Исключение переходит к группе на месте исключённой в HEAD | `git2_a_group_left_out_and_edited_stays_out_of_the_commit`, юнит `git2_a_group_left_out_stays_out_when_it_is_edited` | «the edited debug line is not committed: left "1\nconsole.log('debug', value)…"» |
| 8 | Временный индекс от записанного id HEAD, сверка перед `git commit`, отказ `HeadMoved` | `git2_a_commit_does_not_undo_a_commit_made_meanwhile` | «the window must not commit over the commit of the terminal: Some(Committed …)» |
| 9 | `markers.rs`: длина маркера из `conflict-marker-size` | `git7_the_markers_are_the_ones_git_writes_in_the_window_commit`, юнит `git7_the_markers_of_a_conflict_are_the_ones_git_writes` | «refused for b.txt, not Some(Committed …)» |
| 10 | `git add` Continue с `GIT_LITERAL_PATHSPECS=1` | `git7_continue_takes_the_paths_of_the_conflict_as_paths` | «the merge has the conflicted files only: left "b.txt\npages/[id].tsx\npages/i.tsx"» |
| 11 | `commits_all`: только merge, rebase, cherry-pick, revert | `git2_a_commit_during_a_bisect_commits_what_is_chosen` | «a.txt was left out: left "a.txt\nfix.txt"» |
| 12 | Настоящий индекс — и по путям, которые изменил коммит | `git2_a_file_a_hook_added_is_in_the_index_as_in_the_commit` | «the index has what the commit has: left "MM b.txt"» |
| 13 | Остановка записи после вопроса (`git.confirm-stop`), очередь свободна, `SIGTERM` | `git4_a_hook_that_does_not_end_is_stopped_after_a_question` | «the operation did not end» (хук на 60 с не остановлен) |
| 14 | Abort спрашивает (`git.confirm-abort`) | `git7_abort_asks_first`; обновлены `stash::git7_continue_and_abort_a_merge`, `…_a_rebase` | «left [] right ["show-list git.confirm-abort merge center"]» |
| 15 | `names.rs`: статусы — именами диска, основа — именем индекса | `git1_a_name_in_nfd_has_its_status_and_its_base`, юнит `git1_the_names_of_one_file_fold_alike` | «the statuses are ["café.txt modified"], expected ["cafe\u{301}.txt modified"]» |
| 16 | Короткое имя ветки, только если оно её и называет | `git4_merge_of_a_branch_with_a_tag_of_its_name_merges_the_branch` | «left "git.merge-up-to-date: main has every commit of feature already"» |
| 17 | То же правило маркеров: строка `=======` — текст | `git7_the_markers_are_the_ones_git_writes_in_the_window_commit`, `git7_continue_takes_the_paths_of_the_conflict_as_paths`, юнит `git7_the_markers_of_a_conflict_are_the_ones_git_writes` | Юнит: «a heading of Markdown» (старое правило `line == "======="`) |
| 18 | То же, что 15 | `git1_a_file_renamed_by_case_has_its_status_and_its_base` | «the statuses are ["src/Main.ts modified"], expected ["src/main.ts modified"]»; основа — «left None» |
| 19 | Подтверждена: `shift` расширяет старую сторону | приложение `vcs::git1_a_revert_before_the_comparison_brings_back_the_lines_an_edit_took` | «the change goes back with the unchanged lines the edit took: left "let a = 1;\nlet added = 0;\nlet c = 3;\n"» (до правки; с половиной правки — без `let b = 2;`) |

Тест F19 воспроизводит находку так: `Changes::compare_as_a_big_text()` (приём шага 4) откладывает сравнение до паузы набора, часы теста не двигаются; правка заменяет три строки (неизменённая, группа, неизменённая) одной; Revert Change до сравнения.

## Проверки

| Что | Команда | Итог |
| --- | --- | --- |
| Плагин git целиком | `builtin` — `git::` | 111 проходят, 2 пропущены, как были (новых 20 в `review.rs`) |
| Юнит-тесты плагина | `cargo test -p webcyclone-builtin-git --lib` | 85 |
| Процессы ядра | `cargo test -p webcyclone-core --lib processes` | 35 (новых 2) |
| `line_changes` | `cargo test -p webcyclone-core --lib line_changes` | 7 |
| GPUI-тесты: диалог, F19 | `SEED=1,7,42,1000,31337` | 10 из 10 |
| Тесты замков (pull, checkout, хук) | 5 прогонов подряд | 5 из 5 |
| Мутации | 26 мутаций, по одной на проверку | все роняют свой тест с сообщением из таблицы |
| Политики | `cargo test -p webcyclone-app --test policy` | 43 (текстовая политика диска поймала `refs::` — исправлено) |
| `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -D warnings` | — | чисто |
| `sh scripts/ci.sh` перед коммитом исправлений | три прогона | 1-й: 10 `lsp acceptance::*` — загрузка TypeScript в свежий `target/tmp` этой рабочей копии («curl: (56) Failure writing output»), не связано с правками; 2-й: все 2012 тестов прошли, упала сборка тестов приложения без плагина git (AR-1) — новый тест закрыт признаком `builtin-git`; 3-й: все шаги прошли, 2012 тестов |
| `git merge main` (станция шага 11) | конфликты в `lib.rs` и `operations.rs` плагина — обе стороны добавили, взяты обе; размер массива уведомлений — 47; `generated.rs` перегенерирован, совпал | — |
| Второй `git merge main` (исправления проверки B) | без текстовых конфликтов; смысловой — в `child.rs`: проверка B сделала `SIGKILL` в `finish_hang_up` только для групп терминала, а через эту функцию идёт и `SIGKILL` после `SIGTERM` обычного процесса — без правки процесс, который ловит `SIGTERM`, не кончался бы. Правка при слиянии: группе не терминала `SIGKILL` шлётся по-прежнему; тесты процессов ядра — 36. Новой подделке службы процессов проверки B (`Silent` в `session.rs`) — пустая `finish_before_leaving` | `sh scripts/ci.sh`: 1-й прогон — `clippy` (подделка без функции); 2-й — все шаги прошли, 2051 тест |
| `sh scripts/ci.sh` перед коммитом первого слияния | два прогона | 1-й: упал только `application diff::ar4_show_diff_does_not_wait_for_git` («git works for 20 s», нагрузка 26–30) — нестабильный под нагрузкой из `docs/backlog.md` (2026-12-01), в одиночку проходит; 2-й: все шаги прошли, 2028 тестов |

## Что не исправлено полностью и почему

- **Выход, начатый системой** (Dock, конец сеанса): GPUI 0.3.14 не даёт отказаться от выхода, ждать нечем; записи получают `SIGTERM` — замков нет, файлы могут остаться наполовину. Backlog.
- **Откат во вкладке диффа неоткрытого файла (5)**: между сверкой текста плагином и чтением ядра в `documents.apply` остаётся миг — у неоткрытого файла нет версии в контракте. Закрыть совсем — правкой `documents.apply`. Backlog.
- **Коммит в терминале в миг между сверкой HEAD и стартом `git commit` (8)**: не отменить, но сказать — уведомление `git.commit-over-another`.
- **Push (1)**: refspec-и `remote.<имя>.push` не читаются. Backlog.
- **Имена (15, 18)**: пункты конфликтных файлов списка веток открывают имя индекса; статусы приводятся к именам диска не дальше 256 каталогов за обновление. Backlog.

## Вопросы владельцу

1. Правка контракта `processes.finish-before-leaving` и смысл конца процесса (`SIGTERM`, потом `SIGKILL`) — принять? Предел ожидания — 30 с (`finishing::LIMIT`).
2. Push туда, где `git push` отказал бы (`simple`, upstream другого имени): в ветку своего имени с `-u` — принять, или отказывать, как `git`?
3. Update Project в две фазы меняет сообщение коммита слияния: «Merge remote-tracking branch 'origin/main'» вместо «Merge branch 'main' of <адрес>». Принять?
4. Вопрос перед остановкой записи и перед Abort — список с одним пунктом и Escape (как удаление stash) — до `dialogs.confirm` этапа 4. Принять?
5. Коммит, перед которым пришёл чужой коммит, — отказ `HeadMoved` (пользователь жмёт ещё раз), а не повтор сам. Принять?
6. Ветка, у которой есть метка того же имени: в сообщении слияния тогда «Merge branch 'refs/heads/feature'». Принять?

## Что нужно следующим шагам

- Второй проверяющий (процессы): правка `child.rs` — пункт 2 первого раздела.
- Приёмка этапа: сценарный тест не менялся — новые команды `git.stop-confirmed` и `git.abort-confirmed` с обязательным параметром, это не действия Find Action; уведомление `git.cannot-cancel` убрано.
