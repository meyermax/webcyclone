//! How a palette looks (RU-6, RS-12, docs/decisions/0159, 0173): as in `main`, an opaque card at a tenth of the window
//! from its top, over the window it dims, with the row of the query and the rows below it. It springs in and out, opaque
//! from its first frame, so no text of the window is seen through it; it is modal: the window under it takes no input,
//! Escape and a press outside close it and the focus goes back where it was. A list asked for from an item of the status
//! bar is above the item, the one of the branch under the branch in the title bar, and dims nothing.

use rune::{
    Align, Color, Cx, El, GrowthSpec, KeyEvent, PointerPress, ScrollSpec, Span, TextStyle,
    Transition, Tx, TxHandler, col, el, rich, row, text, text_input,
};
use webcyclone_core::api::{search::SearchSource, themes::ColorRole};
use webcyclone_view_api::{Look, PRIVATE, Says as _, UI_TEXT_SIZE};

use super::{
    Kind, NOTE_ID, Palette, QUERY_ID, ROWS_ID, Row, Tab, Target, extras, filter, locations,
    pick_lists, side, text_options,
};
use crate::{
    scroll_bars,
    shell::title_branch,
    surface::{self, Face, HEADING_HEIGHT, LIST_PADDING, ROW_HEIGHT, ROW_PADDING},
    window::State,
};

/// The key of the element of a row.
pub fn row_key(index: usize) -> String {
    format!("palette-row-{index}")
}

/// The key of the layer that dims the window under a palette.
pub const LAYER_ID: &str = "palette-layer";
/// The line that names the third-party plugin that asks.
pub const ASKED_BY_ID: &str = "palette-asked-by";
/// The checkbox of what the person changed.
pub const EDITED_ONLY_ID: &str = "palette-edited-only";
/// How far a symbol is to the right of the one it is inside of.
const INDENT: f32 = 16.;
/// The size of the icon of a row.
const ICON: f32 = 16.;
/// The text of a row, of what stands small beside it.
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);
/// No label of a list of a plugin is wider: the rest of the row is for its detail.
const LABEL_WIDTH: f32 = 300.;
/// How much faster the detail of a row gives up its width than the name does. A part of a point is enough for a name to
/// lose its last letters, so the name gives nothing while there is a detail to take from.
const DETAIL_SHRINKS_FIRST: f32 = 1_000_000.;

/// The width of a palette.
fn width(palette: &Palette) -> f32 {
    match palette.kind {
        Kind::Everywhere(_) | Kind::RecentLocations => 720.,
        Kind::RecentFiles => 560. + side::WIDTH,
        Kind::FindAction | Kind::RunAnything => 640.,
        Kind::PickList if palette.above.is_some() => 440.,
        Kind::Switcher | Kind::FileStructure | Kind::PickList => 560.,
        Kind::Prompt => 480.,
        Kind::Confirm => 448.,
        Kind::ToolWindows | Kind::SelectIn => 420.,
    }
}

/// How high the list of a palette is at most in a window of this height; the rest scrolls.
fn most_height(kind: Kind, window: f32) -> f32 {
    match kind {
        Kind::FindAction => 300.,
        Kind::FileStructure => 480.,
        Kind::PickList | Kind::RecentLocations => (window * 0.6).clamp(160., 560.),
        _ => 420.,
    }
}

pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let palette = s.palettes.open.as_ref()?;
    let look = &s.look;
    let project = s.project.as_ref();
    let title = palette.title(project);
    let ground = match palette.kind {
        // The dialogs of `main` that are no list have the ground of its editors.
        Kind::Prompt | Kind::Confirm => look.editor_card(),
        _ => look.popup(),
    };
    let card = surface::card(ground, look);
    let mut card = surface::springs_in(card, Transition::scale(0.94))
        .key(palette.kind.id())
        .role("dialog")
        .label(title.clone())
        .w(width(palette))
        .modal_tx(true, |s: &mut State, tx: &mut Tx| super::close(s, tx));
    if let Kind::Everywhere(tab) = palette.kind {
        card = card.child(tabs(tab, &Tab::shown(project), look));
    }
    // The questions of a plugin that reads the secrets or the clipboard, and what it finds (SEC-1).
    let private = |plugin: &str| project.is_some_and(|it| it.registry.may_show_private(plugin));
    if let Some(request) = &palette.request
        && private(request.plugin().as_str())
    {
        card = card.test_id(PRIVATE);
    }
    let note = palette.note.as_deref();
    let request = palette.request.as_ref().zip(project);
    let asked_by = request.and_then(|(request, project)| pick_lists::asked_by(request, project));
    let asked_by = asked_by.map(|line| {
        let line = text(line).key(ASKED_BY_ID).truncate();
        line.font(SMALL).color(look.muted())
    });
    card = match palette.kind {
        // A question has no field: its card takes the keys of its buttons while it is open.
        Kind::Confirm => question(card.padding(16.).gap(16.), palette, title, asked_by, look)
            .key_layer(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                super::list_key(s, event, tx)
            }),
        Kind::Prompt => {
            let input = field(palette, &palette.placeholder(project), look);
            card.padding(12.)
                .gap(8.)
                .child(heading(title, TEXT, look.text()))
                .children(asked_by)
                .child(surface::field_box(false, look).child(input))
                .children(note.map(|note| {
                    said(note, look)
                        .role("alert")
                        .color(look.color(ColorRole::Error))
                }))
        }
        _ => {
            if palette.request.is_some() {
                card = card
                    .child(heading(title.clone(), SMALL, look.muted()).px(12.).pt(8.))
                    .children(asked_by.map(|line| line.px(12.)));
            }
            let input = field(palette, &palette.placeholder(project), look);
            let line = surface::query_row(input, look);
            card = card.child(match palette.kind {
                Kind::Everywhere(tab) => line
                    .children((tab == Tab::Text).then(|| text_options::view(s)))
                    .child(extras::buttons(s, palette, tab)),
                Kind::RecentFiles | Kind::RecentLocations => {
                    line.child(edited_only(palette.edited_only, look))
                }
                _ => line,
            });
            card = match palette.kind {
                Kind::Everywhere(tab) => card.children(filter::view(s, tab)),
                Kind::FileStructure => {
                    card.child(crate::navigation::file_structure::options_row(s))
                }
                _ => card,
            };
            if palette.kind == Kind::RecentFiles && !palette.side.rows.is_empty() {
                let most = most_height(palette.kind, cx.window_size().1);
                return Some(surface::over(
                    LAYER_ID,
                    look,
                    card.child(two_columns(s, palette, &title, most, look)),
                ));
            }
            let code = match palette.kind {
                Kind::Everywhere(tab) => extras::code(s, tab),
                _ => None,
            };
            if !palette.rows.is_empty() {
                let sources = project.map(|project| project.registry.all::<SearchSource>());
                let mut sources = sources.iter().flatten();
                let most = match code.is_some() {
                    true => extras::LIST_HEIGHT,
                    false => most_height(palette.kind, cx.window_size().1),
                };
                let is_private =
                    palette.live.is_some() && sources.any(|it| private(it.plugin.as_str()));
                card = card.child(rows(s, palette, &title, most, is_private, look));
            }
            let hint = match palette.kind {
                _ if palette.rows.is_empty() => None,
                Kind::FindAction => Some(keys_hint(look)),
                Kind::RunAnything => Some(debug_hint(look)),
                _ => None,
            };
            card.children(note.map(|note| said(note, look).role("status").px(16.).py(12.)))
                .children(code)
                .children(hint)
        }
    };
    if let Some(item) = &palette.above {
        // At the item it was asked for from, as the lists of the reference.
        let (key, side) = title_branch::place_of_a_list(s, item);
        return Some(card.anchored(key, side, Align::Start, 6.));
    }
    Some(surface::over(LAYER_ID, look, card))
}

/// The line under the list of Find Action: what gives the highlighted action its keys (UI-131).
fn keys_hint(look: &Look) -> El {
    let keys = webcyclone_core::Keys::parse("alt-enter").map(|keys| super::keys::label(&keys));
    let says = rust_i18n::t!("find_action.assign_keys", keys = keys.unwrap_or_default());
    text(says.into_owned())
        .key("find-action-keys-hint")
        .font(SMALL)
        .color(look.muted())
        .px(16.)
        .py(8.)
}

