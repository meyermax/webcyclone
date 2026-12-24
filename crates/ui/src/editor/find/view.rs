//! How the search in the file looks (E13, E14): the panel over the text, as the one of `main` had it, and the matches in
//! the text.

use rune::{
    Color, El, KeyEvent, ScrollSpec, TextEdit, TextHighlight, TextStyle, Tx, TxHandler, col, row,
    text, text_input,
};
use rust_i18n::t;
use webcyclone_core::{
    Keys,
    api::{
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
};
use webcyclone_view_api::{Look, Says, UI_TEXT_SIZE};

use super::{CONTEXT, FIND_NEXT, FIND_PREVIOUS, Panel, Switch, panel, selected, session::Counter};
use crate::{
    editor::{
        Editor, Tab, carets,
        splits::{layout::Node, view::enter_tab},
    },
    icons::{self, Picture},
    look,
    shell::stripes::tooltip_text,
    surface::CONTROL_RADIUS,
    window::State,
};

/// The keys of the panel and of its parts, as `main` named them.
pub const PANEL: &str = "find-panel";
pub const QUERY: &str = "find-field";
pub const MATCH_CASE: &str = "find-match-case";
pub const WHOLE_WORDS: &str = "find-whole-words";
pub const REGEX: &str = "find-regex";
pub const REGEX_HELP: &str = "find-regex-help";
pub const COUNTER: &str = "find-counter";
pub const PREVIOUS: &str = "find-previous";
pub const NEXT: &str = "find-next";
pub const CLOSE: &str = "find-close";
pub const REPLACEMENT: &str = "replace-field";
pub const PRESERVE_CASE: &str = "replace-preserve-case";
pub const REPLACE: &str = "replace-match";
pub const REPLACE_ALL: &str = "replace-all";
pub const EXCLUDE: &str = "replace-exclude";
pub const REPLACEMENT_SAYS: &str = "replace-says";
pub const IN_SELECTION: &str = "find-in-selection";
pub const HISTORY: &str = "find-show-history";
pub const NEW_LINE: &str = "find-new-line";
pub const ADD_NEXT: &str = "find-add-next";
pub const SELECT_ALL: &str = "find-select-all";

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
/// The height of a field and of a button.
const HEIGHT: f32 = 24.;
pub(super) const FIELD_WIDTH: f32 = 280.;
/// A line of a field, and how many of them are seen at once.
const LINE: f32 = 18.;
const LINES: usize = 5;

/// How much of the color of a match lies on the text, and of one that Replace All leaves alone.
const MATCH_SHARE: f32 = 0.35;
const EXCLUDED_SHARE: f32 = 0.12;
/// So many matches are drawn at most: Rune looks through all of them for each letter, and a line may be a whole file.
const SHOWN: usize = 2000;
/// The lines whose matches are drawn, from the first one in sight: more than any screen has. A few before it are drawn
/// too, for a scroll that shows them before the next build.
const IN_SIGHT: usize = 200;
const BEFORE: usize = 32;

/// The panel over the text of a tab, when it is open.
pub fn bar(s: &State, tab: &Tab) -> Option<El> {
    let panel = panel(tab)?;
    let look = &s.look;
    let title = t!("editor.find.panel").into_owned();
    Some(
        col()
            .key(PANEL)
            .role("group")
            .label(title)
            .key_context(CONTEXT)
            // The fields keep the focus while the buttons are pressed.
            .preserve_focus_on_press(true)
            .w_full()
            .px(look::PADDING)
            .py(4.)
            .gap(4.)
            .border_sides([0., 0., 1., 0.], look.border())
            .child(search_row(s, tab, panel))
            .children(panel.replaces.then(|| replace_row(s, tab, panel))),
    )
}

/// A row of the panel. In a narrow split its buttons go on under it.
fn line() -> El {
    row().w_full().gap(4.).center_y().flex_wrap()
}

fn search_row(s: &State, tab: &Tab, panel: &Panel) -> El {
    let (look, id) = (&s.look, tab.id);
    let counter = panel.session.counter(&selected(tab));
    let is_wrong = matches!(counter, Counter::Count(0) | Counter::Wrong);
    let query = field(
        QUERY,
        &panel.query,
        t!("editor.find.query").into_owned(),
        t!("editor.find.query_placeholder").into_owned(),
        look,
    )
    .on_edit_opt(move |s: &mut State| {
        super::open_panel_of(&mut s.editor, id).map(|panel| &mut panel.query)
    });
    let says = said(counter);
    let color = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.muted(),
    };
    let counter = text(says.clone())
        .key(COUNTER)
        .role("status")
        .px(8.)
        .font(TEXT)
        .color(color);
    let counter = match panel.session.wrong() {
        Some(why) => counter.label(format!("{says}: {why}")).help(why.to_owned()),
        None => counter.label(says),
    };
    let close = pressed(id, |editor| {
        super::close(editor);
    });
    line()
        .child(field_box(s, tab, QUERY, &panel.query, query, is_wrong))
        .child(switch(s, id, panel, MATCH_CASE, Switch::MatchCase))
        .child(switch(s, id, panel, WHOLE_WORDS, Switch::WholeWords))
        .child(switch(s, id, panel, REGEX, Switch::Regex))
        .children(panel.is_on(Switch::Regex).then(|| help(look)))
        .child(sign_button(s, id, NEW_LINE, super::NEW_LINE, "⏎"))
        .child(command(
            s,
            id,
            HISTORY,
            super::HISTORY,
            icons::chevron(true),
        ))
        .child(counter)
        .child(command(
            s,
            id,
            PREVIOUS,
            FIND_PREVIOUS,
            action(ActionIcon::Previous),
        ))
        .child(command(s, id, NEXT, FIND_NEXT, action(ActionIcon::Next)))
        .child(switch(s, id, panel, IN_SELECTION, Switch::InSelection))
        .child(sign_button(s, id, ADD_NEXT, carets::NEXT_OCCURRENCE, "+1"))
        .child(sign_button(
            s,
            id,
            SELECT_ALL,
            carets::ALL_OCCURRENCES,
            "All",
        ))
        .child(row().grow(1.))
        .child(picture_button(
            CLOSE,
            t!("editor.find.close").into_owned(),
            None,
            icons::close(),
            look,
            close,
        ))
}

