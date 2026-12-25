//! What a person does with one problem (N13, docs/decisions/0184): its fixes from the window Problems (NV-103), its text
//! on the clipboard (NV-105), its first fix in the hint over the text (NV-109). The fixes are the actions the providers of
//! the language know at the place (`language::tools`), so a list opened here is the one of Show Context Actions.

use std::{ops::Range as Offsets, sync::Arc, time::Duration};

use rune::{Cursor, El, Tx, WakeKey, row, text as words};
use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Diagnostic,
    errors::ApiError,
    languages::{CodeActionKind, Location},
    manifest::Contribution,
    menus::{Menu, MenuItem},
    settings::Setting,
    text::Range,
    themes::ColorRole,
    values::{Value, ValueKind},
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{bulb, inspection, intentions, options, tree};
use crate::{
    editor::{
        Editor,
        language::{
            self,
            ask::{Question, Questions},
            tools::{self, Wanted},
            windows::PROBLEMS_WINDOW,
        },
        tab::Tab,
        text,
    },
    tool_windows::shown_keys,
    window::State,
};

/// The fixes of the problem that is selected in the window Problems, in its file.
pub const SHOW_FIXES: &str = "editor.show-problem-fixes";
/// The text of the selected problem, of the selected file or of all of them.
pub const COPY: &str = "editor.copy-problems";
/// The first fix of what is wrong at the caret, or of the problem whose hint is shown.
pub const APPLY_FIRST: &str = "editor.apply-first-fix";

/// The rows of the window Problems have the keys.
const IN_THE_WINDOW: &str = "tool-window == editor.problems && !editor && !terminal && !view";
/// The parameter of a command of the menu of a tool window: the selected element.
const ELEMENT: &str = "element";

/// How long the fixes of a file that was just opened wait for somebody to look at it: before that nobody knows them.
const LOOKED_AT_WITHIN: f64 = 10.;
const WAKE: WakeKey = WakeKey::new(0x4e31_0001);

pub const HINT_FIX: &str = "problem-hint-fix";
pub const HINT_MORE: &str = "problem-hint-more";

/// A problem of the window whose file is on its way to the front.
pub struct ToFix {
    place: Location,
    until: f64,
    /// The file came to the front with the caret at the place.
    is_open: bool,
    /// What was said about the file while it had no tab, such as by the check of the whole project: whoever said it has
    /// not looked at the text of the tab.
    known: Vec<Arc<[Diagnostic]>>,
}

/// What can be done about the problem whose hint is shown.
#[derive(Default)]
pub struct Hint {
    place: Offsets<usize>,
    version: u32,
    /// The title of the first fix; `None` when there are other actions only.
    first: Option<String>,
    has_actions: bool,
    asking: Option<Question>,
}

impl Hint {
    #[cfg(test)]
    pub(super) fn has_actions(&self) -> bool {
        self.has_actions
    }
}

/// The first fix, and whether there is anything to do at all.
pub type Known = (Option<String>, bool);

pub fn contributions() -> Vec<Contribution> {
    let of_the_window = |id: &str, title_key: &str| Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: Some(IN_THE_WINDOW.into()),
        parameters: vec![Parameter {
            name: ELEMENT.into(),
            kind: ValueKind::Text,
            // The keys and the menu of the window give the row; a command that needs it cannot have keys.
            required: false,
        }],
    };
    let item = |command: &str, order| MenuItem {
        command: command.into(),
        menu: Menu::ToolWindow(PROBLEMS_WINDOW.into()),
        group: 10,
        order,
    };
    let switch = |key: &str, description_key: &str| Setting {
        key: key.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    };
    let of_the_options = options::contributions();
    let own = vec![
        switch(bulb::SETTING, "editor.problems.settings.bulb").into(),
        switch(intentions::PREVIEW, "editor.problems.settings.preview").into(),
        of_the_window(SHOW_FIXES, "editor.problems.commands.show_fixes").into(),
        of_the_window(COPY, "editor.problems.commands.copy").into(),
        Command {
            id: APPLY_FIRST.into(),
            title_key: "editor.problems.commands.apply_first".into(),
            condition: Some(crate::key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into(),
        item(SHOW_FIXES, 10).into(),
        item(COPY, 20).into(),
    ];
    own.into_iter()
        .chain(of_the_options)
        .chain(inspection::contributions())
        .collect()
}

pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let element = args
        .iter()
        .find_map(|argument| match (&*argument.name, &argument.value) {
            (ELEMENT, Value::Text(element)) => Some(element.as_str()),
            _ => None,
        });
    let element = element.unwrap_or_default();
    match command {
        SHOW_FIXES => show_fixes(&mut s.editor, element, tx),
        options::VIEW_OPTIONS => options::open(s),
        COPY => {
            if let Some(copied) = text_of(&s.editor, element) {
                tx.copy(copied);
            }
        }
        APPLY_FIRST => {
            let place = hint_place(&s.editor).or_else(|| selection(&s.editor));
            if let Some(place) = place {
                s.editor.language.close_hover();
                tools::ask_actions(&mut s.editor, Wanted::FirstFix, place);
            }
        }
        command => return inspection::run(s, command, args),
    }
    Some(Ok(()))
}

