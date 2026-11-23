# Этап 0. Оценка Rust-ядра OpenIDEA как донора кода

- Источник: <https://github.com/l0ng-ai/openidea>, `git clone --depth 1`, коммит `5006e1934da26a991b6369120aef39681755a997` (2026-11-23 19:41 +0200). Все пути ниже — относительно этого коммита.
- Дата исследования: 2026-11-23. Ничего не собиралось и не запускалось: тесты OpenIDEA **не прогонялись**, качество оценено по чтению кода и по числу тестов.
- Пометки: **[П]** — проверено по исходникам или API GitHub/crates.io; **[Д]** — предположение, не проверено.
- Оценки трудоёмкости: S — до ~3 дней, M — 1–2 недели, L — от 3 недель. Все оценки — **[Д]**.

## Главное

- Репозиторий существует и соответствует описанию в ТЗ: это IDE в стиле IntelliJ IDEA с Rust-ядром и UI на TypeScript **[П]**.
- Лицензия Apache-2.0 — совместима с нашей, код брать можно при сохранении уведомлений **[П]**. Среди 1073 пакетов `Cargo.lock` нет GPL и AGPL; LGPL — только как необязательный вариант у `r-efi` **[П]**.
- Ядро отделено от UI-фреймворка лучше, чем ожидалось: ни один крейт в `crates/` не зависит от Tauri, есть headless-бинарник `openidea-server` **[П]**. Связь идёт через общий крейт `ide-core` (ошибки, пути, координаты UTF-16, шина событий, настройки) и derive-макрос `specta` — их придётся тащить или вычищать.
- Рекомендация: **использовать как донора выборочно**. Первыми смотреть `ide-vcs`, пару `ide-vfs` + `ide-search`, затем `ide-jsonrpc` + `ide-lsp`. Keymap JetBrains есть готовый, как данные, под Apache-2.0.
- Главный риск — молодость и скорость изменений проекта: публичной истории один месяц, 3614 коммитов, 47 релизов.

## A. Что это за проект

| Параметр | Значение | Источник |
|---|---|---|
| Назначение | «The IDE you know, rebuilt in Rust»: keymap, tool windows и Search Everywhere в стиле IntelliJ IDEA; редактор, code insight, отладчик, Git, терминал, БД- и HTTP-клиенты, 60+ языков | [П] `README.md` |
| Версия | 0.1.50; последний релиз v0.1.50 от 2026-11-21; всего 47 релизов | [П] `Cargo.toml`, GitHub API `/releases` |
| Последний коммит | 2026-11-23 (в день исследования) | [П] `git log -1` |
| Первый коммит | `9a2025b`, 2026-10-22, «Initial open-source release» — история до публикации не видна | [П] GitHub API `/commits`, последняя страница |
| Коммитов | 3614 за ~33 дня | [П] GitHub API, заголовок `Link` |
| Авторов | 199 (включая анонимных); 1986 коммитов (55 %) у аккаунта `l0ng-ai` | [П] GitHub API `/contributors?anon=1` |
| Звёзды / форки / открытые issue+PR | 9959 / 957 / 273 | [П] GitHub API |
| Объём | Rust: 464 437 строк (`crates/` + `src-tauri/`, из них 70 180 в каталогах `tests/`); TypeScript без тестов: 404 755 строк в `src/` | [П] `wc -l` |
| Зрелость | Ранняя: 0.1.x, релиз каждые 1–2 дня; plugin API назван «still a preview» | [П] `README.md` |
| Разработка с ИИ | В первом коммите есть трейлер `Claude-Session:`; в корне `AGENTS.md`, `.agents/skills/`, `.claude/` | [П] |

**UI и связь с Rust [П]**

