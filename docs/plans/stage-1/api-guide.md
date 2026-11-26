# Как встроенному плагину зарегистрировать вклад

Что добавил контракт 0.2.0 (документы, языки, поиск, процессы, строка состояния, уведомления) и его службы — `docs/plans/stage-2/api-guide.md`.

Фрагменты взяты из образца `crates/app/tests/plugin_api/sample.rs`; тест `guide` проверяет, что каждый блок `rust` ниже есть в образце дословно.

## Где что лежит

| Что | Где |
| --- | --- |
| Описание API | `crates/plugin_api/wit/*.wit`. Правила для всего API — в начале `world.wit` |
| Rust-типы и трейты | `crates/plugin_api/src/generated.rs`, генерируется. После правки WIT: `sh scripts/update-plugin-api.sh` |
| Реестр, вызовы обработчиков | `crates/core`: `Registry`, `Calls`, `Runtime` |
| Встроенные плагины | `crates/builtin/project_tree`, `crates/builtin/themes`; список сборки — `crates/app/src/builtin.rs` |
| Запуск приложения, службы `Host` | `crates/app/src/application.rs` |
| Почему так | `docs/decisions/0007`, `0008`, `0012`, `0013`, `0015` |

Плагин видит только `webcyclone_plugin_api` (AR-3). Крейты ядра `ui`, `editor` и `app` регистрируют свои команды обычным плагином с коротким `id` и берут те же типы из `webcyclone_core::api`. Если API не хватает, меняется WIT, а не делается обход.

## Плагин

Крейт плагина отдаёт одну функцию. `Host` — сервисы ядра, `Handlers` — обработчики, по одному на точку; нужны только те, для которых есть вклад.

```rust
pub fn plugin(host: Host) -> Plugin {
    let sample = Arc::new(Sample { host });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(sample.clone()),
            settings_handler: Some(sample.clone()),
            tool_window_handler: Some(sample),
            ..Handlers::default()
        },
    }
}
```

Манифест. `id` плагина — это и пространство имён: идентификатор каждого вклада начинается с `sample.`. `api_version` пишется числом: это версия, для которой плагин написан.

```rust
    Manifest {
        id: "sample".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.2.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("sample.en.toml").into(),
        }],
    }
```

Приложение регистрирует его так: `registry.register_created("sample", || sample::plugin(host), TrustLevel::BuiltIn)`; паника в `plugin(host)` — такая же ошибка регистрации. Ошибку регистрации оно показывает в окне и работает без этого плагина. Регистрируется либо всё, либо ничего. Всё, что не сошлось (дубликат, чужое имя, нет текста или он пустой, нет обработчика, другая версия API, `id` продолжает `id` другого плагина через точку), возвращается ошибкой с кодом, местом, ожиданием и способом исправить; коды — `webcyclone_core::ErrorCode`.

Тексты вкладов лежат в `locales/en.toml` плагина (`docs/decisions/0005`), в манифест они попадают через `include_str!`, а во вкладе стоит ключ строковым литералом. Текст для показа: `registry.text(плагин, ключ, язык)`.

## Команда

```rust
        Command {
            id: TOGGLE.into(),
            title_key: "commands.toggle".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
```

```rust
impl CommandHandler for Sample {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(FILES.into()),
                _ => Err(unexpected(&command)),
            }
        })
    }
}
```

Команда без обязательных параметров — действие: она сама появляется в Find Action по заголовку, и ей можно назначить сочетание. Команда с обязательными параметрами вызывается только из кода: палитре и шорткату нечего передать. Аргументы ядро проверяет до вызова.

`condition` — когда команда доступна. В Find Action недоступное действие показано неактивным, нажатие сочетания достаётся следующей привязке. Ошибку, с которой закончилась команда, ядро показывает пользователю: `message` и `fix` пишутся для человека.

Команды ядра, на которые можно рассчитывать (`commands.wit`): `editor.open-file(path: text)`, `ui.select-theme(theme: text)`, с 0.2 — место в `editor.open-file` и `app.trust-project`.

## Привязка клавиш

