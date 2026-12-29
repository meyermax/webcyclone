//! What the server says about the names of the project (step 7): where a name is declared, implemented and
//! used (NAV-3), its new name and the code actions (NAV-4), the symbols of a document and of the project
//! (NAV-6), the formatting of the server (ED-6). Who decides what: `docs/decisions/0033`.

use std::{
    collections::{BTreeMap, VecDeque},
    future::poll_fn,
    task::Poll,
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    BoxFuture,
    documents::{Document, DocumentEdits},
    errors::ApiError,
    icons::Icon,
    languages::{
        CodeAction, CodeActionKind, DocumentSymbol, Location, Place, RenameAnswer, RenameCheck,
        RenameTarget, SymbolKind, Target,
    },
    positions::Lines,
    project::EntryKind,
    search::{SearchQuery, SearchResult, SearchTarget},
    search_handler::SearchHandler,
    text::{Range, Span, TextEdit},
    texts::Message,
};

use crate::{
    Lsp, State,
    conversation::{Told, range, settings, wake},
    imports::Imports,
    style::Style,
    sync,
};

/// How many directories are looked through for `tsconfig.json`: the cost of a big project is bounded.
const MOST_DIRECTORIES: usize = 5_000;
/// What a search adds at once (at most 1000, `search.add`).
const PORTION: usize = 200;
/// The directory in the options of a search that stands for the libraries, wherever they are.
const LIBRARIES: &str = "node_modules";

/// The reserved words of JavaScript and TypeScript: not a name of a binding.
const KEYWORDS: [&str; 46] = [
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "let",
    "static",
    "implements",
    "interface",
    "package",
    "private",
    "protected",
    "public",
    "await",
];

/// Whether an action is its edits and nothing more.
fn is_only_edits(action: &Value) -> bool {
    let has = |part: &str| action.get(part).is_some_and(|part| !part.is_null());
    has("edit") && !has("command")
}

/// How many answers to `code-actions` are remembered: the editor asks by itself about the unknown names while a person
/// looks at a list (N24, docs/decisions/0183).
const KEPT_ANSWERS: usize = 32;

/// The code actions of the last answers to `code-actions`: `data` is the number of the answer and the index of the action.
#[derive(Default)]
pub(crate) struct Actions {
    last: u64,
    answers: VecDeque<Answered>,
}

struct Answered {
    number: u64,
    actions: Vec<Value>,
    /// The versions of the documents the server had then.
    versions: BTreeMap<String, u32>,
}

impl Actions {
    /// Remembers an answer of the server, and says it as the editor hears it.
    fn keep(&mut self, actions: Vec<Value>, versions: BTreeMap<String, u32>) -> Vec<CodeAction> {
        self.last += 1;
        let number = self.last;
        let said = actions.iter().enumerate().filter_map(|(index, action)| {
            if action.get("disabled").is_some() {
                return None;
            }
            let kind = action["kind"]
                .as_str()
                .map_or(CodeActionKind::QuickFix, action_kind);
            Some(CodeAction {
                title: action["title"].as_str()?.to_owned(),
                kind,
                preferred: action["isPreferred"].as_bool() == Some(true),
                data: format!("{number}:{index}"),
            })
        });
        let said = said.collect();
        if self.answers.len() == KEPT_ANSWERS {
            self.answers.pop_front();
        }
        self.answers.push_back(Answered {
            number,
            actions,
            versions,
        });
        said
    }

    /// The server ended: what it said is of no use to the next one, whose answers have other numbers.
    pub(crate) fn forget(&mut self) {
        self.answers.clear();
    }

    /// An action by its `data`, with the versions of its answer.
    fn get(&self, data: (u64, usize)) -> Option<(Value, BTreeMap<String, u32>)> {
        let (number, index) = data;
        let answer = self.answers.iter().find(|answer| answer.number == number)?;
        let action = answer.actions.get(index)?;
        Some((action.clone(), answer.versions.clone()))
    }
}

