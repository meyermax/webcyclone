//! The tool window Structure (UI-2): the symbols of the active document as a tree. The window asks for them
//! when the user goes to another document, and after a pause when the text changes; the request before is
//! dropped, which cancels it. The symbol with the caret stands out and is selected in sight, Enter and a
//! double click go to a symbol. Nothing waits for the provider (AR-4): the content is what was answered last.
//!
//! Until the window is shown for the first time nothing is asked: the first request for its content asks
//! for the symbols, and from then on the window follows the user.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use async_channel::Receiver;
use gpui_kit::{Context, Task};
use rust_i18n::t;
use webcyclone_core::{
    Answer, Calls, ErrorCode,
    api::{
        documents::Document,
        errors::ApiError,
        icons::Icon,
        languages::DocumentSymbol,
        positions,
        text::{Position, Span},
        tool_windows::{ToolWindows, TreeNode},
    },
};

use super::{STRUCTURE, UserPlace, symbols::SymbolTree};

/// How long the text has to stay as it is before the symbols are asked for again.
pub(crate) const PAUSE: Duration = Duration::from_millis(300);

/// The id of the node that says why there are no symbols.
const NOTE: &str = "note";

/// What the window shows: written in the main thread, read by the handler of the plugin.
#[derive(Default)]
pub(crate) struct Shown {
    path: Option<String>,
    symbols: Symbols,
    /// The deepest symbol with the caret.
    with_caret: Option<usize>,
    /// The window asked for its content once: from then on it follows the user.
    is_wanted: bool,
    /// A newer text than the one of the symbols is known, and nobody asked for its symbols.
    is_stale: bool,
}

impl Shown {
    /// The window asks for its content. Returns whether the symbols have to be asked for now.
    pub(crate) fn asked(&mut self) -> bool {
        self.is_wanted = true;
        std::mem::take(&mut self.is_stale)
    }
}

/// The symbols of a document, or why there are none.
#[derive(Clone, Debug, Default)]
pub(crate) enum Symbols {
    /// No document is open.
    #[default]
    Nothing,
    /// The first answer for the document is awaited.
    Asking,
    Found {
        version: u32,
        tree: Arc<SymbolTree>,
    },
    /// Why there are none, for the user.
    Note(String),
}

impl Symbols {
    /// What the user reads instead of the symbols.
    pub(crate) fn note(&self) -> Option<String> {
        Some(match self {
            Self::Nothing => t!("structure.no_document").into_owned(),
            Self::Asking => t!("structure.asking").into_owned(),
            Self::Note(note) => note.clone(),
            Self::Found { .. } => return None,
        })
    }

    pub(crate) fn tree(&self) -> Option<&Arc<SymbolTree>> {
        match self {
            Self::Found { tree, .. } => Some(tree),
            Self::Nothing | Self::Asking | Self::Note(_) => None,
        }
    }

    /// What a provider answered.
    pub(crate) fn of_answer(
        document: &Document,
        answer: Result<Option<Answer<Vec<DocumentSymbol>>>, ApiError>,
    ) -> Self {
        match answer {
            Ok(Some(answer)) => Self::Found {
                version: document.version,
                tree: Arc::new(SymbolTree::new(answer.value)),
            },
            Ok(None) => Self::Note(t!("structure.no_symbols").into_owned()),
            Err(error) => Self::Note(note_of(&error, &document.language)),
        }
    }
}

/// Why there are no symbols, for the user.
fn note_of(error: &ApiError, language: &str) -> String {
    if error.code == ErrorCode::LanguagesNoProvider.as_str() {
        return t!("structure.no_provider", language = language).into_owned();
    }
    if error.code == ErrorCode::CallTimeout.as_str() {
        return t!("structure.timeout").into_owned();
    }
    t!("structure.failed", reason = error.message).into_owned()
}

/// What a test sees of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureState {
    /// The document.
    pub path: Option<String>,
    /// The names of the symbols, each after as many spaces as it is deep.
    pub symbols: Vec<String>,
    /// The symbol with the caret.
    pub with_caret: Option<String>,
    pub note: Option<String>,
}

/// Follows where the user is and keeps what the window shows.
pub(crate) struct Follower {
    calls: Calls,
    tool_windows: Arc<dyn ToolWindows>,
    shown: Arc<Mutex<Shown>>,
    place: Option<UserPlace>,
    /// The document and the version that were asked for last.
    asked: Option<(String, u32)>,
    /// Dropping it drops the request.
    asking: Option<Task<()>>,
    _demands: Task<()>,
}

impl Follower {
    /// `demands` come when the window asks for symbols that nobody asked for.
    pub(crate) fn new(
        calls: Calls,
        tool_windows: Arc<dyn ToolWindows>,
        shown: Arc<Mutex<Shown>>,
        demands: Receiver<()>,
        cx: &mut Context<Self>,
    ) -> Self {
        let demands = cx.spawn(async move |this, cx| {
            while demands.recv().await.is_ok() {
                if this.update(cx, Self::demanded).is_err() {
                    return;
                }
            }
        });
        Self {
            calls,
            tool_windows,
            shown,
            place: None,
            asked: None,
            asking: None,
            _demands: demands,
        }
    }

