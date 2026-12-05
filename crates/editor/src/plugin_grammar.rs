//! The colours of a language of a plugin (PL-11, AR-4, AR-5, UI-5, docs/decisions/0080).
//!
//! The grammar of a plugin is code of its author: it runs in the host of plugins, in WASM, on a thread of its own;
//! the application connects it ([`Grammars`], `connect_grammars`). The editor gives such a document a highlighter
//! of its own through the public factory of gpui-kit ([`PluginHighlighter`]): an edit goes to the grammar with the
//! text, the colours come back as data and are applied when they are ready; meanwhile the text shows the colours
//! it had, moved by the edits. Typing never waits for the grammar (AR-4).
//!
//! The colours are the names of the captures of the query of the plugin (`keyword`, `string.special`): the theme
//! turns them into styles when the text is drawn, as for the built-in grammars, so another theme colours the text
//! anew (UI-5); a name the theme does not know has no colour. Where captures overlap, the later one wins property
//! by property, as in the highlighter of gpui-kit.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    future::Future,
    ops::Range,
    pin::Pin,
    rc::{Rc, Weak},
    sync::Arc,
};

use gpui_kit::{
    AsyncApp, Context, HighlightStyle, SharedString, Task, WeakEntity, Window,
    component::input::{
        EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope,
        RopeExt as _,
    },
};
use webcyclone_core::{
    ContributionId,
    api::{errors::ApiError, languages::Language},
};

/// The grammars of the languages of plugins: the host of plugins, which the application connects.
pub trait Grammars: Send + Sync {
    /// A session of the grammar of `language`, contributed by `plugin` as `contribution`, for one document: an
    /// instance of its own. `None` when the language has no grammar or its plugin no folder. Returns at once.
    fn open(
        &self,
        plugin: &str,
        contribution: ContributionId,
        language: &Language,
    ) -> Option<Box<dyn GrammarSession>>;
}

/// The grammar of one document. Dropped, its instance ends.
pub trait GrammarSession {
    /// The colours of `text`, which is the text before after `edits`; without edits a new text. The answer
    /// comes when the grammar is done; a grammar that failed answers with its error.
    fn colour(&self, edits: Vec<TextChange>, text: String) -> ColoursFuture;
}

/// What a grammar answers: awaited on the thread of the window, never waited for by it.
pub type ColoursFuture = Pin<Box<dyn Future<Output = Result<Colours, ApiError>>>>;

/// An edit of a text, as the grammar takes it: byte offsets, rows from zero and columns in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start: (usize, usize),
    pub old_end: (usize, usize),
    pub new_end: (usize, usize),
}

impl From<InputEdit> for TextChange {
    fn from(edit: InputEdit) -> Self {
        let point = |point: gpui_kit::component::input::Point| (point.row, point.column);
        Self {
            start_byte: edit.start_byte,
            old_end_byte: edit.old_end_byte,
            new_end_byte: edit.new_end_byte,
            start: point(edit.start_position),
            old_end: point(edit.old_end_position),
            new_end: point(edit.new_end_position),
        }
    }
}

impl TextChange {
    /// Where an offset of the text before is in the text after; an offset inside the replaced text goes to
    /// its start, or to its end when it ends something.
    fn moved(&self, offset: usize, is_end: bool) -> usize {
        if offset < self.start_byte {
            offset
        } else if offset >= self.old_end_byte {
            offset - self.old_end_byte + self.new_end_byte
        } else if is_end {
            self.new_end_byte
        } else {
            self.start_byte
        }
    }

    /// Where a line of the text before is in the text after: an edit at the very start of a line moves it too.
    fn moved_line(&self, line: usize) -> usize {
        if line < self.start.0 || (line == self.start.0 && self.start.1 > 0) {
            line
        } else if line >= self.old_end.0 {
            line - self.old_end.0 + self.new_end.0
        } else {
            self.new_end.0
        }
    }
}

