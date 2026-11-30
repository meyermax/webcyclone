# Этап 3, шаг 7: ветки и сеть

Дата: 2026-12-01. Станция «Ветки и сеть», ветка `s3-branches`: коммиты `e2425de` (работа), `ea411dc` (`git merge main`: влита станция «Git в редакторе») и коммит этого отчёта. Требования: GIT-4, GIT-5, UI-7, AR-1, AR-3, AR-4, AR-5, SEC-2, REL-1, QA-3, QA-4. Причины решений — `docs/decisions/0057-branches-and-network.md`.

## Сначала: контракт

**Не менялся.** WIT, `generated.rs`, `CHANGELOG.md` — как в `0051`. Новых кодов ошибок ядра нет, `core::ErrorCode::ALL` не тронут: неизвестный список или вопрос — `contribution.unknown`, элемент строки состояния другого плагина — `contribution.foreign-id`, нет элемента — `status-bar.unknown`. В `GUIDE.md` — правила стороны ядра `pick-lists`/`dialogs`, строки таблицы служб, журнал `TestHost`. Точки «сохранить всё и дождаться» в контракте нет, и станция её не добавила (пункт 6, вопрос 1).

## Что сделано

1. **Сторона ядра `pick-lists` и `dialogs`** — `crates/core/src/pick_lists.rs` (`PickListService`: проверки и очередь, из любого потока), `Calls::pick_list_items` (предел команды, обрезка длинных подписей), `crates/ui/src/pick_lists/` (`PickListView`, `TextPromptView`, `connect`), `MainWindow::show_pick_list`/`show_text_prompt`/`close_shown`, строка состояния со всплывающим списком (`Popover` gpui-kit). Список — над элементом строки состояния своего плагина или по центру, «Loading…» до ответа без задержки ввода, фильтр ядра, закреплённые пункты, группы, Enter — команда пункта, Escape и щелчок мимо закрывают; вопрос — заголовок, поле с выделенным начальным текстом, ошибка под ним; снятый вклад закрывает. Подключено в `application.rs` вместо `NotConnected` (две строки и вызов `connect`), у каждого проекта своё; `TestHost` пишет показанное в журнал.
2. **Значок элемента строки состояния** — `ShownStatusItem.icon`, рисуется перед текстом цветом уровня.
3. **Элемент ветки `git.branch`** (`crates/builtin/git/src/actions.rs`): справа у края; значок ветки и имя; отделённая голова — 8 знаков id; идущие merge/rebase/cherry-pick/revert/bisect/am — «Merging main», «Rebasing topic» уровнем `warning`, подсказка — что сделать в терминале; впереди/позади upstream — `main ↑2 ↓1`, подсказка словами; нет репозитория — элемента нет. Обновляется из снимка состояния плагина после его чтения, без опроса.
4. **Список веток `git.branches`**: закреплённые New Branch…, Fetch, Update Project, Push; Local (текущая первой, «main (current)», upstream и стрелки в `detail`); Remote; пункт ветки — тот же список с её полным именем как контекстом: Checkout, New Branch from…, Merge … into …, Rebase … onto …, Delete. Читает `gix` на потоке плагина (`branches.rs`); подсчёт расхождений — не дольше 150 мс на список.
5. **Операции** (`operations.rs`): команда проверяет и ставит в очередь, фоновая задача `git.operations` выполняет по одной через очередь запусков шага 3; элемент `git.operation` (`busy`) говорит, что идёт, с прогрессом сети; fetch, pull, push отменяются щелчком по нему или действием Cancel Git Operation (ядро завершает группу). Создать — имя проверяется до запуска (правила `git check-ref-format --branch` через `gix-validate`, `-` в начале, `HEAD`, занятое имя и `a`/`a/b`), не принятое — тот же вопрос с набранным и ошибкой; новая ветка сразу текущая. Переключиться — локальная; удалённая — локальная того же имени с upstream. Удалить — `-d`, не слитая — отказ с объяснением. Merge, rebase, fetch (`--all --prune --porcelain`), pull (merge или rebase по настройке пользователя), push (к upstream; новой ветки — с `-u` на `origin`). Итоги — 45 уведомлений с текстами ресурсов и словами `git` под ними; конфликт — файлы и как продолжить или прервать в терминале. Проект не доверен — отказ с кнопкой Trust Project.
6. **Разбор `--porcelain`** push и fetch — `report.rs` (донор `push_report.rs` OpenIDEA: заголовок в файле, запись в `NOTICE`); число отправленных коммитов — `gix`. Каталог удалённого без прав на запись — «нет доступа» (`failure.rs`, две строки).
7. **Действия** реестра — Branches…, New Branch…, Fetch, Update Project, Push, Cancel Git Operation: в Find Action, без привязок (данных эталона нет — раздел «Привязки»), без репозитория у каждого своё сообщение; сценарный тест приёмки — 27 групп способов (было 24, `main` добавил одну).
8. **Ручка для тестов и следующих шагов**: `run::Queue::set_environment`, `Git::is_operating`; `Operation::Push` и `Git::enqueue` — для Commit and Push шага 6.
9. `docs/backlog.md` — шесть строк (принудительное удаление, переименование и удалённые ветки, `documents.save-all`, скрытие сведений, вопрос merge/rebase при расхождении, привязки).