- Оболочка — **Tauri 2** (webview): `src-tauri/Cargo.toml` (`tauri = "2"`), `src-tauri/tauri.conf.json`.
- Фронтенд — React 19 + zustand; редактор — **CodeMirror 6**; терминал — **xterm.js** (`package.json`).
- Команды: объявляются один раз макросом `#[command(trust = …)]` в `crates/ide-host/src/ops/*` (634 объявления); адаптер Tauri, обработчик удалённого сервера и TS-типы выводятся макросом из `crates/ide-command`. Ещё 205 команд только для десктопа — `#[desktop_command]` в `src-tauri/src/commands/*`.
- Типы: все IPC-типы получают `#[derive(specta::Type)]`, из них генерируется `src/bindings.ts` (14 086 строк).
- События backend → UI: один enum `IdeEvent` (`crates/ide-core/src/event.rs`, 521 строка) через трейт `EventSink`; `src-tauri` пересылает его в webview как событие `ide://event`.
- Потоки данных (вывод терминала, результаты поиска): `tauri::ipc::Channel<T>`, в ядре обёрнуто в собственный `ops::Channel<T>` (`crates/ide-host/src/ops/mod.rs`).
- Соглашение IPC: строки с 0, колонки и смещения в **UTF-16** (`AGENTS.md`, `crates/ide-core/src/text.rs`).
- Ядро без UI: `crates/ide-host` — «The IDE backend without a UI toolkit», бинарник `openidea-server` отдаёт те же команды по JSON-RPC 2.0 через stdio (`crates/ide-host/src/rpc.rs`). Это прямое подтверждение, что ядро работает без webview.

## B. Лицензия

| Что | Значение | Источник |
|---|---|---|
| `LICENSE` | Apache License 2.0 | [П] `LICENSE` |
| `Cargo.toml` (workspace) | `license = "Apache-2.0"`; все крейты наследуют через `license.workspace = true` | [П] `Cargo.toml`, `crates/*/Cargo.toml` |
| `package.json` | `"license": "Apache-2.0"` | [П] |
| `NOTICE` | Есть. Упоминает код и иконки JetBrains (IntelliJ Platform, Apache-2.0) и термины из vscode-loc (MIT) | [П] `NOTICE` |
| Сторонние части | `THIRD_PARTY_LICENSES.md`: иконки JetBrains expui, алгоритмы графа VCS-лога и diff из intellij-community (Apache-2.0), словари Hunspell (MIT/BSD), запросы nvim-treesitter и др. | [П] |

**Совместимость с Apache 2.0: да [П по тексту лицензии, вывод — Д, не юридическое заключение].** Лицензии совпадают. Обязанности при заимствовании (п. 4 Apache-2.0):

- сохранить копирайты и перенести в наш `NOTICE` относящиеся к взятому коду строки из их `NOTICE`;
- пометить изменённые файлы;
- для `crates/ide-vcs/src/bek.rs` сохранить копирайт JetBrains — это адаптация алгоритмов из intellij-community (`THIRD_PARTY_LICENSES.md`, раздел «VCS log graph algorithms»).

**GPL/AGPL/LGPL среди зависимостей Rust-части**

- Политика проекта [П]: `deny.toml` разрешает только MIT, Apache-2.0, BSD-2/3, ISC, Zlib, 0BSD, CC0-1.0, Unlicense, MIT-0, MPL-2.0, Unicode, CDLA-Permissive-2.0, OpenSSL. GPL/LGPL/AGPL в списке нет. CI запускает `cargo deny check` (`.github/workflows/ci.yml`, строки 255–264).
- Фактическая проверка по `Cargo.lock` **завершена** [П]: для каждого из 1073 пакетов поле `license` запрошено у API crates.io по точной версии. Итог:
  - **GPL и AGPL нет ни в одном пакете.**
  - **LGPL** встречается только как один из вариантов на выбор: `r-efi` 5.3.0 и 6.0.0 — `MIT OR Apache-2.0 OR LGPL-2.1-or-later` (приходит через `getrandom`). Берётся под MIT или Apache-2.0, копилефт не действует.
  - **MPL-2.0** (копилефт на уровне файла, разрешён в `deny.toml`) — 7 пакетов: `nucleo-matcher` (нужен `ide-index`), `spellbook` (нужен `ide-spell`), `option-ext` (через `dirs-sys`), `cssparser`, `cssparser-macros`, `selectors`, `dtoa-short` (через `dom_query`). Нас касается `nucleo-matcher`, если берём `ide-index`: использовать как неизменённую зависимость можно, править его файлы — значит публиковать правки под MPL **[Д, не юридическое заключение]**.
  - 1018 пакетов из crates.io — разрешительные лицензии (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, Unlicense, CC0, CDLA-Permissive-2.0 и их сочетания); пакетов без поля `license` нет.
  - 48 пакетов — сам workspace (Apache-2.0); 7 пакетов `sqlx*` — из git-форка, через crates.io не проверялись.
