# Как встроенному плагину зарегистрировать вклад

Для шагов 3–6 этапа 1. Фрагменты взяты из образца `crates/app/tests/plugin_api/sample.rs`; тест `guide` проверяет, что каждый блок `rust` ниже есть в образце дословно.

## Где что лежит

| Что | Где |
| --- | --- |
| Описание API | `crates/plugin_api/wit/*.wit`. Правила для всего API — в начале `world.wit` |
| Rust-типы и трейты | `crates/plugin_api/src/generated.rs`, генерируется. После правки WIT: `sh scripts/update-plugin-api.sh` |
| Реестр, вызовы обработчиков | `crates/core`: `Registry`, `Calls`, `Runtime` |
| Почему так | `docs/decisions/0007`, `0008` |

Плагин видит только `webcyclone_plugin_api` (AR-3). `ui` и `editor` берут те же типы из `webcyclone_core::api`. Если API не хватает, меняется WIT, а не делается обход.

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
        },
    }
}
```

Манифест. `id` плагина — это и пространство имён: идентификатор каждого вклада начинается с `sample.`. `api_version` пишется числом: это версия, для которой плагин написан.

```rust
    Manifest {
        id: "sample".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.1.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("sample.en.toml").into(),
        }],
    }
```

Приложение регистрирует его так: `registry.register(sample::plugin(host), TrustLevel::BuiltIn)?`. Регистрируется либо всё, либо ничего. Всё, что не сошлось (дубликат, чужое имя, нет текста, нет обработчика, другая версия API), возвращается ошибкой с кодом, местом, ожиданием и способом исправить; коды — `webcyclone_core::ErrorCode`.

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

Команда с обязательными параметрами вызывается только из кода: палитре и шорткату нечего передать. Аргументы ядро проверяет до вызова.

## Привязка клавиш

`platforms` пустой — везде. Синтаксис клавиш и условия описан в `keymap.wit`; он совпадает с синтаксисом GPUI.

```rust
        KeyBinding {
            command: TOGGLE.into(),
            keys: "cmd-9".into(),
            platforms: vec![Platform::Macos],
            context: None,
        }
        .into(),
```

## Настройка

```rust
        Setting {
            key: SHOW_HIDDEN.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "settings.show-hidden".into(),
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

Записи настроек в API нет: значение меняет команда ядра (например, `ui.select-theme`).

## Tool window

```rust
        ToolWindow {
            id: FILES.into(),
            title_key: "tool_windows.files".into(),
            location: Location::Left,
            content: ContentKind::Tree,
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
            let nodes = entries.into_iter().map(|entry| TreeNode {
                id: match directory.as_str() {
                    "" => entry.name.clone(),
                    directory => format!("{directory}/{}", entry.name),
                },
                label: entry.name,
                expandable: entry.kind == EntryKind::Directory,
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

1. Обработчик вызывается на фоновом исполнителе, не в главном потоке. Его методы могут работать одновременно, поэтому состояние — под `Mutex` или в атомарных полях, и блокировка не держится через `await`.
2. Предел: 50 мс для события, 5 с для команды и для запроса содержимого. По истечении вызов завершается ошибкой `call.timeout`, а future отбрасывается на ближайшем `await`.
3. Поток блокировать нельзя: прервать его ядро не может. Диск и процессы — через сервисы ядра.
4. События одного плагина идут по порядку и по одному. Команды и запросы содержимого не ждут ни друг друга, ни событий.
5. Паника или ошибка не роняет ядро и попадает в `registry.stats(плагин)`.

## Что предстоит другим шагам

Сервисов `Settings`, `ToolWindows`, `Project` и команд ядра пока нет: в тестах их заменяет `crates/app/tests/plugin_api/host.rs`.

| Что | Как подключить | Кому нужно |
| --- | --- | --- |
| Исполнитель | `Runtime` поверх `BackgroundExecutor`: готовый образец `crates/app/tests/plugin_api/gpui_runtime.rs`. На нём же тесты интерфейса управляют временем (`advance_clock`) | шаг 5 |
| `commands` | готово: `Arc::new(calls.clone())` | — |
| Доступность команды (`condition`) и раскладка | `registry.all::<Command>()`, `all::<KeyBinding>()`, `subscribe()`. `Calls::run_command` условие не проверяет | шаг 3 |
| `settings` | реализовать трейт `api::settings::Settings`; при изменении звать `calls.setting_changed(ключ, значение)` | шаг 4 |
| `tool_windows` | реализовать `api::tool_windows::ToolWindows`; содержимое — `calls.tree_children`, `list_items`, `text`; действия — `calls.tool_window_event` | шаг 5 |
| `project` | реализовать `api::project::Project`: чтение каталога на фоновом исполнителе | шаг 6 |
| Команды ядра | крейт регистрирует их обычным `Plugin` со своим коротким `id`: `ui`, `editor` (образец — `register_editor` в `host.rs`). Имена, на которые уже рассчитывают плагины: `editor.open-file(path: text)`, `ui.select-theme(theme: text)` | шаги 3, 5, 6 |

Изменения реестра читает `registry.subscribe()`: в интерфейсе — задача переднего плана с циклом `while let Some(change) = changes.next().await`. Все методы `Registry` и `Calls` возвращаются сразу, их можно звать из главного потока; ждать `Call` в нём нельзя — результат забирает задача.