fn replace_row(s: &State, tab: &Tab, panel: &Panel) -> El {
    let (look, id) = (&s.look, tab.id);
    let is_wrong = panel.session.is_wrong_replacement(&panel.replacement.text);
    let replacement = field(
        REPLACEMENT,
        &panel.replacement,
        t!("editor.find.replacement").into_owned(),
        t!("editor.find.replacement_placeholder").into_owned(),
        look,
    )
    .on_edit_opt(move |s: &mut State| {
        super::open_panel_of(&mut s.editor, id).map(|panel| &mut panel.replacement)
    });
    // The selected match is the one the button is about.
    let exclude = match panel.session.is_excluded(&selected(tab)) {
        true => t!("editor.find.include").into_owned(),
        false => super::title(super::EXCLUDE),
    };
    line()
        .child(field_box(
            s,
            tab,
            REPLACEMENT,
            &panel.replacement,
            replacement,
            is_wrong,
        ))
        .child(switch(s, id, panel, PRESERVE_CASE, Switch::PreserveCase))
        .child(text_button(
            s,
            id,
            REPLACE,
            super::REPLACE_MATCH,
            super::title(super::REPLACE_MATCH),
        ))
        .child(text_button(
            s,
            id,
            REPLACE_ALL,
            super::REPLACE_ALL,
            super::title(super::REPLACE_ALL),
        ))
        .child(text_button(s, id, EXCLUDE, super::EXCLUDE, exclude))
        .children(is_wrong.then(|| {
            let says = t!("editor.find.bad_replacement").into_owned();
            text(says.clone())
                .key(REPLACEMENT_SAYS)
                .role("status")
                .label(says)
                .px(8.)
                .font(TEXT)
                .color(look.color(ColorRole::Error))
        }))
}

