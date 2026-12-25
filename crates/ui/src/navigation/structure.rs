//! The tool window Structure (UI-2): the symbols of the document in front as a tree. The window asks for them when the
//! person goes to another document, and after a pause when the text changes; the question before is dropped, which
//! cancels it. The symbol with the caret stands out and is selected in sight, Enter and a double click go to a symbol.
//! Nothing waits for the provider (AR-4): the content is what was answered last.
//!
//! Until the window is shown for the first time nothing is asked: the first request for its content asks for the
//! symbols, and from then on the window follows the person. The rules are the ones of `main`
//! (`crates/ui/src/navigation/structure.rs`).

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    Answer, Calls, ErrorCode, Runtime, SettingsStore,
    api::{
        code_insight::Member,
        documents::Document,
        errors::ApiError,
        languages::{DocumentSymbol, Feature},
        positions,
        text::{Position, Span},
        tool_windows::{ToolWindows, TreeNode},
    },
    documents::DocumentStore,
};

use super::{
    STRUCTURE, UserPlace, icon_of,
    options::Options,
    symbols::{Above, SymbolTree},
};
use crate::{
    bell::{Bell, Inbox},
    editor::language::ask::{Question, Questions},
    project::Project,
};

/// How long the text has to stay as it is before the symbols are asked for again.
pub const PAUSE: Duration = Duration::from_millis(300);

/// How many types of a document are asked what they have from above: a question for each one.
const MOST_TYPES: usize = 50;

/// The id of the node that says why there are no symbols.
const NOTE: &str = "note";

/// What the window shows: written in the main thread, read by the handler of the plugin.
#[derive(Default)]
pub(super) struct Shown {
    path: Option<String>,
    symbols: Symbols,
    /// The deepest symbol with the caret.
    with_caret: Option<usize>,
    /// The window asked for its content once: from then on it follows the person.
    is_wanted: bool,
    /// A newer text than the one of the symbols is known, and nobody asked for its symbols.
    is_stale: bool,
    /// The order of the symbols and what follows what (N37).
    pub(super) options: Options,
    /// The symbol that a person selected in the window, for the caret to go to.
    to_source: Option<String>,
}

impl Shown {
    /// A person selected a symbol in the window. Whether the caret goes there.
    pub fn selected(&mut self, id: String) -> bool {
        let goes = self.options.to_source;
        self.to_source = goes.then_some(id);
        goes
    }

    /// The window asks for its content. Whether the symbols have to be asked for now.
    pub fn asked(&mut self) -> bool {
        self.is_wanted = true;
        std::mem::take(&mut self.is_stale)
    }
}

/// The symbols of a document, or why there are none.
#[derive(Clone, Debug, Default)]
pub enum Symbols {
    /// No document is open.
    #[default]
    Nothing,
    /// The first answer for the document is awaited.
    Asking,
    Found {
        version: u32,
        tree: Arc<SymbolTree>,
    },
    /// Why there are none, for the person.
    Note(String),
}

impl Symbols {
    /// What the person reads instead of the symbols.
    pub fn note(&self) -> Option<String> {
        Some(match self {
            Self::Nothing => t!("structure.no_document").into_owned(),
            Self::Asking => t!("structure.asking").into_owned(),
            Self::Note(note) => note.clone(),
            Self::Found { .. } => return None,
        })
    }

    pub fn tree(&self) -> Option<&Arc<SymbolTree>> {
        match self {
            Self::Found { tree, .. } => Some(tree),
            Self::Nothing | Self::Asking | Self::Note(_) => None,
        }
    }

    /// Whether nothing more comes for a question that wanted this.
    pub fn is_whole(&self, above: Above) -> bool {
        self.tree().is_none_or(|tree| tree.above() == above)
    }

    /// What a provider answered.
    fn of_answer(
        document: &Document,
        documents: &DocumentStore,
        answer: Result<Option<Answer<Vec<DocumentSymbol>>>, ApiError>,
    ) -> Self {
        match answer {
            Ok(Some(answer)) => {
                let open = documents.get(&document.path);
                let open = open.filter(|open| open.document.version == document.version);
                let tree = match open {
                    Some(open) => SymbolTree::of_text(answer.value, &open.text.text()),
                    None => SymbolTree::new(answer.value),
                };
                Self::Found {
                    version: document.version,
                    tree: Arc::new(tree),
                }
            }
            Ok(None) => Self::Note(t!("structure.no_symbols").into_owned()),
            Err(error) => Self::Note(note_of(&error, &document.language)),
        }
    }
}

