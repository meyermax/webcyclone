# Контракт 0.2.0: справочник для станций этапа 2

Дополняет `docs/plans/stage-1/api-guide.md` (плагин, команда, настройка, окно, тема, правила обработчика). Контракт — `crates/plugin_api/wit`, причины — `docs/decisions/0021`, что изменилось — `crates/plugin_api/CHANGELOG.md`.

Фрагменты взяты из образца `crates/app/tests/plugin_api/language.rs` — маленького плагина с языковым сервером; он работает в сценариях `contract.rs`. Тест `guide` проверяет, что каждый блок `rust` ниже есть в образце дословно.

## Кто что реализует

| Служба (`Host`) | Настоящая реализация | Кто делает | До тех пор |
| --- | --- | --- | --- |
| `documents` | Слой документа в `crates/editor` | Шаг 3 | `core::NotConnected`: открытых нет, остальное — `host.not-connected` |
| `processes` | `crates/app` или `core`, на выбор шага | Шаг 6 | `NotConnected` |
| `downloads` | Там же | Шаг 6 | `NotConnected` |
| `diagnostics` | `core::DiagnosticsStore` | Готово; читают шаги 7 (редактор, Problems) | — |
| `search` | `core::SearchResults` | Готово; спрашивает шаг 8 | — |
| `status-bar` | `core::StatusItems` | Готово; рисует шаг 10 | — |
| `notifications` | `core::NotificationStore` | Готово; рисует шаг 10 | — |
| `background` | `core::BackgroundTasks` | Готово | — |
| `project.is-trusted` | `core::ProjectTrust` | Отметка и события готовы; диалог, команда `app.trust-project` и хранение — шаг 6 | Не доверенный |
| `tool-windows.show` | `crates/ui` | Готово | — |

Собирает их `crates/app/src/application.rs`: `CoreServices::new` и строки `Host`. Станция, которая приносит настоящую службу, меняет там одну строку `NotConnected`. Что читает интерфейс, лежит в `Application::services` и `Application::trust`. Когда `NotConnected` не останется в приложении, он останется для тестов плагинов, написанных для 0.1.

Со стороны ядра плагины зовут через `Calls`: `document_event`, `project_event`, языковые запросы (ниже), `SearchResults::start`.

## Позиции и пути

Позиция — строка и столбец в единицах UTF-16, с нуля; строку заканчивают `\n`, `\r\n` и одиночный `\r` (`text.wit`). Сервер LSP и строки JavaScript считают так же. Смещений в контракте нет.

В Rust байты пересчитывает `webcyclone_plugin_api::positions`: `Lines` для многих позиций одного текста, `position` и `offset` для одной, `utf16_len` для `span`, `apply` — правки одного текста разом, `in_sequence` — те же правки по очереди (так они лежат в событии), `apply_in_sequence`. Позиция за концом строки — её конец, внутри пары — начало символа.

```rust
    let before = positions::utf16_len(&name[..start]);
    Some(SearchResult {
        label: name.into(),
        matches: vec![Span {
            start: before,
            end: before + positions::utf16_len(wanted),
        }],
```

Редактор считает быстрее по rope (`ropey::LineType::LF_CR`, `byte_to_utf16_idx`) и сверяет себя с `positions` на тех же текстах: кириллица, эмодзи, `\r\n`, одиночный `\r`. Строки редактора gpui-kit делятся только по `\n` — номер строки берите из `positions`, а не из `Point`.

Путь файла проекта — от корня, через `/`; файла вне проекта — абсолютный. Плагин вправе передать абсолютный путь и для файла проекта, ядро отдаёт только приведённые. Приводит `core::ProjectPaths::name` (у `LocalProject` — `paths()`), в файл ведёт `ProjectPaths::absolute`. Служба, которая принимает путь, первой строкой приводит его.

Язык документа — `core::language_of(путь)`, список в `documents.wit`.

## Документы: `documents`, `document-handler`

Подписка — вклад; пустой список языков — все.

```rust
        DocumentListener {
            languages: vec!["typescript".into()],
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
                DocumentEvent::Saved(_) => Ok(()),
                DocumentEvent::Closed(path) => self.closed(&path),
                DocumentEvent::Lost => self.send_everything(),
```

