# Журнал изменений API плагинов (PL-4)

Версии — semver пакета `webcyclone:plugin` (`wit/world.wit`). До 1.0 младшая версия может ломать контракт; каждое такое изменение описано здесь вместе с шагами миграции. Плагин для 0.1 ядром 0.2 не регистрируется, плагин для 0.2 ядром 0.3 — тоже (`plugin.incompatible-api`). Причины решений: `docs/decisions/0021` (0.2), `docs/decisions/0051` (0.3). Как писать плагин: `GUIDE.md` рядом.

## 0.3.0 — 2026-11-30

Точки этапа 3: git, терминал, npm. Все новые точки — только для встроенных плагинов; открывать ли их сторонним, решает план этапа 4.

### Ломает

| Что | Как перейти |
| --- | --- |
| Версия API | `api_version: "0.3.0"` в манифесте. Плагин для 0.2 не регистрируется |
| `tool-windows.content-kind` — вариант, а не перечисление: случай `native(native-content)` | `ContentKind::Tree`, `List`, `Text` — как было, `==` работает. `match` добавляет `ContentKind::Native(_)`; тип больше не `Copy` — сравнивать по ссылке или клонировать |
| `tool-windows.tool-window`: поле `actions` | `actions: Vec::new()` — окно без кнопок |
| `tool-windows.tree-node`: поля `busy` и `path` | `TreeNode::new` их заполняет; в литерале — `busy: false, path: None`. Узел файла или каталога называет его путь: `path: Some(id)` у дерева проекта, тогда ядро показывает его статус (GIT-1) |
| `tool-windows.list-item`: поля `matches`, `detail`, `icon` | `ListItem::new(id, label)` |
| `status-bar.status`: поле `icon` | `icon: None` |
| `processes.process-command`: поля `argv0` и `terminal` | `ProcessCommand::new(program, arguments)` или `argv0: None, terminal: None` |
| `processes.environment-variable.value` — `option<string>` | `EnvironmentVariable::set(name, value)`; `EnvironmentVariable::remove(name)` снимает переменную |
| `processes`: функции `resize` и `foreground` | Плагину ничего. Реализация службы добавляет их |
| `processes.kill`, конец вклада и выход приложения завершают группу процессов, а не один процесс | Плагину ничего: то, что запустила программа (`ssh` у `git`, сервер у сценария), уходит вместе с ней. Программа, которая сама ушла из группы (демон), остаётся |
| `icons.action-icon`: десять случаев (`terminal` — шаг 10, `commit` и `history` — шаг 11) | `match` добавляет их или `_` |
| `themes.color-role`: 36 ролей | `match` по ролям добавляет их. Тема без них получает цвета других своих ролей или ядра (`themes.wit`); встроенные темы дают цвета всем ролям |
| `manifest.contribution`: пять случаев | `match` по вкладу добавляет их или `_` |
| `Handlers` получил три поля: `vcs_handler`, `pick_list_handler`, `terminal_handler` | `..Handlers::default()` |
| `Host` получил шесть служб: `native_views`, `vcs`, `pick_lists`, `dialogs`, `terminals`, `system` | Плагину ничего. Тест собирает `Host` через `core::testing::TestHost` или ставит `core::NotConnected` |
| Ключ контекста `view`; у `tool-window-content` значение `native` | Плагину ничего; привязка с условием по ним — новая возможность |
| Окно `tool-window-handler` для окна `native` не нужно; `refresh` и `select` такого окна — `tool-windows.wrong-content` | Плагину с одними нативными окнами обработчик окон не нужен |
| `documents`: функция `save` (2026-12-01, шаг 6 этапа 3, до выпуска 0.3.0) | Плагину ничего. Реализация службы добавляет функцию |
| `processes`: функция `finish-before-leaving` (2026-12-01, исправления проверки A этапа 3, до выпуска 0.3.0, `docs/decisions/0062`) | Плагину ничего. Реализация службы добавляет функцию; подделка теста может отвечать `Ok(())` |
| `background`: функция `finish-before-leaving` (2026-12-01, исправления проверки C этапа 3, до выпуска 0.3.0, `docs/decisions/0064`) | Плагину ничего. Реализация службы добавляет функцию; подделка теста может отвечать `Ok(())` |
| `processes`: конец процесса без псевдотерминала — `SIGTERM` группе, через 300 мс (при выходе приложения — 30 мс) или после его конца `SIGKILL` группе; было — сразу `SIGKILL` | Плагину ничего: программа успевает убрать за собой (`git` — свой `index.lock`). Программа, которая ловит `SIGTERM`, должна кончиться за это время |

