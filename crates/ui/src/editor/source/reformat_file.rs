//! The window Reformat File (N21, docs/decisions/0183): how much of the document in front is formatted — the lines that
//! version control does not have, the selection, all of it — and whether its imports are put in order with it. What was
//! chosen last is chosen the next time. Return and the button do it, Escape and a press outside of the card do nothing.

use rune::{El, Key, KeyEvent, TextStyle, Tx, TxHandler, col, el, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says as _};

use super::tidy::{self, Parts, Step, Then};
use crate::{
    dialog,
    editor::Editor,
    surface::{self, Face},
    window::State,
};

pub const REFORMAT_FILE: &str = "editor.reformat-file";

pub const CARD: &str = "reformat-file";
pub const RUN: &str = "reformat-file-run";
const CANCEL: &str = "reformat-file-cancel";
pub const IMPORTS: &str = "reformat-file-imports";

/// How much of the document is formatted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    Changed,
    Selected,
    #[default]
    Whole,
}

impl Scope {
    /// In the order of the window.
    const ALL: [Self; 3] = [Self::Changed, Self::Selected, Self::Whole];

    pub fn key(self) -> &'static str {
        match self {
            Self::Changed => "reformat-file-changed",
            Self::Selected => "reformat-file-selected",
            Self::Whole => "reformat-file-whole",
        }
    }

    fn title(self) -> String {
        let title = match self {
            Self::Changed => t!("editor.source.reformat_file.changed"),
            Self::Selected => t!("editor.source.reformat_file.selected"),
            Self::Whole => t!("editor.source.reformat_file.whole"),
        };
        title.into_owned()
    }
}

/// What a person chose the last time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Chosen {
    scope: Scope,
    imports: bool,
}

/// The window for a document.
struct Open {
    tab: u64,
    name: String,
    has_changes: bool,
    has_selection: bool,
    chosen: Chosen,
}

impl Open {
    fn can(&self, scope: Scope) -> bool {
        match scope {
            Scope::Changed => self.has_changes,
            Scope::Selected => self.has_selection,
            Scope::Whole => true,
        }
    }
}

/// What the part keeps of it.
#[derive(Default)]
pub struct Window {
    open: Option<Open>,
    last: Chosen,
}

/// Opens the window for the document in front. `false`: there is none.
pub(in crate::editor) fn open(editor: &mut Editor) -> bool {
    let Some(tab) = editor.front() else {
        return false;
    };
    let has_selection = tab.edit.anchor != tab.edit.focus;
    let has_changes = tab.changes.has_base();
    let last = editor.parts.source.reformat_file.last;
    let scope = match (has_selection, last.scope) {
        // Who selected something means it.
        (true, _) => Scope::Selected,
        (false, Scope::Changed) if has_changes => Scope::Changed,
        _ => Scope::Whole,
    };
    let open = Open {
        tab: tab.id,
        name: tab.title().to_owned(),
        has_changes,
        has_selection,
        chosen: Chosen { scope, ..last },
    };
    editor.parts.source.reformat_file.open = Some(open);
    editor.touched();
    true
}

fn close(s: &mut State) {
    s.editor.parts.source.reformat_file.open = None;
}

fn change(s: &mut State, change: impl FnOnce(&mut Chosen)) {
    if let Some(open) = &mut s.editor.parts.source.reformat_file.open {
        change(&mut open.chosen);
    }
}

fn run(s: &mut State) {
    let window = &mut s.editor.parts.source.reformat_file;
    let Some(open) = window.open.take() else {
        return;
    };
    let chosen = open.chosen;
    // A selection is chosen because it is there, not for the next time.
    window.last.imports = chosen.imports;
    if chosen.scope != Scope::Selected {
        window.last.scope = chosen.scope;
    }
    let mut steps = Vec::new();
    if chosen.imports {
        steps.push(Step::Imports);
    }
    let selected = selection_of(&s.editor, open.tab);
    steps.push(Step::Format(match (chosen.scope, selected) {
        (Scope::Changed, _) => Parts::Changed,
        (Scope::Selected, Some(selected)) => Parts::Selected(selected),
        _ => Parts::Whole,
    }));
    tidy::start(&mut s.editor, open.tab, steps, Then::Say, None);
}

/// The selection of the main caret of a tab.
fn selection_of(editor: &Editor, id: u64) -> Option<std::ops::Range<usize>> {
    let edit = &editor.tab(id)?.edit;
    let (start, end) = edit.range();
    (start < end).then_some(start..end)
}