- Проверка покрывает поле `license` в метаданных, а не тексты лицензий внутри архивов. Каждый крейт, который мы возьмём, проходит наш собственный `cargo-deny` вместе со своими зависимостями (шаг 6 плана этапа 0).
- Одна зависимость берётся из git-форка: `sqlx` из `github.com/l0ng-ai/sqlx` (нужна только `ide-db`, нам не требуется) [П] `Cargo.toml`.
- На Linux `src-tauri` линкуется с системными GTK и WebKitGTK (LGPL) через крейты `gtk`, `webkit2gtk`. Это касается только оболочки Tauri, которую мы не берём [П по `src-tauri/Cargo.toml`; лицензии системных библиотек — Д].

## C. Карта Rust-части

Всего 47 крейтов в `crates/` плюс `src-tauri`. Общие свойства [П]:

- **Tauri**: зависимость `tauri` есть только у `src-tauri`. В `crates/` слово `tauri::` встречается лишь в комментариях и в коде, который генерирует макрос `ide-command`.
- **specta**: 38 из 47 крейтов зависят от `specta` безусловно (без feature-флага) — ради `derive(Type)` на DTO. Без specta: `ide-cli`, `ide-clipboard`, `ide-command`, `ide-drag-out`, `ide-flutter`, `ide-jdwp`, `ide-jsonrpc`, `ide-jvm-attach`, `ide-mcp`.
- **ide-core**: от него зависят почти все. Это «общий словарь»: `IdeError`/`IdeResult`, `IpcPath`, `Pos`/`Range` в UTF-16, идентификаторы, `IdeEvent` + `EventSink`, монолитные `Settings`, запуск процессов.
- **Тесты**: в колонке — число атрибутов `#[test]` / `#[tokio::test]` в крейте. Строки — все `.rs` крейта, включая тесты.