`platforms` пустой — везде. Синтаксис клавиш и условия описан в `keymap.wit`. При одном сочетании сильнее файл пользователя, затем вклады плагинов (последний добавленный), затем набор по умолчанию.

```rust
        KeyBinding {
            command: TOGGLE.into(),
            keys: "cmd-9".into(),
            platforms: vec![Platform::Macos],
            context: None,
        }
        .into(),
```

### Контекстные ключи

Условие команды и привязки — выражение над ключами, которые говорят, что в фокусе. Плагин может рассчитывать на эти (`keymap.wit`; тест сверяет список с кодом):

| Ключ | Когда есть | Значение |
| --- | --- | --- |
| `main-window` | Фокус в главном окне, но не в палитре поверх него | — |
| `editor` | Во вкладке редактора | — |
| `tool-window` | В tool window | Идентификатор окна как он есть: `tool-window == project-tree.project` |
| `tool-window-content` | Там же | `tree`, `list`, `text` |

Пример: `tool-window == sample.files && !editor`. Привязка без условия или с условием, которое выполняется и в палитре (например, `!editor`), забирает у палитры её клавиши — Enter, Escape, стрелки, буквы: добавьте `main-window`. Другие ключи, которые видны условиям, принадлежат gpui-kit и могут измениться.

## Настройка

```rust
        Setting {
            key: SHOW_HIDDEN.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "settings.show-hidden".into(),
            choices: Vec::new(),
        }
        .into(),
```

Чтение — `host.settings.get(ключ)`, ответ сразу из памяти. Об изменении своей настройки плагин узнаёт событием:

```rust
impl SettingsHandler for Sample {
    fn changed(&self, _key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.host.tool_windows.refresh(FILES.into(), None) })
    }
}
```

Файлы: значение по умолчанию → `settings.toml` пользователя → `.webcyclone/settings.toml` проекта (`docs/decisions/0010`). До конца первого чтения файлов, которое начинается при запуске, `get` отвечает значением по умолчанию; если в файле другое, придёт событие.

Записи настроек в API нет: значение меняет команда ядра (например, `ui.select-theme` пишет `ui.theme` в файл пользователя).

## Tool window

```rust
        ToolWindow {
            id: FILES.into(),
            title_key: "tool_windows.files".into(),
            location: Location::Left,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: true,
        }
        .into(),
```

Содержимое ядро запрашивает само: когда окно показано, для дерева — по одному уровню. Плагин сообщает `refresh(окно, узел)`, ядро запрашивает снова. Для списка и текста — `list_items` и `text` того же трейта.

```rust
            // The id of a node is the path of the file.
            let directory = parent.unwrap_or_default();
            let show_hidden = self.host.settings.get(SHOW_HIDDEN.into())? == Value::Boolean(true);
            let mut entries = self.host.project.read_directory(directory.clone()).await?;
```

```rust
            let nodes = entries.into_iter().map(|entry| {
                let id = match directory.as_str() {
                    "" => entry.name.clone(),
                    directory => format!("{directory}/{}", entry.name),
                };
                TreeNode {
                    expandable: entry.kind == EntryKind::Directory,
                    ..TreeNode::new(id, entry.name)
                }
            });
```

Действия пользователя приходят событиями; на активацию плагин запускает команду ядра:

```rust
            if let ToolWindowEvent::Activated(path) = event {
                let args = vec![Argument::new("path", path)];
                self.host
                    .commands
                    .execute("editor.open-file".into(), args)?;
            }
```

`execute` только запускает команду и не ждёт её: событие укладывается в свой предел.

## Тема

Роль, которой нет в списке, берёт цвет ядра для этого вида (светлый или тёмный). Обработчик не нужен: плагин только с темами отдаёт `Handlers::default()`.

```rust
        Theme {
            id: "sample.night".into(),
            name_key: "themes.night".into(),
            appearance: Appearance::Dark,
            colors: vec![
                ThemeColor {
                    role: ColorRole::Background,
                    color: Color::rgb(0x101418),
                },
```

## Правила обработчика

Правила 2–6 заменены в `docs/decisions/0015`: прежние обещали порядок событий и тайм-аут, которых при занятом потоке не было.

