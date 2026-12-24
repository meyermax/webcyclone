//! How Find in Files looks (N9, UI-21): from the top the title with how much was found and the masks of files, by which
//! the mouse moves the window; the query with its switches; in Replace in Files what takes its place (N11); where to look;
//! the lines, each with its file and its number at the right; the code of the chosen line; the buttons.

use rune::{
    Color, Cx, Drag, El, GrowthSpec, KeyEvent, ScrollSpec, Span, TextEdit, TextStyle, Transition,
    Tx, TxHandler, col, el, rich, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{positions::utf16_len, search::SearchResult, text::Span as Part, themes::ColorRole},
    language_of,
};
use webcyclone_view_api::{Look, PRIVATE, Says as _, UI_TEXT_SIZE};

use super::{
    CONTEXT, FindInFiles, LIMIT, Scope,
    history::{self, Field},
    live::place_of,
    replace,
};
use crate::{
    code_preview,
    editor::{
        code,
        find::{
            self, Switch, title,
            view::{button, keys_of, picture_button},
        },
    },
    icons,
    look::ICON_SIZE,
    palettes::{keys::label, search::byte_ranges},
    plugin::OPEN_IN_FIND_WINDOW,
    scroll_bars,
    surface::{self, CONTROL_RADIUS, Face, LIST_PADDING, ROW_PADDING, ROW_RADIUS},
    tool_windows::check_box,
    window::State,
};

/// The keys of the window and of its parts, as `main` named them.
pub const CARD: &str = "find-in-files";
pub const TOP: &str = "find-in-files-top";
pub const STATUS: &str = "find-in-files-status";
pub const MASK_ON: &str = "find-in-files-mask-on";
pub const MASK_FIELD: &str = "find-in-files-mask";
pub const CLOSE: &str = "find-in-files-close";
pub const QUERIES: &str = "find-in-files-queries";
pub const MASKS: &str = "find-in-files-masks";
pub const DIRECTORIES: &str = "find-in-files-directories";
pub const QUERY: &str = "find-in-files-query";
pub const MATCH_CASE: &str = "find-in-files-match-case";
pub const WHOLE_WORDS: &str = "find-in-files-whole-word";
pub const REGEX: &str = "find-in-files-regular-expression";
pub const REPLACEMENT: &str = "find-in-files-replacement";
pub const REPLACEMENTS: &str = "find-in-files-replacements";
pub const PRESERVE_CASE: &str = "find-in-files-preserve-case";
pub const REPLACE: &str = "find-in-files-replace";
pub const REPLACE_ALL: &str = "find-in-files-replace-all";
pub const IN_PROJECT: &str = "find-in-files-in-project";
pub const IN_DIRECTORY: &str = "find-in-files-in-directory";
pub const DIRECTORY_FIELD: &str = "find-in-files-directory";
pub const LINES: &str = "find-in-files-lines";
pub const PREVIEW: &str = "find-in-files-preview";
pub const TO_FIND_WINDOW: &str = "find-in-files-open-in-find-window";

/// The key of the row of a line.
pub fn row_key(index: usize) -> String {
    format!("find-in-files-line-{index}")
}

/// The window, when the one of the project has the room for it.
const SIZE: [f32; 2] = [960., 720.];
/// Between it and the edges of the window of the project, at least.
const MARGIN: f32 = 24.;
const BAR: f32 = 40.;
const MASK_WIDTH: f32 = 200.;
const ROW: f32 = 26.;
/// The file and the number of a line get this much of a row at most.
const PLACE_WIDTH: f32 = 360.;
/// How much of the height under the fields the lines have; the code has the rest.
const LINES_SHARE: f32 = 0.4;
const MATCH_SHARE: f32 = 0.35;

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const TITLE: TextStyle = TextStyle::new(UI_TEXT_SIZE, 600.);

/// A place of a rectangle that keeps all of it in the window, or its left top corner when it is bigger.
pub(super) fn inside(place: [f32; 2], size: [f32; 2], window: [f32; 2]) -> [f32; 2] {
    let fit = |at: f32, size: f32, room: f32| at.min(room - size).max(0.);
    [
        fit(place[0], size[0], window[0]),
        fit(place[1], size[1], window[1]),
    ]
}