/// What an expression and its replacement may say (ED-71), as the tooltip of a sign beside the switch.
fn help(look: &Look) -> El {
    let says = t!("editor.find.regex_help").into_owned();
    text("?")
        .key(REGEX_HELP)
        .role("note")
        .label(says.clone())
        .help(says)
        .px(4.)
        .font(TEXT)
        .color(look.muted())
}

/// A field of the panel; the caller binds it to its text.
fn field(key: &str, edit: &TextEdit, label: String, placeholder: String, look: &Look) -> El {
    let field = text_input(edit, TEXT).key(key.to_owned()).label(label);
    // One line scrolls sideways; several ones stand one under another.
    let field = match lines(edit) {
        1 => field.single_line(),
        _ => field.nowrap(),
    };
    field
        .placeholder(placeholder, look.muted())
        .caret_color(look.accent())
        .color(look.text())
        .grow(1.)
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| super::key(s, event, tx))
}

fn lines(edit: &TextEdit) -> usize {
    edit.text.matches('\n').count() + 1
}

/// The key of what the list of a field goes under. Rune looks for it by the key alone, and several splits may have a
/// panel: the box around the field has a key of its own then.
pub fn place(s: &State, field: &str, tab: u64) -> String {
    match s.editor.parts.splits.layout().root() {
        Node::Group(_) => field.to_owned(),
        Node::Division(_) => format!("{field}-box-{tab}"),
    }
}

/// The box around the field `key` of the tab.
fn field_box(s: &State, tab: &Tab, key: &str, edit: &TextEdit, field: El, is_wrong: bool) -> El {
    let look = &s.look;
    let border = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.field_border(),
    };
    let seen = lines(edit).min(LINES) as f32;
    let field_box = row().w(FIELD_WIDTH).h(HEIGHT + (seen - 1.) * LINE).px(8.);
    // Many lines are scrolled within the box.
    let field_box = match lines(edit) {
        1 => field_box.center_y(),
        _ => field_box.items_start().py(3.).scroll(ScrollSpec::default()),
    };
    let place = place(s, key, tab.id);
    let field_box = match place == key {
        true => field_box,
        false => field_box.key(place),
    };
    field_box
        .radius(CONTROL_RADIUS)
        .fill(look.field())
        .border(1., border)
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
        .child(field)
}

/// A press of a button in the panel of the tab `id`, which may be in another split: the person works there from then on.
fn pressed(id: u64, does: impl Fn(&mut Editor) + 'static) -> TxHandler {
    TxHandler::new(move |s: &mut State, _tx: &mut Tx| {
        enter_tab(&mut s.editor, id);
        does(&mut s.editor);
    })
}

/// A button of the panel. A press of it leaves the focus in the field.
fn button(key: &str, title: String, keys: Option<&Keys>, look: &Look, pressed: TxHandler) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .help(tooltip_text(&title, keys))
        .label(title)
        .h(HEIGHT)
        .min_w(HEIGHT)
        .px(4.)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .keyboard_focus_only()
        .on_press(pressed)
}

fn picture_button(
    key: &str,
    title: String,
    keys: Option<&Keys>,
    picture: Picture,
    look: &Look,
    pressed: TxHandler,
) -> El {
    let picture = picture.element(look.dark, 16., Some(look.text()));
    button(key, title, keys, look, pressed).child(picture.a11y_hidden())
}

/// The first keys of a command, as the tooltip of its button says them.
fn keys_of(s: &State, command: &str) -> Option<Keys> {
    let keymap = s.project.as_ref()?.keymap.keymap();
    keymap.shortcuts(command).first().cloned()
}

/// A button of the row with a short sign for the command it does. The two of the carets are about the matches here,
/// also when the text has the focus.
fn sign_button(s: &State, id: u64, key: &str, command: &'static str, sign: &str) -> El {
    let look = &s.look;
    let title = match command {
        carets::NEXT_OCCURRENCE => t!("editor.carets.next_occurrence").into_owned(),
        carets::ALL_OCCURRENCES => t!("editor.carets.all_occurrences").into_owned(),
        _ => super::title(command),
    };
    let pressed = pressed(id, move |editor| super::pressed(editor, command));
    let sign = text(sign.to_owned()).font(TEXT).color(look.muted());
    button(key, title, keys_of(s, command).as_ref(), look, pressed).child(sign.a11y_hidden())
}