/// Why there are no symbols, for the person.
fn note_of(error: &ApiError, language: &str) -> String {
    if error.code == ErrorCode::LanguagesNoProvider.as_str() {
        return t!("structure.no_provider", language = language).into_owned();
    }
    if error.code == ErrorCode::CallTimeout.as_str() {
        return t!("structure.timeout").into_owned();
    }
    t!("structure.failed", reason = error.message).into_owned()
}

/// Follows where the person is and keeps what the window shows.
pub struct Structure {
    calls: Calls,
    documents: DocumentStore,
    settings: SettingsStore,
    runtime: Arc<dyn Runtime>,
    tool_windows: Arc<dyn ToolWindows>,
    shown: Arc<Mutex<Shown>>,
    /// The window asks for symbols that nobody asked for.
    demands: Inbox<()>,
    place: Option<UserPlace>,
    /// The document and the version that were asked for last.
    asked: Option<(String, u32)>,
    questions: Questions<Symbols>,
    /// Dropping it cancels the question.
    asking: Option<(Question, Document)>,
}

impl Structure {
    pub(super) fn new(
        project: &Project,
        shown: Arc<Mutex<Shown>>,
        demands: Inbox<()>,
        bell: &Bell,
    ) -> Self {
        Self {
            questions: Questions::new(project.runtime.clone(), bell),
            calls: project.calls.clone(),
            documents: project.documents.store().clone(),
            settings: project.settings.clone(),
            runtime: project.runtime.clone(),
            tool_windows: project.host.tool_windows.clone(),
            shown,
            demands,
            place: None,
            asked: None,
            asking: None,
        }
    }

    /// The symbols of a version of a document, if they are known: File Structure does not ask again.
    pub(super) fn symbols_of(&self, document: &Document) -> Option<Arc<SymbolTree>> {
        let shown = lock(&self.shown);
        if shown.path.as_deref() != Some(&document.path) {
            return None;
        }
        match &shown.symbols {
            Symbols::Found { version, tree } if *version == document.version => Some(tree.clone()),
            _ => None,
        }
    }

    /// Asks for the symbols of a document for somebody else than the window: they are among the [`Self::answers`], and once
    /// more with what the types have from above when that is wanted.
    pub(super) fn ask_once(&mut self, document: &Document, above: Above) -> Question {
        self.question(document.clone(), None, above)
    }

    /// The symbols that came and are not the window's.
    pub(super) fn answers(&mut self) -> Vec<(u64, Symbols)> {
        let mut others = Vec::new();
        for (id, symbols) in self.questions.drain() {
            let asked = self.asking.as_ref().filter(|(asking, _)| asking.is(id));
            let Some(document) = asked.map(|(_, document)| document.clone()) else {
                others.push((id, symbols));
                continue;
            };
            if symbols.is_whole(lock(&self.shown).options.above) {
                self.asking = None;
            }
            self.answered(&document, symbols);
        }
        others
    }

    /// Where the person is now, or that no document is open. Cheap when nothing changed.
    pub(super) fn follow(&mut self, place: Option<UserPlace>) {
        let is_demanded = !self.demands.drain().is_empty();
        self.follow_the_options();
        if place != self.place {
            self.moved(place);
        }
        // The window is shown and its symbols are older than the text.
        if is_demanded
            && let Some(place) = &self.place
            && !self.is_asked(&place.document)
        {
            self.ask(place.document.clone(), None);
        }
    }

    /// Another order of the symbols is seen at once.
    fn follow_the_options(&mut self) {
        let options = Options::read(&self.settings);
        let before = std::mem::replace(&mut lock(&self.shown).options, options);
        if before.above != options.above
            && lock(&self.shown).is_wanted
            && let Some(place) = &self.place
        {
            self.ask(place.document.clone(), None);
        }
        if before != options {
            self.refresh();
        }
    }

    /// Where the caret has to go: a person selected a symbol in the window (NV-85).
    pub(super) fn take_the_place_to_show(&self) -> Option<(String, Position)> {
        let mut shown = lock(&self.shown);
        let id = shown.to_source.take()?;
        place_of(&shown, &id)
    }

    /// The document and the symbols that the window shows.
    pub(super) fn shown_symbols(&self) -> Option<(String, Arc<SymbolTree>)> {
        let shown = lock(&self.shown);
        shown.path.clone().zip(shown.symbols.tree().cloned())
    }

    /// Where a symbol of the window is.
    pub(super) fn place_of(&self, id: &str) -> Option<(String, Position)> {
        place_of(&lock(&self.shown), id)
    }

    fn is_asked(&self, document: &Document) -> bool {
        let asked = self.asked.as_ref();
        asked.is_some_and(|(path, version)| *path == document.path && *version == document.version)
    }

