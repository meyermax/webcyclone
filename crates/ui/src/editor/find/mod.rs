//! Find and Replace in the file in front (ED-3, E13, E14, E34; docs/decisions/0179): a panel over the text of a tab. The
//! engine is [`query`], what is searched for and found is the [`session::Session`] of the tab, [`view`] draws the panel;
//! here is what the keys and the commands do with them.
//!
//! A search runs on a thread of the core and its answer comes with a frame (AR-4). It is about the version of the text
//! that the documents have: what is typed is searched when it is a version.

pub mod history;
pub mod query;
pub mod session;
pub mod template;
pub mod view;

#[cfg(test)]
mod tests;

use std::{ops::Range, time::Duration};

use rune::{Caret, Key, KeyEvent, Mods, TextEdit, Tx};
use rust_i18n::t;

use self::{
    history::History,
    query::{Query, after, joined, number_of},
    session::{Act, Found, Job, Pending, Session, Used},
};
use super::{
    Editor, Tab,
    carets::{self, occurrences::word_at},
    edits,
    language::ask::{Question, Questions},
    sight,
};
use crate::{bell::Bell, key_contexts, window::State};

/// The key context of the panel: the keys of its switches work in it only, since they are letters of the text.
pub const CONTEXT: &str = "find-in-file";
/// The switches, the lists and the buttons of the replacement that Find in Files has too ([`crate::find_in_files`]).
const IN_BOTH: &str = "find-in-file || find-in-files";

/// The commands of the search in the file.
pub const FIND: &str = "editor.find";
pub const FIND_NEXT: &str = "editor.find-next";
pub const FIND_PREVIOUS: &str = "editor.find-previous";
pub const REPLACE: &str = "editor.replace";
/// The commands of the row of the replacement.
pub const REPLACE_MATCH: &str = "editor.replace-match";
pub const REPLACE_ALL: &str = "editor.replace-all";
pub const EXCLUDE: &str = "editor.exclude-match";
pub const PRESERVE_CASE: &str = "editor.replace-preserve-case";
/// The switches of the panel.
pub const MATCH_CASE: &str = "editor.find-match-case";
pub const WHOLE_WORDS: &str = "editor.find-whole-words";
pub const REGEX: &str = "editor.find-regex";
pub const IN_SELECTION: &str = "editor.find-in-selection";
pub const HISTORY: &str = "editor.find-history";
pub const NEW_LINE: &str = "editor.find-new-line";
/// The word at the caret is searched for, without the panel.
pub const NEXT_OF_WORD: &str = "editor.find-next-word-at-caret";
pub const PREVIOUS_OF_WORD: &str = "editor.find-previous-word-at-caret";

/// The commands with the keys of their titles, and where they work.
pub const COMMANDS: [(&str, &str, &str); 16] = [
    (FIND, "editor.find.command", key_contexts::EDITOR),
    (FIND_NEXT, "editor.find.next", key_contexts::EDITOR),
    (FIND_PREVIOUS, "editor.find.previous", key_contexts::EDITOR),
    (MATCH_CASE, "editor.find.match_case", IN_BOTH),
    (WHOLE_WORDS, "editor.find.whole_words", IN_BOTH),
    (REGEX, "editor.find.regex", IN_BOTH),
    (REPLACE, "editor.find.replace", key_contexts::EDITOR),
    (REPLACE_MATCH, "editor.find.replace_match", IN_BOTH),
    (REPLACE_ALL, "editor.find.replace_all", IN_BOTH),
    (EXCLUDE, "editor.find.exclude", CONTEXT),
    (PRESERVE_CASE, "editor.find.preserve_case", IN_BOTH),
    (IN_SELECTION, "editor.find.in_selection", CONTEXT),
    (HISTORY, "editor.find.show_history", IN_BOTH),
    (NEW_LINE, "editor.find.new_line", CONTEXT),
    (
        NEXT_OF_WORD,
        "editor.find.next_of_word",
        key_contexts::EDITOR,
    ),
    (
        PREVIOUS_OF_WORD,
        "editor.find.previous_of_word",
        key_contexts::EDITOR,
    ),
];