/// Where the window is in a window of the project of this size.
fn rect(dialog: &FindInFiles, window: [f32; 2]) -> [f32; 4] {
    let size = [0, 1].map(|side| SIZE[side].min(window[side] - 2. * MARGIN).max(0.));
    let middle = [0, 1].map(|side| ((window[side] - size[side]) / 2.).round());
    let [x, y] = inside(dialog.place.unwrap_or(middle), size, window);
    [x, y, size[0], size[1]]
}

/// The window in the layer that dims the one of the project.
pub(super) fn layer(s: &State, cx: &mut Cx<State>) -> El {
    let (look, dialog) = (&s.look, &s.find_in_files);
    let (width, height) = cx.window_size();
    let [x, y, w, h] = rect(dialog, [width, height]);
    dialog.drawn.set(([x, y, w, h], [width, height]));
    let title = match dialog.replaces {
        true => t!("find_in_files.replace_title"),
        false => t!("commands.find_in_files"),
    };
    let title = title.into_owned();
    let card = surface::card(look.editor_card(), look);
    let card = surface::springs_in(card, Transition::scale(0.97))
        .key(CARD)
        .role("dialog")
        .label(title.clone())
        .key_context(CONTEXT)
        .pin(Some(x), Some(y), None, None)
        .size(w, h)
        .modal_tx(true, |s: &mut State, tx: &mut Tx| super::close(s, tx))
        .child(top(dialog, title, look))
        .child(query(s, dialog))
        .children(dialog.replaces.then(|| replacement(s, dialog)))
        .child(scope(dialog, look))
        .child(lines(s, dialog))
        .child(code_preview::view(s, &dialog.preview).grow(1. - LINES_SHARE))
        .child(bottom(s, dialog, look));
    let card = match super::is_private(s.project.as_ref()) {
        true => card.test_id(PRIVATE),
        false => card,
    };
    // The list of a field may be longer than the window: it is not in it.
    surface::dimmed("find-in-files-layer", look)
        .child(card)
        .children(history::overlay(s))
        .children(replace::question(s))
}

/// The button of a field that shows what was looked for before (N10).
fn before(key: &str, field: Field, look: &Look) -> El {
    let title = title(find::HISTORY);
    let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| history::toggle(s, field));
    picture_button(key, title, None, icons::clock(), look, pressed)
}

fn line(look: &Look) -> El {
    row()
        .w_full()
        .px(12.)
        .gap(8.)
        .center_y()
        .border_sides([0., 0., 0., 0.], look.border())
}

/// The title and the counter, by which the window moves, and the masks of files.
fn top(dialog: &FindInFiles, title: String, look: &Look) -> El {
    let (says, is_wrong) = status(dialog);
    let color = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.muted(),
    };
    let handle = row()
        .key(TOP)
        .grow(1.)
        .min_w(0.)
        .h(BAR)
        .gap(12.)
        .center_y()
        .preserve_focus_on_press(true)
        .on_drag(|s: &mut State, drag: &mut Drag, _: &mut Tx| super::drag(s, drag))
        .child(text(title).font(TITLE).color(look.text()).a11y_hidden())
        .child(
            text(says.clone())
                .key(STATUS)
                .role("status")
                .label(says)
                .truncate()
                .shrink()
                .font(TEXT)
                .color(color),
        );
    let says = t!("find_in_files.mask").into_owned();
    let mask_on = row()
        .key(MASK_ON)
        .role("checkbox")
        .label(says.clone())
        .says_checked(dialog.mask_on)
        .gap(6.)
        .center_y()
        .keyboard_focus_only()
        .on_press(|s: &mut State, _: &mut Tx| super::turn_mask(s))
        .child(check_box(dialog.mask_on, look).a11y_hidden())
        .child(
            text(says.clone())
                .font(TEXT)
                .color(look.text())
                .a11y_hidden(),
        );
    let hint = t!("find_in_files.mask_hint").into_owned();
    let mask = field(MASK_FIELD, &dialog.mask, says, hint, look)
        .on_edit_opt(|s: &mut State| Some(&mut s.find_in_files.mask))
        .disabled(!dialog.mask_on);
    line(look)
        .child(handle)
        .child(mask_on)
        .child(
            small_box(look)
                .w(MASK_WIDTH)
                .pr(1.)
                .child(mask)
                .child(before(MASKS, Field::Mask, look)),
        )
        .child(
            button(
                CLOSE,
                t!("dialog.close").into_owned(),
                None,
                look,
                TxHandler::new(|s: &mut State, tx: &mut Tx| super::close(s, tx)),
            )
            .child(
                icons::close()
                    .element(look.dark, ICON_SIZE, Some(look.text()))
                    .a11y_hidden(),
            ),
        )
}

