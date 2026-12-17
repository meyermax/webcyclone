# 0147. Меню правой кнопки и клавиши окна Project (UI-23, PL-5, UI-4)

Дата: 2026-12-16. Статус: сделано станцией «меню окна Project» шага 6а (ветка `s6a-title`) по слову владельца и решениям оркестратора 33–41 плана `docs/plans/stage-6a.md` («Дополнение от 2026-12-16»); вопросы к владельцу — в отчёте `docs/plans/stage-6a/report-menu.md`. Требование: **UI-23 (новое)** — меню правой кнопки и клавиши окна Project. Затронуты PL-5 (меню у окон инструментов), UI-4 (каждый пункт — команда реестра), UI-1, AG-5 (что закрыто агенту), REL-1 (слой записи, `0114`), QA-4. Контракт плагинов не менялся.

## Слово владельца

«Ещё добавь клавиши и контекстное меню в окне project» — со снимком меню эталона на файле: группы New; Cut, Copy, Copy Path, Paste; Find Usages; Rename; Reformat, Delete; Open in Right Split, Open In; Git; Compare With и другие, справа у пунктов — их клавиши.

## Что решено

### Меню у окон инструментов (PL-5)

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Правая кнопка на строке дерева или списка любого окна ядра выделяет строку, отдаёт фокус окну и открывает у указателя меню из пунктов реестра для этого окна (`menus.menu-item`, `Menu::ToolWindow`, `CommandCatalog::menu`); группы — через черту, справа у пункта — сильнейшие клавиши его команды (`Keymap::shortcuts(..).first()`, как в Find Action), недоступный пункт серый и не нажимается. Нет пунктов — меню не открывается, строка всё равно выделена | Решение 41; так у эталона. Команда пункта получает строку, как любая команда окна получает выделенную (`menus.wit`): меню, клавиши и Find Action делают одно и то же (UI-4) | Передавать строку меню аргументом мимо выделения: тогда клавиша и меню видели бы разные строки |
| На пустом месте под строками — меню строки корня проекта (узел с путём `""`, `0140`); в окне без строки корня — ничего | Решение 41 | — |
| Меню — `PopupMenu` gpui-kit, пункт — свой элемент (`menu_element_with_disabled`): подпись и клавиши; клавиши, которые рисует сам gpui-kit, — последняя привязка GPUI, а не сильнейшая (строка backlog от 2026-11-26) | `third_party` не правится | Пункт gpui-kit с его клавишами |
| Esc, Enter и стрелки, пока меню в фокусе, — клавиши меню: перехват нажатий (`panel/menu.rs`, `init`) отдаёт их меню раньше привязок раскладки. Меню нарисовано внутри окна, и привязка раскладки для окна (Esc — `ui.focus-editor`) иначе была бы первой | Без этого Esc уводил фокус в редактор, меню оставалось | Рисовать меню у главного окна: оно потеряло бы контекст строки |
| Esc и щелчок мимо закрывают меню, фокус остаётся в окне | Как у эталона | — |
| Клавиши «показать меню» нет | В данных раскладки (`NOTICE`) у дерева проекта её нет (решение 35: чего в данных нет — без клавиши) | Shift+F10 по памяти |
| Таблицы, тексты, формы и окна, которые рисует плагин (Commit, журнал git, терминал), меню ядра не получают | В задании — деревья и списки; у нативных окон свои строки и своё меню, если оно им нужно | — |

### Внутренний ключ контекста `project-element`

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Ядро ставит в контекст окна ключ `project-element` со значением `root`, `directory` или `file`, когда у выделенного узла дерева есть путь проекта (`tree-node.path`): `root` — путь `""`, `directory` — раскрываемый узел. Ключ ядра для его встроенных плагинов, его нет в списке `keymap.wit` «на что плагин может опираться» | Пункты, которые не работают на строке, неактивны (решения 33, 39): Rename, Delete, Cut, Copy и Copy Path From Project Root — не на корне, Open in Right Split и Show Diff of Selected File — только на файле. Условие команды не видит `element`, а неактивность пункта меню — это доступность команды | Добавить ключ в контракт (правка контракта, вопрос владельцу); активный пункт, который отвечает уведомлением «не на корне» |

### Пункты окна Project (решения 33, 34)

Порядок и группы эталона, меню плоское. Каждый пункт — команда плагина `project-tree` с необязательным параметром `element`; что меняет диск — команда ядра.