/// The title of a command, for its button.
pub(crate) fn title(command: &str) -> String {
    let title = match command {
        FIND_NEXT => t!("editor.find.next"),
        FIND_PREVIOUS => t!("editor.find.previous"),
        MATCH_CASE => t!("editor.find.match_case"),
        WHOLE_WORDS => t!("editor.find.whole_words"),
        REGEX => t!("editor.find.regex"),
        REPLACE_MATCH => t!("editor.find.replace_match"),
        REPLACE_ALL => t!("editor.find.replace_all"),
        EXCLUDE => t!("editor.find.exclude"),
        PRESERVE_CASE => t!("editor.find.preserve_case"),
        IN_SELECTION => t!("editor.find.in_selection"),
        HISTORY => t!("editor.find.show_history"),
        NEW_LINE => t!("editor.find.new_line"),
        _ => return String::new(),
    };
    title.into_owned()
}

/// A text that is typed is searched after this pause: the search of each letter would be cancelled by the next one.
const AFTER_TYPING: Duration = Duration::from_millis(50);

/// What the searches of a window have in common.
#[derive(Default)]
pub struct Finding {
    questions: Option<Questions<Option<Found>>>,
    /// Wakes the window for a panel whose tab follows its document at the end of a frame.
    bell: Bell,
    /// The last query of any tab: Find Next in another tab looks for it.
    last: Query,
    /// What Find Next goes on with instead, once the word at the caret was searched for: its switches are not the ones of
    /// the panel.
    of_word: Option<Query>,
    preserve_case: bool,
    pub queries: Used,
    pub replacements: Used,
}

/// The panel of a tab. It is kept when it is closed: Find Next goes on with its query.
#[derive(Default)]
pub struct Panel {
    pub is_open: bool,
    /// Whether it has the row of the replacement.
    pub replaces: bool,
    pub query: TextEdit,
    pub replacement: TextEdit,
    pub session: Session,
    /// The open list of the texts used before.
    history: Option<History>,
    running: Option<Question>,
    /// The text is another one since it was searched: another split may have changed it.
    is_stale: bool,
}

/// A switch of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    MatchCase,
    WholeWords,
    /// The query is a regular expression.
    Regex,
    /// A replacement is written in the case of the match.
    PreserveCase,
    /// Search in Selection Only: what is selected when it goes on.
    InSelection,
}

impl Switch {
    /// The command that turns it.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::MatchCase => MATCH_CASE,
            Self::WholeWords => WHOLE_WORDS,
            Self::Regex => REGEX,
            Self::PreserveCase => PRESERVE_CASE,
            Self::InSelection => IN_SELECTION,
        }
    }

    /// What its button shows, as the reference has it.
    pub(crate) fn sign(self) -> &'static str {
        match self {
            Self::MatchCase => "Cc",
            Self::WholeWords => "W",
            Self::Regex => ".*",
            Self::PreserveCase => "AA",
            Self::InSelection => "Sel",
        }
    }
}

impl Panel {
    fn has_the_focus(&self) -> bool {
        self.is_open && (self.query.focused || self.replacement.focused)
    }

    pub fn is_on(&self, switch: Switch) -> bool {
        match switch {
            Switch::MatchCase => self.session.query().match_case,
            Switch::WholeWords => self.session.query().whole_words,
            Switch::Regex => self.session.query().is_regex,
            Switch::PreserveCase => self.session.preserve_case,
            Switch::InSelection => self.session.is_in_selection(),
        }
    }

    /// The person is not here any more: nothing that was asked for is done later, behind them.
    fn leave(&mut self) {
        self.query.focused = false;
        self.replacement.focused = false;
        self.session.forget();
    }
}

/// The primary selection of a tab.
pub fn selected(tab: &Tab) -> Range<usize> {
    let (start, end) = tab.edit.range();
    start..end
}

/// The open panel of a tab.
pub fn panel(tab: &Tab) -> Option<&Panel> {
    let panel = tab.parts.find.panel.as_ref()?;
    panel.is_open.then_some(panel)
}

