//! What the central island shows (RU-5, UI-16, docs/decisions/0142, 0158): the bar of the tabs, the bar of a document
//! whose file needs a word of the person, and the text of the tab in front in the code editor of rune-kit — the numbers
//! of the lines, the line of the caret, the colors of the code, the font of the code (`0141`).

use rune::{
    Anim, Color, Cursor, Curve, Cx, Easing, El, GrowthSpec, InputCause, InputPress, Key, KeyEvent,
    Mods, MultiCaretClick, TextStyle, Tx, TxHandler, col, el, row, text,
};
use rune_kit::{CodeEditor, Kit};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{Conflict, Editor, Tab, changes_view, code, guides, words};
use crate::{
    icons, look,
    surface::{self, CONTROL_RADIUS, Face},
    window::State,
};

/// The keys of the elements of a tab, for the tests and the scenarios: by its id, since a key with `/` is a path of keys
/// for Rune. The first tab of a window is 1.
pub fn tab_key(id: u64) -> String {
    format!("tab-{id}")
}

pub fn close_key(id: u64) -> String {
    format!("close-tab-{id}")
}

/// The key of the icon of the file of a tab.
pub fn tab_icon_key(id: u64) -> String {
    format!("tab-icon-{id}")
}

/// The key of the code editor of a tab.
pub fn text_key(id: u64) -> String {
    format!("editor-text-{id}")
}

/// The content of the central island.
pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let look = &s.look;
    let editor = &s.editor;
    if let Some(front) = editor.front_view() {
        return col()
            .key("editors")
            .w_full()
            .h_full()
            .child(tab_bar(s, editor))
            .child(super::views::content(s, front).grow(1.).min_h(0.).clip_y());
    }
    let Some(front) = editor.front() else {
        // Nothing is open: the ground of the bar of the tabs, without a word, as in `main`.
        return col()
            .key("editors")
            .role("group")
            .label(t!("editor.empty").into_owned())
            .w_full()
            .h_full()
            .fill(look.color(ColorRole::TabBarBackground));
    };
    let mut editors = col()
        .key("editors")
        .w_full()
        .h_full()
        .child(tab_bar(s, editor));
    if let Some(bar) = bar(s, editor, front) {
        editors = editors.child(bar);
    }
    if let Some(bar) = super::go_to_line::view(s, front) {
        editors = editors.child(bar);
    }
    editors.child(
        col()
            .key("editor-body")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .clip_y()
            .child(code(s, front))
            .children(changes_view::ruler(
                front,
                look,
                s.code_font.style().line_px(),
                editor.height.points(),
            )),
    )
}

/// The tabs, the first one clear of the rounded corner of the card (UI-16), and the line under the bar, which the tab in
/// front stands on.
fn tab_bar(s: &State, editor: &Editor) -> El {
    let line = el()
        .key("editor-tabs-line")
        .pin(Some(0.), None, Some(0.), Some(0.))
        .h(1.)
        .fill(s.look.border())
        .a11y_hidden();
    let mut bar = row()
        .key("editor-tabs")
        .role("tablist")
        .label(t!("editor.tabs").into_owned())
        .w_full()
        .h(look::TAB_BAR_HEIGHT)
        .pl(look::EDITOR_TABS_INSET)
        .fill(s.look.color(ColorRole::TabBarBackground))
        .clip_x()
        .child(line);
    for id in editor.order() {
        let in_front = editor.front == Some(id);
        if let Some(tab) = editor.tab(id) {
            bar = bar.child(tab_of(s, tab, in_front));
        } else if let Some(tab) = editor.views.iter().find(|tab| tab.id == id) {
            let title = tab.title();
            let name = text(title.clone())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(tab_color(&s.look, in_front))
                .truncate();
            // As in `main`, the picture is the one of the name: the key of a view ends with its file.
            let picture = icons::file_picture(&tab.name());
            bar = bar.child(tab_element(
                s,
                id,
                picture,
                &title,
                title.clone(),
                name,
                in_front,
            ));
        }
    }
    bar
}

/// The color of the name of a tab whose file has none of its own.
fn tab_color(look: &Look, in_front: bool) -> Color {
    look.color(match in_front {
        true => ColorRole::TabActiveForeground,
        false => ColorRole::Foreground,
    })
}

