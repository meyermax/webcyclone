# Пример 3: диагностика с быстрым исправлением — `acme.no-console`

Вызов `console.log` в открытом файле TypeScript или JavaScript подчёркнут как предупреждение (или ошибка — как скажет настройка `acme.no-console.severity`), стоит в окне Problems и отмечен значком на поле редактора. Alt+Enter на вызове, который один в своей строке, предлагает **Remove console.log**: строка удаляется одной правкой, и одна отмена возвращает её. Щелчок по значку делает то же.

## Что показывает

| Точка расширения | Где |
| --- | --- |
| Диагностика (PL-8) | `diagnostics.publish` от языкового поставщика `acme.no-console.checks` |
| Быстрое исправление (PL-8) | `[[language-provider]]` с `features = ["code-actions"]`; `languageHandler.codeActions`, `resolveCodeAction` |
| Правка одной транзакцией и одной отменой (PL-7) | Правки `resolveCodeAction` применяет ядро; значок — `documents.apply` |
| Декорация: значок на поле с подсказкой и командой (PL-8) | `[[decoration-source]]`, `decorations.set`, вид `gutter-icon` |
| События документов (PL-6) | `[[document-listener]]` своих языков |
| Команда только для кода | `[[command]]` с обязательными параметрами: её зовёт значок, в Find Action её нет |
| Настройка с выбором | `[[setting]]` с `choices` |

Плагин просыпается, когда открывается документ его языков (PL-3): их называют слушатель и поставщик.

## Разрешения

```toml
[permissions]
# It reads the documents it checks; the quick fix and the icon on the margin change them.
files = { read = ["project"], write = ["project"] }
```

Чтение — чтобы получить текст документа и события о нём; запись — чтобы исправление и значок могли удалить строку. Без записи ядро не применит правки исправления, а `documents.apply` кончится ошибкой `permissions.not-granted`.

## Как устроен

- `src/calls.ts` — правило: `console.log(` вне комментария `//`; вызов «один в строке», если до него только отступ, а после закрывающей скобки — только `;`.
- `src/lines.ts` — копия строк открытых документов, тот же файл, что у `acme.todo`: правка смотрит только на свои строки, весь текст читает команда `acme.no-console.check` (у события 50 мс, у команды 5 с).
- `src/main.ts` — обработчики. Диагностика и значки публикуются для версии текста, которую плагин прочитал, — на каждую правку, даже когда вызовы в её строках те же: редактор показывает диагностику только своей версии и снимает подчёркивания прежней при каждой правке, а вызовы ниже правки могли сдвинуться. Дешевле не пересчитывать, а публиковать: вызовы файла хранятся сдвинутыми (`merge` в `src/lines.ts`), просматриваются только строки правки:

```ts
  const fresh = callsInLines(lines, changed.first, changed.last);
  const before = published.get(path) ?? [];
  const lineOf = (call: Call) => call.range.start.line;
  const calls = merge(before, changed, fresh, lineOf, moved);
```

Исправление не правит текст само — оно отдаёт правку ядру:

```ts
    resolveCodeAction(_provider, document, data) {
      // The core applies the edits: one transaction, one step of undo (PL-7).
      return [removal(document.path, Number(data))];
    },
```

Если строка изменилась между Alt+Enter и выбором исправления, плагин отвечает ошибкой `acme.no-console.moved` с подсказкой нажать Alt+Enter снова.

## Приём: проснувшись, прочитать состояние

Плагин будит открытый документ его языков, но событие `opened` ждёт загрузки не дольше 40 мс; загрузка дольше — и плагин получает не само событие, а `lost`, когда загрузится (`docs/decisions/0090`). Поэтому верхний уровень модуля сам проверяет уже открытые документы, а не полагается на первое событие:

```ts
// Woken, it checks the documents that are open already: the event that woke it may have come before it was loaded,
// and then it hears only that events were lost (README, "Woken, it reads the state").
checkOpenDocuments();
```

Документ, который уже читается, второй раз не читается (`toRead` в `src/lines.ts`): `lost` после этого не удваивает работу.

## Попробовать

Скопируйте папку в каталог плагинов, разрешите плагину чтение и запись файлов проекта и откройте файл с `console.log("x");`.

Тесты на этом примере: `crates/app/tests/application/examples.rs` и `crates/plugin_host/tests/examples`.