/// Whether the person types in a field of the panel: the commands about the text at the caret are not meant then.
pub fn is_typing(editor: &Editor) -> bool {
    let panel = editor.front().and_then(panel);
    panel.is_some_and(Panel::has_the_focus)
}

/// The panel of the tab in front, made when it has none, and the version of its text that the search is about.
fn prepare(editor: &mut Editor) -> Option<u64> {
    super::follow_the_front(editor);
    let preserve_case = editor.parts.find.preserve_case;
    let tab = editor.front_mut()?;
    let panel = tab.parts.find.panel.get_or_insert_default();
    panel.session.preserve_case = preserve_case;
    Some(tab.id)
}

/// Find and Replace: the panel opens with what is selected as the query. A selection of several lines is what Replace
/// works in, as in the reference. Whether there is a document.
pub fn open(editor: &mut Editor, replaces: bool) -> bool {
    let last = editor.parts.find.last.clone();
    let Some(id) = prepare(editor) else {
        return false;
    };
    editor.go_to_line = None;
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let range = selected(tab);
    let text = tab.edit.text[range.clone()].to_owned();
    let snapshot = tab.snapshot.clone();
    let Some(panel) = tab.parts.find.panel.as_mut() else {
        return false;
    };
    let was_open = std::mem::replace(&mut panel.is_open, true);
    panel.history = None;
    panel.replaces = replaces;
    // The selected match of the query is no new query: it may be written in another case.
    let is_a_match = was_open
        && panel
            .session
            .matches(&snapshot)
            .is_some_and(|matches| number_of(matches, &range).is_some());
    if !was_open {
        panel.session.set_query(last);
    }
    if !is_a_match {
        let is_a_part = replaces && text.contains('\n');
        if !text.is_empty() && !is_a_part {
            let query = panel.session.query().with_text(&text);
            panel.session.set_query(query);
            panel.session.set_scopes(Vec::new(), &snapshot);
        } else if is_a_part {
            panel.session.set_scopes(vec![range.clone()], &snapshot);
        }
        panel.session.begin_at(range.start);
    }
    let query = panel.session.query().clone();
    if panel.query.text != query.text {
        panel.query = TextEdit::new(query.text.clone());
    }
    panel.query.set_selection(0, query.text.len());
    panel.query.focused = true;
    panel.replacement.focused = false;
    tab.edit.focused = false;
    editor.parts.find.last = query;
    go_on(editor, id, false);
    true
}

/// The panel closes, and the text has the focus again. Whether it was open.
pub fn close(editor: &mut Editor) -> bool {
    let Some(panel) = open_panel(editor) else {
        return false;
    };
    panel.is_open = false;
    panel.history = None;
    panel.leave();
    panel.session.end();
    panel.running = None;
    remember(editor);
    super::take_focus(editor);
    true
}

fn open_panel(editor: &mut Editor) -> Option<&mut Panel> {
    let front = editor.front?;
    open_panel_of(editor, front)
}

/// The open panel of a tab, which may be in another split.
fn open_panel_of(editor: &mut Editor, id: u64) -> Option<&mut Panel> {
    let panel = editor.tab_mut(id)?.parts.find.panel.as_mut()?;
    panel.is_open.then_some(panel)
}

/// The open panel, when it has the row of the replacement: nothing is replaced by a text that is not seen.
fn replacing(editor: &mut Editor) -> Option<&mut Panel> {
    open_panel(editor).filter(|panel| panel.replaces)
}

/// The query and the replacement of the panel in front go into the history: they were used, not only typed.
fn remember(editor: &mut Editor) {
    let Some(panel) = editor.front().and_then(|tab| tab.parts.find.panel.as_ref()) else {
        return;
    };
    let (query, replacement) = (panel.query.text.clone(), panel.replacement.text.clone());
    let replaces = panel.replaces;
    editor.parts.find.queries.add(&query);
    if replaces {
        editor.parts.find.replacements.add(&replacement);
    }
}