/// How much was found, or what is wrong; whether it is something wrong.
pub(super) fn status(dialog: &FindInFiles) -> (String, bool) {
    if let Some(refusal) = &dialog.refusal {
        return (refusal.clone(), true);
    }
    if let Some(says) = dialog.replacing.says() {
        return (says, false);
    }
    if dialog.is_wrong_replacement() {
        return (t!("editor.find.bad_replacement").into_owned(), true);
    }
    let live = &dialog.live;
    let found = live.shown();
    if let Some(error) = &found.error {
        let says = t!("find_in_files.failed", reason = error.message);
        return (says.into_owned(), true);
    }
    // Nothing is looked for: the field says what to type.
    if live.asked().is_none() {
        return (String::new(), false);
    }
    let says = match (found.lines.is_empty(), live.has_ended()) {
        (true, true) => t!("find_in_files.nothing").into_owned(),
        (true, false) => t!("find_in_files.searching").into_owned(),
        (false, has_ended) => {
            let (matches, files) = found.counts();
            let found = counted(matches, files, found.lines.len() >= LIMIT as usize);
            match has_ended {
                true => found,
                false => t!("find_in_files.so_far", found = found).into_owned(),
            }
        }
    };
    (says, false)
}

/// «24 matches in 7 files»; `is_cut`: there are more.
pub fn counted(matches: usize, files: usize, is_cut: bool) -> String {
    let more = if is_cut { "+" } else { "" };
    let matches = match (matches, is_cut) {
        (1, false) => t!("find_in_files.matches_one"),
        (count, _) => t!("find_in_files.matches_other", count = count, more = more),
    };
    let files = match (files, is_cut) {
        (1, false) => t!("find_in_files.files_one"),
        (count, _) => t!("find_in_files.files_other", count = count, more = more),
    };
    t!("find_in_files.found", matches = matches, files = files).into_owned()
}

/// A field of the window; the caller binds it to its text and puts it into a box.
fn field(key: &str, edit: &TextEdit, label: String, placeholder: String, look: &Look) -> El {
    text_input(edit, TEXT)
        .key(key.to_owned())
        .label(label)
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_input_change(|s: &mut State, _: &mut Tx| super::search(s))
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| super::key(s, event, tx))
}

fn small_box(look: &Look) -> El {
    surface::field_box(false, look).h(26.).px(8.)
}

/// What to look for, with the switches of the search in the file.
fn query(s: &State, dialog: &FindInFiles) -> El {
    let look = &s.look;
    let label = t!("find_in_files.query").into_owned();
    let hint = t!("find_in_files.placeholder").into_owned();
    let input = field(QUERY, &dialog.query, label, hint, look)
        .autofocus()
        .on_edit_opt(|s: &mut State| Some(&mut s.find_in_files.query));
    let is_wrong = dialog.live.shown().error.is_some();
    let field = surface::field_box(is_wrong, look)
        .w_full()
        .pr(4.)
        .gap(2.)
        .preserve_focus_on_press(true)
        .child(input)
        .child(before(QUERIES, Field::Query, look))
        .child(switch(s, dialog, MATCH_CASE, Switch::MatchCase))
        .child(switch(s, dialog, WHOLE_WORDS, Switch::WholeWords))
        .child(switch(s, dialog, REGEX, Switch::Regex));
    line(look).child(field)
}

/// What takes the place of what is found (N11).
fn replacement(s: &State, dialog: &FindInFiles) -> El {
    let look = &s.look;
    let label = t!("editor.find.replacement").into_owned();
    let hint = t!("editor.find.replacement_placeholder").into_owned();
    let input = field(REPLACEMENT, &dialog.replacement, label, hint, look)
        .on_edit_opt(|s: &mut State| Some(&mut s.find_in_files.replacement));
    let field = surface::field_box(dialog.is_wrong_replacement(), look)
        .w_full()
        .pr(4.)
        .gap(2.)
        .preserve_focus_on_press(true)
        .child(input)
        .child(before(REPLACEMENTS, Field::Replacement, look))
        .child(switch(s, dialog, PRESERVE_CASE, Switch::PreserveCase));
    line(look).pt(6.).child(field)
}