// From the window Problems (NV-103).

/// Opens the file of the problem at its place; the list comes once the file was looked at ([`poll`]). A row of a file has
/// no fixes.
fn show_fixes(editor: &mut Editor, element: &str, tx: &mut Tx) {
    let place = element.strip_prefix(tree::PROBLEM).and_then(tree::place);
    let (Some(place), Some(link)) = (place, &editor.link) else {
        return;
    };
    let Some(shared) = link.windows.shared() else {
        return;
    };
    let known = match editor.named(&place.path) {
        Some(_) => Vec::new(),
        None => shared.diagnostics.of(&place.path),
    };
    shared.open(&place);
    editor.parts.problems.to_fix = Some(ToFix {
        place,
        until: tx.clock() + LOOKED_AT_WITHIN,
        is_open: false,
        known: known.into_iter().map(|said| said.diagnostics).collect(),
    });
    tx.wake_after_key(WAKE, Duration::from_secs_f64(LOOKED_AT_WITHIN));
}

/// A file came to the front because somebody opened it.
pub fn asked_for(editor: &mut Editor, id: u64) {
    let name = editor.tab(id).map(|tab| tab.name.clone());
    let to_fix = &mut editor.parts.problems.to_fix;
    let is_its = |to_fix: &ToFix| Some(&to_fix.place.path) == name.as_ref();
    match to_fix.take_if(|to_fix| is_its(to_fix)) {
        Some(it) => {
            *to_fix = Some(ToFix {
                is_open: true,
                ..it
            })
        }
        // The person opened another file meanwhile.
        None => *to_fix = None,
    }
}

/// The start of a frame. Whether the window has to be built again.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let moved = options::follow(&mut s.editor);
    ask_for_the_window(&mut s.editor, now);
    let bell = s.bell.clone();
    let hint = follow_the_hint(&mut s.editor, &bell);
    let preview = intentions::follow(&mut s.editor, &bell);
    moved | hint | preview | bulb::poll(&mut s.editor, now, &bell, tx)
}

fn ask_for_the_window(editor: &mut Editor, now: f64) {
    let Some(to_fix) = &editor.parts.problems.to_fix else {
        return;
    };
    let is_late = now + 1e-6 >= to_fix.until;
    let front = editor.front();
    let is_in_front = front.is_some_and(|tab| tab.name == to_fix.place.path);
    if !to_fix.is_open || !is_in_front {
        // It did not open, or the person went on.
        if is_late || to_fix.is_open {
            editor.parts.problems.to_fix = None;
        }
        return;
    }
    let is_looked_at = front.is_some_and(|tab| is_looked_at(editor, tab, &to_fix.known));
    if !is_looked_at && !is_late {
        return;
    }
    if let Some(to_fix) = editor.parts.problems.to_fix.take() {
        tools::ask_actions(editor, Wanted::List, to_fix.place.range);
    }
}

/// Whether somebody has looked at the text of a tab since it was opened. An answer without a version may be the one from
/// before.
fn is_looked_at(editor: &Editor, tab: &Tab, known: &[Arc<[Diagnostic]>]) -> bool {
    let shared = editor.link.as_ref().and_then(|link| link.windows.shared());
    let said = shared.map(|shared| shared.diagnostics.of(&tab.name));
    let is_new = |said: &Arc<[Diagnostic]>| !known.iter().any(|known| Arc::ptr_eq(known, said));
    editor.language.problems.are_of(tab)
        && said.into_iter().flatten().any(|said| match said.version {
            Some(version) => version == tab.version,
            None => is_new(&said.diagnostics),
        })
}

// The clipboard (NV-105).

/// What a problem, a file or the summary says, for a person or for an agent: the place, the severity, who found it and
/// the whole message.
fn text_of(editor: &Editor, element: &str) -> Option<String> {
    let link = editor.link.as_ref()?;
    let shared = link.windows.shared()?;
    let problems = link.windows.problems.shown(&shared);
    let copied = tree::text_of(&problems, element);
    (!copied.is_empty()).then_some(copied)
}

// The hint over the text (NV-109).

fn selection(editor: &Editor) -> Option<Range> {
    let tab = editor.front()?;
    let (start, end) = tab.edit.range();
    Some(range_of(&tab.snapshot, &(start..end)))
}