/// Find Next, Replace All and the others that need the matches. Without a query the selected text is one, or the word at
/// the caret. Nothing while an input method writes: what it puts in would take the place of the match.
pub fn ask(editor: &mut Editor, pending: Pending) -> bool {
    let finding = &editor.parts.find;
    let last = finding.of_word.as_ref().unwrap_or(&finding.last).clone();
    let Some(id) = prepare(editor) else {
        return false;
    };
    let Some(tab) = editor.tab_mut(id).filter(|tab| !tab.is_composing()) else {
        return false;
    };
    let range = match selected(tab) {
        range if range.is_empty() => word_at(&tab.snapshot, range.start),
        range => range,
    };
    let at_the_caret = tab.snapshot[range].to_owned();
    let Some(panel) = tab.parts.find.panel.as_mut() else {
        return false;
    };
    if !panel.is_open {
        let query = match last.text.is_empty() {
            true => last.with_text(&at_the_caret),
            false => last,
        };
        panel.query = TextEdit::new(query.text.clone());
        panel.session.set_query(query);
    }
    let query = panel.session.query().clone();
    panel.session.ask(pending);
    if editor.parts.find.of_word.is_none() {
        editor.parts.find.last = query;
        remember(editor);
    }
    go_on(editor, id, false);
    true
}

/// Find Next Occurrence of the Word at Caret and the one before it (ED-77): the whole word in its case, or the selected
/// text anywhere. An open panel searches for it, without one Find Next goes on with it.
fn ask_for_the_word(editor: &mut Editor, pending: Pending) -> bool {
    let Some(tab) = editor.front().filter(|tab| !tab.is_composing()) else {
        return false;
    };
    let text = &tab.edit.text;
    let (range, whole_words) = match selected(tab) {
        range if range.is_empty() => (word_at(text, range.start), true),
        // The word this command selected is still a word.
        range => {
            let of_word = editor.parts.find.of_word.as_ref();
            let is_it = |query: &Query| query.whole_words && query.text == text[range.clone()];
            (range.clone(), of_word.is_some_and(is_it))
        }
    };
    if range.is_empty() {
        return false;
    }
    let query = Query::exact(&text[range], whole_words);
    if let Some(panel) = open_panel(editor) {
        panel.query.set_selection(0, panel.query.text.len());
        panel.query.insert(&query.text);
        panel.session.set_query(query.clone());
    }
    editor.parts.find.of_word = Some(query);
    ask(editor, pending)
}

/// The text of the query is another one: the first match after the place the search began at is selected.
fn typed(editor: &mut Editor) {
    let Some(id) = prepare(editor) else {
        return;
    };
    let Some(panel) = open_panel(editor) else {
        return;
    };
    let query = Query {
        text: panel.query.text.clone(),
        ..panel.session.query().clone()
    };
    if query == *panel.session.query() {
        return;
    }
    panel.session.set_query(query.clone());
    panel.session.ask(Pending::Typed);
    editor.parts.find.last = query;
    editor.parts.find.of_word = None;
    go_on(editor, id, false);
}

/// Turns a switch of the open panel. Whether there is one.
pub fn turn(editor: &mut Editor, switch: Switch) -> bool {
    let Some(id) = prepare(editor) else {
        return false;
    };
    if switch == Switch::PreserveCase {
        let replaces = replacing(editor).is_some();
        editor.parts.find.preserve_case ^= replaces;
        prepare(editor);
        return replaces;
    }
    if switch == Switch::InSelection {
        return search_in_the_selection(editor, id);
    }
    let Some(panel) = open_panel(editor) else {
        return false;
    };
    let mut query = panel.session.query().clone();
    match switch {
        Switch::MatchCase => query.match_case = !query.match_case,
        Switch::WholeWords => query.whole_words = !query.whole_words,
        Switch::Regex => query.is_regex = !query.is_regex,
        Switch::PreserveCase | Switch::InSelection => {}
    }
    panel.session.set_query(query.clone());
    panel.session.ask(Pending::Typed);
    editor.parts.find.last = query;
    go_on(editor, id, false);
    true
}

