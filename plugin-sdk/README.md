# SDK плагинов

Плагины на TypeScript для WebCyclone (этап 4, PL-1).

| Файл | Что это |
| --- | --- |
| `webcyclone.d.ts` | Объявления модуля `webcyclone:plugin`: службы, типы, обработчики, класс `ApiError`. Пишет генератор по WIT-файлам `crates/plugin_api/wit` (AR-2): `sh scripts/update-plugin-api.sh`; тест сверяет файл с WIT. Объявлено только то, что открыто сторонним плагинам |
| `check/` | Образец плагина и `tsconfig.json`, на которых `sh scripts/check-plugin-sdk.sh <каталог>` проверяет объявления настоящим `tsc` 7.0.2: образец проходит, ошибки использования API ловятся |

Соглашения объявлений: записи — интерфейсы с полями в lowerCamelCase, вариант — `{ tag, val }`, перечисление — строки как в WIT, `option` — значение или `undefined`, `s64` — `number` (больше 2^53 — отказ), `list<u8>` — `Uint8Array`, служба с `result<T, api-error>` возвращает `T` и бросает `ApiError`, `async` — `Promise`. Входной файл отдаёт обработчики объектом по умолчанию: `export default { … } satisfies Plugin`.

Шаблон плагина, примеры и руководство — шаг 12 этапа 4.