impl Lsp {
    /// Waits for the server to answer `initialize`, starting it if no document did. An error when there is
    /// none to start. `wanted`: a person or an agent asked, and waits — the server starts also when its project is not
    /// on the screen (docs/decisions/0119); what the editor asks by itself, such as the marks of the lines, waits for
    /// the project to be shown.
    pub(crate) async fn server(&self, wanted: bool) -> Result<(), ApiError> {
        if self.is_given_away() {
            return Err(self.not_running());
        }
        self.talk()?;
        if wanted && self.state().ready.is_none() {
            self.wanted();
        }
        poll_fn(|cx| {
            let mut state = self.state();
            if state.ready.is_some() {
                return Poll::Ready(Ok(()));
            }
            if !state.is_talking {
                return Poll::Ready(Err(self.not_running()));
            }
            state.ready_wakers.push(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// Gives the server a file of every `tsconfig.json` and `jsconfig.json` whose project has no open
    /// document, for a question about the whole project: usages, a rename, the symbols. TypeScript 7.0.2
    /// loads the project of a file that is open when a question comes and forgets a project without an
    /// open file when it loads another one (probes of step 7), so the files stay open until the answer
    /// comes: the guard closes them. The configurations are looked for once for a server and again when
    /// one changes; `node_modules` and hidden directories are left out.
    ///
    /// `None`, and no server is started, when the project has no configuration and no document of the
    /// languages is open: it is not a project of TypeScript or JavaScript.
    pub(crate) async fn load_projects(&self) -> Result<Option<Held<'_>>, ApiError> {
        // A described server has no projects of TypeScript: it is asked as it is.
        if self.described().is_some() {
            self.server(true).await?;
            return Ok(None);
        }
        let projects = self.projects().await;
        let is_open = !self
            .host
            .documents
            .open_documents()
            .iter()
            .all(|document| !self.serves_document(document));
        if projects.configs.is_empty() && !is_open {
            return Ok(None);
        }
        self.server(true).await?;
        let Projects { configs, sources } = &projects;
        // The configuration a file belongs to: the deepest one above it.
        let owner = |path: &str| {
            let above = configs.iter().filter(|config| is_inside(path, config));
            above.max_by_key(|config| config.len()).cloned()
        };
        let open: Vec<String> = self.state().sent.keys().cloned().collect();
        let mut chosen: Vec<&String> = Vec::new();
        for config in configs {
            // A file of it is open in the editor: the server has its project.
            if open.iter().any(|path| owner(path).as_ref() == Some(config)) {
                continue;
            }
            let mine = sources
                .iter()
                .find(|path| owner(path).as_ref() == Some(config));
            if let Some(source) = mine {
                chosen.push(source);
            }
        }
        let mut held = Held {
            lsp: self,
            paths: Vec::new(),
        };
        for path in chosen {
            let Ok(text) = self.host.documents.read(path.clone()).await else {
                continue;
            };
            // The core says it (AR-3, PL-11): the plugin keeps no copy of the table.
            let language = self.host.documents.language_of(path.clone());
            let mut state = self.state();
            let is_open = state.sent.contains_key(path.as_str()) || state.held.contains(path);
            if state.ready.is_none() || is_open {
                continue;
            }
            let Some(uri) = state.uri(path) else {
                continue;
            };
            let opened = json!({"textDocument": {
                "uri": uri, "languageId": language, "version": 0, "text": text,
            }});
            state.notify("textDocument/didOpen", opened);
            state.held.insert(path.clone());
            held.paths.push(path.clone());
        }
        Ok(Some(held))
    }

    /// Gives the server a file that no editor has, as it is on the disk, for one question about it: an agent asks about any
    /// file (L12, docs/decisions/0212). `None`: another question holds it already.
    pub(crate) async fn hold(&self, document: &Document) -> Result<Option<Held<'_>>, ApiError> {
        let path = document.path.clone();
        if self.state().held.contains(&path) {
            return Ok(None);
        }
        let text = self.host.documents.read(path.clone()).await?;
        let mut state = self.state();
        if state.ready.is_none() {
            return Err(self.not_running());
        }
        // Opened by the person meanwhile, or held: the server has it.
        let is_there = state.sent.contains_key(&path) || state.held.contains(&path);
        let uri = state.uri(&path).filter(|_| !is_there);
        let Some(uri) = uri else {
            return Ok(None);
        };
        let opened = json!({"textDocument": {
            "uri": uri, "languageId": document.language, "version": document.version, "text": text,
        }});
        state.notify("textDocument/didOpen", opened);
        state.held.insert(path.clone());
        Ok(Some(Held {
            lsp: self,
            paths: vec![path],
        }))
    }

    /// Whether the server has every project of TypeScript there is here, without a question that loads them
    /// ([`Self::load_projects`]): only then the usages it names are all of them. Without a configuration it knows the
    /// open files only.
    pub(crate) async fn knows_every_project(&self) -> bool {
        let configs = self.projects().await.configs;
        let owner = |path: &str| {
            let above = configs.iter().filter(|config| is_inside(path, config));
            above.max_by_key(|config| config.len())
        };
        let state = self.state();
        let is_loaded = |config| state.sent.keys().any(|path| owner(path) == Some(config));
        !configs.is_empty() && configs.iter().all(is_loaded)
    }

    /// The configurations of the project, looked for once.
    pub(crate) async fn projects(&self) -> Projects {
        let cached = self.state().projects.clone();
        match cached {
            Some(projects) => projects,
            None => {
                let projects = self.walk().await;
                self.state().projects = Some(projects.clone());
                projects
            }
        }
    }

    /// A configuration came or went: the projects are looked for again.
    pub(crate) fn forget_projects(&self, changes: &[webcyclone_plugin_api::project::FileChange]) {
        let is_config = |path: &str| {
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            ["tsconfig.json", "jsconfig.json"].contains(&name)
        };
        if changes.iter().any(|change| is_config(&change.path)) {
            self.state().projects = None;
        }
    }

    /// The directories of the configurations and the source files, nearer to the root first.
    async fn walk(&self) -> Projects {
        let (mut configs, mut sources) = (Vec::new(), Vec::new());
        let mut directories = std::collections::VecDeque::from([String::new()]);
        let mut seen = 0;
        while let Some(directory) = directories.pop_front() {
            seen += 1;
            if seen > MOST_DIRECTORIES {
                break;
            }
            let Ok(entries) = self.host.project.read_directory(directory.clone()).await else {
                continue;
            };
            let mut entries = entries;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                let path = match directory.is_empty() {
                    true => entry.name.clone(),
                    false => format!("{directory}/{}", entry.name),
                };
                match entry.kind {
                    EntryKind::Directory if !entry.symbolic_link => {
                        let left_out = entry.name.starts_with('.') || entry.name == "node_modules";
                        if !left_out {
                            directories.push_back(path);
                        }
                    }
                    EntryKind::File
                        if ["tsconfig.json", "jsconfig.json"].contains(&entry.name.as_str()) =>
                    {
                        if !configs.contains(&directory) {
                            configs.push(directory.clone());
                        }
                    }
                    EntryKind::File if is_source(&entry.name) => sources.push(path),
                    _ => {}
                }
            }
        }
        Projects { configs, sources }
    }

    pub(crate) async fn locate_at(
        &self,
        place: Place,
        target: Target,
    ) -> Result<Vec<Location>, ApiError> {
        // The usages and the implementations are in the whole project, also in a package where nothing is
        // open. Every question waits for a server that is starting: before it said hello, a jump right
        // after the first file opened was told that the server does not run (NAV-3).
        let _held = match target {
            Target::Usages | Target::Implementation => self.load_projects().await?,
            Target::Declaration | Target::TypeDefinition => {
                self.server(true).await?;
                None
            }
        };
        let Place { document, position } = &place;
        let path = document.path.clone();
        let method = match target {
            Target::Declaration => "textDocument/definition",
            Target::Implementation => "textDocument/implementation",
            Target::TypeDefinition => "textDocument/typeDefinition",
            Target::Usages => "textDocument/references",
        };
        let answer = self
            .ask(Some(document), method, |state| {
                let mut params = json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "position": sync::position(*position),
                });
                if target == Target::Usages {
                    params["context"] = json!({"includeDeclaration": true});
                }
                params
            })
            .await?;
        Ok(self.locations(&answer))
    }

    /// The places of an answer.
    pub(crate) fn locations(&self, answer: &Value) -> Vec<Location> {
        let state = self.state();
        let found = match answer {
            Value::Array(found) => found.iter().collect(),
            Value::Object(_) => vec![answer],
            _ => Vec::new(),
        };
        let locations = found.into_iter().filter_map(|found| {
            // `LocationLink`: the place of the name, not of the whole declaration.
            let (uri, range_of) = match found.get("targetUri") {
                Some(uri) => (uri, &found["targetSelectionRange"]),
                None => (&found["uri"], &found["range"]),
            };
            Some(Location {
                path: state.api_path(uri.as_str()?)?,
                range: range(range_of)?,
            })
        });
        locations.collect()
    }

    pub(crate) async fn prepare_rename_at(
        &self,
        place: Place,
    ) -> Result<Option<RenameCheck>, ApiError> {
        let Place { document, position } = &place;
        let path = document.path.clone();
        let text = self.host.documents.text(path.clone());
        let text = text.filter(|text| text.version == document.version);
        // A described server without `prepareProvider` renames the word at the caret.
        let prepares = self.described().is_none() || self.can_prepare_rename();
        if !prepares {
            let text = text.ok_or_else(|| self.stale(&path))?;
            let found = crate::features::word_at(&text.text, *position);
            let lines = Lines::new(&text.text);
            let start = lines.offset(&text.text, found.start);
            let end = lines.offset(&text.text, found.end);
            let placeholder = text.text[start..end].to_owned();
            if placeholder.is_empty() {
                return Ok(None);
            }
            let target = RenameTarget {
                range: found,
                placeholder,
            };
            return Ok(Some(RenameCheck::Possible(target)));
        }
        let answer = self
            .ask(Some(document), "textDocument/prepareRename", |state| {
                json!({"textDocument": {"uri": state.uri(&path)}, "position": sync::position(*position)})
            })
            .await;
        let answer = match answer {
            Ok(answer) => answer,
            // TypeScript says so for a keyword, a string, a name of a library: `-32803`.
            Err(error) if error.code == "lsp.server-error" => {
                return Ok(Some(RenameCheck::Refused(impossible(&error))));
            }
            Err(error) => return Err(error),
        };
        let word = |range: Range| {
            let text = text.as_ref()?;
            let lines = Lines::new(&text.text);
            let start = lines.offset(&text.text, range.start);
            let end = lines.offset(&text.text, range.end);
            Some(text.text[start..end].to_owned())
        };
        let target = if let Some(found) = range(&answer["range"]) {
            let placeholder = answer["placeholder"].as_str().map(str::to_owned);
            placeholder
                .or_else(|| word(found))
                .map(|placeholder| (found, placeholder))
        } else if let Some(found) = range(&answer) {
            word(found).map(|placeholder| (found, placeholder))
        } else if answer["defaultBehavior"].as_bool() == Some(true) {
            let found = text
                .as_ref()
                .map(|text| crate::features::word_at(&text.text, *position));
            found.and_then(|found| word(found).map(|placeholder| (found, placeholder)))
        } else {
            None
        };
        Ok(target
            .map(|(range, placeholder)| RenameCheck::Possible(RenameTarget { range, placeholder })))
    }

    pub(crate) async fn rename_at(
        &self,
        place: Place,
        new_name: String,
    ) -> Result<RenameAnswer, ApiError> {
        // The names of JavaScript and TypeScript; a described server says what it refuses.
        if self.described().is_none()
            && let Some(refused) = check_name(&new_name)
        {
            return Ok(RenameAnswer::Refused(refused));
        }
        // The usages in a package where nothing is open are renamed too.
        let _held = self.load_projects().await?;
        let Place { document, position } = &place;
        let path = document.path.clone();
        let mut versions = BTreeMap::new();
        let answer = self
            .ask(Some(document), "textDocument/rename", |state| {
                versions = state.sent.clone();
                json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "position": sync::position(*position),
                    "newName": new_name,
                })
            })
            .await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) if error.code == "lsp.server-error" => {
                return Ok(RenameAnswer::Refused(impossible(&error)));
            }
            Err(error) => return Err(error),
        };
        let edits = self.document_edits(&answer, Some(&versions));
        let edits = edits.map_err(|reason| answer_error("rename", &reason))?;
        Ok(RenameAnswer::Edits(edits))
    }

    pub(crate) async fn actions_at(
        &self,
        document: Document,
        at: Range,
        kind: Option<CodeActionKind>,
    ) -> Result<Vec<CodeAction>, ApiError> {
        let fixes = kind.is_none_or(|kind| kind == CodeActionKind::QuickFix);
        self.actions_of(document, at, kind.map(lsp_kind), fixes)
            .await
    }

    /// The actions of a kind as the server names it; `with_own`: the fixes of the plugin itself too.
    pub(crate) async fn actions_of(
        &self,
        document: Document,
        at: Range,
        only: Option<&str>,
        with_own: bool,
    ) -> Result<Vec<CodeAction>, ApiError> {
        let path = document.path.clone();
        let version = document.version;
        let mut versions = BTreeMap::new();
        let answer = self
            .ask(Some(&document), "textDocument/codeAction", |state| {
                versions = state.sent.clone();
                // What is wrong there: the quick fixes are for it.
                let known = state.diagnostics.get(&path);
                let known = known.filter(|(of, _)| *of == version);
                let here = known
                    .into_iter()
                    .flat_map(|(_, items)| items)
                    .filter(|item| {
                        range(&item["range"])
                            .is_some_and(|found| found.start <= at.end && at.start <= found.end)
                    });
                let mut context =
                    json!({"diagnostics": here.cloned().collect::<Vec<_>>(), "triggerKind": 1});
                if let Some(only) = only {
                    context["only"] = json!([only]);
                }
                json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "range": sync::range(at),
                    "context": context,
                })
            })
            .await?;
        let mut found: Vec<Value> = answer.as_array().cloned().unwrap_or_default();
        if with_own {
            found.extend(self.own_fixes(&document, at));
        }
        Ok(self.state().actions.keep(found, versions))
    }

    /// An action of the last answers by its `data`, with its edits if the server can tell them, and the versions of the
    /// documents they are of. Nothing is done.
    async fn known_action(
        &self,
        document: &Document,
        data: &str,
    ) -> Result<(Value, BTreeMap<String, u32>), ApiError> {
        let data = data
            .split_once(':')
            .and_then(|(number, index)| {
                Some((number.parse::<u64>().ok()?, index.parse::<usize>().ok()?))
            })
            .ok_or_else(|| self.unexpected("code action data"))?;
        let (mut action, versions) = self
            .state()
            .actions
            .get(data)
            .ok_or_else(|| answer_error("code action", "the actions were asked again"))?;
        // Without its edit, if the server can tell it.
        if action.get("edit").is_none()
            && action.get("command").is_none()
            && action.get("data").is_some()
        {
            action = self
                .ask(Some(document), "codeAction/resolve", |_| action.clone())
                .await?;
        }
        Ok((action, versions))
    }

    fn edits_of_action(
        &self,
        action: &Value,
        versions: &BTreeMap<String, u32>,
    ) -> Result<Vec<DocumentEdits>, ApiError> {
        let edits = match action.get("edit") {
            Some(edit) => self.document_edits(edit, Some(versions)),
            None => Ok(Vec::new()),
        };
        edits.map_err(|reason| answer_error("code action", &reason))
    }

    /// What an action would change (docs/decisions/0194). A command of the server says its edits only when it runs, so an
    /// action with one has no preview.
    pub(crate) async fn preview_of_action(
        &self,
        document: Document,
        data: String,
    ) -> Result<Option<Vec<DocumentEdits>>, ApiError> {
        let (action, versions) = self.known_action(&document, &data).await?;
        if !is_only_edits(&action) {
            return Ok(None);
        }
        self.edits_of_action(&action, &versions).map(Some)
    }

    pub(crate) async fn resolve_action(
        &self,
        document: Document,
        data: String,
    ) -> Result<Vec<DocumentEdits>, ApiError> {
        let (action, versions) = self.known_action(&document, &data).await?;
        let edits = self.edits_of_action(&action, &versions)?;
        // A command runs at the server, which applies its edits with `workspace/applyEdit`.
        let command = match &action["command"] {
            Value::String(command) => {
                Some(json!({"command": command, "arguments": action["arguments"]}))
            }
            Value::Object(command) => Some(Value::Object(command.clone())),
            _ => None,
        };
        if let Some(command) = command {
            let params = json!({"command": command["command"], "arguments": command.get("arguments").cloned().unwrap_or(json!([]))});
            self.ask(None, "workspace/executeCommand", |_| params)
                .await?;
        }
        Ok(edits)
    }

    /// The formatting of the server, of the whole document or of a part of it (ED-6, N21).
    pub(crate) async fn format_of(
        &self,
        document: Document,
        part: Option<Range>,
    ) -> Result<Option<Vec<TextEdit>>, ApiError> {
        // Somebody else may be able to: the answer is not that there is nothing to change.
        if part.is_some() && !self.can("documentRangeFormattingProvider") {
            return Ok(None);
        }
        let method = match part {
            Some(_) => "textDocument/rangeFormatting",
            None => "textDocument/formatting",
        };
        let path = document.path.clone();
        let indentation = document.indentation;
        let answer = self
            .ask(Some(&document), method, |state| {
                let mut params = json!({
                    "textDocument": {"uri": state.uri(&path)},
                    "options": {"tabSize": indentation.size, "insertSpaces": !indentation.tabs},
                });
                if let Some(part) = part {
                    params["range"] = sync::range(part);
                }
                params
            })
            .await?;
        // The formatter of a package says so when its configuration turns it off: another one formats the file.
        if answer.is_null() && self.own().is_some() {
            return Ok(None);
        }
        let edits = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(Some(
            edits
                .iter()
                .filter_map(crate::conversation::text_edit)
                .collect(),
        ))
    }

    pub(crate) async fn symbols_of(
        &self,
        document: Document,
    ) -> Result<Vec<DocumentSymbol>, ApiError> {
        let path = document.path.clone();
        let answer = self
            .ask(
                Some(&document),
                "textDocument/documentSymbol",
                |state| json!({"textDocument": {"uri": state.uri(&path)}}),
            )
            .await?;
        let mut symbols = Vec::new();
        for symbol in answer.as_array().map(Vec::as_slice).unwrap_or_default() {
            flatten(symbol, 0, &mut symbols);
        }
        Ok(symbols)
    }

    /// Waits until no other search for symbols goes on. The server takes the setting for the libraries when it answers,
    /// not when it is asked, and the files held for one search would be closed under another.
    async fn turn_of_symbols(&self) -> Turn<'_> {
        poll_fn(|cx| {
            let mut state = self.state();
            if state.looks_for_symbols {
                state.symbol_wakers.push(cx.waker().clone());
                return Poll::Pending;
            }
            state.looks_for_symbols = true;
            Poll::Ready(Turn(self))
        })
        .await
    }

    /// Tells the server whether the symbols of the libraries are looked for too.
    fn look_in_libraries(&self, with_libraries: bool) {
        let told = Told {
            indentation: self.current_indentation(),
            imports: Imports::of(&self.host),
            style: Style::of(&self.host),
            with_libraries,
        };
        let mut state = self.state();
        if state.ready.is_some() && state.looks_in_libraries() != with_libraries {
            state.tell(told);
        }
    }

    /// The symbols of the project for Search Everywhere: in portions, as long as more are needed. With the directory
    /// `node_modules` in the options they are the ones of the libraries instead, as with the files (NV-59).
    async fn search_symbols(&self, query: SearchQuery) -> Result<(), ApiError> {
        let _turn = self.turn_of_symbols().await;
        // Not a project of the server, or no server to start: nothing to find, nothing to tell.
        let Ok(Some(_held)) = self.load_projects().await else {
            return Ok(());
        };
        let of_libraries = query.options.directory.as_deref() == Some(LIBRARIES);
        self.look_in_libraries(of_libraries);
        let text = query.text.trim().to_owned();
        let answer = self
            .ask(None, "workspace/symbol", |_| json!({"query": text}))
            .await?;
        let found = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        let results: Vec<SearchResult> = {
            let state = self.state();
            let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
            let results = found.iter().enumerate().filter_map(|(index, symbol)| {
                let name = symbol["name"].as_str()?.to_owned();
                let location = &symbol["location"];
                let path = state.api_path(location["uri"].as_str()?)?;
                // The server gives the ones of the project with them.
                if of_libraries && !is_of_a_library(&path) {
                    return None;
                }
                let range = range(&location["range"])?;
                let container = symbol["containerName"]
                    .as_str()
                    .filter(|name| !name.is_empty());
                let detail = match container {
                    Some(container) => format!("{container} · {path}"),
                    None => path.clone(),
                };
                let kind = symbol_kind(symbol["kind"].as_u64().unwrap_or(0));
                Some(SearchResult {
                    matches: matches(&name, &text),
                    label: name,
                    detail: Some(detail),
                    icon: Some(Icon::Symbol(kind)),
                    // The order of the server.
                    rank: -i32::try_from(index).unwrap_or(i32::MAX),
                    target: SearchTarget::Location(Location { path, range }),
                })
            });
            results.take(limit).collect()
        };
        for portion in results.chunks(PORTION) {
            if !self.host.search.add(query.run, portion.to_vec())? {
                break;
            }
        }
        Ok(())
    }
}