| Что | Правило |
| --- | --- |
| Порядок | События плагина идут по одному; предел 50 мс |
| `text` | Обычная функция, из памяти. Текст не старее последнего события, полученного плагином |
| Версия | Растёт; для пути не повторяется и после закрытия |
| Правки, пока плагин занят | Склеиваются в одну: `previous-version` … `version`. Больше 1000 замен или 1 МиБ — `edits` нет, возьмите `text` |
| `lost` | Очередь переполнилась (1000), обработчик не уложился в предел, запаниковал или не вернулся. Список — `open-documents` |
| `read` | Любой файл. `documents.not-found`, `documents.not-text`, `documents.too-big`, `documents.unreadable` |
| `apply` | Всё или ничего, один шаг undo. `documents.stale` (другая версия или уже закрыт), `documents.overlapping-edits`, `documents.unwritable`, ошибки `read` |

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
        state.sent.insert(document.path.clone(), text.version);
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
            _ => self.send_text(&mut state, server, &path),
```

Большой документ не укладывается в 50 мс: JSON файла на 2,5 МБ в отладочной сборке собирается дольше. В обработчике отметьте документ и положите сообщение в свою очередь, собирайте его в фоновой задаче; запросы кладите в ту же очередь, тогда порядок сообщений серверу — порядок событий.

Что обязан слой документа (шаг 3):

1. Снимок текста с версией доступен любому потоку и обновлён **до** вызова `Calls::document_event`.
2. `document_event` зовётся на каждое открытие, правку, сохранение, закрытие, в порядке версий; возвращается сразу, можно из главного потока. Язык — первым аргументом.
3. Правки в событии — по очереди: каждая в тексте после предыдущей. Если редактор отдаёт их в одном тексте, переставит `positions::in_sequence`.
4. Версии из одного счётчика на приложение.
5. `apply` для файла, который не открыт, меняет диск и сообщает `project_event(files-changed)`; undo возвращает и его.
6. `active` — редактор с фокусом или последний, у которого он был.

Образец поведения — `core::testing::MemoryDocuments`.

## Проект: `project-handler`

```rust
impl ProjectHandler for Mini {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(true) => self.talk(),
```

`files-changed` приходит только тем, кто попросил (`file_changes: true`); больше 1000 — `rescan`. Зовёт `Calls::project_event` тот, кто следит за диском (шаг 3); `.git` не сообщается. Доверие меняет `ProjectTrust::set`, событие она шлёт сама.

## Языковые возможности: `language-provider`, `language-handler`

Только встроенным.

```rust
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec!["typescript".into()],
            features: vec![Feature::Completion, Feature::Usages, Feature::Rename],
            completion_triggers: vec![".".into()],
            signature_triggers: Vec::new(),
        }
        .into(),
```

Запрос о документе начинается, когда плагин обработал все события, пришедшие раньше. Отмена — запрос отброшен: future обработчика удаляется на ближайшем `await`, поэтому «узнать об отмене» — это `Drop`.

```rust
            let question = format!("complete {} {}", place.document.path, place.position);
            let answer = self.ask(&question).await?;
```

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
| `rename`, `resolve_code_action` | `Request<Vec<DocumentEdits>>` → `documents.apply` | 30 с |
| `has_feature`, `triggers` | Сразу | — |

- `Request` живёт, пока нужен ответ: бросить его — отменить. Метод возвращается сразу; ждёт задача. Ошибка метода — `languages.no-provider` или `languages.unknown-provider`.
- `None` — сказать нечего никому. Поставщики спрашиваются в порядке регистрации, пока кто-то не ответит; ошибка одного не мешает следующему.
- `Answer::provider` — кому слать дозапрос и `rename`.
- Ответ относится к версии, которую передали: сравните её с текущей перед показом.
- Порядок для редактора: снимок → `document_event` → запрос.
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

Коды ошибок плагина видит пользователь (`message` ответа `rename` — что не так с именем).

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

## Окна: `tool-windows`

Find Usages — обычное окно с деревом, скрытое до первого показа:

```rust
        ToolWindow {
            id: USAGES.into(),
            title_key: "usages".into(),
            location: tool_windows::Location::Bottom,
            content: ContentKind::Tree,
            open_at_start: false,
        }
        .into(),