/// The colours of a text: runs of bytes apart, each with the captures that cover it, the one that wins last.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    /// The names of the captures of the query by their index.
    pub captures: Arc<[String]>,
    /// Where the runs replace the ones of the text before: byte ranges of this text, in order, apart.
    pub regions: Vec<Range<usize>>,
    /// The lists of captures the runs name.
    pub lists: Vec<Vec<u32>>,
    /// Runs in order, apart, inside the regions: start, end, the index of its list.
    pub runs: Vec<(usize, usize, u32)>,
    /// The lines that fold, first and last, when the grammar has a query of folds: the folds of the nodes that
    /// meet the regions.
    pub folds: Option<Vec<(usize, usize)>>,
}

/// A run of bytes and its list of captures, an index of [`Colouring::lists`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    start: usize,
    end: usize,
    list: u32,
}

/// The highlighter of a document in a language of a plugin with a grammar.
pub(crate) struct PluginHighlighter {
    name: SharedString,
    colouring: Rc<RefCell<Colouring>>,
    /// Asks the grammar while the highlighter is there.
    task: Option<Task<()>>,
    kick: async_channel::Sender<()>,
    kicked: Option<async_channel::Receiver<()>>,
}

/// What the highlighter knows of the colours.
struct Colouring {
    /// `None` once the grammar failed: the text has no colours.
    session: Option<Box<dyn GrammarSession>>,
    captures: Arc<[String]>,
    /// The lists of captures, each once.
    lists: Vec<Box<[u32]>>,
    known: HashMap<Box<[u32]>, u32>,
    runs: Vec<Run>,
    folds: Vec<FoldRange>,
    /// The text as the editor has it now.
    text: Rope,
    /// The edits since the last request: the next one sends them.
    pending: Vec<TextChange>,
    /// The next request sends the text whole, as a new one.
    fresh: bool,
    /// While a request is out: the edits made after it, through which its answer is moved.
    out: Option<Vec<TextChange>>,
}

impl PluginHighlighter {
    pub(crate) fn new(name: SharedString, session: Box<dyn GrammarSession>) -> Self {
        let (kick, kicked) = async_channel::bounded(1);
        Self {
            name,
            colouring: Rc::new(RefCell::new(Colouring {
                session: Some(session),
                captures: Arc::from(Vec::new()),
                lists: Vec::new(),
                known: HashMap::new(),
                runs: Vec::new(),
                folds: Vec::new(),
                text: Rope::new(),
                pending: Vec::new(),
                fresh: true,
                out: None,
            })),
            task: None,
            kick,
            kicked: Some(kicked),
        }
    }

    /// Asks the grammar for what is new, in the background, once it is not busy.
    fn ask(&mut self, cx: &mut Context<EditorState>) {
        if let Some(kicked) = self.kicked.take() {
            let colouring = Rc::downgrade(&self.colouring);
            self.task = Some(cx.spawn(async move |editor, cx| {
                while kicked.recv().await.is_ok() {
                    while ask_once(&colouring, &editor, cx).await {}
                }
            }));
        }
        // Full: the task looks anyway.
        let _ = self.kick.try_send(());
    }
}

/// One request and its answer; whether there may be more to ask.
async fn ask_once(
    colouring: &Weak<RefCell<Colouring>>,
    editor: &WeakEntity<EditorState>,
    cx: &mut AsyncApp,
) -> bool {
    let Some(request) = colouring.upgrade().and_then(|it| it.borrow_mut().request()) else {
        return false;
    };
    let (edits, text) = request;
    // A long text is a copy of some milliseconds: not on the thread that draws.
    let text = cx
        .background_executor()
        .spawn(async move { text.to_string() })
        .await;
    let answer = {
        let Some(colouring) = colouring.upgrade() else {
            return false;
        };
        let colouring = colouring.borrow();
        let Some(session) = &colouring.session else {
            return false;
        };
        session.colour(edits, text)
    };
    let answer = answer.await;
    let Some(colouring) = colouring.upgrade() else {
        return false;
    };
    let folds = colouring.borrow_mut().answered(answer);
    let _ = editor.update(cx, |editor, cx| match folds {
        Some(folds) => editor.apply_highlighter_fold_candidates(folds, cx),
        None => cx.notify(),
    });
    true
}