/// Reformat Code: the selection, or the whole document without one, in one step of undo.
pub(in crate::editor) fn reformat(editor: &mut Editor) {
    let Some(id) = editor.front else {
        return;
    };
    let parts = selection_of(editor, id).map_or(Parts::Whole, Parts::Selected);
    tidy::start(editor, id, vec![Step::Format(parts)], Then::Say, None);
}

pub(in crate::editor) fn view(s: &State) -> Option<El> {
    let open = s.editor.parts.source.reformat_file.open.as_ref()?;
    let look = &s.look;
    let chosen = open.chosen;
    let title = t!("editor.source.reformat_file.title", name = open.name).into_owned();
    let mut scopes = col()
        .role("radiogroup")
        .label(t!("editor.source.reformat_file.scope").into_owned());
    for scope in Scope::ALL {
        scopes = scopes.child(option(
            look,
            scope.key(),
            scope.title(),
            Sign::Radio,
            chosen.scope == scope,
            open.can(scope),
            move |chosen| chosen.scope = scope,
        ));
    }
    let imports = option(
        look,
        IMPORTS,
        t!("editor.commands.optimize_imports").into_owned(),
        Sign::Check,
        chosen.imports,
        true,
        |chosen| chosen.imports = !chosen.imports,
    );
    let heading = |title: String| surface::heading(&title, look).px(0.).h(24.).py(4.);
    let cancel = t!("confirm.cancel").into_owned();
    let go = t!("editor.source.reformat_file.run").into_owned();
    let buttons = row()
        .justify_end()
        .gap(8.)
        .child(dialog::button(look, CANCEL, cancel, false, |s, _| close(s)))
        .child(surface::button(
            RUN,
            go,
            Face::Main,
            look,
            TxHandler::new(|s: &mut State, _tx: &mut Tx| run(s)),
        ));
    let card = surface::card(look.editor_card(), look)
        .key(CARD)
        .role("dialog")
        .label(title.clone())
        .w(400.)
        .padding(16.)
        .gap(12.)
        .modal(true, close)
        .key_layer(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            let is_return = matches!(event.key, Key::Enter);
            if is_return {
                run(s);
            }
            is_return
        })
        .child(
            text(title)
                .role("heading")
                .focusable(true)
                .wrap()
                .pr(24.)
                .font(TextStyle::new(16., 600.))
                .color(look.text()),
        )
        .child(
            col()
                .child(heading(
                    t!("editor.source.reformat_file.scope").into_owned(),
                ))
                .child(scopes),
        )
        .child(
            col()
                .child(heading(
                    t!("editor.source.reformat_file.options").into_owned(),
                ))
                .child(imports),
        )
        .child(buttons)
        .child(surface::cross(
            "reformat-file-close",
            t!("dialog.close").into_owned(),
            look,
            TxHandler::new(|s: &mut State, _tx: &mut Tx| close(s)),
        ));
    Some(dialog::layer("reformat-file-layer", look, card))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Radio,
    Check,
}

/// A row with the sign of a choice before its words; one that cannot be chosen is muted.
fn option(
    look: &Look,
    key: &'static str,
    title: String,
    sign: Sign,
    is_on: bool,
    is_possible: bool,
    choose: impl Fn(&mut Chosen) + 'static,
) -> El {
    let (role, radius) = match sign {
        Sign::Radio => ("radio", 7.),
        Sign::Check => ("checkbox", 3.),
    };
    let border = if is_on { look.accent() } else { look.border() };
    let mut mark = row()
        .size(14., 14.)
        .radius(radius)
        .center()
        .border(1., border);
    if is_on {
        let inside = match sign {
            Sign::Radio => el().size(6., 6.).radius(3.).fill(look.on_accent()),
            Sign::Check => text("✓")
                .font(TextStyle::new(10., 700.))
                .color(look.on_accent()),
        };
        mark = mark.fill(look.accent()).child(inside);
    }
    let color = if is_possible {
        look.text()
    } else {
        look.muted()
    };
    let line = row()
        .key(key)
        .role(role)
        .label(title.clone())
        .says_checked(is_on)
        .h(28.)
        .gap(8.)
        .center_y()
        .child(mark.a11y_hidden())
        .child(
            text(title)
                .font(TextStyle::new(14., 400.))
                .color(color)
                .a11y_hidden(),
        );
    match is_possible {
        true => line
            .focusable(true)
            .on_press(move |s: &mut State, _tx: &mut Tx| change(s, &choose)),
        false => line.disabled(true),
    }
}