```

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
        self.host.tool_windows.show(USAGES.into(), true)
```

Узел-группа с `expanded` раскрыт сразу; `matches` выделяет часть подписи, `detail` — серый текст, `icon` — что значит значок. Открыть место — команда ядра с диапазоном:

```rust
            let arguments = match usage {
                Some(usage) => usage.open_arguments(),
                None => vec![Argument::new("path", node)],
            };
            self.host
                .commands
                .execute("editor.open-file".into(), arguments)
```

Рисуют новые поля узла и `open-at-start` шаги 10 и 7: до них они ни на что не влияют. `editor.open-file` получает необязательные параметры и абсолютные пути на шагах 3 и 9; до этого `line` отвергает реестр (`commands.invalid-arguments`).

## Строка состояния: `status-bar`

```rust
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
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

## Поиск: `search-source`, `search-handler`

```rust
        SearchSource {
            id: FILES.into(),
            kind: SearchKind::Files,
        }
        .into(),
```

```rust
            for part in files.chunks(2) {
                let found = part.iter().filter_map(|path| found(path, &wanted));
                if !self.host.search.add(query.run, found.collect())? {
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
| Текст | Find in Files — источники вида `text` с `options`; место — `search-target.location`, оно же для предпросмотра |

Спрашивает шаг 8: `SearchResults::start(вид, текст, limit, options)` → `SearchRun`; `next()` отдаёт `Results` и `Ended` по источникам, `None` — закончили все. На новое нажатие — новый `start`, старый отбросить. Действия — реестр команд ядра; символы вносит плагин LSP источником вида `symbols`.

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

## Процессы: `processes`

Только встроенным.

```rust
        Process { id: SERVER.into() }.into(),
```

```rust
        let hello = self.listen(server, &mut unread, |state| state.server.is_some());
        match first(hello, self.host.background.sleep(HELLO)).await {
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
4. Вклад снят или приложение выходит: закрыть stdin, через 50 мс убить. При выходе — своим потоком: у обработчиков GPUI 200 мс.
5. Сигнал шлёт отдельный поток, не раньше 50 мс после запуска, с повтором отказа (зависание `kill` на 12 с).
6. В тестах на исполнителе GPUI — `allow_parking()`.
7. `PATH` приложения, запущенного из Finder, короткий: `node` в нём может не быть.
8. Память сервера (план, решение 2) ядро знает само по pid; в контракте её нет.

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

`find` — скачано ли уже, без сети; `fetch` качает, сверяет сумму, распаковывает и отдаёт абсолютный каталог. Из фоновой задачи: команде дано 5 с. Ошибки: `downloads.unknown`, `downloads.failed`, `downloads.checksum`. До сверки ничего не распаковано и не оставлено.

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

## Тесты плагина без окна

`webcyclone_core::testing` (feature `testing`, у `crates/app` включена для тестов). Тест, которому нужны плагин и ядро, лежит в `crates/app/tests` (AR-1).

- `TestHost::new(runtime)` — реестр, `Calls`, настоящие службы ядра и подставные: `documents` (`open`, `edit`, `type_after`, `save`, `close`, `select`, `undo`), `processes` (`add_program`, `started` → `MemoryProcess`: `read_input`, `write`, `write_error`, `exit`), `downloads` (`offer`), `settings` (`set`), `log` окон и открытых файлов. Команды ядра `editor.open-file` и `app.trust-project` там есть.
- `ManualRuntime` — задачи и время по слову теста; на исполнителе GPUI — `GpuiRuntime` из `crates/app/tests/plugin_api`, с `iterations`, чтобы порядок задач был разным.
- Процесс, который «не читает», — `MemoryProcess`, у которого не зовут `read_input`.

## Пределы и правила, что добавились к этапу 1

1. Пределы: событие 50 мс; команда и содержимое 5 с; пока печатают 5 с; попросили и ждут 30 с; поиск 60 с; фоновая задача — нет. Все — `core::Limits`.
2. Запрос не начинается раньше событий, а если они не кончаются за 5 с — `call.busy`.
3. Ждущих событий плагина не больше 1000.
4. Отменённый запрос в учёте плагина не ошибка.
5. Вклад чужого уровня доверия — `contribution.trust`, плагин не регистрируется целиком.
