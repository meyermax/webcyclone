//! The list of completions at the cursor of the shell (U29, UI-150, docs/decisions/0190). The shell completes, with the
//! rules that the person has in it: the view asks it with a key that no keyboard has ([`crate::integration`]), and what
//! was chosen is typed as a person would type it.
//!
//! While the list is open the keys go on to the shell, and it is asked again after each: one question at a time.

use std::{cell::RefCell, rc::Rc};

use rune::{Align, El, Key, KeyEvent, Side, TextStyle, Tx, TxHandler, col, row, text};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE, controls::RADIUS};

use super::{Terminal, guarded, keys, texts};
use crate::{
    marks::{ASK, Completions, Kind, Match},
    session::Change,
    settings::Completes,
};

pub const COMPLETIONS: &str = "terminal-completions";
/// The cell where the word that is completed begins: the list stands under it.
pub(super) const PLACE: &str = "terminal-completions-place";

pub fn completion_key(at: usize) -> String {
    format!("terminal-completion-{at}")
}

/// So many matches are in sight.
const ROWS: usize = 10;
const WIDTH: f32 = 520.;

/// Why the list is there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The person asked: the first match is chosen, and the list says it when there is none.
    Asked,
    /// A directory was typed, and what is in it follows.
    GoesOn,
    /// It opened while the person typed: Enter runs the command until a match is chosen.
    Typed,
}

/// The list, from the question on.
pub(super) struct Completion {
    /// The terminal whose shell was asked.
    tab: usize,
    why: Why,
    /// `None`: no answer yet.
    found: Option<Completions>,
    chosen: Option<usize>,
    /// The first match in sight.
    first: usize,
    /// The shell has not answered yet, and something was typed since it was asked.
    waits: bool,
    is_behind: bool,
    /// The match that is typed once the shell says what of it is in the line.
    takes: Option<Match>,
}

impl Completion {
    fn shown(&self) -> &[Match] {
        self.found.as_ref().map_or(&[], |found| &found.matches)
    }

    fn choose(&mut self, at: usize) {
        self.chosen = Some(at);
        self.first = self.first.clamp((at + 1).saturating_sub(ROWS), at);
    }

    /// The new answer in the place of the last one; the match that was chosen stays so while it is there.
    fn hear(&mut self, found: Completions) {
        let chosen = self.chosen.and_then(|at| self.shown().get(at)).cloned();
        let same = chosen.and_then(|chosen| {
            let mut matches = found.matches.iter();
            matches.position(|it| (it.kind, &it.text) == (chosen.kind, &chosen.text))
        });
        self.found = Some(found);
        self.first = 0;
        self.chosen = None;
        let first = (self.why != Why::Typed && !self.shown().is_empty()).then_some(0);
        if let Some(at) = same.or(first) {
            self.choose(at);
        }
    }
}

impl Terminal {
    /// Whether the shell in front can be asked now.
    pub(super) fn may_complete(&self) -> bool {
        let tab = self.active_tab();
        tab.is_some_and(|tab| tab.ended.is_none() && !tab.waiting && tab.session.reads_a_line())
    }

    /// Asks the shell for what may stand at the cursor.
    pub(super) fn complete(&mut self) {
        if self.may_complete() {
            self.open_completions(Why::Asked);
        }
    }

    fn open_completions(&mut self, why: Why) {
        let Some(tab) = self.active_tab().map(|tab| tab.id) else {
            return;
        };
        self.completion = Some(Completion {
            tab,
            why,
            found: None,
            chosen: None,
            first: 0,
            waits: false,
            is_behind: false,
            takes: None,
        });
        self.ask_the_shell();
    }

    fn ask_the_shell(&mut self) {
        let Some(completion) = &mut self.completion else {
            return;
        };
        if completion.waits {
            completion.is_behind = true;
            return;
        }
        completion.waits = true;
        if let Some(tab) = self.active_tab() {
            tab.session.change(Change::ScrollToBottom);
            let _ = tab.session.write(ASK.to_vec());
        }
    }

