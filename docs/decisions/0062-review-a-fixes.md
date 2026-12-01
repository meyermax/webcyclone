# 0062. Исправления находок независимой проверки A этапа 3

Дата: 2026-12-01. Статус: принято станцией исправлений проверки A (ветка `s3-review-a`) по рекомендациям оркестратора; владелец может поменять каждое решение в месте, названном в таблицах. Находки — `docs/plans/stage-3/review-a-findings.md`, отчёт с тестами и мутациями — `docs/plans/stage-3/report-step-12-fixes-a.md`. Основа — `0049`–`0059` (не пересматриваются, кроме названного здесь). Требования: GIT-1…GIT-7, SEC-2, REL-1, AR-3, AR-4, UI-8, QA-4.

## 1. Контракт: одна функция и смысл конца процесса

**Правка WIT** (`crates/plugin_api/wit/processes.wit`, `generated.rs` — `sh scripts/update-plugin-api.sh`, журнал, справочник):

| Что | Почему | Где поменять |
| --- | --- | --- |
| `processes.finish-before-leaving(process, doing: message)`: процесс меняет файлы пользователя; перед закрытием проекта и перед выходом по команде приложение ждёт его конца до 30 с, показывает `doing` словами плагина и кнопку Close Now / Quit Now; Escape оставляет проект открытым | Без пометки ядро не отличит `git checkout` (оборвать — половина файлов) от сервера LSP (не кончится сам никогда); без текста плагина нельзя сказать, чего ждём | Предел — `crates/app/src/finishing.rs`, `LIMIT`; диалог там же |
| Конец процесса без псевдотерминала — `SIGTERM` группе, `SIGKILL` через 300 мс (при выходе — 30 мс); после конца лидера группа получает остаток этого времени, пока она есть | `git` на `SIGTERM` убирает `index.lock`; `git pull` выходит сразу, а его `git merge` — нет: `SIGKILL` группе сразу после лидера оставлял замок (найдено тестом) | `crates/core/src/processes/child.rs`: `TERM_GRACE`, `QUIT_TERM_GRACE`, `terminate`, `wait_for_the_group` |

Систему (Dock, конец сеанса) приложение остановить не может (GPUI 0.3.14 на macOS не даёт отказаться): тогда только `SIGTERM`, замков нет, но файлы могут остаться наполовину.

## 2. Плагин git: записи, отмена, Pull, Abort

| Решение | Почему | Где поменять |
| --- | --- | --- |
| Каждая запись очереди (`Access::Write`) помечается `finish-before-leaving` с текстом идущей операции («Checking out topic…»), без операции — «Git writes to the repository…» | Находка 4 | `crates/builtin/git/src/run.rs`, `Queue::run_as`, `Queue::set_doing` |
| Отменяются сразу fetch, push и загрузка pull. Операция, которая меняет файлы (checkout, merge, rebase, слияние pull, commit, stash, Continue, Abort), останавливается только после вопроса: элемент строки состояния и Cancel Git Operation показывают список `git.confirm-stop` с одним пунктом «Stop it: the files it changed so far stay as they are, half-changed»; Escape — работа идёт. Ответ называет номер операции: опоздавший ответ ничего не делает со следующей | Находки 3 и 13: вечный хук иначе держит очередь до выхода | `crates/builtin/git/src/confirm.rs`, `operations.rs` (`Operations::stop`, `set_cancellable`) |
| Update Project — две фазы: `git fetch <удалённый upstream>` (отменяется сразу), затем `git pull --no-edit . <отслеживающая ветка>` — та же логика `pull.rebase`, `pull.ff`, отказ при расхождении без настройки. Сообщение коммита слияния — «Merge remote-tracking branch 'origin/main'» вместо «Merge branch 'main' of <адрес>». Upstream-адрес без отслеживающей ветки — одним `git pull`, как раньше, но остановка — после вопроса | Находка 3: отмена обрывает только загрузку | `operations.rs`, `Git::pull`, `Git::upstream_of` |
| Abort (действие, пункт списка веток, кнопка уведомления о конфликте) спрашивает вторым списком `git.confirm-abort`: «Abort the merge: the resolved conflicts and the changes since it stopped are lost»; Escape — ничего | Находка 14; как удаление stash (`0059`) | `confirm.rs`, `conflicts.rs` (`conflict_command`) |
| Команды ответов (`git.stop-confirmed`, `git.abort-confirmed`) с обязательным параметром `operation` — не действия Find Action | Правило сценарного теста: действие делает видимое в каждом месте | — |

## 3. Push (находка 1)

`branches::push_target` — одно место:

