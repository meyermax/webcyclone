# Этап 3, шаг 3: основа git

Дата: 2026-11-30 — 2026-12-01. Станция «Основа git», ветка `s3-git-core`. Требования: GIT-1, GIT-7 (основа GIT-2…GIT-6), AR-1, AR-3, AR-4, SEC-2, REL-1, QA-3, QA-4. Причины решений — `docs/decisions/0053-git-core.md`.

## Сначала: контракт

**Не менялся.** WIT, `generated.rs`, `CHANGELOG.md` — как в `0051`; новых кодов ошибок ядра нет (неизвестный поставщик — прежний `contribution.unknown`). В `GUIDE.md` две строки: сторона `vcs.watch`/`event` готова.

## Что сделано

1. **Ядро: `vcs.watch` и `vcs-handler.event`** (`crates/core/src/vcs_watcher.rs`): каталоги, которые назвал поставщик, в том числе вне проекта; каталог, которого нет, — от ближайшего существующего выше, его появление и исчезновение — `rescan`; шаблоны `ignored`; склейка (`Notice::Vcs` в `call/notices.rs`), пауза 50 мс; потеря событий — `rescan` всех; снятый поставщик не слышит ничего. Служба приложения — `WatchingVcs { watcher, rest }` (`rest` — статусы и основы шага 4, пока `NotConnected`). Наблюдатель проекта о `.git` по-прежнему молчит.
2. **Плагин `crates/builtin/git`** (функция `builtin-git`, в `default`): `gix =0.91.0` с признаками `0050`, строка `ALLOWED_TO_PLUGINS`, ресурсы `locales/en.toml`, `forbid` и ограда Clippy как у всех встроенных.
3. **Репозиторий** (`repository.rs`): поиск без потока (`gix::discover::upwards`), открытие на потоке `git.read`; корень, каталог выше, `git worktree` (два каталога для `watch`), подмодуль, пустой, отделённая голова, проект без репозитория, появление и исчезновение. Снимок для следующих шагов: голова, upstream, впереди и позади, идущая операция. `gix` не запускает системный `git` и не берёт `GIT_*` окружения; репозиторию чужого владельца даётся `core.symlinks=true`, чтобы статус не создавал ссылку-пробу в рабочем дереве.
4. **Статус в фоне** (`status.rs`, `lib.rs`): поток `git.status`, `thread_limit = 3`, остановка устаревшего (не больше трёх раз подряд), прерванный не выдаётся; семь состояний, игнорируемый и неотслеживаемый каталог одной записью, переименование, конфликт; только файлы проекта, когда он — каталог репозитория.
5. **Основа файла** (`base.rs`): HEAD в рабочем виде через фильтры `gix`, `none` для неотслеживаемого, игнорируемого, двоичного, ссылки, подмодуля; пустые байты для нового в индексе; `bases-changed(None)` при смене коммита HEAD, репозитория или доверия. `annotations` — ошибка `git.no-annotations` («шаг 8»).
6. **Очередь системного `git`** (`run.rs`, `failure.rs`, `progress.rs`): одна запись за раз на репозиторий, чтения рядом с `GIT_OPTIONAL_LOCKS=0`, окружение таблицы 1.5, отмена группой, прогресс, 27 причин отказа типом со словами `git`.
7. **Какой `git`** (`program.rs`): настройка `git.path`, иначе Homebrew, затем `PATH`; наименьшая 2.41.0 (`fetch --porcelain`); нет или стар — одно уведомление на вид, исправленная настройка его убирает; ненайденный `git` ищется снова при следующем запуске; чтение `gix` работает.
8. **SEC-2** (вопрос 3, по рекомендации): одна функция `repository::reading`; в недоверенном проекте ни одной программы конфигурации репозитория — ни у `gix`, ни у чтений системным `git`; записи и сеть — отказ.
9. **Вопрос 4** (по рекомендации): чтение ничего не пишет в каталог git.
10. **Замер**: `scripts/make-big-repository.py` (перенесён из пробы, ссылки пробы поправлены), игнорируемый тест замера, числа ниже.
11. **Донор**: куски `cli.rs` и `write.rs` OpenIDEA с заголовками в файлах и записью в `NOTICE`; таблица ниже.
12. Тесты приложения, которые перечисляют плагины сборки и страницы настроек, знают `git`; шесть тестов на исполнителе GPUI с проектом внутри репозитория WebCyclone получили `allow_parking()` (`0053`, раздел 2). `docs/backlog.md` — четыре строки.

