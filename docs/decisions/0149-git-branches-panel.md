# 0149. Дерево веток в окне Git и меню ветки (UI-24, часть А шага 6б)

Дата: 2026-12-19. Статус: сделано станцией «дерево веток Git» шага 6б (ветка `s6a-theme`) по слову владельца и решениям оркестратора 42–46 плана `docs/plans/stage-6b.md`; вопросы к владельцу — в отчёте `docs/plans/stage-6b/report-branches.md`. Требование: **UI-24 (новое)** — слева от журнала ветки деревом с поиском; выбор ветки фильтрует журнал; правая кнопка — меню действий над веткой. Затронуты UI-4 (каждая кнопка и пункт — команда реестра), GIT-4, GIT-5, GIT-6, AR-4, QA-4, AG-5. Контракт сторонних плагинов (WIT) не менялся, новых зависимостей нет, `third_party` не тронут.

## Слово владельца

«Давай настроим окно гит, чтобы оно было по функциональности похоже на то, что в эталоне» — со снимками: слева узкая полоса кнопок и дерево веток с полем «Branch or tag», строка HEAD, группы Local и Remote, ветки с `/` — папками, у текущей значок, у отстающей от своей удалённой — счётчик; меню ветки правой кнопкой.

## Что решено

### Дерево (решение 42)

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Дерево — вид плагина в окне `git.log` слева от журнала (`crates/builtin/git/src/views/log/branches.rs`, модель без GPUI — `branch_tree.rs`). Строки: HEAD («HEAD (Current Branch)»), Local, Remote с узлом для каждого удалённого, Tags (если теги есть; закрыта); имя с `/` — папки, в папке сначала папки, потом ветки, по имени | Так на снимке; группа тегов — у эталона по настройке «Show Tags», чтение меток уже есть в журнале и стоит одного прохода по ссылкам | Только ветки и подсказка «Branch» — теги дёшевы |
| Открыты при первом показе: группы, удалённые, папки текущей ветки; новые узлы — так же, прежние — как оставил человек. Expand All и Collapse All | Текущая ветка видна сразу | — |
| Текущая ветка — значок `tag` (метка ветки эталона, `0143`) цветом акцента; у ветки со своей удалённой — «↓позади ↑впереди» из того, что уже считает `branches::read` (150 мс на список, где не успело — без чисел) | Значки — только из набора `0143`; значка «текущая» отдельно нет, метка ветки — его рисунок у эталона | Свой рисунок |
| Строки — как строки деревьев ядра: высота, отступы, плашка выбранной строки (в окне без фокуса — приглушённая), стрелки и значки ядра. Числа строки перенесены из `crates/ui/src/look.rs` в `webcyclone_view_api::elements` (look.rs берёт их оттуда), значки и стрелки рисует ядро (`elements::icon`, `elements::chevron`) | Вид плагина не видит `webcyclone-ui` (AR-3); одно место чисел | Скопировать числа в плагин |
| Поиск «Branch or tag»: подстрока без учёта регистра в полном имени ссылки (`feature/login`, `origin/main` — с именем удалённого, `v1.0`); остаются совпавшие и папки над ними, все открыты; совпадения в показанной части имени подсвечены; ничего — «Nothing matches». Стрелки из поля уходят в дерево | Как у эталона (поиск фильтрует дерево) | — |
| Только строки в поле зрения (`uniform_list`); дерево перестраивается одним проходом по ссылкам | Тысячи веток | — |
| Читается в фоне (`git.read`) при показе окна и по тем же новостям, что перечитывают журнал (`LogState::repository_changed`: коммит, fetch, переключение, Refresh); пока идёт чтение, новое ждёт его конца | AR-4, решение 42 | Опрос |

### Выбор и фильтр журнала (решение 42)

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Выбранная строка и фильтр Branch журнала — одно состояние (`LogState::filter`): ветка или тег — фильтр по ней, HEAD — по `HEAD` (новое значение фильтра: коммиты, которых достигает HEAD), группа или папка — весь журнал (у эталона выбор группы даёт пустой фильтр). Фильтр из списка журнала выделяет строку дерева и открывает её папки; «All» снимает выделение с ветки | Решение 42 | Своё состояние дерева |
| **Enter и двойной щелчок** на ветке — фильтр журнала этой веткой, как действие эталона по умолчанию `Git.Log.Branches.Change.Branch.Filter` (`<keyboard-shortcut first-keystroke="ENTER"/>`, `<mouse-shortcut keystroke="button1 doubleClick"/>`, `plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml` на коммите `0143`). У эталона по умолчанию выбор только выделяет, а Enter фильтрует; у нас выбор уже фильтрует (решение 42 — это настройка эталона «Filter on selection»), поэтому Enter делает то же, что выбор. На папке Enter и двойной щелчок открывают и закрывают её | Проверено по определению действия в открытом репозитории эталона | Enter — переключиться на ветку (Checkout у эталона только в меню) |
| Снять выбор: Cmd+щелчок по выбранной строке (как в деревьях эталона), выбор группы или папки, «All Branches» в списке журнала | «Снятие выбора — весь журнал» | Esc: в окнах инструментов он уводит в редактор |
| Стрелки, Page Up/Down, Home/End — клавиши ядра для окон инструментов (`SelectUp`…); Left закрывает узел или идёт к родителю, Right открывает или идёт к первому ребёнку | Как деревья ядра | — |

