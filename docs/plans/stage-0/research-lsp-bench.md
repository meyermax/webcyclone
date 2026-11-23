# Этап 0: языковой сервер TS, LSP-клиент на Rust, методика замеров

Дата: 2026-11-23. Машина: macOS 26.2, Apple M4 Pro, Node v26.13.1, rustc 1.97.1.

Обозначения: ✅ проверено (запуском во временной папке вне проекта или по первоисточнику, ссылка рядом), ❓ предположение, не проверялось.

Как проверялось: серверы ставились локально через `npm install --ignore-scripts` во временную папку и опрашивались самодельным LSP-зондом (Python) на игрушечном проекте из трёх файлов. Клиент без tokio собран отдельным Rust-зондом. Исходники `gpui-pre` (Apache 2.0) и `gpui-kit` (Apache 2.0) читались из архивов crates.io и GitHub. GPL-крейты Zed не открывались. Зонды в проект не сохранены.

## Выводы

1. **Сервер для этапа 0:** встроенный LSP TypeScript 7: `tsc --lsp --stdio` из `typescript@7.0.2`. Это нативный бинарник, Node для запуска не нужен, автодополнение и переход к объявлению отвечают за 1–40 мс.
2. **Сервер для первого релиза:** два пути. Проект с TypeScript ≥ 7 идёт на `tsc --lsp`. Проект с TypeScript ≤ 6 идёт на `typescript-language-server` поверх `tsserver` проекта. Второй путь обязателен: TS 7 не поддерживает плагины (Vue, Angular, Svelte, MDX, Astro) и не отдаёт рефакторинги.
3. **LSP-клиент:** `lsp-types 0.97.0` и собственный транспорт JSON-RPC поверх `async-process` + `futures-lite`. Готовые клиентские крейты привязаны к tokio или к другой версии `lsp-types`. Версию 0.97.0 диктует gpui-component: она стоит в его публичных трейтах редактора.
4. **Замеры:** в `gpui-pre 0.3.14` есть функция сборки `profiler` с готовой гистограммой задержки «ввод → кадр» и журналом кадров. Свой инструментарий для этого писать не нужно.
5. **Главный риск:** ориентир «p99 ≤ 16 мс» не определён относительно vsync. На экране 60 Гц он недостижим по построению, если в метрику входит ожидание кадра. Определение нужно зафиксировать до замеров.

## A. Языковой сервер для TS/JS

### Сравнение