fn switch(s: &State, dialog: &FindInFiles, key: &str, switch: Switch) -> El {
    let look = &s.look;
    let is_on = dialog.is_on(switch);
    let command = switch.command();
    let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| super::turn(s, switch));
    let sign = text(switch.sign()).font(TEXT).color(match is_on {
        true => look.text(),
        false => look.muted(),
    });
    let button = button(
        key,
        title(command),
        keys_of(s, command).as_ref(),
        look,
        pressed,
    )
    .role("switch")
    .says_checked(is_on)
    .child(sign.a11y_hidden());
    match is_on {
        true => button.fill(look.button_on()),
        false => button,
    }
}

/// Where to look: the project, or a directory of it.
fn scope(dialog: &FindInFiles, look: &Look) -> El {
    let choice = |key: &str, says: String, scope: Scope| {
        let is_on = dialog.scope == scope;
        row()
            .key(key.to_owned())
            .role("radio")
            .label(says.clone())
            .says_checked(is_on)
            .h(24.)
            .px(10.)
            .center()
            .radius(CONTROL_RADIUS)
            .fill(if is_on {
                look.button_on()
            } else {
                Color::TRANSPARENT
            })
            .hover(look.button_hover())
            .keyboard_focus_only()
            .on_press(move |s: &mut State, _: &mut Tx| super::look_in(s, scope))
            .child(text(says).font(TEXT).color(look.text()).a11y_hidden())
    };
    let in_directory = dialog.scope == Scope::Directory;
    let label = t!("find_in_files.directory").into_owned();
    let hint = t!("find_in_files.directory_hint").into_owned();
    let directory = field(DIRECTORY_FIELD, &dialog.directory, label, hint, look)
        .on_edit_opt(|s: &mut State| Some(&mut s.find_in_files.directory));
    line(look)
        .py(8.)
        .h(BAR)
        .child(
            row()
                .role("radiogroup")
                .label(t!("find_in_files.scope").into_owned())
                .gap(4.)
                .child(choice(
                    IN_PROJECT,
                    t!("find_in_files.in_project").into_owned(),
                    Scope::Project,
                ))
                .child(choice(
                    IN_DIRECTORY,
                    t!("find_in_files.in_directory").into_owned(),
                    Scope::Directory,
                )),
        )
        .children(in_directory.then(|| {
            small_box(look)
                .grow(1.)
                .pr(1.)
                .child(directory)
                .child(before(DIRECTORIES, Field::Directory, look))
        }))
}

/// The lines that were found; only the ones in sight are built.
fn lines(s: &State, dialog: &FindInFiles) -> El {
    let look = &s.look;
    let count = dialog.live.shown().lines.len();
    let content = col()
        .key("find-in-files-lines-content")
        .padding(LIST_PADDING)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW,
            |_: &State, index| row_key(index).into(),
            |s: &State, index| match s.find_in_files.live.shown().lines.get(index) {
                Some(line) => line_row(s, index, line),
                None => el().h(ROW),
            },
        )
        .virtual_rows_version(dialog.version);
    let viewport = col()
        .key(LINES)
        .role("listbox")
        .label(t!("find_in_files.lines").into_owned())
        .w_full()
        .grow(LINES_SHARE)
        .min_h(0.)
        .preserve_focus_on_press(true)
        .border_sides([1., 0., 1., 0.], look.border())
        .scroll(ScrollSpec::default())
        .child(content);
    scroll_bars::down(viewport, look)
}

/// The indentation of a line goes, and the parts of it that were found move with it.
fn trimmed(line: &SearchResult) -> (&str, Vec<Part>) {
    let label = line.label.trim_start();
    let gone = utf16_len(&line.label[..line.label.len() - label.len()]);
    let parts = line.matches.iter().map(|part| Part {
        start: part.start.saturating_sub(gone),
        end: part.end.saturating_sub(gone),
    });
    (label, parts.collect())
}