    /// The window is shown and its symbols are older than the text.
    fn demanded(&mut self, cx: &mut Context<Self>) {
        let Some(place) = &self.place else {
            return;
        };
        if !self.is_asked(&place.document) {
            self.ask(place.document.clone(), None, cx);
        }
    }

    fn is_asked(&self, document: &Document) -> bool {
        let asked = self.asked.as_ref();
        asked.is_some_and(|(path, version)| *path == document.path && *version == document.version)
    }

    /// The symbols of a version of a document, if they are known: File Structure does not ask again.
    pub(crate) fn symbols_of(&self, document: &Document) -> Option<Arc<SymbolTree>> {
        let shown = lock(&self.shown);
        if shown.path.as_deref() != Some(&document.path) {
            return None;
        }
        match &shown.symbols {
            Symbols::Found { version, tree } if *version == document.version => Some(tree.clone()),
            _ => None,
        }
    }

    pub(crate) fn state(&self) -> StructureState {
        let shown = lock(&self.shown);
        let tree = shown.symbols.tree();
        let symbols = tree.map_or_else(Vec::new, |tree| {
            let names = (0..tree.len()).map(|index| {
                let indent = " ".repeat(tree.depth(index));
                format!("{indent}{}", tree.symbol(index).name)
            });
            names.collect()
        });
        let with_caret = shown.with_caret.zip(tree);
        StructureState {
            path: shown.path.clone(),
            symbols,
            with_caret: with_caret.map(|(index, tree)| tree.symbol(index).name.clone()),
            note: shown.symbols.note(),
        }
    }

    pub(crate) fn moved(&mut self, place: Option<UserPlace>, cx: &mut Context<Self>) {
        if place == self.place {
            return;
        }
        let before = std::mem::replace(&mut self.place, place.clone());
        let Some(place) = place else {
            self.asking = None;
            self.asked = None;
            *lock(&self.shown) = Shown::default();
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
            (true, true, _) => self.ask(document.clone(), None, cx),
            (true, false, false) => self.ask(document.clone(), Some(PAUSE), cx),
            (true, false, true) => {}
        }
        if self.find_caret() || is_another {
            self.refresh();
        }
    }

    /// Asks for the symbols, after a pause if there is one. The request that was waiting is dropped.
    fn ask(&mut self, document: Document, pause: Option<Duration>, cx: &mut Context<Self>) {
        self.asked = Some((document.path.clone(), document.version));
        let calls = self.calls.clone();
        let asking = cx.spawn(async move |this, cx| {
            if let Some(pause) = pause {
                cx.background_executor().timer(pause).await;
            }
            // Now, not before the pause: the request takes its place among the events of the document.
            let answer = match calls.document_symbols(&document) {
                Ok(request) => request.await,
                Err(error) => Err(error),
            };
            let symbols = Symbols::of_answer(&document, answer);
            // The window may be gone.
            let _ = this.update(cx, |this, _| this.answered(&document, symbols));
        });
        self.asking = Some(asking);
    }

    fn answered(&mut self, document: &Document, symbols: Symbols) {
        {
            let mut shown = lock(&self.shown);
            if shown.path.as_deref() != Some(&document.path) {
                return; // the user is elsewhere already
            }
            shown.symbols = symbols;
        }
        self.find_caret();
        self.refresh();
    }

    /// Finds the symbol with the caret again. Returns whether it is another one.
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

    /// Asks the window for its content again; the row of the symbol with the caret is selected and in sight.
    fn refresh(&self) {
        // Without the window, which may be gone with its plugin, nobody is to be told.
        let _ = self.tool_windows.refresh(STRUCTURE.into(), None);
        let with_caret = {
            let shown = lock(&self.shown);
            let tree = shown.symbols.tree();
            shown
                .with_caret
                .zip(tree)
                .map(|(index, tree)| tree.id(index).to_owned())
        };
        if let Some(id) = with_caret {
            let _ = self.tool_windows.select(STRUCTURE.into(), id);
        }
    }
}

/// The nodes of a level of the window.
pub(crate) fn nodes(shown: &Shown, parent: Option<&str>) -> Vec<TreeNode> {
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
    let nodes = level.iter().map(|&index| {
        let symbol = tree.symbol(index);
        let has_children = !tree.children(index).is_empty();
        let matches = match shown.with_caret == Some(index) {
            true => vec![Span {
                start: 0,
                end: positions::utf16_len(&symbol.name),
            }],
            false => Vec::new(),
        };
        TreeNode {
            matches,
            detail: symbol.detail.clone(),
            icon: Some(Icon::Symbol(symbol.kind)),
            expandable: has_children,
            expanded: has_children,
            ..TreeNode::new(tree.id(index), symbol.name.clone())
        }
    });
    nodes.collect()
}

pub(crate) fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a node of the window goes: the document and the start of the name of the symbol.
pub(crate) fn place_of(shown: &Shown, id: &str) -> Option<(String, Position)> {
    let tree = shown.symbols.tree()?;
    let symbol = tree.symbol(tree.find(id)?);
    Some((shown.path.clone()?, symbol.selection.start))
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{languages::SymbolKind, text::Range};

    use webcyclone_core::api::texts::Label;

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
    fn ui2_a_level_of_the_window_is_the_symbols_at_its_depth() {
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
    fn ui2_without_symbols_the_window_says_why() {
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