## Пункт задания → чем проверено

Тесты ядра — `cargo nextest run -p webcyclone-core --features testing <имя>`; плагина — `-p webcyclone-builtin-git`; на настоящих репозиториях — `-p webcyclone-app --test builtin git::` (системный `git` теста со своей конфигурацией во временном каталоге).

| Пункт | Тесты | Результат |
| --- | --- | --- |
| 1. `watch`, `event`: вне проекта, шаблоны, склейка, нет каталога, «перечитай всё» | `vcs_watcher::tests::git1_what_changes_in_a_watched_directory_is_told_relative_to_it`, `git1_a_directory_outside_of_the_project_is_told_by_the_name_it_was_given`, `git1_a_directory_that_is_not_there_is_watched_once_it_appears`, `git1_a_directory_that_disappears_and_comes_back_is_looked_at_again`, `ar4_a_burst_of_changes_is_a_few_events`, `rel1_lost_events_are_a_rescan_of_every_directory`, `git1_watch_replaces_the_directories_named_before`, `git1_a_change_in_two_named_directories_is_told_for_each`, `git1_only_a_registered_provider_watches`, `git1_the_service_watches_and_leaves_the_rest_to_another`; `call::notices::tests::git1_changes_of_the_directories_of_a_provider_are_joined`, `rel1_a_rescan_of_the_directories_covers_their_changes`, `ar4_too_many_paths_of_version_control_are_a_rescan`; наблюдатель проекта без `.git` — прежний `watcher::tests::pl6_git_and_the_temporary_files_of_the_application_are_left_out` | 13 из 13 |
| 2. Плагин, `gix`, `cargo deny`, AR-1 | `policy architecture::*`, `policy disk::*`; `cargo deny --locked check`; шаги AR-1 `scripts/ci.sh` | `advisories ok, bans ok, licenses ok, sources ok`; см. CI |
| 3. Репозиторий и снимок | `git::repository::git1_the_repository_of_the_root_is_found_with_its_state`, `git1_a_repository_above_the_project_is_found`, `git1_a_linked_worktree_is_found_with_both_of_its_directories`, `git1_a_submodule_is_a_repository_of_its_own`, `git1_an_empty_repository_has_a_branch_without_commits`, `git1_a_detached_head_is_told`, `git1_the_upstream_and_how_far_ahead_and_behind`, `git7_an_operation_in_progress_is_told`, `git1_a_repository_that_appears_and_disappears_is_followed`; `repository::tests::*` | 11 из 11 |
| 4. Статус в фоне | `git::status::git1_the_statuses_have_the_seven_states`, `git1_the_statuses_follow_the_files_the_index_and_head`, `git1_a_stale_status_is_stopped_and_never_told`, `git1_a_core_without_the_statuses_is_no_error`; `status::tests::*`; `tests::git1_a_change_of_git_is_read_again_where_it_matters` | 7 из 7 |
| 5. Основа | `git::base::git1_the_base_is_head_in_the_form_of_the_working_tree` (байт в байт с `git cat-file --filters`), `git1_the_bases_change_when_head_moves`, `git6_the_annotations_are_a_later_step`; `base::tests::*` | 4 из 4 |
| 6. Очередь | `git::run::git2_a_write_through_the_queue_adds_and_commits`, `git2_one_write_at_a_time_and_the_reads_beside`, `git5_a_cancelled_run_ends_its_group`, `git5_the_refusals_of_git_are_types`, `git5_push_has_progress_and_typed_refusals`, `git5_a_run_has_the_environment_that_asks_nothing`; `failure::tests::*` (тексты 30 сценариев пробы), `progress::tests::*`, `run::tests::*`, `worker::tests::*` | 20 из 20 |
| 7. Нет `git`, старый `git` | `git::run::git5_no_git_or_an_old_one_is_told_once`; `program::tests::*` | 3 из 3 |
| 8. SEC-2 | `git::trust::sec2_an_untrusted_project_runs_no_program_of_its_repository` (фильтр, драйвер разниц, `core.fsmonitor`, хук оставляют след; без доверия — ни одного; с доверием — все четыре); `run::tests::sec2_a_read_of_an_untrusted_project_runs_no_program_of_it` | 2 из 2 |
| 9. Ничего в `.git` при чтении | `git::trust::git1_reading_writes_nothing_into_the_directory_of_git` | 1 из 1 |
| 10. AR-4 и замер | `git::scale::ar4_the_calls_of_the_plugin_do_not_hold_a_thread_while_git_reads`; игнорируемый `qa1_the_status_and_the_base_on_the_repository_of_50_thousand_commits` | 1 из 1; числа ниже |
| QA-4 | `tests::qa4_the_texts_of_the_failures_are_in_the_resources`, `failure::tests::qa4_every_reason_has_a_text_with_its_data`, `policy strings::qa4_…` | проходят |
| Тесты падают, когда код сломан | Скрипт мутаций в scratchpad: правка во временной копии файла, прогон названного теста, возврат файла из копии, `git diff --stat` после — только настоящие правки | Ядро 12 из 12, плагин 22 из 22, тесты на настоящих репозиториях 11 из 11 — каждый падает с сообщением, что не так (примеры ниже) |