impl Colouring {
    /// The editor changed the text: the colours move with it until the grammar answers.
    fn edited(&mut self, edit: Option<InputEdit>, text: &Rope) {
        self.text = text.clone();
        let Some(edit) = edit else {
            self.fresh = true;
            return;
        };
        let change = TextChange::from(edit);
        self.runs = moved_runs(std::mem::take(&mut self.runs), &change);
        for fold in &mut self.folds {
            *fold = FoldRange::new(
                change.moved_line(fold.start_line),
                change
                    .moved_line(fold.end_line)
                    .max(change.moved_line(fold.start_line)),
            );
        }
        self.pending.push(change);
        if let Some(after) = &mut self.out {
            after.push(change);
        }
    }

    /// What to send now: the edits and the text after them; nothing while a request is out or nothing is new.
    fn request(&mut self) -> Option<(Vec<TextChange>, Rope)> {
        if self.session.is_none() || self.out.is_some() || (!self.fresh && self.pending.is_empty())
        {
            return None;
        }
        let edits = std::mem::take(&mut self.pending);
        let edits = if self.fresh { Vec::new() } else { edits };
        self.fresh = false;
        self.out = Some(Vec::new());
        Some((edits, self.text.clone()))
    }

    /// The answer of the grammar, moved by the edits made since the request, replaces the runs of its regions;
    /// the folds to give the editor, when there are new ones. A grammar that failed leaves the text without
    /// colours and is not asked again.
    fn answered(&mut self, answer: Result<Colours, ApiError>) -> Option<Vec<FoldRange>> {
        let after = self.out.take().unwrap_or_default();
        let colours = match answer {
            Ok(colours) => colours,
            Err(_) => {
                // The host has told the user why.
                self.session = None;
                self.pending.clear();
                self.runs.clear();
                self.folds.clear();
                return Some(Vec::new());
            }
        };
        self.captures = colours.captures;
        let lists: Vec<u32> = colours.lists.iter().map(|list| self.list(list)).collect();
        let mut regions = colours.regions;
        let mut runs: Vec<Run> = colours
            .runs
            .iter()
            .filter_map(|&(start, end, list)| {
                let list = *lists.get(list as usize)?;
                Some(Run { start, end, list })
            })
            .collect();
        for change in &after {
            for region in &mut regions {
                *region = change.moved(region.start, false)..change.moved(region.end, true);
            }
            runs = moved_runs(runs, change);
        }
        self.runs = replaced(std::mem::take(&mut self.runs), &regions, runs);
        let folds = colours.folds?;
        // The folds of the nodes in the regions replace the ones that start on their lines; the others stay.
        let length = self.text.len();
        let line = |offset: usize| self.text.offset_to_point(offset.min(length)).row;
        let lines: Vec<(usize, usize)> = regions
            .iter()
            .map(|region| {
                (
                    line(region.start),
                    line(region.end.saturating_sub(1).max(region.start)),
                )
            })
            .collect();
        let replaced = |start: usize| {
            lines
                .iter()
                .any(|&(first, last)| (first..=last).contains(&start))
        };
        let mut merged: BTreeMap<usize, usize> = self
            .folds
            .iter()
            .filter(|fold| !replaced(fold.start_line))
            .map(|fold| (fold.start_line, fold.end_line))
            .collect();
        for (start, end) in folds {
            let start = after
                .iter()
                .fold(start, |line, change| change.moved_line(line));
            let end = after
                .iter()
                .fold(end, |line, change| change.moved_line(line));
            merged.insert(start, end.max(start));
        }
        self.folds = merged
            .into_iter()
            .map(|(start, end)| FoldRange::new(start, end))
            .collect();
        Some(self.folds.clone())
    }

    /// The index of a list of captures.
    fn list(&mut self, list: &[u32]) -> u32 {
        if let Some(index) = self.known.get(list) {
            return *index;
        }
        let index = u32::try_from(self.lists.len()).unwrap_or(u32::MAX);
        self.lists.push(list.into());
        self.known.insert(list.into(), index);
        index
    }

    /// The style of a list of captures: each one over the ones before it, property by property.
    fn style(&self, list: u32, resolver: &dyn HighlightStyleResolver) -> HighlightStyle {
        let mut style = HighlightStyle::default();
        let captures = self.lists.get(list as usize).map_or(&[][..], |list| list);
        for capture in captures {
            let name = self.captures.get(*capture as usize);
            if let Some(over) = name.and_then(|name| resolver.style(name)) {
                over_style(&mut style, &over);
            }
        }
        style
    }
}

