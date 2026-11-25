# Журнал изменений API плагинов (PL-4)

Версии — semver пакета `webcyclone:plugin` (`wit/world.wit`). До 1.0 младшая версия может ломать контракт; каждое такое изменение описано здесь вместе с шагами миграции. Плагин для 0.1 ядром 0.2 не регистрируется (`plugin.incompatible-api`). Причины решений: `docs/decisions/0021`.

## 0.2.0 — 2026-11-25

### Ломает

| Что | Как перейти |
| --- | --- |
| Версия API | `api_version: "0.2.0"` в манифесте |
| `Handlers` получил пять полей: `document_handler`, `project_handler`, `language_handler`, `search_handler`, `background_handler` | Добавить `..Handlers::default()` |
| `Host` получил восемь служб: `documents`, `diagnostics`, `search`, `status_bar`, `notifications`, `background`, `processes`, `downloads` | Плагину ничего. Тест собирает `Host` через `core::testing::TestHost` или `core::NotConnected::host` |
| `tool-windows.tree-node`: поля `matches`, `detail`, `icon`, `expanded` | `TreeNode { expandable: true, ..TreeNode::new(id, label) }` |
| `tool-windows.tool-window`: поле `open-at-start` | `open_at_start: true` — как было |
| `tool-windows`: функция `show`; `project`: функция `is-trusted` | Плагину ничего. Реализация службы добавляет функцию |
| `manifest.contribution`: девять новых случаев | `match` по вкладу добавляет их или `_` |
| Имена путей: файл вне проекта называется абсолютным путём; описание переехало из `project` в `documents` | `project.read-directory` — без изменений. Кто разбирает пути из событий и ответов, учитывает абсолютные |
| `project.root` — абсолютный путь не только «для показа» | — |
| Порядок событий: ждущие правки документа и изменения файлов склеиваются, ждущих событий не больше 1000 | Событий прежних точек это касается только пределом: сверх него `call.busy` |

### Добавлено

- `text`: позиция — строка и единицы UTF-16, одна на весь контракт; `text-edit`, `span`. Пересчёт из байтов Rust — `webcyclone_plugin_api::positions`.
- `texts.message`: ключ ресурса с подстановками `%{имя}`.
- `documents` и `document-handler`: открытые документы, тексты, правка нескольких файлов, события. Вклад `document-listener`.
- `project-handler`: доверие проекту, изменения файлов. Вклад `project-listener`.
- `languages` и `language-handler`: автодополнение, подсказка, сигнатуры, переходы, использования, переименование, действия, форматирование, символы документа. Вклад `language-provider`, только встроенным.
- `diagnostics`: публикация по файлам.
- `search` и `search-handler`: источники Search Everywhere. Вклад `search-source`.
- `status-bar`, вклад `status-item`; `notifications`, вклад `notification`.
- `background` и `background-handler`: работа без предела времени. Вклад `background-task`, только встроенным.
- `processes`, вклад `process`, только встроенным.
- `downloads`, вклад `download`, только встроенным.
- `icons`: что значит значок.
- Команды ядра: у `editor.open-file` необязательные `line`, `character`, `end-line`, `end-character` и абсолютный путь; `app.trust-project`.

## 0.1.0 — 2026-11-24

Первая версия: команды, сочетания клавиш, настройки, tool windows, темы, чтение каталогов проекта (`docs/decisions/0008`).
