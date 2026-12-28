//! The languages that plugins of the person bring, colored by their grammars (PL-11, AR-1, AR-4, SEC-1, docs/decisions/0080,
//! 0215).
//!
//! A grammar of tree-sitter is code of its author: the host of plugins runs it in WASM, on a thread of its own, with its
//! limits of time and memory. The window does not know the host (AR-1): the program gives it the [`Grammars`] of the
//! project (`crate::program::Joined::grammars`). Each text in sight in such a language has a [`Session`]: it gets the edits
//! and the text, and the colors come back as data when they are ready. Until then the text has the colors it had, moved by
//! the edits, so a key never waits for a grammar. One that loops, wants too much or answers nonsense is stopped by the host,
//! which tells the person why: the text stays without colors and can be read and edited.
//!
//! The languages come and go with their plugins, while the files are open: a tab has the language its file has now.

mod coloring;
mod declared;
pub mod kinds;
#[cfg(test)]
mod tests;

use std::{ops::Range, sync::Arc};

use rune::{Color, TextHighlight, Tx};
use webcyclone_core::{
    Change as OfTheRegistry, ContributionId, Entry, ExtensionPoint,
    api::{
        BoxFuture,
        errors::ApiError,
        languages::{DocumentSymbol, Language},
    },
};

pub use self::coloring::Run;
use self::{
    coloring::{Answer, Coloring, Pieces, Whole},
    declared::Declared,
};
use super::{
    Editor, Tab, code,
    code_view::folding::{
        self,
        regions::{Region, of_the_grammar},
    },
    injected::languages::Embedded,
    kinds::{level, own_types, types},
    structure::{
        Kind,
        rules::{self, Known, Rules},
    },
    text::Change,
    words,
};
use crate::{
    bell::{Bell, Inbox, answer_of, forward},
    project::Project,
    window::State,
};
/// The kinds of the words: the colors of the schemes.
pub use rune_kit::syntax::Syntax;

/// The grammars of the languages of the plugins of a project: the host of the plugins, which the program knows.
pub trait Grammars: Send + Sync {
    /// The grammar of `language`, which `plugin` contributes as `contribution`, for one text. `None`: the plugin has no
    /// folder any more. Returns at once.
    fn open(
        &self,
        plugin: &str,
        contribution: ContributionId,
        language: &Language,
    ) -> Option<Arc<dyn Session>>;
}

/// The grammar of one text; it ends when nobody has it any more.
pub trait Session: Send + Sync {
    /// The colors of `text`, which is the text before with `edits` made in it; without edits it is a new one. The next text
    /// is asked about after the answer to this one. An error: the grammar failed and answers no more, and the person was
    /// told.
    fn color(
        &self,
        edits: Vec<TextChange>,
        text: String,
    ) -> BoxFuture<'static, Result<Colors, ApiError>>;

    /// Whether the grammar knows what a text declares, or which pieces of it are in other languages.
    fn looks(&self) -> bool {
        false
    }

    /// What the text of the last [`Session::color`] declares and its pieces in other languages. It goes over the whole
    /// text, so it is asked once that rests.
    fn look(&self) -> BoxFuture<'static, Result<Look, ApiError>> {
        Box::pin(std::future::ready(Ok(Look::default())))
    }
}

/// What a text declares and what of it is written in other languages, in the order of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub symbols: Vec<Symbol>,
    /// The pieces, apart, each with the name that the grammar gives its language: `sql`.
    pub pieces: Vec<(Range<usize>, String)>,
}

/// A declaration: the capture that says what it is (`definition.function`), all of it, its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub kind: String,
    pub range: Range<usize>,
    pub name: Range<usize>,
}

/// An edit of a text as a grammar takes it: bytes, lines from zero and columns in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextChange {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start: (usize, usize),
    pub old_end: (usize, usize),
    pub new_end: (usize, usize),
}

