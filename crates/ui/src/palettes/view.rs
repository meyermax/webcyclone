//! How a palette looks (RU-6, docs/decisions/0159): frosted glass over the window — `El::backdrop_blur` blurs the
//! editor and the islands under it, the fill of the popups of the theme lies on top half seen through —, springing in
//! and out (scale and fade), modal: the window under it takes no input, Escape and a press outside close it and the
//! focus goes back where it was. The shape and the colors follow the prototype of the main window
//! (`rune-demo/src/bin/islands.rs`): the field, the rows with what matches the query standing out, the strongest
//! shortcut at the right, a line of hints at the bottom.

use rune::{
    Align, Color, Cx, El, GrowthSpec, KeyEvent, ScrollSpec, Side, Span, TextStyle, Transition, Tx,
    col, el, rich, row, text, text_input,
};
use webcyclone_core::api::search::SearchSource;
use webcyclone_view_api::{Look, PRIVATE, Says as _, UI_TEXT_SIZE};

use super::{Kind, NOTE_ID, Palette, QUERY_ID, ROWS_ID, Row, Tab};
use crate::{icons, look, shell::status_bar, window::State};

/// The key of the element of a row.
pub fn row_key(index: usize) -> String {
    format!("palette-row-{index}")
}

/// How far below the top of the window a palette is.
const TOP: f32 = look::TITLE_BAR_HEIGHT + 64.;
/// The height of a row.
const ROW: f32 = 28.;
/// How far a symbol is to the right of the one it is inside of.
const INDENT: f32 = 16.;
/// The list shows so many rows; more scroll.
const ROWS_IN_SIGHT: f32 = 14.;
const RADIUS: f32 = 12.;

pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let palette = s.palettes.open.as_ref()?;
    let look = &s.look;
    let dark = look.dark;
    let project = s.project.as_ref();
    let title = palette.title(project);
    let width = match palette.kind {
        Kind::Everywhere(_) => 720.,
        Kind::FindAction => 600.,
        Kind::RecentFiles | Kind::Switcher | Kind::FileStructure | Kind::PickList => 560.,
        Kind::ToolWindows | Kind::Prompt | Kind::Confirm => 440.,
    };
    let rim = match dark {
        true => (Color::WHITE.alpha(0.16), Color::WHITE.alpha(0.04)),
        false => (look.border(), look.border().alpha(0.6)),
    };
    let mut card = col()
        .key(palette.kind.id())
        .role("dialog")
        .label(title.clone())
        .w(width)
        .radius(RADIUS)
        .continuous_corners()
        .clip_rounded(RADIUS)
        .backdrop_blur(30.)
        .fill(look.popup().alpha(if dark { 0.72 } else { 0.78 }))
        .border_gradient(1., rim.0, rim.1)
        .shadow(22., 60., Color::BLACK.alpha(if dark { 0.55 } else { 0.22 }))
        .transition(Transition::scale(0.94).combined(Transition::opacity()))
        .modal_tx(true, |s: &mut State, tx: &mut Tx| super::close(s, tx));
    if let Kind::Everywhere(tab) = palette.kind {
        card = card.child(tabs(tab, look));
    }
    // The questions of a plugin that reads the secrets or the clipboard, and what it finds (SEC-1).
    let private = |plugin: &str| project.is_some_and(|it| it.registry.may_show_private(plugin));
    if let Some(request) = &palette.request
        && private(request.plugin().as_str())
    {
        card = card.test_id(PRIVATE);
    }
    if palette.request.is_some() {
        card = card.child(
            text(title.clone())
                .key("palette-title")
                .role("heading")
                .px(16.)
                .pt(12.)
                .font(TextStyle::new(UI_TEXT_SIZE, 600.))
                .color(look.text()),
        );
    }
    match palette.kind {
        // A question has no field: its card takes the keys of its buttons while it is open.
        Kind::Confirm => {
            card = card.key_layer(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                super::list_key(s, event, tx)
            })
        }
        _ => card = card.child(field(palette, &palette.placeholder(project), look)),
    }
    if palette.kind == Kind::Confirm
        && let Some(note) = &palette.note
    {
        card = card.child(
            text(note.as_str())
                .key(NOTE_ID)
                .px(16.)
                .py(10.)
                .wrap()
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.text()),
        );
    }
    if !palette.rows.is_empty() {
        let sources = project.map(|project| project.registry.all::<SearchSource>());
        let mut sources = sources.iter().flatten();
        let found = rows(palette, &title, look);
        card = card.child(
            match palette.live.is_some() && sources.any(|it| private(it.plugin.as_str())) {
                true => found.test_id(PRIVATE),
                false => found,
            },
        );
    }
    if let Some(note) = palette
        .note
        .as_ref()
        .filter(|_| palette.kind != Kind::Confirm)
    {
        card = card.child(
            text(note.as_str())
                .key(NOTE_ID)
                .role("status")
                .px(16.)
                .py(10.)
                .wrap()
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.muted()),
        );
    }
    card = card.child(hints(palette, look));
    if let Some(item) = &palette.above {
        // Over the item it was asked for from, as the lists of the reference.
        return Some(card.anchored(status_bar::item_key(item), Side::Top, Align::Start, 6.));
    }
    Some(
        row()
            .key("palette-layer")
            .pin(Some(0.), Some(TOP), Some(0.), None)
            .justify_center()
            .child(card),
    )
}