    /// The shell answered.
    pub(super) fn completed(&mut self, tab: usize, mut found: Completions) {
        let completes = self.shared.settings().completes;
        let Some(completion) = self.completion.as_mut().filter(|it| it.tab == tab) else {
            return;
        };
        completion.waits = false;
        if std::mem::take(&mut completion.is_behind) {
            return self.ask_the_shell();
        }
        if completion.why == Why::Typed {
            leave_what_opens_by_itself(&mut found, completes);
        }
        in_order(&mut found.matches);
        let is_the_first = completion.found.is_none();
        completion.hear(found);
        if let Some(wanted) = completion.takes.take() {
            let found = completion.shown().iter();
            let still = found.clone().any(|it| it.text == wanted.text);
            return match still {
                true => self.type_the(&wanted),
                false => self.close_completions(),
            };
        }
        // The person who asked hears that there is nothing.
        let hears_nothing = completion.why == Why::Asked && is_the_first;
        if completion.shown().is_empty() && !hears_nothing {
            self.close_completions();
        }
        self.changed = true;
    }

    pub(super) fn close_completions(&mut self) {
        if self.completion.take().is_some() {
            self.changed = true;
        }
    }

    /// A key while the list is there; `false`: it is the program's.
    pub(super) fn key_of_the_completions(&mut self, event: &KeyEvent) -> bool {
        let Some(completion) = self.completion.as_mut().filter(|it| it.found.is_some()) else {
            return false;
        };
        if !keys::is_plain(event) {
            return false;
        }
        let count = completion.shown().len();
        match event.key {
            Key::Escape => self.close_completions(),
            Key::Up if count > 0 => {
                let before = completion.chosen.unwrap_or(0).checked_sub(1);
                completion.choose(before.unwrap_or(count - 1));
            }
            Key::Down if count > 0 => {
                let next = completion.chosen.map_or(0, |at| at + 1);
                completion.choose(next % count);
            }
            Key::Enter | Key::Tab => match completion.chosen {
                Some(at) => self.take(at),
                None => {
                    self.close_completions();
                    return false;
                }
            },
            _ => return false,
        }
        self.changed = true;
        true
    }

    /// Something was typed into the shell in front: the open list follows it, and one opens by itself after a letter when
    /// the settings say so.
    pub(super) fn typed_in_the_shell(&mut self, bytes: &[u8], is_text: bool) {
        // A program may read what comes next.
        if bytes.contains(&b'\r')
            && let Some(tab) = self.active_tab()
        {
            tab.session.line_is_done();
        }
        if !self.may_complete() {
            return self.close_completions();
        }
        let opens = self.shared.settings().completes != Completes::OnRequest;
        match self.completion.is_some() {
            true => self.ask_the_shell(),
            false if opens && is_text => self.open_completions(Why::Typed),
            false => {}
        }
    }

    /// Types a match. What was typed since the last answer is not known: the shell says it first.
    fn take(&mut self, at: usize) {
        let Some(completion) = &mut self.completion else {
            return;
        };
        let Some(wanted) = completion.shown().get(at).cloned() else {
            return;
        };
        match completion.waits {
            true => completion.takes = Some(wanted),
            false => self.type_the(&wanted),
        }
    }

    fn type_the(&mut self, wanted: &Match) {
        let found = self.completion.as_ref().and_then(|it| it.found.as_ref());
        let typed = found.map(|found| typed_for(found, wanted));
        if let (Some(typed), Some(tab)) = (typed, self.active_tab()) {
            tab.session.change(Change::ScrollToBottom);
            let _ = tab.session.write(typed.into_bytes());
        }
        // What is in the directory comes next.
        match wanted.kind {
            Kind::Directory => self.open_completions(Why::GoesOn),
            _ => self.close_completions(),
        }
        self.changed = true;
    }

    /// The list goes with the focus, with another terminal in front and with the line.
    pub(super) fn follow_the_shell(&mut self) {
        let Some(completion) = &self.completion else {
            return;
        };
        let is_in_front = self.active_tab().map(|tab| tab.id) == Some(completion.tab);
        if !is_in_front || !self.focused || !self.may_complete() {
            self.close_completions();
        }
    }

    /// The column where the word begins that the list is for, and the list.
    pub(super) fn completions_at(
        &self,
        id: Option<usize>,
        cursor: usize,
        look: &Look,
        style: TextStyle,
        state: &Rc<RefCell<Terminal>>,
    ) -> Option<(usize, El)> {
        let completion = self.completion.as_ref().filter(|it| Some(it.tab) == id)?;
        let word = &completion.found.as_ref()?.word;
        let list = completion.list(self.key_of(PLACE), look, style, state);
        let column = cursor.saturating_sub(word.chars().count());
        Some((column, list.key(self.key_of(COMPLETIONS))))
    }
}