| Группа | Пункт | Команда | Что делает | Условие |
| --- | --- | --- | --- | --- |
| 10 | New File or Directory… | `project-tree.new` | как было (`0140`) | — |
| 20 | Cut File | `project-tree.cut` | путь строки — в буфер текстом, строка приглушена и для чтения с экрана «cut» (`ui.show-cut`) | не корень |
| 20 | Copy File | `project-tree.copy` | путь строки — в буфер текстом | не корень |
| 20 | Copy Path | `project-tree.copy-path` | абсолютный путь в буфер | окно |
| 20 | Copy Path From Project Root | `project-tree.copy-relative-path` | путь от корня в буфер | не корень |
| 20 | Paste File | `project-tree.paste` | вырезанное или скопированное — в папку строки (у файла — в его папку) | окно |
| 30 | Find in Directory… | `project-tree.find-in-directory` | Find in Files с областью папки строки (у файла — его папки; у корня — весь проект) | окно |
| 40 | Rename File… | `project-tree.rename` | поле с именем, выделено имя без расширения | не корень |
| 50 | Delete… | `project-tree.delete` | вопрос ядра, затем в Корзину | не корень |
| 60 | Open in Right Split | `project-tree.open-in-right-split` | файл открывается и уходит в сплит справа | файл |
| 60 | Reveal in Finder | `project-tree.reveal-in-finder` | файл или папка в Finder | окно |
| 60 | Open in Terminal | `project-tree.open-in-terminal` | вкладка терминала в папке строки | окно |
| 70 | Show Diff of Selected File | `git.show-file-diff` (плагин git) | Show Diff с путём строки | файл |

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Find in Files получает необязательный параметр `directory` (`ui.find-in-files`): область «папка» с этим путём, фокус в запросе; пустой путь — весь проект | Решение 33; окно поиска шага UI-21 уже умеет область папки | Отдельное окно поиска |
| Названия **Cut File, Copy File, Paste File, Rename File…** вместо Cut, Copy, Paste, Rename… эталона | Подпись пункта меню — название команды (у `menu-item` своей подписи нет), а названия команд уникальны (тест `ui1_ui4_every_action_has_a_title_of_its_own…`; без плагина дерева Find Action иначе показывал бы «Cut» редактора за пункт дерева). «Rename File…» — название этого действия в данных источника раскладки. Вопрос владельцу | Одинаковые названия с категорией в Find Action; своя подпись у пункта (правка контракта) |
| Название пункта — **Find in Directory…**, не «Find in Files…» | У каждого действия своё название (тест `ui1_ui4_every_action_has_a_title_of_its_own…`), «Find in Files…» — команда ядра; строка backlog от 2026-11-26 называет его так же | — |
| Пункт git — новая команда `git.show-file-diff`, обёртка Show Diff с путём строки, условие «файл в окне Project»; без клавиш | В задании: только из команд, что у git есть и берут путь. `git.show-diff` берёт `path`, а не `element`, и с `element` получал бы строку любого окна (сценарии npm). Его Cmd+D в окне Project показывает файл в редакторе — как было | Дать `git.show-diff` параметр `element` |
| **Open in Terminal** — доделка по рекомендации (вопрос 4, вариант «а», решение оркестратора 2026-12-17): новая команда встроенного терминала `terminal.new-tab-in-directory` (параметр `directory`, обязательный, поэтому не в Find Action): вкладка с оболочкой человека в папке проекта, окно Terminal показано с фокусом. Вид её берёт через очередь запросов плагина (`Request::ShellIn`), так что работает и до первого показа окна. Пункт — `project-tree.open-in-terminal` с `element` (у файла — его папка, у корня — проект), последний в группе 60, без клавиш (у `project.openInTerminal` в данных их нет). Контракт не менялся | `terminal.new-tab` — только с фокусом в терминале и без папки; `terminals.run` запускает программу, не оболочку, и только в доверенном проекте. `element` у самой команды терминала получал бы строку любого окна с фокусом (сценарии npm), поэтому папку из строки делает дерево — как у Reveal in Finder | Параметр `element` у команды терминала |
| Ни Refactor, ни Find Usages, ни Reformat, ни Open In ▸, ни Compare With, ни Local History | За ними у нас ничего нет (решение 33) | — |

