# Отчёт станции «окно Commit и Shelf» (шаг 6б, часть Г, UI-27)

Дата: 2026-12-20. Ветка `s6a-title` (до станции равнялась `main`, коммит `c3d865ff`). Запись решения — `docs/decisions/0153-commit-window-and-shelf.md`. План — `docs/plans/stage-6b.md`, дополнение от 2026-12-19, решения 56–60.

## Что сделано

1. **Вкладки Commit и Shelf в заголовке окна Commit** (решение 60) — механизмом `0150`; название окна отдельно не рисуется, когда его носит первая вкладка (правка ядра в `render_title`, вопрос 6) — в заголовке «Commit Shelf», как на снимке, а не «Commit Commit Shelf»; вид окна `CommitWindow` держит обе вкладки, ядро рисует их в заголовке, `ui.next-tool-window-tab` / `ui.previous-tool-window-tab` и их клавиши переключают, ключ контекста `tool-window-tab` — `commit` или `shelf`, выбранная вкладка помнится ядром между запусками. Команда **Show Shelf** (`git.show-shelf`, Find Action, без условия) показывает окно с фокусом во вкладке Shelf — и когда вида ещё нет.
2. **Полоса кнопок вкладки Commit**, как на снимке: Refresh; Rollback…; Show Diff; Shelve Changes…; | Group by Directory (нажата, когда по папкам), Select Opened File; | Expand All, Collapse All. Каждая — команда реестра, недоступная серая, подсказка с клавишами, значки из набора `0143` (где в контракте нет — gpui-kit). Полоса — `Toolbar` для чтения с экрана.
3. **Список изменений без папок** (решение 58): группы «Changes · N files», «Unversioned Files · N files»; строка — флажок, значок типа файла, имя цветом состояния, приглушённо папка от корня проекта, у переименованного «from …». Group by Directory — нынешнее дерево; выбор хранится в хранилище плагина у проекта и помнится между запусками. Флажки, счётчики, клавиши, Space, Enter и двойной щелчок — как были. Строки — с плашкой и отступами деревьев ядра (`0142`).
4. **Меню правой кнопки строки** (элемент `0147`): Show Diff, Jump to Source | Rollback…, Shelve Changes… | Refresh.
5. **Rollback** (новая команда, раньше отката файла не было): изменения под выбранной строкой (файл, папка, группа), только отслеживаемые, после подтверждения ядра; операция очереди, открытые документы сохраняются сначала. Изменённый, удалённый, в конфликте, старое имя переименования — к HEAD; добавленный и новое имя переименования — только вон из индекса, **файл остаётся на диске**. Во время merge/rebase — неактивен.
6. **Amend** (решение 59): флажок над полем; подставляет сообщение последнего коммита в пустое поле (или поверх прежней своей подстановки), выключенный возвращает прежнее; набранное человеком не трогает. Кнопки — Amend Commit, Amend Commit and Push. Коммит — `git commit --amend` через тот же временный индекс, с хуками; amend одного сообщения допустим. До первого коммита и во время merge/rebase/cherry-pick/revert — неактивен, причина в подсказке и в описании для чтения с экрана. Commit and Push с Amend — обычная отправка; отказ сервера — своё уведомление: на сервере коммит до правки, принудительно не отправляем, заменить — `--force-with-lease` в терминале.
7. **Вкладка Shelf** (решение 56): записи stash, новые первыми — сообщение, «on ветка», когда словами («Today 14:30», «Yesterday 20:05», старше — дата); запись раскрывается в свои файлы (имя цветом состояния, папка; неотслеживаемые из `-u` тоже). Полоса: Refresh; Unshelve, Unshelve and Drop, Drop…, Show Diff; Expand All, Collapse All; те же действия в меню правой кнопки. Конфликт применения — как у Unstash. Читается в фоне, когда плагин перечитывает состояние репозитория (как журнал и прочее), по Refresh и при показе. Пустой Shelf говорит, что сюда попадает отложенное кнопкой Shelve Changes и командой Stash Changes….
8. **Shelve** (решение 57): отмеченные файлы (`git stash push` с путями через вход, переименование — обоими путями, отмеченный неотслеживаемый — с `--include-untracked`); без отметок — все изменения отслеживаемых файлов; сообщение — из поля сообщения коммита, если не пусто, иначе поле ввода (пустое — сообщение git, как у Stash Changes…).
9. **Клавиши из данных раскладки** OpenIDEA (`NOTICE`): Rollback ⌥⌘Z / Ctrl+Alt+Z (`vcs.rollback`, в списке: в редакторе те же клавиши откатывают строки), Shelve ⌘⇧H / Ctrl+Shift+H (`vcs.shelveSilently`), Unshelve ⌥⌘U / Ctrl+Alt+U (`vcs.unshelveSilently`), Amend ⌃⌥M / Alt+M (`vcs.toggleAmend`), Show Diff в Shelf ⌘D / Ctrl+D, Jump to Source F4 и ⌘↓ / F4 (в данных — в коде дерева `src/ui/Tree.tsx`, не в раскладке). У Refresh, Group by Directory, Select Opened File, Expand/Collapse All, Show Shelf, Unshelve and Drop, Drop… в данных клавиш нет — строки в `WITHOUT_SHORTCUT` с причиной.
10. **Агенты** (`control_api::policy`, `docs/agent/closed.md` собрана заново): закрыты `git.rollback`, `git.drop-shelved` (спрашивают подтверждение) и `git.shelve` (берёт отмеченное человеком или открывает поле; агенту — `git.shelve-with-message` с `text` и `paths`); ответ `git.rollback-confirmed` закрыт как ответ подтверждения. Остальное открыто, как Apply Stash и прочие команды git этого рода. Новых прав и методов API управления нет.
11. **Тексты** — в ресурсах плагина; чтение с экрана: вкладки (`TabList`/`Tab` ядра), полоса `Toolbar`, строки `TreeItem` с описанием «состояние, папка», флажок Amend с причиной.
12. **Найдено и исправлено попутно**: после коммита через временный индекс сброс настоящего индекса шёл бы `git reset -q` **без путей**, когда путей нет (amend одного сообщения), — это сняло бы всё, что человек положил в индекс. Теперь без путей сброса нет (тест `ui27_amend_replaces_the_last_commit`, мутация M17).
13. **Снимки** (кадры отрисовщика, пример `commit_view tabs`, выдуманный проект `Shop`) — `docs/plans/stage-6b/evidence/commit-dark.png`, `commit-light.png`, `commit-tree-dark.png`, `shelf-dark.png`, `shelf-light.png`.

