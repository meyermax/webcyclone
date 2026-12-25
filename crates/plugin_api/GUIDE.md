# Справочник API плагинов: контракт 0.4.2

Один справочник для того, кто пишет плагин, встроенный или сторонний; он заменил `docs/plans/stage-1/api-guide.md` (0.1) и `docs/plans/stage-2/api-guide.md` (0.2) и лежит рядом с контрактом. Контракт — `wit/*.wit` (правила для всего API — в начале `world.wit`), что изменилось и как перейти — `CHANGELOG.md`, причины — `docs/decisions/0008` (0.1), `0021` (0.2), `0051` (0.3), `0070` (0.4).

Фрагменты кода взяты из образцов, которые собираются и проходят тесты: `crates/app/tests/plugin_api/sample.rs` (плагин, команда, настройка, окно, тема), `language.rs` (плагин языкового сервера, 0.2), `stage3.rs` (git, терминал и npm, 0.3), `pad/` (плагин с нативными представлениями) и его тесты `crates/app/tests/application/native_views.rs`, `stage4.rs` (сторонние плагины 0.4: таблица и форма, хранилище, язык и сервер, диагностика с исправлением) и его тесты `stage4_tests.rs`. Тест `guide` проверяет, что каждый блок `rust` ниже есть в одном из них дословно, что показан вклад в каждую точку и что названа каждая служба.

## Где что лежит

