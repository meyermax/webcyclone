//! Grey text (L9, LG-119, LG-120, LG-131, docs/decisions/0211): what a service offers to go on with stands behind the
//! caret and is no part of the text. Tab takes all of it, ⌥→ a word, ⌘→ a line, Escape puts it away; who types the same
//! goes on through it.
//!
//! Who makes it is a [`Source`], and the program has none yet: which service or model it is, a person chooses. A source
//! gets the code around the caret only in a project that they trust, and never of a file that `.aiignore` names.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use rune::{El, Key, KeyEvent, Mods, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{BoxFuture, commands::Command, errors::ApiError, manifest::Contribution},
    suggestions::{IGNORE_FILES, Ignored, is_closing, next_line, next_word, without_closed},
};

use super::{
    Editor, Tab,
    code_view::rows::Rows,
    edits, follow_the_front,
    language::{
        ask::{Question, Questions},
        tools::say,
    },
    view::{PAD_X, PAD_Y},
};
use crate::{projects, window::State};

/// Asks for a suggestion at the caret now, and shows another one of the same answer.
pub const SHOW: &str = "editor.suggestion-show";
pub const NEXT: &str = "editor.suggestion-next";
pub const PREVIOUS: &str = "editor.suggestion-previous";
const COMMANDS: [(&str, &str); 3] = [
    (SHOW, "editor.grey.commands.show"),
    (NEXT, "editor.grey.commands.next"),
    (PREVIOUS, "editor.grey.commands.previous"),
];
const IN_AN_EDITOR: &str = "editor";

/// The keys of what is drawn: the end of the line of the caret, and the lines after it.
pub const FIRST_LINE: &str = "grey-first-line";
pub const OTHER_LINES: &str = "grey-other-lines";

/// So long the text stays the same before a source is asked, in seconds.
const PAUSE: f64 = 0.3;
/// So much of the code around the caret a source gets, in bytes.
const BEFORE: usize = 8 * 1024;
const AFTER: usize = 2 * 1024;
/// The last bytes before a suggestion tell whether it still belongs there.
const TAIL: usize = 32;
/// More lines of a suggestion are not drawn.
const LINES: usize = 20;
/// How strong the grey text is.
const STRENGTH: f32 = 0.5;

/// What a source is asked with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// From the root of the project.
    pub path: String,
    pub language: String,
    pub before: String,
    pub after: String,
}

/// A service or a model that goes on with a code.
pub trait Source: Send + Sync {
    /// The suggestions, the best one first. An error is for the person.
    fn ask(&self, asked: Asked) -> BoxFuture<'static, Answer>;
}

/// The suggestions, or why there are none.
type Answer = Result<Vec<String>, String>;

/// Where an answer belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Of {
    tab: u64,
    at: usize,
    tail: String,
    /// A person asked: they hear why there is nothing.
    by_person: bool,
}

struct Shown {
    of: Of,
    texts: Vec<String>,
    chosen: usize,
}

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub source: Option<Arc<dyn Source>>,
    questions: Option<Questions<(Of, Answer)>>,
    asking: Option<Question>,
    /// The text changed, and when a source is asked about it.
    is_changed: bool,
    due: Option<f64>,
    shown: Option<Shown>,
}

pub fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.map(|(id, title)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(IN_AN_EDITOR.into()),
            parameters: Vec::new(),
        })
    });
    commands.into()
}

/// The place of the caret in the tab in front, when a suggestion may stand there: nothing is selected, one caret, and
/// behind it are only the signs that close something.
fn place(tab: &Tab) -> Option<usize> {
    let edit = &tab.edit;
    let caret = edit.focus;
    let is_one = edit.anchor == caret && !edit.has_extra_carets() && !tab.is_composing();
    let rest = edit.text.get(caret..)?.lines().next().unwrap_or_default();
    (is_one && is_closing(rest)).then_some(caret)
}

/// The end of a text that is no longer than this, from the beginning of a letter.
fn end_of(text: &str, most: usize) -> &str {
    let from = text.len().saturating_sub(most);
    let from = (from..=text.len()).find(|at| text.is_char_boundary(*at));
    &text[from.unwrap_or(text.len())..]
}

fn beginning_of(text: &str, most: usize) -> &str {
    let to = most.min(text.len());
    let to = (0..=to).rev().find(|at| text.is_char_boundary(*at));
    &text[..to.unwrap_or_default()]
}