## Пункт задания → чем проверено

Команды: ядро — `cargo nextest run -p webcyclone-core --features testing <имя>`; плагин — `-p webcyclone-builtin-git`; окно — `-p webcyclone-app --test application`; на настоящих репозиториях с голым репозиторием вместо сервера — `-p webcyclone-app --test builtin git::branching::`, `git::network::`; образцы контракта — `--test plugin_api stage3_tests::`.

| Пункт | Тесты | Результат |
| --- | --- | --- |
| 1. `pick-lists`: из любого потока, по порядку, проверки | `pick_lists::tests::git4_what_a_plugin_shows_goes_to_the_window_in_order`, `git4_a_list_or_a_prompt_that_is_not_there_is_an_error`, `git4_the_items_of_a_list_come_from_its_handler` | 3 из 3 |
| 1. Список над элементом, Enter — команда пункта, фильтр, действия ветки | `application pick_lists::git4_a_list_opens_above_the_status_item_and_runs_what_is_chosen` (образец `minigit`) | проходит |
| 1. Escape; без элемента — по центру | `pick_lists::git4_escape_closes_the_list_and_a_list_without_its_item_is_in_the_middle` | проходит |
| 1. «Загрузка», ввод не ждёт, закреплённые, группы, «ничего не совпало» (AR-4) | `pick_lists::ar4_a_list_says_that_it_loads_and_takes_what_is_typed_meanwhile` (плагин отвечает через 1 с) | проходит |
| 1. `ask-text`: повторный вопрос с набранным и ошибкой, выделение, Escape | `pick_lists::git4_a_prompt_asks_again_with_what_was_typed_and_why` | проходит |
| 1. Снятый вклад закрывает | `pick_lists::rel1_a_list_and_a_prompt_close_when_their_plugin_goes` | проходит |
| 1. Два окна двух проектов | `pick_lists::ui8_a_list_is_shown_in_the_window_of_its_project` | проходит |
| 1. Сборка без плагина git | `cargo nextest run -p webcyclone-app --locked --no-default-features --features builtin-lsp,builtin-project-tree,builtin-search,builtin-themes --test application --test plugin_api -E 'test(/pick_lists\|stage3_tests/)'` | 11 из 11 |
| 1. `TestHost` и образец | `plugin_api stage3_tests::git4_the_plugin_shows_the_list_of_branches_and_asks_for_a_name` | проходит |
| 1. `status.icon` | `status_items::tests::ui7_an_item_has_the_icon_the_plugin_gave`; в окне — снимки | проходит |
| 2. Элемент ветки: значок, команда, подсказка, следует за `git` вне приложения, отделённая голова, нет репозитория — нет элемента и сообщение | `git::branching::ui7_the_status_item_shows_the_branch_and_follows_it` | проходит |
| 2. Впереди/позади | `git::branching::git4_the_list_has_the_actions_and_the_branches_with_their_upstreams` (`main ↑1`), `git::network::git5_the_refusals_of_a_push` (`main ↑1 ↓1`), `git5_a_new_branch_and_its_push_with_the_upstream` (`feature ↑2` → `feature`) | проходят |
| 2. Merge/rebase идёт | `git::branching::git4_git7_merge_and_rebase_and_their_conflicts` («Merging topic», `warning`, «Rebasing topic») | проходит |
| 3. Список: действия, текущая, upstream, удалённые, действия ветки | `git::branching::git4_the_list_has_the_actions_and_the_branches_with_their_upstreams`; `actions::tests::git4_the_list_has_the_actions_then_the_local_and_the_remote_branches`, `git4_the_actions_of_a_branch_are_what_can_be_done_with_it`, `git4_the_upstream_has_arrows_for_what_is_ahead_and_behind` | проходят |
| 3. Тысячи веток | `git::network::git4_thousands_of_branches_do_not_slow_the_list` (3000 локальных и 3000 удалённых, `pack-refs`): пункты меньше 2 с в отладочной сборке | проходит; 6001 ветка за 23, 23 и 41 мс (три прогона `--no-capture`, отладочная сборка, load 46–54) |
| 4. Создать: проверка имени до запуска, повторный вопрос, от ветки | `branches::tests::git4_a_name_of_a_branch_is_checked_by_the_rules_of_git` (сверено с `git check-ref-format --branch` 2.50.1 на тех же именах), `git::branching::git4_a_new_branch_is_checked_by_name_and_becomes_the_current_one` | проходят |
| 4. Переключиться: локальная, удалённая с upstream; локальные изменения с файлами | `git::branching::git4_checkout_of_a_local_and_a_remote_branch_and_what_keeps_it_from_happening` | проходит |
| 4. Удалить: не слитая — отказ с объяснением; ветка другой рабочей копии | `git::branching::git4_delete_and_the_branch_of_another_working_tree` | проходит |
| 4. Merge, rebase, конфликты с файлами и советом терминала, rebase с незакоммиченным | `git::branching::git4_git7_merge_and_rebase_and_their_conflicts` | проходит |
| 5. Новая ветка и её push, upstream, сверка ссылок голого репозитория; повторный push с числом коммитов; «нечего отправлять» | `git::network::git5_a_new_branch_and_its_push_with_the_upstream` | проходит |
| 5. Отказ push: fetch first, non-fast-forward, хук сервера; fetch | `git::network::git5_the_refusals_of_a_push` | проходит |
| 5. Расхождение, конфликт pull (merge и rebase), удачный pull, «актуально», нет upstream | `git::network::git5_update_project_with_branches_that_diverged` | проходит |
| 5. Нет доступа (каталог без прав на запись), нет репозитория, хост недоступен (`ssh://127.0.0.1:1`), нужен пароль (`ssh`, который отвечает `Permission denied (publickey)`) — без вопроса | `git::network::git5_no_access_no_repository_no_host_and_no_password` | проходит |
| 5. Отмена push: элемент `busy` с командой отмены, группа (хук с `sleep 60`) завершена, сервер без изменений; «нечего отменять» | `git::network::git5_a_push_is_cancelled_with_its_group`; `operations::tests::git5_a_cancel_drops_the_run` | проходят |
| 5. Разбор `--porcelain` | `report::tests::git5_the_lines_of_a_push_are_read`, `git5_the_lines_of_a_fetch_are_read`; `failure::tests::git5_a_remote_without_the_rights_to_write_is_no_access` | проходят |
| 6. Правки открытого документа не теряются при переключении | `application branches::git4_a_checkout_keeps_the_edits_of_an_open_document_that_are_not_saved` (плагин git, настоящий `git`) | проходит |
| 7. SEC-2: список и элемент работают, записи и сеть — отказ с кнопкой доверия, хук не запущен | `git::branching::sec2_an_untrusted_project_lists_the_branches_and_writes_nothing` | проходит |
| 7. Нет `git`, старый `git` | `git::branching::git4_no_git_or_an_old_one_says_so` | проходит |
| 8. Действия в Find Action и в каждом месте, без репозитория — сообщение | `application scenario::*` (31 тест, 27 групп способов); `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` (шесть действий в списке «без сочетания» с причиной) | проходят |
| 9. AR-4: список и команды не держат поток, пока `git` работает (один поток плагина, хук push 3 с) | `git::network::ar4_the_list_and_the_commands_answer_while_git_works` | проходит |
| 10. QA-4 | `actions::tests::qa4_the_texts_of_the_branches_and_the_network_are_in_the_resources`, `policy strings::*` | проходят |
| 10. Снимки обеих тем | `docs/plans/stage-3/evidence/step-7-status-bar-{light,dark}.png`, `step-7-branches-{light,dark}.png`, `step-7-new-branch-{light,dark}.png` | раздел «Снимки» |
| AR-1, AR-3, Clippy, формат, `cargo deny`, лицензии | `sh scripts/ci.sh` | см. «Как проверено целиком» |
| Тесты падают, когда код сломан | `scratchpad/mutate.py`: правка во временной копии, прогон названного теста, возврат файла, сверка хеша; `git diff --stat` после — только намеренные правки | 37 из 37 (раздел «Мутации») |