| Что | Где |
| --- | --- |
| Описание API | `crates/plugin_api/wit/*.wit`. Правила для всего API — в начале `world.wit` |
| Rust-типы и трейты | `crates/plugin_api/src/generated.rs`, генерируется. После правки WIT: `sh scripts/update-plugin-api.sh` |
| Реестр, вызовы обработчиков | `crates/core`: `Registry`, `Calls`, `Runtime` |
| Встроенные плагины | `crates/builtin/*`; список сборки — `crates/app/src/builtin.rs` |
| Сторонние плагины: SDK, шаблон, примеры | `plugin-sdk/` (руководство `README.md`, шаблон `template/`, объявления `webcyclone.d.ts`), `plugins/examples/` — три примера ТЗ с тестами (`docs/decisions/0082`) |
| Представления, которые плагин рисует сам | Rust, не WIT: крейт `crates/view_api` (`webcyclone-view-api`); сторона ядра — `crates/ui/src/native_views`, раздел «Нативные представления» |
| Запуск приложения, службы `Host` | `crates/app/src/application.rs` |
| Почему так | `docs/decisions/0007`, `0008`, `0012`, `0013`, `0015`, `0021`, `0051` |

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
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("sample.en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
```

Последние четыре поля — код, активация и разрешения стороннего плагина (0.4, раздел «Сторонний плагин»); встроенный плагин их не заполняет (`manifest.built-in-fields`).

Приложение регистрирует его так: `registry.register_created("sample", || sample::plugin(host), TrustLevel::BuiltIn)`; паника в `plugin(host)` — такая же ошибка регистрации. Ошибку регистрации оно показывает в окне и работает без этого плагина. Регистрируется либо всё, либо ничего. Всё, что не сошлось (дубликат, чужое имя, нет текста или он пустой, нет обработчика, другая версия API, `id` продолжает `id` другого плагина через точку), возвращается ошибкой с кодом, местом, ожиданием и способом исправить; коды — `webcyclone_core::ErrorCode`.

Тексты вкладов лежат в `locales/en.toml` плагина (`docs/decisions/0005`), в манифест они попадают через `include_str!`, а во вкладе стоит ключ строковым литералом. Текст для показа: `registry.text(плагин, ключ, язык)`.

`name-key` манифеста — имя плагина для людей, `Registry::plugin_name`; есть у каждого, английский текст обязателен (`strings.missing-text`).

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

Команды ядра, на которые можно рассчитывать (`commands.wit`): `editor.open-file(path: text)` с необязательным местом (`line`, `character`, `end-line`, `end-character`) и абсолютным путём, `ui.select-theme(theme: text)`, `app.trust-project`. Сторонний плагин из них зовёт без разрешения только `editor.open-file`: `ui.select-theme` пишет настройки пользователя (нужно разрешение `commands`), `app.trust-project` — вопрос, который даёт проекту права, его задаёт только человек (`docs/decisions/0084`).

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
| `editor-language` | Там же | Язык документа вкладки: `editor-language == typescript` (`core::language_of`) |
| `tool-window` | В tool window | Идентификатор окна как он есть: `tool-window == project-tree.project` |
| `tool-window-content` | Там же | `tree`, `list`, `text`, `native` |
| `view` | Во вкладке нативного представления (0.3) | Идентификатор `editor-view`: `view == git.diff`. `editor` там нет |
| Ключ окна, которое рисует плагин | В таком окне, если окно его назвало (`native-content.key-context`, 0.3) | — : терминал называет `terminal` |

Пример: `tool-window == sample.files && !editor`. Привязка без условия или с условием, которое выполняется и в палитре (например, `!editor`), забирает у палитры её клавиши — Enter, Escape, стрелки, буквы: добавьте `main-window`. Другие ключи, которые видны условиям, принадлежат gpui-kit и могут измениться.

Модификатор, нажатый дважды, — `shift shift` в `keys`; `core` его разбирает, `ui` распознаёт (`double_tap`), Find Action показывает «⇧ ⇧». Интервал — настройка `ui.double-tap-interval`, 500 мс (`0031`). Частью аккорда он не бывает, `fn` не бывает.

Окно, которое берёт клавиши (терминал), получает нажатие раньше привязок, кроме сочетаний с Cmd и привязок, чьё условие называет его ключ: `KeyBinding { context: Some("terminal".into()), .. }` из образца ниже работает поверх оболочки. Остальные сочетания уходят программе в окне.

Сочетания действий, которых ещё нет в реестре, — перечень этапа (`docs/plans/stage-2/keymap-pending.toml` для этапа 2): станция, которая вносит такое действие, берёт оттуда идентификатор и сочетания. Сочетание встроенного плагина вносит сам плагин; ядро — в `crates/core/keymaps`.

## Настройка

```rust
        Setting {
            key: SHOW_HIDDEN.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "settings.show-hidden".into(),
            choices: Vec::new(),
            program: false,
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

У настройки — `choices`: допустимые значения с ключами названий, пусто — любое; значение по умолчанию среди них (`settings.not-a-choice`, `settings.invalid-choices`), значение файла не из списка не действует и попадает в `settings.diagnostics`. `program = true` — значение называет программу, которую запускает WebCyclone или плагин, её аргументы или окружение (`git.path`, `terminal.shell-path`): её меняет только человек, агенту API управления — `control.person-only` (`docs/decisions/0102`); без поля — `false`.

## Окна инструментов: `tool-windows`

```rust
        ToolWindow {
            id: FILES.into(),
            title_key: "tool_windows.files".into(),
            location: Dock::Left,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: true,
            actions: Vec::new(),
        }
        .into(),
```

`open_at_start` показывает окно при его первом появлении в проекте. Окно, которое проект уже видел (`MainWindow::known_tool_windows`, хранится с раскладкой проекта от запуска к запуску), — плагин зарегистрирован заново, выключен и включён, удалён и поставлен снова, приложение перезапущено — показано или скрыто так, как его оставил человек: место без окон помнит, каким было, раскладка прошлого запуска применяется и к окну, которое пришло после неё; если ничего не сказано — скрыто (`docs/decisions/0090`).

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

Окно инструмента называет значок и команду показа и скрытия своего плагина, без обязательных параметров (`tool-windows.toggle-command`). Её зовёт кнопка окна, на неё вешают сочетание, её находит Find Action:

```rust
        ToolWindow {
            id: USAGES.into(),
            title_key: "usages".into(),
            location: tool_windows::Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Find)),
            toggle_command: TOGGLE_USAGES.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
```

```rust
                TOGGLE_USAGES => self.host.tool_windows.toggle(USAGES.into()),
```

Find Usages — обычное окно с деревом, скрытое до первого показа (`open-at-start`); вклад — выше. Окно Structure вносит плагин ядра, а не встроенный плагин: символы документа спрашивает ядро (`Calls::document_symbols`), службы запроса символов у плагинов нет. Это плагин `navigation` (шаг 9, `docs/decisions/0032`). Переход, который ставит каретку кодом (объявление, использование — шаг 7), — прыжок для «назад»: откройте место через `editor.open-file` с местом или, если каретку ставит сам редактор, вызовите перед этим `webcyclone_editor::mark_jump(документ, cx)`.

```rust
    let nodes = counts.into_iter().map(|(path, count)| TreeNode {
        detail: Some(count.to_string()),
        icon: Some(Icon::File(path.into())),
        expandable: true,
        expanded: true,
        ..TreeNode::new(path, path)
    });
```

```rust
        self.host.tool_windows.refresh(USAGES.into(), None)?;
        self.host.tool_windows.show(USAGES.into(), true)?;
        // Selected at once: Enter opens it.
        match first {
            Some(number) => self
                .host
                .tool_windows
                .select(USAGES.into(), number.to_string()),
            None => Ok(()),
        }
```

`select` выделяет узел по id и прокручивает к нему, раскрыв узлы над ним; фокус не двигается, события `selected` плагин не получает. Узел, которого у ядра ещё нет (его уровень ещё спрашивают), выделяется, когда придёт, если пользователь не выбрал другой; последний вызов главнее. Так окно Find ядра выделяет первое использование, а Structure — символ с кареткой (`docs/decisions/0021`, «0.2.0: выделить узел»).

Узел-группа с `expanded` раскрыт сразу; `matches` выделяет часть подписи, `detail` — серый текст, `icon` — что значит значок. Подпись длиннее 500 единиц ядро режет вокруг первого совпадения, `matches` сдвигает. Открыть место — команда ядра с диапазоном:

```rust
            let arguments = match usage {
                Some(usage) => usage.open_arguments(),
                None => vec![Argument::new("path", node)],
            };
            self.host
                .commands
                .execute("editor.open-file".into(), arguments)
```

Рисуют новые поля узла и `open-at-start` шаги 10 и 7: до них они ни на что не влияют. `editor.open-file` принимает `line`, `character`, `end-line`, `end-character` и абсолютный путь (шаг 3).

Что добавил 0.3 (сторону ядра кнопок, «идёт» и `element` сделал шаг 10, `docs/decisions/0060`; первым заказчиком было окно npm, убранное из продукта в шаге 6б, `docs/decisions/0152`; кнопки заголовка сейчас у окон Project и Plugins):

- `tool-window.actions` — кнопки в заголовке окна: команда (любого плагина, нет такой — нет кнопки) и значок; подсказка и имя для читателя экрана — заголовок команды. Кнопки стоят в конце полосы заголовков своего места, пока окно впереди. Кнопка неактивна, где команда недоступна по условию, и у команды с параметром `element`, пока в окне ничего не выделено. Нажатие отдаёт фокус окну и запускает команду так, как будто фокус в окне, — с его ключами контекста и выделенным узлом, где бы фокус ни был. Значки действий 0.3: `run`, `stop`, `branch`, `tag`, `stash`, `package`, `script`, `terminal` (шаг 10), `commit`, `history` (шаг 11).
- `tree-node.busy` — «идёт» (скрипт выполняется): ядро рисует знак занятости вместо значка узла, читатель экрана слышит «In progress» после подписи (вместе со статусом файла, если он есть); `tree-node.path` — файл или каталог узла, ядро показывает его статус системы контроля версий (дерево проекта ставит `path: Some(id)`).
- `list-item` получил `matches`, `detail`, `icon`, как у узла; `ListItem::new(id, label)`.
- Команда с текстовым параметром `element`, запущенная клавишей, кнопкой окна или из Find Action, пока фокус в окне, получает выделенный узел или строку (`menus.wit`); без выделения — без `element`. Поэтому параметр необязательный. Аргумент, который команде дали явно (например, `search-target.command` результата поиска), остаётся как есть. Сторона ядра: окно кладёт выделенный узел в свой контекст клавиш, ядро передаёт его команде (`ContextKeys::element`, `core::takes_element`); условие его не видит. У каждого окна проекта — свой выделенный узел.
- Окно, которое рисует плагин, — `content: ContentKind::Native(…)`, раздел «Нативные представления». `refresh` и `select` ему — `tool-windows.wrong-content`, обработчик содержимого не нужен.

Page Up, Page Down, Home и End в окнах — привязки ядра к действиям gpui-kit, но списку окна нужен шаг на страницу: код `ui`, его делает станция нативных представлений вместе с панелью (`docs/decisions/0051`).

## Меню

Пункт меню (PL-5) — команда любого плагина, меню редактора или окна, группа и порядок внутри неё; открыт сторонним:

```rust
        MenuItem {
            command: FIND_USAGES.into(),
            menu: Menu::Editor,
            group: 10,
            order: 5,
        }
        .into(),
```

Список для рисования — `CommandCatalog::menu(меню, ключи, язык)`: порядок, название, серый ли пункт по условию команды. Команды нет — нет и пункта. В меню окна команда с текстовым параметром `element` получает идентификатор узла (`core::ELEMENT`), в других меню команда с обязательными параметрами не показывается.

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

Роли 0.3, у которых в теме gpui-kit нет места, — в глобальной записи `webcyclone_ui::ThemeRoles` (её читают дерево, вкладки и нативные представления): статусы файлов `vcs-added`…`vcs-conflicted`, линии графа `graph1`…`graph8`, терминал `terminal-foreground`, `-background`, `-cursor`, `-selection` и 16 цветов `ansi-*`. Тема без них получает цвета своих же ролей, где так сказано в `themes.wit` (`vcs-added` — `success`, `terminal-background` — `background` и т. д.), иначе — цвета ядра для её вида. `muted-background` — фон свёрнутых строк диффа (`muted` gpui-kit). Встроенные темы задают все роли; контраст новых ролей на фонах, где они видны, проверяет `crates/app/tests/builtin/themes.rs`.

## Правила обработчика

Правила 2–6 заменены в `docs/decisions/0015`: прежние обещали порядок событий и тайм-аут, которых при занятом потоке не было.

1. Обработчик вызывается на фоновом исполнителе, не в главном потоке. Его методы могут работать одновременно, поэтому состояние — под `Mutex` или в атомарных полях, и блокировка не держится через `await`.
2. Предел: 50 мс для события, 5 с для команды и для запроса содержимого. По истечении вызов завершается ошибкой `call.timeout`, а future отбрасывается на ближайшем `await`. Вызов, обработчик которого не удалось начать за 5 с, завершается, не начавшись (`docs/decisions/0015`).
3. Поток блокировать нельзя: прервать его ядро не может. Диск и процессы — через сервисы ядра. Обработчики плагина одновременно держат не больше двух потоков (на `await` поток отдаётся); пока они заняты, остальные вызовы плагина ждут и завершаются ошибкой `call.busy`.
4. События одного плагина идут по порядку и по одному, и после тайм-аута тоже: следующее начинается, когда прежний обработчик вернул управление или отброшен. Если он не возвращается, следующие события завершаются ошибкой `call.busy`. Команды и запросы содержимого не ждут ни друг друга, ни событий.
5. Паника или ошибка не роняет ядро и попадает в `registry.stats(плагин)`. Исключение: паника во время раскрутки другой паники, например в `Drop` локальной переменной обработчика, который паникует, завершает процесс — перехватить её Rust не даёт. `Drop` не должен паниковать.
6. После снятия плагина его обработчики не начинаются: не начатые вызовы завершаются ошибкой `call.cancelled`. Сами обработчики удаляет фоновая задача.

С 0.2:

1. Пределы: событие 50 мс; команда и содержимое 5 с; пока печатают 5 с; попросили и ждут 30 с; поиск 60 с; фоновая задача — нет. Все — `core::Limits`.
2. Запрос и команда плагина с `document-listener` не начинаются раньше событий, а если они не кончаются за 5 с — `call.busy`; следующее событие — после первого `await` обработчика.
3. Ждущих событий плагина не больше 1000.
4. Отменённый запрос в учёте плагина не ошибка.
5. Вклад чужого уровня доверия — `contribution.trust`, плагин не регистрируется целиком.

## Блокирующая работа

Обработчик не блокирует поток (правило 3): обработчики плагина держат не больше двух потоков исполнителя, и пока они заняты, события и команды плагина ждут, а через 5 с завершаются `call.busy`. Фоновая задача (`background`) — тоже обработчик: у неё нет предела времени, но поток она держит, пока считает. Библиотека, которая работает долго и сама не отдаёт поток, — `gix` держит его 20 мс–1,5 с и запускает до 8 своих потоков, — вызванная прямо в задаче, занимает поток плагина: тест `background::tests::blocking::ar4_blocking_work_of_a_plugin_runs_on_a_thread_of_its_own` показывает, что команда того же плагина в это время не начинается (`call.busy`).

Поэтому встроенный плагин делает такую работу на своих потоках, а ждёт у `await`. Условия (`docs/decisions/0051`):

1. Свой поток — для работы, которая блокирует и не умеет `await`: вызов библиотеки над репозиторием, разбор большого файла. Всё, что умеет ждать (службы ядра, процессы), — в обработчике.
2. Обработчик ждёт ответ у `await` (канал `async-channel` или свой `Future`) и потока плагина не держит; брошенный обработчик бросает и ожидание.
3. Отмена: у работы флаг (`AtomicBool`, у `gix` — `should_interrupt`), его ставит `Drop` ожидания. Брошенная задача, снятый вклад, снятый плагин останавливают работу за десятки миллисекунд; результат, который никто не ждёт, выбрасывается.
4. Потоков немного, и они свои: один рабочий поток или маленький пул на плагин с очередью, имена с идентификатором плагина (`git.status`), не поток на каждое событие. Потоки самой библиотеки — в её пределах: число потоков статуса `gix` плагин ограничивает.
5. Поток не зовёт служб ядра и не трогает GPUI: результат уходит в обработчик, он и зовёт службы. Паника на потоке закрывает канал, обработчик отвечает ошибкой; ядро не падает.
6. Учёт плагина (PL-18) видит время обработчика, а не потока; как далеко ушла долгая работа, плагин говорит из вызова, который её ждёт, — `status-bar.progress` (0.4.1, раздел «Ход вызова»); элемент строки состояния с `busy` остаётся для того, что плагин показывает постоянно.

Отдельной точки контракта для этого нет: WIT не передаёт замыкание, а у стороннего плагина (WASM) своих потоков нет вовсе. Образец — тот же тест: задача `a.inline` (так нельзя) и `a.own` (поток, канал, флаг в `Drop`).

## Команды, которые ядро выполняет само

`docs/decisions/0022`. Команды редактора, окна и приложения идут в главном потоке, в том же нажатии: буква после сочетания не обгоняет его. Команда вносится вкладом, как все, а что она делает, говорит `webcyclone_ui::commands::add_main_thread_command(id, |аргументы, window, cx| …)`. Обработчик плагина ядра отдаёт вызовы из других потоков тому же коду: `main_thread_commands()` → `MainThreadCommands::run` в `CommandHandler` и `serve(requests, window, cx)` в окне. Образцы: `ui.find-action` (`crates/ui/src/main_window.rs`), `app.quit` (`crates/app/src/application.rs`). Условие, учёт и сообщение об ошибке — те же, что у команд плагинов. Код не ждёт ни диска, ни процесса; долгое — обычная команда или задача.

## Позиции и пути

Позиция — строка и столбец в единицах UTF-16, с нуля; строку заканчивают `\n`, `\r\n` и одиночный `\r` (`text.wit`). Сервер LSP и строки JavaScript считают так же. Смещений в контракте нет.

В Rust байты пересчитывает `webcyclone_plugin_api::positions`: `Lines` для многих позиций одного текста, `position` и `offset` для одной, `utf16_len` для `span`, `apply` — правки одного текста разом, `in_sequence` — те же правки по очереди (так они лежат в событии, результат тот же, что у `apply`), `apply_in_sequence`; `with_line_breaks` — новый текст с переводами строк файла (`line_break`). Позиция за концом строки — её конец, внутри пары — начало символа.

```rust
    let matched = find_in_any_case(name, wanted)?;
    let before = positions::utf16_len(&name[..matched.start]);
    let length = positions::utf16_len(&name[matched]);
    Some(SearchResult {
        label: name.into(),
        matches: vec![Span {
            start: before,
            end: before + length,
        }],
```

Место ищите в самой строке, а не в её нижнем регистре: у `İ` он другой длины.

Редактор считает быстрее по rope (`ropey::LineType::LF_CR`, `byte_to_utf16_idx`) и сверяет себя с `positions` на тех же текстах: кириллица, эмодзи, `\r\n`, одиночный `\r`. Строки редактора gpui-kit делятся только по `\n` — номер строки берите из `positions`, а не из `Point`.

Путь файла проекта — от корня, через `/`; файла вне проекта — абсолютный. Плагин вправе передать абсолютный путь и для файла проекта, ядро отдаёт только приведённые. Приводит `core::ProjectPaths::name` (у `LocalProject` — `paths()`), в файл ведёт `ProjectPaths::absolute`. Служба, которая принимает путь, первой строкой приводит его.

`project.root` — настоящий путь без символических ссылок, поэтому `async`: с ним говорят с другими программами (`rootUri` сервера). Ядро узнаёт файл проекта и по нему, и по пути, которым проект открыли, — также в проверке `processes.untrusted`. Процесс без каталога запускается в нём же.

Язык документа — `core::language_of(путь)`, список в `documents.wit`.

## Документы: `documents`, `document-handler`

Подписка — вклад; пустой список языков — все.

```rust
        DocumentListener {
            languages: vec!["typescript".into()],
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
```

```rust
impl DocumentHandler for Mini {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                DocumentEvent::Opened(document) => {
                    self.opened(&document)?;
                    // The first document starts the server.
                    self.talk()
                }
                DocumentEvent::Changed(change) => self.changed(change),
                DocumentEvent::IndentationChanged(document) => self.indented(&document),
                DocumentEvent::Saved(_) | DocumentEvent::SelectionChanged(_) => Ok(()),
                DocumentEvent::Closed(path) => self.closed(&path),
                DocumentEvent::Lost => self.send_everything(),
```

| Что | Правило |
| --- | --- |
| Порядок | События плагина идут по одному; предел 50 мс |
| `text` | Обычная функция, из памяти. Текст не старее последнего события, полученного плагином |
| Версия | Растёт; для пути не повторяется и после закрытия |
| Правки, пока плагин занят | Склеиваются в одну: `previous-version` … `version`. Больше 1000 замен или 1 МиБ — `edits` нет, возьмите `text` |
| `lost` | Очередь переполнилась (1000), обработчик не уложился в предел, запаниковал или не вернулся; сторонний плагин загружался, когда пришли события (`docs/decisions/0090`). Список — `open-documents` |
| `read` | Любой файл. `documents.not-found`, `documents.not-text`, `documents.too-big`, `documents.unreadable` |
| `apply` | Всё или ничего, один шаг undo. Брошенный вызов работу не отменяет. `documents.stale` (другая версия, уже закрыт или — без версии — открыт с несохранённым), `documents.busy` (пользователь составляет символ методом ввода), `documents.overlapping-edits`, `documents.unwritable`, ошибки `read` |
| `save` | Открытые документы названных файлов с несохранёнными правками — как Save (с форматированием, если оно включено); возвращается, когда записаны. Для программы, которая читает файлы следом (`git commit`, шаг 6 этапа 3). Неоткрытый и сохранённый — ничего. `documents.not-saved` (диск изменился, система отказала в записи) — остальные записаны. Брошенный вызов работу не отменяет. Сохраняйте то, что программа прочтёт или изменит: коммит — выбранные файлы; операция, которая меняет рабочее дерево (переключение ветки, merge, rebase, pull, stash), — все открытые документы (`open-documents`), как эталон (шаг 11 этапа 3, `docs/decisions/0061`) |
| Версия в правке | Есть — правка открытого документа этой версии. Нет — правка текста на диске |
| Переводы строк | Нового текста — любые; ядро делает из них переводы строк файла |
| Отступ | В каждом `document`; сменился у открытого — `indentation-changed`, текст тот же |
| Файл открытого документа | Переименован на диске — `closed` и `opened`; удалён — документ остаётся, несохранённым |

Своя копия — под своей блокировкой, вместе с версией. Тогда гонки нет: правка, которая уже в тексте, отбрасывается по версии, пропущенная видна по `previous-version`.

```rust
    /// The text and its version are taken under the lock: no change comes between.
    fn opened(&self, document: &Document) -> Result<(), ApiError> {
        let mut state = self.state();
        let Some(text) = self.host.documents.text(document.path.clone()) else {
            return Ok(()); // closed already
        };
        self.check(&document.path, text.version, &text.text)?;
        let Some(server) = state.server else {
            return Ok(()); // it gets everything when it has said hello
        };
        self.send_open(&mut state, server, document, &text)
    }
```

```rust
        let known = state.sent.get(&path).copied();
        if known.is_some_and(|known| version <= known) {
            return Ok(()); // the text had it already
        }
        match edits {
            Some(edits) if known == Some(previous_version) => {
                state.sent.insert(path.clone(), version);
                // The ranges are what the server understands.
                for TextEdit { range, new_text } in edits {
                    let new_text = new_text.replace('\n', "\\n");
                    self.send(server, &format!("change {path} {range} {new_text}"))?;
                }
                Ok(())
            }
            _ => {
                let open = self.host.documents.open_documents().into_iter();
                match open.into_iter().find(|document| document.path == path) {
                    Some(document) => self.send_text(&mut state, server, &document),
                    None => Ok(()),
                }
            }
```

Большой документ не укладывается в 50 мс: JSON файла на 2,5 МБ в отладочной сборке собирается дольше. В обработчике отметьте документ и положите сообщение в свою очередь, собирайте его в фоновой задаче; запросы кладите в ту же очередь, тогда порядок сообщений серверу — порядок событий.

Что обязан слой документа (шаг 3):

1. Снимок текста с версией доступен любому потоку и обновлён **до** вызова `Calls::document_event`.
2. `document_event` зовётся на каждое открытие, правку, сохранение, закрытие, в порядке версий; возвращается сразу, можно из главного потока. Язык — первым аргументом.
3. Правки в событии — по очереди: каждая в тексте после предыдущей. Если редактор отдаёт их в одном тексте, переставит `positions::in_sequence`.
4. Версии из одного счётчика на приложение.
5. `apply` проверяет всё до первой записи. Порядок: временные файлы рядом → замена на диске, прежнее запомнено → проверка версий и правка всех открытых одним обновлением главного потока → при отказе вернуть диск. Обратный порядок откатить нельзя: после правки редактора пользователь уже набрал своё. Версии сверяются ещё раз перед редакторами. При возврате не трогается файл, чей текст уже не тот, что записан. Снимки всех документов — раньше первого события.
6. `apply` идёт до конца, когда вызов брошен (команде дано 5 с). Файл без версии — диск: открытый с несохранённым отвергается, открытый без него правится в редакторе. О диске сообщает `project_event(files-changed)`.
7. Undo правки нескольких файлов в одном возвращает и другие, чей текст тот, что она оставила. Прочие остаются, пользователь видит, какие.
8. Во время композиции метода ввода редактор отвечает `documents.busy`: правка сорвала бы её. Конец композиции редактор gpui-kit отдаёт одной заменой всего текста: срежьте общее начало и конец до `document_event`, иначе каждое слово с мёртвой клавишей — весь файл серверу (у файла больше 1 МиБ `edits` пуст).
9. `active` — редактор с фокусом или последний, у которого он был.
10. Один файл под двумя именами (жёсткая ссылка, ссылка на каталог, регистр имени) — один документ: при открытии сверьте устройство и inode с открытыми.
11. Конфликт с диском — полоса во вкладке, а не уведомление: уведомления — вклады плагинов, их показывает шаг 10, а полоса относится к документу.
12. Ключ условия `editor-language` (`key_contexts::EDITOR_LANGUAGE`) — язык документа вкладки, `core::language_of`.
13. `save` (шаг 6 этапа 3): имена проверяются до всего; редакторам уходят только открытые документы с правками, каждый раз; сохраняет тот же путь, что Save (`editor::language::save`: форматирование не дольше своего предела, затем запись с проверкой диска); ответ — когда записаны все, иначе `documents.not-saved` первого незаписанного. Тест — `core::documents::service::tests::git2_save_…`, в приложении — `crates/app/tests/application/commit.rs`.

Образец поведения — `core::testing::MemoryDocuments`; пункты 5–7, переводы строк, переименование и удаление проверяют сценарии `contract::pl7_…` и `pl6_…`, на настоящей службе — `crates/app/tests/plugin_api/on_disk.rs` (шаг 3). Изменения файлов на диске сообщает `core::ProjectWatcher`: один на приложение, `Application::watcher`; в тестах на исполнителе GPUI — `ProjectWatcher::without_system` и `saw`, у приложения `Startup::watch_the_disk = false`.

## Проект: `project-handler`

```rust
impl ProjectHandler for Mini {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(true) => self.talk(),
```

`files-changed` приходит только тем, кто попросил (`file_changes: true`); больше 50 000 в одном событии — `rescan` с каталогами, которые надо перечитать (не больше 100, лишние свёрнуты до общих); пустой список — весь проект, и `is-trusted` тоже. После потерянных событий — `rescan` с пустым списком, и стороннему плагину, разбуженному, но ещё не загруженному, когда пришли события проекта, — тоже, как только он загрузится (`docs/decisions/0090`). Зовёт `Calls::project_event` тот, кто следит за диском (шаг 3); `.git` не сообщается. Доверие меняет `ProjectTrust::set`, событие она шлёт сама. О каталоге `.git` и о каталогах системы вне проекта плагину сообщает точка `vcs` (0.3).

## Языковые возможности: `language-provider`, `language-handler`

Только встроенным, кроме поставщика без возможностей или с одной `code-actions`: такой открыт сторонним — диагностика и её быстрые исправления (PL-8, раздел «Диагностика, исправления и декорации стороннего плагина»). `languages` пустой — все языки (0.4).

```rust
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec!["typescript".into()],
            features: vec![
                Feature::Completion,
                Feature::Implementation,
                Feature::Usages,
                Feature::Rename,
                Feature::LineMarks,
            ],
            completion_triggers: vec![".".into()],
            signature_triggers: Vec::new(),
        }
        .into(),
```

Запрос о документе начинается, когда плагин обработал все события, пришедшие раньше, а следующее событие приходит, когда обработчик дошёл до первого `await`. Поэтому до него копия плагина — той версии, что в запросе. Дальше копии меняются: сверяйте версию и отправляйте вопрос под одной блокировкой, той же, под которой отправляются правки, и при расхождении отвечайте `documents.stale`. Отмена — запрос отброшен: future обработчика удаляется на ближайшем `await`, поэтому «узнать об отмене» — это `Drop`.

```rust
        let Document { path, version, .. } = &place.document;
        let request = {
            let mut state = self.state();
            let server = state.server.ok_or_else(no_server)?;
            if state.sent.get(path) != Some(version) {
                return Err(stale(path));
            }
            state.last_request += 1;
            let id = state.last_request;
            state.waiting.insert(id, Waiting::default());
            let line = format!("{question} {path} {} {id}", place.position);
            if let Err(error) = self.send(server, &line) {
                state.waiting.remove(&id);
                return Err(error);
            }
            Request {
                mini: self,
                server,
                id,
            }
        };
```

Так же с правками: плагин запоминает версии всех отправленных документов, когда спрашивает сервер (`sent`), и кладёт в `document-edits` их, а не версии на момент ответа.

```rust
impl Drop for Request<'_> {
    fn drop(&mut self) {
        // One with an answer does not wait any more.
        if self.mini.state().waiting.remove(&self.id).is_some() {
            let _ = self.mini.send(self.server, &format!("cancel {}", self.id));
        }
    }
}
```

Ядро (редактор) спрашивает через `Calls`:

| Метод | Ответ | Предел |
| --- | --- | --- |
| `complete`, `resolve_completion`, `hover`, `signatures`, `document_symbols` | `Request<Option<Answer<…>>>`, у `resolve_completion` — `Request<CompletionDetails>` | 5 с (`Limits::suggestion`) |
| `locate`, `prepare_rename`, `code_actions`, `format` | `Request<Option<Answer<…>>>` | 30 с (`Limits::answer`) |
| `rename` | `Request<RenameAnswer>`: правки → `documents.apply` или отказ | 30 с |
| `resolve_code_action` | `Request<Vec<DocumentEdits>>` → `documents.apply` | 30 с |
| `refusal` | Сразу: текст отказа на языке интерфейса | — |
| `has_feature`, `triggers` | Сразу | — |

- `Request` живёт, пока нужен ответ: бросить его — отменить. Метод возвращается сразу; ждёт задача. Ошибка метода — `languages.no-provider` или `languages.unknown-provider`.
- `None` — сказать нечего никому. Поставщики спрашиваются в порядке регистрации, пока кто-то не ответит; ошибка одного не мешает следующему. Кроме `format`: там ошибка — конец и ответ пользователю, иначе Prettier с опиской в настройке молча сменился бы стилем сервера; «не мой файл» — `None`.
- `Answer::provider` — кому слать дозапрос и `rename`.
- Ответ относится к версии, которую передали: сравните её с текущей перед показом.
- Порядок для редактора: снимок → `document_event` → запрос.
- `format` на этапе 2 зовётся без диапазона (весь документ). Отступ — в `document`.
- Пункт автодополнения: `edit.insert` для вставки, `edit.replace` для замены слова; начало у них одно. Причина запроса сигнатур — `signature-reason`.
- Команда плагина с `document-listener` держит место среди событий, как запрос.
- Форматирование при сохранении со своим пределом — отбросить `Request` по своему таймеру.

Переименование и правки возвращаются, применяет их ядро. Версию берут вместе с текстом, по которому считали (сервер LSP — ту, что ему отправлена): иначе правка старого текста пройдёт проверку.

```rust
    /// The text of a file and, if it is open, the version it belongs to: taken together, so that edits made
    /// for it are refused when the user typed meanwhile.
    async fn text_of(&self, path: &str) -> Result<(Option<u32>, String), ApiError> {
        match self.host.documents.text(path.to_owned()) {
            Some(open) => Ok((Some(open.version), open.text)),
            None => Ok((None, self.host.documents.read(path.to_owned()).await?)),
        }
    }
```

```rust
                if !in_file.is_empty() {
                    edits.push(DocumentEdits {
                        path,
                        version,
                        edits: in_file,
                    });
                }
```

Отказ, который читает пользователь, — не ошибка, а текст ресурсов плагина (QA-4). Имя проверяет плагин: сервер TypeScript принимает любое, и `1 x` вернёт правки. Что ответил сервер по-английски, идёт подстановкой, если без него не понять.

```rust
            if KEYWORDS.contains(&word.as_str()) {
                let refused = Message::new("rename.keyword").with("name", word);
                return Ok(Some(RenameCheck::Refused(refused)));
            }
```

### Отметки строк (NAV-8, этап 2а)

Значки наследования слева от номеров строк. Ядро спрашивает `line-marks(документ, строки)` — строки на экране и по 40 вокруг — после паузы 600 мс без правок; новая версия, другой изменённый документ или прокрутка за спрошенное спрашивают снова, прежний вопрос отменяется. Предел — 30 с (`Limits::answer`). Ответ — отметки деклараций, чьё имя начинается в этих строках: место имени, вид, подсказка (`texts.message` ресурсов плагина, проверяется) и цели.

| Вид | Значит | Щелчок | `targets` |
| --- | --- | --- | --- |
| `implemented` | Интерфейс, абстрактный класс или их член реализован ниже | Каретка на имя, Go to Implementation (`locate` с `implementation`) | Пусто |
| `overridden` | У класса есть наследники, член переопределён в них | То же | Пусто |
| `implements` | Член реализует член интерфейса или абстрактный выше | Каретка на имя, Go to Super Method | Объявления выше, хотя бы одно: иначе ядро отметку не показывает |
| `overrides` | Член переопределяет член класса выше | То же | То же |

Поставщик с `line-marks` обязан иметь и `implementation` (`languages.invalid-provider`): по щелчку «вниз» ядро спрашивает реализации. На одной строке может быть несколько отметок, по одной каждого вида; ядро рисует «вверх» в первом столбце полосы, «вниз» — во втором, у номеров. Ошибка ответа пользователю не показывается: отметок нет.

```rust
                if !targets.is_empty() {
                    marks.push(LineMark {
                        name,
                        kind: LineMarkKind::Overrides,
                        tooltip: Message::new("marks.overrides").with("name", word),
                        targets,
                    });
                }
```

Ядро (редактор) спрашивает `Calls::line_marks(документ, строки)` → `Request<Option<Answer<Vec<LineMark>>>>`; текст подсказки на языке интерфейса — `Calls::provider_text`. Как плагин `lsp` отвечает на сервере TypeScript 7.0.2 без иерархии типов — `docs/decisions/0039-inheritance-marks.md`.

### Больше о коде: `code-insight-handler` (только встроенным)

Вопросы, которых нет в `language-handler`: они в мире `built-in`, стороннему плагину их не видно, и его модуль от них не меняется (`docs/decisions/0194`). Поставщик называет возможность и даёт `code_insight_handler` в `Handlers`; без него регистрация отвечает `plugin.missing-handler`.

| Возможность | Вопрос | Ответ |
| --- | --- | --- |
| `document-highlights` | `highlights(поставщик, место)`, предел 5 с | Использования имени в этом документе, с объявлением; вид `write` у объявления и присваивания, иначе `read`. Пусто — ядро оставляет места, найденные по тексту |
| `completion-stops` | `tab-stops(поставщик, документ, данные пункта)`, предел 5 с; спрашивается о выбранном пункте списка | Номера и отрезки (UTF-16) в тексте, который вставит пункт. Пункт, выбранный до ответа, вставляется без мест |
| `inlay-hints` | `inlay-hints(поставщик, документ, строки)`, предел 30 с; спрашивается о видимых строках | Место, текст и вид: `parameter` (имя параметра у числа, строки, `true`, `null`), `parameter-of-expression` (у любого другого аргумента), `type`, `enum-value` (значение элемента `enum`), `other`. Что из этого показать, решает ядро |
| `call-hierarchy` | `prepare-hierarchy(поставщик, место, calls)`, дальше `calls(поставщик, данные, направление)`; предел 30 с | С чего дерево начинается; потом кто вызывает функцию (`incoming`) или кого она вызывает (`outgoing`), с местами вызовов |
| `type-hierarchy` | `prepare-hierarchy(поставщик, место, types)`, дальше `types(поставщик, данные, направление)`; предел 30 с | То же о типах: `supertypes` — прямые родители, `subtypes` — прямые наследники |
| `type-hierarchy` | `method(поставщик, данные, имя)`; предел 30 с | Что тип из дерева делает с методом: где он в нём объявлен, есть ли у него тело и нужно ли оно типу (класс не абстрактный) |
| `members` | `members(поставщик, документ)`; предел 30 с | Члены всех классов и интерфейсов документа: тип, видимость, `static`, `abstract`, объявление одной строкой. Место имени то же, что `selection` в `document-symbols` |
| `members` | `inherited-members(поставщик, место имени типа)`; предел 30 с | Что тип получил от типов выше: сначала от ближних, без своих, закрытых и конструкторов |
| `source-definitions` | `sources(поставщик, место)`; предел 30 с | Где код имени из пакета, когда его объявление — `.d.ts`. Пусто — ядро идёт к объявлению |
| `code-action-previews` | `preview-code-action(поставщик, документ, данные действия)`; предел 30 с | Что изменит действие из `code-actions`. Ничего не меняет и команд не запускает; пусто — заранее не известно |

### Символы и использования до первого открытого файла

До первого `didOpen` сервер TypeScript отвечает на `workspace/symbol` пустым списком, а использования и переименование не видят пакет монорепозитория, в котором ничего не открыто (пробы p1 и p9 проверки контракта). Приёмочный сценарий с этого начинается: запуск, двойной Shift, имя символа.

Пробы шага 7 на 7.0.2 уточнили: сервер загружает проект файла, открытого к моменту вопроса, и забывает проект без открытых файлов, когда загружает другой. «Открыть и сразу закрыть» не работает: проект не успевает загрузиться, а из десяти пакетов остаётся последний. Поэтому плагин `lsp` (шаг 7, `crates/builtin/lsp/src/navigation.rs`, решение 0033) делает так:

1. Перед вопросом обо всём проекте — использования, переименование, символы для Search Everywhere — сервер запускается, если ещё не работает, и получает по файлу на каждый `tsconfig.json` и `jsconfig.json`, в проекте которого ничего не открыто: файл ищется через `project.read-directory` (без `node_modules` и скрытых каталогов, не больше 5000 каталогов), текст — у `documents.read`, `didOpen` с версией 0.
2. Файлы остаются открытыми, пока не пришёл ответ, и закрываются после него (или когда вопрос брошен). Список конфигураций ищется один раз на сервер и заново, когда `files-changed` называет `tsconfig.json` или `jsconfig.json`.
3. Редактор открыл тот же файл (`opened`), пока он у плагина, — плагин закрывает свою копию, серверу уходит текст и версия документа. Правки файла, открытого только плагином, идут в `apply` без версии: это текст на диске.
4. Проект без конфигурации и без открытого документа языков — не проект TypeScript: сервер ради символов не запускается, источник символов молчит.
5. Путь в URI — от `project.root` (настоящий): через ссылку сервер считает пакет, найденный по `node_modules`, другим файлом и не правит его.

Цена: монорепозиторий из десяти пакетов, ничего не открыто — от двойного Shift до найденного символа в восьмом пакете 200 мс вместе с запуском сервера (`crates/app/tests/lsp/acceptance.rs`, `nav6_nav3_the_symbols_of_a_monorepo_before_a_file_is_open`).

## Диагностика: `diagnostics`

```rust
        let lines = Lines::new(text);
        let found = text.match_indices("TODO").map(|(start, todo)| Diagnostic {
            range: lines.range(text, start..start + todo.len()),
            severity: Severity::Warning,
            message: "something is to be done".into(),
            code: Some("todo".into()),
            source: Some("mini".into()),
            tags: Vec::new(),
            related: Vec::new(),
        });
        self.host.diagnostics.publish(
            PROVIDER.into(),
            path.to_owned(),
            Some(version),
            found.collect(),
        )
```

Заменяет всё, что поставщик публиковал по файлу; пустой список снимает. Версия старше опубликованной не принимается; больше 10 000 на файл не хранится. Поставщик снят — диагностика убрана, подписчики узнают. Ошибки: `languages.unknown-provider`, ошибки пути.

Читают: `DiagnosticsStore::of(путь)`, `files()`, `subscribe()` — очередь путей, у которых что-то изменилось (`Updates::next` в задаче переднего плана). Диапазон относится к `Published::version`: если документ новее, редактор сдвигает или ждёт новой публикации.

## Строка состояния: `status-bar`

```rust
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
            initial: None,
        }
        .into(),
```

```rust
    fn show(&self, message: Message, level: StatusLevel) -> Result<(), ApiError> {
        let status = Status {
            text: message,
            tooltip: None,
            level,
            command: None,
            icon: None,
        };
        self.host.status_bar.update(STATUS.into(), Some(status))
    }
```

Текст — ключ ресурса с подстановками, проверяется при `update` (`strings.missing-text`); неизвестный элемент — `status-bar.unknown`.

```rust
            let ready = Message::new("status.ready").with("version", rest);
            self.show(ready, StatusLevel::Normal)?;
```

Рисует шаг 10: `StatusItems::items(язык)` — готовые тексты в порядке от края, `subscribe()` — что изменилось. Своё (каретка, кодировка) ядро рисует рядом с `order` 10, 20, …. Снятый элемент пропадает из `items`; перечитать — по изменениям реестра (`ExtensionPoint::StatusItems`).

С 0.3 у состояния есть значок (`icon`), а нажатие может показать список выбора над элементом — команда зовёт `pick-lists.show` с `PickAnchor::StatusItem` (раздел «Список выбора и ввод строки»):

```rust
        let status = Status {
            text: Message::new("branches.current").with("branch", branch),
            tooltip: None,
            level: StatusLevel::Normal,
            command: Some(SHOW_BRANCHES.into()),
            icon: Some(Icon::Action(ActionIcon::Branch)),
        };
        self.host.status_bar.update(BRANCH.into(), Some(status))
```

### Ход вызова: `status-bar.progress` (0.4.1, UI-10)

Справа в строке состояния ядро показывает индикатор операций: название той, что показана дольше всех, число остальных и полосу хода; щелчок по нему или команда «Show Background Operations» открывает список всех. Что ядро знает само, оно показывает без единой строки в плагине: команду плагина — её заголовком, пока она идёт; поиск источника — словами поиска, с кнопкой остановки; загрузку кода стороннего плагина, подготовку движка, загрузку `downloads`, тесты Run Plugin Tests. Причины и числа — `docs/decisions/0115`.

`progress(report)` говорит о вызове, код которого исполняется сейчас, — команде, поиске источника, фоновой задаче: `title` — что он делает (без него — заголовок команды, слова поиска, иначе имя плагина), `detail` — что именно сейчас, `fraction` — доля от 0 до 1 (вне — ближний край, `NaN` — «неизвестна»; без неё полоса только показывает, что работа идёт), `stoppable` — можно ли человеку остановить. `none` — сказанное кончилось. Сообщение — текст ресурсов плагина (`strings.missing-text`), данные длиннее 500 единиц UTF-16 режутся.

| Правило | Почему |
| --- | --- |
| Показывается, когда вызов идёт дольше 500 мс; показанное держится не меньше 1 с; кончилось ошибкой или остановлено — уходит сразу | Короткое не мигает, показанное успевают прочесть, об ошибке говорят уведомления |
| Команда и поиск показаны, пока идут; фоновая задача — пока говорит о ходе (до `none`) или пока отмечена `background.finish-before-leaving` (словами отметки) | Задача, которая ждёт событий (разговор с сервером), — не операция |
| Кончается с вызовом, как бы он ни кончился: сам, по пределу, ловушкой, снятием плагина, закрытием проекта; вне вызова — на верхнем уровне модуля, в событии, после конца вызова — ничего | Плагин не держит индикатор, когда его вызов кончился |
| Сообщение заменяет предыдущее; до окна доходит не больше десяти изменений в секунду | Поток сообщений не будит окно чаще кадра и не растит память |
| Кнопка остановки — у поиска всегда, у фоновой задачи — если `stoppable` и она не отмечена `finish-before-leaving` (ядро бросает её будущее у ближайшего `await`, как при снятии вклада, и не запускает снова); у команды — никогда | Остановить корректно ядро умеет только то, что можно бросить; запись файлов не режется |
| Разрешение не нужно | Плагин говорит только о своём вызове |

Встроенные плагины так показывают ход языкового сервера (`$/progress` и запуск), операций git (фаза `--progress` и её доля) и обхода проекта поиском. Плагину для 0.4.0 ничего не меняется; плагин, который зовёт `progress`, пишет `api-version = "0.4.1"`: приложение 0.4.0 откажет ему понятным `plugin.incompatible-api`, а не ошибкой посреди вызова.

## Уведомления: `notifications`

```rust
        Notification {
            id: MISSING.into(),
            severity: Severity::Warning,
            text_key: "server.missing".into(),
            actions: vec![
                NotificationAction {
                    title_key: "server.install".into(),
                    command: INSTALL.into(),
                },
                NotificationAction {
                    title_key: "server.trust".into(),
                    command: "app.trust-project".into(),
                },
            ],
        }
        .into(),
```

```rust
        let language = MessageArgument {
            name: "language".into(),
            value: "TypeScript".into(),
        };
        self.host
            .notifications
            .show(MISSING.into(), vec![language])?;
```

Кнопка — команда без обязательных параметров, любая: плагина или ядра. Ответа у `show` нет. Повторный `show` меняет подстановки на месте. `notifications.unknown`. Рисует шаг 10: `NotificationStore::shown(язык)`, нажатие — `CommandRunner` и `hide`, закрытие — `hide`.

Сколько уведомление на экране, решает ядро (шаг 11 этапа 3, `docs/decisions/0061`): уровень `information` без кнопок — сведение об удаче («Pushed», «Fetched») — скрывается само через 10 с (`core::HIDES_AFTER`); пока указатель над карточкой, время стоит, а после ухода идёт заново. Повторный `show` с теми же подстановками считает время заново. `warning`, `error` и уведомление с кнопками остаются, пока их не закроют или не скроет плагин. Всё показанное остаётся в истории ядра (`NotificationStore::history`, последние 100); окна истории пока нет.

## Поиск: `search-source`, `search-handler`

```rust
        SearchSource {
            id: FILES.into(),
            kind: SearchKind::Files,
        }
        .into(),
```

```rust
            // Of too many the ones that are added first are kept.
            found.sort_by_key(|result| Reverse(result.rank));
            for part in found.chunks(2) {
                if !self.host.search.add(query.run, part.to_vec())? {
                    return Ok(()); // cancelled, or there is enough
                }
                // Gives the thread back: a search that is cancelled ends here.
                self.host.background.sleep(1).await;
            }
```

| Что | Правило |
| --- | --- |
| Порции | `search.add(run, …)`, не больше 1000 за раз (`search.too-many-results`) |
| Ответ `add` | Нужно ли ещё: нет — отменён или набралось `limit` |
| Отмена | `SearchRun` отброшен: `add` сразу отвечает «нет», future удаляется на ближайшем `await`. Долгая работа без `await` отмены не увидит: отдавайте поток |
| Конец | Метод `search` вернулся. Предел 60 с |
| Порядок | `rank` больше — выше; при равенстве — кто раньше |
| Больше `limit` | Остаются добавленные первыми: у кого `rank` разный, отдаёт лучшие первыми, как образец |
| Запрос | Не пустой; из одних пробелов — только вид `text` |
| Подпись | Длиннее 500 единиц режется вокруг первого совпадения |
| Текст | Find in Files — источники вида `text` с `options`; место — `search-target.location`, оно же для предпросмотра |
| Каталог | `options.directory` — от корня, приведён ядром; ошибка пути — из `start` |
| Команда | `search-target.command` — идентификатор и аргументы |

Нечёткое сравнение у каждого источника своё: в `plugin_api` его нет, ядро своего (Find Action) не выносит, иначе правила сортировки файлов и символов стали бы частью контракта. Шаг 8 так и решил: у `builtin/search` своё сравнение с местами совпадения (`crates/builtin/search/src/fuzzy.rs`, правила — `docs/decisions/0028`), у Find Action и вкладки «действия» — сравнение ядра (`core::fuzzy_score`). Источник символов (шаг 7) отдаёт результаты в своём порядке: `rank` — его оценка, палитра сортирует по ней части, пришедшие в разное время.

Спрашивает палитра ядра (`crates/ui/src/search`): `SearchResults::start(вид, текст, limit, options)` → `Result<SearchRun>`; `next()` отдаёт `Results` и `Ended` по источникам, `None` — закончили все. На новое нажатие — новый `start`, старый отбрасывается. Действия — реестр команд ядра, тот же список, что у Find Action; источники вида `actions` плагинов идут после него. Символы вносит плагин LSP источником вида `symbols`: вкладка «символы» Search Everywhere и восемь лучших на вкладке «всё»; Enter открывает `search-target.location` через `editor.open-file`. Пределы палитры: на вкладке одного вида — 100 результатов от источника, на «всё» — 8, у Find in Files — 1000.

Что видно источнику текста: `options.files` — маски из поля окна через запятую, `options.directory` — каталог от корня или `none`. Метка результата — строка файла (не длиннее 498 единиц вокруг совпадения), `detail` — `имя:строка`, цель — `location` первого совпадения: окно группирует строки по `location.path` и показывает предпросмотр по `location.range`.

## Фоновая работа: `background`, `background-handler`

Только встроенным. У задачи нет предела времени, но поток она держит, как все: долгий счёт прерывается `await`. `at_start` запускает при регистрации (список файлов поиска).

```rust
        BackgroundTask {
            id: CONVERSATION.into(),
            at_start: false,
        }
        .into(),
```

`start` уже идущей задачи — ещё один запуск после неё. Поэтому запускайте, только когда нужно:

```rust
    fn talk(&self) -> Result<(), ApiError> {
        let was_talking = std::mem::replace(&mut self.state().is_talking, true);
        match was_talking {
            true => Ok(()),
            false => self.host.background.start(CONVERSATION.into()),
        }
    }
```

`background.sleep(мс)` — таймер: паузы перезапуска, задержка запроса диагностики, предел ожидания. Ждать «что раньше» — своя функция `first` образца: встроенному плагину без решения разрешена одна зависимость, `webcyclone-plugin-api` (0016). Крейты без состояния на процесс (`serde_json`, `lsp-types`, `futures-lite`, `async-channel`, `ignore`, `regex`) добавляет станция: строка в `ALLOWED_TO_PLUGINS` и запись решения.

`background.finish-before-leaving(задача, doing)` — идущая задача меняет файлы пользователя (`Some(текст)`) или больше нет (`None`). Перед закрытием проекта и выходом по команде ядро ждёт, пока задача снимет это или кончится, до 30 с, в диалоге с текстом `doing` и кнопкой «не ждать» — как процесс с `processes.finish-before-leaving`, но для всей работы из нескольких процессов и чтений между ними: плагин `git` помечает так задачу операций на всё время записи (коммит окна Commit — `git commit`, чтения и сброс индекса, `docs/decisions/0064`). Задача, которая не идёт, — ничего; задачи нет — `background.unknown`. Работа, которую всё же оборвали (не дождались, выход по системе), должна узнаваться по своему следу на диске при следующем открытии: так `git` чинит индекс по метке `WEBCYCLONE_COMMIT_HEAD`.

### Очередь тяжёлых запусков: `take-turn`, `end-turn`, `want-turn` (шаг 5а, `docs/decisions/0119`)

Программа, которая при старте читает весь проект (языковой сервер читает файлы `tsconfig` и типы из `node_modules`), стартует в свою очередь: во всём процессе ход держит одна идущая задача, любого проекта. Ход дают задаче, пока её проект на экране (его окно или его вкладка окна показаны: окно рисуется или активно), или после `want-turn`; первой — задаче активного окна, дальше — по порядку, в каком задачи смогли его получить. Задача проекта не на экране места в очереди не держит. Версия контракта не менялась: функции только встроенным, сторонний плагин получает `permissions.not-granted`, SDK их не объявляет.

В самой задаче, перед запуском программы (образец — `crates/app/tests/plugin_api/language.rs`). Пока задача ждёт, ничего не идёт: строка состояния говорит «ждёт», ход вызова (`status-bar.progress`) пуст.

```rust
        self.host.background.take_turn(CONVERSATION.into()).await?;
        let server = self.host.processes.start(SERVER.into(), command).await?;
```

Старт кончился — программа ответила (у `lsp`: ответила на `initialize` и сказала первую диагностику или кончила свою первую работу `$/progress`), упала или не ответила в срок:

```rust
        // It answered, ended or did not answer in time: its start is over, the next program may start.
        self.host.background.end_turn(CONVERSATION.into())?;
```

- `take-turn(задача)` ждёт и берёт ход идущей задачи; задача уже держит его — сразу. Держит до `end-turn`, до своего конца (снятие плагина, закрытие проекта, паника — тоже), но не дольше 30 с (`core::TURN_LIMIT`): дальше ядро отдаёт ход следующей, что бы задача ни делала. Брошенное будущее уходит из очереди. Задача не идёт — `background.unknown`.
- `end-turn(задача)` — старт кончился, ход следующему; задача не держит хода — ничего. Звать можно из другой задачи или обработчика плагина (у `lsp` конец старта узнаёт задача диагностики).
- `want-turn(задача)` — человек или агент ждёт того, что задача запускает (переход к определению, Restart, запрос агента): её ход — тот, которого она ждёт, или следующий — приходит, как если бы проект был на экране. Метка уходит, когда задача берёт ход или кончается. Сначала `start` задачи, потом `want-turn`: задача, которая не идёт, метку не получает.
- Без очереди (служба `background` без `BackgroundTasks::connect_turns`, как в тестах на `TestHost`) ход приходит сразу: проект один.
- Ядро держит очередь (`core::Turns`, одна на процесс; у проекта — `ProjectTurns`), приложение говорит ей, показан ли проект и активен ли он (`app::on_screen`); метод `diagnostics.list` API управления ставит ждущие серверы проекта в очередь сам (`ProjectTurns::want_all`) и ждёт конца их старта (`ProjectTurns::settled`).

## Процессы: `processes`

Открыты сторонним с 0.4 (PL-12): программа `start` — одна из тех, что названы в разрешении `processes` (сравнение строки как есть, `permissions.not-granted`), окружение чистое: из переменных приложения только `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `TERM`, затем изменения команды. Проверку и окружение делают шаги 5 и 6 этапа 4; встроенный плагин не проверяется. С `docs/decisions/0084`: только в доверенном проекте (`processes.untrusted`), без переменных из `core::FORBIDDEN_VARIABLES` (`processes.forbidden-environment`), в каталоге проекта по настоящему пути (`processes.outside-project`); после отзыва программы её процессы кончаются, и функции номера отвечают `permissions.not-granted`. С `docs/decisions/0087`: значения переменным, которые ядро даёт программе само (`core::CORE_VARIABLES`: `HOME`, `PATH`, `SHELL`, `LC_*`, `XDG_*`…), сторонний плагин не задаёт (`processes.forbidden-environment`), убрать может (кроме `PATH`, который в `core::FORBIDDEN_VARIABLES`); то же и каталог по настоящему пути — у `terminals.run`. С `docs/decisions/0090`: программу, названную именем, ядро ищет в `PATH` оболочки пользователя, и программа получает этот `PATH` перед изменениями команды. Его печатает оболочка входа пользователя, интерактивная (`$SHELL -i -c`, файлы, которые читает вкладка терминала), с окружением приложения — не плагина — в домашнем каталоге, один раз за процесс приложения, при первом запуске программы стороннего плагина (`core::UserPath`, 16–24 мс на этой машине без тяжёлых файлов оболочки); на старте приложения и проекта ничего не читается. Оболочка не ответила за 5 с (`core::USER_PATH_READ_LIMIT`) или ответила не `PATH` — остаётся `PATH` приложения, и `processes.cannot-start` ненайденной программы говорит, какой `PATH` смотрели и почему. Каталог, который файлы оболочки добавили в `PATH`, виден после перезапуска приложения. Встроенный плагин ищет программу в `PATH` приложения, как раньше.

```rust
        Process { id: SERVER.into() }.into(),
```

```rust
        let hello = self.listen(server, &mut unread, |state| state.server.is_some());
        let said = first(hello, self.host.background.sleep(HELLO)).await;
        // It answered, ended or did not answer in time: its start is over, the next program may start.
        self.host.background.end_turn(CONVERSATION.into())?;
        match said {
            Some(hello) => {
                if !hello? {
                    return Ok(()); // it has exited
                }
            }
            None => self.host.processes.kill(server)?,
        }
```

Вывод забирает плагин; часть — не больше 64 КиБ, отдельно stdout и stderr, последним — `exited`. Брошенный `read` ничего не теряет. Граница части — где угодно, в том числе внутри символа.

```rust
        while !is_enough(&self.state()) {
            match self.host.processes.read(server).await? {
                ProcessOutput::Standard(bytes) => unread.extend(bytes),
                ProcessOutput::Error(_) => {}
                ProcessOutput::Exited(_) => return Ok(false),
            }
```

`write` кладёт в очередь и возвращается; больше 16 МиБ ждут — `processes.queue-full`, дальше решает плагин:

```rust
    fn send(&self, server: u32, line: &str) -> Result<(), ApiError> {
        let sent = self
            .host
            .processes
            .write(server, format!("{line}\n").into_bytes());
        if let Err(error) = &sent
            && error.code == "processes.queue-full"
        {
            // It does not read: the conversation ends, and with it what waits.
            self.host.processes.kill(server)?;
        }
        sent
    }
```

| Ошибка | Когда |
| --- | --- |
| `processes.unknown` | Нет такого вклада |
| `processes.untrusted` | Программа внутри недоверенного проекта |
| `processes.cannot-start` | Программы нет или система отказала |
| `processes.not-running` | Процесс закончился или stdin закрыт |
| `processes.queue-full` | Процесс не читает |
| `processes.ended` | `read` после `exited` |

Что обязана настоящая служба (шаг 6), по `docs/plans/stage-0/review-lsp.md`:

1. `write`, `close_input`, `kill` не ждут никого и не держат блокировку, под которой зовут друг друга.
2. stdout и stderr читаются, пока плагин забирает: у ядра не больше 256 КиБ каждого, дальше ждёт процесс. Молчаливый stderr не останавливает stdout.
3. `exited` — после всего вывода; если трубу держит внук, через 1 с после выхода процесса.
4. Вклад снят или приложение выходит: закрыть stdin, через 50 мс `SIGTERM` группе, через 300 мс (при выходе — 30 мс; процессу, помеченному `finish-before-leaving`, — 5 с и при выходе: на занятой машине `git` иначе не успевал убрать `index.lock`, `0064`) или после конца процесса `SIGKILL` группе: программа успевает убрать за собой (`git` — свой `index.lock`, `docs/decisions/0062`). Этого срока никто не ждёт; при выходе помеченный процесс доделывает уборку уже без приложения. При выходе — своим потоком: у обработчиков GPUI 200 мс. Процесс, помеченный `finish-before-leaving`, перед закрытием проекта и выходом по команде сначала ждут (ниже).
5. Сигнал шлёт отдельный поток, с повтором отказа (зависание `kill` на 12 с, если сигнал пришёлся на `exec` процесса): не раньше 50 мс после запуска и 50 мс после первого вывода процесса; молчащему — когда ему 500 мс, при выходе приложения — 150 мс (`docs/plans/stage-2a/report-step-1-flaky-tests.md`).
6. В тестах на исполнителе GPUI — `allow_parking()`.
7. `PATH` приложения, запущенного из Finder, короткий: `node` в нём может не быть.
8. Память сервера (план, решение 2) ядро знает само по pid; в контракте её нет.
9. Брошенный `start` не оставляет процесса: если он уже запущен, его убивают. Плагин бросает `start`, когда его задачу отменили.
10. После `kill` читать остаток вывода не обязательно: трубы закрываются, буфер и номер забываются, когда процесс исчез. Читающий получает `exited`.
11. Программа внутри проекта узнаётся и по настоящему пути, и через ссылку на корень (`ProjectPaths`), каталог без указания — `project.root`.
12. stderr пока некуда писать (служба журнала — в backlog): плагин держит хвост в памяти и показывает его в уведомлении или подсказке строки состояния, когда сервер упал.

Что добавил 0.3:

| Что | Правило |
| --- | --- |
| Группа процессов | Процесс — лидер своей группы; `kill`, снятый вклад и выход приложения завершают группу: `ssh`, которого запустил `git`, и сервер сценария уходят вместе с ним. Программа, ушедшая из группы сама (демон), остаётся. Сторона ядра готова (`core::SystemProcesses`) |
| Окружение | `environment` — изменения по порядку: `EnvironmentVariable::set(имя, значение)` и `EnvironmentVariable::remove(имя)` (например, `GIT_DIR` хука, из которого запущено приложение). Снятый `PATH` — программы по имени не найти. Готово |
| `argv0` | Первое слово командной строки вместо пути (`-zsh` — оболочка входа). Готово |
| `terminal` | Псевдотерминал размера `terminal-size`: свой сеанс, управляющий терминал, `read` отдаёт только `standard` (оба вывода), `write` — набор, `close-input` — Ctrl+D (`VEOF`). `kill`, конец вклада и выход приложения — SIGHUP группе программы (оболочки) и группе переднего плана, без Ctrl+D (иначе `bash` вышел бы, не передав SIGHUP заданиям); оболочка передаёт его своим заданиям, кроме отцепленных (`nohup`, `disown`, `&!`), и уходит сама; не ушла за 2 с (при выходе — за 30 мс) — SIGKILL ей и переднему плану, а остальным группам её сеанса SIGHUP от ядра: простые задания кончаются с вкладкой при любой оболочке, задание `disown` тогда тоже получает SIGHUP, задание `nohup` его не замечает (`0063`, `0064`). Программа, ушедшая из сеанса (`setsid`, демон), остаётся. `resize`, `foreground` (программа переднего плана, её каталог, `leader` — ждёт ли оболочка команды; после конца — `none`). Ядро готовит окружение: `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=WebCyclone` и `TERM_PROGRAM_VERSION` с версией приложения (шаг 11), без переменных чужих терминалов, `LANG` в UTF-8, если его нет; изменения плагина — после. Ошибки старта — `processes.cannot-start`; на Windows псевдотерминала пока нет (то же). Готово (шаг 9, `docs/decisions/0055`); `resize` и `foreground` процесса без него — `processes.not-a-terminal` |
| Запрос | `ProcessCommand::new(программа, аргументы)` — без каталога, окружения, `argv0` и терминала |
| `finish-before-leaving(process, doing)` | Процесс меняет файлы пользователя, и обрывать его посреди работы нельзя (`git checkout`, коммит, слияние): перед закрытием проекта и перед выходом по команде (Quit, кнопка последнего окна) приложение ждёт его конца до 30 с, показывает диалог с `doing` — текстом ресурсов плагина («Checking out topic…») — и кнопкой Close Now / Quit Now; Escape оставляет проект открытым. Потом — обычный конец. Систему (Dock, конец сеанса) приложение остановить не может: тогда только `SIGTERM`. Процесс с псевдотерминалом и закончившийся — ничего; номер, которого нет, — `processes.not-running`. Готово (`core::SystemProcesses::finishing`, `crates/app/src/finishing.rs`; плагин `git` помечает так каждую свою запись, `docs/decisions/0062`) |

Псевдотерминал приложения, запущенного из терминала, не наследуется: у процесса своя группа, чтение `/dev/tty` из фоновой группы останавливает его (SIGTTIN) — `kill` его всё равно завершает.

## Загрузки: `downloads`

Только встроенным. Адрес `https` и sha512 (base64, как `dist.integrity` npm без `sha512-`) — в манифесте, проверяются при регистрации (`downloads.invalid`).

```rust
        Download {
            id: PACKAGE.into(),
            url: "https://registry.example.org/mini-server-7.0.2.tgz".into(),
            sha512: SHA512.into(),
            content: DownloadContent::TarGz,
        }
        .into(),
```

`find` — скачано ли уже, без сети; `fetch` качает, сверяет сумму, распаковывает и отдаёт абсолютный каталог. Загрузка в каталог идёт одна за раз, и между процессами приложения: вторая того же файла ждёт первую и берёт готовое (шаг 11 этапа 3). Из фоновой задачи: команде дано 5 с. Ошибки: `downloads.unknown`, `downloads.failed`, `downloads.checksum`. До сверки ничего не распаковано и не оставлено.

```rust
        let of_project = self.host.project.read_directory("node_modules/mini".into());
        let has_one = of_project.await.is_ok_and(|entries| !entries.is_empty());
        if has_one && self.host.project.is_trusted() {
            return Ok(Some(SERVER_OF_PROJECT.to_owned()));
        }
        if let Some(directory) = self.host.downloads.find(PACKAGE.into()).await? {
            return Ok(Some(format!("{directory}/server")));
        }
```

## Нативные представления: `content-kind.native`, `editor-view`, `native-views`

Только встроенным (AR-5): сторонний плагин с таким вкладом не регистрируется (`contribution.trust`). Окно или вкладку рисует сам плагин: WIT описывает вклад, а представление — Rust-код модуля `views` крейта плагина на крейте `webcyclone-view-api` и gpui-kit (решения `0049`, `0050`, вариант А; сторона ядра — `0052`). Образец — плагин `pad` в `crates/app/tests/plugin_api/pad` (`mod.rs` — плагин без GPUI, `views.rs` — модуль `views`), его тесты — `crates/app/tests/application/native_views.rs`.

Плагин с представлениями зависит от `webcyclone-plugin-api`, `webcyclone-view-api` и `gpui-kit` (строка `ALLOWED_TO_PLUGINS` для `gpui-kit` — у каждого такого плагина своя), но не от `webcyclone-ui` (AR-3). GPUI — только в модуле `views`: файл `views.rs` или каталог `views/` (тест `policy/views.rs`). Clippy запрещает в нём методы GPUI, меняющие весь процесс (`crates/builtin/clippy.toml`); если представлению их не хватает, расширяется `ViewHost`, а не снимается запрет.

Точка входа такого плагина отдаёт вместе с записью фабрики представлений (`NativeViews`) — по одной на идентификатор вклада. Ядро держит их у окна проекта и отпускает с окном:

```rust
pub fn plugin(host: Host) -> (Plugin, NativeViews) {
    let pad = Arc::new(Pad::default());
    let views = views::views(pad.clone(), host.clone());
    let handler = Arc::new(Handler {
        host,
        pad,
        main_thread: views.main_thread(),
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, views)
}
```

В сборке плагин стоит в списке `WITH_VIEWS` в `crates/app/src/builtin.rs` за своим признаком, как остальные; приложение получает его представления через `Startup::register_plugins_with_views`. Тест регистрирует образец так же:

```rust
const WITH_PAD: [PluginWithViews; 1] = [("pad", pad::plugin)];

fn with_pad(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, WITH_PAD)
}

/// The plugin without its views: a build whose plugin has the contributions and no factory (AR-1).
fn without_views(registry: &Registry, host: &Host) -> RegisteredViews {
    let plugin = |host| (pad::plugin(host).0, NativeViews::new());
    let plugins: [PluginWithViews; 1] = [("pad", plugin)];
    register_views(registry, host, plugins)
}

fn startup(profile: &Rc<Profile>) -> Startup {
    Startup {
        register_plugins_with_views: with_pad,
        ..profile.startup()
    }
}
```

Окно инструмента, которое рисует плагин, — тот же вклад `tool-window` с `ContentKind::Native`. Обработчик окон ему не нужен; `show`, `toggle`, кнопка, место и кнопки заголовка — как у всех. Ключ контекста окна (`key-context`) — для окна, которое берёт клавиши:

```rust
        ToolWindow {
            id: BOARD.into(),
            title_key: "tool_windows.board".into(),
            location: Dock::Bottom,
            icon: None,
            toggle_command: TOGGLE_BOARD.into(),
            // The plugin draws it and it takes the keys: the factory of `BOARD` makes its view.
            content: ContentKind::Native(NativeContent {
                key_context: Some(KEYS.into()),
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        EditorView { id: PAGE.into() }.into(),
```

Вкладка редакторной области — вклад `editor-view`; пока фокус в ней, ключ контекста `view == <id>` (а `editor` — нет); после перезапуска вкладки не восстанавливаются:

```rust
        EditorView { id: PAGE.into() }.into(),
```

Фабрика — замыкание `(ключ, ViewHost, окно, контекст) -> NativeView`. Ключ пуст у окна инструмента, у вкладки это то, что плагин дал `native-views.open`. Ядро зовёт её в главном потоке, когда окно или вкладку показывают впервые; она делает представление и не ждёт ни диска, ни плагина (AR-4). Данные плагина и службы ядра (`Host`) фабрика захватывает; `ViewHost` — то, что представление просит у ядра в главном потоке: тексты своего плагина на языке интерфейса (`text`, `message`, QA-4 — строки из ресурсов манифеста, а не `rust_i18n` в плагине) и запуск команды реестра как от пользователя (`run`):

```rust
pub fn views(pad: Arc<Pad>, host: Host) -> NativeViews {
    let mut views = NativeViews::new();
    let of_board = pad.clone();
    views.add(BOARD, move |_, view_host, _, cx| {
        of_board.made.fetch_add(1, Ordering::SeqCst);
        let (pad, host, view_host) = (of_board.clone(), host.clone(), view_host.clone());
        let board = cx.new(|cx| Board::new(pad, host, view_host, cx));
        NativeView::new(&board, cx)
            .command(CLEAR, &board, |board, _, _, cx| {
                board.clear(cx);
                Ok(())
            })
            .keys(&board, Board::key)
    });
    views.add(PAGE, move |key, view_host, _, cx| {
        pad.made.fetch_add(1, Ordering::SeqCst);
        let page = cx.new(|cx| Page::new(key, view_host.clone(), cx));
        NativeView::new(&page, cx)
            .title_with(&page, |page, _| page.title.clone())
            .command(NEXT_LINE, &page, |page, _, _, cx| {
                page.next_line(cx);
                Ok(())
            })
    });
    views
}
```

`NativeView` несёт представление, его фокус (ядро переводит фокус туда, когда окно или вкладку показывают с фокусом), заголовок вкладки (`title` — постоянный, `title_with` — читается при каждом кадре), команды (`command`, `command_fn`) и, у окна, которое берёт клавиши, обработчик нажатий (`keys`).

**Команды представления — команды реестра.** Вклад команды и её сочетание — в манифесте, с условием, где фокус (`tool-window == …`, `view == …`); что команда делает — замыкание представления. Ядро делает её командой окна: проверяет условие и считает вызов, как у любой команды ядра (`0022`). Несколько представлений с одной командой (две вкладки) — выполняет то, где фокус, иначе сделанное последним; без открытого представления — ошибка `native-views.not-open`; паника представления в команде — ошибка `native-views.failed`, в обработчике клавиш — клавиша не взята, приложение работает дальше (`0063`). Слушатели представления — мыши, клавиш элемента, действия, кнопки, событий другой сущности — ставятся только через `webcyclone_view_api::guarded(место, слушатель)`, `guarded_listener(cx, место, …)` вместо `cx.listener` и `guarded_subscribe(cx, сущность, место, …)` вместо `cx.subscribe`: паника остаётся в представлении, событие не обработано, ядро показывает ошибку `native-views.failed` сообщением окна (`0064`). Методы `Context`, `Window` и `App`, которые принимают слушателя, закрыты оградой Clippy, `.on_…(` без `guarded` ловит тест политики `view_listeners`. Не огорожены задачи (`cx.spawn`), `render` и `paint`. Если команду запускает другой плагин (`commands.execute`), её получает обработчик плагина в фоновом потоке и передаёт окну:

```rust
        // The conditions say where the focus is: in the board, in a page.
        command(CLEAR, "commands.clear", Some("tool-window == pad.board")).into(),
        command(NEXT_LINE, "commands.next_line", Some("view == pad.page")).into(),
        command(COUNT, "commands.count", None).into(),
        keys(TOGGLE_BOARD, "alt-8", None),
        // In the board the keys are its own, except the ones whose binding names its key: `alt-8` hides it
        // there too, `ctrl-l` clears it.
        keys(TOGGLE_BOARD, "alt-8", Some(KEYS)),
        keys(CLEAR, "ctrl-l", Some(KEYS)),
        keys(NEXT_LINE, "f7", None),
        keys(COUNT, "ctrl-m", None),
```

```rust
                // What a view does, when another plugin runs it: the window of the view does it.
                CLEAR | NEXT_LINE => self.main_thread.run(command, args).await,
```

**Окно берёт клавиши.** Пока фокус в окне с `key-context`, ядро отдаёт обработчику `keys` каждое нажатие раньше привязок: Escape, Ctrl+M, стрелки, F-клавиши, буквы. IDE оставляет себе нажатия с Cmd, привязки, чьё условие (вместе с условием команды) называет ключ окна (`context = "terminal"` — так пользователь и плагин сохраняют клавишу за IDE), продолжение начатой последовательности клавиш и двойное нажатие модификатора (Shift Shift). Текст приходит нажатиями: `keystroke.key_char` — набранное в любой раскладке. Нажатие, которое обработчик не взял (`false`), идёт дальше обычным путём. Перехватчик — у ядра; плагину `App::intercept_keystrokes` запрещён:

```rust
    /// Every keystroke the core gives it: text in any layout, Enter, and the rest.
    fn key(&mut self, keystroke: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let modifiers = keystroke.modifiers;
        let text = keystroke.key_char.as_deref();
        match text {
            _ if keystroke.key == "enter" && !modifiers.modified() => self.enter(),
            Some(text) if !modifiers.control && !modifiers.alt => self.typed.push_str(text),
            _ => self.keys.push(keystroke.unparse(cx.platform_info().os)),
        }
        cx.notify();
        true
    }
```

Представление зовёт службы ядра и из главного потока: они возвращаются сразу.

```rust
    /// Opens the page of what was typed with a service of the core: it returns at once (AR-4).
    fn enter(&mut self) {
        let name = std::mem::take(&mut self.typed);
        if !name.is_empty() {
            // A page that cannot open says why in the statistics of the plugin; the board goes on.
            let _ = self.host.native_views.open(PAGE.into(), name, true);
        }
    }
```

Кнопка представления запускает свою команду через `ViewHost::run`, чтобы то же действие было в Find Action (UI-4, `0016`); команда выполняется после текущего обновления:

```rust
        // A button runs a command of the registry, so that Find Action has it too (UI-4).
        let clear = Button::new("clear")
            .label(self.view_host.text("board.clear"))
            .on_click(cx.listener(|board, _, window, cx| {
                board.view_host.run(CLEAR, window, cx);
            }));
```

Долгое — в фоне, представление показывает результат, когда он готов (AR-4):

```rust
        // What takes time is done in the background; the view shows it when it is there (AR-4).
        let name = key.to_owned();
        let making = cx.background_spawn(async move {
            let lines = (1..=40).map(|number| format!("{name} {number}"));
            lines.map(SharedString::from).collect::<Vec<_>>()
        });
        cx.spawn(async move |page, cx| {
            let lines = making.await;
            let _ = page.update(cx, |page, cx| {
                page.lines = Some(lines);
                cx.notify();
            });
        })
        .detach();
```

Роли темы, для которых в теме gpui-kit нет места (статусы файлов, линии графа, терминал), представление читает из `webcyclone_view_api::ThemeRoles` (ядро ставит их вместе с темой); остальные цвета — `cx.theme()` gpui-kit:

```rust
        // The roles of the theme that gpui-kit has no place for: the states of files, the graph, the terminal.
        let current = ThemeRoles::global(cx).vcs.added;
```

Открыть вкладку — `native-views.open(вид, ключ, фокус)` из любого потока: одна вкладка на вид и ключ, повторный вызов выводит имеющуюся вперёд; без `focus` фокус остаётся, где был. `close(вид, ключ)` закрывает; неизвестный вид — ошибка `native-views.unknown`. Close Tab (Cmd+W), крестик и средняя кнопка закрывают вкладку представления, как вкладку файла (`editor.close-tab` с условием `editor || view`):

```rust
                SHOW_DIFF => {
                    self.host
                        .native_views
                        .open(DIFF.into(), format!("working:{path}"), true)
                }
                SHOW_COMMIT => {
                    let revision = text(&args, "revision").unwrap_or_default();
                    let key = format!("{revision}:{path}");
                    self.host.native_views.open(DIFF.into(), key, true)
                }
                SHOW_BRANCHES => self.host.pick_lists.show(
```

Нет фабрики для вклада (сборка без части плагина, AR-1) — окно и вкладка так и пишут: «This build has no view for the window»; фабрика упала — «The view could not be made: its plugin failed» (REL-1). Фабрика без вклада и вклад без фабрики — ошибки старта проекта (`native-views.unknown`).

**Тест представления без приложения**: фабрика, `TestViewHost` из `webcyclone-view-api` (признак `testing`) и окно теста GPUI; нажатия — прямо обработчику, как их отдаёт ядро; кнопки — щелчком, команды — из `NativeView::commands`:

```rust
    // A view of gpui-kit needs its theme.
    cx.update(gpui_kit::init);
    let core = TestHost::new(ManualRuntime::new());
    let (_, views) = pad::plugin(core.host());
    let view_host = TestViewHost::new(&[("board.clear", "Clear")]);
    let factory = views.factory(BOARD).unwrap().clone();
    let made = Rc::new(std::cell::RefCell::new(None));
    let keep = made.clone();
    let (_, window) = cx.add_window_view(|window, cx| {
        let view_host: Rc<dyn ViewHost> = view_host.clone();
        let view = factory("", &view_host, window, cx);
        let shown = view.view().clone();
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    let view = made.borrow_mut().take().unwrap();
    let take = view.key_handler().unwrap().clone();
    window.update(|window, cx| {
        for key in ["h", "i", "ctrl-c"] {
            let mut keystroke = Keystroke::parse(key).unwrap();
            if key.len() == 1 {
                keystroke.key_char = Some(key.to_owned());
            }
            assert!(take(&keystroke, window, cx), "{key}");
        }
    });
    let board: Entity<Board> = view.view().clone().downcast().unwrap();
    let read = |window: &mut gpui_kit::VisualTestContext| {
        window.update(|_, cx| {
            let board = board.read(cx);
            (board.typed.clone(), board.keys.clone())
        })
    };
    assert_eq!(read(window), ("hi".to_owned(), vec!["ctrl-c".to_owned()]));
```

Поведение в приложении — с настоящими раскладкой, реестром и двумя окнами — проверяют тесты `application native_views::*`: они собирают приложение с образцом через `register_plugins_with_views`.

## Система контроля версий: `vcs`, `vcs-handler`, `vcs-provider`

Только встроенным, и поставщик в реестре один (`contribution.only-one`): один репозиторий на проект. Ядро держит данные и само считает и рисует по ним: цвета файлов в деревьях и на вкладках, отметки изменений на поле с панелью фрагмента и откатом, колонку аннотаций (решение `0050`: отметки считает ядро по основе от плагина). Плагин отдаёт данные редко — при открытии файла и при изменении репозитория. Слова контракта — «система контроля версий», не «git»: поставщиком может быть не только git, но второго на этапе 3 нет.

```rust
        VcsProvider {
            id: PROVIDER.into(),
            annotation_command: Some(SHOW_COMMIT.into()),
            diff_command: Some(SHOW_DIFF.into()),
            ignored: [
                "*.lock",
                "objects/",
                "!objects/info/commit-graph",
                "!objects/info/commit-graphs/",
                "logs/",
                "!logs/refs/stash",
            ]
            .map(String::from)
            .into(),
        }
```

| Поле | Что значит |
| --- | --- |
| `annotation-command` | Щелчок по аннотации строки: команда плагина с параметрами `path` и `revision` (оба `text`), без других обязательных (`vcs.invalid-provider`). Нет — щелчок ничего не делает |
| `diff-command` | «Show Diff» в панели изменения на поле: параметры `path` (`text`) и `line` (`integer`, строка документа), без других обязательных. Нет — кнопки нет |
| `ignored` | О чём в наблюдаемых каталогах не сообщать: `имя/` — каталог со всем, `*.lock` — окончание имени в любом каталоге, `logs/refs/stash` — путь, `!` перед шаблоном возвращает. Решает последний подходящий. `*` только в начале; без `.`, `..` и пустых имён (`vcs.invalid-provider`) |

```rust
        command(
            SHOW_COMMIT,
            "commands.show-commit",
            vec![text("path"), text("revision")],
        ),
        command(
            SHOW_DIFF,
            "commands.show-diff",
            vec![text("path"), parameter("line", ValueKind::Integer, true)],
        ),
        StatusItem {
```

Службы (возвращаются сразу; `provider` — идентификатор вклада):

| Функция | Что делает |
| --- | --- |
| `set-statuses(provider, statuses)` | Снимок: статусы всех файлов, прочие — без статуса. Обычно десятки, в худшем случае все. Каталог со статусом целиком (игнорируемый `node_modules`) покрывает то, что в нём, если у того нет своего. Ядро красит узлы с `tree-node.path` и вкладки по пути |
| `bases-changed(provider, paths)` | Основы этих файлов изменились (коммит, переключение ветки, stash, индекс); `none` — всех. Ядро заново спрашивает `base` и `annotations` у тех, что показывает |
| `watch(provider, directories)` | Каталоги, за которыми ядро следит для плагина: каталог git и общий каталог рабочей копии `git worktree` — могут быть вне проекта. Заменяет прежний список. Обычный наблюдатель проекта изменения внутри `.git` по-прежнему не сообщает: о них — только здесь |

```rust
    fn refresh(&self) -> Result<(), ApiError> {
        self.host.vcs.watch(PROVIDER.into(), vec![".git".into()])?;
        let statuses = vec![
            FileStatus {
                path: "src/a.ts".into(),
                state: FileState::Modified,
            },
            FileStatus {
                path: "node_modules".into(),
                state: FileState::Ignored,
            },
        ];
        self.host.vcs.set_statuses(PROVIDER.into(), statuses)?;
        self.show_branch("main")
    }
```

Обработчик:

| Функция | Предел | Ответ |
| --- | --- | --- |
| `base(provider, path)` | 5 с | `file-base`: байты файла, как он в репозитории, в рабочем виде (переводы строк и фильтры, как `git cat-file --filters`), и подпись ревизии — данные, показываются как есть. Пустые байты — файл новый, все строки добавлены. `none` — отметок нет: не в репозитории, игнорируется, двоичный |
| `annotations(provider, path)` | 30 с | Кто последним менял строки основы: целые строки текста `file-base` (`range` от начала первой до начала строки после последней), ревизия, автор, время (секунды с 1970 года UTC; дату пишет ядро), первая строка сообщения. Строки документа, изменённые после, подписи не имеют |
| `event(provider, event)` | 50 мс | `changed` — по каталогу пути, которые изменились, относительно него, через `/`, кто бы их ни менял, сам плагин тоже; `rescan` — потеряно или слишком много: перечитать эти каталоги, пустой список — все. Склеиваются, как изменения файлов проекта, и через 50 мс после первого |

```rust
    fn base(
        &self,
        _provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        Box::pin(async move {
            // The text of the file in HEAD, in the form of the working tree.
            Ok(match path.as_str() {
                "src/a.ts" => Some(FileBase {
                    content: b"export const a = 1;\r\n".to_vec(),
                    revision: "a1b2c3d".into(),
                }),
                // New: every line is added.
                "src/new.ts" => Some(FileBase {
                    content: Vec::new(),
                    revision: "a1b2c3d".into(),
                }),
                _ => None,
            })
        })
    }
```

```rust
    fn event(&self, _provider: String, event: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let state_changed = match event {
                VcsEvent::Changed(changes) => changes.iter().any(|change| {
                    let paths = change.paths.iter();
                    paths
                        .into_iter()
                        .any(|path| path == "HEAD" || path == "index")
                }),
                VcsEvent::Rescan(_) => true,
            };
            if state_changed {
                // The limit is 50 ms: the bases are asked again by the core, the statuses come from a task.
                self.host.vcs.bases_changed(PROVIDER.into(), None)?;
            }
            Ok(())
        })
    }
```

Стороны ядра: события каталогов (`watch`, `event`) — готово на шаге 3 (`core::VcsWatcher`, `docs/decisions/0053`): каталог, которого нет, наблюдается от ближайшего существующего выше, его появление и исчезновение — `rescan` этого каталога; потеря событий — `rescan` всех; неизвестный поставщик — `contribution.unknown`. Статусы и основы — шаг 4, аннотации — шаг 8; до них `set-statuses`, `bases-changed` отвечают `host.not-connected`, и встроенный плагин `git` переносит это без шума.

## Список выбора и ввод строки: `pick-lists`, `pick-list-handler`, `dialogs`

Открыты сторонним с 0.4: ядро пишет имя плагина над списком и в вопросе, чтобы чужой плагин не выдавал себя за приложение (шаг 7 этапа 4). Список рисует ядро (как список проектов: поле ввода и строки, нечёткий поиск ядра), пункты даёт плагин, когда список показывают.

```rust
        PickList {
            id: BRANCHES.into(),
            title_key: "branches.title".into(),
            placeholder_key: Some("branches.filter".into()),
        }
```

`pick-lists.show(список, контекст, место)` показывает и возвращается сразу; ядро спрашивает `pick-list-handler.items(список, контекст)` (5 с). Место — по центру сверху, как Search Everywhere, или над элементом строки состояния плагина. Подменю ветки (Checkout, Merge, Delete) — тот же список с контекстом-веткой. Выбор пункта — его команда; закрыл пользователь — ничего.

```rust
    fn items(
        &self,
        _list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            let run = |command: &str, arguments| CommandTarget {
                command: command.into(),
                arguments,
            };
            // The actions of a branch: the same list, with the branch as its context.
            if let Some(branch) = context {
                let checkout = vec![Argument::new("branch", branch)];
                return Ok(vec![PickItem {
                    label: Label::Message(Message::new("branches.checkout")),
                    detail: None,
                    icon: None,
                    group_key: None,
                    pinned: false,
                    command: run(CHECKOUT, checkout),
                }]);
            }
            let new_branch = PickItem {
                label: Label::Message(Message::new("branches.new")),
                detail: None,
                icon: None,
                group_key: None,
                pinned: true,
                command: run(ASK_NEW_BRANCH, Vec::new()),
            };
            let branches = self.branches.lock().unwrap().clone();
            let branches = branches.into_iter().map(|branch| PickItem {
                label: Label::Data(branch.clone()),
                detail: Some("origin".into()),
                icon: Some(Icon::Action(ActionIcon::Branch)),
                group_key: Some("branches.local".into()),
                pinned: false,
                command: run(BRANCH_ACTIONS, vec![Argument::new("branch", branch)]),
            });
            Ok(std::iter::once(new_branch).chain(branches).collect())
        })
    }
```

У пункта `label` — текст ресурсов (действие, `Label::Message`) или данные (имя ветки, `Label::Data`); `detail` — данные; `group-key` — ключ заголовка группы, группы идут в порядке первых пунктов; `pinned` — выше прочих и не прячется поиском («New Branch…»).

Ввод строки — вклад `text-prompt` и `dialogs.ask-text`. Ответ — команда: пользователь думает дольше любого предела вызова (то же решение, что у кнопки уведомления, `0021`). Команда плагина с параметром `text` (`dialogs.invalid-prompt`, если его нет) получает введённое по Enter, также пустое; Escape не запускает ничего. Вместе с `text` команда получает `arguments` вызова (от какой ветки создавать). `error` показывается под полем: почему прежний ответ не принят.

```rust
        TextPrompt {
            id: NEW_BRANCH.into(),
            title_key: "branches.new-title".into(),
            placeholder_key: Some("branches.new-name".into()),
            command: CREATE_BRANCH.into(),
        }
```

```rust
    fn create_branch(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let name = text(arguments, "text").unwrap_or_default();
        if name.trim().is_empty() {
            // Asked again, with what was typed and why it was not taken.
            let error = Some(Message::new("branches.empty"));
            return self
                .host
                .dialogs
                .ask_text(NEW_BRANCH.into(), name, error, arguments.to_vec());
        }
        self.branches.lock().unwrap().push(name.clone());
        self.show_branch(&name)
    }
```

Сторона ядра обеих служб — шаг 7 (`docs/decisions/0057`): служба `core::PickListService` (проверки и очередь, из любого потока), окно — `ui::pick_lists`. Что видит плагин:

| Что | Правило |
| --- | --- |
| Где | `status-item(id)` — над элементом строки состояния того же плагина, пока элемент показан (иначе по центру); `center` — по центру сверху, как палитра. Окно проекта своё: другие окна ничего не видят (UI-8) |
| Ошибки `show` | Нет списка — `contribution.unknown`; нет элемента — `status-bar.unknown`; элемент другого плагина — `contribution.foreign-id` |
| Пока плагин отвечает | Список открыт и говорит «Loading…»; набранное остаётся в поле и фильтрует пункты, когда они придут. Ответ — в пределе команды (5 с); ошибка или предел — текст ошибки в списке |
| Фильтр | Нечёткое сравнение ядра по видимой подписи (`core::fuzzy_score`); `pinned` — всегда сверху; группы — в порядке первых пунктов, внутри — лучшие совпадения первыми; ничего не совпало — «Nothing matches» |
| Выбор | Enter закрывает список и запускает команду пункта (ошибку показывает ядро); Escape и щелчок мимо закрывают, ничего не запуская; щелчок по тому же элементу строки состояния — тоже закрывает |
| Вопрос строки | Поле с `initial`, выделенным; `error` под полем красным; Enter закрывает и запускает команду с `text` и `arguments` (свой `text` в `arguments` заменяется введённым); Escape — ничего. Ошибка `ask-text`: нет вопроса — `contribution.unknown`, нет текста ошибки — `strings.missing-text` |
| Снятие | Снятый вклад списка или вопроса (или плагин) закрывает его |

`TestHost` пишет показанное в журнал: `show-list <список> <контекст или -> center|status-item <элемент>` и `ask-text <вопрос> "<начальный текст>" [error <ключ>]`.

## Терминал для других плагинов: `terminals`, `terminal-handler`, `terminal-provider`

Плагину нужно «запустить программу во вкладке терминала» (Agent — Claude Code; образец ниже — скрипт npm, как делало окно npm до `docs/decisions/0152`), а терминал — другой плагин. Плагин к плагину не обращается (AR-3), а сборка без терминала работает (AR-1). Поэтому это служба ядра с поставщиком-вкладом: поставщик — только встроенный и один в реестре (`contribution.only-one`). `run`, `wait`, `stop` открыты сторонним с 0.4 — с разрешением `processes` на программу и чистым окружением, как у `processes`.

```rust
        TerminalProvider {
            id: TERMINAL.into(),
        }
```

Кто запускает — зовёт ядро:

```rust
            let npm = ProcessCommand::new("npm", ["run", script.as_str()]);
            // The core checks the trust and finds the terminal; no terminal is an error.
            let run = self.host.terminals.run(script, npm).await?;
            let _ = run; // a background task of the plugin waits: `terminals.wait(run)`
            Ok(())
```

| Функция | Что делает |
| --- | --- |
| `run(title, command)` | Ядро проверяет доверие (недоверенный проект — `terminals.untrusted`, SEC-2; набор человеком в оболочке — не вызов и не проверяется), находит поставщика (нет — `terminals.no-provider`) и зовёт `terminal-handler.run` с номером запуска (5 с). Отвечает номером, когда поставщик принял. Программа идёт прямо в псевдотерминале вкладки, не набором в оболочку. Программа стороннего плагина приходит поставщику настоящим путём, найденным в `PATH` оболочки пользователя, с этим `PATH` в окружении (как у `processes.start`, `docs/decisions/0090`); ненайденная — `processes.cannot-start` до поставщика. Размер — вкладки. Вкладка остаётся после конца с кодом |
| `wait(run)` | Кончается, когда программа запуска закончилась: код или `none`, если убита. Брошенный вызов ничего не меняет, после конца отвечает сразу |
| `stop(run)` | Завершить программу запуска; вкладка остаётся |
| `ended(provider, run, code)` | Для поставщика: программа запуска закончилась |

Поставщик:

```rust
impl TerminalHandler for MiniTerm {
    fn run(
        &self,
        _provider: String,
        run: u32,
        _title: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // In the pseudoterminal of a new tab, the size of the tab.
            let command = ProcessCommand {
                terminal: Some(TerminalSize {
                    columns: 120,
                    rows: 30,
                }),
                ..command
            };
            let process = self.host.processes.start(SHELL.into(), command).await?;
            // A task of the plugin reads the process and says `ended` when it has exited.
```

Сторона ядра — `core::TerminalService`, поставщик — встроенный плагин `terminal` (шаг 9, `docs/decisions/0055`): запуск — новая вкладка с заголовком `title`, программа в её псевдотерминале, вкладка остаётся с кодом; закрытая пользователем вкладка заканчивает запуск без кода. С шага 10 (`docs/decisions/0060`) поставщик запускает программу, названную именем, через оболочку пользователя — входа и интерактивную, чтобы `PATH` из её файлов (`nvm`, `fnm`, `volta`) был тот же, что во вкладке: программа и её аргументы идут оболочке отдельными словами после сценария (`"$@"`), их не нужно экранировать; оболочка заменяется программой (`exec`), так что код выхода и Ctrl+C — как у прямого запуска; программы нет в `PATH` — вкладка говорит об этом, код 127. Программу по настоящему пути — так приходит любая программа стороннего плагина — поставщик запускает как есть, без оболочки (`docs/decisions/0090`): файлы оболочки человека, которые берут каталог из переменной по умолчанию (`${NVM_DIR:-$HOME/.nvm}`), не исполняются с переменной плагина. Вывод, код выхода и «программа ещё идёт» при закрытии проекта (`0073`) — те же. Каталог, окружение и размер — из `command`. Плагин npm (`crates/builtin/npm`) — первый, кто так запускает. Номер, которого служба не давала, или `ended` от чужого поставщика — `terminals.unknown-run`; снят вклад поставщика — его запуски заканчиваются без кода.

## Открыть ссылку: `system`

`system.open-url(адрес)` открывает ссылку программой системы (`/usr/bin/open -u` на macOS, `xdg-open` на других): браузер, почтовую программу. Только `http`, `https`, `mailto`, без пробелов и управляющих символов (`system.unsupported-url`); файл открывает редактор (`editor.open-file`). Кончается, когда система приняла ссылку (`system.cannot-open`). Программа проекта не запускается никогда, даже если её назвали `open`. Готово: `core::SystemService`; в тестах `TestHost` пишет `open-url <адрес>` в журнал.

```rust
                OPEN_LINK => {
                    let url = text(&args, "url").unwrap_or_default();
                    self.host.system.open_url(url).await
                }
```

## Сторонний плагин: папка и `plugin.toml` (0.4)

Сторонний плагин — папка в каталоге плагинов: глобальные — `<каталог настроек>/plugins/<id>/`, проектные — `<проект>/.webcyclone/plugins/<id>/`, только в доверенном проекте (PL-20). В папке `plugin.toml` (манифест), `strings/<язык>.toml` (тексты, `en.toml` обязателен), код (`src/`), у замороженного — `frozen/`. Имя папки — идентификатор плагина. Код — TypeScript, его исполняет движок ядра в WASM; что пропускает преобразование, — `manifest.implementation`. Хост читает `plugin.toml` в ту же запись `manifest`, которую встроенный плагин заполняет сам, и регистрирует его как `TrustLevel::ThirdParty`. Читатель (`plugin_host::manifest`, `docs/decisions/0076`) генерирует тот же генератор по правилу ниже (`crates/plugin_host/src/manifest/generated.rs`, AR-2): новый вклад или поле контракта читается в тот день, когда появился в WIT.

Идентификатор стороннего плагина — не меньше двух сегментов, автор и имя (`plugin.short-id`), первый сегмент — не имя ядра или встроенного плагина продукта (`plugin.reserved-id`, список — `core::RESERVED_IDS`: `ui`, `navigation`, `editor`, `app`, `agent`, `git`, `lsp`, `npm`, `project-tree`, `search`, `terminal`, `themes`, `webcyclone`, `plugins`, `plugin`, `host`, `sdk`, `core`, `settings`, `system`). Встроенный плагин — один сегмент, поэтому сторонний не займёт ни его имени, ни его пространства, кто бы ни зарегистрировался первым: `acme.git` — сторонний, `git.extra` — нет.

**Правило отображения записи `manifest` в TOML:**

- поле записи — ключ с именем из WIT: `name-key`, `api-version`, `toggle-command`;
- случай `contribution` — массив таблиц с именем случая: `[[command]]`, `[[tool-window]]`, `[[language-server]]`; порядок вкладов — порядок файла;
- `enum` и случай `variant` без данных — строка: `location = "bottom"`, `content = "list"`;
- случай с данными — таблица из одного ключа, случая: `icon = { action = "run" }`, `program = { command = { program = "taplo", place = "system", arguments = ["lsp", "stdio"] } }`;
- `option` — ключ, которого может не быть; `list` может не быть — тогда пустой; `bool`, которого нет, — `false`; запись, все поля которой могут отсутствовать, может отсутствовать сама — тогда она такая, какой её даёт пустая таблица (`[permissions]` без `files` — без файлов);
- `values.value` — значение TOML своего вида: `text` — строка, `integer` — целое, `number` — число, `boolean`, `texts` — массив строк: `default = "TODO|FIXME"`;
- `strings` в файле нет: его заполняют файлы `strings/<язык>.toml`; ключ текста — путь таблиц TOML (`commands.greet`);
- `main` без значения при `implementation = "ts"` — `src/main.ts`;
- неизвестный ключ — ошибка (`manifest.unknown-key`): опечатка не должна молча терять разрешение или вклад. Ошибка файла называет строку и столбец (`api-error.source`), ошибка реестра — строку своего вклада.

Сверх полей встроенного плагина в `plugin.toml` бывают:

| Ключ | Что | Пример |
| --- | --- | --- |
| `implementation` | `"ts"`; `"rust"` — отказ до этапа 6 (`manifest.unsupported-implementation`). Нет — плагин без кода (темы, язык с сервером), его не будят никогда | `implementation = "ts"` |
| `main` | Входной файл от папки плагина, `/` между именами | `main = "src/main.ts"` |
| `activation` | Что будит сверх вкладов: язык документа, файл проекта | `activation = [{ language = "toml" }, { project-file = "package.json" }]` |
| `[permissions]` | Что плагин просит разрешить (PL-14), раздел «Разрешения» | ниже |

```toml
[permissions]
files = { read = ["project", { path = "~/notes" }], write = ["project"] }
network = ["registry.npmjs.org", "*.example.com"]
processes = ["eslint", "node_modules/.bin/eslint"]
clipboard = ["read", "write"]
secrets = true
commands = ["git.fetch"]
```

Ничего из этого встроенный плагин не заполняет (`manifest.built-in-fields`). Выданное человеком ядро хранит вне папки плагина: правка `plugin.toml` сама ничего не выдаёт (PL-15, шаг 5). Что будит плагин, следует из вкладов (PL-3): запуск своей команды, показ своего окна, документ языка своего слушателя, первый поиск своего вида; явно — только `activation`. На старте приложения код стороннего плагина не исполняется.

Как это работает в приложении (`docs/decisions/0076`). Папки ищутся в фоне при открытии проекта; проектные — только пока проект доверен, доверие, выданное позже, подхватывается без перезапуска. Найденный плагин регистрируется по манифесту: команды, окна, настройки, темы и `status-item.initial` видны сразу, кода не исполнено ни строки. Код загружается тем, что его касается: вызовом его команды, показом окна, вопросом к его поставщику, поиском, документом языка его слушателя, событием `activation` — и не раньше первого кадра окна проекта; документ, открытый до него, будит после него. Вызов, который разбудил, ждёт загрузки в пределах своего срока; событие — не дольше большей части предела события (40 мс). Не дождавшееся событие не теряется молча (`docs/decisions/0090`): загрузившись, плагин получает `document-event.lost` в очереди своих событий; события проекта и изменения его настроек, пришедшие, пока разбуженный плагин загружался (а также делался заново после Reload или заморозки), — `project-event.rescan` всего проекта и каждую изменённую настройку с её значением на момент этого события. Экземпляр плагина исполняет код одного вызова за раз: событие, пришедшее, пока идёт код команды, ждёт её, и предел события (50 мс) считается от начала его кода; событие документа, проекта или настройки, чей код не начался за 2 с, плагин слышит, когда вызов экземпляра кончится, теми же словами — `lost`, `rescan`, значение настройки (`docs/decisions/0109`). Изменение настроек и файлов проекта спящего плагина не будит и ему не сообщается: проснувшись, плагин читает состояние на верхнем уровне модуля, как примеры `acme.todo` и `acme.no-console`. Правка исходника разбуженного плагина — новая версия: она отвечает на вызовы, начатые после её загрузки; версия с ошибкой оставляет прежнюю и показывает ошибку. Правка `plugin.toml` — перерегистрация вкладов; ошибочный манифест оставляет прежний. Плагин, который просит разрешений, до ответа человека не регистрируется (шаг 5). `--safe-mode` — сторонние не читаются и не исполняются, окно говорит об этом.

Наброски манифестов трёх примеров ТЗ; сами примеры — работающие папки плагинов с кодом, README и тестами — в `plugins/examples/` (`acme.hello`, `acme.todo`, `acme.no-console`), как написать плагин с нуля — `plugin-sdk/README.md` (`docs/decisions/0082`).

Команда:

```toml
id = "acme.hello"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.hello.greet"
title-key = "commands.greet"

[[key-binding]]
command = "acme.hello.greet"
keys = "ctrl-alt-g"

[[notification]]
id = "acme.hello.greeting"
severity = "information"
text-key = "notifications.greeting"
```

Окно инструмента со списком:

```toml
id = "acme.todo"
name-key = "name"
version = "0.2.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[command]]
id = "acme.todo.toggle"
title-key = "commands.toggle"

[[command]]
id = "acme.todo.refresh"
title-key = "commands.refresh"

[[tool-window]]
id = "acme.todo.list"
title-key = "windows.list"
location = "bottom"
icon = { action = "find" }
toggle-command = "acme.todo.toggle"
content = "list"
open-at-start = false
actions = [{ command = "acme.todo.refresh", icon = { action = "refresh" } }]

[[project-listener]]
file-changes = true

[[setting]]
key = "acme.todo.pattern"
kind = "text"
default = "TODO|FIXME"
description-key = "settings.pattern"
```

Диагностика с быстрым исправлением:

```toml
id = "acme.no-console"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"], write = ["project"] }

[[document-listener]]
languages = ["typescript", "typescriptreact", "javascript", "javascriptreact"]

[[language-provider]]
id = "acme.no-console.checks"
languages = ["typescript", "typescriptreact", "javascript", "javascriptreact"]
features = ["code-actions"]

[[setting]]
key = "acme.no-console.severity"
kind = "text"
default = "warning"
description-key = "settings.severity"
choices = [
  { value = "warning", title-key = "settings.warning" },
  { value = "error", title-key = "settings.error" },
]
```

`files = { read = [...] }` здесь не только для чтения текстов: слушатель документов, слушатель изменений файлов проекта и языковой поставщик слышат только о файлах, которые плагин может читать (PL-14). Без `files.read` такой вклад не получит ни одного события и ни одного вопроса; читатель `plugin.toml` говорит об этом проблемой `plugin.reads-no-files` у строки вклада.

Тот же манифест в Rust — запись, которую регистрирует ядро (образец `acme.todo` из `stage4.rs`, с таблицей и формой вместо списка):

```rust
fn todo_manifest() -> Manifest {
    Manifest {
        id: "acme.todo".into(),
        name_key: "todo.name".into(),
        version: "0.2.0".into(),
        api_version: "0.4.0".into(),
        contributions: todo_contributions(),
        strings: strings(),
        implementation: Some(Implementation::Ts),
        main: Some("src/main.ts".into()),
        // Its commands and windows wake it; so does a project with a `package.json`.
        activation: vec![ActivationEvent::ProjectFile("package.json".into())],
        permissions: Some(Permissions {
            files: FilePermissions {
                read: vec![FileScope::Project],
                write: Vec::new(),
            },
            clipboard: vec![ClipboardAccess::Write],
            secrets: true,
            ..Permissions::default()
        }),
    }
}
```

## Черновик и замороженный плагин (PL-21)

У стороннего плагина два состояния (`docs/decisions/0079`):

| | Черновик | Заморожен |
| --- | --- | --- |
| Из чего исполняется | Исходники TypeScript папки плагина: каждая правка — новая версия через 60–75 мс (горячая перезагрузка) | Снимок в `frozen/` и байткод QuickJS из кэша в каталоге данных приложения |
| Вклады | `plugin.toml` папки | `frozen/plugin.toml` снимка |
| Правка исходников и `plugin.toml` | Видна сразу | Не видна, пока плагин не разморожен; окно Plugins говорит «черновик отличается от замороженного» (`PluginStatus::draft_differs`) |
| Запрошенные разрешения | Из `plugin.toml` | Из манифеста снимка: правка `[permissions]` замороженному ничего не добавляет и не отнимает; выданное хранит хост разрешений, как у черновика |

Команды Find Action — встроенный плагин хоста `plugins`: **Freeze Plugin** (`plugins.freeze`) и **Unfreeze Plugin** (`plugins.unfreeze`). Без аргумента команда показывает список плагинов, к которым применима, с аргументом `plugin` (идентификатор) — действует на этот плагин; так их зовёт окно Plugins. Unfreeze сначала спрашивает подтверждение ядра: замороженной версии после неё нет, даже если черновик сейчас с ошибкой; ответ — `plugins.unfreeze-confirmed` с обязательным `plugin`.

**Заморозка** берёт черновик, каким его видит папка сейчас, и загружает его, если он ещё не загружен (код верхнего уровня исполняется, как при пробуждении). Черновик с ошибкой преобразования или загрузки не замораживается: ответ команды — его ошибка с местом (`typescript.syntax`, `plugin.exception`). Затем байткод — внутри экземпляра движка, без исполнения кода плагина — и запись `frozen/` целиком: в скрытую папку `.frozen-…` и переименованием; оборванная заморозка оставляет только скрытую папку, которую ничто не читает, а следующая заморозка убирает. Замороженный плагин заморозить снова нельзя (`plugin.already-frozen`): разморозьте, затем заморозьте.

**Разморозка** переименовывает `frozen/` в скрытую папку и удаляет её, убирает байткод плагина из кэша; плагин снова собирается из папки, с правками, сделанными за время заморозки.

**Правка `plugin.toml` черновика** регистрирует плагин заново: его вклады уходят и приходят с новым манифестом (проверка Б, находка 12). Показанное окно плагина показывается снова, скрытое человеком остаётся скрытым и с `open-at-start` (`docs/decisions/0090`); процессы его вкладов `process` завершаются, как при снятии вклада; клиент его языкового сервера делается заново, и сервер перезапускается; показанные уведомления уходят; код плагина остаётся тем же экземпляром. Новая версия кода (правка исходника или Reload) спрашивается о содержимом показанных окон плагина заново.

**Движок и преобразователь** не создаются, пока ни один плагин с кодом не разбужен: спящий плагин памяти не стоит. Преобразователь TypeScript нужен только черновику при загрузке и перезагрузке и отпускается через минуту без них; следующая правка делает его снова (из кэша компиляции — миллисекунды) (проверка Б, находка 4).

Раскладка `frozen/`:

```text
<папка плагина>/
  plugin.toml, strings/, src/        черновик: его правят
  frozen/
    frozen.toml                      что заморожено, см. ниже
    plugin.toml                      манифест на момент заморозки
    strings/en.toml, …               тексты на момент заморозки
    src/main.ts, src/scan.ts, …      исходники TypeScript графа модулей (то, что импортирует вход)
```

```toml
# The plugin is frozen (docs/decisions/0079): it runs from the snapshot in this folder, not from its sources.
# Unfreeze it to run its sources again. Do not edit these files: a snapshot that does not match its
# fingerprint is not loaded.
api-version = "0.4.0"
fingerprint = "6b0c…"
format = 1
id = "acme.todo"
main = "src/main.ts"
modules = ["src/scan.ts", "src/main.ts"]
version = "0.2.0"

[permissions]
clipboard = ["write"]
secrets = true
```

`fingerprint` — `plugin_typescript::fingerprint` модулей, `plugin.toml` и `strings/*.toml` снимка (пути без `frozen/`): SHA-256 строк «SHA-256 файла, два пробела, путь», упорядоченных по пути. При каждом чтении снимок сверяется с отпечатком, а поля `frozen.toml` — с манифестом снимка. Не сходится — плагин не регистрируется и не исполняется: `plugin.frozen-mismatch`; `format` или `api-version`, которых эта сборка не понимает, — `plugin.frozen-unsupported`. Что делать, говорит `fix`: разморозить (исполнится черновик) и при желании заморозить снова. Не правьте файлы `frozen/` руками.

**Байткод** не лежит в папке плагина: он привязан к сборке модуля-движка. Кэш — `<каталог данных>/plugin-cache/bytecode/<id>/<движок>-<отпечаток>.wcbc`, ключ — SHA-256 модуля-движка (`engine_sha256()`) и отпечаток снимка; файл начинается со своего заголовка (движок, отпечаток, SHA-256 байткода). Нет файла, другой движок, испорченный или обрезанный файл — байткод собирается из снимка заново (преобразователь и `compile`) в фоне, первый вызов ждёт его в пределах своего срока; байткод из кэша, который движок отверг или на котором экземпляр упал, — тоже, один раз. У плагина в кэше один файл; разморозка и удаление папки плагина убирают его, папку, которой не пользовались 30 дней, убирает следующая запись.

Модули замороженного плагина называются путями снимка: исключение говорит `frozen/src/scan.ts:5:13`, и `api-error.source` указывает в снимок — те строка и столбец, что были в черновике при заморозке. Контейнер байткода (формат 2) хранит связи модулей (`import "./scan"` → `src/scan.ts`) и их JavaScript для мест ошибок; `load-bytecode` берёт связи из него.

## Что открыто сторонним (0.4)

Уровень доверия точки — `ExtensionPoint::required_trust`, вклада — `contribution_trust`; реестр берёт большее и отвечает `contribution.trust` раньше любой другой ошибки вкладов (тесты `ar5_*` реестра и `contract.rs`: каждая открытая точка принимает стороннего, каждая закрытая отказывает).

| Открыто сторонним | Только встроенным |
| --- | --- |
| Команды, сочетания, настройки, окна инструментов с деревом, списком, текстом, таблицей и формой, темы, меню, слушатели документов и проекта, источники поиска, строка состояния, уведомления (0.1–0.2) | Фоновые задачи, загрузки |
| Процессы (PL-12), списки выбора, ввод строки, подтверждение (ядро пишет имя плагина в диалоге) | Представления редактора, окна `native` |
| Языки, языковые серверы, декорации (PL-8, PL-11) | Система контроля версий, поставщик терминала |
| Языковой поставщик без возможностей или только с `code-actions` (PL-8) | Языковой поставщик с другой возможностью: автодополнение, переходы и прочее — от встроенных плагинов и языковых серверов |

Службы, у которых нет своего вклада (`storage`, `clipboard`, `secrets`, `leaving`, `terminals.run`), сторонний плагин зовёт по правилам разрешений ниже.

## Разрешения (PL-14)

Сторонний плагин зовёт функцию, только если у него есть разрешение, которое называет её правило; встроенный не проверяется. Правила — данные ядра: `core::PERMISSION_RULES`, `core::need_of("documents.read")`; их читают хост (проверка вызова — шаг 5), этот справочник и окно Plugins (шаг 11). Тест ядра читает WIT и требует правило у каждой функции каждого импортированного интерфейса, тест справочника — строку таблицы у каждого правила. Без разрешения вызов кончается `permissions.not-granted`, с чужим вкладом или номером — `permissions.foreign-contribution`, с настройкой другого плагина — `permissions.foreign-setting`.

| Вид в `[permissions]` | Что разрешает |
| --- | --- |
| `files.read`, `files.write` | Файлы проекта (`"project"`) или названные места (`{ path = "~/notes" }`), по настоящему пути: символическая ссылка не выводит наружу. Писать — значит и читать |
| `network` | Узлы: ссылки `system.open-url`, загрузка языкового сервера |
| `processes` | Программы `processes.start`, `terminals.run` и языковых серверов, как их называет команда; программа проекта — только в доверенном проекте |
| `clipboard` | `read` и `write` |
| `secrets` | Свои секреты плагина |
| `commands` | Команды других плагинов и ядра, кроме `editor.open-file` (`core::SHOWING_COMMANDS`): без него плагин сделал бы руками встроенного то, на что у него разрешения нет (`git.push`). Команды «только человек» (`core::PERSON_ONLY_COMMANDS`) и ответы подтверждений не разрешаются никогда: манифест, который их просит, — `permissions.invalid-command` |

Как это устроено (шаг 5, `docs/decisions/0078`):

- **Проверка каждого вызова.** Генератор пишет перед каждой службой вызов её метода `Checks` (`crates/plugin_host/src/generated.rs`); `plugin_host::permissions::Caller` решает по правилу функции из `PERMISSION_RULES`. Новая функция контракта без своей проверки не собирается. Файлы — по настоящему пути: символическая ссылка внутри проекта, ведущая наружу, — отказ, новый файл — по настоящему пути каталога, `..` — `permissions.unknown-file`; документ «из памяти» (`open-documents`, `active`, `text`) — по пути, найденному, когда он впервые был виден открытым. Каталог данных приложения (ответы, доверенные проекты, данные плагинов) плагину недоступен никогда. Список открытых документов, события документов, выделения и файлов проекта и вопросы языковому поставщику — только о файлах, которые плагин может читать; правки его быстрого исправления — только файлов, которые он может писать.
- **Кто вызвал.** Хост плагина от `Registry::host_of` проверяет, что вклад, названный в вызове (окно, элемент, уведомление, поставщик, процесс, список, вопрос, источник), — свой, а номер процесса, запуска в терминале и поиска выдан этому плагину; иначе `permissions.foreign-contribution`. Так проверяются и встроенные плагины.
- **Ответ человека.** В первый раз плагин, который что-то просит, не загружается, пока человек не ответит; окно показывает уведомление «Plugins ask for permissions» с кнопкой, вопрос сам не всплывает. Диалог называет плагин, версию, где он установлен, и строки того, что он просит; опасное (любая программа — она исполняет то, что передаст ей плагин; программа из папки самого плагина — отдельной строкой с её аргументами; файлы вне проекта, запись файлов, секреты, запись в буфер обмена, команда другого плагина) — цветом предупреждения, новое — «New». «Don't Allow» — первая кнопка и Return; «Allow» — только щелчок или Tab и Space. Расширение запроса: плагин работает с прежним, вызов с новым — `permissions.not-granted`, вопрос — уведомлением. Отказ помнится по отпечатку запроса: тот же запрос не спрашивается снова. Сужение — без вопроса. Команды `app.plugin-permissions` (аргумент `plugin`: спросить снова) и `app.revoke-plugin-permissions` (отозвать всё) — только человеку: плагину они отказаны всегда (`core::PERSON_ONLY_COMMANDS`, AG-5). Отзыв и сужение завершают процессы, запуски в терминале и языковые серверы плагина, начатые по отозванному.
- **Где хранится.** `<каталог данных>/plugin-permissions.toml` (`Paths::plugin_permissions`): ключ — идентификатор и место (`global` или `project:<настоящий корень>`), выданное строками (`files.read:project`, `network:*.example.com`, `processes:eslint`, `clipboard.read`, `secrets`, `commands:git.push`) и отпечаток отказанного запроса. Правка `plugin.toml` ничего не выдаёт.
- **Языковой сервер по вкладу.** Программа и узел загрузки сверяются с выданным: `Registry::may_run(плагин, программа)` и `Registry::may_reach(плагин, адрес)` — их зовёт клиент перед каждым запуском и загрузкой (`app::language_servers`); встроенному можно, стороннему — что разрешил человек; отказ — уведомление клиента «may not run».

### Чего стороннему плагину нельзя при любом разрешении (`docs/decisions/0084`, `0087`)

- **Команды.** Плагин называет свою команду, `editor.open-file` или команду из выданного `commands` — в `commands.execute`, `status-bar.update`, `search.add`, значке декорации, элементах списка выбора (`permissions.not-granted`). Вклады — сочетание, пункт меню, кнопка уведомления и окна, `status-item.initial` — называют только свои команды и `editor.open-file`, даже с разрешением `commands` (`contribution.foreign-command`): чужая команда за своей кнопкой делается своей командой, которая зовёт `commands.execute`. Команды «только человек» — вопросы о доверии и разрешениях, действия окна Plugins над плагином (`core::PERSON_ONLY_COMMANDS`) — не называются никогда (`permissions.not-granted`, во вкладе — `contribution.foreign-command` с советом убрать).
- **Ответ подтверждения** исполняется только кнопкой вопроса ядра: по идентификатору его не запускает никто, встроенный плагин тоже (`commands.confirmation-only`); свой ответ в `commands.execute` — тот же код с советом спросить `dialogs.confirm` с этим подтверждением.
- **Человек ждёт плагин** не дольше 5 с (`core::ASKED_BY_PERSON_WITHIN`) после того, как начал **его** команду (клавиши, меню, Find Action, кнопка, кнопка его уведомления, щелчок по его значку или элементу строки состояния, выбор его результата поиска или элемента списка, ответ его запроса) или сделал что-то в **его** окне (выбор, Enter, двойной щелчок, флажок). Вопросы ядра поставщикам (быстрые исправления, Optimize Imports), поиск, который человек печатает, запросы содержимого окон, события документов и проекта не отмечают никогда: Alt+Enter — команда ядра, а не поставщика. Только пока человек ждёт плагин:
  - **диалоги** (`dialogs.ask-text`, `dialogs.confirm`, `pick-lists.show`), иначе `dialogs.not-asked`; список — над своим элементом строки состояния или посередине;
  - **фокус**: `tool-windows.show` с фокусом и `tool-windows.toggle` переводят фокус в окно плагина, иначе окно показывается без фокуса; `editor.open-file` через `commands.execute` открывает файл (и переводит туда набор), иначе `dialogs.not-asked`. Без человека — уведомление с кнопкой, которая запускает команду плагина.
- **Клавиши** проверяются на платформе, где работает приложение. Сочетание не берёт клавиши ядра и встроенных плагинов там, где оба могут работать, ни их начало, ни клавиши, которыми печатают и правят текст (буквы, цифры, знаки, Space, Enter, Tab, Backspace, Delete, Option с буквой на macOS), — кроме контекста своего окна (`tool-window == <его id>`): `keymap.taken`. Больше 200 сочетаний (`core::MAX_KEY_BINDINGS`) — `keymap.too-many`. Такое сочетание не регистрируется, а плагин регистрируется с проблемой у строки вклада (клавиши, действие-владелец, платформа), её видно в окне Plugins; человек назначает клавиши команде плагина сам.
- **Тексты в вопросах ядра** — имя плагина и его языковых серверов, программы в `processes`, места в `files`, программа сервера из папки плагина и её аргументы — одна строка печатных знаков и обычных пробелов: буквы, знаки при них, цифры, пунктуация, символы; без переводов строк, управляющих и форматирующих знаков, других пробелов, невидимых знаков Юникода (`Default_Ignorable_Code_Point`: U+034F, варианты начертания, теги U+E0000…, заполнители хангыля) и U+2800 (`core::shown_text_problem`). Иначе `plugin.invalid-name`, `permissions.invalid-program`, `permissions.invalid-path`, `language-servers.invalid-program`. Имя — до 64 символов, без «WebCyclone» в любом регистре; карточка уведомления называет плагин. Что плагин говорит во время работы в вопросе ядра (отметка `leaving.mark`, «дайте закончить» процесса) — одной строкой до 200 знаков, непечатные заменены на U+FFFD.
- **Файлы.** Каталоги настроек и данных приложения, каталог `.git` где угодно — ни чтения, ни записи; `.webcyclone` — без записи, папки других плагинов в нём — без чтения. Диагностика и декорации — только о файлах, которые плагин может читать (`permissions.not-granted` с нужной строкой `files = { read = [...] }`).
- **Программы.** В недоверенном проекте сторонний плагин не запускает программ вовсе (`processes.untrusted`), его языковой сервер тоже. Окружение: плагин не задаёт переменных, которые ядро даёт программе само, — `HOME`, `PATH`, `SHELL`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_*`, `TERM`, `COLORTERM`, `TERM_PROGRAM*`, `PWD`, `OLDPWD`, `XDG_*` (`core::CORE_VARIABLES`; убрать их можно), — и переменных из `core::FORBIDDEN_VARIABLES` (`NODE_OPTIONS`, `DYLD_*`, `LD_*`, `GIT_*`, `BASH_ENV`, `ZDOTDIR`, `PYTHON*`…), ни задать, ни убрать: `processes.forbidden-environment`. Остальные имена — свои. Каталог `processes.start` и `terminals.run` — в проекте по настоящему пути: ссылка, ведущая наружу, — `processes.outside-project`. Программа, названная именем, ищется в `PATH` оболочки человека, прочитанном один раз за процесс приложения, и получает этот `PATH`; и в `processes.start`, и в `terminals.run` она запускается напрямую, никогда не через оболочку человека (`docs/decisions/0090`): файлы оболочки не исполняются с переменными плагина. Разрешённая программа, которая сама — сценарий `zsh`, читает `.zshenv` человека с окружением запуска: это поведение программы, которую человек разрешил. Замороженный плагин не запускает программ своей папки.
- **Пределы.** Команд, начатых и не кончившихся (ждут своей очереди или идут), — не больше предела ждущих событий (1000, `Limits::waiting_events`): лишняя — `call.too-many` из `commands.execute`. В полёте — код команды начат и ждёт на `await` — не больше 64 (`core::MAX_COMMANDS_IN_FLIGHT`): лишняя кончается `call.too-many`, когда начала бы. `commands.execute` не даёт дождаться команды — много работы событий копится и делается одной командой (приём примера `acme.todo`). Глубина цепочки команд, которые плагин начинает сам, — 8 (`call.too-many`); вызов, который ядро делает по просьбе плагина (`tool-windows.refresh`, `show`, `toggle`, `pick-lists.show` → содержимое окна, элементы списка), на одну глубже просившего, так что окно, которое обновляет само себя из своего содержимого, тоже кончается. Диагностика поставщика — 5000 файлов и 32 МиБ текста (`diagnostics.too-many`); декорации источника — 2000 файлов и 200 000 (`decorations.too-many`); тексты всех языков — 2 МиБ (`manifest.too-big`); `plugin.toml` и тексты — обычные файлы, не ссылки (`manifest.not-a-file`); память грамматик плагина — 512 МиБ вместе.
- **Данные** (хранилище, секреты) плагина проекта — его в этом проекте: плагин другого проекта с тем же идентификатором их не видит.

| Функция | Нужно (`Need`) |
| --- | --- |
| `commands.execute` | commands: a command of another plugin |
| `settings.get` | nothing; a setting of another plugin is refused |
| `tool-windows.refresh` | its own contribution, number or data |
| `tool-windows.show` | its own contribution, number or data |
| `tool-windows.toggle` | its own contribution, number or data |
| `tool-windows.select` | its own contribution, number or data |
| `project.root` | nothing |
| `project.read-directory` | files: read |
| `project.read-times` | files: read |
| `project.is-trusted` | nothing |
| `documents.open-documents` | files: read |
| `documents.active` | files: read |
| `documents.text` | files: read |
| `documents.read` | files: read |
| `documents.apply` | files: write |
| `documents.save` | files: write |
| `documents.language-of` | nothing |
| `diagnostics.publish` | its own contribution, number or data |
| `search.add` | its own contribution, number or data |
| `status-bar.update` | its own contribution, number or data |
| `status-bar.progress` | nothing |
| `notifications.show` | its own contribution, number or data |
| `notifications.hide` | its own contribution, number or data |
| `background.start` | built-in plugins only |
| `background.sleep` | nothing |
| `background.finish-before-leaving` | built-in plugins only |
| `background.take-turn` | built-in plugins only |
| `background.end-turn` | built-in plugins only |
| `background.want-turn` | built-in plugins only |
| `processes.start` | processes: the program |
| `processes.write` | its own contribution, number or data |
| `processes.close-input` | its own contribution, number or data |
| `processes.read` | its own contribution, number or data |
| `processes.kill` | its own contribution, number or data |
| `processes.finish-before-leaving` | its own contribution, number or data |
| `processes.resize` | its own contribution, number or data |
| `processes.foreground` | its own contribution, number or data |
| `downloads.fetch` | built-in plugins only |
| `downloads.find` | built-in plugins only |
| `native-views.open` | built-in plugins only |
| `native-views.close` | built-in plugins only |
| `vcs.set-statuses` | built-in plugins only |
| `vcs.bases-changed` | built-in plugins only |
| `vcs.watch` | built-in plugins only |
| `pick-lists.show` | its own contribution, number or data |
| `dialogs.ask-text` | its own contribution, number or data |
| `dialogs.confirm` | its own contribution, number or data |
| `terminals.run` | processes: the program |
| `terminals.wait` | its own contribution, number or data |
| `terminals.stop` | its own contribution, number or data |
| `terminals.ended` | built-in plugins only |
| `system.open-url` | network: the host |
| `storage.get` | its own contribution, number or data |
| `storage.keys` | its own contribution, number or data |
| `storage.set` | its own contribution, number or data |
| `storage.flush` | its own contribution, number or data |
| `clipboard.read-text` | clipboard: read |
| `clipboard.write-text` | clipboard: write |
| `secrets.get` | secrets |
| `secrets.set` | secrets |
| `secrets.delete` | secrets |
| `leaving.mark` | its own contribution, number or data |
| `decorations.set` | its own contribution, number or data |
| `plugins.all` | built-in plugins only |
| `plugins.console` | built-in plugins only |
| `plugins.changed` | built-in plugins only |
| `plugins.reload` | built-in plugins only |
| `plugins.set-enabled` | built-in plugins only |
| `plugins.freeze` | built-in plugins only |
| `plugins.unfreeze` | built-in plugins only |
| `plugins.show-folder` | built-in plugins only |
| `plugins.start-recording` | built-in plugins only |
| `plugins.stop-recording` | built-in plugins only |
| `plugins.agent-session` | built-in plugins only |

## Таблица и форма в окне инструмента (PL-9)

Окно с `table` или `form` описывает содержимое данными, рисует ядро (AR-5). Столбцы таблицы — во вкладе: текст, число (ядро пишет его на языке интерфейса и прижимает вправо), флажок, значок (`cell-icon`: значок и подпись, которая подсказка и текст для экранного диктора); столбец без ширины — флажок и значок 56, число 96 логических пикселей, текст берёт остаток; ширину человек меняет, потянув правый край заголовка. Строки ядро просит страницами по 100 вокруг видимых (`table-rows`) и не ждёт их: строка, чья страница не пришла, — место для неё; страница, ушедшая из виду до ответа, отменяется. Таблица на миллион строк стоит кадру видимых строк. Сортирует плагин: щелчок по заголовку сортируемого столбца — по возрастанию, по убыванию, порядок плагина; это новый запрос с `table-sort`, ответы прежнего порядка ядро отбрасывает. Страница, которая не то, что просили (начало, число строк, ячейка на каждый столбец, свои id), — `tool-windows.invalid-table` в окне. Клавиши — как у списка: стрелки, Page Up и Page Down, Home и End, Enter (`activated`), пробел — первый флажок выделенной строки; двойной щелчок — `activated`. Выделение — по id строки: плагин узнаёт `selected`, когда придёт страница строки, на которую ушёл человек. Поля формы — ответ `form`; ядро проверяет «обязательно», число, пределы и «целое», пока человек печатает, и пишет, что не так, под полем; кнопка неактивна, пока поле не годится; Enter в поле одной строки — та же кнопка; Tab ходит по полям. Кнопка запускает команду плагина с аргументами по полям (`integer` или `number` — по параметру команды); то, что человек изменил и не отправил, остаётся, когда плагин отдаёт форму снова. Форма, которая противоречит себе или своей команде (поле без параметра или не его вида, обязательный параметр без обязательного поля, выбор вне вариантов, минимум больше максимума, нецелое значение целого поля), — `tool-windows.invalid-form` в окне; текст ресурсов, которого у плагина нет, — `strings.missing-text`.

```rust
        ToolWindow {
            id: LIST.into(),
            title_key: "todo.windows.list".into(),
            location: Dock::Bottom,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Table(TableContent {
                columns: vec![
                    column("done", "todo.columns.done", CellKind::Check, false),
                    column("file", "todo.columns.file", CellKind::Text, true),
                    column("line", "todo.columns.line", CellKind::Number, true),
                    column("text", "todo.columns.text", CellKind::Text, false),
                ],
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
```

```rust
            id: FILTER.into(),
            title_key: "todo.windows.filter".into(),
            location: Dock::Right,
            icon: None,
            toggle_command: TOGGLE_FILTER.into(),
            // The fields come from `tool-window-handler.form`.
            content: ContentKind::Form,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
```

Строки страницы — в порядке, который выбрал человек:

```rust
    fn table_rows(
        &self,
        _window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(async move {
            let mut items = self.items.lock().unwrap().clone();
            // The order the user chose by the title of a column; the plugin sorts, the core shows.
            if let Some(TableSort { by, descending }) = sort {
                match by.as_str() {
                    "line" => items.sort_by_key(|item| (item.line, item.file.clone())),
                    _ => items.sort_by_key(|item| (item.file.clone(), item.line)),
                }
                if descending {
                    items.reverse();
                }
            }
            let total = items.len() as u32;
            let page = items.into_iter().skip(first as usize).take(count as usize);
            let rows = page.map(|item| TableRow {
                cells: vec![
                    TableCell::Check(item.done),
                    TableCell::Label(Label::Data(item.file)),
                    TableCell::Number(f64::from(item.line)),
                    TableCell::Label(Label::Data(item.text)),
                ],
                id: item.id,
            });
            Ok(TablePage {
                total,
                first,
                rows: rows.collect(),
            })
        })
    }
```

Флажок в ячейке, у узла дерева (`tree-node.check`) и у строки списка (`list-item.check`) человек ставит сразу, плагин узнаёт событием `checked`:

```rust
    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // The core has checked the box already; the plugin keeps what it means.
            if let ToolWindowEvent::Checked(change) = event {
                let mut items = self.items.lock().unwrap();
                let item = items.iter_mut().find(|item| item.id == change.element);
                if let Some(item) = item {
                    item.done = change.checked;
                }
            }
            Ok(())
        })
    }
```

Поле формы — текст, число, флажок или выбор; `error` поля — почему плагин не принял значение (плагин отдаёт его в следующем ответе `form` после `refresh`):

```rust
                    field(
                        "limit",
                        "todo.filter.limit",
                        FieldKind::Number(NumberField {
                            value: Some(200.0),
                            min: Some(1.0),
                            max: Some(10_000.0),
                            integer: true,
                        }),
                    ),
                    field("done", "todo.filter.done", FieldKind::Check(false)),
```

Подпись строки дерева и списка, ячейки, пункта выбора и варианта поля — общий `texts.label` (0.4, вопрос 31 `0050`): текст ресурсов плагина (`Label::Message`), который ядро показывает на языке интерфейса, или данные (`Label::Data`). `TreeNode::new` и `ListItem::new` принимают и строку, и `Message`. Сторону ядра таблицы и формы сделал шаг 7 этапа 4 (`docs/decisions/0074`). `select` строки таблицы выделяет её сразу, если её страница у ядра, иначе — когда страница придёт: где строка с этим id, ядро не знает, пока не получит её страницу.

## Хранилище, буфер обмена, секреты, «есть что терять»

`storage` — данные плагина между запусками (PL-13): одно хранилище на плагин везде (`Store::Global`) и одно на проект (`Store::Project`); у каждого плагина свои, разрешение не нужно, встроенным тоже (режим диффа, вопрос 25 `0050`). `get`, `keys`, `set` — из памяти; файл ядро пишет целиком позже, вместе с другими изменениями; `flush` ждёт диск. Ключ 1–256 байт без управляющих символов (`storage.invalid-key`), значение до 1 МиБ, хранилище до 8 МиБ (`storage.too-big`). Значение — текст: JSON плагин пишет текстом.

```rust
                APPLY => {
                    // The core checked the fields: the pattern is there, the limit is a whole number.
                    let pattern = text(&args, "pattern").unwrap_or_default();
                    let store = &self.host.storage;
                    store.set(Store::Project, "pattern".into(), Some(pattern))?;
                    self.host.tool_windows.refresh(LIST.into(), None)
                }
```

Как ядро держит хранилище (шаг 6, `docs/decisions/0073`): файлы — в каталоге данных приложения (`plugin-data/<id>/global.toml` и `…/projects/<хеш корня>.toml`), не в папке плагина и не в проекте. Хранилище читается задачей ядра, когда плагин получает свои службы (при регистрации); до конца чтения `get` и `keys` отвечают `storage.not-read`, а не «нет значения», `set` принимается и перекрывает то, что было на диске, `flush` ждёт чтения. Встроенный плагин, которому значение нужно сразу на старте, ждёт `flush`; хост сторонних плагинов ждёт чтения перед пробуждением. Перемены пишутся вместе через полсекунды, сразу — по `flush`, при снятии плагина и при выходе; запись под замком файла кладёт свои перемены поверх того, что записал другой процесс. Файл, который не читается, — `storage.unreadable` (ядро его не перезаписывает), отказ записи — `storage.unwritable`: перемены остаются в памяти и уходят со следующей записью.

Службы, которые принадлежат плагину, — `storage`, `secrets`, `leaving`, и `terminals` (окружение по уровню доверия) — знают, кто зовёт: хост плагина делает для его идентификатора `Registry::host_of` (`core::OwnServices`). Встроенный плагин получает такой хост при создании (`register_builtin_plugins`, `register_views` — по имени), сторонний — от хоста плагинов. У общего хоста проекта на их месте `NoCaller`: вызов говорит, что хост ничей.

`clipboard` — текст буфера обмена системы: `read-text` и `write-text` (до 4 МиБ, `clipboard.too-big`; текст на буфере больше предела — та же ошибка при чтении); разрешение `clipboard` с `read` или `write`. Ядро передаёт вызов задаче главного потока и отвечает плагину у `await`; окно проекта закрыто — `clipboard.unavailable`.

```rust
                COPY => {
                    // The selected row, when the command runs in the window.
                    let Some(row) = text(&args, "element") else {
                        return Ok(());
                    };
                    let line = self.text_of(&row).unwrap_or_default();
                    self.host.clipboard.write_text(line).await
```

`secrets` — свои секреты плагина в связке ключей системы: `get`, `set` (до 16 КиБ, `secrets.too-big`), `delete`; имя 1–128 байт без управляющих символов (`secrets.invalid-name`); разрешение `secrets`. Никогда не в файлах плагина, настроек и проекта и не в записи вызовов (AG-10). Система может спросить человека — вызов может идти секунды, ядро ждёт не больше 120 с (`secrets.timeout`). Служба в связке — `WebCyclone plugin <id>`, учётная запись — имя секрета. Связка отказала — `secrets.no-access` (заперта, человек не разрешил) или `secrets.failed`; сборка без связки (Linux, Windows, сборка тестов) — `secrets.unsupported`. `leaving.mark` — плагину есть что терять, если проект закроют или приложение выйдет сейчас (вопрос 51 `0050`): ядро спросит человека одним вопросом со всеми отметками и не позовёт ни одного плагина (AR-4). Одна отметка на плагин, следующий вызов её заменяет, `None` снимает; кончается вместе с плагином; текст — из ресурсов плагина (`strings.missing-text`). Вопрос показывает «имя плагина: текст» под несохранёнными документами («This is stopped too:»), а без документов спрашивает о них одних, с Cancel под Return. Встроенный `terminal` держит отметку, пока во вкладке программа на переднем плане. Процесс, который нельзя оборвать, — по-прежнему `processes.finish-before-leaving`.

```rust
    async fn sync(&self) -> Result<(), ApiError> {
        // While it runs, closing the project would lose it: the core asks the user first.
        self.host
            .leaving
            .mark(Some(Message::new("todo.leaving.sync")))?;
        let token = self.host.secrets.get("token".into()).await;
        self.host.leaving.mark(None)?;
        let _token = token?;
        Ok(())
    }
```

## Подтверждение: `confirmation`, `dialogs.confirm`

Вопрос «сделать ли необратимое» (вопросы 41 и 59 `0050`: удаление stash, остановка записи). Как у ввода строки, ответ — команда: человек думает дольше любого предела вызова. Кнопка действия нарисована как опасная, Return и Escape нажимают Cancel; ядро пишет имя стороннего плагина в диалоге («Asked by the plugin …»), как и в его списке выбора и запросе текста. Новое подтверждение закрывает прежнее; вклад сняли, пока вопрос открыт, — кнопка ничего не запускает. Встроенный `git` спрашивает так перед удалением stash, Stop и Abort. Команда — своя команда плагина (`dialogs.invalid-confirmation`), она получает `arguments` вызова; `%{имя}` в тексте заменяют `texts`.

```rust
        Confirmation {
            id: QUESTION.into(),
            title_key: "todo.forget.title".into(),
            text_key: "todo.forget.text".into(),
            confirm_key: "todo.forget.confirm".into(),
            command: FORGET_DONE.into(),
        }
        .into(),
```

```rust
                FORGET => {
                    let done = self
                        .items
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|item| item.done)
                        .count();
                    let texts = vec![MessageArgument {
                        name: "count".into(),
                        value: done.to_string(),
                    }];
                    // Returns at once; the button runs `acme.todo.forget-done`.
                    self.host
                        .dialogs
                        .confirm(QUESTION.into(), texts, Vec::new())
                }
```

## Элемент строки состояния до пробуждения: `status-item.initial`

Сторонний плагин не просыпается при старте (PL-3), поэтому элемент, который нужен сразу, показывает `initial` — данные манифеста, кода для него нет; нажатие запускает его команду и будит плагин. Первый `update` заменяет его.

```rust
        StatusItem {
            id: COUNT.into(),
            side: Side::Right,
            order: 5,
            // Shown before the plugin is woken: data of the manifest, no code runs for it.
            initial: Some(Status {
                text: Message::new("todo.status.idle"),
                tooltip: None,
                level: StatusLevel::Normal,
                command: Some(TOGGLE.into()),
                icon: None,
            }),
        }
        .into(),
```

## Языки и языковые серверы (PL-11)

Вклад `language` — язык, которого нет среди встроенных: имя (одно слово, не встроенное и не чужое — `languages.taken`), расширения и имена файлов (не встроенного языка и не чужие — тоже `languages.taken`), комментарий строки и блока, скобки, пары автозакрытия, необязательная грамматика tree-sitter: модуль WASM и запросы `.scm` в папке плагина (`languages.invalid-grammar`). Грамматику исполняет хост плагинов в WASM с пределами плагина, редактор получает диапазоны данными (шаг 9). Язык файла по имени — `documents.language-of(путь)` и `Registry::language_of`: сначала встроенные, потом языки плагинов, иначе `plaintext`; встроенному плагину больше не нужна своя копия таблицы. Слушатели, поставщики и серверы называют известные языки: встроенные или вклады `language`, в реестре или в том же манифесте (`languages.unknown`). В редакторе (шаг 9, `docs/decisions/0077`) документ получает язык плагина по имени файла, Comment with Line Comment и Block Comment пишут комментарии вклада, скобки и пары автозакрытия — тоже его; документ, открытый до регистрации плагина, получает язык при регистрации и теряет при снятии — слушатели слышат это как закрытие в прежнем языке и открытие в новом, с новой версией. Грамматика (шаг 9, часть вторая, `docs/decisions/0080`): `grammar.module` — модуль WASM, который автор собирает из своей грамматики tree-sitter (папка с Rust-привязкой, которую делает `tree-sitter init`, или пакет crates.io) скриптом SDK `plugin-sdk/build-grammar.sh` (нужны wasi-sdk и цель `wasm32-wasip1`); `grammar.highlights` и `grammar.folds` — запросы `.scm` с захватами `@keyword`, `@string`…, их предикаты (`#match?`, `#eq?`, `#any-of?` и отрицания) исполняются в модуле. Хост исполняет модуль без системы (только stdin и stdout, всё прочее — ловушка) с пределами времени запроса (2 с), памяти (256 МиБ) и стека; экземпляр — на открытый документ, на своём потоке; ввод грамматику не ждёт. Цвета — имена захватов, их красит тема, как у встроенных грамматик; неизвестное имя — без цвета. Файлы грамматики проверяет читатель `plugin.toml` (`languages.invalid-grammar` на строке вклада); новая версия файлов грамматики — плагин регистрируется снова, документы получают новую версию. Замороженный плагин красит грамматикой своего снимка: заморозка кладёт её файлы в `frozen/`. Ошибки грамматики — `grammar.*` (`too-slow`, `too-big`, `too-deep`, `invalid-module`, `imports`, `invalid-query` с местом в запросе, `unreadable`, `failed`): документ остаётся без цвета, пользователю — сообщение.

```rust
        Language {
            id: "toml".into(),
            name_key: "toml.language".into(),
            extensions: vec!["toml".into()],
            file_names: vec!["Cargo.lock".into()],
            comment: Some("#".into()),
            block_comment: None,
            brackets: vec![pair("[", "]"), pair("{", "}")],
            auto_closing: vec![pair("\"", "\""), pair("[", "]")],
            // In the folder of the plugin, built by the SDK; the host runs it in WASM.
            grammar: Some(Grammar {
                module: "grammar/toml.wasm".into(),
                highlights: "grammar/highlights.scm".into(),
                folds: Some("grammar/folds.scm".into()),
            }),
        }
        .into(),
```

Вклад `language-server` — сервер LSP, которого запускает встроенный клиент ядра (шаг 9): кода плагина в нём нет. Программа — команда системы (имя из `PATH` или абсолютный путь), папки плагина или проекта (только в доверенном проекте, SEC-2), либо закреплённая загрузка: адрес `https`, sha512, файл в загруженном и, если надо, программа, которая его исполняет (`runner`, например `node`; `language-servers.invalid-server`, `.invalid-program`). `initialization` и `settings` — JSON текстом (в WIT нет JSON; разбирает клиент). Серверу нужно разрешение `processes` с его программой (и `runner`), загрузке — `network` с узлом адреса; плагин без кода может просить их. Приложение делает на каждый такой вклад клиента — встроенный плагин `lsp-<id вклада с дефисами>` со своими идентификаторами, строкой состояния и командами Restart/Download Language Server: <имя>; сервер запускается при первом документе его языков, получает `initialization` и `settings` и ответ на `workspace/configuration` из них, присылает диагностику сам (по запросу — если объявил `diagnosticProvider`), спрашивается только о том, что объявил в `initialize`; сниппеты вставляются текстом; после падения перезапускается с растущей паузой, после пяти падений подряд стоит до команды; программа проекта в недоверенном проекте не запускается; уходит с вкладом (`docs/decisions/0077`):

```rust
        LanguageServer {
            id: "acme.toml.taplo".into(),
            title_key: "toml.server".into(),
            languages: vec!["toml".into()],
            program: ServerProgram::Command(ServerCommand {
                program: "taplo".into(),
                place: ProgramPlace::System,
                arguments: vec!["lsp".into(), "stdio".into()],
            }),
            initialization: None,
            // JSON, as text: the contract has no JSON.
            settings: Some(r#"{"evenBetterToml": {"formatter": {"alignEntries": true}}}"#.into()),
            features: vec![Feature::Completion, Feature::Hover, Feature::Formatting],
            completion_triggers: vec![".".into()],
            signature_triggers: Vec::new(),
        }
        .into(),
```

```rust
            // The server is a program of the system: the person allows it.
            permissions: Some(Permissions {
                processes: vec!["taplo".into()],
                ..Permissions::default()
            }),
```

## Диагностика, исправления и декорации стороннего плагина (PL-8)

Сторонний плагин публикует диагностику любого файла и даёт её быстрые исправления: языковой поставщик открыт ему без возможностей или только с `code-actions`, пустой `languages` — все языки. Ядро спрашивает о действиях всех поставщиков с `code-actions` сразу и показывает один список: предпочтительные, исправления, рефакторинги, импорты, прочее; правку действия спрашивает у его поставщика и применяет одной транзакцией и одним шагом отмены (PL-7). Поставщик, который не ответил через полсекунды после того, как другой дал действия, отменяется (`core::ACTIONS_PATIENCE`, `docs/decisions/0075`). Декорации — вклад `decoration-source` и `decorations.set(источник, путь, версия, список)`: как `diagnostics.publish`, последняя версия главнее, не больше 10 000 на файл, снят вклад — сняты и декорации. Виды: подчёркивание (прямое или волнистое), зачёркивание, приглушение, цвет и фон диапазона, значок на поле с подсказкой и командой, отметка на полосе прокрутки; цвет — роль темы (`themes.color-role`), не RGB: контраст в обеих темах держит ядро. Текст после конца строки и между строк в 0.4 нет (`0069`, вопрос 9). Рисует ядро (`docs/decisions/0075`): правки текста сдвигают декорации до следующей публикации, а публикация для версии, которую пользователь уже перепечатал, сдвигается по правкам с неё; несколько источников на одном месте — позже зарегистрированный рисуется поверх, значок строки — первого источника; колонка значков на поле есть, пока зарегистрирован хоть один источник.

```rust
        // Open to a third-party plugin with quick fixes only; no languages: all of them.
        LanguageProvider {
            id: CHECKS.into(),
            languages: Vec::new(),
            features: vec![Feature::CodeActions],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DecorationSource { id: MARKS.into() }.into(),
```

```rust
    fn check(&self, path: &str) -> Result<(), ApiError> {
        let Some(text) = self.host.documents.text(path.into()) else {
            return Ok(());
        };
        let found: Vec<Range> = text
            .text
            .match_indices("console.log")
            .map(|(offset, call)| {
                let start = positions::position(&text.text, offset);
                Range::new(start, positions::position(&text.text, offset + call.len()))
            })
            .collect();
        let diagnostics = found.iter().map(|range| Diagnostic {
            range: *range,
            severity: Severity::Warning,
            message: "console.log stays in the code".into(),
            code: Some("no-console".into()),
            source: Some("acme".into()),
            tags: Vec::new(),
            related: Vec::new(),
        });
        let version = Some(text.version);
        let diagnostics = diagnostics.collect();
        self.host
            .diagnostics
            .publish(CHECKS.into(), path.into(), version, diagnostics)?;
        let marks = found.into_iter().map(|range| Decoration {
            range,
            kind: DecorationKind::Underline(Underline {
                wavy: false,
                color: ColorRole::Warning,
            }),
        });
        let marks = marks.collect();
        self.host
            .decorations
            .set(MARKS.into(), path.into(), version, marks)
    }
```

```rust
    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        _kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            let Some(text) = self.host.documents.text(document.path) else {
                return Ok(Vec::new());
            };
            let lines = text.text.lines().enumerate();
            let calls = lines.filter(|(_, line)| line.contains("console.log"));
            let calls = calls.map(|(line, _)| line as u32);
            let actions = calls
                .filter(|line| (range.start.line..=range.end.line).contains(line))
                .map(|line| CodeAction {
                    title: "Remove console.log".into(),
                    kind: CodeActionKind::QuickFix,
                    preferred: true,
                    data: line.to_string(),
                });
            Ok(actions.collect())
        })
    }
```

## Событие смены выделения (PL-6)

Слушатель документов с `selections: true` получает `document-event.selection-changed(active-editor)`, когда каретка или выделение активного редактора сдвинулись или фокус перешёл в другой редактор. Пока плагин занят прежним событием, такие события склеиваются до последнего. Остальные слушатели их не получают. Шлёт событие редактор — шаг 8; `MemoryDocuments::select` в тестах шлёт уже сейчас.

```rust
                DocumentEvent::SelectionChanged(editor) => {
                    let caret = Message::new("no-console.caret")
                        .with("line", (editor.caret.line + 1).to_string())
                        .with("column", (editor.caret.character + 1).to_string());
                    let status = Status {
                        text: caret,
                        tooltip: None,
                        level: StatusLevel::Normal,
                        command: None,
                        icon: None,
                    };
                    self.host.status_bar.update(CARET.into(), Some(status))
                }
```

## Плагины проекта: `plugins` (только встроенным, PL-18)

Служба окна Plugins и API управления этапа 5: что за плагины в проекте, где каждый в своей жизни, что ему выдано и сколько стоят его вызовы, и что с ним делает человек. Сторонний плагин её не получает: правило каждой функции — `BuiltInOnly`, объявлений в SDK нет. Реализует приложение поверх хоста плагинов (`app::plugins_service`, `docs/decisions/0081`): ядро от хоста не зависит (AR-1), встроенный плагин знает только контракт (AR-3).

- `all()` — из памяти: встроенные плагины сборки (части ядра `ui`, `editor`, `navigation`, `app` и служебный плагин хоста — не плагины для человека и не перечисляются), затем сторонние. `plugin-summary`: идентификатор, имя на языке интерфейса, версия, `origin` (`built-in`, `global`, `project`), `state` (`found`, `sleeping` — зарегистрирован, код не исполнялся, `running`, `waits-for-permissions`, `failed(api-error)`, `disabled`, `safe-mode`, `untrusted-project`), `frozen`, `draft-differs`, папка, `owner` (клиент языкового сервера, описанного плагином, называет этот плагин), `problems`, строки разрешений словами вопроса человеку (`granted`, `new`, `dangerous`), `asking`, учёт (`calls`, `errors`, время всех вызовов и худшего в микросекундах, память экземпляра, перезагрузки, последняя ошибка, время кода), `port` (ниже).
- `console(plugin, count)` — последние строки `console` экземпляра стороннего плагина.
- `changed(after)` — метка растёт, когда плагин пришёл или ушёл, изменилось его состояние, разрешения или проблемы, кончился вызов какого-нибудь плагина (учёт). Окно ждёт её, сравнивает `all()` с показанным и просит ядро показать строки снова; между двумя взглядами ждёт полсекунды: учёт меняется с каждым вызовом.
- `reload`, `set-enabled`, `freeze`, `unfreeze`, `show-folder` — что делает человек; встроенному плагину — `plugin.built-in`, выключенному, в `--safe-mode` и в недоверенном проекте Reload — `plugin.not-now`. Выключенный плагин помнится в каталоге данных вместе с ответами о разрешениях (`disabled = true` у записи плагина в `plugin-permissions.toml`), а не в каталоге настроек, который на этапе 5 станет репозиторием агента. Show Plugin Folder показывает папку в Finder через GPUI (`App::reveal_path`) и ничего не запускает.
- `start-recording(plugin)`, `stop-recording(plugin)` и поле `recording` у `plugin-summary` (этап 5, шаг 7, `docs/decisions/0095`) — запись вызовов стороннего плагина в проекте: имя записи из времени; остановка отвечает абсолютным путём файла. Команды Find Action встроенного плагина — **Record Plugin Calls** (`plugins.record`) и **Stop Recording Plugin Calls** (`plugins.stop-recording`), обе «только человек» (`core::PERSON_ONLY_COMMANDS`).
- `agent-session(agent, program, arguments)` (шаг 5а, `docs/decisions/0112`) — команда, которой встроенный плагин `agent` запускает Claude Code во вкладке терминала (`terminals.run`): ядро заново пишет в каталог данных папку плагина сессии Claude Code (скилл `webcyclone:plugins`, страницы для агента этой сборки, мост MCP этого процесса и проекта, команда `webcyclone`) и отвечает `process-command`: `program` как дан, в аргументах `--allowedTools` с правилами только для инструментов WebCyclone, `--plugin-dir` с папкой, затем `arguments` человека; `PATH` с `bin/` папки первым и `WEBCYCLONE_AGENT`. Отказы: API управления не работает — `agent.control-api-off`, `--safe-mode` — `control.safe-mode`, диск не дал записать — `agent.session-not-written`. Команда **Agent: Start Claude Code** (`agent.start-claude-code`) — «только человек».

- Поле `busiest-code-microseconds` у `plugin-account` (этап 6, шаг 4б, `docs/decisions/0129`): из `code-microseconds` — самые занятые десять секунд с регистрации в проекте, мера, которую служба приложения сравнивает с порогом `plugins.port-threshold` для `suggested`; у встроенного плагина его нет.
- Поле `port` у `plugin-summary` и `code-microseconds` у `plugin-account` (этап 6, шаг 2, `docs/decisions/0125`): что стало с версией плагина на Rust — `port-state`: `none` (папки `rust/` нет; так же у встроенного плагина и у того, чью папку не читают), `suggested` (переноса нет, а за какие-то десять секунд его код исполнялся не меньше порога настройки `plugins.port-threshold`, 500 мс по умолчанию; даёт служба приложения, шаг 8, `docs/decisions/0128`), `project` (`rust/` есть, Rust-версия не работает, работает TypeScript), `active`, `stale(api-error)` (проверена против того, чем плагин уже не является), `fell-back(api-error)` (упала в работе, работает TypeScript, причина — ошибка вызова); и время, которое экземпляры стороннего плагина исполнялись (код, перевод значений на границе, службы, отвечающие сразу), без ожидания служб — мера порога AG-17; у встроенного плагина его нет. Хост сейчас даёт только `none` и `project` (по папке `rust/`, не ссылке); `suggested` даёт служба `plugins` приложения; `active`, `stale`, `fell-back` — шагов 6 и 7.

## Запись вызовов плагина (AG-9, AG-10)

Хост записывает вызовы стороннего плагина на границе контракта — в сгенерированной пересылке (`crates/plugin_host/src/generated.rs`), той же, что проверяет разрешения: что ядро дало плагину, что он ответил, какие службы позвал, с их ответами, отказ проверки тоже. Запись — тест плагина: шаг 8 этапа 5 воспроизводит её. Включают человек (Find Action, окно Plugins) и агент (`recording.start`); включение перезагружает плагин, и запись начинается с нового экземпляра. Файл — `recordings/<имя>.json` папки плагина, пишется по выключении; та же запись не перезаписывается.

Вход ставится в запись, когда код вызова начался — движок спросил, можно ли исполнять код этого вызова, и можно (`docs/decisions/0101`): порядок входов — порядок, в котором исполнялся код плагина. Вызов, который ядро бросило до начала его кода (событие, ждавшее дольше своего предела, пока плагин считал; команда сверх предела команд в полёте), в записи не стоит — плагин его не видел, и воспроизведение его не исполняет.

Формат `webcyclone-recording/1`: заголовок (`format`, `api` — версия контракта, `plugin`, `version`, `name`, `project` — имя каталога проекта, `ended`, `granted` — выданное строками `core::Permission`, `seed` — байты `wasi:random` экземпляра) и `calls` — входы по порядку. Вход: `call` — функция обработчика или `activate` (что сделал верхний уровень модуля) и `reload` (новый экземпляр того же кода; с `after` — после ловушки или предела прежнего), `during` — необязательное: вызовы того же экземпляра, бывшие в полёте, когда вход начался, и номер вызова службы, которого каждый ждал (`[[2, 0]]`), `args`, `time` — показания часов WASI этим вызовом, `host` — вызовы служб по одному на строку (`fn`, `args`, `answer`, `concurrent`, `late`), `answer`. Значения — как в `webcyclone.d.ts`. Пути — `$PROJECT`, `$PLUGIN`, `$DATA`, `~`.

Воспроизведение (тесты плагина, шаг 8 этапа 5, `docs/decisions/0098`; метод `plugins.test`, команда **Run Plugin Tests**): новый экземпляр плагина на отдельном хосте получает записанные входы по порядку, вход с `during` начинается там, где ждали вызовы в полёте; на каждый вызов службы отвечает запись — до проверки разрешений и службы, ни то ни другое не исполняется; часы и случайные байты — записанные. Вызова нет в записи — пустое значение или ошибка `replay.not-recorded`. Расхождения: `other-answer`, `other-arguments`, `extra-call`, `missing-call`, `out-of-order`, `not-comparable` (плагин получил метку вместо удержанного значения — не валит тест; подставьте значение на место метки, чтобы проверить), `stopped` (новый предел, ловушка, нехватка памяти, плагин не загрузился, срок). Место — `recordings/<имя>.json:<строка>: calls[n] …, host[m] …`. Запись — недоверенный файл: другой версии, повреждённая, больше 8 МиБ, ссылка — отказ до исполнения.

Что в запись не попадает (классы функций — `crates/plugin_api/recording-classes.txt`, данные рядом с WIT; новая функция без класса не собирается):

| Что | Вместо |
| --- | --- |
| Секреты плагина (`secrets.get`, `secrets.set`) | `⟨secret N⟩` везде, куда значение ушло: уведомление, хранилище, путь, ошибка, байты |
| Буфер обмена (`clipboard.*`) | `⟨clipboard N⟩` — так же |
| Секреты и буфер обмена, которые получил или отдал любой другой плагин процесса, пока идёт хоть одна запись, — если значение дошло до записываемого (аргумент его команды, текст документа) | `⟨secret N⟩`, `⟨clipboard N⟩` — так же; значения держатся только в памяти и только пока идёт запись |
| Что человек ввёл в окно плагина: аргумент `text` команды `text-prompt`, текстовые и числовые поля формы | `⟨typed N⟩` — так же |
| Содержимое файла вне проекта — по настоящему пути: ссылка в проекте, ведущая наружу (на файл или каталог, в том числе сделанная после начала записи), — вне проекта; файл, настоящий путь которого хост не знает, — тоже | `⟨outside N: L characters, hmac H⟩` — длина и HMAC-SHA-256 с ключом установки (`recording.key` в каталоге данных); каждая строка от 8 знаков — `⟨outside N, line K⟩` |
| Текст длиннее 256 КиБ | `⟨text N: L characters, hmac H⟩` |

Удержанное значение от 4 знаков заменяется везде, где оно есть в тексте записи; от 2 до 3 знаков — там, где оно отдельное слово (между знаками, которые не буквы и не цифры: `PIN 123.`); в 1 знак — там, где оно весь текст. Метка — то, что поставила сама запись: текст плагина вида `⟨…⟩` с секретом внутри заменяется, как любой другой.

Запись больше 4 МиБ кончается сама и сохраняется; смена кода плагина (правка, заморозка) и смена выданных разрешений тоже кончают её. Запись, которая идёт, когда приложение завершается (Quit, выход по системе, `SIGTERM`), кончается и сохраняется: выход ждёт её файла не дольше 30 с. Файл записи появляется целиком или не появляется вовсе. **Не ловится** то, что плагин сделал из значения сам: часть секрета, его длина, другой регистр, обратный порядок, значение, разрезанное на куски; короткое значение внутри слова (`v123x`); копия секрета, которую плагин сохранил до начала записи (запись не видела, откуда она); секрет или буфер обмена, который другой плагин получил до начала записи. Не кладите производное от секрета в уведомления, хранилище и ответы.

Запись не даёт плагину и агенту ничего сверх выданного плагину: в ней то, что плагин прочёл по своему разрешению, — текст файлов проекта среди прочего, — и агент, который читает папку плагина, читает и это. Человек видит это в уведомлении, пока запись идёт.

## Ошибки: место в исходнике и коды (AG-6)

`api-error.source` — где в файлах стороннего плагина случилась ошибка: путь от папки плагина и позиция (`text.position`: строка и столбец UTF-16 с нуля). IDE открывает это место и показывает его в Problems; `Display` пишет его, как читает человек, с единицы: `plugin.exception: plugin acme.hello: src/main.ts:12:54: …`. `ApiError::new(код, место, что, ожидалось, как исправить)` — без места в исходнике, `.at(SourcePlace::new(путь, позиция))` — с ним. У ошибок встроенных плагинов места в исходнике нет.

Коды, которые дают ядро и хост (`core::ErrorCode`; полный список кодов — там же):

| Код | Кто даёт, когда |
| --- | --- |
| `manifest.syntax`, `.unknown-key`, `.missing-key`, `.wrong-type`, `.unknown-value`, `.too-big` (больше 1 МиБ), `.not-utf8`, `.invalid-locale` | Читатель `plugin.toml` и `strings/*.toml` (шаг 4), с местом в файле |
| `manifest.invalid-path`, `.invalid-activation`, `.unsupported-implementation`, `.main-without-implementation`, `.activation-without-implementation`, `.missing-main`, `.built-in-fields` | Реестр (готово) и читатель |
| `plugin.short-id`, `.reserved-id` | Реестр (готово) |
| `plugin.folder-mismatch` (имя папки — не идентификатор), `.duplicate` (тот же идентификатор глобально и в проекте), `.untrusted-project`, `.safe-mode` | Поиск плагинов (шаг 4) |
| `typescript.syntax`, `plugin.unsupported-syntax`, `.npm-import`, `.missing-file`, `.outside`, `.not-text`, `.too-big`, `.too-deep`, `.too-slow`, `.unreadable-file`, `.converter-failed` | Преобразователь TypeScript в WASM (`crates/plugin_typescript`, `plugin_typescript::Code`, `docs/decisions/0072`), с местом в исходнике (`source` заполняет `Problem::api_error`); все ошибки всех файлов разом |
| `plugin.exception` | Исключение обработчика; место — верхний кадр стека в коде плагина (шаг 3), у замороженного — в снимке `frozen/`. Брошенный текст или число места не имеют: совет — бросать `Error` или `ApiError` |
| `call.timeout` | Код плагина прерван по пределу своего вызова; место — где QuickJS последний раз отметил позицию в коде (строка цикла или оператор перед ним), совет — по виду обработчика: событию 50 мс, команде 5 с, вопросу — ответ из готового (проверка Б, находка 14) |
| `plugin.out-of-memory` | Плагин взял всю свою память; место — верхний кадр стека, когда QuickJS его дал |
| `plugin.unhandled-rejection` | Промис отклонён, и его никто не ждал (нет `await` и `catch`): вызов кончается этой ошибкой с местом, в журнале плагина — строка `Uncaught (in promise)` со стеком. Служба, которую вызов позвал без `await`, ответа не получит — её задача кончается с вызовом: в журнале — строка «the call ended before a service it called at <место> answered» (проверка Б, находка 13) |
| `plugin.reads-no-files` | Слушатель документов, слушатель файлов проекта (`file-changes = true`) или языковой поставщик у плагина, который не просит читать ни одного файла (`[permissions] files.read`): ядро говорит плагину только о файлах, которые он может читать, так что такой вклад не услышит ничего. Проблема у строки вклада в `plugin.toml`, один раз сообщением (проверка Б, находка 11) |
| `plugin.too-slow` | События плагина пять раз подряд кончились по пределу события: он не успевает за правками, его показ отстаёт. Проблема в окне Plugins, один раз сообщением; уходит, когда события снова укладываются (проверка Б, находка 10) |
| `plugin.frozen-mismatch` (снимок не сходится со своим отпечатком или `frozen.toml`), `.frozen-unsupported` (формат или версия API, которых сборка не понимает), `.already-frozen`, `.not-frozen`, `.not-found`, `.freeze-failed` (папку не записать, `frozen/` без `frozen.toml`, плагин не зарегистрирован) | Заморозка (шаг 10, `docs/decisions/0079`) |
| `plugin.not-now` (Reload выключенного, в `--safe-mode`, в недоверенном проекте), `.built-in` (действие окна Plugins над встроенным) | Служба `plugins` (шаг 11, `docs/decisions/0081`) |
| `plugin.missing-handler` | Реестр — у встроенного; у стороннего — вызов обработчика, которого нет в его коде (шаг 3) |
| `permissions.invalid-path`, `.invalid-host`, `.invalid-program`, `.invalid-command` | Реестр (готово): разрешение записано не в своей форме |
| `permissions.not-granted`, `.foreign-contribution`, `.foreign-setting`, `.unknown-file` | Проверка вызова (шаг 5, `docs/decisions/0078`): `place` называет плагин, функцию и то, что назвал вызов; `expected` — нужное разрешение; `fix` — строка `plugin.toml`, которая его просит, или «человек ещё не разрешил», если она уже есть |
| `permissions.unreadable` | Файл ответов человека не читается или не тот, что пишет WebCyclone: ничего не выдано, файл не перезаписывается (шаг 5) |
| `call.too-big` | Ответ стороннего плагина больше 16 МиБ (шаг 3) |
| `contribution.foreign-command`, `keymap.taken`, `keymap.too-many`, `plugin.invalid-name`, `manifest.not-a-file` | Реестр и читатель `plugin.toml`: кнопка с чужой командой, занятые или печатающие клавиши и сочетаний сверх 200 (не ошибка регистрации — проблема плагина, сочетание не регистрируется), имя, которое ядро не покажет, ссылка или устройство вместо файла (`docs/decisions/0084`, `0087`) |
| `commands.confirmation-only`, `call.too-many`, `dialogs.not-asked`, `diagnostics.too-many`, `decorations.too-many`, `processes.forbidden-environment`, `processes.outside-project` | Вызовы и службы (`docs/decisions/0084`, `0087`): ответ подтверждения не из вопроса, команд слишком много (ждут или в полёте) или слишком глубоко, диалог или перевод фокуса (окно, `editor.open-file`) без человека, диагностики или декораций сверх предела, окружение и каталог программы |
| `storage.invalid-key`, `.too-big`, `clipboard.too-big`, `secrets.invalid-name`, `.too-big` | Службы (шаг 6) |
| `storage.not-read`, `.unreadable`, `.unwritable`, `clipboard.unavailable`, `secrets.unsupported`, `.no-access`, `.failed`, `.timeout` | Службы (шаг 6, `0073`) |
| `paths.data-not-moved` | Переезд данных старой сборки на macOS в свой каталог (шаг 6, `0073`) |
| `dialogs.invalid-confirmation`, `tool-windows.invalid-table`, `languages.taken`, `.invalid-language`, `.invalid-grammar`, `language-servers.invalid-server`, `.invalid-program` | Реестр (готово) |
| `tool-windows.invalid-form`; `tool-windows.invalid-table` у страницы строк | Ядро, получив форму или страницу (готово, шаг 7) |
| `host.not-connected` | Служба, чья сторона ядра ещё не готова (таблица ниже) |

## Обработчики стороннего плагина необязательны

Мир экспортирует все обработчики. Встроенный плагин даёт те, что нужны его вкладам (`Handlers`), — реестр отвергает вклад без обработчика. Сторонний плагин — экземпляр модуля-движка ядра, а движок экспортирует все обработчики своей версии; код плагина отдаёт объект только с нужными методами (`export default { … } satisfies Plugin`). Вызов метода, которого в коде нет, кончается `plugin.missing-handler` с местом; хост сверяет методы с вкладами при загрузке: расхождение — ошибка `plugin.missing-handler` у строки вклада в `plugin.toml`, уведомлением и в состоянии плагина для окна Plugins (шаг 4, `docs/decisions/0076`); плагин работает с тем, что есть. Поэтому новый обработчик или метод в следующей версии не ломает плагин, который его не использует: форма мира для этого не меняется (`docs/decisions/0070`).

## Кто что реализует

Плагин вызывает службы из обработчиков, приложение собирает их в `crates/app/src/application.rs`: `CoreServices::new` и строки `Host`. Станция, которая приносит настоящую службу, меняет там одну строку `NotConnected`; в тестах `NotConnected` остаётся для служб, которых тест не трогает.

| Служба 0.1 | Реализация | Что важно плагину |
| --- | --- | --- |
| `commands` | `webcyclone_ui::commands::CommandRunner` | `execute` не ждёт команду и условие не проверяет; ошибку запуска возвращает, ошибку самой команды показывает пользователю |
| `settings` | `webcyclone_core::SettingsStore` | `get` из памяти |
| `tool_windows` | `webcyclone_ui::tool_windows` | `refresh` и `toggle` возвращаются сразу, окно выполняет их в главном потоке |
| `project` | `webcyclone_core::LocalProject` | Каталог читается в фоне; пути по правилам `project.wit` |

| Служба 0.2 (`Host`) | Настоящая реализация | Кто делал (шаги этапа 2) | До тех пор |
| --- | --- | --- | --- |
| `documents` | `core::documents::DocumentService`, редакторы — `crates/editor` (`docs/decisions/0024`) | Готово (шаг 3) | — |
| `processes` | `core::SystemProcesses` | Готово, шаг 6 (`docs/decisions/0025`) | — |
| `downloads` | `core::NetworkDownloads` с `core::Curl` | Готово, шаг 6 | — |
| `diagnostics` | `core::DiagnosticsStore` | Готово; читают шаги 7 (редактор, Problems) | — |
| `search` | `core::SearchResults` | Готово; спрашивает шаг 8 | — |
| `status-bar` | `core::StatusItems` | Готово; рисует шаг 10 | — |
| `notifications` | `core::NotificationStore` | Готово; рисует шаг 10 | — |
| `background` | `core::BackgroundTasks` | Готово | — |
| `project.is-trusted` | `core::ProjectTrust`, хранение — `core::TrustedProjects` | Готово: команда `app.trust-project` с вопросом, отметка вне проекта (шаг 6) | Не доверенный |
| `tool-windows.show`, `tool-windows.select` | `crates/ui` | Готово | — |
| Точка `menu-item` | `CommandCatalog::menu` | Готово; меню редактора рисует вкладка (шаг 4, `docs/decisions/0029`), меню окон инструментов — окно: правая кнопка на строке (`0147`), «⋮» в заголовке (`0194`) | — |

| Служба 0.3 (`Host`) | Сторона ядра | Кто делает (шаги этапа 3) | До тех пор |
| --- | --- | --- | --- |
| `system` | `core::SystemService` | Готово (шаг 2 этапа 3) | — |
| `processes`: группа, снятие переменных, `argv0` | `core::SystemProcesses` | Готово (шаг 2) | — |
| `processes`: `terminal`, `resize`, `foreground` | `core::SystemProcesses` (`processes/terminal.rs`) | Готово (шаг 9, `0055`) | — |
| `native-views`; окно `native`, вкладка `editor-view`, ключи `view` и окна; Page Up/Down, Home, End в окнах | `webcyclone-view-api`, `ui::native_views` | Готово (станция нативных представлений, `0052`) | — |
| `vcs.watch`, `vcs-handler.event` | `core::VcsWatcher`, `core::WatchingVcs` | Готово (шаг 3) | — |
| `vcs.set-statuses`, `vcs.bases-changed`, `vcs-handler.base`; цвета в дереве и на вкладках, отметки на поле | `core`, `ui`, `editor` | Шаг 4 | `host.not-connected` |
| `vcs-handler.annotations`, колонка аннотаций | `editor`; ответ — встроенный `git` (`git blame`) | Готово (колонка — шаг 4, `0054`; ответ плагина — шаг 8, `0059`) | — |
| `pick-lists`, `dialogs` | `core::PickListService`, `ui::pick_lists` | Готово (шаг 7, `0057`) | — |
| `terminals`, `terminal-handler` | `core::TerminalService`; поставщик — `builtin/terminal` | Готово (шаг 9, `0055`) | — |
| `tool-window.actions`, `tree-node.busy`, `element` по клавише, кнопке и из Find Action | `ui` (`tool_windows::panel`, `dock`), `core::CommandCatalog` | Готово (шаг 10, `0060`) | — |
| `status.icon` | `core::ShownStatusItem.icon`, `ui::status_bar` | Готово (шаг 7) | — |
| Роли `vcs-*` в дереве и на вкладках | `ui` | Шаг 4 | Не показываются |
| `list-item.matches`, `detail`, `icon`; роль `muted-background` | `ui` | Готово (шаг 2) | — |

| Служба или правило 0.4 (`Host`) | Сторона ядра | Кто делает (шаги этапа 4) | До тех пор |
| --- | --- | --- | --- |
| Идентификатор стороннего плагина, поля кода манифеста, доверие точек и вкладов, новые вклады | `core::Registry` | Готово (шаг 2) | — |
| `documents.language-of`, языки плагинов в `language_of` ядра | `Registry::language_of`, `DocumentService`, `editor` | Готово (шаги 2 и 9, `docs/decisions/0077`) | — |
| Правила разрешений (данные) | `core::PERMISSION_RULES` | Готово (шаг 2) | — |
| Хост плагинов: движок, экземпляр на плагин, пределы, `call.too-big`, `plugin.exception` с местом, необязательные обработчики | `plugin_host` | Шаг 3 | Сторонних плагинов нет |
| Поиск папок, читатель `plugin.toml`, активация, `status-item.initial`, `--safe-mode`, доверие проекту, горячая перезагрузка черновика | `plugin_host::lifecycle`, `plugin_host::manifest`, `core::StatusItems` | Готово (шаг 4, `docs/decisions/0076`) | — |
| Проверка разрешений на каждом вызове, «кто вызвал», события только о читаемых файлах, вопрос человеку, хранение выданного | `plugin_host::permissions` (проверка в сгенерированной пересылке, `Checks`), `core::Registry::host_of` (свой вклад и номер), `plugin_host::lifecycle::Answers`, `app::permissions` (уведомление и диалог) | Готово (шаг 5, `docs/decisions/0078`) | — |
| `storage`, `clipboard`, `secrets`, `leaving`, `dialogs.confirm`; процессы и задачи сторонних с чистым окружением | `core::StorageService` и `DataStores`, `ClipboardService` и `ui::serve_clipboard`, `SecretService`, `LeavingMarks` и вопрос `editor::ask_before_leaving`, `PickListService::confirm` и `ui::pick_lists`, `core::clean_environment`; хост плагина — `Registry::host_of` | Готово (шаг 6, `0073`) | — |
| Таблица, форма, флажки (`table-rows`, `form`, `checked`); подпись-сообщение узла и строки | `core::Calls`, `ui::tool_windows` | Готово (шаг 7) | — |
| `decorations.set`, событие `selection-changed` из редактора, слияние действий поставщиков | `core::DecorationsStore`, `Calls::code_actions`, `editor` | Готово (шаг 8, `docs/decisions/0075`) | — |
| `language-server` по манифесту | `builtin/lsp` (`described`), `app::language_servers` | Готово (шаг 9, `docs/decisions/0077`) | — |
| Грамматика из плагина | `plugin_host`, `editor` | Вторая часть шага 9 | Текст языка плагина без подсветки |
| Замороженный плагин: снимок `frozen/`, байткод в кэше каталога данных, `PluginStatus::draft_differs` | `plugin_host::lifecycle` (`frozen`, `bytecode`); команды Freeze Plugin и Unfreeze Plugin — встроенный плагин `plugins` (шаг 11) | Готово (шаг 10, `docs/decisions/0079`) | — |
| `plugins` (только встроенным): список, учёт, `console`, `changed`, Reload, Disable и Enable, Freeze, Unfreeze, Show Plugin Folder; значки `plugin`, `sleeping`, `disabled`, `locked`, `draft`, `frozen` | `app::plugins_service` поверх `plugin_host::lifecycle::ProjectPlugins` и `Registry` (`calls_ended`, `PluginStats::worst_time`); окно — `builtin/plugins` | Готово (шаг 11, `docs/decisions/0081`) | `host.not-connected` в `TestHost` |

Изменения реестра читает `registry.subscribe()`, настроек — `SettingsStore::subscribe()`, раскладки — `KeymapStore::subscribe()`: в интерфейсе это задача переднего плана с циклом `while let Some(change) = changes.next().await`. Все методы `Registry` и `Calls` возвращаются сразу, их можно звать из главного потока; ждать `Call` в нём нельзя — результат забирает задача.

В тестах плагина службы заменяет `crates/app/tests/plugin_api/host.rs`; собранное приложение в безоконном окне — `crates/app/tests/application/support.rs`.

## Новый плагин в сборке

1. Каталог `crates/builtin/<имя>`, пакет `webcyclone-builtin-<имя>`; он зависит только от `webcyclone-plugin-api`, другие крейты запрещены и в тестах, и в сборке (AR-3, `docs/decisions/0016`, проверяет тест).
2. Feature `builtin-<имя>` в `crates/app/Cargo.toml` и в `default`, строка в `crates/app/src/builtin.rs` с именем каталога: в `PLUGINS`, а у плагина с нативными представлениями (`fn plugin(host: Host) -> (Plugin, NativeViews)`) — в `WITH_VIEWS`.
3. Тексты в `locales/en.toml` и `build.rs`, как у соседних плагинов (`docs/decisions/0005`).
4. Приложение собирается и проходит тесты и без нового плагина: это шаги AR-1 в `scripts/ci.sh`. Тест, которому нужен именно этот плагин, в сборке без него пропускается (`cfg_attr(not(feature = …), ignore = …)`, образцы — в `crates/app/tests/application`), остальные обходят его часть по константе вида `HAS_TREE` из `support.rs`.
5. Новое действие само попадает в сценарный тест приёмки `crates/app/tests/application/scenario.rs`. Тест сравнивает всё, что видит пользователь (`State` в `support.rs`); если действие меняет что-то ещё, допишите это туда.
6. Зависимости сверх `webcyclone-plugin-api` — строка в `ALLOWED_TO_PLUGINS` (`crates/app/tests/policy/architecture.rs`) и запись решения (`0016`). Решение `0051` уже разрешает: `gix` (и его граф) — `builtin/git`; `alacritty_terminal` — `builtin/terminal`; `gpui-kit` и `webcyclone-view-api` — плагинам с нативными представлениями (`git`, `terminal`), GPUI — только в модуле `views`. Строку вносит шаг, который приносит зависимость: тест требует, чтобы плагин от неё зависел.
7. Код плагина с GPUI не меняет состояния процесса: Clippy запрещает `App::set_global`, `bind_keys`, `open_window`, `quit`, смену темы gpui-kit и `BorrowAppContext::set_global`/`update_global` (`crates/builtin/clippy.toml`).

## Тесты плагина без окна

`webcyclone_core::testing` (feature `testing`, у `crates/app` включена для тестов). Тест, которому нужны плагин и ядро, лежит в `crates/app/tests` (AR-1).

- `TestHost::new(runtime)` — реестр, `Calls`, настоящие службы ядра и подставные: `documents` (`open`, `edit`, `type_after`, `save`, `close`, `select`, `undo`, `set_indentation`, `rename_file`, `delete_file`; `hold_apply` останавливает `apply` между диском и редакторами, `set_composing` — метод ввода), `processes` (`add_program`, `started` → `MemoryProcess`: `read_input`, `write`, `write_error`, `exit`), `downloads` (`offer`), `settings` (`set`), `log` окон и открытых файлов. Команды ядра `editor.open-file` и `app.trust-project` там есть.
- `ManualRuntime` — задачи и время по слову теста; на исполнителе GPUI — `GpuiRuntime` из `crates/app/tests/plugin_api`, с `iterations`, чтобы порядок задач был разным.
- Процесс, который «не читает», — `MemoryProcess`, у которого не зовут `read_input`.
- 0.3: `TestHost` даёт настоящую службу `terminals` (поставщик — плагин теста с `terminal-provider`, процессы — `MemoryProcesses`), `system`, который пишет `open-url <адрес>` в журнал, `native-views`, который пишет `open-view <вид> <ключ>` (` with focus`) и `close-view <вид> <ключ>` и отвечает `native-views.unknown` на вид без вклада, `pick-lists` и `dialogs`, которые пишут `show-list …`, `ask-text …` и (0.4) `confirm <id> <имя>=<текст> -> <команда> <параметр>=<значение>` (раздел «Список выбора и ввод строки»), и `NotConnected` для служб, чья сторона ядра ещё не готова; помощники вкладов — `editor_view`, `vcs_provider`, `pick_list`, `text_prompt`, `text_command`, `terminal_provider`. Образцы 0.3 и их тесты — `crates/app/tests/plugin_api/stage3.rs`, `stage3_tests.rs`.
- 0.4: службы `storage`, `clipboard`, `secrets`, `leaving` в `TestHost` — `NotConnected`, `decorations` — настоящее хранилище ядра (`TestHost::services.decorations`); тест подставляет настоящие (`StorageService::new(DataStores::new(None, …), paths).of(id)`, `core::clipboard()` с `ui::serve_clipboard`, `testing::secrets_in_memory().of(id, runtime)`, `LeavingMarks::new(registry).of(id)` — `stage4_tests::pl13_pl14_pl9_the_sample_uses_the_services_of_the_core`) или свою, как `Remembered`; связку ключей системы сборка тестов не вызывает; `MemoryDocuments::select` шлёт `selection-changed` слушателям с `selections`, `language_of` знает языки плагинов. Помощники вкладов — `confirmation`, `language`, `language_server`, `decoration_source`. Сторонний плагин в тесте называется `автор.имя` и регистрируется `TrustLevel::ThirdParty`; образцы 0.4 и их тесты — `stage4.rs`, `stage4_tests.rs`.