impl Shown {
    /// What of the suggestion is left behind the caret: the text says how much of it is there already. `None`: it does not
    /// belong here any more.
    fn rest(&self, tab: &Tab) -> Option<&str> {
        let caret = place(tab).filter(|_| tab.id == self.of.tab)?;
        let text = &tab.edit.text;
        let belongs = text.get(..self.of.at)?.ends_with(&self.of.tail);
        let typed = text.get(self.of.at..caret)?;
        let whole = self.texts.get(self.chosen)?;
        let rest = whole.strip_prefix(typed).filter(|rest| !rest.is_empty());
        rest.filter(|_| belongs)
    }
}

/// What is offered in the text in front; `None`: nothing.
fn offered(editor: &Editor) -> Option<&str> {
    editor.parts.grey.shown.as_ref()?.rest(editor.front()?)
}

/// Whether grey text stands in the tab.
pub fn is_in(s: &State, tab: &Tab) -> bool {
    s.editor.front == Some(tab.id) && offered(&s.editor).is_some()
}

pub fn text_changed(editor: &mut Editor) {
    editor.parts.grey.is_changed = true;
}

/// The start of a frame. Whether something is drawn otherwise.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if s.editor.parts.grey.source.is_none() {
        return false;
    }
    let mut changed = false;
    let answers = s.editor.parts.grey.questions.as_ref();
    for (_, (of, answer)) in answers.map(Questions::drain).unwrap_or_default() {
        s.editor.parts.grey.asking = None;
        changed |= heard(&mut s.editor, of, answer);
    }
    let own = &mut s.editor.parts.grey;
    if std::mem::take(&mut own.is_changed) {
        own.due = Some(now + PAUSE);
        // What it was asked about is another text now, unless the person types what it says.
        own.asking = None;
    }
    if own.shown.is_some() && offered(&s.editor).is_none() {
        s.editor.parts.grey.shown = None;
        changed = true;
    }
    match s.editor.parts.grey.due {
        Some(due) if due <= now => {
            s.editor.parts.grey.due = None;
            if offered(&s.editor).is_none() {
                ask(s, false);
            }
        }
        Some(due) => tx.wake_at(due),
        None => {}
    }
    changed
}

fn heard(editor: &mut Editor, of: Of, answer: Answer) -> bool {
    let by_person = of.by_person;
    let texts = match answer {
        Ok(texts) => texts,
        Err(reason) => {
            // Nobody waits for the ones that come by themselves.
            if by_person {
                say(editor, reason);
            }
            return by_person;
        }
    };
    let rest = editor.front().and_then(|tab| {
        let rest = tab.edit.text.get(tab.edit.focus..)?.lines().next();
        Some(rest.unwrap_or_default().to_owned())
    });
    let rest = rest.unwrap_or_default();
    let texts = texts
        .iter()
        .map(|text| without_closed(text, &rest).to_owned());
    let mut texts: Vec<String> = texts.filter(|text| !text.trim().is_empty()).collect();
    texts.dedup();
    if texts.is_empty() && by_person {
        say(editor, t!("editor.grey.nothing").into_owned());
    }
    editor.parts.grey.shown = Some(Shown {
        of,
        texts,
        chosen: 0,
    });
    true
}

/// Asks the source about the place of the caret.
fn ask(s: &mut State, by_person: bool) {
    let (Some(project), Some(tab)) = (s.project.clone(), s.editor.front()) else {
        return;
    };
    let Some(source) = s.editor.parts.grey.source.clone() else {
        if by_person {
            say(&mut s.editor, t!("editor.grey.no_source").into_owned());
        }
        return;
    };
    if !project.trust.is_trusted() {
        if by_person {
            say(&mut s.editor, t!("editor.grey.not_trusted").into_owned());
        }
        return;
    }
    // A file outside of the project belongs to somebody else.
    let is_inside = !Path::new(&tab.name).is_absolute();
    let Some(at) = place(tab).filter(|_| is_inside) else {
        return;
    };
    let whole = &tab.edit.text;
    let (before, after) = whole.split_at(at);
    let of = Of {
        tab: tab.id,
        at,
        tail: end_of(before, TAIL).to_owned(),
        by_person,
    };
    let asked = Asked {
        path: tab.name.clone(),
        language: tab.language.clone(),
        before: end_of(before, BEFORE).to_owned(),
        after: beginning_of(after, AFTER).to_owned(),
    };
    let root = project.root.clone();
    let own = &mut s.editor.parts.grey;
    let bell = &s.bell;
    let questions = own
        .questions
        .get_or_insert_with(|| Questions::new(project.runtime.clone(), bell));
    let question = questions.ask(move |_| async move {
        // The rules are read each time: they may have been written a moment ago.
        let answer = match is_ignored(root, asked.path.clone()).await {
            true => Err(t!("editor.grey.ignored").into_owned()),
            false => source.ask(asked).await,
        };
        (of, answer)
    });
    own.asking = Some(question);
}