## Что соединить при слиянии с видом разницы (часть Д)

Окно открывает разницу так, как в `main` сейчас: строка Commit — `git.show-commit-diff` (`DiffKey::for_commit`), строка файла Shelf — `DiffKey::in_commit(<коммит записи или её неотслеживаемых>, путь, старый путь)` через `native-views.open`. Чтобы стрелки «предыдущий/следующий файл» шли по списку (решение 62), при слиянии нужно передать вкладке разницы список: для вкладки Commit — файлы строк в порядке показа (`State::rows()`, строки `RowKind::File`; в виде списка порядок — по имени), для Shelf — файлы раскрытой записи (`ShelfSource::files`). Места открытия: `Git::show_commit_diff` (`commit/commands.rs`), `Git::show_shelved_diff` (`shelf.rs`).

## Тесты и мутации

Все 27 мутаций убиты целевым тестом (скрипт станции: правка одного места, прогон одного теста, возврат файла из копии с новым временем; ни одна не «не собралась»). Пути — от `crates/builtin/git/src/`, кроме M27.

| № | Тест | Мутация (файл: было → стало) | Итог |
| --- | --- | --- | --- |
| M1 | `commit::tree::tests::ui27_the_list_has_the_files_by_name_without_directories` | `commit/tree.rs`: порядок по имени, затем пути → только по пути | упал |
| M2 | `commit::tests::ui27_amend_takes_the_last_message_and_keeps_what_was_typed` | `commit/mod.rs`: «поле пусто или прежняя подстановка» → всегда подставлять | упал |
| M3 | то же | `commit/mod.rs`: при выключении Amend возвращать прежнее, если в поле подстановка → никогда | упал |
| M4 | `commit::tests::ui27_reveal_expand_collapse_and_the_tab_asked_for` | `commit/mod.rs`: Select Opened File раскрывает папки файла → не раскрывает | упал |
| M5 | `commit::rollback::tests::ui27_a_rollback_deletes_no_file` | `commit/rollback.rs`: добавленный — только из индекса → и с диска | упал |
| M6 | `shelf::tests::ui27_the_message_and_the_branch_of_an_entry` | `shelf.rs`: «WIP: …» у записи без сообщения → без «WIP:» | упал |
| M7 | `builtin git::commit_window::ui27_the_list_has_the_name_the_directory_and_the_state` | `views/commit.rs`: папка рядом с именем только в списке → и в дереве | упал |
| M8 | `builtin git::commit_window::ui27_ui4_the_strip_runs_its_commands_and_grays_what_cannot_be_done` | `views/commit.rs`: Rollback доступен при отслеживаемом изменении → при любом | упал |
| M9 | `builtin git::commit_window::ui27_the_menu_of_a_row` | `views/commit.rs`: Jump to Source серый у удалённого файла → доступен | упал |
| M10 | `builtin git::commit_window::ui27_the_flag_amend_and_the_names_of_the_buttons` | `views/commit.rs`: при Amend «Amend Commit» → «Commit» | упал |
| M11 | `builtin git::commit_window::ui27_the_tabs_commit_and_shelf` | `views/commit_window.rs`: вкладка впереди сообщается плагину → не сообщается | упал |
| M12 | `builtin git::commit_window::ui27_the_shelf_lists_the_entries_and_their_files` | `views/shelf.rs`: Show Diff в меню записи серый → доступен | упал |
| M13 | то же | `views/shelf.rs`: Expand All плагина раскрывает записи → ничего | упал |
| M14 | `builtin git::commit_window::ui27_an_empty_shelf_says_what_comes_there` | `views/shelf.rs`: пустой Shelf говорит текст → пустой список | упал |
| M15 | `builtin git::commit_window::ui27_when_in_words` | `views/shelf.rs`: «Yesterday» → никогда | упал |
| M16 | `builtin git::commit::ui27_amend_replaces_the_last_commit` | `commit/write.rs`: `--amend` → (удалено) | упал |
| M17 | то же | `commit/write.rs`: без путей сброса индекса нет → `git reset` без путей (прежнее поведение) | упал |
| M18 | `builtin git::commit::ui27_a_push_of_an_amended_commit_is_refused_in_words_and_not_forced` | `operations.rs`: своё уведомление отказа у `PushAmended` → у `Fetch` | упал |
| M19 | `builtin git::commit::ui27_rollback_takes_the_changes_back_and_deletes_no_file` | `commit/rollback.rs`: добавленные без `--worktree` → с ним (файлы удаляются) | упал |
| M20 | `builtin git::commit::ui27_no_rollback_and_no_shelve_while_a_merge_waits` | `commit/commands.rs`: Shelve во время операции отказывает → (проверка удалена) | упал |
| M21 | `builtin git::shelve::ui27_shelve_puts_away_the_checked_files` | `stash.rs`: отмеченный неотслеживаемый → `--include-untracked`; стало: никогда | упал |
| M22 | `builtin git::shelve::ui27_unshelve_unshelve_and_drop_drop_and_the_difference_of_a_file` | `shelf.rs`: Unshelve — apply → pop | упал |
| M23 | `application commit_window::ui27_the_tabs_commit_and_shelf_in_the_title_and_show_shelf` | `commit/commands.rs`: Show Shelf просит вкладку Shelf → (удалено) | упал |
| M24 | `application commit_window::ui27_the_commands_of_the_tab_commit_from_find_action_the_keys_and_the_buttons` | `keys.rs`: клавиши строк — в списке `git-changes` → в `git-shelf` | упал |
| M25 | `application commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons` | `views/shelf.rs`: выбранная строка — `element` контекста → (удалено) | упал |
| M26 | `application commit_window::ui27_the_grouping_by_directory_is_kept_for_the_next_start` | `commit/commands.rs`: чтение `commit.grouped` из хранилища → «по папкам, только если хранилища нет» | упал |
| M27 | `application commit_window::ui27_the_tabs_commit_and_shelf_in_the_title_and_show_shelf` | `crates/ui/src/tool_windows/panel.rs`: имя не повторяется, если первая вкладка его носит → если не носит | упал |