/// The tabs of Search Everywhere: Tab and Shift+Tab go from one to the next.
fn tabs(current: Tab, look: &Look) -> El {
    let mut tabs = row()
        .key("search-everywhere-tabs")
        .role("tablist")
        .h(34.)
        .px(10.)
        .gap(2.)
        .center_y();
    for tab in Tab::ALL {
        let on = tab == current;
        tabs = tabs.child(
            el().key(tab.id())
                .role("tab")
                .label(tab.title())
                .says_selected(on)
                .h(24.)
                .px(9.)
                .center()
                .radius(6.)
                .fill(match on {
                    true => look.selected_row(),
                    false => Color::TRANSPARENT,
                })
                .hover(look.hover().alpha(0.6))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    super::open_palette(s, Kind::Everywhere(tab), tx);
                })
                .child(
                    text(tab.title())
                        .font(TextStyle::new(12.5, if on { 550. } else { 450. }))
                        .color(if on { look.text() } else { look.muted() }),
                ),
        );
    }
    tabs
}

/// The field of the query: it has the focus while the palette is open.
fn field(palette: &Palette, placeholder: &str, look: &Look) -> El {
    let input = text_input(&palette.query, TextStyle::new(14.5, 420.))
        .key(QUERY_ID)
        .label(placeholder)
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.accent())
        .color(look.text())
        .autofocus()
        .on_edit_opt(|s: &mut State| s.palettes.open.as_mut().map(|palette| &mut palette.query))
        .on_input_change(super::query_changed)
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            super::field_key(s, event, tx)
        });
    row()
        .h(40.)
        .mx(10.)
        .mt(if matches!(palette.kind, Kind::Everywhere(_)) {
            0.
        } else {
            10.
        })
        .mb(6.)
        .px(10.)
        .gap(8.)
        .center_y()
        .radius(8.)
        .fill(look.editor_card().alpha(0.55))
        .border(1., look.accent().alpha(0.7))
        .child(input)
}