/// The line under the list of Run Anything: what debugs the highlighted row (RN-27).
fn debug_hint(look: &Look) -> El {
    let keys = webcyclone_core::Keys::parse("shift-enter").map(|keys| super::keys::label(&keys));
    let says = rust_i18n::t!("editor.runs.anything.hint", keys = keys.unwrap_or_default());
    text(says.into_owned())
        .key("run-anything-hint")
        .font(SMALL)
        .color(look.muted())
        .px(16.)
        .py(8.)
}

/// The title of what a plugin asks.
fn heading(title: String, style: TextStyle, color: Color) -> El {
    text(title)
        .key("palette-title")
        .role("heading")
        .font(style)
        .color(color)
}

/// What a palette says when there is nothing to show, or on top of it.
fn said(note: &str, look: &Look) -> El {
    text(note)
        .key(NOTE_ID)
        .wrap_anywhere()
        .font(TEXT)
        .color(look.muted())
}

/// The box of a long question that scrolls, its height, and the longest title of a button, in characters.
const QUESTION_TEXT: &str = "palette-question-text";
const LONGEST_QUESTION: f32 = 240.;
const LONGEST_BUTTON: usize = 60;

/// A question of a plugin in its card: its title, its text, who asks, and Cancel before the button that does it, which
/// cannot be undone.
fn question(card: El, palette: &Palette, title: String, asked_by: Option<El>, look: &Look) -> El {
    let style = TextStyle::new(16., 600.);
    let note = palette.note.as_deref().unwrap_or_default();
    let mut words = said(note, look).color(look.text());
    // A long question scrolls: who asks and the buttons stay in the window (docs/decisions/0216).
    if note.len() > 600 || note.lines().count() > 12 {
        let lines = col()
            .key(QUESTION_TEXT)
            .w_full()
            .max_h(LONGEST_QUESTION)
            .items_start()
            .scroll(rune::ScrollSpec::default())
            .child(words);
        words = crate::scroll_bars::down(lines, look);
    }
    let mut buttons = row()
        .key(ROWS_ID)
        .role("group")
        .label(title.clone())
        .gap(8.)
        .justify_end();
    for (index, found) in palette.rows.iter().enumerate() {
        let is_on = palette.selected == Some(index);
        let face = match found.target {
            Target::Cancel => Face::Main,
            _ => Face::Danger,
        };
        let pressed = move |s: &mut State, tx: &mut Tx| super::choose(s, index, tx);
        let mut label = found.label.clone();
        webcyclone_core::cut(&mut label, LONGEST_BUTTON);
        let mut button =
            surface::button(&row_key(index), label, face, look, TxHandler::new(pressed))
                // The keys of the question are in its card (`list_key`).
                .focusable(false)
                .says_selected(is_on);
        if is_on {
            // The one Return presses.
            button = button.outline(2., 1., look.color(ColorRole::FocusBorder).alpha(0.5));
        }
        buttons = buttons.child(button);
    }
    card.child(heading(title, style, look.text()).wrap_anywhere())
        .child(words)
        .children(asked_by)
        .child(buttons)
}

/// The tabs of Search Everywhere: Tab and Shift+Tab go from one to the next.
fn tabs(current: Tab, shown: &[Tab], look: &Look) -> El {
    let mut tabs = row()
        .key("search-everywhere-tabs")
        .role("tablist")
        .px(8.)
        .pt(8.)
        .gap(4.)
        .center_y();
    for &tab in shown {
        let on = tab == current;
        let (ground, color) = match on {
            true => (
                look.color(ColorRole::TabActiveBackground),
                look.color(ColorRole::TabActiveForeground),
            ),
            false => (Color::TRANSPARENT, look.muted()),
        };
        tabs = tabs.child(
            el().key(tab.id())
                .role("tab")
                .label(tab.title())
                .says_selected(on)
                .h(25.)
                .px(8.)
                .center()
                .radius(surface::CONTROL_RADIUS)
                .fill(ground)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    super::open_palette(s, Kind::Everywhere(tab), tx);
                })
                .child(text(tab.title()).font(TEXT).color(color)),
        );
    }
    tabs
}

