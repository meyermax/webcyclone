//! A value over the code (R10, R11, RN-57, RN-58, docs/decisions/0203): the popup of Quick Evaluate, and the one that comes
//! when the pointer rests on a name while a program stands. It is where the documentation of a name is and goes when it
//! does; what the program says takes the place of what the language says. What is in an object opens in the popup.

use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    time::Duration,
};

use rune::{
    Align, Cursor, El, Key, KeyEvent, Mods, ScrollSpec, Side, TextStyle, Tx, col, row, text,
};
use webcyclone_core::{
    api::{texts::Label, themes::ColorRole, tool_windows::TreeNode},
    debugger::inspect::Manner,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    expression::{self, Expression},
    variables::{self, QUICK, Value},
};
use crate::{
    editor::{
        follow_the_front,
        language::{
            self,
            documentation::ON_MOUSE_MOVE,
            view::{GAP, HOVER, card},
        },
    },
    icons, scroll_bars,
    window::State,
};

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
const ROW: f32 = 22.;
const INDENT: f32 = 16.;
const ARROW: f32 = 16.;
/// The program works on a value that nobody pressed for no longer than this.
const BY_ITSELF: Duration = Duration::from_secs(1);
/// The popup is as large as its value, up to this; more scrolls.
const WIDTH: f32 = 560.;
const HEIGHT: f32 = 280.;
/// A longer text has the popup for itself.
const IN_A_ROW: usize = 80;
/// So much of a long text is in the popup.
const LONGEST: usize = 10_000;

pub fn row_key(node: &str) -> String {
    format!(
        "debugger-value-{}",
        node.replace('%', "%25").replace('/', "%2F")
    )
}

/// The popup of a window.
#[derive(Default)]
pub struct Quick {
    /// The place that the pointer rests at.
    pub(super) pointed: Option<usize>,
    /// The number of the last question: the answers to the ones before it come too late.
    number: u64,
    asked: Option<Asked>,
    shown: Option<Shown>,
    answers: Answers,
}

/// The way of the answers from the threads of the core.
struct Answers(async_channel::Sender<Said>, async_channel::Receiver<Said>);

impl Default for Answers {
    fn default() -> Self {
        let (sender, answers) = async_channel::unbounded();
        Self(sender, answers)
    }
}

/// A question on its way.
struct Asked {
    /// The tab and the version of its text.
    tab: u64,
    version: u32,
    place: Range<usize>,
    /// The person asked for it, else the pointer rests there.
    is_asked: bool,
}

struct Said {
    number: u64,
    what: What,
}

enum What {
    Value(Result<Value, String>),
    Parts(String, Vec<TreeNode>),
}

/// The value in the popup.
struct Shown {
    root: TreeNode,
    /// A text of several lines, or an error: there is nothing to open in it.
    text: Option<(String, bool)>,
    parts: HashMap<String, Vec<TreeNode>>,
    open: BTreeSet<String>,
    /// The row that the arrows are at.
    selected: usize,
}

impl Shown {
    fn of(name: &str, value: Result<Value, String>) -> Self {
        let (root, text) = match value {
            Ok(value) => {
                let remote = &value.value;
                let is_long = remote.text.len() > IN_A_ROW || remote.text.contains('\n');
                let is_long = is_long && remote.kind == "string";
                let text = is_long.then(|| (remote.text.clone(), false));
                (variables::root(QUICK, &value), text)
            }
            Err(error) => {
                let nothing = Value {
                    name: name.to_owned(),
                    value: webcyclone_core::debugger::Remote::default(),
                    path: String::new(),
                    place: None,
                };
                (variables::root(QUICK, &nothing), Some((error, true)))
            }
        };
        Self {
            open: root
                .expandable
                .then(|| QUICK.to_owned())
                .into_iter()
                .collect(),
            root,
            text,
            parts: HashMap::new(),
            selected: 0,
        }
    }

