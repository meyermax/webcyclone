# 0061. Клавиши, настройки, замеры (шаг 11 этапа 3)

Дата: 2026-12-01. Статус: решения станции в пределах задания шага 11; вопросы владельцу — в отчёте `docs/plans/stage-3/report-step-11.md`.

## 1. Контракт

Одна правка WIT: `icons.action-icon` получил случаи `commit` и `history` (`icons.wit`, `sh scripts/update-plugin-api.sh`, журнал, справочник). Остальное — без правки контракта:

- сохранение перед операциями git — `documents.open-documents` и `documents.save` шага 6 (раздел 4): точка `documents.save-all` (вопрос 17 `0050`) не понадобилась;
- автоскрытие уведомлений — правило ядра по уже существующим полям `severity` и `actions` (раздел 6);
- `TERM_PROGRAM` — окружение, которое ядро готовит для псевдотерминала (раздел 3);
- блокировка загрузок — реализация `downloads` в ядре (раздел 8).

## 2. Сочетания клавиш (UI-1)

Источник — данные раскладки OpenIDEA того же коммита, что на этапе 2 (`5006e1934da26a991b6369120aef39681755a997`, `src/platform/keymaps`, Apache-2.0, `NOTICE`), клон только для чтения в рабочем каталоге станции. Действие данных сопоставлено с нашим по его смыслу в исходниках OpenIDEA (`src/features/vcs/actions.tsx`, `src/features/terminal/index.ts`): название, `keyWhen`, что оно делает.