    fn moved(&mut self, place: Option<UserPlace>) {
        let before = std::mem::replace(&mut self.place, place.clone());
        let Some(place) = place else {
            self.asking = None;
            self.asked = None;
            // A window that is shown asks for its content again, and follows the person from then on.
            let mut shown = lock(&self.shown);
            *shown = Shown {
                options: shown.options,
                ..Shown::default()
            };
            drop(shown);
            return self.refresh();
        };
        let document = &place.document;
        let is_another = before.is_none_or(|before| before.document.path != document.path);
        let is_asked = self.is_asked(document);
        let is_wanted = {
            let mut shown = lock(&self.shown);
            if is_another {
                shown.path = Some(document.path.clone());
                shown.symbols = Symbols::Asking;
            }
            shown.is_stale = !shown.is_wanted && !is_asked;
            shown.is_wanted
        };
        match (is_wanted, is_another, is_asked) {
            // Nobody looks yet: the window asks when it is shown.
            (false, _, _) => self.asking = None,
            (true, true, _) => self.ask(document.clone(), None),
            (true, false, false) => self.ask(document.clone(), Some(PAUSE)),
            (true, false, true) => {}
        }
        if self.find_caret() || is_another {
            self.refresh();
        }
    }

    /// Asks for the symbols, after a pause if there is one. The question that was waiting is dropped.
    fn ask(&mut self, document: Document, pause: Option<Duration>) {
        self.asked = Some((document.path.clone(), document.version));
        let above = lock(&self.shown).options.above;
        let question = self.question(document.clone(), pause, above);
        self.asking = Some((question, document));
    }

    fn question(&mut self, document: Document, pause: Option<Duration>, above: Above) -> Question {
        let (calls, runtime) = (self.calls.clone(), self.runtime.clone());
        let documents = self.documents.clone();
        self.questions.ask(move |say| async move {
            if let Some(pause) = pause {
                runtime.timer(pause).await;
            }
            // Now, not before the pause: the request takes its place among the events of the document.
            let answer = match calls.document_symbols(&document) {
                Ok(request) => request.await,
                Err(error) => Err(error),
            };
            let symbols = Symbols::of_answer(&document, &documents, answer);
            match symbols.tree() {
                Some(tree) if above != Above::Hidden => {
                    // Its own symbols are there at once.
                    say.say(symbols.clone());
                    let found = from_above(&calls, &document, tree).await;
                    Symbols::Found {
                        version: document.version,
                        tree: Arc::new(tree.with_members(found, above)),
                    }
                }
                _ => symbols,
            }
        })
    }

    fn answered(&mut self, document: &Document, symbols: Symbols) {
        {
            let mut shown = lock(&self.shown);
            if shown.path.as_deref() != Some(&document.path) {
                return; // the person is elsewhere already
            }
            let wanted = shown.options.above;
            let before = shown.symbols.tree();
            let before = before.filter(|before| before.above() == wanted).cloned();
            shown.symbols = match (symbols, before) {
                // What the types had from above stays until it is known again.
                (Symbols::Found { version, tree }, Some(before)) if tree.above() != wanted => {
                    let tree = Arc::new(tree.as_before(&before));
                    Symbols::Found { version, tree }
                }
                (symbols, _) => symbols,
            };
        }
        self.find_caret();
        self.refresh();
    }

    /// Finds the symbol with the caret again. Whether it is another one.
    fn find_caret(&mut self) -> bool {
        let mut shown = lock(&self.shown);
        let caret = self.place.as_ref().map(|place| place.caret);
        let found = match (shown.symbols.tree(), caret) {
            (Some(tree), Some(caret)) => tree.innermost(caret),
            _ => None,
        };
        let is_other = shown.with_caret != found;
        shown.with_caret = found;
        is_other
    }

    /// Asks the window for its content again; the row of the symbol with the caret is selected and in sight, unless the
    /// person does not want it to follow the caret (NV-85).
    fn refresh(&self) {
        // Without the window, which may be gone with its plugin, nobody is to be told.
        let _ = self.tool_windows.refresh(STRUCTURE.into(), None);
        let with_caret = {
            let shown = lock(&self.shown);
            let tree = shown.symbols.tree();
            let with_caret = shown.with_caret.filter(|_| shown.options.from_source);
            with_caret
                .zip(tree)
                .map(|(index, tree)| tree.id(index).to_owned())
        };
        if let Some(id) = with_caret {
            let _ = self.tool_windows.select(STRUCTURE.into(), id);
        }
    }
}

/// What the types of a document have from the types above them. A type whose question fails has nothing from there.
async fn from_above(
    calls: &Calls,
    document: &Document,
    tree: &SymbolTree,
) -> Vec<(usize, Vec<Member>)> {
    let mut found = Vec::new();
    if !calls.has_feature(&document.language, Feature::Members) {
        return found;
    }
    for index in tree.types().take(MOST_TYPES) {
        let name = tree.symbol(index).selection.start;
        let Ok(request) = calls.inherited_members(document, name) else {
            continue;
        };
        if let Ok(Some(answer)) = request.await
            && !answer.value.is_empty()
        {
            found.push((index, answer.value));
        }
    }
    found
}