## Замеры

Репозиторий `python3 scripts/make-big-repository.py <dir> --commits 50000 --files 20000 --node-modules 30000` (69 с импорта); как в пробе: 20 изменённых файлов, 5 из них в индексе, 10 новых, `node_modules` на 30 000 игнорируемых файлов, без commit-graph. Команда: `WEBCYCLONE_BIG_REPOSITORY=<dir> cargo nextest run [--release] -p webcyclone-app --test builtin --run-ignored only qa1_ --no-capture`. Машину делили другие станции.

Отладочная сборка (`gix` в профиле dev без оптимизации), load 11–27:

| Что | Время |
| --- | --- |
| От старта задачи: поиск, открытие, снимок (впереди/позади без commit-graph), первый статус; 31 запись | 195–270 мс |
| Статус после изменения файла: от события до `set-statuses` / сам статус на потоке `git.status` | 61–117 мс / 60–91 мс |
| Основа `src/core/long-history.ts` (2679 строк, 108 КБ) | 3,4–5,9 мс |

Release (`--release`), load 34–55 — машину занимали другие станции, сравнивать с пробой (24 мс статус, 2–3 мс текст из HEAD при load 12–16) можно только по порядку:

| Что | Прогон 1 | Прогон 2 |
| --- | --: | --: |
| От старта задачи до первого статуса | 206 мс | 46 мс |
| Статус после изменения файла: от события / на потоке | 32–63 / 29–61 мс | 51–72 / 49–70 мс |
| Основа `long-history.ts` | 0,55–1,0 мс | 2,6–3,5 мс |

Ни одна из этих работ не идёт в главном потоке и не держит поток исполнителя (тест AR-4); приёмочный замер ввода с открытым репозиторием — шаг 11.