## Мутации

37 поломок, по одной на новый тест; первым прогоном поймано 35. Две не пойманы, тесты усилены, обе пойманы повторным прогоном:

- без перехвата Escape в списке тот всё равно закрывался (его закрывают диалог и `Popover`); разница — при набранном тексте: первый Escape только очистил бы поле. Тест теперь набирает текст перед Escape (`one Escape closes it`);
- без `--track` при переключении на ветку удалённого upstream ставил сам `git` (`branch.autoSetupMerge` по умолчанию). Тест теперь ставит `branch.autoSetupMerge false`, как пользователь, который не хочет upstream сам собой (`no upstream configured for branch 'remote-only'`).

Сообщение теста ошибок служб было «unwrap_err on Ok» — заменено на `expect_err` с тем, чего ждали. Выборка того, что говорят упавшие тесты:

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Служба не ставит запрос в очередь | `git4_what_a_plugin_shows_goes_to_the_window_in_order` | `left: [] right: ["show-list a.branches - center", …]` |
| Значок элемента не передаётся | `ui7_an_item_has_the_icon_the_plugin_gave` | `left: None right: Some(Action(Branch))` |
| Якорь списка не учитывается | `git4_a_list_opens_above_the_status_item_and_runs_what_is_chosen` | `left: None right: Some("minigit.branch")` |
| Нет «Loading…» | `ar4_a_list_says_that_it_loads_and_takes_what_is_typed_meanwhile` | `left: ["[Fruits]"] right: ["[Fruits]", "(Loading…)"]` |
| Вопрос получает пустой текст | `git4_a_prompt_asks_again_with_what_was_typed_and_why` | `left: … "" … right: … "   " …` |
| Конфликт с диском не ставится (редактор) | `git4_a_checkout_keeps_the_edits_of_an_open_document_that_are_not_saved` | `the editor read the disk did not happen` |
| Элемент ветки не обновляется после снимка | `ui7_the_status_item_shows_the_branch_and_follows_it` | `shown` (элемента нет) |
| Подсчёт расхождений выключен | `git4_the_list_has_the_actions_and_the_branches_with_their_upstreams` | `… main (current) — origin/main …` без `↑1` |
| Имя не проверяется до запуска | `git4_a_new_branch_is_checked_by_name_and_becomes_the_current_one` | `left: [] right: ["ask-text git.new-branch-name \"a b\" error branches.errors.invalid", …]` |
| `-D` вместо `-d` | `git4_delete_and_the_branch_of_another_working_tree` | `left: "git.deleted: Deleted the branch unmerged"` |
| Без проверки доверия до операции | `sec2_an_untrusted_project_lists_the_branches_and_writes_nothing` | `git.fetch left: "git.no-remote" right: "git.failed.untrusted"` |
| Push без `-u` | `git5_a_new_branch_and_its_push_with_the_upstream` | `git ["config", "branch.feature.remote"] … ` (нет upstream) |
| Нет «нет доступа» для каталога без прав | `git5_no_access_no_repository_no_host_and_no_password` | `git.failed.remote-rejected: … (unpacker error)` |
| Отмена не смотрит флаг | `git5_a_push_is_cancelled_with_its_group` | `the operation did not end` |
| Список ждёт, пока идёт push | `ar4_the_list_and_the_commands_answer_while_git_works` | `the list and the commands took 3.088721542s` |
| Чтение веток медленнее 2 с | `git4_thousands_of_branches_do_not_slow_the_list` | `the items took 3.028446916s` |