/// Runs moved by an edit; the ones it removed are gone.
fn moved_runs(runs: Vec<Run>, change: &TextChange) -> Vec<Run> {
    runs.into_iter()
        .filter_map(|run| {
            let start = change.moved(run.start, false);
            let end = change.moved(run.end, true);
            (end > start).then_some(Run {
                start,
                end,
                list: run.list,
            })
        })
        .collect()
}

/// The runs of `old` outside `regions`, with `new` in them; all in order and apart.
fn replaced(old: Vec<Run>, regions: &[Range<usize>], new: Vec<Run>) -> Vec<Run> {
    let mut kept = Vec::with_capacity(old.len() + new.len());
    let mut first = 0;
    for run in old {
        // The regions are in order: the ones that end before this run end before the next ones too.
        while regions
            .get(first)
            .is_some_and(|region| region.end <= run.start)
        {
            first += 1;
        }
        let mut start = run.start;
        for region in &regions[first..] {
            if region.start >= run.end {
                break;
            }
            if region.start > start {
                kept.push(Run {
                    end: region.start,
                    ..run
                });
            }
            start = start.max(region.end);
        }
        if start < run.end {
            kept.push(Run { start, ..run });
        }
    }
    kept.extend(new);
    kept.sort_by_key(|run| run.start);
    kept
}

/// What gpui-kit does with overlapping captures: the later one over the earlier, property by property.
fn over_style(style: &mut HighlightStyle, over: &HighlightStyle) {
    if over.color.is_some() {
        style.color = over.color;
    }
    if over.font_weight.is_some() {
        style.font_weight = over.font_weight;
    }
    if over.font_style.is_some() {
        style.font_style = over.font_style;
    }
    if over.background_color.is_some() {
        style.background_color = over.background_color;
    }
    if over.underline.is_some() {
        style.underline = over.underline;
    }
    if over.strikethrough.is_some() {
        style.strikethrough = over.strikethrough;
    }
    if over.fade_out.is_some() {
        style.fade_out = over.fade_out;
    }
}

impl InputHighlighter for PluginHighlighter {
    fn language(&self) -> SharedString {
        self.name.clone()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        self.colouring.borrow_mut().edited(edit, text);
        self.ask(cx);
    }

    fn update_batch(
        &mut self,
        edits: &[(InputEdit, Rope)],
        _: bool,
        _: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        {
            let mut colouring = self.colouring.borrow_mut();
            for (edit, text) in edits {
                colouring.edited(Some(*edit), text);
            }
        }
        self.ask(cx);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let colouring = self.colouring.borrow();
        let text = &colouring.text;
        // A boundary inside a character would break the shaping of the text.
        let clip = |offset: usize| {
            let offset = offset.min(text.len());
            match text.is_char_boundary(offset) {
                true => offset,
                false => text.floor_char_boundary(offset),
            }
        };
        let mut styles = Vec::new();
        let mut at = range.start;
        let first = colouring.runs.partition_point(|run| run.end <= range.start);
        let mut cache: HashMap<u32, HighlightStyle> = HashMap::new();
        for run in &colouring.runs[first..] {
            if run.start >= range.end {
                break;
            }
            let start = clip(run.start.max(range.start)).max(at);
            let end = clip(run.end.min(range.end));
            if end <= start {
                continue;
            }
            if start > at {
                styles.push((at..start, HighlightStyle::default()));
            }
            let style = *cache
                .entry(run.list)
                .or_insert_with(|| colouring.style(run.list, resolver));
            styles.push((start..end, style));
            at = end;
        }
        if at < range.end || styles.is_empty() {
            styles.push((at..range.end, HighlightStyle::default()));
        }
        styles
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.colouring.borrow().folds.clone()
    }

    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        let first = text.offset_to_point(range.start.min(text.len())).row;
        let last = text.offset_to_point(range.end.min(text.len())).row;
        let folds = self.colouring.borrow().folds.clone();
        folds
            .into_iter()
            .filter(|fold| (first..=last).contains(&fold.start_line))
            .collect()
    }
}

#[cfg(test)]
#[path = "plugin_grammar_tests.rs"]
mod tests;