/// The field of the query: it has the focus while the palette is open.
fn field(palette: &Palette, placeholder: &str, look: &Look) -> El {
    text_input(&palette.query, TEXT)
        .key(QUERY_ID)
        .label(placeholder)
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| s.palettes.open.as_mut().map(|palette| &mut palette.query))
        .on_input_change(super::query_changed)
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| super::field_key(s, event, tx))
}

/// Recent Files: the tool windows, and beside them the files or why there is none.
fn two_columns(s: &State, palette: &Palette, title: &str, most: f32, look: &Look) -> El {
    let high = |rows: usize| (rows as f32 * ROW_HEIGHT + 2. * LIST_PADDING).min(most);
    let height = high(palette.side.rows.len()).max(high(palette.rows.len()));
    let windows = rust_i18n::t!("commands.more_tool_windows").into_owned();
    let files = match &palette.note {
        Some(note) => said(note, look).role("status").px(16.).py(12.),
        None => rows(s, palette, title, height, false, look),
    };
    row()
        .w_full()
        .h(height)
        .items_start()
        .child(side::view(&palette.side, windows, height, look))
        .child(col().grow(1.).min_w(0.).child(files))
}

/// The checkbox Show Edited Only at the end of the row of the query.
fn edited_only(is_on: bool, look: &Look) -> El {
    let title = rust_i18n::t!("recent_files.edited_only").into_owned();
    let turn = move |s: &mut State, _: &mut Tx| super::show_edited_only(s, !is_on);
    extras::checkbox(EDITED_ONLY_ID, title, is_on, look, TxHandler::new(turn))
}

/// The rows; what does not fit scrolls. `is_private`: no agent reads them.
fn rows(s: &State, palette: &Palette, title: &str, most: f32, is_private: bool, look: &Look) -> El {
    let mut list = col().key("palette-rows-content").padding(LIST_PADDING);
    if palette.kind == Kind::FileStructure {
        // A long file has thousands of symbols: only the rows in sight are built.
        let content = list
            .growth(GrowthSpec::default())
            .virtual_rows(
                palette.rows.len(),
                ROW_HEIGHT,
                |_: &State, index| row_key(index).into(),
                |s: &State, index| {
                    let palette = s.palettes.open.as_ref();
                    let found =
                        palette.and_then(|palette| Some((palette, palette.rows.get(index)?)));
                    match found {
                        Some((palette, found)) => row_of(index, found, palette, &s.look),
                        None => el().h(ROW_HEIGHT),
                    }
                },
            )
            .virtual_rows_version(palette.version);
        return list_box(s, palette, title, most, content, is_private, look);
    }
    for (index, found) in palette.rows.iter().enumerate() {
        if let Some(group) = &found.group {
            let heading = surface::heading(group, look);
            list = list.child(heading.key(format!("palette-group-{index}")));
        }
        let line = row_of(index, found, palette, look);
        list = list.child(match &found.decor.code {
            Some(piece) => place(s, index, line, piece, palette, look),
            None => line,
        });
    }
    list_box(s, palette, title, most, list, is_private, look)
}

/// A place of Recent Locations: its name over its code.
fn place(
    s: &State,
    index: usize,
    name: El,
    piece: &locations::Piece,
    palette: &Palette,
    look: &Look,
) -> El {
    let on = palette.selected == Some(index);
    let style = s.code_font.style();
    let code = locations::code(piece, &palette.query.text, style, look);
    col()
        .w_full()
        .radius(surface::ROW_RADIUS)
        .fill(surface::row_ground(on, look))
        .on_pointer_move(move |s: &mut State, _: PointerPress| super::pointed_at(s, index))
        .on_press(move |s: &mut State, tx: &mut Tx| super::choose(s, index, tx))
        .child(name.h(locations::HEAD).fill(Color::TRANSPARENT))
        .child(code)
}

/// The viewport of the rows, as high as they are up to `most`.
fn list_box(
    s: &State,
    palette: &Palette,
    title: &str,
    most: f32,
    list: El,
    is_private: bool,
    look: &Look,
) -> El {
    let rows = palette.rows.iter();
    let groups = rows.filter(|found| found.group.is_some()).count();
    let style = s.code_font.style();
    let high = |row: &Row| match &row.decor.code {
        Some(piece) => locations::HEAD + locations::code_height(piece, style),
        None => ROW_HEIGHT,
    };
    let lines: f32 = palette.rows.iter().map(high).sum();
    let height = lines + groups as f32 * HEADING_HEIGHT + 2. * LIST_PADDING;
    let mut viewport = col()
        .key(ROWS_ID)
        .role("listbox")
        .label(title)
        .h(height.min(most))
        .scroll(ScrollSpec::default())
        .child(list);
    if is_private {
        viewport = viewport.test_id(PRIVATE);
    }
    scroll_bars::down(viewport, look)
}