/// The rows; what does not fit scrolls.
fn rows(palette: &Palette, title: &str, look: &Look) -> El {
    let mut list = col().key("palette-rows-content").px(6.).pb(6.);
    if palette.kind == Kind::FileStructure {
        // A long file has thousands of symbols: only the rows in sight are built.
        let content = list
            .growth(GrowthSpec::default())
            .virtual_rows(
                palette.rows.len(),
                ROW,
                |_: &State, index| row_key(index).into(),
                |s: &State, index| {
                    let palette = s.palettes.open.as_ref();
                    let found =
                        palette.and_then(|palette| Some((palette, palette.rows.get(index)?)));
                    match found {
                        Some((palette, found)) => {
                            row_of(index, found, palette.selected == Some(index), &s.look)
                        }
                        None => el().h(ROW),
                    }
                },
            )
            .virtual_rows_version(palette.version);
        return list_box(palette, title, 0, content);
    }
    for (index, found) in palette.rows.iter().enumerate() {
        if let Some(group) = &found.group {
            list = list.child(
                text(group.as_str())
                    .key(format!("palette-group-{index}"))
                    .role("heading")
                    .h(24.)
                    .px(10.)
                    .pt(6.)
                    .font(TextStyle::new(11.5, 600.))
                    .color(look.muted()),
            );
        }
        list = list.child(row_of(index, found, palette.selected == Some(index), look));
    }
    let groups = palette
        .rows
        .iter()
        .filter(|found| found.group.is_some())
        .count();
    list_box(palette, title, groups, list)
}

/// The viewport of the rows, as high as they are up to a limit.
fn list_box(palette: &Palette, title: &str, groups: usize, list: El) -> El {
    let height = palette.rows.len() as f32 * ROW + groups as f32 * 24. + 6.;
    let height = height.min(ROWS_IN_SIGHT * ROW);
    col()
        .key(ROWS_ID)
        .role("listbox")
        .label(title)
        .h(height)
        .scroll(ScrollSpec::default())
        .child(list)
}

fn row_of(index: usize, found: &Row, on: bool, look: &Look) -> El {
    let decor = &found.decor;
    let stands_out = found.available && !decor.faint && !decor.struck;
    let (strong, faint) = match (on, stands_out) {
        (true, _) => (Color::WHITE, Color::WHITE.alpha(0.75)),
        (false, true) => (look.text(), look.muted()),
        (false, false) => (look.muted(), look.muted().alpha(0.7)),
    };
    let spans = found
        .matches
        .iter()
        .map(|range| {
            Span::new(range.start, range.end).weight(700.).color(if on {
                Color::WHITE
            } else {
                look.accent()
            })
        })
        .collect();
    let mut label = found.label.clone();
    if let Some(detail) = &found.detail {
        label = format!("{label} {detail}");
    }
    let mut line = row()
        .key(row_key(index))
        .role("option")
        .label(label)
        .says_selected(on)
        .h(ROW)
        .pl(10. + INDENT * decor.depth as f32)
        .pr(10.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .fill(match on {
            true => look.accent().alpha(0.85),
            false => Color::TRANSPARENT,
        })
        .hover(look.hover().alpha(0.6))
        .on_press(move |s: &mut State, tx: &mut Tx| super::choose(s, index, tx));
    if let Some(icon) = &decor.icon {
        line = line.child(icons::element(icon, look.dark, 16.).a11y_hidden());
    }
    let mut name = rich(found.label.as_str(), spans)
        .key(format!("palette-row-{index}-name"))
        .truncate()
        .shrink()
        .font(TextStyle::new(UI_TEXT_SIZE, 500.))
        .color(strong);
    if decor.struck {
        name = name.strike(0, found.label.len(), None);
    }
    line = line.child(name);
    if let Some(detail) = &found.detail {
        line = line.child(
            text(detail.as_str())
                .truncate()
                .shrink()
                .font(TextStyle::new(12., 420.))
                .color(faint),
        );
    }
    line = line.child(el().grow(1.));
    if let Some(keys) = &found.keys {
        line = line.child(
            text(keys.as_str())
                .key(format!("palette-row-{index}-keys"))
                .font(TextStyle::new(12., 450.))
                .color(faint),
        );
    }
    line
}

/// The keys of the palette, at its bottom.
fn hints(palette: &Palette, look: &Look) -> El {
    let hints = match palette.kind {
        Kind::Everywhere(_) => rust_i18n::t!("palettes.hints_with_tabs"),
        _ => rust_i18n::t!("palettes.hints"),
    };
    row()
        .h(28.)
        .px(14.)
        .center_y()
        .fill(look.underlay().alpha(0.35))
        .child(
            text(hints.into_owned())
                .font(TextStyle::new(11.5, 450.))
                .color(look.muted()),
        )
}
