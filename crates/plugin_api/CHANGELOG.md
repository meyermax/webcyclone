# Журнал изменений API плагинов (PL-4)

Версии — semver пакета `webcyclone:plugin` (`wit/world.wit`). До 1.0 младшая версия может ломать контракт; каждое такое изменение описано здесь вместе с шагами миграции. Плагин для 0.1 ядром 0.2 не регистрируется (`plugin.incompatible-api`). Причины решений: `docs/decisions/0021`.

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