/// Search in Selection Only (ED-72): in what every caret selects now, or everywhere again.
fn search_in_the_selection(editor: &mut Editor, id: u64) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let snapshot = tab.snapshot.clone();
    let carets = tab.edit.carets().into_iter();
    let selected = carets.map(|caret| caret.range().0..caret.range().1);
    let Some(panel) = tab.parts.find.panel.as_mut().filter(|panel| panel.is_open) else {
        return false;
    };
    let scopes = match panel.session.is_in_selection() {
        true => Vec::new(),
        false => selected.collect(),
    };
    panel.session.set_scopes(scopes, &snapshot);
    go_on(editor, id, false);
    true
}

/// A new line in the field of the panel with the focus: a query of several lines (ED-74).
fn new_line(editor: &mut Editor) -> bool {
    let Some(panel) = open_panel(editor) else {
        return false;
    };
    let field = match panel.replacement.focused {
        true => &mut panel.replacement,
        false => &mut panel.query,
    };
    field.insert("\n");
    true
}

/// Runs a command of the search in the tab in front; `None`: not one of them.
pub fn run(editor: &mut Editor, command: &str) -> Option<bool> {
    if carets::is_going_to_a_line(editor) {
        let is_mine = COMMANDS.iter().any(|(id, ..)| *id == command);
        return is_mine.then_some(false);
    }
    Some(match command {
        FIND => open(editor, false),
        REPLACE => open(editor, true),
        REPLACE_MATCH => replacing(editor).is_some() && ask(editor, Pending::Replace),
        REPLACE_ALL => replacing(editor).is_some() && ask(editor, Pending::ReplaceAll),
        EXCLUDE => replacing(editor).is_some() && ask(editor, Pending::Exclude),
        PRESERVE_CASE => turn(editor, Switch::PreserveCase),
        FIND_NEXT => ask(editor, Pending::Next),
        FIND_PREVIOUS => ask(editor, Pending::Previous),
        MATCH_CASE => turn(editor, Switch::MatchCase),
        WHOLE_WORDS => turn(editor, Switch::WholeWords),
        REGEX => turn(editor, Switch::Regex),
        IN_SELECTION => turn(editor, Switch::InSelection),
        HISTORY => history::open(editor),
        NEW_LINE => new_line(editor),
        NEXT_OF_WORD => ask_for_the_word(editor, Pending::Next),
        PREVIOUS_OF_WORD => ask_for_the_word(editor, Pending::Previous),
        // While the person is in the panel its matches are the occurrences (ED-76).
        carets::NEXT_OCCURRENCE if is_typing(editor) => ask(editor, Pending::AddNext),
        carets::ALL_OCCURRENCES if is_typing(editor) => ask(editor, Pending::SelectAll),
        _ => return None,
    })
}

/// A button of the panel: the commands of the carets are about its matches, wherever the focus is.
fn pressed(editor: &mut Editor, command: &str) {
    match command {
        carets::NEXT_OCCURRENCE => ask(editor, Pending::AddNext),
        carets::ALL_OCCURRENCES => ask(editor, Pending::SelectAll),
        _ => run(editor, command).unwrap_or_default(),
    };
}

/// Searches what is not searched yet and does what waited for its matches. `after_typing`: the text is typed in, and the
/// next letter may come.
fn go_on(editor: &mut Editor, id: u64, after_typing: bool) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let snapshot = tab.snapshot.clone();
    let range = selected(tab);
    // A text newer than its version is searched with the version that the next frame makes.
    if *tab.edit.text != *snapshot {
        return;
    }
    let is_composing = tab.is_composing();
    let Some(panel) = tab.parts.find.panel.as_mut() else {
        return;
    };
    if is_composing {
        // What was asked for just before the input method began is not done behind it.
        panel.session.forget();
        return;
    }
    panel.is_stale = false;
    if !panel.is_open && !panel.session.is_searching() {
        return;
    }
    let is_awaited = panel.session.is_awaited();
    let job = panel.session.next_job(&snapshot);
    let new = panel.replacement.text.clone();
    let act = panel.session.act(&snapshot, range, &new);
    if let Some(job) = job {
        search(editor, id, job, after_typing && !is_awaited);
    }
    if let Some(act) = act {
        make(editor, id, act);
    }
}