### Добавлено

- **Нативные представления** (только встроенным, AR-5): случай `tool-windows.content-kind.native` с `native-content.key-context` — окно, которое берёт клавиши раньше привязок, кроме сочетаний с Cmd и привязок с его ключом (терминал: `terminal`); вклад `editor-view` и служба `native-views` (`open` по ключу с выводом вперёд имеющейся вкладки, `close`). Сам код представления — Rust, не WIT: крейт `webcyclone-view-api` (станция нативных представлений).
- **Система контроля версий** (`vcs`, `vcs-handler`, вклад `vcs-provider`; один в реестре, только встроенным): статусы файлов снимком по путям (`set-statuses`), основа файла для отметок на поле (`vcs-handler.base`) и «основы изменились» (`bases-changed`), аннотации строк (`vcs-handler.annotations`), команды щелчка по аннотации и «Show Diff» (`annotation-command`, `diff-command`), слежение за каталогами системы, в том числе вне проекта (`watch`, `vcs-handler.event`), с шаблонами того, о чём не сообщать (`ignored`).
- **Список выбора** (`pick-lists`, `pick-list-handler`, вклад `pick-list`; только встроенным в 0.3): группы, закреплённые действия, вызов с контекстом, показ по центру или над элементом строки состояния; выбор пункта — команда.
- **Ввод строки** (`dialogs.ask-text`, вклад `text-prompt`; только встроенным в 0.3): ответ приходит командой с параметром `text`.
- **Терминал для других плагинов** (`terminals`, `terminal-handler`, вклад `terminal-provider`; один в реестре, только встроенным): `run`, `wait`, `stop`, `ended`; без поставщика — `terminals.no-provider`, в недоверенном проекте — `terminals.untrusted`.
- **Открыть ссылку** (`system.open-url`): только `http`, `https`, `mailto`.
- **Процессы**: псевдотерминал (`terminal`, `argv0`, `resize`, `foreground`; сторону ядра делает шаг 9), снятие переменных окружения, завершение группы процессов.
- **Доделать перед уходом** (`processes.finish-before-leaving(process, doing)`, исправления проверки A, `docs/decisions/0062`): процесс, который меняет файлы пользователя (`git checkout`, коммит), не обрывается посреди работы — перед закрытием проекта и перед выходом по команде приложение ждёт его конца до 30 с, показывает `doing` словами плагина и даёт кнопку «не ждать». Процесс с псевдотерминалом и закончившийся — ничего.
- **Доделать перед уходом — всю работу задачи** (`background.finish-before-leaving(task, doing)`, исправления проверки C, `docs/decisions/0064`): идущая фоновая задача говорит, что меняет файлы, и снимает это; ядро ждёт её перед закрытием проекта и выходом по команде в том же диалоге, что процессы, до 30 с — работу из нескольких процессов и чтений между ними (коммит окна Commit со сбросом индекса), а не один процесс.
- **Декларативные окна**: кнопки в заголовке (`tool-window.actions`), «идёт» у узла (`tree-node.busy`), путь узла (`tree-node.path`), `matches`, `detail`, `icon` у строки списка; команда с параметром `element`, запущенная клавишей, кнопкой окна или из Find Action при фокусе в окне, получает выделенный узел.
- `status-bar.status.icon`; значки действий `run`, `stop`, `branch`, `tag`, `stash`, `package`, `script`.
- Роли темы: `muted-background`, статусы файлов `vcs-*`, линии графа `graph1`…`graph8`, терминал `terminal-*` и 16 цветов `ansi-*`.
- Правило для встроенного плагина: блокирующая работа — на своих потоках, ожидание — у `await` (`world.wit`, `GUIDE.md`, «Блокирующая работа»).
- Коды ошибок: `contribution.only-one`, `tool-windows.invalid-key-context`, `vcs.invalid-provider`, `dialogs.invalid-prompt`, `terminals.no-provider`, `terminals.untrusted`, `processes.not-a-terminal`, `system.unsupported-url`, `system.cannot-open`.
- Код ошибки `terminals.unknown-run` (шаг 9, без правки WIT): номер запуска, которого служба не давала, или `terminals.ended` от чужого поставщика.
- Значок действия `terminal` (шаг 10, правка `icons.wit` до выпуска 0.3.0, вопрос 24 `docs/decisions/0050`): окно Terminal получило значок вместо буквы «T». Рисунок свой (`crates/ui/assets/icons/tool-terminal.svg`); значок `package` тоже стал своим рисунком (`package.svg`), смысл тот же.
- Значки действий `commit` и `history` (шаг 11, правка `icons.wit` до выпуска 0.3.0, `docs/decisions/0061`): окна Commit и Git получили значки вместо букв «C» и «G» (у окна Git был значок ветки строки состояния). Рисунки свои: `tool-commit.svg`, `tool-history.svg`.
- Правило ядра для уведомлений (шаг 11, без правки WIT, вопрос 19 `docs/decisions/0050`): уведомление уровня `information` без кнопок скрывается само через 10 с (`HIDES_AFTER`), пока указатель не над карточкой; повторный `show` с теми же подстановками считает время заново. Предупреждения, ошибки и уведомления с кнопками остаются до закрытия. Показанное остаётся в истории ядра (`NotificationStore::history`, последние 100).
- Загрузки (шаг 11, без правки WIT): одна загрузка в каталог загрузок за раз, и между процессами (блокировка системы на каталоге); вторая того же файла ждёт и берёт готовое. Раньше вторая удаляла недокачанное первой как остаток.
- `documents.save` перед операциями git (шаг 11, без правки WIT, вопрос 17 `docs/decisions/0050`): плагин `git` перед операцией, которая меняет рабочее дерево, сохраняет все открытые документы — `open-documents` и `save` этого хватает, точка `save-all` не понадобилась.
- Окружение терминала (шаг 11, без правки WIT, вопрос 22 `docs/decisions/0050`): `TERM_PROGRAM=WebCyclone` и `TERM_PROGRAM_VERSION` — версия приложения.
- Сторона ядра `tool-window.actions`, `tree-node.busy` и параметра `element` готова (шаг 10, без правки WIT, `docs/decisions/0060`): кнопки в заголовке места окна, знак занятости вместо значка узла, выделенный узел — команде по клавише, кнопке и из Find Action. Запуск `terminals.run` у поставщика `builtin/terminal` идёт через оболочку пользователя (входа, интерактивную) — форма контракта та же.
- **Сохранить документы** (`documents.save`, шаг 6, окно Commit, `docs/decisions/0058`): открытые документы названных файлов с несохранёнными правками сохраняются, как Save (с форматированием, если пользователь его включил), и вызов возвращается, когда они записаны, — `git commit` читает то, что человек видит. Неоткрытый файл и документ без правок — ничего; незаписанный документ — новый код `documents.not-saved` с его путём, остальные записываются. Не «сохранить всё перед любой операцией» (вопрос 17 `0050` открыт).

