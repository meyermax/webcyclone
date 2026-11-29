# Контракт 0.2.0: справочник для станций этапа 2

Дополняет `docs/plans/stage-1/api-guide.md` (плагин, команда, настройка, окно, тема, правила обработчика). Контракт — `crates/plugin_api/wit`, причины — `docs/decisions/0021`, что изменилось — `crates/plugin_api/CHANGELOG.md`.

Фрагменты взяты из образца `crates/app/tests/plugin_api/language.rs` — маленького плагина с языковым сервером; он работает в сценариях `contract.rs`. Тест `guide` проверяет, что каждый блок `rust` ниже есть в образце дословно.

## Кто что реализует

| Служба (`Host`) | Настоящая реализация | Кто делает | До тех пор |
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
| Точка `menu-item` | `CommandCatalog::menu` | Готово; меню редактора рисует вкладка (шаг 4, `docs/decisions/0029`), меню окон инструментов — нет | — |

Собирает их `crates/app/src/application.rs`: `CoreServices::new` и строки `Host`. Станция, которая приносит настоящую службу, меняет там одну строку `NotConnected`. Что читает интерфейс, лежит в `Application::services` и `Application::trust`. Когда `NotConnected` не останется в приложении, он останется для тестов плагинов, написанных для 0.1.

Со стороны ядра плагины зовут через `Calls`: `document_event`, `project_event`, языковые запросы (ниже), `SearchResults::start`.

## Вклад плагина: что нового

`name-key` манифеста — имя плагина для людей, `Registry::plugin_name`; есть у каждого, английский текст обязателен (`strings.missing-text`). У настройки — `choices`: допустимые значения с ключами названий, пусто — любое; значение по умолчанию среди них (`settings.not-a-choice`, `settings.invalid-choices`), значение файла не из списка не действует и попадает в `settings.diagnostics`.

Окно инструмента называет значок и команду показа и скрытия своего плагина, без обязательных параметров (`tool-windows.toggle-command`). Её зовёт кнопка окна, на неё вешают сочетание, её находит Find Action:

```rust
        ToolWindow {
            id: USAGES.into(),
            title_key: "usages".into(),
            location: tool_windows::Location::Bottom,
            icon: Some(Icon::Action(ActionIcon::Find)),
            toggle_command: TOGGLE_USAGES.into(),
            content: ContentKind::Tree,
            open_at_start: false,
        }
        .into(),
```

```rust
                TOGGLE_USAGES => self.host.tool_windows.toggle(USAGES.into()),
```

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
| `apply` | Всё или ничего, один шаг undo. Брошенный вызов работу не отменяет. `documents.stale` (другая версия, уже закрыт или — без версии — открыт с несохранённым), `documents.busy` (пользователь составляет символ методом ввода), `documents.overlapping-edits`, `documents.unwritable`, ошибки `read` |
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

Образец поведения — `core::testing::MemoryDocuments`; пункты 5–7, переводы строк, переименование и удаление проверяют сценарии `contract::pl7_…` и `pl6_…`, на настоящей службе — `crates/app/tests/plugin_api/on_disk.rs` (шаг 3). Изменения файлов на диске сообщает `core::ProjectWatcher`: один на приложение, `Application::watcher`; в тестах на исполнителе GPUI — `ProjectWatcher::without_system` и `saw`, у приложения `Startup::watch_the_disk = false`.

## Проект: `project-handler`

```rust
impl ProjectHandler for Mini {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(true) => self.talk(),
```

`files-changed` приходит только тем, кто попросил (`file_changes: true`); больше 50 000 в одном событии — `rescan` с каталогами, которые надо перечитать (не больше 100, лишние свёрнуты до общих); пустой список — весь проект, и `is-trusted` тоже. После потерянных событий — `rescan` с пустым списком. Зовёт `Calls::project_event` тот, кто следит за диском (шаг 3); `.git` не сообщается. Доверие меняет `ProjectTrust::set`, событие она шлёт сама.