### Полоса кнопок и свёртывание (решение 43)

| Решение | Почему |
| --- | --- |
| Слева узкая полоса: Hide/Show Branches; New Branch (`add`), Update Selected, Delete Branch, Compare with Current, Fetch, Expand All (`expand-all`), Collapse All (`collapse-all`). Каждая — команда реестра (`ViewHost::run` с фокусом в дереве, чтобы команда получила выбранную ветку); недоступная — неактивна (нет ветки, не та ветка, текущая); подсказка — название и клавиши (`elements::shortcut`) | UI-4, решение 43; значков Update, Delete, Compare, Fetch, свернуть в наборе `0143` нет — Lucide gpui-kit (`arrow-down`, `minus`, `replace`, `inbox`, `panel-left-close/open`), как `moon`, `power-off` в `0143` |
| Ширина меняется перетаскиванием края (120–800 точек); свёрнутость и ширина — в хранилище плагина проекта (`storage`, ключи `log.branches.width`, `log.branches.hidden`): помнятся между запусками, как раскладка разницы (`git.diff-layout`) | «Ширина и свёрнутость помнятся» |

### Меню ветки (решения 44, 45)

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Меню — тот же элемент, что у окон инструментов (`0147`, `PopupMenu` gpui-kit с пунктом ядра, клавишами справа, перехватом Esc/Enter/стрелок): вид плагина открывает его через API видов `webcyclone_view_api::elements::open_menu`, ядро строит его функцией `panel/menu.rs::popup`, общей с меню своих окон | Вид плагина не получает меню ядра (`0147`: только деревья и списки ядра) | Своё меню в плагине |
| Подпись пункта даёт вид (с именами веток: «Merge 'x' into 'main'»), клавиши справа — ядро по команде; пункт неактивен, если так сказал вид или команда недоступна там, где фокус | Решение 44: подписи с именами, как на снимке. API видов — внутренний, не контракт | Пункты `menu-item` контракта: подпись — только название команды |
| Пункт запускает команду с параметром `element`: вид кладёт полное имя выбранной ветки в контекст клавиш дерева под ключом ядра `webcyclone:element` (`elements::ELEMENT`, тест `ui24_the_view_api_and_the_core_agree_on_the_key_of_the_element`), ядро даёт его команде, как узел своего дерева (`menus.wit`). Те же команды — с клавиш и из Find Action с фокусом в дереве | Меню, клавиши и Find Action делают одно (UI-4) | Аргумент мимо контекста |
| Состав (порядок и группы эталона): Checkout, New Branch from 'x'…, Checkout and Rebase onto 'main', Checkout and Update — Compare with 'main', Show Diff with Working Tree — Rebase 'main' onto 'x', Merge 'x' into 'main' — Update, Push — Rename…, Delete. Текущая: без Checkout и пунктов «с собой», Delete неактивен. Удалённая: Checkout, New Branch from…, Compare, Show Diff, Rebase onto, Merge into. Тег — то же без Checkout. HEAD на коммите — New Branch from…, Show Diff. Без текущей ветки — без пунктов о ней (`branch_actions::menu`) | Решения 44, 45 | — |
| Нет: New Worktree from…, Tracked Branch ▸, удаление ветки на сервере, избранные, «мои ветки», группировка | Решение 45 — вопросы владельцу | — |
| «Push» без «…»: отправляет сразу, куда отправил бы Push (`branches::push_target` теперь для любой локальной ветки), диалога отправки у нас нет | Как нынешний Push | — |

### Команды (UI-4)

| Команда | Что делает |
| --- | --- |
| `git.branch-checkout` | `Operation::Checkout` (удалённая — локальная её имени с ней как upstream, как Branches…) |
| `git.branch-new` | поле имени новой ветки от выбранной (`git.new-branch-name`, `git.create-branch` с `from`) |
| `git.branch-checkout-rebase` | новая `Operation::CheckoutAndRebase`: `git rebase <текущая> <ветка>` — переключиться и перебазировать на текущую |
| `git.branch-checkout-update` | новая `Operation::CheckoutAndUpdate`: `git switch`, затем Update Project новой текущей |
| `git.branch-compare` | решение 46 ниже |
| `git.branch-diff` | решение 46 ниже |
| `git.branch-rebase`, `git.branch-merge` | `Operation::Rebase`, `Operation::Merge` |
| `git.branch-update` | текущая — Update Project; другая — новая `Operation::UpdateBranch`: `git fetch --progress <remote> <merge>:refs/heads/<ветка>` — только продвижение вперёд (git сам отказывает расходящейся), ветка удалённого обновляется тоже; отказ — «went different ways… Check it out and update it» со словами git; без upstream — как Update Project |
| `git.branch-push` | текущая — Push; другая — новая `Operation::PushBranch` |
| `git.branch-rename` | поле `git.rename-branch-name` с нынешним именем → `git.rename-branch` (`branch`, `text`): правила `check_name`, занятое другой веткой или негодное — то же поле с причиной; затем `Operation::Rename` (`git branch -m`); фильтр журнала по старому имени переходит на новое |
| `git.branch-delete` | `Operation::Delete` (`git branch -d`); фильтр журнала по удалённой ветке снимается |
| `git.branches-expand-all`, `git.branches-collapse-all`, `git.branches-toggle` | просьба дереву через `LogState::tree` |

