# Этап 3, шаг 12: приёмка

Дата: 2026-12-01. Ветка `s3-review-a` (до работы влит `main`: исправления обеих проверок и нестабильного теста списка проектов). Задание: сценарные тесты критериев, таблица «требование → тест», проход в настоящем окне. Критерии — `docs/plans/stage-3.md`, разделы «Цель и приёмка» и «Как проверяются критерии приёмки».

## Первым пунктом: три ошибки продукта, найденные приёмкой (все исправлены)

1. **Во вкладке диффа коммита фрагмент нельзя было исключить с клавиатуры.** Флажок группы снимался только мышью; F7 переходил к группе, но ни одна клавиша её не снимала. Сценарий критерия 2 «только клавишами» без этого не проходит. Правка: `crates/builtin/git/src/views/diff.rs` — `DiffView::toggle_current_group`, Space в корне вида (без модификаторов, только во вкладке коммита, где группы выбираются) переключает текущую группу, как её флажок. Тест — приёмочный (ниже); мутация «Space не переключает» → `the second group of фигуры.ts is out`.
2. **Статус, остановленный новым до того, как задача начала работать в своём потоке, записывался как паника.** Плагин ставил `last_error = "reading the statuses panicked"` и не считал остановку (`stopped_in_a_row`). Задача, увидевшая флаг остановки ещё до начала, не отдаёт результата, а `read_statuses` принимал это за `worker::Gone`. Пользователю ошибка не видна (`last_error` читают диагностика и тесты). Но под потоком событий такие остановки не приближали предел `MAX_STOPPED`, после которого статус пропускается до конца. Нашёл приёмочный тест своей последней проверкой («the plugin read everything it tried»): **2 провала из 40** прогонов подряд. Правка: `crates/builtin/git/src/lib.rs`, `read_statuses` — `Gone` при поднятом флаге остановки считается остановкой. После правки — 0 из 40, затем 100 из 100 под `--stress-count` (раздел «Под нагрузкой»). **Детерминированного теста нет.** Окно гонки — между постановкой задачи в очередь и её началом в потоке `git.status`, и шва, чтобы его расширить, у плагина нет. Тест плагина с потоком изменений раз в 1 мс за 1,5 с на 3000 файлах не воспроизвёл ошибку в 3 прогонах из 3, поэтому в ветку не вошёл.
3. **Панель диффа писала «1 changes».** Видно на снимках push и окна Git. Правка: ключ `diff.count_one = "1 change"` (`crates/builtin/git/locales/en.toml`, по образцу `find.matches_one` редактора) и `DiffView::position` (текст панели, который рисует `toolbar`). Тест: `application diff::git3_show_diff_compares_the_document_with_head` теперь сверяет и текст; мутация → `left: "1 changes"`.

Ещё одна правка продукта — помощник для тестов и снимков, не ошибка: `TerminalWindow::point_of_cell` (`crates/builtin/terminal/src/views/mod.rs`, 9 строк) — точка окна в середине клетки экрана. Через неё приёмочный тест терминала подаёт настоящие события мыши с Cmd (наведение и щелчок через окно), а не вызывает методы вида.

Контракт (WIT), ядро, `third_party` и зависимости не менялись.

## Приёмочный тест критерия 2

`application acceptance_3::git2_git3_git4_git5_ui4_acceptance_two_files_one_group_a_new_branch_and_its_push`, `crates/app/tests/application/acceptance_3.rs` (≈1,2 с).

Тест лежит в бинаре `application`, а не рядом с `lsp acceptance` и `lsp acceptance_2a` этапов 2 и 2а: тем нужны настоящий сервер TypeScript и своя обвязка бинаря `lsp`. Критерию 2 нужен плагин `git` с видами и окно Commit, а они есть в обвязке `application`. Имя файла продолжает ряд `acceptance.rs`, `acceptance_2a.rs`.

Окружение: проект-репозиторий, у `main` upstream `origin/main` локального голого репозитория `origin.git` (вместо сервера). `git` теста с собственной конфигурацией и домом во временном каталоге — и в командах теста, и в запусках плагина (`git.queue().set_environment`). Проект доверенный.

Шаги — клавишами пользователя (сочетания шага 11, `docs/decisions/0061`):

| Шаг | Клавиши |
| --- | --- |
| Открыть `src/фигуры.ts` | Go to File (сочетание `ui.go-to-file`), «фигуры», ожидание строки Search Everywhere, Enter |
| Две несмежные правки | Go to Line «2», Enter, End, текст; Go to Line «9», … |
| Сохранить | Cmd+S (`editor.save-all`) |
| Третья правка во втором файле | Go to File «main.ts», строка 3, Cmd+S |
| Окно Commit, второй файл целиком вне коммита | Cmd+0; Down ×3 (`main.ts`), Space; Down (`фигуры.ts`) |
| Дифф с флажками, вторая группа вне коммита | Cmd+D; F7 F7, Space |
| Сообщение и коммит | Cmd+0, Tab в поле сообщения, текст по-русски; Cmd+K |
| Новая ветка | Alt+Cmd+N, имя `feature/приёмка`, Enter |
| Push | Cmd+Shift+K |

