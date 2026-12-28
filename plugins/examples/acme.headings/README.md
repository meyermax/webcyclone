# Пример 4: окно с деревом, право и настройка — `acme.headings`

Окно **Headings** слева показывает файлы Markdown проекта и заголовки каждого. Enter или двойной щелчок открывает файл на заголовке, кнопка в заголовке окна смотрит на проект заново. Глубину заголовков человек выбирает в Settings, на странице плагина.

С этого примера удобно начинать своё окно: в нём есть всё, что для этого нужно, и ничего лишнего.

## Что показывает

| Точка расширения | Где |
| --- | --- |
| Окно с деревом | `[[tool-window]]` с `content = "tree"`, `toolWindowHandler.treeChildren` |
| Команда, которая показывает и прячет окно | `toggle-command`, `toolWindows.toggle` |
| Кнопка в заголовке окна | `actions` окна — команда `acme.headings.refresh` |
| Открыть файл на месте | `toolWindowHandler.event`, `activated`; команда ядра `editor.open-file` |
| Свой рисунок на кнопке окна | `icon = { picture = "icons/headings.svg" }` |
| Право читать файлы проекта | `[permissions]`, `project.readDirectory`, `documents.read` |
| Настройка с выбором | `[[setting]]` с `choices`, `settings.get`, `settingsHandler.changed` |
| Изменения файлов | `[[project-listener]]`, `projectHandler.event` |

## Дерево

Рисует дерево программа, плагин только отвечает на вопрос «что под этим узлом». Без `parent` спрашивают верхний уровень:

```ts
    async treeChildren(_window, parent) {
      if (parent === undefined) {
        return (await files()).map(fileNode);
      }
```

Уровень спрашивают, когда человек раскрывает узел, поэтому помнить дерево плагину незачем. Что за узел, говорит его `id`: он уникален в окне и не меняется, пока узел тот же. По нему программа находит раскрытые и выбранные узлы после обновления.

Содержимое изменилось — попросите спросить заново. Раскрытое останется раскрытым:

```ts
      toolWindows.refresh(TREE, undefined);
```

`expanded: true` раскрывает узел сразу. Так раскрываются первые 500 узлов окна, остальные раскроет человек.

## Рисунок

```toml
icon = { picture = "icons/headings.svg" }
```

Файл лежит в папке `icons` плагина, до 16 КиБ. В нём бывают только фигуры: `path`, `rect`, `circle` и подобные, без скриптов, ссылок, стилей и текста. Программа рисует его одним цветом темы, поэтому второй файл для тёмной темы не нужен. Подойдёт и готовый значок: `icon = { action = "structure" }`.

## Право

```toml
[permissions]
# It reads the files of the project to find the headings, and changes none.
files = { read = ["project"] }
```

Программа спросит человека до первой загрузки. Зачем вам право, скажите в `strings/en.toml`: эти слова видны в вопросе, отдельно от слов программы и с пометкой, что они ваши.

```toml
[permissions]
files-read = "To find the headings of the Markdown files. It changes no file and sends nothing."
```

Не разрешили — плагин работает без права, а `project.readDirectory` бросает `ApiError` с кодом `permissions.not-granted`. Окно покажет её вместо дерева, поэтому ловить её здесь не нужно.

## Настройка

```toml
[[setting]]
key = "acme.headings.depth"
kind = "integer"
default = 3
description-key = "settings.depth"
```

Страница плагина в Settings появляется сама. С `choices` значение выбирают из списка, другое в файле настроек не примут. Читайте настройку там, где она нужна, а не один раз при загрузке:

```ts
  const value = settings.get(DEPTH);
```

Когда человек её меняет, приходит `settingsHandler.changed`.

## Проверить у себя

Скопируйте папку в каталог плагинов (`plugin-sdk/README.md`, «Папка»), откройте проект, разрешите чтение и найдите **Headings** в Find Action.