## Снимки

Временный пример на `webcyclone_app::start` без активации приложения (не в коммите, по образцу `vcs_gutter` шага 4): репозиторий `shop` с `origin`, тремя локальными ветками, одной впереди. Приложение впереди до, во время и после запуска — `nodeterm` (проверено `NSWorkspace.frontmostApplication`): фокус не забран. Окно неактивного приложения закрыто другими и кадров от системы не получает, поэтому кадр рисуется явно (`Window::draw`) и снимок — кадр рендерера GPUI (`PICTURE … renderer`), а не `screencapture -l`; заголовок окна системы на нём свой, приложения. 1440 точек по ширине.

- `step-7-status-bar-*` — строка состояния: значок и `main ↑1` справа у края.
- `step-7-branches-*` — список над элементом ветки: закреплённые действия, Local с «main (current) — origin/main ↑1» и upstream у `feature/login`, Remote.
- `step-7-new-branch-*` — вопрос New Branch с набранным «feature login» и ошибкой «Git does not take feature login as the name of a branch…».

## Привязки клавиш

В данных эталона репозитория (`crates/core/keymaps/default-*.toml`, `docs/plans/stage-2/keymap-pending.toml`) нет ни одного действия веток и сети. По заданию — без привязок: `git.branches`, `git.new-branch`, `git.fetch`, `git.pull`, `git.push`, `git.cancel` записаны в `WITHOUT_SHORTCUT` теста раскладки с причиной, строка в backlog для шага 11.