impl TextChange {
    /// What changed between the text before and the one after; `None`: it is not the change of these texts.
    fn of(change: &Change, before: &str, after: &str) -> Option<Self> {
        let Range { start, end } = change.replaced;
        let new_end = start + change.inserted;
        let is_theirs =
            before.len() - before.get(start..end)?.len() + change.inserted == after.len();
        let inserted = after.get(start..new_end).filter(|_| is_theirs)?;
        let lines = |text: &str| super::text::count_line_feeds(text.as_bytes());
        let column = |text: &str, at: usize| at - text[..at].rfind('\n').map_or(0, |feed| feed + 1);
        let line = change.edit.range.start.line as usize;
        Some(Self {
            start_byte: start,
            old_end_byte: end,
            new_end_byte: new_end,
            start: (line, column(after, start)),
            old_end: (line + lines(&before[start..end]), column(before, end)),
            new_end: (line + lines(inserted), column(after, new_end)),
        })
    }

    /// Where a byte of the text before is in the text after; one inside of what was replaced is at its start, or at its end
    /// when something ends there.
    fn moved(&self, at: usize, is_an_end: bool) -> usize {
        if at < self.start_byte {
            at
        } else if at >= self.old_end_byte {
            at - self.old_end_byte + self.new_end_byte
        } else if is_an_end {
            self.new_end_byte
        } else {
            self.start_byte
        }
    }

    /// The same for a line: an edit at the very start of one moves it too.
    fn moved_line(&self, line: usize) -> usize {
        if line < self.start.0 || line == self.start.0 && self.start.1 > 0 {
            line
        } else if line >= self.old_end.0 {
            line - self.old_end.0 + self.new_end.0
        } else {
            self.new_end.0
        }
    }
}

/// The colors of a text: runs of bytes, each with the captures of the query that cover it, the one that wins last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colors {
    /// The names of the captures by their numbers.
    pub captures: Arc<[String]>,
    /// Where the runs stand for the ones there were: ranges of this text, in its order and apart.
    pub regions: Vec<Range<usize>>,
    /// The lists of captures that the runs name.
    pub lists: Vec<Vec<u32>>,
    /// The start, the end and the number of the list, in the order of the text and apart.
    pub runs: Vec<(usize, usize, u32)>,
    /// The lines that fold, the first and the last, of the nodes that touch the regions; `None`: the grammar does not say.
    pub folds: Option<Vec<(usize, usize)>>,
}

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The plugins of the project come and go.
    changes: Option<Inbox<OfTheRegistry>>,
    /// What the texts declare, for the windows that ask.
    declared: Declared,
    /// The languages that are asked about.
    with_a_structure: Vec<String>,
    /// The grammars of the project in the place of the ones of the program.
    #[cfg(test)]
    given: Option<Arc<dyn Grammars>>,
}

impl InWindow {
    /// Whether a language came or went since the last frame, or there was no look at them yet.
    fn is_another(&mut self, project: &Project, bell: &Bell) -> bool {
        let Some(changes) = &self.changes else {
            let changes = project.registry.subscribe();
            let changes = forward(&*project.runtime, bell, changes, |changes| {
                Box::pin(changes.next())
            });
            self.changes = Some(changes);
            return true;
        };
        let changes = changes.drain().into_iter();
        // All of them are taken.
        changes.fold(false, |is_another, change| {
            is_another
                | matches!(
                    change,
                    OfTheRegistry::Added {
                        point: ExtensionPoint::Languages,
                        ..
                    } | OfTheRegistry::Removed {
                        point: ExtensionPoint::Languages,
                        ..
                    }
                )
        })
    }

    fn of_the_project(&self, project: &Project) -> Option<Arc<dyn Grammars>> {
        #[cfg(test)]
        if let Some(given) = &self.given {
            return Some(given.clone());
        }
        project.program.as_ref()?.grammars()
    }
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab(Option<Text>);

/// A text in a language with a grammar.
struct Text {
    /// The contribution the session is of: a plugin that is read again has another one, with its new grammar.
    of: ContributionId,
    /// `None`: the grammar failed, or there is none to ask.
    session: Option<Arc<dyn Session>>,
    asking: Option<Inbox<Result<Answer, ApiError>>>,
    coloring: Coloring,
    /// The closing brackets of the language: a fold ends before the one its last line begins with.
    closing: Vec<String>,
    looking: Looking,
}

/// The look of a grammar at the whole text.
#[derive(Default)]
struct Looking {
    /// The version it looked at last, or looks at now.
    of: Option<u32>,
    /// When the text has rested long enough.
    at: Option<f64>,
    asking: Option<Inbox<Result<Looked, ApiError>>>,
}

/// A look as the part uses it.
struct Looked {
    symbols: Vec<DocumentSymbol>,
    pieces: Pieces,
}

/// How long a text rests before its grammar looks at all of it, in seconds.
const REST: f64 = 0.3;

impl InTab {
    /// The words of the text with a color, in its order; empty without a grammar.
    pub fn runs(&self) -> &[Run] {
        self.0.as_ref().map_or(&[], |text| text.coloring.painted())
    }