## Перевод прежних тестов окна Commit

| Тест | Что изменилось | Что держит, как прежде |
| --- | --- | --- |
| `builtin git::commit_view::git2_ui2_the_keys_the_flags_and_the_buttons_of_the_window` | в начале `commit.set_grouped(true)`; вид открывается окном с вкладками (`CommitWindow`), берётся вкладка Commit | клавиши дерева по папкам, флажки, кнопки |
| `builtin git::commit_view::ar4_ui2_thousands_of_changes_draw_the_rows_in_sight_only` | сначала проверено число строк списка (1 + 10 000), затем `set_grouped(true)` и прежняя проверка дерева | только строки в поле зрения |
| остальные тесты `commit_view.rs` | вид — через `CommitWindow::commit_tab()` | без изменений |
| `application commit::git2_ui1_the_keys_of_show_diff_in_the_window_commit_show_its_change` | «down down» вместо «down down down»: в списке нет строки папки | Cmd+D во вкладке Commit |
| `application acceptance_3::git2_git3_git4_git5_ui4_acceptance_two_files_one_group_a_new_branch_and_its_push` (приёмка этапа 3) | «down down» вместо «down down down»: Changes, main.ts, фигуры.ts — без строки `src` | коммит одной группы, ветка, push |
| `application commit` помощники `view`, `summary` | вид — вкладка Commit окна; сводка для `State` сценария — то, что показывает вкладка впереди (`CommitWindow::describe`, у Shelf — «shelf: …») | — |
| пример `commit_view` | вид — через `CommitWindow`; новый режим `tabs` | прежние снимки шага 6 этапа 3 |