| | `tsc --lsp` (TypeScript 7) | typescript-language-server | vtsls |
|---|---|---|---|
| Пакет и версия | [`typescript@7.0.2`](https://www.npmjs.com/package/typescript/v/7.0.2), 2026-07-08; в канале beta `7.1.0-beta` ✅ | [`typescript-language-server@6.1.0`](https://www.npmjs.com/package/typescript-language-server/v/6.1.0), 2026-11-12 ✅ | [`@vtsls/language-server@0.3.0`](https://www.npmjs.com/package/@vtsls/language-server/v/0.3.0), 2025-12-24 ✅ |
| Лицензия | Apache-2.0 ✅ | Apache-2.0 ✅ | MIT ✅ |
| Что это | LSP-сервер внутри нативного компилятора (Go) | Обёртка LSP над `tsserver` из TS ≤ 6 | Обёртка LSP над TS-расширением VS Code и `tsserver` |
| Запуск | `tsc --lsp --stdio` ✅ | `typescript-language-server --stdio` ✅ | `vtsls --stdio` ✅ |
| Нужен Node | Нет: бинарник `@typescript/typescript-darwin-arm64/lib/tsc` (23,7 МБ) запускается напрямую ✅ | Да, ≥ 22.22.2 (`engines`) ✅ | Да, ≥ 18 (`engines`) ✅ |
| TypeScript из проекта | Сам пакет `typescript` проекта и есть сервер ✅ | Берёт `node_modules/typescript` проекта сам: `$/typescriptVersion {6.0.3, workspace}` ✅. Своего TypeScript в пакете нет (зависимостей 0) ✅ | По умолчанию свой TS 5.9.3. TS проекта включается настройкой `vtsls.autoUseWorkspaceTsdk` ([README](https://github.com/yioneko/vtsls#typescript-version)); какую версию он реально взял, не проверено ❓ |
| Зрелость | Стабильный выпуск Microsoft. По [анонсу 7.0](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/): падений сервера на 60 % меньше, чем у 6.0 | Активен: 5 выпусков с августа 2026, 18 открытых задач ✅. README сам называет TS 7 своей заменой | Один автор, выпуск год назад, 57 открытых задач. README: «best-effort» ✅ |
| completion | ✅ | ✅ | ✅ |
| definition | ✅ | ✅ | ✅ |
| references | ✅ | ✅ | ✅ |
| rename | ✅ (с `prepareRename`) | ✅ | ✅ |
| code actions | Частично: quickfix («Add import») и `source.*` (organize, sort, remove unused, fixAll) ✅. **Рефакторингов нет:** на запрос `refactor` пришло 0 действий ✅ | ✅ quickfix, refactor (extract function/constant, move to file), `source.*.ts` | ✅ то же, что VS Code |
| formatting | ✅ документ, диапазон, on-type | ✅ документ, диапазон | ✅ документ, диапазон, on-type |
| Диагностика | Pull (`textDocument/diagnostic`) ✅ | Push (`publishDiagnostics`) ✅ | Push ✅ |
| Плагины tsserver (Vue, Angular и др.) | Нет: у TS 7.0 нет программного API ([анонс](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/)) ✅ | Да | Да |

Все три сервера объявляют инкрементальную синхронизацию (`textDocumentSync.change = 2`) и работают в UTF-16 ✅.

### Замеры зондом

Игрушечный проект из трёх файлов, поэтому цифры показывают порядок величин, а не производительность на реальном коде.

| | `tsc --lsp` 7.0.2 | tls 6.1.0 + TS 6.0.3 | vtsls 0.3.0 + TS 5.9.3 |
|---|---|---|---|
| Запуск процесса + `initialize` | 37–65 мс | 77 мс | 99–104 мс |
| `completion` сразу после `didOpen` | 34–42 мс, 3 пункта | 486 мс, **0 пунктов** | 325–369 мс, **0 пунктов** |
| `completion` после загрузки проекта | 1–7 мс | 7–31 мс | 8–25 мс |
| `definition` | ≤ 1 мс | 3–4 мс | 2–3 мс |

### Что обнаружилось при проверке

- **Ранние запросы к серверам на `tsserver` деградируют.** Пока проект грузится, tls и vtsls отвечают пустым списком дополнений, а `definition` указывает на строку импорта вместо объявления. Через 3 секунды ответы правильные. `tsc --lsp` ответил правильно сразу ✅.
- **tls не работает с TypeScript 7 в проекте.** Если другого TypeScript рядом нет, `initialize` падает: «provides no tsserver.js. No other valid TypeScript installation was found». Если есть, tls предупреждает и берёт его ✅.
- **`tsc --lsp` завершается с кодом 1** после `shutdown` и `exit`, если stdin ещё открыт (в stderr «context canceled»). При закрытом stdin код 0 ✅. Клиент не должен считать это падением.
- **`tsc --lsp` спрашивает клиента:** `workspace/configuration` и `client/registerCapability`. tls и vtsls: `workspace/configuration` и `window/workDoneProgress/create`. На все нужно отвечать, иначе сервер ждёт ✅.
- Репозиторий `microsoft/typescript-go` заархивирован, разработка идёт в `microsoft/TypeScript`. Пакет `@typescript/native-preview` заморожен на `7.0.0-dev.20260707.2` ✅.

### Другие варианты

| Вариант | Версия, лицензия | Вывод |
|---|---|---|
| `@typescript/native-preview` (`tsgo`) | 7.0.0-dev.20260707.2, Apache-2.0 ✅ | Заменён пакетом `typescript@7` |
| Biome | `@biomejs/biome@2.6.8`, MIT OR Apache-2.0 ✅ | Линтер и форматтер; как замена TS-серверу не проверялся ❓ |
| Deno LSP | не проверялся ❓ | Только для проектов на Deno ❓ |

### Рекомендация

**Этап 0.** `tsc --lsp --stdio` из `typescript@7.0.2`, запуск бинарника напрямую. Причины: не нужен Node, нет фазы деградированных ответов, стандартный LSP без нестандартных команд. Эталонный проект должен собираться под TS 7.

Дополнительно стоит прогнать тот же клиент против tls + TS 6. Это дёшево (протокол тот же) и заранее покажет отличия: push-диагностика, прогресс загрузки, пустые ранние ответы.

**Первый релиз.** Оба пути, выбор по версии TypeScript в проекте:

1. Ищем ближайший `node_modules/typescript/package.json` вверх от открытого файла.
2. Версия ≥ 7: запускаем `node_modules/@typescript/typescript-<platform>-<arch>/lib/tsc --lsp --stdio`. Правило поиска платформенного пакета взято из `typescript/lib/getExePath.js` ✅. Раскладка pnpm не проверялась ❓.
3. Версия ≤ 6 (есть `lib/tsserver.js`): запускаем закреплённый tls и передаём путь к TypeScript проекта через `initializationOptions.tsserver.path`. Нужен Node ≥ 22.22.2.
4. TypeScript в проекте нет: предлагаем установить закреплённую версию (NAV-1).

vtsls по умолчанию не рекомендую: один сопровождающий и редкие выпуски. Он уместен как выбор пользователя, которому нужно поведение «как в VS Code».

**SEC-3.** Источник: тарболы `registry.npmjs.org`. Контрольная сумма: поле `dist.integrity` (sha512), зашитое в IDE. Распаковка без `npm install`, чтобы не выполнять скрипты пакетов. Значения на 2026-11-23, получены прямым запросом к `registry.npmjs.org` ✅:

| Пакет | sha512 (`dist.integrity`) |
|---|---|
| `typescript@7.0.2` | `8FYau96o3NKOhbjKi/qNvG/W5jhzxkbdm5sj9AbZ/5T5sWqn3hJgLfGx27sRKZWTvyzCP8dLRBTf5tBTSRVUNA==` |
| `@typescript/typescript-darwin-arm64@7.0.2` | `gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA==` |
| `typescript@6.0.3` | `y2TvuxSZPDyQakkFRPZHKFm+KKVqIisdg9/CZwm9ftvKXLP8NRWj38/ODjNbr43SsoXqNuAisEf1GdCxqWcdBw==` |
| `typescript-language-server@6.1.0` | `/O/dr2CbvDS1W9jKJcBQxk4WagUQ97oBb8k/eq9cOslsbtAuC2BDPpkcULxE2SEZiPIJvVNLeNjLZe9hQl1zCQ==` |
| `@vtsls/language-server@0.3.0` | `EYTkCHNGz3MFSP7z0DZ5+WBQY5CWEH7bCUu53EaDloBTjghoi2vfZqSrS0+7WsRG03MhBhjGG9ifNee/2kixvQ==` |

- У всех пяти пакетов есть подпись реестра. Аттестация происхождения есть у tls и vtsls, у пакетов `typescript` её нет ✅.
- npm на этой машине настроен на приватное зеркало (`npm config get registry`). Поэтому сумму надо сверять с зашитым значением, а не доверять ответу реестра.

## B. LSP-клиент на Rust

### Что задаёт gpui-component

Проверено по исходникам [`gpui-kit`](https://github.com/longbridge/gpui-kit) на коммите `59d2accb` (выпуск 0.11.0, 2026-11-23) ✅:

- Редактор принимает LSP через трейты в `crates/base/src/input/editor/lsp/`: `CompletionProvider`, `DefinitionProvider`, `HoverProvider`, `CodeActionProvider` и другие.
- Методы возвращают `gpui::Task<Result<…>>` с типами из `lsp_types`: `completions(text: &Rope, offset, trigger, window, cx) -> Task<Result<CompletionResponse>>`, `definitions(…) -> Task<Result<Vec<lsp_types::LocationLink>>>`.
- В рабочем пространстве закреплено `lsp-types = { version = "0.97.0", features = ["proposed"] }`.
- Для `didChange` есть событие `InputEditsEvent` со списком `(InputEdit, Rope)`: байтовые смещения и позиции «строка, колонка» до и после правки.
- `is_completion_trigger` вызывается синхронно в главном потоке. В нём допустима только локальная проверка символа.
- В зависимостях уже есть `smol = "2"`.

### Варианты

| Крейт | Версия, дата | Лицензия | Активность | tokio | Вывод |
|---|---|---|---|---|---|
| [`lsp-types`](https://crates.io/crates/lsp-types) | 0.97.0, 2024-06-04 | MIT | Заброшен: последний коммит 2024-07, 48 открытых задач. При этом 13,9 млн загрузок за 90 дней ✅ | Нет | **Берём:** этого требует gpui-component |
| [`gen-lsp-types`](https://crates.io/crates/gen-lsp-types) | 0.11.0, 2026-07-28 | MIT | Активен, типы генерируются из метамодели LSP 3.18 ✅ | Нет | Другие типы, понадобится конвертация. Запасной вариант |
| [`lsprotocol`](https://crates.io/crates/lsprotocol) | 1.0.0-alpha.3, 2025-06-18 | MIT | Альфа ✅ | Нет | Нет |
| [`async-lsp`](https://crates.io/crates/async-lsp) | 0.2.4, 2026-04-24 | MIT OR Apache-2.0 | Жив: коммиты до 2026-08, 4 открытые задачи ✅ | Необязателен. Ядро работает на `futures::AsyncRead/AsyncWrite` (`MainLoop::new_client`, `run_buffered`) ✅ | Умеет клиент, но закреплён на `lsp-types 0.95.0` ✅: типы не совпадут с gpui-component. Плюс слой tower |
| [`tower-lsp`](https://crates.io/crates/tower-lsp) | 0.20.0, 2023-08-11 | MIT OR Apache-2.0 | Заброшен ✅ | Да ❓ | Каркас для серверов, не для клиента |
| [`tower-lsp-server`](https://crates.io/crates/tower-lsp-server) | 0.23.0, 2025-12-07 (0.24.0-rc.1) | MIT OR Apache-2.0 | Форк сообщества, жив ✅ | Да ❓ | То же: только серверы |
| [`lsp-client`](https://crates.io/crates/lsp-client) | 0.1.0, 2025-02-16 | MIT | Один выпуск, 2,2 тыс. загрузок ✅ | Да (`tokio`, `jsonrpsee`) ✅ | Нет |
| [`async-lsp-client`](https://crates.io/crates/async-lsp-client) | 0.2.3, 2025-04-15 | MIT | Мало используется ✅ | Да (`tokio` rt + process, `tower-lsp 0.20`) ✅ | Нет |
| [`lsp-server`](https://crates.io/crates/lsp-server) | 0.10.0, 2026-07-16 | MIT OR Apache-2.0 | Часть rust-analyzer, активен ✅ | Нет: потоки и `crossbeam-channel` ✅ | Каркас сервера. Его разбор сообщений можно взять для варианта «на потоках» ❓ |

### Рекомендация

`lsp-types 0.97.0` + собственный транспорт на [`async-process 2.5.0`](https://crates.io/crates/async-process) и [`futures-lite 2.6.1`](https://crates.io/crates/futures-lite) (оба Apache-2.0 OR MIT).

- **Типы совпадают с редактором.** Ответ сервера десериализуется сразу в то, что возвращает трейт gpui-component.
- **Нет tokio.** Rust-зонд на этих крейтах прошёл `initialize → didOpen → didChange (инкрементально) → completion → definition → shutdown → exit` против `tsc --lsp` и vtsls. В его `Cargo.lock` tokio нет, сборка с нуля заняла 25 секунд ✅.
- **Транспорт мал.** Обрамление `Content-Length` и маршрутизация по `id` заняли в зонде около 30 строк. Полная версия с отменой и тайм-аутами: 300–400 строк ❓.
- **Не проверено:** работа `async-process` под executor GPUI. Зонд работал под `futures_lite::future::block_on`. Реактор `async-io` живёт в собственном потоке, поэтому совместимость ожидается ❓.
- **Запасной путь:** `std::process` и два потока ОС (чтение и запись) с каналами. От executor не зависит вовсе.

### Жизненный цикл

```
UI (главный поток GPUI)            фоновые задачи                    процесс сервера
InputEditsEvent ──► очередь исходящих ──► writer ───────────────────► stdin
провайдер → Task ◄── oneshot по id ◄──── reader ◄──────────────────── stdout
статус сервера  ◄── канал событий ◄───── наблюдатель child.status()   stderr → журнал
```

| Шаг | Что делаем | На что обратить внимание |
|---|---|---|
| spawn | Из фоновой задачи: `Command::new(exe).args(["--lsp", "--stdio"])`, `current_dir(root)`, три канала `piped`, `kill_on_drop(true)` | stderr обязательно вычитывать, иначе сервер встанет на заполненном канале |
| Задачи | writer (очередь → кадр `Content-Length`), reader (кадр → маршрутизация), слив stderr, наблюдатель за завершением | Разбор JSON только в фоне |
| initialize | Запрос с тайм-аутом, затем `initialized`. В возможностях клиента: `general.positionEncodings: ["utf-16"]`, `completion`, `definition.linkSupport`, `workspace.configuration` | Ответ `capabilities` хранить: от него зависит pull или push диагностики |
| Запросы сервера | `workspace/configuration` → массив `null` по числу `items`; `client/registerCapability` и `window/workDoneProgress/create` → `null` | Неизвестный метод → ошибка `-32601`, не молчание |
| didOpen | `version = 1`, полный текст | Сериализация 3–5 МБ текста в фоне |
| didChange | Из `InputEditsEvent`: диапазон по старым позициям, текст из нового `Rope`, `version += 1` | Колонки перевести в UTF-16. Единицы `Point.column` у gpui-component: байты ❓. Порядок гарантирует единственная очередь writer |
| completion | Провайдер возвращает `Task`. Внутри: запрос, ожидание oneshot с тайм-аутом. Сброс `Task` → `$/cancelRequest` | `isIncomplete`, `itemDefaults` (их вернули tls и `tsc`), `completionItem/resolve` для деталей |
| definition | То же. Ответ бывает `Location`, `Location[]` или `LocationLink[]` | Привести к `Vec<LocationLink>` |
| shutdown | `shutdown` с тайм-аутом 2–3 с → `exit` → закрыть stdin → ждать 2 с → `kill` | Ненулевой код после `shutdown` не считать падением |
| Падение (REL-1) | EOF в reader или сработал наблюдатель: состояние «упал», все ожидающие oneshot получают ошибку, UI показывает статус. Перезапуск с нарастающей паузой и лимитом попыток, затем повторный `didOpen` открытых файлов | Никаких `unwrap` на данных сервера. Битый кадр → журнал и перезапуск |

Правила для AR-4 (ввод и кадр не ждут сервер):

- В главном потоке нет ни `block_on`, ни ожидания ответа. Только постановка в очередь и возврат `Task`.
- Отправка `didChange` не блокирует ввод: правка уходит в очередь, запись идёт в фоне.
- Десериализация ответов в фоне. Серверы на `tsserver` возвращают большие списки дополнений (об этом предупреждает [README vtsls](https://github.com/yioneko/vtsls#bad-performance-of-completion)).
- Проверка в отчёте этапа 0: замер задержки ввода при сервере, остановленном через `kill -STOP`. Результат p99 не должен измениться.

## C. Методика замеров

### Что уже есть в GPUI

Проверено по исходникам [`gpui-pre 0.3.14`](https://crates.io/crates/gpui-pre/0.3.14) (Apache-2.0, снимок `zed@f126950`; именно его закрепляет gpui-component 0.11.0) ✅:

| Средство | Где | Что даёт |
|---|---|---|
| `Window::input_latency_snapshot()` | `src/window.rs`, функция сборки `profiler` | `InputLatencySnapshot`: гистограмма hdrhistogram задержки «ввод → кадр» в наносекундах, число событий на кадр, счётчик отброшенных |
| `Window::frame_duration_snapshot()` | там же | Гистограммы: первая инвалидация → показ, длительность `Window::draw`, интервал между кадрами |
| `profiler::FrameTimingCollector` | `src/profiler.rs` | Журнал `FrameEvent::Draw` и `Present`: `dirty_at`, `draw_start`, `draw_end`, `refresh_interval`, фазы layout, prepaint, paint. Запись журнала включает `profiler::set_trace_enabled(true)` ✅; нужна ли она гистограммам, не проверено ❓ |
| `Window::on_next_frame(cb)` | `src/window.rs` | Вызов сразу после отрисовки текущего кадра |
| `Window::dispatch_keystroke(keystroke, cx)` | `src/window.rs` | Синтетическое нажатие «как будто набрал пользователь». Идёт через `dispatch_event`, значит попадает в гистограмму |
| `#[gpui::bench]`, `BenchAppContext` | функция сборки `bench-support` | Микробенчмарки на criterion 0.8.2 с безголовым рендерером Metal на macOS |
| [`gpui-fps 0.11.0`](https://crates.io/crates/gpui-fps) (Apache-2.0) | `gpui-kit/crates/fps` | Экранная панель: время кадра, P95, CPU, память. Для ручного контроля |

Как GPUI считает задержку ввода: от входа в `Window::dispatch_event` до возврата из `platform_window.draw()` в `present` ✅. Следствия:

- Очередь событий ОС, компоновщик и развёртка экрана в метрику не входят. Это задержка на стороне приложения, а не «до фотона».
- События, пришедшие во время отрисовки, в гистограмму не попадают (счётчик `mid_draw_events_dropped`).
- Замеры отбрасываются при смене видимости окна и при засыпании.

### Общие условия для всех замеров

- Только release-сборка с тем профилем, с которым пойдёт релиз. В отчёте указать `lto`, `codegen-units`, `opt-level`. Debug-сборка непоказательна.
- Питание от сети, режим энергосбережения выключен. GPUI сам снижает частоту кадров при энергосбережении и перегреве (`low_power_frame_interval`, `thermal_frame_interval`) ✅.
- Окно активно и видимо: неактивные окна GPUI тоже тормозит ✅.
- Фиксированный размер окна (например, 1440×900 точек) и один и тот же экран. В отчёте указать частоту обновления.
- Все замеры запускает один скрипт. Приложение в режиме замера пишет JSON.
- Имя бинарника `webcyclone` и флаги `--bench-*` в командах ниже условные: это предложение, их ещё нет.

### 1. Холодный старт до первого кадра

| | |
|---|---|
| Что считаем | Время от запуска процесса до показа первого кадра с содержимым окна |
| Метка начала | Скрипт берёт `clock_gettime_nsec_np(CLOCK_UPTIME_RAW)` перед запуском и передаёт в переменной окружения |
| Метка конца | При создании окна регистрируем `window.on_next_frame`. В нём берём те же часы и пишем разницу. Точнее: первое событие `FrameEvent::Present` из `FrameTimingCollector` |
| Внешняя сверка | `hyperfine` в режиме «выйти после первого кадра»: `hyperfine --warmup 3 --runs 30 --export-json startup.json './target/release/webcyclone --bench-exit-after-first-frame fixtures/project'` |
| Сброс кэша | `sudo purge` перед прогоном (`hyperfine --prepare 'sudo purge'`). Настоящий холодный старт: первый запуск после перезагрузки |
| Прогоны | Холодный: 5 запусков. Тёплый: 30 запусков после 3 разогревочных. В отчёт: медиана, p90, минимум, максимум |

Подвохи:

- `hyperfine` на машине не установлен; текущая версия 2.0.0 (MIT OR Apache-2.0) ✅. Ключи команды взяты из ветки 1.x, в 2.0.0 не перепроверены ❓. Он измеряет время до выхода процесса, то есть вместе с завершением. Основная цифра поэтому из метки приложения.
- Первый запуск после каждой сборки медленнее из-за проверки подписи системой ❓. Его отбрасывать.
- Запуск бинарника напрямую и запуск пакета `.app` через `open` дают разные цифры ❓. Для отчёта брать прямой запуск.
- gpui-component включает функцию `runtime_shaders`: шейдеры компилируются при запуске ✅. Влияние на старт не измерено ❓.
- В ТЗ не сказано, что такое «холодный»: после `purge` или просто новый процесс. В отчёте дать обе цифры.

### 2. Память

| | |
|---|---|
| Что считаем | `phys_footprint` как основная цифра (её показывает «Мониторинг системы»). RSS как справочная |
| Автоматически | В режиме замера приложение читает `task_info(TASK_VM_INFO).phys_footprint` и пишет в JSON |
| Пик за запуск | `/usr/bin/time -l ./target/release/webcyclone --bench-open-project fixtures/project --exit-after-idle 5`. Строки `maximum resident set size` и `peak memory footprint`, обе в байтах ✅ |
| Снимок в моменте | `footprint -p <pid> -j mem.json` или серия `footprint -p <pid> --sample 0.5 --sample-duration 10` ✅ (ключи проверены по `footprint -h`) |
| Разбор по категориям | `vmmap --summary <pid>`: видно долю графики, кучи, шрифтов |
| Сценарий | Открыть эталонный проект с флагом «без языковых серверов», открыть один файл, дождаться 5 секунд простоя, снять три значения с шагом 1 секунда |
| Прогоны | 5 запусков, в отчёт медиана и пик |

Подвохи:

- `phys_footprint` включает графическую память (поверхности, атласы Metal). Она растёт с размером окна и плотностью экрана. Поэтому размер окна фиксирован.
- Языковые серверы и `node` считаются отдельно: это другие процессы.
- Результат зависит от движка подсветки. У gpui-component их два, `syntect` и `tree-sitter`, выбираются функциями сборки ✅.
- В ТЗ не сказано, входит ли графическая память в 300 МБ. В отчёте дать разбивку `vmmap`.

### 3. Задержка от нажатия до кадра, p99

| | |
|---|---|
| Что считаем | Время от `dispatch_event` до конца `present` для первого события ввода в кадре. Это встроенное определение GPUI |
| Инструмент | Сборка с `gpui` (то есть `gpui-pre`) и функцией `profiler`. После сценария: `window.input_latency_snapshot().latency_histogram.value_at_quantile(0.99)` |
| Синтетический ввод | Фоновый таймер вызывает `window.dispatch_keystroke(Keystroke::parse("a")?, cx)` каждые 30–50 мс со случайным сдвигом ±5 мс, чтобы не попадать в фазу vsync |
| Объём | Не меньше 2000 нажатий на сценарий |
| Сценарии | Пустой файл; TS-файл на 5 тысяч строк с подсветкой; файл на 100 тысяч строк; то же с включённым сервером и всплывающим дополнением; то же с сервером, остановленным через `kill -STOP` |
| В отчёт | p50, p95, p99, максимум; частота экрана; `mid_draw_events_dropped`; гистограмма `draw_duration` рядом |

Подвохи:

- **vsync и 60 Гц.** У GPUI на macOS есть источник сигнала кадра (`CVDisplayLink` или `MetalFrameSource`, `gpui-pre-macos/src/display_link.rs`) и ограничитель частоты кадров ✅. Если нажатие ждёт следующего сигнала, то при 60 Гц ожидание доходит до 16,7 мс, и p99 ≤ 16 мс недостижим при любой скорости отрисовки ❓. Проверить на этапе 0: рисует ли GPUI сразу после ввода или ждёт сигнала.
- **ProMotion.** Встроенный экран этой машины: Liquid Retina XDR ✅, по спецификации 120 Гц (кадр 8,3 мс) ❓. Внешние экраны обычно 60 Гц. Замер делать на встроенном. Рядом давать `draw_duration`: эта цифра от vsync не зависит.
- **Первое нажатие после простоя** может быть медленнее: система снижает частоту, а GPUI держит полную частоту только при частом вводе (`input_rate_tracker`) ✅.
- **Синтетический ввод идёт мимо ОС.** `dispatch_keystroke` не проходит очередь событий и `NSTextInputClient`. Для разовой сверки нужен ввод через `CGEventPost`; ему требуется разрешение «Универсальный доступ», в CI это не автоматизируется ❓.
- Задержка «до фотона» больше измеряемой на 1–2 кадра ❓. Её можно снять только камерой, это вне этапа 0.

### 4. Открытие файла на 100 тысяч строк

| | |
|---|---|
| Что считаем | Время от команды «открыть файл» до первого кадра, где видимая область показана с подсветкой |
| Метка начала | Момент обработки действия открытия |
| Метка конца | `window.on_next_frame` после установки текста. Если подсветка асинхронная, две метки: первый кадр с текстом и первый кадр с подсветкой видимой области |
| Разбивка | Чтение файла; построение `Rope`; разбор для подсветки; первый кадр (фазы из `FrameTiming.phases`) |
| Режим замера | `--bench-open <файл> --runs 20`: открыть, дождаться кадра, закрыть, повторить |
| Прогоны | 20 тёплых; первый после `sudo purge` отдельно. В отчёт медиана и p90 |
| В CI | Микробенчмарк через `#[gpui::bench]` ❓ (не пробовал). Заготовка: пример `examples/large-text` в gpui-kit ✅ |

Подвохи:

- Движок подсветки решает всё: `syntect` работает построчно на регулярных выражениях, `tree-sitter` разбирает файл целиком. Зафиксировать, какой включён.
- `didOpen` с текстом на 3–5 МБ не должен входить в замер и не должен задерживать кадр.
- Перенос строк включён или выключен: указать в отчёте.
- В ТЗ не сказано, нужна ли за 300 мс подсветка всего файла или только видимой области.

### Автоматизация и CI

- Один скрипт запускает четыре сценария и собирает JSON в таблицу отчёта.
- Абсолютные цифры для отчёта снимаются на эталонной машине (M4 Pro, встроенный экран).
- В CI те же сценарии годятся только для отслеживания регрессий: размещённые macOS-раннеры виртуальные, без ProMotion, `sudo purge` и доступ к вводу ОС там ограничены ❓.

## D. Эталонные данные

### Файл на 100 тысяч строк

| Кандидат | Размер | Лицензия | Плюсы | Минусы |
|---|---|---|---|---|
| `checker.ts` из [TypeScript `v6.0.3`](https://github.com/microsoft/TypeScript/blob/v6.0.3/src/compiler/checker.ts), склеенный дважды | 54 434 строки, 3,15 МБ ✅; дважды: 108 868 строк | Apache-2.0 ✅ | Настоящий плотный код: вложенность, длинные функции, комментарии | Один экземпляр вдвое меньше нужного. Склейка синтаксически верна, но даёт дубли объявлений: для сервера не годится, для подсветки годится |
| `types.d.ts` из [`@octokit/openapi-types@29.0.1`](https://www.npmjs.com/package/@octokit/openapi-types/v/29.0.1) | 136 245 строк, 5,34 МБ ✅ | MIT ✅ | Настоящий файл нужного размера, берётся одним тарболом с контрольной суммой | Только объявления типов: однообразный синтаксис, нет тел функций |
| Генератор с фиксированным зерном | Любой | Свой код | Точный размер, масштабируется до миллиона строк, нет чужих лицензий | Синтетика; генератор надо писать и сопровождать |

Справочно: `lib/typescript.js` из `typescript@6.0.3` содержит 201 039 строк, 9,1 МБ (JavaScript, Apache-2.0) ✅. Годится как нагрузочный JS-файл.

Рекомендация: основной замер на `checker.ts` × 2, второй на `types.d.ts`. Генератор отложить до проверки масштабирования.

### Эталонный проект для CI

| Кандидат | Размер | Лицензия | Плюсы | Минусы |
|---|---|---|---|---|
| [`microsoft/TypeScript`](https://github.com/microsoft/TypeScript/tree/v6.0.3) `src/` на метке `v6.0.3` (коммит `050880ce`) | 709 файлов `.ts`, 21,3 МБ ✅ | Apache-2.0 ✅ | Почти нет внешних зависимостей; в нём же лежит `checker.ts`; стабильная метка | Нетипичная структура (много `tsconfig`, ссылки между проектами); нет TSX; работа под `tsc --lsp` 7 не проверена ❓ |
| [`excalidraw/excalidraw`](https://github.com/excalidraw/excalidraw) | 702 файла `.ts`/`.tsx`, 8,8 МБ ✅ | MIT ✅ | React и TSX, типичное клиентское приложение, средний размер | Нужен `npm ci` для типов зависимостей: время и сеть в CI |
| [`microsoft/vscode`](https://github.com/microsoft/vscode) | 16 352 файла `.ts`/`.tsx`, 246 МБ ✅ | MIT ✅ | Нагрузочный тест дерева файлов, индексации и памяти | Слишком тяжёл для запуска на каждый коммит; только ночные прогоны |

Справочно: `nestjs/nest` (MIT, 2 277 файлов, 8,4 МБ) и `trpc/trpc` (MIT, 1 477 файлов, 6,1 МБ) ✅.

Рекомендация: для этапа 0 взять `microsoft/TypeScript@v6.0.3`: один источник даёт и проект, и большой файл. `excalidraw` добавить, когда понадобится TSX. `vscode` оставить для нагрузочных прогонов.

Закрепление: по SHA коммита, загрузка скриптом с проверкой суммы и кэшем в CI. В репозиторий эталонные данные не класть. Число файлов посчитано по Git Trees API GitHub на 2026-11-23: `vscode` на `0e92f46cec` (main), `excalidraw` на `9c2e462ec2` (master). Для веток без метки оно меняется.

## E. Риски и открытые вопросы

По убыванию важности.

1. **Ориентир «p99 ≤ 16 мс» не определён относительно vsync.** На 60 Гц он может быть недостижим по построению. Нужно решение: какая метрика (на стороне приложения или «до фотона») и на каком экране.
2. **Два мира серверов TypeScript.** TS 7 без плагинов и рефакторингов, TS ≤ 6 требует Node и обёртку. Первому релизу нужны оба пути; `7.1.0-beta` уже вышла и меняет API. Открытый вопрос: откуда IDE берёт Node для второго пути.
3. **Нестабильность основы.** gpui-component выходит еженедельно (0.9.1 → 0.10.0 → 0.11.0 за две недели) и закрепляет точный снимок `gpui-pre` ✅. Средства замера (`profiler`) и трейты LSP живут в этих снимках. Версии надо закрепить на весь этап 0 и перепроверить этот документ при обновлении.
4. **`lsp-types 0.97.0` заброшен**, но навязан редактором. Часть LSP 3.17/3.18 в нём под флагом `proposed` или отсутствует; что-то придётся разбирать как сырой JSON.
5. **Кодировка позиций.** Серверы работают в UTF-16, редактор в байтах. Ошибка пересчёта проявится только на не-ASCII тексте: нужны тесты с кириллицей и эмодзи.
6. **Деградированные ранние ответы** серверов на `tsserver` и большие списки дополнений. Без учёта прогресса загрузки пользователь увидит пустое дополнение в первые секунды.
7. **Замеры в CI** дают только тренд. Абсолютные цифры зависят от одной эталонной машины.

Вопросы к ТЗ, от которых зависят цифры отчёта:

- «Холодный старт»: после сброса файлового кэша или просто новый процесс?
- Входит ли графическая память в лимит 300 МБ?
- Открытие за 300 мс: подсветка всего файла или видимой области?

## Источники

| Что | Где |
|---|---|
| Версии, лицензии, `engines`, `dist.integrity` пакетов npm | `https://registry.npmjs.org/<пакет>` (запросы 2026-11-23) |
| Версии, лицензии, даты крейтов | `https://crates.io/api/v1/crates/<крейт>` (запросы 2026-11-23) |
| Статус TypeScript 7, плагины, API | [Анонс TypeScript 7.0](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/), [README typescript-go](https://github.com/microsoft/typescript-go) (архив) |
| typescript-language-server | [README](https://github.com/typescript-language-server/typescript-language-server#readme), [CHANGELOG](https://github.com/typescript-language-server/typescript-language-server/blob/master/CHANGELOG.md) |
| vtsls | [README](https://github.com/yioneko/vtsls#readme) |
| Трейты LSP редактора, `InputEditsEvent`, закрепление `gpui-pre` | [`longbridge/gpui-kit`](https://github.com/longbridge/gpui-kit), коммит `59d2accb`: `Cargo.toml`, `crates/base/src/input/` |
| Профилировщик, хуки кадра, синтетический ввод | Архив крейта [`gpui-pre 0.3.14`](https://crates.io/crates/gpui-pre/0.3.14): `src/window.rs`, `src/profiler.rs`, `src/app/bench_context.rs`; [`gpui-pre-macos 0.3.14`](https://crates.io/crates/gpui-pre-macos/0.3.14): `src/display_link.rs` |
| Клиентские крейты | Архивы `async-lsp 0.2.4`, `lsp-client 0.1.0`, `async-lsp-client 0.2.3`, `lsp-server 0.10.0`, `lsp-types 0.97.0`, `gen-lsp-types 0.11.0` с crates.io: их `Cargo.toml` |
| Протокол | [LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/) |
| Инструменты macOS | Локально: `/usr/bin/time -l`, `footprint -h`, наличие `vmmap`, `purge`, `xctrace` (macOS 26.2) |
