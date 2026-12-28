//! The plugin `styles`: it looks at the open sheets when they change, and at the other ones of the project once somebody asks
//! for a name they may declare.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range as Offsets,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    CoreServices, Runtime, SearchResults, SearchUpdate,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        diagnostics::{Diagnostic, DiagnosticTag, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
            CompletionList, DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark,
            Location, Place, RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, SymbolKind,
            Target,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        project::ProjectEvent,
        project_handler::ProjectHandler,
        search::{SearchKind, SearchOptions, SearchTarget},
        text::{Range, TextEdit},
    },
};

use super::{
    checks::{self, Found, Kind as What},
    complete::{self, Item, What as Of},
    names::{self, Kind, Named},
    sheet::{self, Sheet, Wrong},
    table, weight,
};
use crate::editor::text;

pub const PLUGIN: &str = "styles";
const PROVIDER: &str = "styles.provider";
const LANGUAGES: [&str; 2] = ["css", "scss"];
const FILES: [&str; 2] = ["*.css", "*.scss"];
/// A line that declares a name: only the sheets with one are read.
const LINES: &str = r"--[\w-]+\s*:|\$[\w-]+\s*:|@(mixin|function|property)\s|^\s*%[\w-]+";
/// So many lines are looked at in the project.
const LIMIT: u32 = 10_000;
/// A longer sheet was made by a program: nothing is said of it.
const LONGEST: usize = 1024 * 1024;
/// So long nobody types before a sheet is looked at.
const PAUSE: Duration = Duration::from_millis(300);

/// A name of another sheet, with its place in it.
#[derive(Clone)]
struct There {
    named: Named,
    range: Range,
}

#[derive(Default)]
struct Seen {
    /// Grows with every change.
    changes: u64,
    is_looking: bool,
    /// The files whose problems are published.
    published: BTreeSet<String>,
    /// The names of the sheets of the project, once somebody asked for them.
    names: Option<BTreeMap<String, Arc<[There]>>>,
    /// The sheets that are still to be read, each with the number of its last change. One is here until it was read: a
    /// question is dropped on its way by Escape and by the next letter, and the next one goes on from there.
    unread: BTreeMap<String, u64>,
    /// The number of the last change of a sheet.
    last: u64,
}

impl Seen {
    fn changed(&mut self, path: String) {
        self.last += 1;
        self.unread.insert(path, self.last);
    }

    /// The sheets of the project were found. Nothing is new when somebody else who asks was faster.
    fn found(&mut self, paths: BTreeSet<String>) {
        if self.names.is_none() {
            self.names = Some(BTreeMap::new());
            paths.into_iter().for_each(|path| self.changed(path));
        }
    }

    fn next(&self) -> Option<(String, u64)> {
        let next = self.unread.first_key_value();
        next.map(|(path, change)| (path.clone(), *change))
    }

    /// A sheet was read as it was at a change. It stays to be read when it changed meanwhile.
    fn read(&mut self, path: String, change: u64, there: Option<Arc<[There]>>) {
        if self.unread.get(&path) != Some(&change) {
            return;
        }
        self.unread.remove(&path);
        // Without the names all of the project is found again: it was scanned anew.
        if let Some(names) = &mut self.names {
            match there.filter(|there| !there.is_empty()) {
                Some(there) => drop(names.insert(path, there)),
                None => drop(names.remove(&path)),
            }
        }
    }
}

#[derive(Clone)]
pub struct Styles {
    host: Host,
    runtime: Arc<dyn Runtime>,
    search: SearchResults,
    seen: Arc<Mutex<Seen>>,
}