| Крейт | Что делает | Строк | Внутренние зависимости | Связь с UI/IPC | Тесты |
|---|---|---:|---|---|---:|
| `ide-core` | Общие типы: ошибки, пути, координаты, события, настройки, процессы | 10 716 | — | specta; `IdeEvent` на все фичи; `settings.rs` 2461 строка | 144 |
| `ide-text` | Rope-документы (ropey), наборы правок, перевод UTF-16 ↔ байты | 1 179 | core | specta | 22 + proptest, bench |
| `ide-vfs` | ФС: листинг каталога, чтение/запись с определением кодировки, watcher, обход проекта, архивы | 7 137 | core | specta; watcher шлёт `IdeEvent::FsChanged` через sink и callback | 99 |
| `ide-search` | Find/Replace in Files на крейтах ripgrep | 4 258 | core, vfs | specta; `IpcPath`; колонки UTF-16 | 98 + bench |
| `ide-index` | Фоновый индекс файлов и символов: redb + nucleo | 6 741 | core, language | specta; `IdeEvent::IndexState` | 76 + 2 bench |
| `ide-language` | Реестр языков (`languages/*.toml`, 86 файлов), определение языка, outline/folding на tree-sitter; 36 встроенных грамматик | 11 316 | core, extension, text | specta | 188 |
| `ide-syntax` | Структурный сервис на tree-sitter (запасной путь, когда нет LSP) | 3 869 | core, language, text | specta | 46 |
| `ide-jsonrpc` | Транспорт Content-Length и JSON-RPC 2.0 peer для LSP и DAP | 1 613 | core (`process`, `IdeError`) | нет specta | 36 |
| `ide-lsp` | Менеджер LSP-серверов: жизненный цикл, синхронизация документов, запросы в IDE-типах | 33 351 (≈10 000 — `tests/`) | core, jsonrpc, language, text, vfs, jvm-inspect | specta; `IdeEvent` (26 обращений к `event::`) | 444 |
| `ide-vcs` | Git: чтение через gitoxide (`gix`), запись через CLI `git` | 33 204 (≈10 500 — `tests/`) | **только core** | specta; `IpcPath` | 433 |
| `ide-terminal` | PTY-сессии (portable-pty), батчинг вывода, shell integration | 1 939 | core | specta; `IdeEvent::TerminalExited`; вывод отдаётся строками для xterm.js | 39 |
| `ide-run` | Run-конфигурации: автоопределение (в т. ч. npm-скрипты), процессы, вывод | 18 392 | core, build, language | specta | 277 |
| `ide-workspace` | Модель проекта: открытые документы, слои настроек, недавние проекты, local history | 15 774 | core, text, vfs | specta | 250 |
| `ide-extension` | Ядро плагинов без Wasm: манифест, capabilities, реестр точек расширения | 5 317 | core (объявлен; обращений к `ide_core` в `src/` не найдено) | specta | 83 |
| `ide-plugin` | Wasm-рантайм плагинов: wasmtime 49, component model, WASI p2 | 12 733 | core, extension | specta | 58 |
| `ide-mcp` | MCP-сервер IDE: Streamable HTTP на 127.0.0.1, discovery-файл, stdio-мост | 2 225 | **нет** | нет specta | 25 |
| `ide-cli` | Команда `openidea`: запрос запущенному приложению по локальному сокету | 1 048 | **нет** | нет | 23 |
| `ide-command` | Proc-macro: объявление команд, генерация адаптеров Tauri и сервера | 976 | нет | генерирует код для Tauri | 0 |
| `ide-host` | Сборка ядра: `Host`, 634 команды, JSON-RPC-сервер, MCP-инструменты, хост плагинов | 100 645 | почти все | specta; собственный `Channel<T>` | 1 089 |
| `src-tauri` | Оболочка: окна, меню, заголовок, обновления, десктоп-команды | 19 056 | почти все | **Tauri 2** | 189 |
| Остальные 28 | agent (40 284), db (18 251), sdk (18 448), build (17 540), dap (17 248), tools (9 919), heap, jdwp, ssh, remote, notebook, docker, http, streams, scaffold, profiler, jvm-attach, github, coverage, spell, web, analysis, flutter, clipboard, android, fonts, drag-out, jvm-inspect | ≈172 700 | — | — | — |

Дополнительно [П]: `wit/` — 29 файлов, 2472 строки WIT, пакет `openidea:plugin@1.15.0`; `sdk/rust/openidea-plugin` — гостевой SDK.

## D. Вердикты по нашим потребностям