/// A button that does what a command does.
fn command(s: &State, id: u64, key: &str, command: &'static str, picture: Picture) -> El {
    let title = super::title(command);
    let pressed = pressed(id, move |editor| {
        super::run(editor, command);
    });
    let keys = keys_of(s, command);
    picture_button(key, title, keys.as_ref(), picture, &s.look, pressed)
}

/// A button that says what its command does.
fn text_button(s: &State, id: u64, key: &str, command: &'static str, title: String) -> El {
    let look = &s.look;
    let pressed = pressed(id, move |editor| {
        super::run(editor, command);
    });
    let says = text(title.clone()).font(TEXT).color(look.text());
    button(key, title, keys_of(s, command).as_ref(), look, pressed)
        .px(8.)
        .border(1., look.border())
        .child(says.a11y_hidden())
}

fn action(icon: ActionIcon) -> Picture {
    icons::picture(&Icon::Action(icon))
}

/// A switch with the sign the reference has for it.
fn switch(s: &State, id: u64, panel: &Panel, key: &str, switch: Switch) -> El {
    let look = &s.look;
    let (is_on, command) = (panel.is_on(switch), switch.command());
    let pressed = pressed(id, move |editor| {
        super::turn(editor, switch);
    });
    let keys = keys_of(s, command);
    let sign = text(switch.sign()).font(TEXT).color(match is_on {
        true => look.text(),
        false => look.muted(),
    });
    let button = button(key, super::title(command), keys.as_ref(), look, pressed)
        .role("switch")
        .says_checked(is_on)
        .child(sign.a11y_hidden());
    match is_on {
        true => button.fill(look.button_on()),
        false => button,
    }
}

/// What the counter says.
pub fn said(counter: Counter) -> String {
    match counter {
        Counter::Nothing => String::new(),
        Counter::Wrong => t!("editor.find.bad_expression").into_owned(),
        Counter::Count(0) => t!("editor.find.no_matches").into_owned(),
        Counter::Count(1) => t!("editor.find.matches_one").into_owned(),
        Counter::Count(count) => t!("editor.find.matches_other", count = count).into_owned(),
        Counter::Of(number, count) => {
            t!("editor.find.match_of", number = number, count = count).into_owned()
        }
    }
}

/// The matches in the lines in sight of the text of a tab: a ground under each, a frame around the selected one, a pale
/// ground under the ones that Replace All leaves alone.
pub fn matches(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let Some(panel) = panel(tab) else {
        return Vec::new();
    };
    let text = &*tab.snapshot;
    // Between a key and the next frame the text is newer than what was searched.
    if tab.edit.text.len() != text.len() {
        return Vec::new();
    }
    let line = s.code_font.style().line_px();
    let first = (tab.scroll.get()[1].max(0.) / line) as usize;
    let start_of = |line: usize| match line < tab.lines {
        true => tab.near.start_of(text, line),
        false => text.len(),
    };
    let seen = start_of(first.saturating_sub(BEFORE))..start_of(first + IN_SIGHT);
    let color = s.look.color(ColorRole::Warning);
    let shown = panel.session.shown(&seen, &selected(tab)).into_iter();
    shown
        .take(SHOWN)
        .map(|shown| {
            let share = match shown.is_excluded {
                true => EXCLUDED_SHARE,
                false => MATCH_SHARE,
            };
            let ground = match shown.is_selected {
                // The selection is the ground of the selected one.
                true => Color::TRANSPARENT,
                false => color.alpha(share),
            };
            let highlight = TextHighlight::new(shown.range, ground).pad(0.).radius(2.);
            match shown.is_selected {
                true => highlight.ring(color, 1.),
                false => highlight,
            }
        })
        .collect()
}