pub fn plugin(host: Host, runtime: Arc<dyn Runtime>, services: &CoreServices) -> Plugin {
    let styles = Styles {
        host,
        runtime,
        search: services.search.clone(),
        seen: Arc::default(),
    };
    let handler = Arc::new(styles);
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.styles.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/styles.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            document_handler: Some(handler.clone()),
            language_handler: Some(handler.clone()),
            project_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let languages = || LANGUAGES.map(str::to_owned).to_vec();
    vec![
        LanguageProvider {
            id: PROVIDER.into(),
            languages: languages(),
            features: vec![
                Feature::Completion,
                Feature::Declaration,
                Feature::Hover,
                Feature::CodeActions,
            ],
            // Not a space: the indentation of a new line ends with one, and Enter would take what the list has first.
            completion_triggers: ["$", "@", "%"].map(str::to_owned).into(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: languages(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ]
}

fn is_a_sheet(path: &str) -> bool {
    FILES.iter().any(|mask| path.ends_with(&mask[1..]))
}

fn is_scss(path: &str) -> bool {
    path.ends_with(".scss")
}

fn range_of(text: &str, at: &Offsets<usize>) -> Range {
    Range {
        start: text::position(text, at.start),
        end: text::position(text, at.end),
    }
}

fn touches(one: Range, other: Range) -> bool {
    one.start <= other.end && other.start <= one.end
}

/// What a sheet declares, with the places.
fn declared(path: &str, text: &str) -> Arc<[There]> {
    let sheet = sheet::read(text, is_scss(path));
    let names = names::declared(text, &sheet).into_iter();
    let there = names.map(|named| There {
        range: range_of(text, &named.range),
        named,
    });
    there.collect()
}

fn diagnostic(text: &str, found: &Found) -> Diagnostic {
    let words = &text[found.range.clone()];
    let (severity, message) = match &found.kind {
        What::Signs(Wrong::Open) => (Severity::Error, t!("editor.styles.open")),
        What::Signs(Wrong::Close) => (Severity::Error, t!("editor.styles.close")),
        What::Signs(Wrong::Semicolon) => (Severity::Error, t!("editor.styles.semicolon")),
        What::Unknown(_) => (Severity::Warning, t!("editor.styles.unknown", name = words)),
        What::Overwritten => (Severity::Information, t!("editor.styles.overwritten")),
        What::Unit => (
            Severity::Information,
            t!("editor.styles.unit", unit = words),
        ),
    };
    Diagnostic {
        range: range_of(text, &found.range),
        severity,
        message: message.into_owned(),
        code: None,
        source: None,
        tags: match found.kind {
            What::Overwritten => vec![DiagnosticTag::Unnecessary],
            _ => Vec::new(),
        },
        related: Vec::new(),
    }
}

/// What mends a problem: the title, the bytes that go and what comes.
fn fix(text: &str, found: &Found) -> Option<(String, Offsets<usize>, String)> {
    let end = found.range.end;
    Some(match &found.kind {
        What::Signs(Wrong::Semicolon) => (
            t!("editor.styles.fixes.semicolon").into_owned(),
            end..end,
            ";".into(),
        ),
        What::Unknown(near) => {
            let near = (*near)?;
            let title = t!("editor.styles.fixes.change", name = near);
            (title.into_owned(), found.range.clone(), near.to_owned())
        }
        What::Unit => (
            t!("editor.styles.fixes.unit").into_owned(),
            found.range.clone(),
            String::new(),
        ),
        What::Overwritten => {
            let rest = &text[end..];
            let semicolon = rest.len() - rest.trim_start().len();
            let has_one = rest[semicolon..].starts_with(';');
            let end = if has_one { end + semicolon + 1 } else { end };
            // Its line goes with it when there is nothing else on it.
            let line = text[..found.range.start].rfind('\n').map_or(0, |at| at + 1);
            let after = text[end..].find('\n').map(|at| end + at + 1);
            let is_alone = text[line..found.range.start].trim().is_empty()
                && after.is_some_and(|after| text[end..after].trim().is_empty());
            let gone = match after.filter(|_| is_alone) {
                Some(after) => line..after,
                None => found.range.start..end,
            };
            let title = t!("editor.styles.fixes.remove");
            (title.into_owned(), gone, String::new())
        }
        What::Signs(Wrong::Open | Wrong::Close) => return None,
    })
}

impl Styles {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at the open sheets when nothing has changed for a while.
    fn look_soon(&self) {
        let mut seen = self.lock();
        seen.changes += 1;
        if std::mem::replace(&mut seen.is_looking, true) {
            return;
        }
        drop(seen);
        let own = self.clone();
        self.runtime.spawn(Box::pin(async move {
            loop {
                let before = own.lock().changes;
                own.runtime.timer(PAUSE).await;
                if own.lock().changes != before {
                    continue;
                }
                own.look();
                let mut seen = own.lock();
                if seen.changes == before {
                    seen.is_looking = false;
                    return;
                }
            }
        }));
    }

    fn look(&self) {
        let documents = &self.host.documents;
        let mut open = BTreeSet::new();
        for Document { path, language, .. } in documents.open_documents() {
            if !LANGUAGES.contains(&language.as_str()) {
                continue;
            }
            let Some(text) = documents.text(path.clone()) else {
                continue;
            };
            let found = match text.text.len() > LONGEST {
                true => Vec::new(),
                false => {
                    let sheet = sheet::read(&text.text, language == "scss");
                    checks::check(&text.text, &sheet)
                }
            };
            let found = found.iter().map(|found| diagnostic(&text.text, found));
            self.publish(&path, Some(text.version), found.collect());
            open.insert(path);
        }
        let before = std::mem::replace(&mut self.lock().published, open.clone());
        for closed in before.difference(&open) {
            self.publish(closed, None, Vec::new());
        }
    }

    /// An error is of a document that changed or of a project that closes: the next look says it again.
    fn publish(&self, path: &str, version: Option<u32>, found: Vec<Diagnostic>) {
        let diagnostics = &self.host.diagnostics;
        let _ = diagnostics.publish(PROVIDER.into(), path.into(), version, found);
    }

    /// The text of this version of a sheet, read; `None` for one that is another by now.
    fn read(&self, document: &Document) -> Option<(String, Sheet)> {
        let text = self.host.documents.text(document.path.clone())?;
        if text.version != document.version || text.text.len() > LONGEST {
            return None;
        }
        let sheet = sheet::read(&text.text, document.language == "scss");
        Some((text.text, sheet))
    }

    /// The sheets of the project that declare a name; `None` when no search answered: the next one who asks tries again.
    async fn find(&self) -> Option<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        let options = SearchOptions {
            directory: None,
            match_case: true,
            whole_word: false,
            regular_expression: true,
            files: FILES.map(str::to_owned).into(),
        };
        let started = self.search.start(SearchKind::Text, LINES, LIMIT, &options);
        let mut run = started.ok()?;
        let mut has_answered = false;
        while let Some(update) = run.next().await {
            match update {
                SearchUpdate::Results { results, .. } => {
                    paths.extend(results.into_iter().filter_map(|line| match line.target {
                        SearchTarget::Location(place) => Some(place.path),
                        SearchTarget::File(_) | SearchTarget::Command(_) => None,
                    }));
                }
                // A search that stopped at its limit has found something.
                SearchUpdate::Ended { result, .. } => {
                    has_answered |= result.is_ok() || !paths.is_empty();
                }
            }
        }
        has_answered.then_some(paths)
    }

    /// The names of every sheet but this one, by the path. The first time the whole project is read, later what changed.
    async fn names_beside(&self, path: &str) -> Vec<(String, Arc<[There]>)> {
        let is_known = self.lock().names.is_some();
        if !is_known {
            let Some(paths) = self.find().await else {
                return Vec::new();
            };
            self.lock().found(paths);
        }
        loop {
            let next = self.lock().next();
            let Some((wanted, change)) = next else {
                break;
            };
            let read = self.host.documents.read(wanted.clone()).await;
            let text = read.ok().filter(|text| text.len() <= LONGEST);
            let there = text.map(|text| declared(&wanted, &text));
            self.lock().read(wanted, change, there);
        }
        let seen = self.lock();
        let names = seen.names.iter().flatten();
        let others = names.filter(|(other, _)| *other != path);
        others
            .map(|(path, there)| (path.clone(), there.clone()))
            .collect()
    }

    /// A sheet changed, or is gone.
    fn changed(&self, path: &str) {
        let is_of_a_library = path.split('/').any(|part| part == "node_modules");
        if is_a_sheet(path) && !is_of_a_library {
            self.lock().changed(path.to_owned());
        }
    }

    async fn completions(&self, place: &Place) -> Option<Vec<CompletionItem>> {
        let (text, sheet) = self.read(&place.document)?;
        let caret = text::offset(&text, place.position);
        let mut all = names::declared(&text, &sheet);
        // A name that is written now is no name yet.
        all.retain(|named| !(named.range.start < caret && caret <= named.range.end));
        let mut origins = BTreeMap::new();
        for (path, there) in self.names_beside(&place.document.path).await {
            for there in there.iter() {
                origins.insert(all.len(), path.clone());
                all.push(there.named.clone());
            }
        }
        let origin_of = |item: &Item| {
            let Of::Named(kind) = item.what else {
                return None;
            };
            let found = all
                .iter()
                .position(|named| named.kind == kind && named.name == item.label);
            origins.get(&found?).cloned()
        };
        let is_scss = place.document.language == "scss";
        let (word, items) = complete::complete(&text, &sheet, caret, &all, is_scss)?;
        let items = items.into_iter().enumerate();
        let items = items.map(|(order, item)| CompletionItem {
            kind: match item.what {
                Of::Property => SymbolKind::Property,
                Of::Word => SymbolKind::EnumMember,
                Of::Function | Of::Named(Kind::Function | Kind::Mixin) => SymbolKind::Function,
                Of::Rule => SymbolKind::Keyword,
                Of::Named(Kind::Custom | Kind::Variable) => SymbolKind::Variable,
                Of::Named(Kind::Placeholder) => SymbolKind::Class,
            },
            origin: origin_of(&item),
            detail: item.detail,
            filter_text: None,
            sort_text: Some(format!("{order:04}")),
            edit: Some(CompletionEdit {
                new_text: item.written,
                insert: range_of(&text, &(word.start..caret)),
                replace: range_of(&text, &word),
            }),
            preselected: false,
            deprecated: false,
            data: String::new(),
            label: item.label,
        });
        Some(items.collect())
    }

    /// Where the name at a place is declared.
    async fn declarations(&self, place: &Place) -> Option<Vec<Location>> {
        let (text, sheet) = self.read(&place.document)?;
        let at = text::offset(&text, place.position);
        let (kind, range) = names::at(&text, &sheet, at)?;
        let name = &text[range.clone()];
        let is_it = |named: &Named| named.kind == kind && names::is_same(&named.name, name);
        let own = names::declared(&text, &sheet);
        let own: Vec<&Named> = own.iter().filter(|named| is_it(named)).collect();
        let here = |named: &Named| Location {
            path: place.document.path.clone(),
            range: range_of(&text, &named.range),
        };
        if kind != Kind::Custom {
            // The one before it has the value that is used.
            let before = own.iter().rfind(|named| named.range.end <= range.start);
            if let Some(named) = before.or(own.first()) {
                return Some(vec![here(named)]);
            }
        }
        let mut places: Vec<Location> = own.into_iter().map(here).collect();
        for (path, there) in self.names_beside(&place.document.path).await {
            let there = there.iter().filter(|there| is_it(&there.named));
            places.extend(there.map(|there| Location {
                path: path.clone(),
                range: there.range,
            }));
        }
        Some(places)
    }

    async fn says(&self, place: &Place) -> Option<HoverText> {
        let (text, sheet) = self.read(&place.document)?;
        let at = text::offset(&text, place.position);
        let said = |contents: String, range: &Offsets<usize>| HoverText {
            contents,
            range: Some(range_of(&text, range)),
        };
        if let Some((range, [ids, classes, elements])) = weight::at(&text, &sheet, at) {
            let weight = t!(
                "editor.styles.weight",
                ids = ids,
                classes = classes,
                elements = elements
            );
            let selector = &text[range.clone()];
            return Some(said(format!("```css\n{selector}\n```\n\n{weight}"), &range));
        }
        if let Some((kind, range)) = names::at(&text, &sheet, at) {
            let name = &text[range.clone()];
            let is_it = |named: &Named| named.kind == kind && names::is_same(&named.name, name);
            let mut all = names::declared(&text, &sheet);
            for (_, there) in self.names_beside(&place.document.path).await {
                all.extend(there.iter().map(|there| there.named.clone()));
            }
            let written = |named: &Named| match named.kind {
                Kind::Custom | Kind::Variable => format!("{}: {};", named.name, named.value),
                Kind::Mixin => format!("@mixin {}{}", named.name, named.value),
                Kind::Function => format!("@function {}{}", named.name, named.value),
                Kind::Placeholder => named.name.clone(),
            };
            let mut lines: Vec<String> = all.iter().filter(|it| is_it(it)).map(written).collect();
            lines.dedup();
            /// More values of one name are not read.
            const MOST: usize = 10;
            lines.truncate(MOST);
            let code = lines.join("\n");
            return (!lines.is_empty()).then(|| said(format!("```scss\n{code}\n```"), &range));
        }
        let declarations = sheet.declarations.iter();
        let declaration = declarations
            .filter(|it| it.block.is_some())
            .find(|it| it.name.start <= at && at <= it.name.end)?;
        let property = &text[declaration.name.clone()];
        if !table::is_known(property) {
            return None;
        }
        let words = table::words(property);
        let words = match words.is_empty() {
            true => String::new(),
            false => format!("\n\n{}", words.join(" · ")),
        };
        let page = format!(
            "https://developer.mozilla.org/docs/Web/CSS/{}",
            property.to_ascii_lowercase()
        );
        Some(said(
            format!("**{property}**{words}\n\n[MDN]({page})"),
            &declaration.name,
        ))
    }
}

impl DocumentHandler for Styles {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match &event {
            DocumentEvent::Opened(_) | DocumentEvent::Lost => self.look_soon(),
            DocumentEvent::Changed(change) => {
                self.changed(&change.path);
                self.look_soon();
            }
            DocumentEvent::Closed(path) => {
                self.changed(path);
                self.look_soon();
            }
            DocumentEvent::Saved(_)
            | DocumentEvent::IndentationChanged(_)
            | DocumentEvent::SelectionChanged(_) => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Styles {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match &event {
            ProjectEvent::FilesChanged(files) => {
                for file in files {
                    self.changed(&file.path);
                }
            }
            // The next one who asks reads all of it.
            ProjectEvent::Rescan(_) => self.lock().names = None,
            ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

/// The core asks only for the features of the manifest.
fn no<'a, T: Send + 'a>(function: &str) -> BoxFuture<'a, Result<T, ApiError>> {
    Box::pin(std::future::ready(Err(unexpected(function))))
}

fn unexpected(what: &str) -> ApiError {
    ApiError {
        code: "styles.unexpected-call".into(),
        place: what.into(),
        message: "the plugin has no such feature".into(),
        expected: "a feature of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

impl LanguageHandler for Styles {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            Ok(CompletionList {
                items: self.completions(&place).await.unwrap_or_default(),
                incomplete: false,
            })
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        let nothing_more = CompletionDetails {
            detail: None,
            documentation: None,
            additional_edits: Vec::new(),
        };
        Box::pin(std::future::ready(Ok(nothing_more)))
    }

    fn hover(&self, _: String, place: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async move { Ok(self.says(&place).await) })
    }

    fn locate(
        &self,
        _: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            match target {
                Target::Declaration => Ok(self.declarations(&place).await.unwrap_or_default()),
                _ => Err(unexpected("locate")),
            }
        })
    }

    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            let is_a_fix = kind.is_none_or(|kind| kind == CodeActionKind::QuickFix);
            let read = self.read(&document).filter(|_| is_a_fix);
            let Some((text, sheet)) = read else {
                return Ok(Vec::new());
            };
            let found = checks::check(&text, &sheet).into_iter();
            let here = found.filter(|found| touches(range_of(&text, &found.range), range));
            let fixes = here.filter_map(|found| fix(&text, &found));
            let actions = fixes.map(|(title, gone, new)| CodeAction {
                title,
                kind: CodeActionKind::QuickFix,
                preferred: true,
                data: format!("{} {} {new}", gone.start, gone.end),
            });
            Ok(actions.collect())
        })
    }

    fn resolve_code_action(
        &self,
        _provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            let mut parts = data.splitn(3, ' ');
            let mut number = || parts.next()?.parse::<usize>().ok();
            let (Some(start), Some(end)) = (number(), number()) else {
                return Err(unexpected("resolve-code-action"));
            };
            let new_text = parts.next().unwrap_or_default().to_owned();
            // The core refuses the edits of another version.
            let text = self.host.documents.text(document.path.clone());
            let text = text.map(|text| text.text).unwrap_or_default();
            Ok(vec![DocumentEdits {
                path: document.path,
                version: Some(document.version),
                edits: vec![TextEdit {
                    range: range_of(&text, &(start..end)),
                    new_text,
                }],
            }])
        })
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        no("signatures")
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        no("prepare-rename")
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        no("rename")
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        no("format")
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        no("document-symbols")
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        no("line-marks")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    fn known(seen: &Seen) -> Vec<&str> {
        let names = seen.names.iter().flatten();
        names.map(|(path, _)| path.as_str()).collect()
    }

    /// L21: a question may be dropped between two sheets, or while one is read: the next question reads the rest. A sheet
    /// that changed while it was read is read again, and one without names is not kept.
    #[test]
    fn l21_a_question_that_is_dropped_loses_no_sheet() {
        let mut seen = Seen::default();
        seen.found(found(&["a.scss", "b.scss", "c.scss"]));
        let read = |seen: &mut Seen, (path, change): (String, u64), text: &str| {
            let there = declared(&path, text);
            seen.read(path, change, Some(there));
        };
        let first = seen.next().expect("a sheet");
        read(&mut seen, first, "$a: 1;");
        // This one was asked for, and nobody waits for the answer any more.
        let dropped = seen.next().expect("a sheet");
        assert_eq!(dropped.0, "b.scss");
        // Somebody else who asked found the same.
        seen.found(found(&["a.scss"]));
        let again = seen.next().expect("a sheet");
        assert_eq!(again, dropped);

        seen.changed("b.scss".into());
        read(&mut seen, again, "$old: 1;");
        assert_eq!(known(&seen), ["a.scss"], "it changed meanwhile");
        let changed = seen.next().expect("a sheet");
        assert_eq!(changed.0, "b.scss");
        read(&mut seen, changed, "$b: 1;");
        let last = seen.next().expect("a sheet");
        read(&mut seen, last, ".c {}");
        assert_eq!(seen.next(), None);
        assert_eq!(known(&seen), ["a.scss", "b.scss"]);
        // The names of a sheet go with their declarations.
        seen.changed("a.scss".into());
        let changed = seen.next().expect("a sheet");
        read(&mut seen, changed, ".a {}");
        assert_eq!(known(&seen), ["b.scss"]);
    }
}