| Потребность | Где в OpenIDEA | Вердикт | Причина | Объём |
|---|---|---|---|:-:|
| **LSP-клиент** | `ide-lsp` + `ide-jsonrpc` + `ide-language` + `ide-text` | **Брать с переделкой** | Зрелый менеджер: несколько серверов на язык со слиянием результатов, инкрементальная синхронизация, mock-сервер на 8468 строк тестов. Конфигурация vtsls / typescript-language-server уже описана в `languages/typescript.toml`. Но тянет 5 внутренних крейтов, 36 грамматик tree-sitter и ≈5700 строк Java/Kotlin/Go-специфики (`jdtls.rs` и `jdtls/*`, `go_mod.rs`, `go_scope.rs`, `kotlin_lsp.rs`, `java_project.rs`), которую надо вырезать. Типы в UTF-16 | L |
| ↳ транспорт JSON-RPC | `ide-jsonrpc` | **Брать с переделкой** | 1613 строк, нет specta. Из `ide-core` нужны только `process::*` и `IdeError`. Пригодится и для LSP, и для `control_api` | S |
| **Git** | `ide-vcs` | **Брать с переделкой** | Единственная внутренняя зависимость — `ide-core` (ошибки, `IpcPath`, `process`, `workflow_settings`). 433 теста. Чтение на `gix`, запись через CLI — хуки, подпись и креды работают как в консоли. Переделка: заменить `IpcPath` и `specta` либо взять урезанный `ide-core` | M |
| **Терминал (pty)** | `ide-terminal` | **Только как образец**; `integration.rs` и `resolve_shell` — брать | Эмулятора терминала нет: рендерит xterm.js, наружу отдаются `String`-чанки, порезанные по границам UTF-8. Для GPUI нужен свой эмулятор, обычно со своим PTY-слоем **[Д]**. Ценное: скрипты shell integration для zsh/bash/fish (OSC 7, OSC 133), выбор шелла, backpressure на 16 МБ | S |
| **Поиск по тексту** | `ide-search` | **Брать с переделкой** | 4258 строк на `grep-searcher` / `grep-regex` / `ignore`. Оверлей несохранённых буферов, отмена, замена с preview, 98 тестов и bench. Зависит от `ide-vfs` и немного от `ide-core`. Колонки UTF-16 — пересчитать под наш буфер | S–M |
| **Поиск по именам файлов** | `ide-index` (`find_files`, `find_dirs`) | См. «Индексация» | Отдельного модуля нет | — |
| **Файловый watcher** | `ide-vfs/src/watch.rs` + `rules.rs` | **Брать с переделкой** | 2265 строк: debounce 100 мс, нативный рекурсивный watch на macOS/Windows, по одному watch на каталог на Linux (чтобы не исчерпать inotify), запасной polling, учёт `.gitignore`. Переделка: заменить `SharedSink`/`IdeEvent` на наш callback | S–M |
| **Дерево проекта** | backend: `ide_vfs::read_dir`, `natural_cmp`; модель и UI: `src/features/project-tree/*.ts(x)` | `read_dir` — **брать как есть** (приходит вместе с `ide-vfs`); модель дерева — **только как образец** | Rust-часть — только листинг с исключениями и естественной сортировкой. Вся логика дерева (режимы показа, select-in, refactor-диалоги) написана на TS | S |
| **Keymap JetBrains** | `src/platform/keymaps/intellij-macos.ts`, `intellij-windows.ts` | Данные — **брать с переделкой**; движок (`src/platform/keymap.ts`) — **только как образец** | Это TS, не Rust. Файлы — плоские таблицы «id действия → список сочетаний», легко конвертируются в TOML/JSON. Нужна наша таблица id действий. См. раздел E | S |
| **Настройки** | `ide-core/src/settings.rs` + `*_settings.rs`, `ide-workspace/src/settings.rs` | **Только как образец** | Схема — один типизированный struct на все фичи OpenIDEA (агенты, БД, Java…). Нам нужны настройки через реестр расширений. Полезна идея слоёв «defaults → глобальный `settings.toml` → проектный» и запись через `toml_edit` с сохранением форматирования | S (своя реализация) |
| **Индексация / Search Everywhere** | `ide-index`; UI: `src/features/search/everywhere/*` | Индекс — **брать с переделкой** (вторая очередь); UI и ранжирование — **только как образец** | Индекс файлов и символов в redb, fuzzy на nucleo, фоновый worker, «dumb mode». Символы требуют `ide-language` со всеми грамматиками. Для этапа 0 файловую часть проще написать на nucleo напрямую **[Д]** | M–L |
| **npm-скрипты** | `ide-run/src/detect.rs` (`detect_node`, `push_scripts`), `ide_core::project_roots::{package_manager, node_workspace_members}` | **Только как образец** | ≈150 полезных строк внутри файла на 1661 строку, завязанного на `RunConfig`. Полезные детали: выбор менеджера пакетов, обход workspace-пакетов, определение тест-раннера по тексту скрипта | S (своя реализация) |

**Не из списка, но попадает в нашу структуру крейтов [П по коду, применимость — Д]**