impl Completion {
    fn list(
        &self,
        place: String,
        look: &Look,
        style: TextStyle,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let matches = self.shown();
        let words = TextStyle::new(UI_TEXT_SIZE, 400.);
        let in_sight = matches.iter().enumerate().skip(self.first).take(ROWS);
        let rows = in_sight.map(|(at, found)| {
            let is_chosen = self.chosen == Some(at);
            let kind = texts::text(name_of(found.kind));
            let about = match found.about.is_empty() {
                true => kind,
                false => found.about.clone(),
            };
            let press = state.clone();
            let mut line = row()
                .key(completion_key(at))
                .role("option")
                .label(format!("{}, {about}", found.text))
                .says_selected(is_chosen)
                .w_full()
                .px(8.)
                .py(2.)
                .gap(16.)
                .items_center()
                .radius(4.)
                .hover_fill(look.hover())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&press, (), |terminal| terminal.take(at));
                }))
                .child(
                    text(found.text.clone())
                        .font(style)
                        .color(look.popup_text())
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    row().grow(1.).min_w(0.).justify_end().child(
                        text(about)
                            .font(words)
                            .color(look.muted())
                            .truncate()
                            .a11y_hidden(),
                    ),
                );
            if is_chosen {
                line = line.fill(look.selected_row());
            }
            line
        });
        let nothing = matches.is_empty().then(|| {
            let nothing = texts::text("completions.nothing");
            text(nothing.clone())
                .role("status")
                .label(nothing)
                .font(words)
                .color(look.muted())
                .px(8.)
                .py(2.)
        });
        let wheel = state.clone();
        col()
            .role("listbox")
            .label(texts::text("completions.title"))
            .w(match matches.is_empty() {
                true => WIDTH / 2.,
                false => WIDTH,
            })
            .padding(4.)
            .radius(RADIUS)
            .fill(look.popup())
            .border(1., look.border())
            // The keys stay with the screen.
            .keeps_text_selection()
            .on_wheel_any(move |event, _tx| {
                guarded(&wheel, false, |terminal| {
                    terminal.wheel_of_the_list(event.dy)
                })
            })
            .children(rows)
            .children(nothing)
            .anchored(place, Side::Bottom, Align::Start, 2.)
    }
}

impl Terminal {
    fn wheel_of_the_list(&mut self, dy: f32) -> bool {
        let Some(completion) = &mut self.completion else {
            return false;
        };
        let last = completion.shown().len().saturating_sub(ROWS);
        completion.first = match dy > 0. {
            true => completion.first.saturating_sub(1),
            false => (completion.first + 1).min(last),
        };
        self.changed = true;
        true
    }
}

fn name_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Command => "completions.command",
        Kind::File => "completions.file",
        Kind::Directory => "completions.directory",
        Kind::Word => "completions.word",
        Kind::Line => "completions.line",
    }
}

/// What a list that nobody asked for has: nothing for an empty line, and no commands unless the settings want them.
fn leave_what_opens_by_itself(found: &mut Completions, completes: Completes) {
    let is_the_command = found.line.trim_start().len() <= found.word.len();
    let is_for_parameters = completes != Completes::Always;
    if found.line.trim().is_empty() || (is_for_parameters && is_the_command) {
        found.matches.clear();
    }
    if is_for_parameters {
        found.matches.retain(|it| it.kind != Kind::Line);
    }
    // A word that is whole needs no list.
    if found.matches.iter().all(|it| it.text == found.word) {
        found.matches.clear();
    }
}

/// By their names, each once; the lines that were run before are the last, in the order of the shell.
fn in_order(matches: &mut Vec<Match>) {
    matches.sort_by_cached_key(|it| match it.kind {
        Kind::Line => (true, String::new(), String::new()),
        _ => (false, it.text.to_lowercase(), it.text.clone()),
    });
    matches.dedup_by(|next, before| next.text == before.text);
}