/// Whether a file is of a library: in a directory `node_modules`, or outside of the project, as the types of the
/// language are when TypeScript is not in it.
fn is_of_a_library(path: &str) -> bool {
    std::path::Path::new(path).is_absolute() || path.split('/').any(|part| part == LIBRARIES)
}

/// The turn of a search for symbols.
struct Turn<'a>(&'a Lsp);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.looks_for_symbols = false;
        let wakers = std::mem::take(&mut state.symbol_wakers);
        drop(state);
        wake(wakers);
    }
}

impl State {
    /// Whether the server was told to look for symbols in the libraries.
    pub(crate) fn looks_in_libraries(&self) -> bool {
        self.told.as_ref().is_some_and(|told| told.with_libraries)
    }

    /// Gives the server its settings, unless it has them.
    pub(crate) fn tell(&mut self, told: Told) {
        if self.told.as_ref() == Some(&told) {
            return;
        }
        let settings = settings(&told);
        self.told = Some(told);
        let settings = json!({"settings": settings});
        self.notify("workspace/didChangeConfiguration", settings);
    }
}

/// The configurations of the project and the source files, nearer to the root first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Projects {
    pub(crate) configs: Vec<String>,
    sources: Vec<String>,
}

/// The files given to the server for a question: closed when it is answered or dropped.
pub(crate) struct Held<'a> {
    lsp: &'a Lsp,
    paths: Vec<String>,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut state = self.lsp.state();
        for path in &self.paths {
            // Not if the editor opened it meanwhile: its copy is the server's now.
            if state.held.remove(path)
                && state.ready.is_some()
                && let Some(uri) = state.uri(path)
            {
                state.notify(
                    "textDocument/didClose",
                    json!({"textDocument": {"uri": uri}}),
                );
            }
        }
    }
}