| Наш крейт | Кандидат | Вердикт | Причина | Объём |
|---|---|---|---|:-:|
| `control_api` (MCP) | `ide-mcp` | Брать с переделкой | 2225 строк, ноль внутренних зависимостей. Streamable HTTP, bearer-токен, защита от DNS rebinding, discovery-файл, stdio-мост. Инструменты подаются через `ToolRegistry` | S–M |
| `control_api` (сокет) | `ide-cli`, `ide-host/src/rpc.rs` | Только как образец | Свой протокол поверх локального сокета; `rpc.rs` — пример того, как одни и те же команды отдаются по JSON-RPC | S |
| `core` (реестр точек расширения), `plugin_api` | `ide-extension`, `wit/` | Только как образец | Манифест `plugin.toml`, capabilities с уровнями риска, реестр с двухфазным `prepare`/`commit`. WIT-мир заточен под их API | M |
| `plugin_host` | `ide-plugin` | Только как образец | wasmtime 49 + component model: отдельный `Store` на плагин, fuel, дедлайн, лимит памяти, actor-поток. QuickJS у них нет | M |

## E. UX-образцы в стиле JetBrains

**Keymap [П]**

| Файл | Действий | Комментарий |
|---|---:|---|
| `src/platform/keymaps/intellij-macos.ts` | 403 | «matching IntelliJ IDEA's "macOS" keymap» |
| `src/platform/keymaps/intellij-windows.ts` | 403 | «Default keymap on Windows and Linux, matching IntelliJ IDEA's "Windows" keymap» |
| `src/platform/keymaps/vscode-macos.ts`, `vscode-windows.ts`, `eclipse-*.ts` | 405 / 46 / 158 / 161 | Альтернативные пресеты |
| `src/platform/keymaps/ideaParity.test.ts` | — | Сверка с `$default.xml` и `Mac OS X 10.5+.xml` из IDEA |
| `src/platform/ideaActions.ts` | 98 | Таблица «id действия IDEA → id действия OpenIDEA» |
| `src/platform/ideaKeymap.ts` | — | Импорт пользовательского keymap IDEA из XML |

- **Готовый keymap для macOS и для Windows/Linux есть.** Отдельного файла для Linux нет: Linux использует `intellij-windows` (вариантов GNOME/KDE из IDEA нет).
- Формат: `Record<string, string[]>`. Синтаксис сочетаний: `Meta+Shift+O`; аккорды через пробел (`Meta+K Meta+C`); двойное нажатие модификатора (`Shift Shift`); мышь (`Button4`, `WheelUp`). Клавиши сопоставляются по физической позиции.
- **Лицензия: Apache-2.0** — общая лицензия репозитория; у файлов нет своих заголовков, в `THIRD_PARTY_LICENSES.md` они не упомянуты.
- Использовать как данные можно: сконвертировать в наш формат и сопоставить id действий. Имена пресетов с «IntelliJ» лучше не выносить в UI — товарный знак JetBrains **[Д]**.

**Tool windows [П]**

- `src/workbench/toolwindows/store.ts` — семантика IDEA: у каждой стороны (left / right / bottom) основная и split-зона, в каждой видно не больше одного окна; показ другого окна в той же зоне заменяет текущее.
- `src/workbench/toolwindows/layouts.ts` — именованные раскладки (аналог `ToolWindowLayoutManager`).
- `src/workbench/toolwindows/stripes.ts`, `ToolWindows.tsx` — полосы кнопок.
- `src/workbench/contributions.ts` — точки расширения: tool windows, элементы статус-бара, оверлеи, виды редакторов.

**Search Everywhere [П]**

- `src/features/search/everywhere/model.ts` — вкладки All / Classes / Files / Symbols / Actions / Text плюс вкладки плагинов; секции recent, recentActions, endpoints; слияние и ранжирование по секциям.
- `controller.ts`, `filters.ts`, `store.ts` — запросы и фильтры; backend — `ide-index` и `ide-search`.
- Двойной Shift реализован в движке keymap (`src/platform/keymap.ts`).

**Прочее полезное как эталон [П]**