/// The element of a tab: its icon and its name, what a reader of the screen hears and the button that closes it.
fn tab_element(
    s: &State,
    id: u64,
    picture: icons::Picture,
    title: &str,
    label: String,
    name: El,
    in_front: bool,
) -> El {
    let look = &s.look;
    let close = row()
        .key(close_key(id))
        .role("button")
        .label(t!("editor.close", name = title).into_owned())
        .help(t!("editor.close_tooltip").into_owned())
        .size(look::TAB_CLOSE, look::TAB_CLOSE)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .on_press(move |s: &mut State, _tx: &mut Tx| super::ask_to_close(&mut s.editor, id))
        .child(
            icons::close()
                .element(look.dark, look::TAB_ICON, Some(look.text()))
                .a11y_hidden(),
        );
    let (ground, border) = match in_front {
        true => (look.color(ColorRole::TabActiveBackground), look.border()),
        false => (Color::TRANSPARENT, Color::TRANSPARENT),
    };
    row()
        .key(tab_key(id))
        .role("tab")
        .label(label)
        .says_selected(in_front)
        .h_full()
        // The lines at the sides have room of their own.
        .pl(1. + look::TAB_PADDING)
        .pr(1.)
        .gap(look::TAB_GAP)
        .center_y()
        .fill(ground)
        .border_sides([0., 1., 0., 1.], border)
        .on_press(move |s: &mut State, _tx: &mut Tx| super::bring_to_front(&mut s.editor, id))
        .child(
            picture
                .element(look.dark, look::TAB_ICON, None)
                .key(tab_icon_key(id))
                .a11y_hidden(),
        )
        .child(name)
        .child(close.ml(look::TAB_PADDING))
}

fn tab_of(s: &State, tab: &Tab, in_front: bool) -> El {
    let look = &s.look;
    // The mark of a file with changes that are not saved, as the other editors have it; a text that cannot be written
    // says so in front of the name too (docs/decisions/0047).
    let mut title = String::new();
    if tab.is_modified() {
        title.push('*');
    }
    if tab.unwritten.is_some() {
        title.push('!');
    }
    title.push_str(tab.title());
    let weight = if tab.conflict.is_some() || tab.unwritten.is_some() {
        700.
    } else {
        400.
    };
    // The color of a file of version control (GIT-1), as in the tree.
    let status = s.editor.status_of(tab);
    let color = if tab.unwritten.is_some() {
        look.color(ColorRole::Error)
    } else if let Some(status) = status {
        crate::tool_windows::status_color(status, look)
    } else {
        tab_color(look, in_front)
    };
    let mut name = text(title.clone())
        .font(TextStyle::new(UI_TEXT_SIZE, weight))
        .color(color)
        .truncate();
    if tab.is_deleted() {
        name = name.strike(0, title.len(), None);
    }
    let picture = icons::file_picture(tab.title());
    let element = tab_element(
        s,
        tab.id,
        picture,
        tab.title(),
        tab.name.clone(),
        name,
        in_front,
    );
    if tab.is_modified() {
        return element.a11y_value(t!("editor.modified").into_owned());
    }
    element
}

/// The bar of the tab in front when its file needs a word: the question before it closes, a conflict with the disk, a
/// file that is gone or cannot be written.
fn bar(s: &State, editor: &Editor, tab: &Tab) -> Option<El> {
    let look = &s.look;
    let (message, buttons): (String, Vec<El>) = if editor.closing == Some(tab.id) {
        let message = format!(
            "{} {}",
            t!("editor.question.title", name = tab.title()),
            t!("editor.question.text")
        );
        let buttons = vec![
            button(
                s,
                "editor-save-and-close",
                t!("editor.question.save").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, Some(true));
                },
            ),
            button(
                s,
                "editor-discard",
                t!("editor.question.discard").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, Some(false));
                },
            ),
            button(
                s,
                "editor-keep-open",
                t!("editor.question.cancel").into_owned(),
                |s, _| {
                    super::answer_close(&mut s.editor, None);
                },
            ),
        ];
        (message, buttons)
    } else {
        match &tab.conflict {
            Some(Conflict::Changed(_)) => (
                t!("editor.bar.conflict").into_owned(),
                vec![
                    keep_button(s, tab.id),
                    button(s, "editor-reload", t!("editor.bar.reload").into_owned(), {
                        let id = tab.id;
                        move |s, _| super::reload(&mut s.editor, id)
                    }),
                ],
            ),
            Some(Conflict::NotText { reason }) => (
                t!("editor.bar.not_text", reason = reason).into_owned(),
                vec![keep_button(s, tab.id)],
            ),
            None if tab.is_deleted() => (t!("editor.bar.deleted").into_owned(), Vec::new()),
            None => {
                let reason = tab.unwritten.as_ref()?;
                (
                    t!("editor.bar.unwritten", reason = reason).into_owned(),
                    Vec::new(),
                )
            }
        }
    };
    let mut row = row()
        .key("editor-bar")
        .role("alert")
        .w_full()
        .px(look::PADDING + 4.)
        .py(6.)
        .gap(8.)
        .center_y()
        .fill(look.color(ColorRole::MutedBackground))
        .child(
            text(message)
                .font(TextStyle::new(look::ROW_HEIGHT / 2. + 1., 400.))
                .color(look.text())
                .grow(1.)
                .shrink(),
        );
    for button in buttons {
        row = row.child(button);
    }
    Some(row)
}