/// What a person would type to have the match in the place of what is in the line.
fn typed_for(found: &Completions, wanted: &Match) -> String {
    let before = match wanted.kind {
        Kind::Line => &found.line,
        _ => &found.word,
    };
    let mut typed = match wanted.text.strip_prefix(before.as_str()) {
        Some(rest) => rest.to_owned(),
        None => "\x7f".repeat(before.chars().count()) + &wanted.text,
    };
    let goes_on = wanted.text.ends_with(['/', '=']);
    if goes_on || wanted.kind == Kind::Line {
        return typed;
    }
    let mut letters = wanted.text.chars();
    let quote = letters.next().filter(|first| matches!(first, '"' | '\''));
    if let Some(quote) = quote
        && letters.next_back() != Some(quote)
    {
        typed.push(quote);
    }
    typed.push(' ');
    typed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(kind: Kind, text: &str) -> Match {
        Match {
            kind,
            text: text.into(),
            about: String::new(),
        }
    }

    fn found(line: &str, word: &str, matches: &[(Kind, &str)]) -> Completions {
        let matches = matches.iter().map(|&(kind, text)| one(kind, text));
        Completions {
            line: line.into(),
            word: word.into(),
            matches: matches.collect(),
        }
    }

    /// U29, UI-150: what is typed for a match, which takes the place of the word or of the whole line.
    #[test]
    fn u29_what_is_typed_for_a_match() {
        let typed = |line, word, kind, text| typed_for(&found(line, word, &[]), &one(kind, text));
        for (word, kind, text, expected) in [
            ("comm", Kind::Word, "commit", "it "),
            ("", Kind::Command, "ls", "ls "),
            ("my", Kind::Directory, "My\\ Docs/", "\x7f\x7fMy\\ Docs/"),
            ("src/m", Kind::File, "src/main.rs", "ain.rs "),
            ("--col", Kind::Word, "--color=", "or="),
            ("\"fi", Kind::File, "\"file one.txt", "le one.txt\" "),
            ("'fi", Kind::File, "'file'", "le' "),
            ("я", Kind::File, "file", "\x7ffile "),
        ] {
            assert_eq!(typed("line", word, kind, text), expected, "{word}");
        }
        let line = typed("git c", "c", Kind::Line, "git commit -m x");
        assert_eq!(line, "ommit -m x");
    }

    /// U29: the names in their order, each once; the lines that were run before stay the last, the newest first.
    #[test]
    fn u29_the_order_of_the_matches() {
        let mut matches = found(
            "",
            "",
            &[
                (Kind::Line, "ls b"),
                (Kind::Word, "beta"),
                (Kind::Line, "ls a"),
                (Kind::File, "Alpha"),
                (Kind::Word, "Beta"),
                (Kind::Command, "beta"),
            ],
        )
        .matches;
        in_order(&mut matches);
        let texts: Vec<&str> = matches.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(texts, ["Alpha", "Beta", "beta", "ls b", "ls a"]);
    }

    /// U29, UI-150: what a list that opens by itself has: always, or for what comes after the command only.
    #[test]
    fn u29_what_opens_by_itself() {
        let left = |line, word, completes| {
            let matches = [(Kind::Word, "commit"), (Kind::Line, "git commit")];
            let mut found = found(line, word, &matches);
            leave_what_opens_by_itself(&mut found, completes);
            found.matches.len()
        };
        for (line, word, parameters, always) in [
            ("git c", "c", 1, 2),
            ("git ", "", 1, 2),
            (" gi", "gi", 0, 2),
            ("  ", "", 0, 0),
        ] {
            assert_eq!(
                left(line, word, Completes::Parameters),
                parameters,
                "{line}"
            );
            assert_eq!(left(line, word, Completes::Always), always, "{line}");
        }
        assert_eq!(left("git commit", "commit", Completes::Parameters), 0);
    }

    /// U29: the choice stays with its match when the list changes, and is in sight.
    #[test]
    fn u29_the_choice_stays_with_its_match() {
        let mut list = Completion {
            tab: 1,
            why: Why::Asked,
            found: None,
            chosen: None,
            first: 0,
            waits: false,
            is_behind: false,
            takes: None,
        };
        let names: Vec<String> = (0..30).map(|n| format!("n{n}")).collect();
        let all: Vec<_> = names.iter().map(|it| (Kind::Word, it.as_str())).collect();
        list.hear(found("", "", &all));
        assert_eq!((list.chosen, list.first), (Some(0), 0));
        list.choose(12);
        assert_eq!((list.chosen, list.first), (Some(12), 3));
        list.choose(5);
        assert_eq!(list.first, 3);
        list.choose(1);
        assert_eq!(list.first, 1);
        list.choose(20);
        list.hear(found("", "", &all[2..]));
        assert_eq!((list.chosen, list.first), (Some(18), 9));
        list.hear(found("", "", &all[..2]));
        assert_eq!((list.chosen, list.first), (Some(0), 0));
        list.why = Why::Typed;
        list.hear(found("", "", &all[4..]));
        assert_eq!(list.chosen, None);
    }
}