/// A line: its code with what was found, its file and its number.
fn line_row(s: &State, index: usize, line: &SearchResult) -> El {
    let (look, dialog) = (&s.look, &s.find_in_files);
    let is_on = dialog.selected == Some(index);
    let (label, parts) = trimmed(line);
    let place = place_of(line);
    let path = place.map_or("", |place| place.path.as_str());
    let name = path.rsplit('/').next().unwrap_or_default();
    let place = match place {
        Some(place) => format!("{name}:{}", place.range.start.line + 1),
        None => name.to_owned(),
    };
    let ground = look.color(ColorRole::Warning).alpha(MATCH_SHARE);
    let mut spans = code::spans_of(language_of(path), label, look);
    let found = byte_ranges(label, &parts).into_iter();
    spans.extend(found.map(|at| Span::new(at.start, at.end).bg(ground, 0.)));
    let code = rich(label.to_owned(), spans)
        .key(format!("{}-code", row_key(index)))
        .font(s.code_font.style())
        .color(look.text())
        .truncate()
        .grow(1.)
        .min_w(0.);
    let place = text(place)
        .key(format!("{}-place", row_key(index)))
        .font(TEXT)
        .color(look.muted())
        .truncate()
        .max_w(PLACE_WIDTH)
        .help(path.to_owned());
    row()
        .key(row_key(index))
        .role("option")
        .label(format!("{label} {}", place_label(line)))
        .says_selected(is_on)
        .w_full()
        .h(ROW)
        .px(ROW_PADDING)
        .gap(12.)
        .center_y()
        .radius(ROW_RADIUS)
        .fill(surface::row_ground(is_on, look))
        .on_press(move |s: &mut State, _: &mut Tx| super::select(s, index))
        .on_double_press(move |s: &mut State, tx: &mut Tx| super::open_line(s, index, tx))
        .child(code)
        .child(place)
}

/// The file with its directory and the number of a line, for a screen reader.
fn place_label(line: &SearchResult) -> String {
    match place_of(line) {
        Some(place) => format!("{}:{}", place.path, place.range.start.line + 1),
        None => String::new(),
    }
}

/// A button of the replacement.
fn replaces(dialog: &FindInFiles, key: &str, command: &'static str, look: &Look) -> El {
    let pressed = TxHandler::new(move |s: &mut State, tx: &mut Tx| {
        // The same as with the keys of the command.
        let _ = replace::run(s, command, &[], tx);
    });
    let button = surface::button(key, says(command), Face::Plain, look, pressed);
    surface::small(button)
        .preserve_focus_on_press(true)
        .disabled(!dialog.can_replace())
}

fn says(command: &str) -> String {
    match command {
        find::REPLACE_MATCH => t!("find_in_files.replace").into_owned(),
        _ => title(command),
    }
}

/// The buttons at the bottom.
fn bottom(s: &State, dialog: &FindInFiles, look: &Look) -> El {
    let shows_buttons = dialog.replaces;
    let buttons = [
        (REPLACE_ALL, find::REPLACE_ALL),
        (REPLACE, find::REPLACE_MATCH),
    ];
    let buttons = buttons.into_iter().filter(|_| shows_buttons);
    let buttons = buttons.map(|(key, command)| {
        let keys = keys_of(s, command).map(|keys| label(&keys));
        let plates = keys.map(|keys| surface::key_plates(&keys, look).a11y_hidden());
        let button = replaces(dialog, key, command, look);
        row().gap(6.).center_y().children(plates).child(button)
    });
    let says = t!("commands.open_in_find_window").into_owned();
    let keys = keys_of(s, OPEN_IN_FIND_WINDOW).map(|keys| label(&keys));
    let pressed = TxHandler::new(|s: &mut State, tx: &mut Tx| {
        if let Err(error) = super::open_in_find_window(s, tx)
            && let Some(project) = &s.project
        {
            project.messages.command_refused(error);
        }
    });
    let to_window = surface::small(surface::button(
        TO_FIND_WINDOW,
        says,
        Face::Plain,
        look,
        pressed,
    ));
    line(look)
        .h(BAR)
        .justify_end()
        .border_sides([1., 0., 0., 0.], look.border())
        .children(buttons)
        .children(keys.map(|keys| surface::key_plates(&keys, look).a11y_hidden()))
        .child(to_window)
}