    /// The rows from top to bottom, with how deep each is.
    fn rows(&self) -> Vec<(usize, &TreeNode)> {
        let mut rows = Vec::new();
        let mut waiting = vec![(0, &self.root)];
        while let Some((depth, node)) = waiting.pop() {
            rows.push((depth, node));
            if self.open.contains(&node.id)
                && let Some(parts) = self.parts.get(&node.id)
            {
                waiting.extend(parts.iter().rev().map(|part| (depth + 1, part)));
            }
        }
        rows
    }
}

/// Quick Evaluate: the value of what is selected, or of the name at the caret.
pub(super) fn ask(s: &mut State) {
    follow_the_front(&mut s.editor);
    let place = s.editor.front().map(|tab| {
        let (one, other) = (tab.edit.anchor, tab.edit.focus);
        one.min(other)..one.max(other)
    });
    if let Some(place) = place {
        ask_at(s, place, true);
    }
}

/// The pointer rests at a place: the program says what the name there is, else the language does.
fn rests(s: &mut State, at: usize) {
    if !ask_at(s, at..at, false) {
        documentation(s, at);
    }
}

fn documentation(s: &mut State, at: usize) {
    if language::is_on(&s.editor, ON_MOUSE_MOVE) {
        language::ask_hover(&mut s.editor, Some(at));
    }
}

/// Asks for the value of the expression at a place. Whether there is one, and a program to ask.
fn ask_at(s: &mut State, place: Range<usize>, is_asked: bool) -> bool {
    let Some(tab) = s.editor.front() else {
        return false;
    };
    let found = expression::at(&tab.language, &tab.snapshot, place);
    let Some(found) = found.filter(|_| s.editor.parts.debugger.stands()) else {
        return false;
    };
    let (tab, version) = (tab.id, tab.version);
    ask_for(s, tab, version, found, is_asked)
}

/// Asks for the value of an expression that stands at a place of a tab.
pub(super) fn ask_for(
    s: &mut State,
    tab: u64,
    version: u32,
    Expression { range, code }: Expression,
    is_asked: bool,
) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let quick = &mut s.editor.parts.debugger.quick;
    quick.number += 1;
    quick.asked = Some(Asked {
        tab,
        version,
        place: range,
        is_asked,
    });
    let (number, sender) = (quick.number, quick.answers.0.clone());
    let (parts, bell) = (project.debugger.clone(), s.bell.clone());
    project.runtime.spawn(Box::pin(async move {
        // What nobody asked for changes nothing in the program.
        let manner = Manner {
            changes_nothing: !is_asked,
            within: (!is_asked).then_some(BY_ITSELF),
        };
        let value = variables::evaluate(&parts.looking, QUICK, &code, manner).await;
        if let Some(value) = value {
            let what = What::Value(value);
            let _ = sender.try_send(Said { number, what });
            bell.ring();
        }
    }));
    true
}

/// Asks for what is in the value of a node.
fn ask_for_the_parts(s: &State, of: &str) {
    let Some(project) = &s.project else {
        return;
    };
    let quick = &s.editor.parts.debugger.quick;
    let (number, sender) = (quick.number, quick.answers.0.clone());
    let (parts, bell, of) = (project.debugger.clone(), s.bell.clone(), of.to_owned());
    project.runtime.spawn(Box::pin(async move {
        let nodes = variables::nodes(&parts.looking, Some(&of)).await;
        let what = What::Parts(of, nodes.unwrap_or_default());
        let _ = sender.try_send(Said { number, what });
        bell.ring();
    }));
}

/// What the pointer asks for and what the program answered. Whether the window has to be built again.
pub(super) fn poll(s: &mut State) -> bool {
    if let Some(at) = s.editor.parts.debugger.quick.pointed.take() {
        rests(s, at);
    }
    let mut changed = false;
    while let Ok(Said { number, what }) = s.editor.parts.debugger.quick.answers.1.try_recv() {
        if number == s.editor.parts.debugger.quick.number {
            changed |= heard(s, what);
        }
    }
    changed
}