### Команды файлов — в ядре

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Команды ядра рядом с `editor.create-file` (`crates/editor/src/files.rs`), с обязательными параметрами (поэтому не в Find Action): `editor.copy-file` (`path`, `to`), `editor.move-file` (`path`, `to`; и Rename, и Cut+Paste), `editor.delete-file` (`path`), `editor.reveal-file` (`path`), `editor.open-in-right-split` (`path`); `ui.show-cut` (`path`, пустой — ничего не вырезано) | Плагин не пишет на диск (AR-3), в контракте нет функций файлов, решение 3 задания | Переименование отдельной командой: это перенос в той же папке |
| Только внутри проекта; корень — `editor.project-root`; папка в саму себя — `editor.into-itself`; занятое имя — `editor.exists`, ничего не перезаписывается: перенос — `rename_no_replace` (одним шагом системы), копия — `create_new` | Решения 37–39 | — |
| Запись — через `writes::write` с повтором при отказе системы (`0114`); каждая попытка говорит слою, как кончилась (`failed_to_write`), так что отказ процесса — одна карточка окна и своей карточки команда не добавляет. Прочие ошибки команды, которую плагин запускает и не ждёт, — карточка окна (`Messages::command_failed`) | Решение 40 | — |
| Папка копируется по шагам (папка раньше того, что в ней; ссылки — ссылками, `writes::symlink`); повтор после отказа продолжает с того шага, где остановился; копия, оборванная другой ошибкой, остаётся и говорит `editor.partly-done`: «N из M скопировано, остальное — нет, потому что …» | «Частично выполненная операция над папкой говорит, что сделано» | Откатывать начатую копию: удаление за спиной человека |
| **Delete — в Корзину программой системы `/usr/bin/trash`**, без новой зависимости. Программа есть с **macOS 15** (её справка, раздел `HISTORY`: «First appeared in macOS 15.0»); приложение работает с 13.0. На 13 и 14 программы нет: Delete говорит словами «this macOS has no program that moves files to the Trash: it comes with macOS 15» (`writes::NO_TRASH_PROGRAM`, а не код ошибки системы), файл остаётся (`editor.not-trashed`, совет — удалить в Finder). Где Корзины нет у диска — так же; навсегда ничего не удаляется | Решение 36. В дереве зависимостей Корзина есть только через `objc2-foundation` с флагом `NSFileManager`: это `unsafe` (запрещён во всём рабочем пространстве) и новый флаг зависимости | Удалять навсегда; `objc2` |
| В тестах Корзина — каталог теста (`writes::trash_into`); без него `writes::trash` отказывает, в Корзину человека тест ничего не кладёт | Тесты не должны мусорить в Корзине владельца | — |
| Вопрос Delete — диалог ядра (`files::ask_to_delete`, как вопрос о сохранении): «Delete the file “name”?» или «the directory», «It goes to the Trash (with all that it has).», и сколько открытых файлов с несохранёнными правками потеряют их. Кнопки Delete (опасная) и Cancel | Решение 36; плагин не знает, где правки не сохранены (`documents.document` этого не говорит) | Вопрос плагина (`dialogs.confirm`): не может назвать несохранённые правки |
| Вкладки удалённых файлов закрываются без вопроса — человек уже ответил; вкладки перенесённых файлов и файлов перенесённой папки остаются с новым путём (`Document::rename`), с текстом, несохранёнными правками и историей отмены | Решения 36, 37 | — |
| Rename и Paste под другим именем — поля плагина; ядро выделяет в них имя без расширения (`pick_lists::NAME_PROMPTS`: правило ядра для двух полей встроенного плагина) | Контракт говорит «текст выделен»; новой функции не вводим | Параметр «выделить имя» у `dialogs.ask-text` (правка контракта) |
| Paste: если в буфере уже не тот текст, что положили Cut или Copy, — вставлять нечего (человек скопировал другое). Cut+Paste в ту же папку ничего не меняет и снимает пометку. Copy+Paste в ту же папку — поле нового имени с причиной. Папка в саму себя — уведомление | Решение 38 | — |
| Вставки из Finder и в Finder нет | GPUI читает пути файлов из буфера (`ExternalPaths`), но служба буфера ядра даёт плагину только текст, а запись путей GPUI не делает: строка в backlog | Читать буфер в ядре мимо службы |

### Кто запускает (решение 39)

| Решение | Почему |
| --- | --- |
| `editor.move-file`, `editor.delete-file`, `project-tree.cut`, `project-tree.paste`, `project-tree.paste-as`, `project-tree.rename`, `project-tree.rename-to`, `project-tree.delete` — в `core::PERSON_ONLY_COMMANDS`: агенту `control.person-only` на всех путях, стороннему плагину — никогда, что бы ему ни разрешили; строки в `policy::CLOSED` и в `docs/agent/closed.md` | Механизм уже есть; новых «эффектов» и прав не введено |
| `project-tree.copy`, `project-tree.copy-path`, `project-tree.copy-relative-path` — `control.clipboard`, как `editor.copy` | Пишут буфер обмена системы |
| `editor.copy-file` и `editor.reveal-file`, `editor.open-in-right-split` агенту открыты, как `editor.create-file`; стороннему плагину — только с разрешением `commands` (`0084`) | Копия ничего существующего не меняет и не убирает |

### Клавиши (решение 35)