После каждого шага тест ждёт видимого состояния, не более 30 с. При неудаче он печатает изменения, строку окна Commit, вкладки диффа, уведомления, последнюю ошибку плагина и клавиши контекста.

В конце сверяется:
- коммит: `git -c core.quotepath=false show --format=%s --name-only HEAD` — сообщение и **только** `src/фигуры.ts`; `HEAD:src/фигуры.ts` — с первой группой, без второй;
- настоящий индекс и рабочее дерево: `git status --porcelain` = ` M src/main.ts`, ` M src/фигуры.ts` (невыбранное изменено и не в индексе); вторая группа осталась в файле;
- ветка: текущая — `feature/приёмка`, upstream — `origin/feature/приёмка`;
- голый репозиторий: `refs/heads/feature/приёмка` = `HEAD`, `main` = `HEAD~1` (туда ничего не ушло);
- уведомления: точные тексты — `git.committed: Committed <короткий HEAD>: …` и `git.pushed-new: Pushed feature/приёмка to the new branch origin/feature/приёмка, which is its upstream from now on`;
- `last_error` плагина пуст: эта проверка нашла ошибку 2.

### Проверка возвратом ошибок: по одной на шаг

Скрипт мутаций (в scratchpad, не в репозитории): замена в файле продукта → сборка → запуск теста с `--exact` → восстановление файла из копии.

Первый прогон второго теста показал ловушку: `shutil.copy2` возвращал старое время изменения, и cargo не пересобирал крейт после восстановления, так что мутации разных крейтов накладывались. Скрипт теперь трогает файл после восстановления. Оба списка пройдены заново на итоговом коде.

| Шаг | Мутация | Тест говорит |
| --- | --- | --- |
| 1. Space в дереве окна Commit | клавиша не `space` | `main.ts out, the cursor on фигуры.ts` (assertion) |
| 2. F7 к следующей группе | `go_to` всегда на первую | `the second group of фигуры.ts is out` |
| 2. Space во вкладке диффа (правка 1) | клавиша не `space` | `the second group of фигуры.ts is out` |
| 3. Сообщение | подписка поля сообщения убрана | `the commit did not happen; … refused: failures.empty-message …` |
| 4. Коммит выбранной группы | частичный коммит берёт весь файл | `exactly the first group` |
| 4. Настоящий индекс | после коммита индекс не возвращается | `what was not chosen stays changed on the disk and out of the index` |
| 5. Новая ветка | `switch -c` → `branch` (ветка не становится текущей) | `the new branch is the current one did not happen; …` |
| 6. Push делает upstream | без `-u` | `the push did not happen; … git.pushed-created: Pushed … to the new branch origin/feature/приёмка` — уведомление без upstream, тест ждёт точный текст |

Все 8 падают каждая на своём шаге.

## Второй приёмочный тест: терминал и npm (RUN-1…RUN-3)

У станций шагов 9 и 10 звенья сценария есть, но порознь:
- `application npm_real::run2_a_real_script_runs_through_the_shell_of_the_user_with_its_words_as_they_are` — настоящая оболочка с домом во временном каталоге, подставной `pnpm`, вывод и конец скрипта; строка выбрана щелчком;
- `npm_real::run2_rel1_a_real_script_ends_by_stop_and_by_ctrl_c` — Stop кнопкой окна, Ctrl+C;
- `npm::run2_a_script_runs_in_a_tab_of_its_name_and_is_busy_until_it_ends` — вкладка с именем скрипта, на подставных оболочках;
- `terminal::run3_a_path_in_the_output_opens_the_file_at_its_place` — путь в выводе, которую тест играет сам; наведение и щелчок — методы вида `point_with_cmd`/`open_link_at`;
- `terminal::run1_*` — вкладки и настоящая оболочка.

Дублировать их не стал. Добавлен один тест, который проходит сценарий целиком и закрывает недостающие звенья:

`application npm_real::run1_run2_run3_acceptance_a_script_a_path_in_its_output_stop_and_a_shell`, `crates/app/tests/application/npm_real.rs` (≈0,6 с):
1. Окно npm (его команда), скрипт `check` — **Down до строки, Enter** (у станции — щелчок).
2. Вкладка `[check*]` впереди, в выводе **настоящего** запуска через оболочку пользователя — `src/линия.ts:2:5 - error TS2322`; окно показывает скрипт идущим.
3. **События мыши окну:** `MouseMove` с Cmd над клеткой пути — подчёркнут ровно путь (`(строка, столбец, столбец + 16)`), когда ядро ответило, что файл есть. `MouseDown`/`MouseUp` с Cmd открывают `пакеты/веб сайт/src/линия.ts` на строке 2, столбце 5 (смещение 11). У станции эти звенья проходили через методы вида.
4. **Stop через Find Action** («Stop Script» первой строкой, Enter) при фокусе в окне npm с выбранной строкой. Вкладка `[check* ended None]`, окно не показывает скрипт идущим.
5. Alt+F12, **Cmd+T** — новая вкладка оболочки рядом с `[check ended None]`, впереди; команда `echo приёмка-$((40+2))` — вывод `приёмка-42`.