    /// The strings and the comments of the text, each whole; `None`: no grammar has read it as it is now.
    pub fn known(&self) -> Option<Vec<Known>> {
        let text = self.0.as_ref().filter(|text| text.session.is_some())?;
        if !text.coloring.is_of_now() {
            return None;
        }
        let mut known: Vec<(Range<usize>, Whole)> = Vec::new();
        for run in text.coloring.runs() {
            let Some(of) = run.of else { continue };
            match known.last_mut() {
                Some((last, whole)) if last.end == run.start && *whole == of => last.end = run.end,
                _ => known.push((run.start..run.end, of)),
            }
        }
        let whole = text.coloring.text();
        let known = known.into_iter().map(|(range, of)| {
            let kind = match of {
                Whole::String => Kind::String,
                Whole::Comment if whole[range.clone()].trim_end().contains('\n') => {
                    Kind::BlockComment
                }
                Whole::Comment => Kind::LineComment,
            };
            (range, kind)
        });
        Some(known.collect())
    }

    /// What folds in the text as the grammar has it; `None`: it does not say, or there is none.
    pub fn regions(&self) -> Option<Vec<Region>> {
        let text = self.0.as_ref()?;
        let folds = text.coloring.folds()?;
        Some(of_the_grammar(text.coloring.text(), folds, &text.closing))
    }
}

/// The start of a frame: the tabs have the languages that are there, and the texts in sight are colored. Whether something
/// changed.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let mut changed = false;
    if s.editor.parts.grammars.is_another(project, &s.bell) {
        changed |= the_languages_are_others(&mut s.editor, project);
    }
    let Some(grammars) = s.editor.parts.grammars.of_the_project(project) else {
        return changed;
    };
    let declared = s.editor.parts.grammars.declared.clone();
    for id in s.editor.texts_in_sight() {
        if let Some(tab) = s.editor.tab_mut(id) {
            changed |= follow(tab, &*grammars, project, &s.bell);
            changed |= look(tab, project, &s.bell, &declared, (now, &mut *tx));
        }
    }
    changed
}

/// The grammar looks at a text that rests: what it declares goes to the windows that ask, its pieces in other languages have
/// the colors of those. Whether the text looks another way.
fn look(
    tab: &mut Tab,
    project: &Project,
    bell: &Bell,
    declared: &Declared,
    (now, tx): (f64, &mut Tx),
) -> bool {
    let Some(text) = &mut tab.parts.grammars.0 else {
        return false;
    };
    let Some(session) = text.session.as_ref().filter(|session| session.looks()) else {
        // It failed, or has nothing to say: nobody waits for it.
        if text.looking.of.replace(tab.version) != Some(tab.version) {
            declared.say(&tab.name, tab.version, Vec::new());
        }
        return false;
    };
    let looking = &mut text.looking;
    let mut changed = false;
    let answer = looking
        .asking
        .as_ref()
        .and_then(|asking| asking.drain().pop());
    if let Some(answer) = answer {
        looking.asking = None;
        // One of a text that was edited meanwhile is at other places: it is looked at again.
        match answer {
            Ok(looked) if looking.of == Some(tab.version) => {
                declared.say(&tab.name, tab.version, looked.symbols);
                text.coloring.has_pieces(looked.pieces);
                changed = true;
            }
            Ok(_) => looking.of = None,
            // The host told the person why.
            Err(_) => {
                text.session = None;
                looking.of = Some(tab.version);
                declared.say(&tab.name, tab.version, Vec::new());
                if text.coloring.failed() {
                    folding::read_again(tab);
                }
                return true;
            }
        }
    }
    let is_behind = looking.of != Some(tab.version) && looking.asking.is_none();
    if !is_behind || !text.coloring.is_of_now() {
        // The rest begins with the answer to the last edit.
        looking.at = None;
        return changed;
    }
    let at = *looking.at.get_or_insert(now + REST);
    if now < at {
        tx.wake_at(at);
        return changed;
    }
    looking.at = None;
    looking.of = Some(tab.version);
    let (session, whole) = (session.clone(), text.coloring.text().clone());
    looking.asking = Some(answer_of(project, bell, async move {
        let look = session.look().await?;
        Ok(Looked {
            symbols: declared::symbols_of(&whole, &look.symbols),
            pieces: colored_pieces(&whole, look.pieces),
        })
    }));
    changed
}