## Прогоны `ci.sh`

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` — копия с `--no-fail-fast` у `cargo nextest` (других отличий нет, убрана после), тулчейн тестов из брифа, `caffeinate -i`, отсоединённо.

1. Упал на clippy: в виде Commit — `Context::listener` (запрещён в плагинах; нужен `guarded_listener`). Исправлено (`cc415c22`).
2. Тесты: 3598 из 3600; упали приёмка этапа 3 (шла вниз по дереву папок: три строки до файла, в списке две) и QA-4 строк (четыре текста дерева больше не используются). Исправлено (`d57cc0cb`).
3. **Все шаги прошли**: тесты 3600 из 3600 (19 пропущены, как в `main`), документация, политика зависимостей, лицензии, модули, сборки и clippy без каждого встроенного плагина (коммит `d57cc0cb`). Нестабильных падений не было. Без `--benchmark` и тестов в настоящих окнах (они в `ci.sh` не входят без флага).

## Что не сделано и не проверено

- **Изменения последнего коммита в списке при Amend не показываются**: для этого разница и группы файлов должны считаться от HEAD^, а не от HEAD, а выбор групп (`0058`, `0064`) и вкладка разницы держатся HEAD. Недорого не делается.
- **Unstash Changes… не ведёт в Shelf** — остался списком выбора (почему — вопрос 1).
- **Rollback не удаляет добавленные файлы** даже по желанию человека (у эталона — флажок «удалить и файлы» в окне отката) — вопрос 2.
- **Shelve файла с частью групп откладывает его целиком**; частичного отложенного нет.
- **Unshelve строки файла применяет всю запись**: применения одного файла записи нет.
- Совпадение подстановки Amend с эталоном — по памяти станции, с кодом эталона не сверено.
- Настоящее окно на экране не смотрено (только кадры отрисовщика); клавиши Windows и Linux нажатием не проверены (проверены данными раскладки и тестом раскладки); Shelf с сотнями записей не мерился.
- Память выбранной вкладки между запусками для окна Commit отдельным тестом не проверена: это механизм `0150`, проверенный на окне Git (`tests/restore/tabs.rs`).

## Вопросы владельцу

1. **Unstash Changes… — список или Shelf?** (а) Оставить список выбора по центру, Shelf — отдельно (сделано: две команды не должны делать одно и то же — правило сценарного теста; список быстрее с клавиатуры); (б) Unstash показывает Shelf с выбранной новейшей записью, список убрать. Рекомендация: (а).
2. **Удалять ли добавленные файлы при откате?** (а) Нет, файл остаётся неотслеживаемым (сделано); (б) второй вопрос «Delete the added files too?» после подтверждения; (в) флажок в вопросе. Рекомендация: (а) до жалоб — удаление файла проекта у нас решает человек (`0147`).
3. **Изменения последнего коммита при Amend.** (а) Не показывать (сделано); (б) показывать только для чтения отдельной группой «In the last commit»; (в) как у эталона — список от HEAD^ с возможностью снять файл из коммита (правка модели выбора и вкладки разницы, дня два). Рекомендация: (б), если это нужно на деле; (в) — отдельным шагом.
4. **Частичное отложенное.** (а) Целиком (сделано); (б) отказ с объяснением, если у файла сняты группы. Рекомендация: (а).
5. **Клавиши Jump to Source** F4 и ⌘↓ взяты из кода дерева данных, а не из их раскладки. (а) Оставить; (б) убрать, как «чего в раскладке нет — без клавиши». Рекомендация: (а) — это поведение, которое данные описывают явно.
6. **Название окна в заголовке, когда первая вкладка носит его имя.** (а) Не рисовать (сделано, правка ядра; у окна Git не меняется); (б) рисовать всегда, как `0150` (заголовок «Commit Commit Shelf»); (в) переименовать первую вкладку в «Changes». Рекомендация: (а) — так на снимке.

## Что нажать в окне

1. Проект в репозитории с изменениями; ⌘0 — окно Commit: в заголовке Commit и Shelf, под ним полоса кнопок, список без папок.
2. Кнопка с папкой — список по папкам и обратно; закрыть и открыть проект — вид сохранился.
3. Выбрать файл: ⌘D — разница, F4 — файл в редакторе; ⌥⌘Z — вопрос Rollback.
4. Правая кнопка на строке — меню.
5. Флажок Amend — в поле сообщение последнего коммита; снять — поле пустое; кнопки называются Amend Commit…
6. Отметить пару файлов, вписать сообщение, ⌘⇧H — они отложены; вкладка Shelf (⌘} или щелчок): запись с сообщением, веткой и временем; раскрыть, выбрать файл — ⌘D; ⌥⌘U — применить.