## Языковые возможности: `language-provider`, `language-handler`

Только встроенным.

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

## Окна: `tool-windows`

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
5. Сигнал шлёт отдельный поток, с повтором отказа (зависание `kill` на 12 с, если сигнал пришёлся на `exec` процесса): не раньше 50 мс после запуска и 50 мс после первого вывода процесса; молчащему — когда ему 500 мс, при выходе приложения — 150 мс (`docs/plans/stage-2a/report-step-1-flaky-tests.md`).
6. В тестах на исполнителе GPUI — `allow_parking()`.
7. `PATH` приложения, запущенного из Finder, короткий: `node` в нём может не быть.
8. Память сервера (план, решение 2) ядро знает само по pid; в контракте её нет.
9. Брошенный `start` не оставляет процесса: если он уже запущен, его убивают. Плагин бросает `start`, когда его задачу отменили.
10. После `kill` читать остаток вывода не обязательно: трубы закрываются, буфер и номер забываются, когда процесс исчез. Читающий получает `exited`.
11. Программа внутри проекта узнаётся и по настоящему пути, и через ссылку на корень (`ProjectPaths`), каталог без указания — `project.root`.
12. stderr пока некуда писать (служба журнала — в backlog): плагин держит хвост в памяти и показывает его в уведомлении или подсказке строки состояния, когда сервер упал.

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

- `TestHost::new(runtime)` — реестр, `Calls`, настоящие службы ядра и подставные: `documents` (`open`, `edit`, `type_after`, `save`, `close`, `select`, `undo`, `set_indentation`, `rename_file`, `delete_file`; `hold_apply` останавливает `apply` между диском и редакторами, `set_composing` — метод ввода), `processes` (`add_program`, `started` → `MemoryProcess`: `read_input`, `write`, `write_error`, `exit`), `downloads` (`offer`), `settings` (`set`), `log` окон и открытых файлов. Команды ядра `editor.open-file` и `app.trust-project` там есть.
- `ManualRuntime` — задачи и время по слову теста; на исполнителе GPUI — `GpuiRuntime` из `crates/app/tests/plugin_api`, с `iterations`, чтобы порядок задач был разным.
- Процесс, который «не читает», — `MemoryProcess`, у которого не зовут `read_input`.

## Пределы и правила, что добавились к этапу 1

1. Пределы: событие 50 мс; команда и содержимое 5 с; пока печатают 5 с; попросили и ждут 30 с; поиск 60 с; фоновая задача — нет. Все — `core::Limits`.
2. Запрос и команда плагина с `document-listener` не начинаются раньше событий, а если они не кончаются за 5 с — `call.busy`; следующее событие — после первого `await` обработчика.
3. Ждущих событий плагина не больше 1000.
4. Отменённый запрос в учёте плагина не ошибка.
5. Вклад чужого уровня доверия — `contribution.trust`, плагин не регистрируется целиком.
6. Модификатор, нажатый дважды, — `shift shift` в `keys`; `core` его разбирает, `ui` распознаёт (`double_tap`, шаг 11), Find Action показывает «⇧ ⇧». Интервал — настройка `ui.double-tap-interval`, 500 мс. Запись и интервал подтверждены владельцем (`0031`, раздел «Пробы шага 1»). Частью аккорда он не бывает, `fn` не бывает.
7. Ключи условий: добавлен `editor-language` (`editor-language == typescript`), значение — язык документа вкладки (шаг 3).
8. Сочетания действий этапа 2, которых ещё нет в реестре, — `docs/plans/stage-2/keymap-pending.toml`: станция, которая вносит такое действие, берёт оттуда идентификатор и сочетания (или называет свой идентификатор в отчёте). Сочетание встроенного плагина вносит сам плагин; ядро — в `crates/core/keymaps`. Тест приложения падает, если команда из перечня появилась в реестре, а сочетания остались в перечне.