Сверено с данными раскладки OpenIDEA на коммите из `NOTICE` (частичный клон, `src/platform/keymaps/intellij-*.ts`), действия — по определениям `src/features/project-tree/actions.ts`:

| Команда | Действие источника | macOS | Windows и Linux |
| --- | --- | --- | --- |
| Cut | `project.cut` | `cmd-x` | `ctrl-x`, `shift-delete` |
| Copy | `project.copy` | `cmd-c` | `ctrl-c`, `ctrl-insert` |
| Copy Path | `project.copyAbsolutePath` | `cmd-shift-c` | `ctrl-shift-c` |
| Paste | `project.paste` | `cmd-v` | `ctrl-v`, `shift-insert` |
| Rename… | `project.rename` | `shift-f6` | `shift-f6` |
| Delete… | `project.delete` | `backspace`, `delete`, `cmd-backspace` | `delete` |
| Open in Right Split | `project.openInRightSplit` | `shift-enter` | `shift-enter` |
| Copy Path From Project Root, Find in Directory…, Reveal in Finder | `project.copyRelativePath`, `project.findInFolder`, `project.revealInFinder` | — | — |

Условие привязок — `tool-window == project-tree.project && !editor && !terminal && !view`: в окне Project; отрицания ничего не меняют в работе (фокус не бывает в двух местах), но без них проверка раскладки видит спор с Cmd+C редактора и терминала (`0140`). Первая клавиша списка — сильнейшая, её показывают меню и Find Action; у Delete на macOS это Backspace (`⌫`, клавиша delete клавиатур Mac, как в меню эталона), хотя данные ставят первой Delete (`⌦`). Home, End, Page Up и Page Down в деревьях, списках и таблицах окон ядра уже были (`0052`); тест для окна Project добавлен.

## Правки вне своих файлов

| Файл | Правка |
| --- | --- |
| `crates/ui/src/tool_windows/panel.rs` | правая кнопка на строке и под строками, ключ `project-element`, приглушённая вырезанная строка, `menu::init` |
| `crates/ui/src/key_contexts.rs` | `PROJECT_ELEMENT`, `ProjectElement` |
| `crates/ui/src/search/{mod,in_files}.rs` | параметр `directory` у `ui.find-in-files`, `search_in` |
| `crates/ui/src/pick_lists/prompt.rs` | `NAME_PROMPTS`, выделение имени без расширения |
| `crates/ui/src/main_window.rs`, `plugin.rs`, `clipboard.rs` | `ui.show-cut`, `reveal_path` с заменой для тестов |
| `crates/editor/src/{plugin,tabs,requests}.rs` | регистрация команд файлов, `Moved`, `documents_in`, `rename_document`, `forget_deleted`, `delete_file` |
| `crates/core/src/writes.rs` | `trash`, `symlink`, `trash_into` для тестов |
| `crates/core/src/{error,permissions}.rs`, `crates/control_api/src/{codes,policy}.rs` | коды `editor.project-root`, `editor.into-itself`, `editor.partly-done`, `editor.not-trashed`; восемь команд человека, три команды буфера |
| `crates/builtin/git/src/diff/commands.rs` | `git.show-file-diff` и его пункт меню |
| `crates/app/src/application.rs` | замена `reveal_path` в тестах та же, что у Show Plugin Folder |

## Что не сделано

Подменю (решение 34); правка импортов при Rename (решение 37); множественное выделение; перетаскивание мышью; поиск набором в дереве; вставка из Finder и в Finder; меню у таблиц и нативных окон; клавиша «показать меню». Строки — в `docs/backlog.md`, вопросы — в отчёте.

## Доделки (2026-12-17, по решению оркестратора)

| Доделка | Что сделано |
| --- | --- |
| Open in Terminal (вопрос 4) | См. таблицу пунктов: `terminal.new-tab-in-directory`, `project-tree.open-in-terminal` |
| Отказ записи у New File or Directory… (вопрос 7) | Попытки `editor.create-file` и `editor.create-directory` говорят слою записи, как кончились (`files::told`), как команды меню: отказ системы повторяется и становится одной карточкой окна |
| Черта между группами в тёмной теме (вопрос 8) | gpui-kit рисует черту цветом роли `Border`, а в тёмной теме эталона она равна фону меню (`0x26282c`). Первый пункт группы рисует черту поверх разделителя цветом роли `InputBorder` (`Component.borderColor` эталона: тёмная `0x40434a`, светлая `0xaebabd`) — цвет темы, не свой; `third_party` не тронут |
| macOS 13–14 без `/usr/bin/trash` | Программа — с macOS 15 (справка системы). Сообщение словами, файл остаётся; подмена программы в тестах — `writes::trash_without_the_program` |