1. Обработчик вызывается на фоновом исполнителе, не в главном потоке. Его методы могут работать одновременно, поэтому состояние — под `Mutex` или в атомарных полях, и блокировка не держится через `await`.
2. Предел: 50 мс для события, 5 с для команды и для запроса содержимого. По истечении вызов завершается ошибкой `call.timeout`, а future отбрасывается на ближайшем `await`. Вызов, обработчик которого не удалось начать за 5 с, завершается, не начавшись (`docs/decisions/0015`).
3. Поток блокировать нельзя: прервать его ядро не может. Диск и процессы — через сервисы ядра. Обработчики плагина одновременно держат не больше двух потоков (на `await` поток отдаётся); пока они заняты, остальные вызовы плагина ждут и завершаются ошибкой `call.busy`.
4. События одного плагина идут по порядку и по одному, и после тайм-аута тоже: следующее начинается, когда прежний обработчик вернул управление или отброшен. Если он не возвращается, следующие события завершаются ошибкой `call.busy`. Команды и запросы содержимого не ждут ни друг друга, ни событий.
5. Паника или ошибка не роняет ядро и попадает в `registry.stats(плагин)`. Исключение: паника во время раскрутки другой паники, например в `Drop` локальной переменной обработчика, который паникует, завершает процесс — перехватить её Rust не даёт. `Drop` не должен паниковать.
6. После снятия плагина его обработчики не начинаются: не начатые вызовы завершаются ошибкой `call.cancelled`. Сами обработчики удаляет фоновая задача.

## Новый плагин в сборке

1. Каталог `crates/builtin/<имя>`, пакет `webcyclone-builtin-<имя>`; он зависит только от `webcyclone-plugin-api`, другие крейты запрещены и в тестах, и в сборке (AR-3, `docs/decisions/0016`, проверяет тест).
2. Feature `builtin-<имя>` в `crates/app/Cargo.toml` и в `default`, строка в `crates/app/src/builtin.rs` с именем каталога.
3. Тексты в `locales/en.toml` и `build.rs`, как у соседних плагинов (`docs/decisions/0005`).
4. Приложение собирается и проходит тесты и без нового плагина: это шаги AR-1 в `scripts/ci.sh`. Тест, которому нужен именно этот плагин, в сборке без него пропускается (`cfg_attr(not(feature = …), ignore = …)`, образцы — в `crates/app/tests/application`), остальные обходят его часть по константе вида `HAS_TREE` из `support.rs`.
5. Новое действие само попадает в сценарный тест приёмки `crates/app/tests/application/scenario.rs`. Тест сравнивает всё, что видит пользователь (`State` в `support.rs`); если действие меняет что-то ещё, допишите это туда.

## Службы ядра

Службы контракта 0.1 — четыре, все настоящие; восемь служб 0.2 — в `docs/plans/stage-2/api-guide.md`. Плагин вызывает их из обработчиков, приложение собирает их в `crates/app/src/application.rs`.

| Служба | Реализация | Что важно плагину |
| --- | --- | --- |
| `commands` | `webcyclone_ui::commands::CommandRunner` | `execute` не ждёт команду и условие не проверяет; ошибку запуска возвращает, ошибку самой команды показывает пользователю |
| `settings` | `webcyclone_core::SettingsStore` | `get` из памяти |
| `tool_windows` | `webcyclone_ui::tool_windows` | `refresh` и `toggle` возвращаются сразу, окно выполняет их в главном потоке |
| `project` | `webcyclone_core::LocalProject` | Каталог читается в фоне; пути по правилам `project.wit` |

Изменения реестра читает `registry.subscribe()`, настроек — `SettingsStore::subscribe()`, раскладки — `KeymapStore::subscribe()`: в интерфейсе это задача переднего плана с циклом `while let Some(change) = changes.next().await`. Все методы `Registry` и `Calls` возвращаются сразу, их можно звать из главного потока; ждать `Call` в нём нельзя — результат забирает задача.

В тестах плагина службы заменяет `crates/app/tests/plugin_api/host.rs`; собранное приложение в безоконном окне — `crates/app/tests/application/support.rs`.