Подставной `pnpm` — в `bin` дома теста, `PATH` дают только файлы оболочки (`.zshrc`, `.bashrc`, `.profile`), как это делает `nvm`; сети и настоящего `npm` нет.

Мутации — все 6 падают, каждая на своём звене:

| Звено | Мутация | Тест говорит |
| --- | --- | --- |
| Вкладка с именем скрипта | `terminals.run("npm", …)` | `a tab of the name of the script, in front: [npm*]` |
| Cmd над путём подчёркивает | наведение с Cmd не ищет ссылку | `the path is not a link` |
| Cmd+щелчок открывает | щелчок с Cmd не открывает | `the file is not open at its place: None` |
| Столбец места | столбец без `- 1` | `the file is not open at its place: Some((…, 12))` |
| Stop | `npm.stop` не останавливает | `no "[check* ended None]" in 30 s: [check* ended Some(0)]` |
| Новая вкладка оболочки | `terminal.new-tab` ничего не делает | `no "[check ended None] [" in 30 s` |

## Под нагрузкой

Машину делили другие станции.

| Прогон | Итог |
| --- | --- |
| Тест критерия 2 подряд 40 раз, до правки 2 | 2 провала (`reading the statuses panicked`) |
| То же после правки | 0 из 40 |
| Тест критерия 2: два `cargo nextest run --stress-count 50` одновременно, рядом — тесты `builtin git::*` (111 тестов) | 100 из 100, load average 8–9 |
| Оба приёмочных теста: два `--stress-count 30` одновременно (каждая итерация — оба теста), рядом — `terminal::`, `npm::`, `commit::` | 60 из 60 итераций (120 прогонов), load average до 35,7 |
| Оба приёмочных теста с `SEED` = 1, 7, 42, 1000, 31337; тест диффа с `SEED` = 3, 99 | прошли |

## Тот же сценарий в настоящем окне

Пример `crates/app/examples/acceptance_3/main.rs` (`required-features`: git, npm, search, terminal):

```
cargo build -p webcyclone-app --example acceptance_3
WEBCYCLONE_CONFIG_DIR=<work>/config target/debug/examples/acceptance_3 <work> <light|dark> <pictures> -NSAppSleepDisabled YES
```

Как устроен прогон:
- Всё в `<work>`: проект, голый `origin.git`, конфигурация приложения, дом `git` и оболочек. `git` получает свою конфигурацию с фиксированными именами и датами (хэши одинаковы в обеих темах).
- Окно не берёт фокус: приложение не делает себя активным. Процесс запускался в фоне, ожидался по PID, после прогона `ps` пуст.
- Клавиши — те же сочетания, но подаются окну через GPUI (`Window::dispatch_keystroke`), а не системой. Команда окна npm, у которой нет сочетания, запускается так же, как её запускает Find Action. Cmd+наведение и Cmd+щелчок — события мыши окну через GPUI.
- В конце пример сверяет с `git` то же, что тест: коммит, файл в коммите, `status --porcelain`, upstream, ссылку и `main` голого репозитория.

Прогоны 2026-12-01: светлая и тёмная темы — по 6 строк `CHECK ok` и `DONE`.

Проект в примере — CSS и HTML (`стили/главная.css`, `index.html`, `package.json` со скриптом `check`), а не TypeScript, чтобы на снимках не было вопроса LSP о загрузке TypeScript.

Снимки — кадры рендерера (`render_to_image`), `docs/plans/stage-3/evidence/`:
- `acceptance-commit-{light,dark}.png` — окно Commit: «1 of 2 files chosen», `index.html` снят, у `главная.css` частичный флажок; вкладка диффа с флажком первой группы (строка 2) и снятым флажком второй (строка 8), «Change 2 of 2»; сообщение.
- `acceptance-push-{light,dark}.png` — уведомления «Committed 40bb4cc: Стили: поля страницы» и «Pushed feature/приёмка to the new branch origin/feature/приёмка, which is its upstream from now on»; ветка в строке состояния — `feature/приёмка`; окно Commit — «0 of 2», оставшаяся группа не выбрана; дифф — «1 change» (после правки 3).
- `acceptance-git-{light,dark}.png` — окно Git (Cmd+9) после того, как уведомления скрылись сами (10 с). Граф из двух коммитов; у нового — метки `feature/приёмка`, `main`, `origin/feature/приёмка`, у первого — `origin/main`; справа — изменённый файл `главная.css`, сообщение и автор.
- `acceptance-npm-{light,dark}.png` — окно npm: `check` с меткой «идёт»; терминал: вкладка `check` с выводом, путь `стили/главная.css:8:3` подчёркнут под указателем с Cmd, подсказка «Opens стили/главная.css:8:3»; после Cmd+щелчка редактор открыт на строке 8, столбце 3 (строка состояния `8:3`).

На снимках метка `main` стоит на новом коммите: сценарий коммитит в `main`, потом создаёт ветку. Локальная `main` впереди `origin/main` — так задан порядок шагов, push уходит только в новую ветку (`main` голого репозитория = `HEAD~1`).