- удалённый — `branch.<b>.pushRemote`, `remote.pushDefault`, `branch.<b>.remote`, иначе `origin` или единственный;
- ветка там — по `push.default` (нет настройки — `simple`): `upstream` — upstream; `simple` — upstream того же имени; `current`, `matching` и удалённый не upstream (форк) — ветка того же имени; `nothing` — отказ, как у `git push`;
- где `git push` отказал бы (`simple` и upstream другого имени, например `origin/main` у ветки, сделанной от него) — в ветку своего имени, которая становится upstream (`-u`); ветка без upstream — тоже `-u`;
- уведомление называет точную цель: «Pushed feature to the new branch origin/feature, which is its upstream from now on», «Pushed main to origin/main» (форк), «Pushed topic to upstream/main» (`push.default=upstream`);
- New Branch from `<удалённая>` — `git switch -c <имя> --no-track <удалённая>`; то же имя — `--track` (`operations.rs`, `Operation::Create`);
- refspec-и `remote.<имя>.push` не читаются — backlog.

Отвергнуто: отказ, как у `git push` (`simple`), — пользователь не понял бы, куда нажать; молча в upstream — находка.

## 4. Окно Commit

| Решение | Находка | Где поменять |
| --- | --- | --- |
| Временный индекс строится от id HEAD, записанного в начале хода записей; перед `git commit` HEAD сверяется, иначе отказ `HeadMoved` («Another commit came while this one was prepared…»), ничего не закоммичено; если коммит всё же лёг поверх пришедшего в тот же миг (окно — запуск процесса), уведомление `git.commit-over-another` | 8 | `commit/write.rs`, `commit_plan`, `commit_through` |
| После коммита настоящий индекс приводится к HEAD для выбранных путей и для всех путей, которые изменил коммит (`git diff-tree --root HEAD`), — в том числе добавленных хуком | 12 | `commit/write.rs`, `changed_by_head` |
| Группа знает свои строки в HEAD; исключённая группа, которой больше нет, передаёт исключение группе на её месте в HEAD (строки пересекаются или касаются) — правленный отладочный вывод остаётся вне коммита; на месте ничего нет — забывается | 7 | `commit/choice.rs`, `GroupKey::meets`, `left_out` |
| Во время bisect и `git am` окно работает как обычно; «всё и настоящим индексом» — только merge, rebase, cherry-pick, revert | 11 | `lib.rs`, `commits_all` |

## 5. Маркеры конфликта (находки 9, 17) — одно правило окна Commit и Continue

`crates/builtin/git/src/markers.rs`: файлы — записи индекса с конфликтом; длина маркера — атрибут `conflict-marker-size` (`git check-attr`), без него 7; файл с маркерами — когда строка начинает конфликт (`<` той длины, одна или с пробелом) и строка ниже его кончает (`>` так же). В файле на диске (`git grep -z -n` с буквальными путями) или в открытом документе. Строка из семи `=` (заголовок Markdown) — текст; маркер другой длины — текст.

## 6. Имена файлов (находки 15, 18)

`crates/builtin/git/src/names.rs` — одно место: два имени — один файл, когда равны после свёртки (NFC при `core.precomposeUnicode`, нижний регистр при `core.ignoreCase`). Статусы и файлы окна Commit получают имя диска, прочитанное службой `project.read-directory` (AR-3; не больше 256 каталогов на одно обновление статусов, дальше — имена git); основа, аннотации и дифф ищут файл диска в индексе под его именем там.

## 7. Остальное

| Находка | Решение | Где |
| --- | --- | --- |
| 2. SEC-2 | Имя фильтра или драйвера разниц не в UTF-8 нельзя подменить аргументом: чтение системным `git` недоверенного проекта с таким именем — отказ `Untrusted` с объяснением | `repository.rs` (`driver_names`), `run.rs` (`unnamed_programs`) |
| 5. Откат во вкладке | Откат неоткрытого файла сверяет его текст с тем, по которому считались строки; другой — `git.changed-meanwhile`, файл не тронут. Остаток: миг между чтением плагина и чтением ядра в `documents.apply` (у неоткрытого файла нет версии) | `diff/sides.rs`, `GitSource::revert`; `Revert::on` |
| 6. Stash | Apply — `git stash apply <id>`; Apply and Drop — apply по id и Drop; Drop берёт место, сверяет id, который назвал `git stash drop`, и чужую запись возвращает (`git stash store -m <её сообщение>`), до трёх раз | `stash.rs`, `drop_stash` |
| 10. Continue | `git add -A` конфликтных путей — с `GIT_LITERAL_PATHSPECS=1` | `conflicts.rs` |
| 16. Метка с именем ветки | Merge, Rebase и New Branch from получают короткое имя, если `gix` по нему находит эту ветку, иначе полное (`refs/heads/feature`; сообщение слияния тогда «Merge branch 'refs/heads/feature'») | `operations.rs`, `name_for_git` |
| 19. Откат на поле до сравнения | Подтверждена тестом. Правка, захватившая неизменённые строки над первой задетой группой и под последней, расширяет и старую сторону группы на столько же строк основы; откат до нового сравнения возвращает и их | `crates/core/src/line_changes.rs`, `shift` |