fn heard(s: &mut State, what: What) -> bool {
    let quick = &mut s.editor.parts.debugger.quick;
    let value = match what {
        What::Parts(of, nodes) => {
            if let Some(shown) = &mut quick.shown {
                shown.parts.insert(of, nodes);
            }
            return true;
        }
        What::Value(value) => value,
    };
    let Some(asked) = quick.asked.take() else {
        return false;
    };
    let front = s.editor.front();
    let front = front.filter(|tab| (tab.id, tab.version) == (asked.tab, asked.version));
    let Some(name) = front.map(|tab| tab.snapshot[asked.place.clone()].to_owned()) else {
        return false;
    };
    // What a function does, its documentation says; a name that the program does not know may be one of the types.
    let is_said = match &value {
        Ok(value) => value.value.kind != "function",
        Err(_) => false,
    };
    if !asked.is_asked && !is_said {
        documentation(s, asked.place.start);
        return false;
    }
    let shown = Shown::of(&name, value);
    let has_more = shown.root.expandable;
    s.editor.parts.debugger.quick.shown = Some(shown);
    let language = &mut s.editor.language;
    language.show_a_value(asked.place, asked.is_asked);
    if has_more {
        ask_for_the_parts(s, QUICK);
    }
    true
}

/// The program goes on: what the popup says is over.
pub(super) fn close(s: &mut State) {
    let quick = &mut s.editor.parts.debugger.quick;
    quick.asked = None;
    quick.shown = None;
    if s.editor.language.has_a_value() {
        s.editor.language.close_hover();
    }
}

/// Opens a node, or closes it.
fn toggle(s: &mut State, node: &str) {
    let Some(shown) = &mut s.editor.parts.debugger.quick.shown else {
        return;
    };
    if !shown.open.remove(node) {
        shown.open.insert(node.to_owned());
        if !shown.parts.contains_key(node) {
            ask_for_the_parts(s, node);
        }
    }
}

/// The arrows go through the popup that the person asked for, as through a tree.
pub(super) fn key(s: &mut State, event: &KeyEvent) -> bool {
    let is_asked = s
        .editor
        .language
        .hover()
        .is_some_and(|hover| hover.is_asked);
    if !is_asked || !s.editor.language.has_a_value() || event.mods != Mods::NONE {
        return false;
    }
    let Some(shown) = &mut s.editor.parts.debugger.quick.shown else {
        return false;
    };
    let rows = shown.rows();
    let last = rows.len() - 1;
    let at = shown.selected.min(last);
    let (depth, node) = rows[at];
    let (id, is_open) = (node.id.clone(), shown.open.contains(&node.id));
    let can_open = node.expandable;
    let parent = rows[..at].iter().rposition(|(above, _)| *above < depth);
    match event.key {
        Key::Up => shown.selected = at.saturating_sub(1),
        Key::Down => shown.selected = (at + 1).min(last),
        Key::Left if is_open => toggle(s, &id),
        Key::Left => shown.selected = parent.unwrap_or(at),
        Key::Right if can_open && !is_open => toggle(s, &id),
        Key::Right if can_open => shown.selected = (at + 1).min(last),
        Key::Right => {}
        Key::Enter if can_open => toggle(s, &id),
        _ => return false,
    }
    true
}

/// The popup over the expression at `place`.
pub(in crate::editor) fn popup(s: &State, place: [f32; 4]) -> Option<El> {
    let look = &s.look;
    let shown = s.editor.parts.debugger.quick.shown.as_ref()?;
    let hover = s.editor.language.hover()?;
    let body = col()
        .w_full()
        .max_h(HEIGHT)
        .px(4.)
        .py(4.)
        .scroll(ScrollSpec::default());
    let body = match &shown.text {
        Some((words, is_an_error)) => {
            let color = match is_an_error {
                true => look.color(ColorRole::Error),
                false => look.popup_text(),
            };
            let end = words.floor_char_boundary(LONGEST);
            let words = text(words[..end].to_owned())
                .key(row_key(QUICK))
                .font(TEXT)
                .color(color)
                .wrap()
                .selectable(true);
            body.child(col().px(6.).py(2.).child(words))
        }
        None => {
            let rows = shown.rows();
            let selected = hover.is_asked.then_some(shown.selected.min(rows.len() - 1));
            let rows = rows.into_iter().enumerate();
            body.children(rows.map(|(at, (depth, node))| {
                let is_open = shown.open.contains(&node.id);
                line(node, depth, is_open, selected == Some(at), look)
            }))
        }
    };
    let card = card(HOVER, look)
        .role("tooltip")
        .label(words_of(&shown.root))
        .max_w(WIDTH)
        .on_hover_change(|s: &mut State, over, tx: &mut Tx| {
            language::over_the_hover(&mut s.editor, over, tx);
        })
        .child(scroll_bars::down(body, look));
    Some(card.anchored_rect(place, Side::Bottom, Align::Start, GAP))
}