impl SearchHandler for Lsp {
    fn search(&self, source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match source.as_str() {
                crate::SYMBOLS => self.search_symbols(query).await,
                _ => Err(self.unexpected(&source)),
            }
        })
    }
}

/// What the user reads when the server refuses: its text, which is English.
fn impossible(error: &ApiError) -> Message {
    let reason = error.message.as_str();
    // `You cannot rename this element. (-32803)`: the code is not for people.
    let reason = match reason.rsplit_once(" (") {
        Some((text, code)) if code.trim_end_matches(')').parse::<i64>().is_ok() => text,
        _ => reason,
    };
    Message::new("rename.impossible").with("reason", reason)
}

/// A name of JavaScript, not a reserved word. The server would take anything: `1 x` too.
fn check_name(name: &str) -> Option<Message> {
    let mut characters = name.chars();
    let first = characters.next();
    let is_start =
        |character: char| character.is_alphabetic() || character == '$' || character == '_';
    let is_part = |character: char| {
        character.is_alphanumeric() || ['$', '_', '\u{200c}', '\u{200d}'].contains(&character)
    };
    if !first.is_some_and(is_start) || !characters.all(is_part) {
        return Some(Message::new("rename.not-a-name").with("name", name));
    }
    if KEYWORDS.contains(&name) {
        return Some(Message::new("rename.keyword").with("name", name));
    }
    None
}