- Действия со стабильными id и условиями `when`: `src/platform/actions.ts`, `src/platform/context.ts`.
- Импорт цветовых схем IntelliJ `.icls`: `src/platform/icls.ts`.
- Импорт настроек JetBrains: `read_jetbrains_settings` в `crates/ide-workspace/src/settings.rs`; импорт run-конфигураций: `crates/ide-run/src/import/jetbrains.rs`.
- Иконки JetBrains expui (Apache-2.0) в `src/ui/expui/**` — перечень источников в `THIRD_PARTY_LICENSES.md`.
- Пользовательская документация: `docs/en/guide/keymap.mdx`, `search.mdx`, `terminal.mdx`, `vcs.mdx`; архитектура: `docs/en/contribute/architecture/*.mdx`.
- 335 e2e-сценариев Playwright в `e2e/` — готовый список проверяемого поведения.

## F. Рекомендация

**Использовать OpenIDEA как донора — да, выборочно.** Лицензия совпадает с нашей, ядро не зависит от Tauri и уже работает без UI, покрытие тестами у нужных модулей плотное. Брать стоит не отдельные файлы, а крейты целиком вместе с урезанной копией `ide-core` (ошибки, `IpcPath`, `Pos`/`Range`, `CancellationToken`, `process`) как слоем совместимости: так переделка сводится к замене шины событий и удалению `specta`. Смотреть первыми:

1. **`ide-vcs`** — самая большая экономия при единственной внутренней зависимости.
2. **`ide-vfs` + `ide-search`** — watcher, листинг, кодировки и поиск по тексту; закрывают сразу четыре строки таблицы D и нужны прототипу этапа 0.
3. **`ide-jsonrpc` + `ide-lsp`** — самый дорогой, но и самый ценный блок; начать с `ide-jsonrpc` (S) и на нём оценить реальную цену `ide-lsp`.

Параллельно, отдельной маленькой задачей: сконвертировать keymap-файлы в наши данные и посмотреть `ide-mcp` для `control_api`. Интерфейс, настройки, модель дерева и Search Everywhere использовать только как образец поведения.

## Открытые вопросы

1. **Координаты.** Всё ядро OpenIDEA говорит в UTF-16 (под CodeMirror и LSP). Какая модель у буфера в нашем `editor` на GPUI, и где делать пересчёт? От ответа зависит цена `ide-lsp` и `ide-search`.
2. **Async-рантайм.** `ide-lsp`, `ide-jsonrpc`, `ide-mcp`, `ide-terminal` зависят от tokio; `ide-vcs`, `ide-vfs`, `ide-search`, `ide-index` — нет, они синхронные и на потоках **[П]** по `Cargo.toml`. Как tokio уживётся с исполнителем GPUI — не проверено **[Д]**. Проверить прототипом на `ide-jsonrpc`.
3. **Слой совместимости или переписывание.** Вендорить урезанный `ide-core` или переводить взятые крейты на наши типы? Первое быстрее, второе чище.
4. **Синхронизация с upstream.** При 3600 коммитах в месяц взятый код быстро разойдётся. Фиксируем SHA и забираем разово или планируем регулярный перенос исправлений?
5. **Качество.** Тесты OpenIDEA не запускались. Кодовая база велика для своего возраста и создаётся с участием ИИ — перед заимствованием каждого крейта нужен собственный прогон его тестов и ревью.
6. **Происхождение кода до 2026-10-22.** История сжата в один коммит. Сторонние заимствования перечислены в `THIRD_PARTY_LICENSES.md`, но полноту этого списка проверить нельзя.
7. **Версия Rust.** OpenIDEA требует `rust-version = "1.96"`, edition 2024. Совместимо ли это с версией, которую требуют GPUI и gpui-component?
8. **Терминал.** OpenIDEA не даёт эмулятора терминала. Какой эмулятор берём для GPUI и нужен ли нам тогда их PTY-менеджер вообще?
9. **Товарные знаки.** Можно ли называть пресет «IntelliJ» и использовать иконки expui в нашем продукте — вопрос к юристу, не к коду.