fn keep_button(s: &State, id: u64) -> El {
    button(
        s,
        "editor-keep",
        t!("editor.bar.keep").into_owned(),
        move |s, _| {
            super::keep_changes(&mut s.editor, id);
        },
    )
}

fn button(
    s: &State,
    key: &'static str,
    label: String,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let pressed = TxHandler::new(press);
    surface::small(surface::button(key, label, Face::Plain, &s.look, pressed)).focusable(false)
}

/// The space above the first line and below the last one, and before the text.
pub const PAD_Y: f32 = 8.;
pub const PAD_X: f32 = 10.;
/// Before the marks of the changes, and between them and the numbers of the lines.
pub(super) const GUTTER_LEFT: f32 = 6.;
pub(super) const STRIP_GAP: f32 = 4.;
/// The numbers have room for as many digits at least.
const DIGITS: usize = 3;
/// After the numbers: the place of the arrows that fold (18) and a gap (6), less what the text keeps off its field.
const GUTTER_RIGHT: f32 = 18. + 6. - PAD_X;
/// How much of the color of the text lies over the line of the caret.
const CARET_LINE_SHARE: f32 = 0.06;

/// How long the line of a jump goes out, in seconds.
const FLASH_OUT: f32 = 0.35;
/// A key that the field of Rune takes with every modifier, to move the caret or to select: the keymap sees it before the
/// field does, so that Ctrl+Right is the next tab and Ctrl+Alt+Shift+Down the next change (UI-1). What the keymap has no
/// action for stays the field's.
fn moves_the_caret(event: &KeyEvent) -> bool {
    let moves = matches!(
        event.key,
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
    );
    let mods = event.mods;
    moves && (mods.ctrl || mods.alt || mods.cmd || mods.logo)
}

/// The key of the scroll viewport of a tab.
pub fn scroll_key(id: u64) -> String {
    format!("editor-scroll-{id}")
}

/// Escape that no popup at the caret took: it closes the panel of a change (GIT-1); without one the rest of the window
/// hears it, and the text keeps the focus, which Rune's field would give up. Several carets are the field's own Escape.
fn escape(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let front = s.editor.front_mut();
    if front.is_some_and(|tab| tab.changes.close_panel()) {
        return true;
    }
    let front = s.editor.front();
    if front.is_none_or(|tab| tab.edit.has_extra_carets()) {
        return false;
    }
    crate::window::on_key(s, event, tx);
    true
}