fn answer_error(what: &str, reason: &str) -> ApiError {
    ApiError {
        code: "lsp.unusable-answer".into(),
        place: format!("plugin lsp, {what}"),
        message: reason.to_owned(),
        expected: "edits of the files of the project".into(),
        fix: "ask again".into(),
        source: None,
    }
}

fn lsp_kind(kind: CodeActionKind) -> &'static str {
    match kind {
        CodeActionKind::QuickFix => "quickfix",
        CodeActionKind::Refactoring => "refactor",
        CodeActionKind::OrganizeImports => "source.organizeImports",
        CodeActionKind::Source => "source",
    }
}

fn action_kind(kind: &str) -> CodeActionKind {
    let is = |prefix: &str| kind == prefix || kind.starts_with(&format!("{prefix}."));
    if is("source.organizeImports") {
        CodeActionKind::OrganizeImports
    } else if is("source") {
        CodeActionKind::Source
    } else if is("refactor") {
        CodeActionKind::Refactoring
    } else {
        CodeActionKind::QuickFix
    }
}

/// A `DocumentSymbol` and the ones inside it, or a `SymbolInformation`, which has none.
fn flatten(symbol: &Value, depth: u32, into: &mut Vec<DocumentSymbol>) {
    let whole = range(&symbol["range"]).or_else(|| range(&symbol["location"]["range"]));
    let (Some(name), Some(whole)) = (symbol["name"].as_str(), whole) else {
        return;
    };
    into.push(DocumentSymbol {
        name: name.to_owned(),
        detail: symbol["detail"]
            .as_str()
            .filter(|detail| !detail.is_empty())
            .map(str::to_owned),
        kind: symbol_kind(symbol["kind"].as_u64().unwrap_or(0)),
        depth,
        range: whole,
        selection: range(&symbol["selectionRange"]).unwrap_or(whole),
    });
    for child in symbol["children"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        flatten(child, depth + 1, into);
    }
}