/// The words of the pieces in the languages that the program has colors for; the others stay as the grammar has them.
fn colored_pieces(text: &str, pieces: Vec<(Range<usize>, String)>) -> Pieces {
    let mut colored = Pieces::default();
    for (range, language) in pieces {
        let known = Embedded::of(&language).map(|known| known.lexer);
        let lexer = known.or_else(|| code::lexer_of(&language.to_ascii_lowercase()));
        let (Some(lexer), Some(piece)) = (lexer, text.get(range.clone())) else {
            continue;
        };
        let words = code::tokens(lexer, piece).into_iter();
        colored.runs.extend(words.map(|(at, kind)| Run {
            start: range.start + at.start,
            end: range.start + at.end,
            kind,
            of: None,
        }));
        colored.ranges.push(range);
    }
    colored
}

/// The tab of a document is gone: nobody looks at its text any more.
pub fn closed(editor: &mut Editor, _: u64) {
    let open: Vec<&str> = editor.tabs.iter().map(|tab| tab.name.as_str()).collect();
    editor
        .parts
        .grammars
        .declared
        .keep(|name| open.contains(&name));
}

/// A language came or went, or the person gave one the files of another: the tabs have the ones that count. Whether a text
/// looks another way.
pub(in crate::editor) fn the_languages_are_others(editor: &mut Editor, project: &Project) -> bool {
    say_the_rules(project);
    ask_about_the_structure(editor, project);
    types::show_the_languages(editor, |_| true);
    forget_the_gone(editor, project)
}

/// The windows ask about the files of the languages that plugins of the person bring with a grammar.
fn ask_about_the_structure(editor: &mut Editor, project: &Project) {
    let all = that_count(project).into_iter();
    let with_one = all.filter(|entry| entry.value.grammar.is_some());
    let mut languages: Vec<String> = with_one.map(|entry| entry.value.id.clone()).collect();
    languages.sort();
    let own = &mut editor.parts.grammars;
    if own.with_a_structure == languages {
        return;
    }
    own.with_a_structure.clone_from(&languages);
    let answers = declared::answers_for(
        &project.registry,
        &project.host,
        &project.runtime,
        &own.declared,
        languages,
    );
    if let Err(error) = answers {
        project.messages.not_used(vec![error]);
    }
}

/// The languages that their files are in: one that a plugin shares with the program is the plugin's once the person gave it
/// the files.
fn that_count(project: &Project) -> Vec<Arc<Entry<Language>>> {
    let registry = &project.registry;
    let mut all = registry.all::<Language>();
    all.retain(|entry| {
        let counts = registry.find::<Language>(&entry.value.id);
        counts.is_some_and(|counts| counts.id == entry.id)
    });
    all
}

/// The brackets, the quotes and the comments of the languages that are not of the program: of the plugins of the person and
/// the types of files the person described.
fn say_the_rules(project: &Project) {
    let own = that_count(project).into_iter().filter(|entry| {
        let plugin = entry.plugin.as_str();
        plugin.contains('.') || plugin == own_types::PLUGIN
    });
    rules::say(own.map(|entry| (entry.value.id.clone(), Rules::of(&entry.value))));
}

/// The grammars of the plugins that are gone end now, also behind the tabs nobody sees.
fn forget_the_gone(editor: &mut Editor, project: &Project) -> bool {
    let mut changed = false;
    let twins = editor.parts.splits.twins_mut();
    for tab in editor.tabs.iter_mut().chain(twins) {
        let own = &mut tab.parts.grammars.0;
        let is_gone = own
            .as_ref()
            .is_some_and(|text| project.registry.get::<Language>(text.of).is_none());
        if is_gone {
            *own = None;
            folding::read_again(tab);
            changed = true;
        }
    }
    changed
}