/// The text of a tab: Rune's field under the code editor of rune-kit — the brackets, the colors of the lexer of its
/// language — beside the numbers of its lines, over the line of the caret, in one viewport that scrolls both ways.
///
/// The numbers are rows of their own that Rune builds only where they are seen (`virtual_rows`): the gutter of rune-kit
/// is one text of every number, which a keystroke builds again — 32 ms a keystroke in 10 000 lines (the probe
/// `examples/editor_bases.rs`, docs/decisions/0158).
fn code(s: &State, tab: &Tab) -> El {
    let look = &s.look;
    let id = tab.id;
    let kit = Kit::neutral(look.dark);
    let style = s.code_font.style();
    let line = style.line_px();
    let lines = tab.lines;
    let digits = lines.max(1).ilog10() as usize + 1;
    let digit = rune::text::advance("0", style);
    let numbers_width = (digits.max(DIGITS) as f32 * digit).ceil() + GUTTER_RIGHT;
    let caret_line = tab.caret_line;
    let (text_color, muted) = (look.text(), look.muted());
    // Before the numbers, the marks of the lines that differ from the base of version control (GIT-1).
    let strip = changes_view::strip(tab, look, line);
    let strip_width = strip
        .as_ref()
        .map_or(0., |_| changes_view::STRIP + STRIP_GAP);
    let gutter_width = GUTTER_LEFT + strip_width + numbers_width;
    let numbers = col()
        .key(format!("editor-gutter-{id}"))
        .w(numbers_width)
        .pt(PAD_Y)
        .pb(PAD_Y)
        .a11y_hidden()
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines,
            line,
            |_: &State, at| format!("line-{at}").into(),
            move |_: &State, at| {
                let color = if at == caret_line { text_color } else { muted };
                row()
                    .h(line)
                    .w_full()
                    .justify_end()
                    .pr(GUTTER_RIGHT)
                    .child(text((at + 1).to_string()).font(style).color(color))
            },
        )
        // The numbers of the lines there were do not change when lines are added: without this Rune compares
        // the key of every line on each Enter.
        .virtual_rows_append_only()
        .virtual_rows_prefix_version(0_u8)
        .virtual_rows_version(lines);
    // The line of the caret, behind the text: the one of rune-kit makes it plan the rows of the whole document on every
    // build of the view (docs/decisions/0158).
    let band = |key: String| {
        el().key(key)
            .pin(
                Some(0.),
                Some(PAD_Y + caret_line as f32 * line),
                Some(0.),
                None,
            )
            .h(line)
            .fill(text_color.alpha(CARET_LINE_SHARE))
            .a11y_hidden()
    };
    let caret_band = band(format!("editor-caret-line-{id}"));
    // What stands before the text stays when the text is scrolled sideways, over it; the line of the caret goes through.
    let margin = row()
        .key(format!("editor-margin-{id}"))
        .items_start()
        .w(gutter_width)
        .pl(GUTTER_LEFT)
        .gap(STRIP_GAP)
        .sticky_left(0.)
        .fill(look.editor_card())
        .child(band(format!("editor-caret-number-{id}")))
        .children(strip)
        .child(numbers);
    let guides = guides::view(tab, look, gutter_width, digit, line);
    // The line a jump landed on: lit at once, it goes out by itself.
    let flash = s.editor.flash.filter(|flash| flash.tab == id).map(|flash| {
        el().key(format!("editor-flash-{id}"))
            .pin(
                Some(0.),
                Some(PAD_Y + flash.line as f32 * line),
                Some(0.),
                None,
            )
            .h(line)
            .fill(look.accent().alpha(0.42))
            .shadow(0., 22., look.accent().alpha(0.55))
            .transition_motion(Anim::INSTANT, Curve::tween(FLASH_OUT, Easing::EASE_OUT))
            .a11y_hidden()
    });
    let place = super::sight::place(&s.editor, tab, style, gutter_width);
    let problems = &s.editor.language.problems;
    // A name whose declaration a click goes to, while Cmd is held.
    let link = s.editor.language.link.decoration(look);
    let pointer = match link.is_some() {
        true => Cursor::Pointer,
        false => Cursor::Text,
    };
    let mut decorations = problems.decorations(&tab.snapshot, look);
    decorations.extend(link);
    let words = words::painted(
        tab,
        look,
        line,
        s.editor.height.points(),
        &problems.unused(),
    );
    let editor = CodeEditor::new(&tab.edit)
        .language_opt(code::lexer_of(&tab.language).map(str::to_owned))
        .syntax_theme(code::syntax_theme(look))
        .style(style)
        .plain()
        .line_numbers(false)
        .highlight_active_line(false)
        .internal_scroll(false)
        .padding(PAD_X, PAD_Y)
        .key(text_key(id))
        .label(tab.name.clone())
        .caret_color(look.color(ColorRole::Caret))
        .selection_color(look.color(ColorRole::Selection))
        .tab_width(tab.indentation.size as usize)
        .use_tabs(tab.indentation.tabs)
        .on_edit_opt(move |s: &mut State| s.editor.tab_mut(id).map(|tab| &mut tab.edit))
        .on_change(move |s: &mut State, tx: &mut Tx| {
            s.editor.touched();
            if tx.input_cause() == Some(InputCause::Undo) {
                super::groups::undone(&mut s.editor, id);
            }
        })
        .on_input_selection(|s: &mut State, _tx: &mut Tx| s.editor.touched())
        // What is shown at the caret takes its keys before the field does (NAV-2).
        .on_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            // The field takes Enter with every modifier, so the keymap sees it here first: Alt+Enter is Show Context
            // Actions.
            super::language::key(&mut s.editor, event)
                || event.key == Key::Enter
                    && event.mods != Mods::default()
                    && crate::palettes::on_key(s, event, tx)
                || event.key == Key::Escape && escape(s, event, tx)
                || moves_the_caret(event) && crate::palettes::on_key(s, event, tx)
        })
        // Cmd+click goes to the declaration, so another caret is Alt+click's.
        .multi_caret_click(MultiCaretClick::Alt)
        .on_input_press(|s: &mut State, press: &InputPress, _tx: &mut Tx| {
            super::language::click(&mut s.editor, press)
        })
        .text_decorations(decorations)
        .text_highlights(words)
        .spans(problems.spans(look))
        .on_hover_offset(|s: &mut State, at, tx: &mut Tx| {
            super::language::pointer_at(&mut s.editor, at, tx);
        })
        .build(&kit)
        .cursor(pointer)
        .grow(1.)
        .min_w(0.);
    col()
        .key(scroll_key(id))
        .w_full()
        .h_full()
        .scroll_xy()
        .on_scroll_offset(super::sight::follow(tab, &s.editor.height, line))
        .child(
            row()
                .items_start()
                .min_w_frac(1.)
                .child(caret_band)
                .children(flash)
                .children(place)
                .child(guides)
                .child(margin)
                .child(editor),
        )
}