### Клавиши через AppKit (`tests/system_keys`)

Тест не запускал: он идёт только с `--benchmark`. Новых случаев туда не добавлял.

По коду `system_keys` (`scenario.rs`, `shortcuts()`) он пробует каждое сочетание раскладки по умолчанию с Cmd или Ctrl в контексте без условия, редактора или tool window. Поэтому глобальные сочетания этапа 3 через AppKit уже проходят: Cmd+0, Cmd+9, Cmd+K, Alt+Cmd+K, Cmd+Shift+K, Cmd+T (pull), Alt+Cmd+N. Проект `alpha` там не репозиторий, так что проверяется, что команда дошла, а не что она сделала.

Не проходят через AppKit и стоит добавить отдельным сценарием:
1. Проект-репозиторий с двумя изменёнными файлами — сценарий критерия 2 событиями AppKit:
   - Cmd+0;
   - Down и Space в дереве окна Commit — клавиши без модификаторов, их ловит `on_key_down` вида, а не раскладка;
   - Cmd+D с условием окна Commit — сейчас `NOT TRIED`;
   - F7 и Space во вкладке диффа (правка 1);
   - Tab к полю сообщения, ввод по-русски через `insertText`;
   - Cmd+K, Alt+Cmd+N с именем, Cmd+Shift+K в локальный голый репозиторий.