## 0.2.0 — 2026-11-25

### Ломает

| Что | Как перейти |
| --- | --- |
| Версия API | `api_version: "0.2.0"` в манифесте |
| `manifest`: поле `name-key`, имя плагина в ресурсах | `name_key: "plugin.name"` и текст `[plugin] name` в английском ресурсе. Английский ресурс теперь нужен каждому плагину |
| `setting`: поле `choices` | `choices: Vec::new()` — любое значение, как было |
| `tool-windows.tool-window`: поля `icon` и `toggle-command` | Команда плагина без обязательных параметров, которая зовёт `tool-windows.toggle`; без неё плагин не регистрируется (`tool-windows.toggle-command`). Значок — `None` |
| `Handlers` получил пять полей: `document_handler`, `project_handler`, `language_handler`, `search_handler`, `background_handler` | Добавить `..Handlers::default()` |
| `Host` получил восемь служб: `documents`, `diagnostics`, `search`, `status_bar`, `notifications`, `background`, `processes`, `downloads` | Плагину ничего. Тест собирает `Host` через `core::testing::TestHost` или `core::NotConnected::host` |
| `tool-windows.tree-node`: поля `matches`, `detail`, `icon`, `expanded` | `TreeNode { expandable: true, ..TreeNode::new(id, label) }` |
| `tool-windows.tool-window`: поле `open-at-start` | `open_at_start: true` — как было |
| `tool-windows`: функция `show`; `project`: функция `is-trusted` | Плагину ничего. Реализация службы добавляет функцию |
| `tool-windows`: функция `select` (2026-11-27, до выпуска 0.2.0) | Плагину ничего. Реализация службы добавляет функцию |
| `language-handler`: функция `line-marks` (2026-11-29, до выпуска 0.2.0) | Обработчик языков добавляет её; поставщик без возможности `line-marks` её не получает и отвечает ошибкой, как на прочие чужие функции |
| `manifest.contribution`: десять новых случаев | `match` по вкладу добавляет их или `_` |
| Имена путей: файл вне проекта называется абсолютным путём; описание переехало из `project` в `documents` | `project.read-directory` — без изменений. Кто разбирает пути из событий и ответов, учитывает абсолютные |
| `project.root` — `async func`, настоящий путь без символических ссылок и не только «для показа» | `host.project.root().await`. Путь, которым проект открыли, плагину не нужен: ядро узнаёт файл по обоим |
| Подпись узла дерева длиннее 500 единиц UTF-16 показывается частью | Плагину ничего |
| Порядок событий: ждущие правки документа и изменения файлов склеиваются, ждущих событий не больше 1000 | Событий прежних точек это касается только пределом: сверх него `call.busy` |