## Новые зависимости

Нет. `cargo deny --locked check`: `advisories ok, bans ok, licenses ok, sources ok`. Донор — `push_report.rs` OpenIDEA @ `5006e19` (Apache-2.0), прочитан из открытого репозитория (разрешено `0049`), запись в `NOTICE`.

## Как проверено целиком

| Что | Команда | Результат |
| --- | --- | --- |
| До коммита работы | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1720 тестов прошли, 9 пропущены. Перед этим три прогона упали на моём: тест раскладки (действия без сочетания), текстовая проверка AR-3 (`refs::` содержит `fs::`, метод `.add(`), Clippy сборки без git (тестовый модуль без признака) — исправлено |
| Шаги AR-1 вручную | `cargo clippy -p webcyclone-app --no-default-features --features <все, кроме одного> --all-targets -- -D warnings` для каждого из пяти плагинов (через `sh`) | все пять проходят |
| После `git merge main` (конфликты: `keymap.rs` — список без сочетаний 28 + 6 = 34, `scenario.rs` — группы 26–27 поверх 25 от `main`, `TestHost` — `vcs` от `main` и мои `pick_lists`/`dialogs`) | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1754 теста прошли, 9 пропущены |
| Перед коммитом отчёта (с усиленными после мутаций тестами) | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1754 теста прошли, 9 пропущены |

Нестабильных тестов из записи backlog от 2026-11-30 в моих прогонах не было. Средняя загрузка машины — 20–100 (соседние станции).

## Что нужно следующим шагам

- **Шаг 6 (Commit and Push):** после коммита — `self.enqueue(operations::Operation::Push)` в том же крейте: push к upstream, у новой ветки с `-u`, прогресс, отмена, итог и отказы уведомлениями — готовы. `Operation` и `enqueue` сейчас видны в крейте (`pub(crate)`).
- **Шаг 8 (продолжить и прервать):** элемент ветки уже показывает идущую операцию уровнем `warning` с подсказкой терминала (`status.tooltip-merging`/`-rebasing`), уведомления конфликта — тоже; команды `git.continue`/`git.abort` можно добавить пунктами списка веток, пока `snapshot.operation` есть, и поменять подсказки.
- **Шаг 11:** привязки шести действий (раздел «Привязки»).
- Ручка тестов: `Queue::set_environment(…)` даёт запускам `git` конфигурацию теста; `Git::is_operating()` — идёт ли операция.

## Не сделано и не проверено

- Сохранение документов перед операцией, как эталон, — нет: в контракте нет точки «сохранить всё и дождаться» (вопрос 1). Правки не теряются молча (тест пункта 6); остаточный риск — Keep Changes после merge перезапишет слитое при сохранении.
- Принудительное удаление, переименование, удаление удалённой ветки, «умное» переключение со stash — backlog.
- Настоящий сервер, ssh-агент, связка ключей, Git Credential Manager — не проверено (сеть запрещена); вместо них голый репозиторий, `ssh` с закрытым портом и подставной `ssh` с отказом ключа.
- Каталог удалённого без прав на чтение `git` описывает как отсутствующий репозиторий — текст «не найден» говорит «или приложению нельзя его читать»; отдельной причины нет.
- Снимки — кадры рендерера, а не окна на экране (раздел «Снимки»); щелчок по элементу строки состояния настоящей мышью не проверен (нет «Универсального доступа»): в тестах — команда элемента.
- Linux и Windows — не проверено.

## Вопросы владельцу

1. **Сохранять ли документы перед переключением, merge, rebase, pull, как эталон.** Нужна точка контракта `documents.save-all: async func() -> result<_, api-error>` (сохранить всё с изменениями и дождаться записи, с форматированием) — правка WIT общая для всех станций. Без неё правки остаются в редакторе с полосой «файл изменился на диске» (Keep Changes / Reload from Disk). Рекомендую точку добавить на шаге 11 или отдельной правкой контракта.
2. **Привязки действий веток и сети**: данных эталона здесь нет. Брать из раскладки OpenIDEA на шаге 11 (как этап 2) или оставить без привязок?
3. **Уведомления об удаче** (push, fetch, pull, merge, удаление) остаются до закрытия: ядро не прячет сведения само. Нужно ли автоскрытие (свойство уведомления в контракте или правило ядра для `information`)?
4. **Checkout ветки удалённого**, когда есть одноимённая локальная, следящая за другой веткой: сейчас — молча на локальную. Спрашивать, как эталон?