2. Терминал:
   - Alt+F12 (без Cmd — в обход `is_shortcut`);
   - Cmd+T, Cmd+W, Cmd+} и Cmd+{ с условием вида терминала (`terminal && !editor && !view`, сейчас `NOT TRIED`);
   - Ctrl+C доходит до оболочки, а не до Copy;
   - Cmd+C копирует выделение.
3. Cmd+щелчок по пути в выводе — событие мыши AppKit (`NSEvent` `leftMouseDown` с флагом Command). В `system_keys` мыши пока нет.

## Слияние с исправлениями третьей проверки и взгляд на них

Дата: 2026-12-01, после приёмки. В ветку влит `main` с исправлениями проверки C (слияние `3fca1a5`, решение `docs/decisions/0064-review-c-fixes.md`). Затем её правка в коде git прочитана глазами автора исправлений проверки A. Гипотезы «как это сломать» проверялись тестами на временных репозиториях: `crates/app/tests/builtin/git/look_c.rs`, 7 тестов.

### Слияние

- Текстовых конфликтов нет. Смысловой — один: мой слушатель Space во вкладке диффа (правка 1 приёмки) был на `cx.listener`, а ограда проверки C (Clippy и тест `policy/view_listeners.rs`) запрещает его в видах плагинов. Переведён на `guarded_listener(cx, "views/diff.rs listener", …)`, как остальные слушатели вида. Правка вошла в коммит слияния `c9548a0`.
- После слияния:
  - оба приёмочных теста и тесты политики (48) проходят;
  - пример `acceptance_3` в обеих темах: 6 из 6 `CHECK ok`, `DONE`; снимки по содержанию не изменились, оставлены прежние;
  - `sh scripts/ci.sh`: `all steps passed`, 2076 тестов.

### Что прочитано и чем проверено

| Место | Что проверено | Итог |
| --- | --- | --- |
| `commit/choice.rs` — правила `resolve`, `after_commit`, «не решено» | По коду: четыре правила, «касание» старых строк, сдвиг мест после коммита части файла, `nth` одинаковых групп | Ошибок не нашёл. Правила осторожны: в сомнительном случае группа «не решена», коммит ждёт пользователя. Новых проб не писал — правила покрыты тестами проверки C и юнит-тестами `choice.rs` |
| `operations.rs` — вторая фаза Update Project | По коду и по `git pull` (`builtin/pull.c`). Точку развилки `git pull` ищет до загрузки, приложение — после. Результат тот же: `--fork-point` берёт самую новую запись журнала отслеживающей ветки, которая предок HEAD, а вершина после force push им не является | Ошибок не нашёл; тест проверки C сверяет с настоящим `git pull` в четырёх режимах |
| `operations.rs` — push «как сам `git push`» | По коду | Согласно `0064`. Мелочь, не исправлял: когда `git push` по refspec удалённого шлёт несколько веток, уведомление называет только первую |
| Пометка задачи `background.finish-before-leaving` | По коду: `writes()` у всех операций, кроме Fetch, Push и первой фазы Pull, в том числе у `RepairIndex`; общий конец `operation_over` снимает пометку | Ошибок не нашёл |
| `repair.rs` — метка `WEBCYCLONE_COMMIT_HEAD` и починка индекса | Пробы ниже | **Три ошибки, исправлены** |

Пробы починки индекса. «Срез» коммита в них — как у проверки C: обёртка `git` задерживает чтение после `git commit` окна, и плагин снимается во время задержки.

| Гипотеза | Тест (`builtin git::look_c::…`) | Итог |
| --- | --- | --- |
| Починка сбрасывает то, что пользователь проиндексировал сам после обрыва (тот же файл в своей версии, другой файл) | `git2_the_repair_keeps_what_the_user_staged_after_the_cut` | Держится: `M  a.txt`, `A  c.txt` остались |
| Второе рабочее дерево: метка одного видна в другом | `git2_the_mark_of_a_linked_working_tree_is_its_own` | Держится: метка своя у каждого дерева, главное ничего не трогает, связанное чинит себя |
| Недоверенный проект запускает `git` для починки | `git2_sec2_the_repair_waits_for_the_trust` | Держится: ничего не запущено, после доверия — починка |
| Занятый `index.lock` | `git2_a_held_index_leaves_the_repair_for_the_next_opening` | Держится: ничего не сброшено, сказано почему, метка осталась, следующее открытие чинит |
| Коммит остановлен пользователем после `git commit` и до сброса индекса — в той же сессии | `git2_rel1_a_commit_stopped_before_the_index_is_set_has_it_set_in_the_same_session` | **Ошибка 1** |
| Индекс не удалось обновить (занят все три попытки), потом в той же сессии ещё один коммит окна | `git2_a_mark_left_by_a_commit_is_not_forgotten_by_the_next_commit` | **Ошибка 2** |
| После обрыва в терминале — переход на ветку от того же коммита и коммит там | `git2_the_repair_does_not_take_a_commit_of_another_branch_for_the_one_of_the_window` | **Ошибка 3** |
| Amend и rebase после обрыва | По коду, без теста | `git pull --rebase` и `git rebase` с таким индексом отказывают, пока пользователь его не поправит. Amend в терминале с неисправленным индексом откатывает коммит окна раньше любой починки — это сама находка 1 проверки C, починка после этого ничего не находит |

### Найдено и исправлено

1. **Остановленный коммит оставлял индекс «как до коммита» до следующего открытия проекта.**
   - Что было: Stop (после вопроса) во время чтения или сброса индекса после `git commit` — коммит есть, метка есть, `git status` — `MM a.txt`. Пользователю сказано только «The Git operation is stopped». Починка — лишь при следующем открытии проекта, а следующий `git commit` в терминале в той же сессии откатил бы коммит окна (тот же вред, что находка 1, другим путём).
   - Правка: `operations.rs` — после остановленного коммита операция `RepairIndex` ставится **первой** в очередь (`Operations::queue_first`), перед ждущими Checkout или Pull. Без метки она ничего не делает.
   - Без правки: `left: "MM a.txt" … the mark is there: true; told: ["git.stopped: …"]`.
2. **Метка коммита, у которого не удалось обновить индекс, затиралась следующим коммитом окна.**
   - Что было: занятый индекс — пользователю сказано «git reset -- a.txt», метка оставлена «для следующего открытия». Но следующий коммит окна ставил свою метку поверх, и `a.txt` первого коммита так и оставался `MM` без метки.
   - Правка: `repair.rs`, `repair_before_a_commit` — перед своей меткой коммит окна чинит индекс по уже стоящей и говорит об этом (`commit/write.rs`, `commit_through`).
   - Без правки: `left: "MM a.txt" … the mark is there: false`.
3. **Починка принимала коммит другой ветки за коммит окна и сбрасывала индексирование пользователя с ложным уведомлением.**
   - Что было: коммитом окна считался первый после метки на линии первых родителей HEAD. После перехода в терминале на ветку от того же коммита (`feature`, сделанную раньше) им становился коммит пользователя. Его файл, проиндексированный пользователем назад (`M  b.txt`), сбрасывался (` M b.txt`), а уведомление называло этот коммит «коммитом окна». Содержимое файлов не теряется, теряется индексирование пользователя.
   - Правка: `repair.rs` — после удачного `git commit` окно ставит вторую корневую ссылку `WEBCYCLONE_COMMITTED_HEAD` на сделанный коммит (`mark_committed`). Починка берёт его; если он не под HEAD (`merge-base --is-ancestor`), ничего не трогает и говорит `git.index-not-checked`. Обе ссылки снимаются вместе; старая ссылка коммита стирается перед новой меткой.
   - Догадка по линии HEAD осталась только для обрыва между `git commit` и этой записью (два процесса подряд).
   - Без правки: `left: " M a.txt |  M b.txt"`, `right: " M a.txt | M  b.txt"`, `git.index-repaired: … commit c91c0b3 …`. Без проверки «под HEAD» — `the user is told to look at git status: []`.

Тексты `git.index-repaired` и `git.index-not-checked` говорили «while the project closed». Теперь они называют любую причину: проект закрыт, коммит остановлен, индекс был занят другим `git`.

Проверка возвратом: 4 мутации (по одной на правку и вторая для третьей), все падают с сообщениями выше. `sh scripts/ci.sh` после правок: первый прогон упал на одном тесте ядра `processes::tests_terminal::run1_rel1_the_jobs_the_user_let_go_of_outlive_the_tab` («a plain job of zsh outlived the terminal», при нагрузке 70+). Это область, которую сейчас чинит станция `s3-review-c`, мои правки её не касаются. При нагрузке около 20 этот тест прошёл 5 из 5, второй полный прогон — `all steps passed`, 2083 теста. Под нагрузкой: два `--stress-count 10` новых тестов одновременно с прогоном всех 128 тестов `builtin git::` — 140 из 140 и 128 из 128 (load average 11–18).

### Оставлено вопросом

1. **Починка пишет в индекс пользователя без его действия** (решение проверки C — сказать после, с файлами). После правки 3 остаётся один неотличимый случай: после обрыва пользователь сам проиндексировал на том же пути версию «до коммита окна» — она будет сброшена к HEAD, а уведомление назовёт файл. Оставить «сказать после» или спрашивать перед починкой? Рекомендую оставить: случай редкий, и уведомление называет файлы.
2. **Обрыв между `git commit` и записью `WEBCYCLONE_COMMITTED_HEAD`** — коммит окна ищется по линии HEAD, как было в `0064`, со слабостью правки 3. Окно — один короткий процесс `git update-ref`.
3. Правка 3 меняет решение `0064` (раздел 2: «коммит окна — первый после метки на линии первых родителей HEAD»). Файл решения проверки C я не правил — нужна строка там или в следующем решении?

## Таблица приёмки

Тесты в таблице есть в коде и прошли 2026-12-01: `cargo nextest run --workspace -E 'test(/(^|::|_)(git[1-7]|run[1-3]|ui7)_/) | test(/acceptance/)'` — 363 из 363 (с идентификатором GIT, RUN или UI-7 в имени — 338). Полный список «тест — файл» по требованиям — `docs/plans/stage-3/report-step-12-acceptance-tests.md`. Здесь — число тестов, файлы и главные тесты.

Сокращения: «прил.» — `crates/app/tests/application/`, «плаг.» — `crates/app/tests/builtin/git/` (тесты плагина с ядром на временных репозиториях с `git` теста). Проверка А — `review-a-findings.md` (19 находок, исправлены, `0062`), проверка Б — `review-b-findings.md` (17 находок, `0063`).

| Требование или критерий | Тесты (имя, файл) | Чем ещё проверено | Что не проверено |
| --- | --- | --- | --- |
| **GIT-1** статусы в дереве и на вкладках, игнорируемые, отметки на поле, откат фрагмента | 68. Прил. `vcs.rs` (15): `git1_ui5_the_tree_and_the_tab_have_the_colors_of_the_statuses`, `git1_the_panel_of_a_change_reverts_it_in_one_step`, `git1_ui1_the_keys_go_to_the_changes_and_revert_one`, `git1_ar4_an_edit_moves_the_marks_at_once`; плаг. `status.rs` `git1_the_statuses_have_the_seven_states` (с игнорируемыми), `git1_a_stale_status_is_stopped_and_never_told`; `repository.rs` (8: worktree, пустой, оторванный HEAD, репозиторий выше проекта); `review.rs` (NFD, регистр); ядро `vcs_watcher`, `line_changes`, `version_control` | Снимки шага 4 (`step-4-core-vcs-*`); проверка А: находки 15, 18, 19 (NFD, регистр, откат после правки) | Настоящий системный наблюдатель `.git` в тестах приложения заменён тестовым: настоящий работал только в примерах (приёмочный: изменения дошли до окна Commit после Cmd+S). Подмодули и вложенные репозитории — вне этапа |
| **GIT-2** окно Commit: файлы и фрагменты, сообщение, Commit, Commit and Push | 32. **Приёмочный** `acceptance_3::git2_…`; прил. `commit.rs` `git2_ui2_the_window_the_keys_and_the_flags_of_a_difference_agree`, `git2_the_documents_of_the_chosen_files_are_saved_before_the_commit`; плаг. `commit.rs` `git2_exactly_the_chosen_group_is_committed_and_the_index_of_the_user_stays`, `git2_chosen_groups_of_crlf_no_line_break_cyrillic_program_and_rename`, `git2_the_refusals_of_a_commit_are_said_and_keep_the_message` (хук), `git2_commit_and_push_to_a_bare_repository_and_a_refused_push_keeps_the_commit`; `review.rs` (4) | Снимки шага 6 и `acceptance-commit-*`; замер окна Commit (шаг 6); проверка А: находки 7, 8, 11, 12 | Commit and Push: результат push сверяет тест плагина; в приложении команду запускает только `application scenario` (каждое действие во всех местах) — без сверки того, что ушло на сервер. Через AppKit — нет |
| **GIT-3** дифф в две колонки и в одну, следующее и предыдущее, откат | 52. Прил. `diff.rs` (8): `git3_show_diff_compares_the_document_with_head` (с «1 change»), `git3_a_revert_in_an_open_document_is_one_step_of_undo`, `git3_sec2_a_file_that_is_not_open_is_reverted_on_the_disk`; плаг. `view.rs` (10, в том числе 100 тысяч строк), `diff.rs` (CRLF, без перевода строки, двоичный, переименование); `git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes`; приёмочный (F7 и Space) | Снимки шага 5 и замеры (`step-5-diff-*`); проверка А: находка 5 | Правка текста в диффе и трёхсторонний merge — вне этапа |
| **GIT-4** ветки: создать, переключить, удалить, merge, rebase; список из строки состояния | 32. Плаг. `branching.rs` (6): `git4_a_new_branch_is_checked_by_name_and_becomes_the_current_one`, `git4_checkout_of_a_local_and_a_remote_branch_and_what_keeps_it_from_happening`, `git4_delete_and_the_branch_of_another_working_tree`, `git4_git7_merge_and_rebase_and_their_conflicts`; прил. `branches.rs` (4: сохранение документов перед checkout), `pick_lists.rs` (3); `network.rs` `git4_thousands_of_branches_do_not_slow_the_list`; приёмочный (Alt+Cmd+N) | Снимки шага 7; проверка А: находки 4, 13, 14, 16 | Интерактивный rebase, cherry-pick, reset — вне этапа |
| **GIT-5** push, pull, fetch с прогрессом и разбором ошибок | 28. Плаг. `network.rs` (5): `git5_a_new_branch_and_its_push_with_the_upstream`, `git5_the_refusals_of_a_push`, `git5_no_access_no_repository_no_host_and_no_password`, `git5_update_project_with_branches_that_diverged` (pull); `git.fetch` — в `git5_the_refusals_of_a_push` и `git5_no_access_no_repository_no_host_and_no_password`; `run.rs` (5: прогресс, отмена группы, окружение без вопросов); `review.rs` `git5_a_push_goes_where_git_push_goes`; приёмочный (Cmd+Shift+K, точная цель) | `acceptance-push-*`; проверка А: находки 1, 3 | **Push на настоящий сервер** (SSH, HTTPS, учётные данные) — по плану проверяет владелец; везде локальный голый репозиторий. Force push — вне этапа |
| **GIT-6** лог с графом, фильтры, изменения коммита; blame | 37. Прил. `git_log.rs` (4): `git6_the_window_git_shows_the_log_and_the_files_of_a_commit`, `git6_refresh_and_the_filter_of_a_branch`; плаг. `log.rs` (4: порядок `git log --topo-order`, фильтры по ветке и автору), `log_view.rs` (6: `ar4_git6_the_first_rows_show_while_the_rest_is_read`), `blame.rs` (3); граф — юнит-тесты `log/graph.rs` (8) | Замер шага 8 и шага 11 на 50 000 коммитов (`examples/git_log measure`: первые строки 618 мс, все 672 мс, кадры p99 2,06 мс, прокрутка p99 2,61 мс); снимки шага 8 и `acceptance-git-*`; проверка А: находка 2 (Annotate в недоверенном проекте, SEC-2) | Сворачивание длинных рёбер, граф шире 16 колонок — backlog |
| **GIT-7** stash; конфликт: файлы с маркерами, список, Continue и Abort | 15. Плаг. `stash.rs` (4): `git7_stash_apply_pop_and_drop`, `git7_continue_and_abort_a_merge`, `git7_continue_and_abort_a_rebase`, `git7_a_conflict_of_an_apply_is_told_with_its_files`; `commit.rs` `git7_a_merge_waits_for_its_conflicts_and_a_commit_ends_it`; `review.rs` (4: Abort спрашивает, маркеры, пути-шаблоны, Drop) | Снимки шага 8 (`step-8-stash-*`); проверка А: находки 6, 9, 10, 14, 17 | `git am` и `bisect` в конфликте, cherry-pick и revert с конфликтом — тестов нет (тот же путь, что merge; отчёт шага 8). Окно разрешения конфликтов — вне этапа |
| **RUN-1** вкладки, оболочка пользователя, каталог проекта, прокрутка, выделение, копирование и вставка | 38. Прил. `terminal.rs` (7): `run1_the_first_tab_runs_the_shell_and_the_shell_gets_the_keys`, `run1_rel1_the_real_shell_of_the_user`, `run1_rel1_tabs_and_a_shell_that_ended`, `run1_the_scrollback_and_the_second_screen`, `run1_copy_and_a_bracketed_paste`, `run1_the_input_method_composes_and_the_shell_gets_what_it_made`; `terminal_safety.rs` (2); ядро `processes::tests_terminal` (6); **приёмочный** `npm_real::run1_run2_run3_acceptance_…` (Cmd+T, команда, вывод) | Замер шага 11: набор при `yes` p99 3,27 мс, при `cat` p99 6,86 мс (пример, загрузка 34–40); снимки шага 9; проверка Б: находки 1–5, 8, 10–15, 17 | Клавиши через AppKit (Alt+F12, Ctrl+C до оболочки) — нет (`system_keys`, см. выше). Вопрос при закрытии проекта или выходе с идущей программой — нет (backlog, вопрос `0063`). Поиск в терминале — вне этапа |
| **RUN-2** окно npm, вложенные пакеты, запуск во вкладке, Search Everywhere; не в недоверенном проекте | 38. Прил. `npm.rs` (6): `run2_the_window_lists_the_packages_and_their_scripts`, `run2_a_script_runs_in_a_tab_of_its_name_and_is_busy_until_it_ends`, `run2_search_everywhere_finds_a_script_and_runs_it`, `run2_two_enters_on_a_script_run_it_once`, `sec2_a_script_of_a_project_that_is_not_trusted_does_not_run`; `npm_real.rs` (4, настоящая оболочка); плаг. `builtin/npm.rs` (8: вложенные и workspaces, сломанный `package.json`, менеджер по lock-файлу, `ar4_run2_thousands_of_packages`); **приёмочный** | Снимки шага 10 и `acceptance-npm-*`; проверка Б: находки 6, 9 | Настоящий `npm`/`pnpm`/`yarn` — нет (подставной; сети нет). Отладка скриптов — вне этапа |
| **RUN-3** пути со строкой и столбцом и ссылки открываются щелчком | 11. Прил. `terminal.rs` `run3_a_path_in_the_output_opens_the_file_at_its_place`; **приёмочный** (настоящий вывод, события мыши окну, место 2:5); `plugin_api stage3_tests::run3_a_link_of_the_terminal_opens_with_the_system`; юнит `links.rs` (5) | `acceptance-npm-*` (подчёркивание, подсказка, файл на 8:3); проверка Б: находки 1, 16 | Щелчок через AppKit — нет. Открытие URL системой — до службы `system.open-url` (браузер не открывался) |
| **Критерий 1**: требования GIT и RUN — тесты с идентификатором и строка таблицы | Таблица выше; список — `report-step-12-acceptance-tests.md` | — | — |
| **Критерий 2**: сценарий без терминала — тест на временном репозитории, клавишами и командами | **`application acceptance_3::git2_git3_git4_git5_ui4_acceptance_two_files_one_group_a_new_branch_and_its_push`** | 8 мутаций, 2×50 под нагрузкой, 5 значений `SEED` | Клавиши через AppKit — нет (`system_keys`) |
| **То же в настоящем окне** | Пример `acceptance_3` (6 сверок `CHECK ok` в обеих темах) | Снимки `acceptance-*` в обеих темах | Окно без фокуса: клавиши и мышь — через GPUI, не через систему (нет «Универсального доступа»). Push на настоящий сервер — владелец |
| **Критерий 3**: 50 тысяч коммитов не замедляют ввод | Косвенно: прил. `vcs::ar4_git1_a_big_text_is_compared_when_the_typing_pauses`, `ar4_git1_a_provider_that_hangs_holds_nothing`; плаг. `log_view::ar4_git6_the_first_rows_show_while_the_rest_is_read`, `network::git4_thousands_of_branches_do_not_slow_the_list`; игнорируемый `git::log::qa1_the_log_and_blame_on_the_repository_of_50_thousand_commits` | Замеры кадров лога на 50 000 коммитов (шаги 8 и 11, выше) | **Задержка ввода в репозитории 50 тысяч коммитов не измерена.** Сценарий `benchmark.sh` готов (шаг 11, столбцы 99–104 `trend.tsv` «typing 5k lines in a repository of 50k commits»), но строки тренда с ним нет: станциям запускать `benchmark.sh` нельзя. Нужен прогон на свободной машине. Порог памяти «с логом и терминалом» — вопрос 5 отчёта шага 11 (309 МиБ при пороге 300) |
| **Хвосты этапа 2**: четыре окна UI-2, ветка в строке состояния UI-7 | UI-2: прил. `commit.rs` `git2_ui2_…`, плаг. `commit_view.rs` `git2_ui2_the_keys_the_flags_and_the_buttons_of_the_window`, окна Git, Terminal, npm — тесты GIT-6, RUN-1, RUN-2. UI-7: плаг. `branching.rs` `ui7_the_status_item_shows_the_branch_and_follows_it`; приёмочный (`git.branch` = новая ветка) | Снимки всех четырёх окон в обеих темах (шаги 6, 8, 9, 10 и `acceptance-*`) | — |

## Проверки

| Что | Итог |
| --- | --- |
| Оба приёмочных теста, тест диффа | проходят; мутации — 8 + 6 + 1, все падают |
| Все тесты с GIT/RUN/UI-7/acceptance в имени (до слияния `main`) | 363 из 363 |
| Пример `acceptance_3`, обе темы | `DONE`, 6 сверок из 6; после прогонов `ps` — ни одного своего процесса |
| `git merge main` (отдельный коммит; дерево после слияния = `main`), затем `sh scripts/ci.sh` | `ci.sh: all steps passed`: 2054 теста прошли, 10 пропущены; `cargo deny`, лицензии, сборки и Clippy без каждого встроенного плагина (AR-1). Первый запуск остановлен мной: во время прогона поправил `read_statuses` (время статуса пишется только у статуса, который работал — `last_status_took` идёт в замеры), затем 20 итераций приёмочного теста и тестов статусов и второй полный прогон — с первого раза |

## Вопросы владельцу

1. **Space во вкладке диффа коммита** (правка 1) — выбран по образцу дерева окна Commit, где Space уже переключает флажок файла. Данные клавиш эталона на этот счёт я не сверял. Оставить Space?
2. **Задержка ввода при 50 тысячах коммитов** (критерий 3) — замера пока нет, нужен прогон `sh scripts/benchmark.sh` на свободной машине (≈25 минут).

## Что нужно дальше

- Оркестратору: случаи для `system_keys` (раздел выше) и прогон `benchmark.sh` для критерия 3.
- Push на настоящий сервер — владельцу, по плану.