/// Searches on a thread of the core; `waits`: for the next letter, which would cancel it.
fn search(editor: &mut Editor, id: u64, job: Job, waits: bool) {
    let runtime = editor.link.as_ref().map(|link| link.runtime.clone());
    let (Some(runtime), Some(questions)) = (runtime, &mut editor.parts.find.questions) else {
        return;
    };
    let pause = waits.then(|| runtime.timer(AFTER_TYPING));
    let running = questions.ask(|_| async move {
        if let Some(pause) = pause {
            pause.await;
        }
        job.run()
    });
    let tab = editor.tab_mut(id);
    if let Some(panel) = tab.and_then(|tab| tab.parts.find.panel.as_mut()) {
        panel.running = Some(running);
    }
}

/// Does with the text what the search says.
fn make(editor: &mut Editor, id: u64, act: Act) {
    if let Act::Replace(edits) = act {
        replace(editor, id, &edits);
        return;
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    match act {
        Act::Caret(at) => tab.select(at, at),
        Act::Select(range) => tab.select(range.start, range.end),
        Act::Add(range) => {
            let new = Caret::selection(range.start, range.end);
            let carets = tab.edit.carets();
            // The search went round: every match has its caret.
            if carets.iter().any(|caret| caret.range() == new.range()) {
                return;
            }
            let all: Vec<_> = [new].into_iter().chain(carets).collect();
            tab.select_each(&all);
        }
        Act::SelectAll(matches) => {
            let all = matches
                .iter()
                .map(|range| Caret::selection(range.start, range.end));
            tab.select_each(&all.take(carets::MOST).collect::<Vec<_>>());
            // What is typed now goes to every match.
            close(editor);
        }
        Act::Replace(_) => return,
    }
    sight::want(editor, id);
    editor.touched();
}

/// Makes the edits as one step of undo. The caret goes after the selected match, where the next one is looked for from;
/// when it is not the one that is replaced, the caret stays at its place of the text.
fn replace(editor: &mut Editor, id: u64, edits: &[(Range<usize>, String)]) {
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let caret = match edits {
        [(range, new)] if *range == selected(tab) => range.start + new.len(),
        _ => after(tab.edit.focus, edits),
    };
    let Some(edit) = joined(&tab.edit.text, edits) else {
        return;
    };
    let is_made = edits::make(editor, id, &[edit], Some((caret, caret)));
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    // What was replaced by the same text makes no new version, which would go on.
    let is_the_same = *tab.edit.text == *tab.snapshot;
    if is_made && is_the_same {
        go_on(editor, id, false);
    } else if let Some(panel) = tab.parts.find.panel.as_mut().filter(|_| !is_made) {
        // The person is asked about the file first (E22): nothing goes on to the next match behind the question.
        panel.session.forget();
    }
}

/// The start of a frame: the answers of the searches. Whether anything was found.
pub fn poll(s: &mut State) -> bool {
    let finding = &mut s.editor.parts.find;
    if finding.questions.is_none() {
        let link = s.editor.link.as_ref();
        finding.questions = link.map(|link| Questions::new(link.runtime.clone(), &s.bell));
        finding.bell = s.bell.clone();
    }
    let answers = finding.questions.as_ref().map(Questions::drain);
    // A field says nothing of its changes: its text is compared with what is searched for.
    let open = open_panel(&mut s.editor);
    let mut changed = open.is_some_and(|panel| panel.query.text != panel.session.query().text);
    if changed {
        typed(&mut s.editor);
    }
    for (question, found) in answers.into_iter().flatten() {
        let is_of = |panel: &Panel| {
            let running = panel.running.as_ref();
            running.is_some_and(|running| running.is(question))
        };
        let tab = tabs_whose_panel(&s.editor, is_of).first().copied();
        let panel = tab.and_then(|id| s.editor.tab_mut(id)?.parts.find.panel.as_mut());
        let (Some(id), Some(panel)) = (tab, panel) else {
            continue;
        };
        panel.running = None;
        let Some(found) = found else {
            continue;
        };
        panel.session.heard(found);
        changed = true;
        go_on(&mut s.editor, id, false);
    }
    for id in tabs_whose_panel(&s.editor, |panel| panel.is_open && panel.is_stale) {
        go_on(&mut s.editor, id, true);
    }
    changed
}

/// The tabs, in front or not, in any split, whose panel is so.
fn tabs_whose_panel(editor: &Editor, is_so: impl Fn(&Panel) -> bool) -> Vec<u64> {
    let groups = editor.parts.splits.layout().groups();
    let ids = groups.iter().flat_map(|group| group.tabs().iter().copied());
    ids.filter(|id| {
        let tab = editor.tab(*id);
        tab.and_then(|tab| tab.parts.find.panel.as_ref())
            .is_some_and(&is_so)
    })
    .collect()
}

/// The text of a tab, in front or not, is a new version: the next frame searches it.
pub fn edited(tab: &mut Tab) {
    if let Some(panel) = &mut tab.parts.find.panel {
        panel.is_stale = true;
    }
}

/// The text of the tab in front is a new version.
pub fn text_changed(editor: &mut Editor, id: u64) {
    go_on(editor, id, true);
    // The other tabs of the document get the text at the end of this frame: the next one searches them.
    let others = tabs_whose_panel(editor, |panel| panel.is_open).into_iter();
    let splits = &editor.parts.splits;
    if others
        .filter(|tab| *tab != id)
        .any(|tab| splits.document_of(tab) == id)
    {
        editor.parts.find.bell.ring();
    }
}

/// Another tab is in front: the panel of the one before does not have the focus any more.
pub fn came_to_the_front(editor: &mut Editor, before: Option<u64>) {
    // A press in a field of the panel of another split came here: the field keeps the focus.
    if is_typing(editor)
        && let Some(tab) = editor.front_mut()
    {
        tab.edit.focused = false;
    }
    let before = before.and_then(|id| editor.tab_mut(id));
    if let Some(panel) = before.and_then(|tab| tab.parts.find.panel.as_mut()) {
        panel.leave();
    }
}

/// A key in the text: Escape closes the panel, when there is nothing nearer to the caret to close.
pub fn key_in_the_text(editor: &mut Editor, event: &KeyEvent) -> bool {
    let has_carets = editor
        .front()
        .is_some_and(|tab| tab.edit.has_extra_carets());
    event.key == Key::Escape && event.mods == Mods::NONE && !has_carets && close(editor)
}

/// A key in a field of the panel, before the field takes it.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let editor = &mut s.editor;
    if history::key(editor, event) {
        return true;
    }
    let replaces = open_panel(editor).is_some_and(|panel| panel.replacement.focused);
    let changes_the_field = matches!(event.mods, Mods::NONE | Mods::SHIFT);
    match event.key {
        Key::Escape if event.mods == Mods::NONE => close(editor),
        Key::Enter if event.mods == Mods::NONE => ask(
            editor,
            match replaces {
                true => Pending::Replace,
                false => Pending::Next,
            },
        ),
        Key::Enter if event.mods == Mods::SHIFT => ask(editor, Pending::Previous),
        Key::Enter if event.mods.shift && (event.mods.cmd || event.mods.ctrl) => new_line(editor),
        // Not a binding of the keymap: Shrink Selection has the keys in the whole editor.
        Key::Down if event.mods == Mods::ALT => history::open(editor),
        // The field would join the lines.
        Key::Command('v') if !event.mods.shift && !event.mods.alt => {
            paste(tx);
            true
        }
        // From one field to the other, past the buttons between them.
        Key::Tab if changes_the_field => replacing(editor).is_some_and(|panel| {
            panel.query.focused = replaces;
            panel.replacement.focused = !replaces;
            true
        }),
        // Alt and a letter types a sign, such as `ç`: the keys of the switches come first.
        Key::Text(_) if event.mods.alt => crate::palettes::on_key(s, event, tx),
        _ => false,
    }
}

/// Pastes the text of the clipboard into the field of the panel with the focus.
fn paste(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut State, content, _tx| {
        let text = content.text().replace("\r\n", "\n");
        let Some(panel) = open_panel(&mut s.editor).filter(|_| !text.is_empty()) else {
            return;
        };
        let field = match panel.replacement.focused {
            true => &mut panel.replacement,
            false => &mut panel.query,
        };
        field.insert(&text);
    });
}