fn row_of(index: usize, found: &Row, palette: &Palette, look: &Look) -> El {
    let on = palette.selected == Some(index);
    let decor = &found.decor;
    let stands_out = found.available && !decor.faint && !decor.struck;
    let signs = decor.signs.as_ref();
    let color = match stands_out {
        true => signs
            .and_then(|signs| signs.color(look))
            .unwrap_or_else(|| look.popup_text()),
        false => look.muted(),
    };
    // Only what a source of search found shows what of it matches: the lists of commands and of files do not.
    let shows_matches =
        matches!(palette.kind, Kind::Everywhere(_)) && !matches!(found.target, Target::Action(_));
    let matches = found.matches.iter().filter(|_| shows_matches);
    let spans = matches
        .map(|range| {
            Span::new(range.start, range.end)
                .weight(700.)
                .color(surface::match_color(look))
        })
        .collect();
    let mut label = found.label.clone();
    if let Some(detail) = &found.detail {
        label = format!("{label} {detail}");
    }
    let state = decor.is_on.map(|is_on| match is_on {
        true => rust_i18n::t!("search_everywhere.on").into_owned(),
        false => rust_i18n::t!("search_everywhere.off").into_owned(),
    });
    if let Some(state) = &state {
        label = format!("{label} {state}");
    }
    let mut line = row()
        .key(row_key(index))
        .role("option")
        .label(label)
        .says_selected(on)
        .h(ROW_HEIGHT)
        .pl(ROW_PADDING + INDENT * decor.depth as f32)
        .pr(ROW_PADDING)
        .gap(8.)
        .center_y()
        .radius(surface::ROW_RADIUS)
        .fill(surface::row_ground(on, look))
        // The pointer highlights what it moves to; a list that opens under a pointer at rest keeps its first row.
        .on_pointer_move(move |s: &mut State, _: PointerPress| super::pointed_at(s, index))
        .on_press(move |s: &mut State, tx: &mut Tx| super::choose(s, index, tx));
    if let Some(icon) = &decor.icon {
        line = line.child(icon.element(look.dark, ICON, None).a11y_hidden());
    } else if palette.kind == Kind::Everywhere(Tab::All) {
        // The names of the actions are under the ones of the files.
        line = line.child(el().w(ICON));
    }
    if let Some(signs) = signs {
        line = signs.told(line);
        line = line.children(signs.lock(look, format!("palette-row-{index}-lock")));
    }
    let mut name = rich(found.label.as_str(), spans)
        .key(format!("palette-row-{index}-name"))
        .help_when_truncated(found.label.as_str())
        .truncate()
        .font(TEXT)
        .color(color);
    if decor.struck {
        name = name.strike(0, found.label.len(), None);
    }
    let is_list = palette.kind == Kind::PickList;
    // The detail gives its room up before the name does. A name without one has the whole row.
    line = line.child(match is_list {
        true if found.detail.is_some() => name.max_w(LABEL_WIDTH).shrink(),
        true => name.shrink(),
        false => name.shrink_by(0.01),
    });
    if is_list {
        line = line.child(el().grow(1.));
    }
    if let Some(detail) = &found.detail {
        let style = if is_list { SMALL } else { TEXT };
        line = line.child(
            text(detail.as_str())
                .key(format!("palette-row-{index}-detail"))
                .help_when_truncated(detail.as_str())
                .truncate()
                .shrink_by(DETAIL_SHRINKS_FIRST)
                .font(style)
                .color(look.muted()),
        );
    }
    if let Some(keys) = &found.keys {
        line = line
            .child(el().grow(1.))
            .child(surface::key_plates(keys, look).key(format!("palette-row-{index}-keys")));
    }
    if let Some(state) = state {
        line = line
            .child(el().grow(1.))
            .child(text(state).font(SMALL).color(look.muted()));
    }
    line
}
