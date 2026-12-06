# Пример 2: окно инструмента со списком — `acme.todo`

Окно **TODO** внизу показывает пометки TODO и FIXME из файлов проекта: текст пометки, файл и строку. Enter или двойной щелчок по строке открывает файл и выделяет слово пометки. Список следует за правками открытых файлов, ещё не сохранёнными, и за изменениями файлов на диске; кнопка в заголовке окна просматривает проект заново. Строка состояния показывает число пометок («TODO: 3»), Search Everywhere находит пометки по тексту.

## Что показывает

| Точка расширения | Где |
| --- | --- |
| Окно инструмента со списком (PL-9) | `[[tool-window]]` с `content = "list"`, `toolWindowHandler.listItems` |
| Кнопка в заголовке окна | `actions` окна — команда `acme.todo.refresh` |
| Выбор строки — открыть файл на месте | `toolWindowHandler.event`, `activated`; команда ядра `editor.open-file` |
| Элемент строки состояния (PL-9) | `[[status-item]]` с `initial` — текст до пробуждения, `statusBar.update` |
| События документов и проекта (PL-6) | `[[document-listener]]`, `[[project-listener]]`, `documentHandler.event`, `projectHandler.event` |
| Источник Search Everywhere (PL-10) | `[[search-source]]` вида `symbols`, `searchHandler.search`, `search.add` |
| Чтение файлов проекта | `project.readDirectory`, `documents.read`, `documents.languageOf` |
| Настройка-список | `[[setting]]` вида `texts`: слова пометок |
| Несколько модулей | `src/main.ts` импортирует `./marks.ts` и `./scan.ts` |

До пробуждения кода видны окно и его кнопка, команды в Find Action и элемент строки состояния с текстом «TODO» из манифеста (PL-3). Плагин будит показ окна, открытый документ (слушатель всех языков), поиск символов или щелчок по элементу строки состояния.

## Разрешения

```toml
[permissions]
# It reads the files of the project to find the marks, and changes none.
files = { read = ["project"] }
```

Без него `project.readDirectory` и `documents.read` кончаются ошибкой `permissions.not-granted`, а события документов до плагина не доходят. Плагин не падает: он показывает уведомление «TODO could not read all the files of the project: … (permissions.not-granted)».

## Как устроен

- `src/marks.ts` — правило: первое из слов настройки целым словом в строке и остаток строки. Только строки, без служб API.
- `src/scan.ts` — обход проекта: каталоги с точкой, `node_modules` и подобные, символические ссылки и файлы данных пропускаются; не больше 2000 файлов за раз. Файл, который пропал, не текст или слишком велик для редактора, пропускается молча; первая другая ошибка службы запоминается и показывается.
- `src/lines.ts` — копия строк открытых документов: правка смотрит на свои строки (ниже).
- `src/main.ts` — обработчики. Событие документа помечает его текст из памяти сразу; работа дольше предела события (50 мс) — перечитать файлы с диска — идёт командой плагина, одной на много событий (ниже):

```ts
          lookAgain.add(changed);
```

Окно спрашивает строки, не дожидаясь просмотра проекта: первый ответ запускает просмотр и отдаёт то, что найдено, а просмотр по окончании зовёт `toolWindows.refresh` — ядро спросит снова.

## Приём: правка смотрит на свои строки

У события правки 50 мс, сколько бы строк ни было в файле. Плагин, который на каждое нажатие читает и просматривает весь текст, на файле в несколько тысяч строк перестаёт укладываться: его события кончаются по пределу, а показ отстаёт от правок. Поэтому плагин держит копию строк открытого документа, применяет к ней правки события и просматривает заново только строки, которых они коснулись:

```ts
          const followed = follow(event.val);
          if (followed === undefined) {
            readLater(event.val.path);
          } else {
            markLines(event.val.path, followed.lines.lines, followed.changed, words());
          }
```

Весь текст читается, когда документ открывается и когда плагин что-то пропустил (версии события не сходятся с копией), — командой плагина, у которой 5 с:

```ts
function readLater(path: string): void {
  if (toRead(path)) {
    reading.add([path]);
  }
}
```

Найденное до правки остаётся там, где было, после изменённых строк сдвигается на число добавленных или убранных строк, в изменённых — найдено заново (`merge` в `src/lines.ts`).

## Приём: одна команда на много событий

Событие, которому нужно больше 50 мс, оставляет работу команде плагина. Но событий бывает много сразу: «Close Other Tabs» при ста вкладках — сто событий `closed` подряд. Команда на каждое событие упрётся в пределы: у плагина не больше 64 команд в полёте (обработчик начат и не кончился) и не больше 1000 начатых, которые ждут своей очереди, — дальше `call.too-many`. А `commands.execute` не даёт ничего, чем можно дождаться конца команды. Поэтому события копят пути, и одна команда берёт всё, что накопилось к её началу:

```ts
  /** Adds paths and starts the command, unless one is started already: the paths added meanwhile go with it. */
  add(paths: Iterable<string>): void {
    for (const path of paths) {
      this.paths.add(path);
    }
    // A command that did not begin within the time a command waits for its turn is started again.
    const waits = this.started !== undefined && Date.now() - this.started < 10_000;
    if (waits || this.paths.size === 0) {
      return;
    }
    commands.execute(this.command, [{ name: "paths", value: { tag: "texts", val: [] } }]);
    this.started = Date.now();
  }
```

Команда забирает накопленное (`take`), и путь, пришедший после её начала, запускает следующую. Так же устроено чтение документов целиком (`reading`): открытие сотни файлов — одна команда `acme.todo.read`.

## Приём: проснувшись, прочитать состояние

Плагин спит, пока он не нужен (PL-3), и о том, что менялось, пока он спал, ему не говорят. Событие, которое его будит, ждёт загрузки не дольше 40 мс; загрузка дольше — и плагин получает не само событие, а `lost`, когда загрузится (`docs/decisions/0090`). Поэтому верхний уровень модуля сам смотрит проект и открытые документы, а не ждёт первого события:

```ts
// Woken, it looks at the project and its open documents: the event that woke it may have come before it was loaded,
// and then it hears only that events were lost; what changed while it slept it was never told (README, "Woken, it
// reads the state").
startLooking();
```

`startLooking` запускает просмотр один раз (команда `acme.todo.refresh`): показ окна, поиск и событие, пришедшие следом, его не повторяют.

## Попробовать

Скопируйте папку в каталог плагинов, откройте проект с пометками TODO и выполните **TODO** из Find Action. Человек подтверждает разрешение в окне при первой загрузке плагина.

Тесты на этом примере: `crates/app/tests/application/examples.rs` и `crates/plugin_host/tests/examples` (правка модуля `src/marks.ts`).