| Наше действие | Действие данных | macOS | Windows и Linux | Условие привязки |
| --- | --- | --- | --- | --- |
| `git.toggle-commit-window` | `toolwindow.commit` | Cmd+0 | Alt+0 | — |
| `git.toggle-log` | `toolwindow.git` | Cmd+9 | Alt+9 | — |
| `git.commit` | `vcs.commit` | Cmd+K | Ctrl+K | — |
| `git.commit-and-push` | `vcs.commitAndPush` | Alt+Cmd+K | Ctrl+Alt+K | — |
| `git.push` | `vcs.push` | Cmd+Shift+K | Ctrl+Shift+K | — |
| `git.pull` (Update Project) | `vcs.update` | Cmd+T | Ctrl+T | `!terminal` |
| `git.branches` | `vcs.branches` | — (в данных нет) | Ctrl+Shift+` | — |
| `git.new-branch` | `vcs.newBranch` | Alt+Cmd+N | Ctrl+Alt+N | — |
| `git.show-diff` | `vcs.showDiff` | Cmd+D | Ctrl+D | `!editor && !view && tool-window != git.commit-window && tool-window != git.log` |
| `git.show-commit-diff` | `vcs.showDiff` | Cmd+D | Ctrl+D | `tool-window == git.commit-window && !editor` |
| `git.next-difference` | `diff.nextDifference`, `vcs.nextChange` | F7, Ctrl+Alt+Shift+↓ | то же | `view == git.diff && !editor && !tool-window` |
| `git.previous-difference` | `diff.prevDifference`, `vcs.prevChange` | Shift+F7, Ctrl+Alt+Shift+↑ | то же | то же |
| `editor.next-change`, `editor.previous-change` | `vcs.nextChange`, `vcs.prevChange` | Ctrl+Alt+Shift+↓/↑ | то же | как было (`0054`) |
| `editor.revert-change` | `vcs.rollback` | Alt+Cmd+Z | Ctrl+Alt+Z | как было |
| `terminal.toggle` | `toolwindow.terminal` | Alt+F12 | Alt+F12 | — |
| `terminal.new-tab` | `terminal.new` | Cmd+T | Ctrl+Shift+T | терминал |
| `terminal.close-tab` | `editor.closeTab` | Cmd+W | Ctrl+F4 | терминал |
| `terminal.next-tab`, `terminal.previous-tab` | `editor.nextTab`, `editor.prevTab` | Cmd+Shift+] и [ (`cmd-}`, `cmd-{`) | Alt+→, Alt+← | терминал |
| `terminal.copy`, `terminal.paste` | — (соглашение систем и терминалов) | Cmd+C, Cmd+V | Ctrl+Shift+C, Ctrl+Shift+V | терминал |

Сочетания станций «по памяти» (шаг 4: Next Change, Previous Change, Revert Change) совпали с данными — изменились только комментарии в `crates/core/keymaps`. Клавиши git — вклад плагина (`crates/builtin/git/src/keys.rs`), терминала — его `VIEW_KEYS`.

Без сочетаний, с причиной в `WITHOUT_SHORTCUT` (`crates/app/tests/application/keymap.rs`): в данных нет действий npm (`npm.toggle`, `npm.run`, `npm.stop`, `npm.refresh`), Fetch (`vcs.fetch` без клавиш), Annotate (`vcs.annotate` без клавиш), Branches на macOS, обновления лога, stash и unstash (`vcs.shelveSilently` — это shelf), Continue и Abort, отмены операции, режима диффа, отката группы во вкладке диффа (кнопка Revert Change эталона без клавиш), Include/Exclude All.

Конфликты и как решены:

- **Cmd+D**: в редакторе это дублирование строки (`code.duplicateLine`), у эталона Show Diff там не работает (`keyWhen` `!editorTextFocus && !diffEditorFocus && !vcsLogChangesFocus`). Условие `git.show-diff` повторяет это; в окне Commit те же клавиши — `git.show-commit-diff` (выбранное изменение), как у эталона.
- **Cmd+T**: в терминале — новая вкладка (`terminal.new` эталона с `keyWhen: terminalFocus`), иначе Update Project: у `git.pull` условие `!terminal`. На Windows и Linux Ctrl+T в терминале и так получает оболочка.
- **Ctrl+Alt+Shift+↓/↑**: на Windows и Linux в окне инструментов это размер окна; у переходов диффа условие `!tool-window`, как у `editor.next-change`.
- **Cmd+K, Alt+Cmd+N** и др. — свободны; Inline эталона (`refactor.inline`, тоже Alt+Cmd+N) в WebCyclone нет.
- **Правило терминала** (вопрос 10 `0050`): IDE берёт над оболочкой только привязки с контекстом `terminal` и всё с Cmd. Поэтому на macOS у вкладок терминала только сочетания с Cmd из данных (Ctrl+←/→ эталона уходят оболочке); на Windows и Linux Alt+←/→ данных стали привязками в контексте терминала и до оболочки не доходят.

**Найдено и исправлено:** привязки терминала `cmd-shift-]` и `cmd-shift-[` на macOS не срабатывали никогда: система сообщает Shift с не-буквой как набранный знак (`cmd-}`; `third_party/gpui-pre-macos/src/events.rs`), тестовая платформа GPUI сравнивает строки и этого не видела. Теперь `cmd-}`/`cmd-{` (так же, как `ui.next-tab` ядра), и тест `ui1_no_binding_on_macos_has_shift_with_a_key_that_is_not_a_letter` проверяет все привязки ядра и встроенных плагинов на macOS.

`git.commit` на Cmd+K: у эталона Commit… открывает окно Commit с фокусом в сообщении; наше действие коммитит выбранное, а с пустым сообщением показывает окно и говорит почему. Commit and Push — так же, как у эталона (с пустым сообщением — окно). Push эталона открывает диалог, наш — отправляет сразу (как и было до шага 11).

Сценарный тест требует, чтобы каждая привязка срабатывала хотя бы в одном его месте. Места «фокус в окне Commit» в нём нет, а новое место оплачивается каждым действием; поэтому `git.show-commit-diff` — в списке `PRESSED_ELSEWHERE` с тестом, который нажимает Cmd+D в окне Commit (`commit::git2_ui1_the_keys_of_show_diff_in_the_window_commit_show_its_change`).

## 3. Настройки (UI-6, RUN-1)

Плагин терминала получил пять настроек — страница Terminal окна настроек, поиск по ним, применение без перезапуска через `settings-handler`:

| Ключ | Тип, по умолчанию | Когда действует |
| --- | --- | --- |
| `terminal.shell-path` | текст, пусто = оболочка пользователя (`SHELL`) | новая вкладка и запуск скрипта npm |
| `terminal.shell-arguments` | список (в окне — через запятую), пусто | новая вкладка; оболочка остаётся оболочкой входа (`argv0` `-имя`) |
| `terminal.font-family` | текст, пусто = моноширинный шрифт редактора | следующий кадр |
| `terminal.font-size` | число 6–72, 0 = размер редактора | следующий кадр (сетка пересчитывается) |
| `terminal.option-as-meta` | да/нет, нет | следующее нажатие; на Windows и Linux Alt — Meta всегда |

Аргументы из настройки идут только оболочке вкладки; запуск скрипта (`-i -c`) их не берёт. `git.path` уже был: он на странице Git окна настроек, находится поиском, и смена без перезапуска проверена тестом шага 3 (`builtin git::run`); новый тест окна настроек проверяет обе страницы.

`TERM_PROGRAM=WebCyclone` и `TERM_PROGRAM_VERSION` = версия рабочего пространства ставит ядро (`processes/terminal.rs`) после снятия переменных чужих терминалов.

## 4. Сохранение перед операциями git (вопрос 17 `0050`)

Плагин git перед операцией, которая меняет рабочее дерево — Checkout, новая ветка от другой ревизии, Merge, Rebase, Update Project, Stash, Apply и Pop, Continue и Abort — сохраняет все открытые документы: `documents.save(open-documents)`. Сохраняются только документы с правками, как Save, с форматированием по настройке. Документ, который не записан, отменяет операцию до запуска `git`: уведомление `git.failed.not-saved` называет документ и причину, ветка прежняя, правка остаётся несохранённой. Коммит, как и раньше, сохраняет документы выбранных файлов сам; Fetch, Push, Delete и Drop ничего не сохраняют.

Следствие, как у эталона: сохранённая правка файла, который другая ветка меняет, — локальное изменение, и `git switch` отказывается его перезаписать (`git.failed.local-changes`); правка файла, одинакового в обеих ветках, переходит на ветку с рабочим деревом. «Умное» переключение со stash — в backlog (шаг 7).

Хватает ли `documents.save` со списком открытых: да. Документы вне проекта тоже сохраняются (так делает Save All эталона); отдельная точка `save-all` дала бы то же.

## 5. Значки окон Commit и Git

`action-icon.commit` — лист с загнутым углом и галочкой (`tool-commit.svg`), `action-icon.history` — три кольца на линии со строками текста рядом (`tool-history.svg`); рисунки свои, правила — `crates/ui/assets/icons/README.md`. У окна Git был значок ветки — его же показывает элемент ветки в строке состояния.

## 6. Уведомления (вопросы 19 и 28 `0050`)

- Правило ядра: `information` без кнопок скрывается через 10 с (`HIDES_AFTER`). Таймер держит главное окно; пока указатель над карточкой, таймера нет, после ухода — снова 10 с. Повторный `show` с теми же подстановками считает время заново (раньше он ничего не менял — для уведомлений, которые не скрываются, так и осталось). Предупреждения, ошибки и уведомления с кнопками не скрываются.
- История: в приложении её не было. Ядро хранит последние 100 показанных уведомлений (`NotificationStore::history`), включая скрытые; окна истории нет — строка backlog и вопрос владельцу.
- Show Diff в проекте без репозитория — предупреждение `git.no-repository-diff`, как у остальных действий git без репозитория, и никакой вкладки. Если поиск репозитория ещё не закончился за 2 с, вкладка открывается, как раньше, и сама говорит, что репозитория нет.

## 7. Замеры (QA-1)

`scripts/benchmark.sh` (пакет `webcyclone-app-benchmark`) получил после всех замеров этапа 2:

| Замер | Как | Порог (решение 2 плана этапа 2) |
| --- | --- | --- |
| Набор в файле 5 тысяч строк в репозитории 50 тысяч коммитов | `--benchmark git:typing:N:…`: приложение ждёт ветку в строке состояния, открывает окно Git (лог читается), набирает; программа замеров меняет `src/core/long-history.ts` репозитория дважды в секунду, статус перечитывается | p99 ≤ 8 мс |
| Набор при потоке в терминале: `yes` | `--benchmark stream:yes:typing:N:…`: окно Terminal с оболочкой, `yes` в своей вкладке через `terminals.run`, набор в редакторе | p99 ≤ 8 мс |
| То же: `cat` 100 МБ по кругу | `stream:cat:../stream.txt:typing:N:…` | p99 ≤ 8 мс |
| Старт в репозитории 50 тысяч коммитов | 20 запусков после трёх прогревочных | медиана ≤ 500 мс |
| Память с плагинами этапа 3 | `terminal:git:open:…`: репозиторий, файл 5 тысяч строк, лог, терминал с оболочкой; оболочка не считается | медиана ≤ 300 МиБ |

Набор — в активном окне, как остальные замеры набора (`--benchmark` проверяет, что окно активно и видно). Репозиторий делает `scripts/make-big-repository.py` один раз в кэш (`target/benchmark/repository-50000`, 44 с на этой машине); быстрый прогон берёт 2000 коммитов. Проект для потоков — проект этапа 1 с доверием (скрипт терминала запускается только в доверенном). Тренд получил 27 столбцов в конце строки (четвёртое поколение строк), заголовок `docs/benchmarks/trend.tsv` обновлён; строки с числами добавит прогон оркестратора.

## 8. Нестабильные тесты

- **`lsp acceptance::*` в свежем `target`**: причина в ядре, не в тестах. `downloads` перед загрузкой удалял все каталоги `.partial-<имя>-*` как остатки — и каталог другой загрузки того же файла, которая шла в этот момент (другой процесс nextest или другой экземпляр приложения); у её `curl` пропадал файл: `(56) Failure writing output to destination`. Теперь загрузка держит блокировку системы (`flock` через `rustix`, без `unsafe`) на каталоге загрузок: вторая ждёт и берёт готовое, остатки убираются под блокировкой. Воспроизведено самим `scripts/ci.sh` этой станции до правки (6 тестов, тот же текст); тест ядра `rel1_two_services_on_one_directory_download_a_package_once`.
- Остальные — в отчёте шага (что воспроизвелось и что нет).

## Отвергнуто

- Своя точка `documents.save-all` — то же, что `open-documents` + `save`, ценой правки WIT.
- Место «окно Commit» в сценарном тесте — дорого для каждого действия; отдельный тест клавиши.
- Сочетания Windows/Linux «как у терминалов» (Ctrl+Shift+W, Ctrl+PageDown) — их нет в данных эталона.
- Файл-замок рядом с загрузками — оставался бы файлом в каталоге; блокировка самого каталога не оставляет ничего.