Мутации (что сломано → какой тест упал и что сказал), выборка:

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Шаблоны `ignored` не применяются | `git1_what_changes_in_a_watched_directory_is_told_relative_to_it` | `index.lock was told: ["vcs a.git changed .git:HEAD,index.lock,logs,…"]` |
| Нет наблюдения над каталогом выше | `git1_a_directory_that_is_not_there_is_watched_once_it_appears` | `the system watches [], expected [(<корень>, false)]` |
| Без паузы склейки | `ar4_a_burst_of_changes_is_a_few_events` | `10 events in 15ms, at most 2` |
| Окружение без `SSH_ASKPASS_REQUIRE=force` | `git5_every_run_has_the_environment_of_the_probe` | `SSH_ASKPASS_REQUIRE=force in [...]` |
| Две записи сразу | `git2_one_write_at_a_time_for_a_repository` | `in order` |
| `gix` не забывает программы недоверенного репозитория | `sec2_an_untrusted_project_runs_no_program_of_its_repository` | `no program of the repository ran: left ["clean", "smudge"]` |
| Отмена не убивает процесс | `git5_a_cancelled_run_ends_its_group` | `the condition did not become true` (`sleep` хука жив) |
| Чтение без `GIT_OPTIONAL_LOCKS=0` | `git1_reading_writes_nothing_into_the_directory_of_git` | `nothing changed in .git: left ["vcs listener.git changed .git:index,index.lock"]` |
| Уведомление о `git` каждый раз | `git5_no_git_or_an_old_one_is_told_once` | `told once: left Some(2)` |
| Основа на потоке статуса | `ar4_the_calls_of_the_plugin_do_not_hold_a_thread_while_git_reads` | `the base came in 2.006s, while the status waits for its filter of 2 s` |
| Флаг остановки статуса не смотрится нигде | `git1_a_stale_status_is_stopped_and_never_told` | `a status that was told is whole: left 0, right 3000` |

Две мутации сначала прошли незамеченными, и тесты поправлены: тест AR-4 просил основу уже после событий, которые останавливают статус (теперь основа — первой, пока статус ждёт фильтр); проверка флага статуса стоит в трёх местах (каждый элемент, ошибка, конец), и снятие одной из них тест не видит — это запас, снятие всех трёх он ловит.

## Новые зависимости

| Пакет | Версия | Лицензия | Сколько приводит | `cargo deny` |
| --- | --- | --- | --- | --- |
| `gix` (`sha1`, `status`, `revision`, `mailmap`, `parallel`, без признаков по умолчанию) | 0.91.0 | MIT OR Apache-2.0 | 71 новый пакет в `Cargo.lock` (54 `gix-*`, `clru`, `crossbeam-channel`, `dashmap`, `defmt` ×2, `defmt-macros`, `defmt-parser`, `faster-hex`, `lock_api` 0.5, `nonempty`, `parking_lot` 0.13, `parking_lot_core` 0.10, `prodash`, `redox_syscall` 0.9, `sha1dc`, `unicode-bom`, `unicode-normalization`); кода на C нет | `advisories ok, bans ok, licenses ok, sources ok`, исключений нет |

`THIRD_PARTY_LICENSES.md` пересобран `sh scripts/update-licenses.sh`.

## Донор

| Файл OpenIDEA (`5006e19`) | Что взято | Куда, что изменено |
| --- | --- | --- |
| `crates/ide-vcs/src/cli.rs` `RESTRICTED_CONFIG`, `VERIFIER_KEYS`, `restrict`, `filter_overrides_from` | Что чтение недоверенного репозитория не должно запускать; пустые фильтры | `run.rs` `RESTRICTED`, `VERIFIERS`, `arguments`: хуки — `/dev/null` вместо пустого `core.hooksPath`; пустые и `smudge`; драйверы разниц и `diff.external` — `/bin/cat` и `/usr/bin/true` (пустое значение `git` 2.50.1 пытается запустить — проверено); имена драйверов — из `gix` |
| `cli.rs` `suppress_credential_prompts`, `command` | Окружение без вопросов | `run.rs` `environment`: `SSH_ASKPASS_REQUIRE=force` вместо `never` (проба 1.5), убираются ещё девять переменных, `GIT_OPTIONAL_LOCKS=0` для чтений |
| `cli.rs` `spawn_reader` | Деление записей по `\r` и `\n` | `progress.rs` `Records`: части от службы `processes`, граница внутри записи или символа; запись разбирается в числа |
| `cli.rs` `failure`, `is_progress_line` | `CONFLICT` из stdout рядом с ошибками; строки прогресса прочь из текста | `failure.rs` `text` |
| `write.rs` `listed_files`, `overwritten_files`, `refused_untracked`, `branch_of_other_worktree` | Списки файлов и ветка рабочей копии из отказов | `failure.rs` — в причины `LocalChanges`, `UntrackedFiles`, `BranchInWorktree` |