/// The nodes of a level of the window.
pub(super) fn nodes(shown: &Shown, parent: Option<&str>) -> Vec<TreeNode> {
    let Some(tree) = shown.symbols.tree() else {
        // A level of the symbols that were there before: they are gone.
        return match (parent, shown.symbols.note()) {
            (None, Some(note)) => vec![TreeNode::new(NOTE, note)],
            _ => Vec::new(),
        };
    };
    let level = match parent {
        None => tree.top(),
        Some(parent) => match tree.find(parent) {
            Some(parent) => tree.children(parent),
            None => &[],
        },
    };
    let order = shown.options.order;
    let nodes = order.of(tree, level).into_iter().map(|index| {
        let symbol = tree.symbol(index);
        let has_children = !order.of(tree, tree.children(index)).is_empty();
        let matches = match shown.with_caret == Some(index) {
            true => vec![Span {
                start: 0,
                end: positions::utf16_len(&symbol.name),
            }],
            false => Vec::new(),
        };
        TreeNode {
            matches,
            detail: match shown.options.above {
                Above::Grouped => symbol.detail.clone(),
                _ => detail_of(tree, index),
            },
            icon: Some(icon_of(symbol.kind)),
            expandable: has_children,
            expanded: has_children,
            ..TreeNode::new(tree.id(index), symbol.name.clone())
        }
    });
    nodes.collect()
}

pub(super) fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What stands after the name: the type that declares it, for a member from above.
pub(super) fn detail_of(tree: &SymbolTree, index: usize) -> Option<String> {
    let of_type = tree.declared_by(index).map(str::to_owned);
    of_type.or_else(|| tree.symbol(index).detail.clone())
}

/// Where a node of the window goes: the document and the start of the name of the symbol.
pub(super) fn place_of(shown: &Shown, id: &str) -> Option<(String, Position)> {
    let tree = shown.symbols.tree()?;
    tree.place(tree.find(id)?, shown.path.as_deref()?)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{icons::Icon, languages::SymbolKind, text::Range, texts::Label};

    use super::*;

    fn tree() -> Arc<SymbolTree> {
        let symbol = |name: &str, kind, depth, line| {
            let range = Range::new(Position::new(line, 0), Position::new(line + 1, 0));
            DocumentSymbol {
                name: name.into(),
                detail: (kind == SymbolKind::Method).then(|| "(): void".to_owned()),
                kind,
                depth,
                range,
                selection: Range::at(Position::new(line, 2)),
            }
        };
        Arc::new(SymbolTree::new(vec![
            symbol("Меню👋", SymbolKind::Class, 0, 0),
            symbol("open", SymbolKind::Method, 1, 0),
            symbol("main", SymbolKind::Function, 0, 5),
        ]))
    }

    #[test]
    fn rs1_ui2_a_level_of_the_window_is_the_symbols_at_its_depth() {
        let tree = tree();
        let shown = Shown {
            path: Some("a.ts".into()),
            symbols: Symbols::Found {
                version: 1,
                tree: tree.clone(),
            },
            with_caret: Some(0),
            ..Shown::default()
        };
        let top = nodes(&shown, None);
        let labels: Vec<_> = top.iter().map(|node| node.label.clone()).collect();
        assert_eq!(labels, [Label::from("Меню👋"), Label::from("main")]);
        assert!(top[0].expandable && top[0].expanded);
        assert!(!top[1].expandable);
        assert_eq!(top[0].icon, Some(Icon::Symbol(SymbolKind::Class)));
        // Six units of UTF-16: four letters and a pair of surrogates.
        assert_eq!(top[0].matches, [Span { start: 0, end: 6 }]);
        assert_eq!(top[1].matches, []);
        let inside = nodes(&shown, Some(&top[0].id));
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].detail.as_deref(), Some("(): void"));
        assert_eq!(nodes(&shown, Some("gone")), []);
        assert_eq!(
            place_of(&shown, &inside[0].id),
            Some(("a.ts".to_owned(), Position::new(0, 2)))
        );
    }

    #[test]
    fn rs1_ui2_without_symbols_the_window_says_why() {
        let shown = Shown::default();
        let note = nodes(&shown, None);
        assert_eq!(note.len(), 1);
        assert_eq!(
            note[0].label,
            Label::from("Open a file to see its structure")
        );
        assert_eq!(nodes(&shown, Some("Class:Menu")), []);
        assert_eq!(place_of(&shown, NOTE), None);
    }
}