/// The `SymbolKind` of the protocol.
pub(crate) fn symbol_kind(kind: u64) -> SymbolKind {
    match kind {
        1 => SymbolKind::File,
        2..=4 => SymbolKind::Module,
        5 | 23 => SymbolKind::Class,
        6 => SymbolKind::Method,
        7 | 8 | 20 => SymbolKind::Property,
        9 => SymbolKind::Constructor,
        10 => SymbolKind::Enum,
        11 => SymbolKind::Interface,
        12 | 24 | 25 => SymbolKind::Function,
        13 => SymbolKind::Variable,
        14..=19 | 21 => SymbolKind::Constant,
        22 => SymbolKind::EnumMember,
        26 => SymbolKind::TypeParameter,
        _ => SymbolKind::Text,
    }
}

/// The characters of the query in the name, in order and in any case, in UTF-16.
fn matches(name: &str, query: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut wanted = query
        .chars()
        .filter(|character| !character.is_whitespace())
        .peekable();
    let mut unit = 0;
    for character in name.chars() {
        let width = u32::try_from(character.len_utf16()).unwrap_or(1);
        let is_wanted = wanted
            .peek()
            .is_some_and(|next| next.to_lowercase().eq(character.to_lowercase()));
        if is_wanted {
            wanted.next();
            match spans.last_mut() {
                Some(last) if last.end == unit => last.end += width,
                _ => spans.push(Span {
                    start: unit,
                    end: unit + width,
                }),
            }
        }
        unit += width;
    }
    if wanted.peek().is_some() {
        return Vec::new();
    }
    spans
}