Все с необязательным `element`; условие веток — `tool-window == git.log && git-branches` (ключ контекста дерева), дерева — `tool-window == git.log`. Ни одно место сценарного теста этого не даёт — строки в `AVAILABLE_ELSEWHERE` и `PRESSED_ELSEWHERE` с тестами, которые запускают их из меню, кнопок, клавиш и Find Action. Без `element` — уведомление «Select a branch in the tree…». Все операции — через очередь операций: подтверждения, отказы, уведомления, сохранение документов перед тем, что переписывает рабочее дерево (`changes_the_work_tree`), отмена сети — как у нынешних.

### Compare и Show Diff with Working Tree (решение 46)

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| **Compare with 'main'** — фильтр журнала `x...main` (запись `git log`): коммиты любой из двух веток, которых нет в другой, с графом — две линии от двух меток; обход `gix` с `with_hidden(merge-base)`. Кнопка фильтра пишет «x ⇄ main», дерево держит выбранной `x`; «All» возвращает весь журнал | «Журнал с двумя фильтрами готовым видом», без нового окна; один список вместо двух | Список выбора ядра с двумя группами |
| **Show Diff with Working Tree** — список ядра `git.branch-diff-files`: файлы проекта, где ветка и рабочее дерево различаются (`git diff --name-status <ветка>`: и закоммиченное, и нет), группами по виду; выбор — вкладка разницы `DiffKey::against_working` (коммит ветки против рабочего файла, правки можно откатывать, как у Show Diff) | «Список изменённых файлов с переходом в разницу» | Окно сравнения — вторая очередь |

### Клавиши

Данные раскладки OpenIDEA на коммите из `NOTICE` (`src/platform/keymaps/intellij-*.ts`) клавиш для действий дерева веток (`vcs.log.branches.*`) не имеют. Эталон в своём определении даёт двум действиям чужие клавиши: Push ветки — клавиши Push (`use-shortcut-of="Vcs.Push"`), Compare with Current — клавиши Show Diff (`Diff.ShowDiff`); в данных они есть (`vcs.push`: ⌘⇧K / Ctrl+Shift+K; `vcs.showDiff`: ⌘D / Ctrl+D). Эти две привязки — с условием дерева; Push всего проекта получил `!git-branches`, чтобы проверка раскладки не видела спора. Delete эталон берёт у `$Delete`, Rename — без клавиш в определении; в данных `$Delete` нет: без клавиш, вопрос владельцу (на снимке — ⌫ и F2).

### Кто запускает (агенты и плагины)

По правилам нынешних команд git этого рода: действия, которые сразу ставят операцию (`git.branch-checkout`, `-merge`, `-rebase`, `-update`, `-push`, `-delete`, `-checkout-rebase`, `-checkout-update`, `-compare`, `git.rename-branch`, `git.branch-file-diff`), агенту открыты, как `git.checkout`, `git.merge`, `git.push`; агент даёт ветку в `element`. Те, что открывают поле или список для человека (`git.branch-new`, `git.branch-rename`, `git.branch-diff`), — в `policy::CLOSED` («asks», как `git.new-branch`), строки в `docs/agent/closed.md`. Новых прав и «эффектов» нет.

## Правки вне своих файлов

| Файл | Правка |
| --- | --- |
| `crates/view_api/src/elements.rs` (новый), `lib.rs` | `ELEMENT`, числа строки, `MenuLine`, `CoreElements` (значок, стрелка, меню, клавиши), `icon`, `chevron`, `open_menu`, `shortcut` |
| `crates/ui/src/look.rs` | числа строки — из `view_api::elements` |
| `crates/ui/src/tool_windows/panel/menu.rs` | `popup` — общая сборка меню; `popup_of_a_view`; `shown_keys` crate-видим |
| `crates/ui/src/tool_windows/{mod,panel}.rs` | `pub(crate) mod panel`, `pub(crate) mod menu` |
| `crates/ui/src/native_views/mod.rs`, `commands.rs` | `install_elements`, `catalog_of` |
| `crates/control_api/src/policy.rs` | три строки `asks` |
| `crates/builtin/git/src/{lib,actions,keys,branches,operations}.rs`, `log/{mod,history,source}.rs`, `diff/key.rs`, `views/log.rs` | модули, вклады, цепочка команд и списков, клавиши, `push_target` любой ветки, новые операции, `HEAD` и `a...b` в фильтре, источник веток и хранилища, `DiffKey::against_working`, место панели и подпись фильтра |