### Добавлено

- `text`: позиция — строка и единицы UTF-16, одна на весь контракт; `text-edit`, `span`. Пересчёт из байтов Rust — `webcyclone_plugin_api::positions`.
- `texts.message`: ключ ресурса с подстановками `%{имя}`.
- `menus`, вклад `menu-item`: команды в меню редактора и окон (PL-5).
- `documents` и `document-handler`: открытые документы с отступом, тексты, правка нескольких файлов, события. Вклад `document-listener`.
- `project-handler`: доверие проекту, изменения файлов, каталоги для перечитки. Вклад `project-listener`.
- `languages` и `language-handler`: автодополнение, подсказка, сигнатуры, переходы, использования, переименование, действия, форматирование, символы документа. Вклад `language-provider`, только встроенным.
- `diagnostics`: публикация по файлам, связанные места.
- `search` и `search-handler`: источники Search Everywhere и Find in Files, с каталогом. Вклад `search-source`.
- `status-bar`, вклад `status-item`; `notifications`, вклад `notification`.
- `background` и `background-handler`: работа без предела времени. Вклад `background-task`, только встроенным.
- `processes`, вклад `process`, только встроенным.
- `downloads`, вклад `download`, только встроенным.
- `icons`: что значит значок, в том числе значки действий.
- `languages`: возможность `line-marks`, отметки строк `line-mark` четырёх видов `line-mark-kind` (реализован, переопределён, реализует, переопределяет) с подсказкой и целями, функция `language-handler.line-marks` (2026-11-29, NAV-8, `docs/decisions/0039`). Поставщик с `line-marks` имеет и `implementation`, иначе не регистрируется (`languages.invalid-provider`).
- `tool-windows.select`: выделить узел дерева или элемент списка и прокрутить к нему, раскрыв узлы над ним; узел, которого у ядра ещё нет, выделяется, когда придёт (`docs/decisions/0021`, «Выделить узел»).
- `keymap`: модификатор, нажатый дважды (`shift shift`); ключ условия `editor-language`.
- Команда плагина с `document-listener` и запрос о документе начинаются после событий, пришедших раньше, а следующее событие — после первого `await` обработчика.
- Команды ядра: у `editor.open-file` необязательные `line`, `character`, `end-line`, `end-character` и абсолютный путь; `app.trust-project`.

## 0.1.0 — 2026-11-24

Первая версия: команды, сочетания клавиш, настройки, tool windows, темы, чтение каталогов проекта (`docs/decisions/0008`).