/// Whether a file of the project may not be seen by a service. A disk that does not answer keeps it from them too.
async fn is_ignored(root: PathBuf, path: String) -> bool {
    let (says, said) = async_channel::bounded(1);
    projects::aside(move || {
        let mut ignored = Ignored::default();
        for name in IGNORE_FILES {
            // The files with the rules of other tools count too.
            if let Ok(rules) = fs::read_to_string(root.join(name)) {
                ignored.read(&rules);
            }
        }
        let _ = says.try_send(ignored.has(&path));
    });
    said.recv().await.unwrap_or(true)
}

/// Does a command of the part; `None`: it is not one.
pub fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    if !COMMANDS.iter().any(|(id, _)| *id == command) {
        return None;
    }
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    let is_there = offered(&s.editor).is_some();
    match s.editor.parts.grey.shown.as_mut().filter(|_| is_there) {
        Some(shown) if command != SHOW => {
            // Only the ones that go on with what is typed of the first one.
            let count = shown.texts.len();
            let step = if command == NEXT { 1 } else { count - 1 };
            shown.chosen = (shown.chosen + step) % count;
        }
        _ => ask(s, true),
    }
    Some(Ok(()))
}

/// The keys of a suggestion that is seen. A list of completion that is open has them first.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    if s.editor.parts.grey.shown.is_none() {
        return false;
    }
    let Some(rest) = offered(&s.editor).map(str::to_owned) else {
        return false;
    };
    let is_mac = cfg!(target_os = "macos");
    let mods = &event.mods;
    // Off macOS Control is the primary key too, on it the Command key is another one of its own.
    let of_a_word = match is_mac {
        true => mods.alt && !mods.cmd && !mods.ctrl && !mods.shift,
        false => mods.ctrl && !mods.alt && !mods.shift,
    };
    let of_a_line = mods.cmd && !mods.alt && !mods.ctrl && !mods.shift;
    let length = match &event.key {
        Key::Escape if event.mods == Mods::NONE => {
            s.editor.parts.grey.shown = None;
            return true;
        }
        Key::Tab if event.mods == Mods::NONE => rest.len(),
        Key::Right if of_a_word => next_word(&rest),
        Key::Right if is_mac && of_a_line => next_line(&rest),
        Key::End if !is_mac && event.mods == Mods::NONE => next_line(&rest),
        _ => return false,
    };
    take(&mut s.editor, &rest[..length])
}

/// Puts a part of the suggestion into the text: the rest of it goes on behind it.
fn take(editor: &mut Editor, part: &str) -> bool {
    let Some((id, caret)) = editor.front().map(|tab| (tab.id, tab.edit.focus)) else {
        return false;
    };
    let after = caret + part.len();
    edits::make(
        editor,
        id,
        &[(caret..caret, part.to_owned())],
        Some((after, after)),
    )
}