/// The text of a tab in sight has the colors of its grammar. Whether it looks another way.
fn follow(tab: &mut Tab, grammars: &dyn Grammars, project: &Project, bell: &Bell) -> bool {
    let entry = project.registry.find::<Language>(&tab.language);
    let entry = entry.filter(|entry| entry.value.grammar.is_some());
    let own = &mut tab.parts.grammars.0;
    let Some(entry) = entry else {
        let had = own.take().is_some();
        if had {
            folding::read_again(tab);
        }
        return had;
    };
    let (mut changed, mut folds_otherwise) = (false, false);
    if own.as_ref().is_none_or(|text| text.of != entry.id) {
        changed = own.is_some();
        folds_otherwise = changed;
        *own = Some(Text {
            of: entry.id,
            session: grammars.open(entry.plugin.as_str(), entry.id, &entry.value),
            asking: None,
            coloring: Coloring::new(tab.snapshot.clone()),
            looking: Looking::default(),
            closing: entry
                .value
                .brackets
                .iter()
                .map(|it| it.close.clone())
                .collect(),
        });
    }
    let Some(text) = own else {
        return changed;
    };
    // A text that is another one without an edit, such as a file that was read again whole.
    if !Arc::ptr_eq(text.coloring.text(), &tab.snapshot) {
        text.coloring.replaced(tab.snapshot.clone());
    }
    let answer = text.asking.as_ref().and_then(|asking| asking.drain().pop());
    if let Some(answer) = answer {
        text.asking = None;
        folds_otherwise |= match answer {
            Ok(answer) => text.coloring.answered(answer),
            // The host told the person why.
            Err(_) => {
                text.session = None;
                text.coloring.failed()
            }
        };
        changed = true;
    }
    if let Some(session) = &text.session
        && let Some((edits, whole)) = text.coloring.request()
    {
        let session = session.clone();
        // A long text is copied, and its answer read, away from the thread that draws.
        text.asking = Some(answer_of(project, bell, async move {
            let colors = session.color(edits, whole.to_string()).await?;
            Ok(Answer::of(colors, &whole))
        }));
    }
    let is_read = text.coloring.is_of_now();
    if folds_otherwise {
        folding::read_again(tab);
    }
    if changed && is_read {
        folding::read_with_the_grammar(tab);
    }
    changed
}

/// The colors go with the edit until the grammar answers.
pub fn edited(tab: &mut Tab, change: &Change) {
    let Some(text) = &mut tab.parts.grammars.0 else {
        return;
    };
    let after = tab.snapshot.clone();
    match TextChange::of(change, text.coloring.text(), &after) {
        Some(change) => text.coloring.edited(change, after),
        None => text.coloring.replaced(after),
    }
}

/// The words of the lines in sight in their colors.
pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let runs = tab.parts.grammars.runs();
    // Between a key and the next frame the text is newer than its snapshot.
    let is_of_now = tab.edit.text.len() == tab.snapshot.len();
    if runs.is_empty() || !is_of_now || !level::has_colors(&s.editor, &tab.name) {
        return Vec::new();
    }
    let look = crate::color_schemes::on_code(&s.look);
    let theme = code::theme_of_a_grammar(&look, &tab.language);
    let of_the_text = theme.color(Syntax::Variable);
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let parts = words::in_sight(tab, &tab.rows(), line, height);
    let seen = parts.iter().flat_map(|part| {
        let first = runs.partition_point(|run| run.end <= part.start);
        runs[first..].iter().take_while(|run| run.start < part.end)
    });
    let mut last = 0;
    let colored = seen.filter_map(|run| {
        // One that goes from a part into the next one is there once.
        if run.end <= last {
            return None;
        }
        last = run.end;
        let color = Some(theme.color(run.kind)).filter(|color| *color != of_the_text)?;
        let highlight = TextHighlight::new(run.start..run.end, Color::TRANSPARENT);
        Some(highlight.color(color).pad(0.).vpad(0.))
    });
    colored.collect()
}