/// Whether a path of the project is in a directory of it; the root is the empty path.
pub(crate) fn is_inside(path: &str, directory: &str) -> bool {
    directory.is_empty()
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn is_source(name: &str) -> bool {
    let extensions = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
    !name.ends_with(".d.ts") && extensions.iter().any(|extension| name.ends_with(extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav4_a_new_name_is_a_name_and_not_a_keyword() {
        for good in ["здороваться", "$x", "_x1", "Круг2"] {
            assert_eq!(check_name(good), None, "{good}");
        }
        assert_eq!(
            check_name("1 x").map(|message| message.key),
            Some("rename.not-a-name".to_owned())
        );
        assert_eq!(
            check_name("").map(|message| message.key),
            Some("rename.not-a-name".to_owned())
        );
        assert_eq!(
            check_name("class").map(|message| message.key),
            Some("rename.keyword".to_owned())
        );
    }

    #[test]
    fn nav6_the_letters_of_the_query_are_marked_in_utf16() {
        assert_eq!(
            matches("приветствовать", "прв"),
            [Span { start: 0, end: 2 }, Span { start: 3, end: 4 }]
        );
        assert_eq!(matches("😀Круг", "кр"), [Span { start: 2, end: 4 }]);
        assert_eq!(matches("Круг", "кх"), Vec::<Span>::new());
    }

    /// N24: the editor asks about the unknown names by itself, and the list a person looks at still works; after many
    /// answers the old ones go.
    #[test]
    fn n24_the_actions_of_the_last_answers_are_remembered() {
        let mut actions = Actions::default();
        let versions = |version| BTreeMap::from([("a.ts".to_owned(), version)]);
        let answer = |title: &str| {
            vec![
                json!({"title": "off", "disabled": {"reason": "no"}}),
                json!({"title": title, "kind": "quickfix"}),
            ]
        };
        let first = actions.keep(answer("one"), versions(1));
        let said: Vec<_> = first
            .iter()
            .map(|action| (&*action.title, &*action.data))
            .collect();
        assert_eq!(said, [("one", "1:1")], "what is off is not said");
        let second = actions.keep(answer("two"), versions(2));
        assert_eq!(second[0].data, "2:1");
        let (kept, of) = actions.get((1, 1)).expect("the first answer");
        assert_eq!((&kept["title"], of), (&json!("one"), versions(1)));
        assert!(actions.get((1, 2)).is_none());
        for _ in 0..KEPT_ANSWERS - 1 {
            actions.keep(answer("more"), versions(3));
        }
        assert!(actions.get((1, 1)).is_none(), "the oldest one went");
        assert!(actions.get((2, 1)).is_some());
        actions.forget();
        assert!(actions.get((2, 1)).is_none());
        let next = actions.keep(answer("next"), versions(4));
        assert_ne!(next[0].data, "1:1", "no number twice");
    }

    #[test]
    fn nav4_the_kinds_of_the_server_are_the_ones_of_the_api() {
        assert_eq!(action_kind("quickfix"), CodeActionKind::QuickFix);
        assert_eq!(
            action_kind("source.organizeImports"),
            CodeActionKind::OrganizeImports
        );
        assert_eq!(
            action_kind("source.organizeImports.ts"),
            CodeActionKind::OrganizeImports
        );
        assert_eq!(action_kind("source.fixAll"), CodeActionKind::Source);
        assert_eq!(
            action_kind("refactor.extract.function"),
            CodeActionKind::Refactoring
        );
        assert_eq!(action_kind("sourcey"), CodeActionKind::QuickFix);
    }
}