/// The grey text of the tab: `left` is where the field of the text begins.
pub fn view(s: &State, tab: &Tab, rows: &Rows, style: TextStyle, left: f32) -> Vec<El> {
    let look = &s.look;
    let shown = s.editor.parts.grey.shown.as_ref();
    let is_front = s.editor.front == Some(tab.id) && *tab.edit.text == *tab.snapshot;
    let Some(rest) = shown.filter(|_| is_front).and_then(|shown| shown.rest(tab)) else {
        return Vec::new();
    };
    let caret = tab.edit.focus;
    let line = style.line_px();
    let of = rows.shown(tab.caret_line);
    let (part, from_left) = tab.in_its_row(of, caret, style);
    let x = left + PAD_X + from_left;
    let y = PAD_Y + (rows.of(of) + part) as f32 * line;
    let color = look.text().alpha(STRENGTH);
    let grey = |words: &str| text(words.to_owned()).font(style).color(color).nowrap();
    let mut lines = rest.split('\n');
    let first = lines.next().unwrap_or_default();
    // The signs behind the caret stand under the grey text: they are drawn once more after it.
    let behind = tab.edit.text[caret..].lines().next().unwrap_or_default();
    let behind = (!behind.is_empty()).then(|| {
        text(behind.to_owned())
            .font(style)
            .color(look.text())
            .nowrap()
            .a11y_hidden()
    });
    let mut drawn = vec![
        row()
            .key(FIRST_LINE)
            .pin(Some(x), Some(y), None, None)
            .h(line)
            .fill(look.editor_card())
            .role("status")
            .label(t!("editor.grey.offered", code = rest).into_owned())
            .child(grey(first).a11y_hidden())
            .children(behind),
    ];
    let others: Vec<&str> = lines.take(LINES).collect();
    if !others.is_empty() {
        // Rune has no room between the lines: they stand over the ones below on a ground of their own.
        drawn.push(
            col()
                .key(OTHER_LINES)
                .pin(Some(left + PAD_X), Some(y + line), None, None)
                .fill(look.editor_card())
                .border(1., look.border())
                .children(
                    others
                        .into_iter()
                        .map(|words| grey(words).h(line).a11y_hidden()),
                ),
        );
    }
    drawn
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use rune::Runtime;

    use super::*;
    use crate::{
        editor::tests::{front_text, open, press, run as run_command, typed, window},
        testing::{TestProject, settle, wait_until},
    };

    /// Offers the same to every question, and remembers what it was asked.
    #[derive(Default)]
    struct Fake {
        offers: Vec<&'static str>,
        asked: Mutex<Vec<Asked>>,
    }

    impl Source for Fake {
        fn ask(&self, asked: Asked) -> BoxFuture<'static, Result<Vec<String>, String>> {
            self.asked.lock().unwrap().push(asked);
            let offers = self.offers.iter().map(|it| (*it).to_owned()).collect();
            Box::pin(async move { Ok(offers) })
        }
    }

    fn started(project: &TestProject, offers: &[&'static str]) -> (Runtime<State>, Arc<Fake>) {
        let mut rt = window(project);
        open(&mut rt, "a.ts");
        rt.state.project.as_ref().unwrap().trust.set(true);
        let source = Arc::new(Fake {
            offers: offers.to_vec(),
            ..Fake::default()
        });
        rt.state.editor.parts.grey.source = Some(source.clone());
        settle(&mut rt, 2);
        (rt, source)
    }

    fn is_offered(s: &State, rest: &str) -> bool {
        offered(&s.editor) == Some(rest)
    }

    const WORD: Mods = Mods {
        alt: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        cmd: !cfg!(target_os = "macos"),
        ..Mods::NONE
    };

    /// L9, LG-119, LG-120: after a pause the source is asked with the code around the caret; the letters that are the same
    /// go through the suggestion, ⌥→ takes a word of it and Tab the rest, and one undo takes that back.
    #[test]
    fn l9_lg119_a_suggestion_is_typed_through_and_taken() {
        let project = TestProject::new().file("a.ts", "\nconst after = 1;\n");
        let (mut rt, source) = started(&project, &["st user = load();", "st other"]);
        typed(&mut rt, "con");
        wait_until(&mut rt, "the suggestion", |s| {
            is_offered(s, "st user = load();")
        });
        let asked = source.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "one question for three letters");
        assert_eq!(
            (asked[0].before.as_str(), asked[0].after.as_str()),
            ("con", "\nconst after = 1;\n")
        );
        settle(&mut rt, 2);
        assert!(rt.presented(FIRST_LINE).is_some());
        assert_eq!(
            front_text(&rt),
            "con\nconst after = 1;\n",
            "it is no part of the text"
        );
        typed(&mut rt, "s");
        wait_until(&mut rt, "the rest of it", |s| {
            is_offered(s, "t user = load();")
        });
        press(&mut rt, Key::Right, WORD);
        press(&mut rt, Key::Right, WORD);
        assert!(front_text(&rt).starts_with("const user\n"));
        settle(&mut rt, 2);
        assert!(is_offered(&rt.state, " = load();"));
        press(&mut rt, Key::Tab, Mods::NONE);
        settle(&mut rt, 2);
        assert!(front_text(&rt).starts_with("const user = load();\n"));
        assert!(offered(&rt.state.editor).is_none() && rt.presented(FIRST_LINE).is_none());
    }

    /// L9, LG-119: a suggestion is of the code before it: when that is another one, such as after a correction of a tool, it
    /// is not offered, though the caret stands where it stood.
    #[test]
    fn l9_lg119_a_suggestion_goes_with_the_code_before_it() {
        let project = TestProject::new().file("a.ts", "\n");
        let (mut rt, _source) = started(&project, &["st user = load();"]);
        typed(&mut rt, "con");
        wait_until(&mut rt, "the suggestion", |s| {
            is_offered(s, "st user = load();")
        });
        let id = rt.state.editor.front.unwrap();
        let edit = &mut rt.state.editor.tab_mut(id).unwrap().edit;
        edit.text.replace_range(..1, "k");
        assert_eq!((edit.text.as_str(), edit.focus), ("kon\n", 3));
        assert_eq!(offered(&rt.state.editor), None);
    }

    /// L9, LG-119: nobody is asked in the middle of a code; the signs that close something may stand behind the caret.
    #[test]
    fn l9_lg119_only_closing_signs_stand_behind() {
        let project = TestProject::new().file("a.ts", "load();\n");
        let (mut rt, source) = started(&project, &["st user"]);
        typed(&mut rt, "con");
        // The pause is over, and no question is on its way.
        settle(&mut rt, 60);
        let own = &rt.state.editor.parts.grey;
        assert!(!own.is_changed && own.due.is_none());
        assert!(own.asking.is_none() && own.shown.is_none());
        assert!(source.asked.lock().unwrap().is_empty());

        let project = TestProject::new().file("a.ts", "\"));\n");
        let (mut rt, _source) = started(&project, &["st user"]);
        typed(&mut rt, "con");
        wait_until(&mut rt, "the suggestion", |s| is_offered(s, "st user"));
    }

    /// L9, LG-120: another suggestion of the same answer; Escape and other letters put it away, and Tab is Tab again.
    #[test]
    fn l9_lg120_another_suggestion_and_none() {
        let project = TestProject::new().file("a.ts", "\n");
        let (mut rt, _source) = started(&project, &["one\n  two", "three", "four"]);
        run_command(&rt, SHOW, Vec::new());
        wait_until(&mut rt, "the suggestion", |s| is_offered(s, "one\n  two"));
        settle(&mut rt, 2);
        assert!(rt.presented(OTHER_LINES).is_some());
        run_command(&rt, NEXT, Vec::new());
        wait_until(&mut rt, "the other one", |s| is_offered(s, "three"));
        run_command(&rt, PREVIOUS, Vec::new());
        wait_until(&mut rt, "the first one", |s| is_offered(s, "one\n  two"));
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt, 2);
        assert!(offered(&rt.state.editor).is_none());
        run_command(&rt, SHOW, Vec::new());
        wait_until(&mut rt, "it again", |s| is_offered(s, "one\n  two"));
        typed(&mut rt, "x");
        settle(&mut rt, 2);
        assert!(offered(&rt.state.editor).is_none());
        press(&mut rt, Key::Tab, Mods::NONE);
        assert!(front_text(&rt).starts_with("x  "), "{:?}", front_text(&rt));
    }

    /// L9, LG-131: a file that `.aiignore` names is never given away, nor is one of a project without trust.
    #[test]
    fn l9_lg131_what_no_source_sees() {
        let project = TestProject::new()
            .file("a.ts", "\n")
            .file(".aiignore", "*.ts\n");
        let (mut rt, source) = started(&project, &["one"]);
        run_command(&rt, SHOW, Vec::new());
        wait_until(&mut rt, "why there is none", |s| {
            s.editor
                .language
                .tools
                .note()
                .is_some_and(|note| note.contains(".aiignore"))
        });
        assert!(source.asked.lock().unwrap().is_empty());

        let project = TestProject::new().file("a.ts", "\n");
        let (mut rt, source) = started(&project, &["one"]);
        rt.state.project.as_ref().unwrap().trust.set(false);
        run_command(&rt, SHOW, Vec::new());
        wait_until(&mut rt, "why there is none", |s| {
            s.editor
                .language
                .tools
                .note()
                .is_some_and(|note| note.contains("trust"))
        });
        typed(&mut rt, "a");
        settle(&mut rt, 60);
        assert!(source.asked.lock().unwrap().is_empty());
    }
}