Не взято: повтор при `index.lock` (backlog), `push_report.rs` (шаг 7), `bek.rs` (вопрос 1 `0050`).

## Что нужно следующим шагам

- **Шаг 4 и станция «Git в редакторе»:** при слиянии их служба `vcs` встаёт в `WatchingVcs.rest` (`application.rs`). Плагин уже зовёт `set-statuses` (снимок путей проекта), `bases-changed(None)` и отвечает `base`.
- **Шаги 6–8:** `webcyclone_builtin_git::with_handle` — `Git::snapshot()` (ветка, upstream, впереди/позади, операция), `target()`, `queue()`: `Queue::run`, `run_with_progress`, `GitRun { access: Read | Write | Network, arguments, input, environment }`; отказ — `failure::Failure { reason, text, code }`, текст для пользователя — `Failure::message()` (ключи `failures.*`). Команды — их; отказ записи в недоверенном проекте уже `Untrusted`, старый `git` — `TooOld`.
- Временный индекс коммита фрагмента (`GIT_INDEX_FILE`) — `GitRun.environment`, ставится после снятия чужого.

## Как проверено целиком

| Что | Команда | Результат |
| --- | --- | --- |
| Локальный CI до слияния | `sh scripts/ci.sh` | `ci.sh: all steps passed`; 1653 теста прошли, 9 пропущены; сборки и Clippy без каждого встроенного плагина и без всех (AR-1) прошли |
| `git merge main` (влита станция нативных представлений `0052`): конфликты в `application.rs` (строки `native_views` и `vcs` рядом) и `GUIDE.md` (таблица служб) — оставлено оба | `sh scripts/ci.sh` | `ci.sh: all steps passed`; 1680 тестов прошли, 9 пропущены |
| Тесты на исполнителе GPUI, которым дан `allow_parking()` | `SEED=1,7,42,1234,99999 cargo nextest run -p webcyclone-app --test window --test application -E 'test(/^app_/) | test(startup::ui2)'` | 8 из 8 при каждом |
| `cargo deny` | `cargo deny --locked check` | `advisories ok, bans ok, licenses ok, sources ok` |
| Лицензии | `sh scripts/update-licenses.sh`, затем `--check` в CI | файл пересобран, проверка прошла |

Нестабильных тестов из записи backlog от 2026-11-30 в моих прогонах не было.

## Не сделано и не проверено

- Стороны ядра статусов и основ — шаг 4 (так велит задание); на `TestHost` вызовы проверены записывающей службой.
- Настоящий сервер, ssh-агент, Git Credential Manager — не проверено (сеть запрещена); push, fetch, отказы — на локальном голом репозитории.
- `filter.<имя>.process` (LFS) и драйвер из конфигурации установки `git` в недоверенном проекте — не проверено (`0053`, раздел 7).
- Linux и Windows — не проверено.
- `git` из инструментов Apple без установленных инструментов (`/usr/bin/git` просит их поставить окном системы, если до неё дошёл поиск) — не проверено: на машине инструменты стоят.
- Круг «проба ссылок `gix` — событие — статус» в репозитории чужого владельца на практике не воспроизвёлся; защита (`core.symlinks=true` от API) проверена отдельной программой (`0053`, раздел 3).

## Вопросы владельцу

1. **Наименьший `git` — 2.41.0** (ради `fetch --porcelain`). `git` из инструментов Apple для Xcode 15 и 16 — 2.39.x (по памяти, не проверено; на этой машине `/usr/bin/git` — 2.50.1, Apple Git-155): у пользователя без Homebrew и без новых инструментов запись будет недоступна с понятным сообщением. Вариант: 2.39 и разбор обычного вывода `fetch`. Рекомендую 2.41.
2. **Вопрос 3 `0050` — недоверенный проект** сделан по рекомендации одной функцией `repository::reading`; другой ответ («не читать ничего») меняет её одну строку.
3. **Вопрос 4 `0050`** сделан по рекомендации: индекс не освежается — после массового изменения файлов каждый статус на 50 000 коммитов дороже, пока `git` пользователя не освежит индекс (проба: 380–520 мс).