fn name_of(node: &TreeNode) -> &str {
    match &node.label {
        Label::Data(name) => name,
        // The names of the values are data.
        Label::Message(_) => "",
    }
}

/// `total = 42`.
fn words_of(node: &TreeNode) -> String {
    let value = node.detail.as_deref().unwrap_or_default();
    format!("{} = {value}", name_of(node))
}

fn line(node: &TreeNode, depth: usize, is_open: bool, is_selected: bool, look: &Look) -> El {
    let arrow = row().w(ARROW).h_full().shrink_by(0.).center_y();
    let arrow = match node.expandable {
        true => arrow.child(icons::chevron(is_open).element(look.dark, ARROW, None)),
        false => arrow,
    };
    let words = |words: &str, color| text(words.to_owned()).font(TEXT).color(color).nowrap();
    let id = node.id.clone();
    let line = row()
        .key(row_key(&node.id))
        .role("treeitem")
        .label(words_of(node))
        .says_selected(is_selected)
        .w_full()
        .h(ROW)
        .shrink_by(0.)
        .pl(INDENT * depth as f32)
        .pr(8.)
        .center_y()
        .radius(3.)
        .preserve_focus_on_press(true)
        .child(arrow)
        .child(words(name_of(node), look.color(ColorRole::Graph4)))
        .child(words(" = ", look.muted()))
        .child(
            words(
                node.detail.as_deref().unwrap_or_default(),
                look.popup_text(),
            )
            .truncate(),
        );
    let line = match is_selected {
        true => line.fill(look.selected_row()),
        false => line,
    };
    match node.expandable {
        true => line
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State, _: &mut Tx| toggle(s, &id)),
        false => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, expandable: bool) -> TreeNode {
        TreeNode {
            id: id.into(),
            label: Label::Data(id.into()),
            matches: Vec::new(),
            detail: Some("1".into()),
            icon: None,
            expandable,
            expanded: false,
            busy: false,
            path: None,
            check: None,
        }
    }

    /// R10: the rows of the popup are the open nodes with their parts, each deeper than the one it is in.
    #[test]
    fn r10_the_rows_of_the_popup() {
        let mut shown = Shown {
            root: node("q", true),
            text: None,
            parts: HashMap::new(),
            open: BTreeSet::from(["q".to_owned()]),
            selected: 0,
        };
        let rows = |shown: &Shown| -> Vec<(usize, String)> {
            let rows = shown.rows().into_iter();
            rows.map(|(depth, node)| (depth, node.id.clone())).collect()
        };
        assert_eq!(rows(&shown), [(0, "q".to_owned())]);
        shown
            .parts
            .insert("q".into(), vec![node("q/a", true), node("q/b", false)]);
        shown.parts.insert("q/a".into(), vec![node("q/a/c", false)]);
        let row = |depth, id: &str| (depth, id.to_owned());
        assert_eq!(rows(&shown), [row(0, "q"), row(1, "q/a"), row(1, "q/b")]);
        shown.open.insert("q/a".into());
        let open = [row(0, "q"), row(1, "q/a"), row(2, "q/a/c"), row(1, "q/b")];
        assert_eq!(rows(&shown), open);
        assert_eq!(words_of(&node("total", false)), "total = 1");
        assert_eq!(row_key("q/a%2F"), "debugger-value-q%2Fa%252F");
    }
}