fn range_of(content: &str, place: &Offsets<usize>) -> Range {
    Range::new(
        text::position(content, place.start),
        text::position(content, place.end),
    )
}

/// The place of the problem whose hint is shown.
fn hint_place(editor: &Editor) -> Option<Range> {
    let hint = editor.parts.problems.hint.as_ref()?;
    let tab = editor.front()?;
    (tab.version == hint.version).then(|| range_of(&tab.snapshot, &hint.place))
}

/// Asks what can be done about the problem of the hint that is shown now, once for each. Whether the hint has to be built
/// again.
fn follow_the_hint(editor: &mut Editor, bell: &crate::bell::Bell) -> bool {
    let shown = editor
        .language
        .hover()
        .filter(|hover| !hover.problems.is_empty());
    let place = shown.and_then(|hover| {
        let problems = &editor.language.problems;
        let at = problems.place_at(hover.range.start);
        at.or_else(|| problems.place_at(hover.range.end))
    });
    let (Some(place), Some(tab)) = (place, editor.front()) else {
        return editor.parts.problems.hint.take().is_some();
    };
    let version = tab.version;
    let known = editor.parts.problems.hint.as_ref();
    if known.is_some_and(|hint| hint.place == place && hint.version == version) {
        return hear(editor);
    }
    // The provider keeps the actions of its last answer only: a list that is open, or a tool on its way, needs its own.
    if editor.language.tools.pick().is_some() || editor.language.tools.is_asking() {
        return false;
    }
    let record = tab.record();
    let at = range_of(&tab.snapshot, &place);
    let mut hint = Hint {
        place,
        version,
        ..Hint::default()
    };
    if let Some(link) = &editor.link
        && let Ok(request) = link.calls.code_actions(&record, at, None)
    {
        let questions = editor
            .parts
            .problems
            .questions
            .get_or_insert_with(|| Questions::<Known>::new(link.runtime.clone(), bell));
        hint.asking = Some(questions.ask(|_| async move {
            let actions = request.await.unwrap_or_default();
            let mut fixes = actions.iter().map(|action| &action.value);
            let first = fixes.find(|action| action.kind == CodeActionKind::QuickFix);
            (
                first.map(|action| action.title.clone()),
                !actions.is_empty(),
            )
        }));
    }
    editor.parts.problems.hint = Some(hint);
    false
}

fn hear(editor: &mut Editor) -> bool {
    let part = &mut editor.parts.problems;
    let (Some(questions), Some(hint)) = (&part.questions, part.hint.as_mut()) else {
        return false;
    };
    let mut changed = false;
    for (id, (first, has_actions)) in questions.drain() {
        if hint.asking.take_if(|asking| asking.is(id)).is_some() {
            changed = first.is_some() || has_actions;
            (hint.first, hint.has_actions) = (first, has_actions);
        }
    }
    changed
}

/// The line under the message of the hint: its first fix and the way to the others, each with its keys.
pub fn of_the_hint(s: &State, look: &Look) -> Option<El> {
    let hint = s.editor.parts.problems.hint.as_ref()?;
    if !hint.has_actions {
        return None;
    }
    let first = hint.first.as_ref().map(|title| {
        action(s, HINT_FIX, title.clone(), APPLY_FIRST, look).on_press(
            |s: &mut State, tx: &mut Tx| {
                let _ = run(s, APPLY_FIRST, &[], tx);
            },
        )
    });
    let title = t!("editor.problems.more_actions").into_owned();
    let more = action(s, HINT_MORE, title, language::SHOW_INTENTIONS, look)
        .on_press(|s: &mut State, _tx: &mut Tx| more_actions(&mut s.editor));
    Some(row().gap(16.).children(first).child(more))
}

fn action(s: &State, key: &'static str, title: String, command: &str, look: &Look) -> El {
    let font = rune::TextStyle::new(UI_TEXT_SIZE, 420.);
    let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
    let keys = keymap.and_then(|keymap| keymap.shortcuts(command).first().map(shown_keys));
    let keys = keys.map(|keys| words(keys).font(font).color(look.muted()).a11y_hidden());
    row()
        .key(key)
        .role("button")
        .label(title.clone())
        .cursor(Cursor::Pointer)
        .gap(6.)
        .center_y()
        .child(words(title).font(font).color(look.color(ColorRole::Link)))
        .children(keys)
}

/// The caret goes to the problem: the list of the others is at the caret.
fn more_actions(editor: &mut Editor) {
    let Some(hint) = editor.parts.problems.hint.take() else {
        return;
    };
    editor.language.close_hover();
    let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) else {
        return;
    };
    if tab.version != hint.version {
        return;
    }
    tab.edit.set_selection(hint.place.start, hint.place.start);
    let place = range_of(&tab.snapshot, &hint.place);
    tools::ask_actions(editor, Wanted::List, place);
}
