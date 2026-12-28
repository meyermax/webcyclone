//! A table in a tool window (PL-9, AR-5, docs/decisions/0074, 0157): the core draws the columns of the contribution
//! and the rows that the plugin gives by pages. The frame never waits for a page: a row that has not come is drawn as a
//! place for it, and the pages around the rows in sight are asked for (AR-4). Only the rows in sight are built
//! (`El::virtual_rows`), so a table of 100 thousand rows costs a frame the rows in sight.

use std::borrow::Cow;

use rune::{
    Drag, El, GrowthSpec, Phase, PointerPress, ScrollPos, ScrollSpec, TextStyle, Tx, col, el, row,
    text,
};
use rust_i18n::t;
use webcyclone_core::api::{icons::Icon, tool_windows::CellKind};
use webcyclone_view_api::{Look, Says as _};

use super::{
    Panel,
    panel::{Content, TableState},
    table::{Cell, Column, Table},
    view::{check_box, message, rows_key},
};
use crate::{
    icons,
    look::{ICON_SIZE, PLATE_MARGIN, PLATE_RADIUS, WITHOUT_FOCUS},
    scroll_bars,
    theme::TEXT_SIZE,
    window::State,
};

/// Space between the text of a cell and its borders.
const CELL_PADDING: f32 = 6.;
/// A column narrower than this cannot be read.
const MIN_WIDTH: f32 = 24.;
/// Where the pointer resizes a column, at the right of its title.
const HANDLE_WIDTH: f32 = 6.;

/// The key of the title of a column.
pub fn column_key(window: &str, column: &str) -> String {
    format!("tool-window-column-{window}-{column}")
}

/// The key of a row of a table by its place.
pub fn table_row_key(window: &str, index: usize) -> String {
    format!("tool-window-table-row-{window}-{index}")
}

/// The width of a column: what the plugin said or the person chose, else a width for its kind; a text column without
/// one takes what is left.
fn width_of(column: &Column) -> Option<f32> {
    column.width.or(match column.kind {
        // Wide enough for a short title, such as `Done`.
        CellKind::Check | CellKind::Icon => Some(56.),
        CellKind::Number => Some(96.),
        CellKind::Text => None,
    })
}

fn sized(cell: El, column: &Column) -> El {
    match width_of(column) {
        Some(width) => cell.w(width).min_w(MIN_WIDTH),
        None => cell.grow(1.).min_w(MIN_WIDTH).shrink(),
    }
}

/// The table: the titles of the columns and the rows, or what says why there are none.
pub(super) fn table(s: &State, panel: &Panel, table: &Table, look: &Look) -> El {
    if let Some(reason) = table.error().filter(|_| !table.has_content()) {
        return message(reason.to_string(), look.color(error()), "alert");
    }
    if !table.has_content() {
        return message(
            t!("tool_windows.loading").into_owned(),
            look.muted(),
            "status",
        );
    }
    let window = panel.id().to_owned();
    let has_focus = s.shell.places.has_focus(panel.id());
    let keys_of = window.clone();
    let rows_of = window.clone();
    let rows = col()
        .key(format!("{}-list", rows_key(&window)))
        .role("grid")
        .label(panel.title.clone())
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            table.row_count(),
            look.measures().row,
            move |_: &State, index| Cow::Owned(table_row_key(&keys_of, index)),
            move |s: &State, index| table_row(s, &rows_of, index, has_focus),
        )
        // The keys are the places of the rows: the same for as many rows, whatever came for them.
        .virtual_rows_version(table.row_count());
    let scrolled = window.clone();
    let mut body = col()
        .key(rows_key(&window))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |s: &mut State, position: ScrollPos, _tx: &mut Tx| {
            if let Some(panel) = s.tool_windows.panels.get_mut(&scrolled) {
                panel.viewport = Some(position);
            }
        })
        .child(rows);
    if let Some(reason) = table.error() {
        body = body.child(message(reason.to_string(), look.color(error()), "alert"));
    }
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(header(&window, table, look))
        .child(scroll_bars::down(body, look))
}

fn error() -> webcyclone_core::api::themes::ColorRole {
    webcyclone_core::api::themes::ColorRole::Error
}

/// The titles of the columns: a click on a sortable one sorts the rows by it, its right border changes its width.
fn header(window: &str, table: &Table, look: &Look) -> El {
    let mut header = row()
        .key(format!("tool-window-table-header-{window}"))
        .role("row")
        .w_full()
        .h(look.measures().row)
        // The margin of the plate of a row, so that the titles are over their cells.
        .px(PLATE_MARGIN)
        .border_sides([0., 0., 1., 0.], look.border());
    for (index, column) in table.columns().iter().enumerate() {
        let (mark, description) = match table.sort() {
            Some(sort) if sort.by == *column.id && sort.descending => {
                ("▼", Some(t!("tool_windows.table.descending").into_owned()))
            }
            Some(sort) if sort.by == *column.id => {
                ("▲", Some(t!("tool_windows.table.ascending").into_owned()))
            }
            _ => ("", None),
        };
        let mut cell = row()
            .key(column_key(window, &column.id))
            .role("columnheader")
            .label(column.title.to_string())
            .h_full()
            .px(CELL_PADDING)
            .gap(4.)
            .center_y()
            .child(
                text(column.title.to_string())
                    .color(look.muted())
                    .truncate()
                    .shrink(),
            );
        if column.kind == CellKind::Number {
            cell = cell.justify_end();
        }
        if !mark.is_empty() {
            cell = cell.child(
                text(mark)
                    .font(TextStyle::new(TEXT_SIZE * 0.7, 400.))
                    .color(look.muted()),
            );
        }
        if let Some(description) = description {
            cell = cell.description(description);
        }
        if column.sortable {
            let window = window.to_owned();
            cell = cell
                .hover(look.hover())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    sort_by(s, &window, index, tx);
                });
        }
        let resized = window.to_owned();
        let handle = el()
            .key(format!("{}/resize", column_key(window, &column.id)))
            .absolute(0., 0.)
            .w(HANDLE_WIDTH)
            .h_full()
            .cursor(rune::Cursor::ResizeColumn)
            .on_drag(move |s: &mut State, drag: &mut Drag, _tx: &mut Tx| {
                resize(s, &resized, index, drag);
            });
        header = header.child(sized(cell, column).child(handle.self_end()));
    }
    header
}

/// A move of the drag of the right border of a column: the column is as wide as it was at the press and as far as the
/// pointer went.
fn resize(s: &mut State, window: &str, column: usize, drag: &mut Drag) {
    let Some(panel) = s.tool_windows.panels.get_mut(window) else {
        return;
    };
    let Content::Table(state) = &mut panel.content else {
        return;
    };
    let Some(declared) = state.table.columns().get(column) else {
        return;
    };
    if drag.phase == Phase::Down {
        // The width at the press, the one drawn for a column that takes what is left.
        drag.data = width_of(declared).unwrap_or(drag.w.max(MIN_WIDTH * 4.));
        return;
    }
    let width = (drag.data + drag.dx).max(MIN_WIDTH);
    state.table.set_width(column, width);
    panel.version = panel.version.wrapping_add(1);
}

/// A click on the title of a sortable column: the rows in the new order from the top.
fn sort_by(s: &mut State, window: &str, column: usize, tx: &mut Tx) {
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    let Some(panel) = tool_windows.panels.get_mut(window) else {
        return;
    };
    let Content::Table(state) = &mut panel.content else {
        return;
    };
    if state.table.sort_by(column) {
        tx.scroll_to_y(rows_key(window), 0.);
        panel.changed(&requester);
    }
}

/// A row of the table by its place: the cells of a row that came, an empty place for one that has not.
fn table_row(s: &State, window: &str, index: usize, has_focus: bool) -> El {
    let look = &s.look;
    let Some(Content::Table(state)) = s.tool_windows.panel(window).map(|panel| &panel.content)
    else {
        return el().h(look.measures().row);
    };
    let table = &state.table;
    let selected = table.selected() == Some(index as u32);
    let row_data = table.row(index as u32);
    let of = s.project.as_ref().zip(s.tool_windows.panel(window));
    let icon_of = |icon: &Icon| match of {
        Some((project, panel)) => {
            icons::of_plugin(&project.registry, panel.entry.plugin.as_str(), icon)
        }
        None => icon.clone().into(),
    };
    let mut plate = row()
        .w_full()
        .h_full()
        .min_w(0.)
        .center_y()
        .radius(PLATE_RADIUS);
    plate = match selected {
        true if has_focus => plate.fill(look.selected_row()),
        true => plate.fill(look.selected_row().alpha(WITHOUT_FOCUS)),
        false => plate.hover(look.hover()),
    };
    for (column, declared) in table.columns().iter().enumerate() {
        let cell = row_data.and_then(|row| row.cells.get(column));
        let place = (index, column);
        plate = plate.child(cell_of(window, declared, cell, place, &icon_of, look));
    }
    // What a screen reader says: the texts of the cells; a check box says itself.
    let label = row_data.map(|row| {
        let texts = row.cells.iter().filter_map(Cell::text);
        texts
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut row = row()
        .key(table_row_key(window, index))
        .role("row")
        .says_selected(selected)
        .w_full()
        .h(look.measures().row)
        .px(PLATE_MARGIN)
        .child(plate);
    if let Some(label) = label {
        row = row.label(label);
    }
    let pressed = window.to_owned();
    let menu = window.to_owned();
    row.on_press(move |s: &mut State, tx: &mut Tx| on_press(s, &pressed, index, tx))
        .on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
            select(s, &menu, index, tx);
            super::menu::open_of_table(s, &menu, (press.x, press.y), tx);
        })
}

/// A cell as its column says: a text, a number at the right, a check box, an icon with its meaning.
fn cell_of(
    window: &str,
    column: &Column,
    cell: Option<&Cell>,
    (index, column_index): (usize, usize),
    icon_of: &dyn Fn(&Icon) -> icons::Shown,
    look: &Look,
) -> El {
    let base = row().role("gridcell").h_full().px(CELL_PADDING).center_y();
    let base = sized(base, column);
    match cell {
        None | Some(Cell::Empty) => base,
        Some(Cell::Text(words)) => base.label(words.to_string()).child(
            text(words.to_string())
                .color(look.panel_text())
                .truncate()
                .shrink(),
        ),
        Some(Cell::Number(words)) => base
            .justify_end()
            .label(words.to_string())
            .child(text(words.to_string()).color(look.panel_text()).truncate()),
        Some(Cell::Check(checked)) => {
            let window = window.to_owned();
            base.child(
                check_box(*checked, look)
                    .key(format!(
                        "{}/check-{column_index}",
                        table_row_key(&window, index)
                    ))
                    .label(column.title.to_string())
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        on_check(s, &window, index, column_index, tx);
                    }),
            )
        }
        Some(Cell::Icon { icon, label }) => base
            .label(label.to_string())
            .help(label.to_string())
            .child(icon_of(icon).element(look.dark, ICON_SIZE, None)),
    }
}

/// A press on a row selects it and gives the focus to the window; the second press of a double click activates it.
fn on_press(s: &mut State, window: &str, index: usize, tx: &mut Tx) {
    select(s, window, index, tx);
    let tool_windows = &mut s.tool_windows;
    if tx.press_clicks() == 2
        && let Some(requester) = tool_windows.requester.clone()
        && let Some(panel) = tool_windows.panels.get_mut(window)
    {
        panel.confirm(&requester);
    }
}

/// The row is the selected one, and the window has the focus.
fn select(s: &mut State, window: &str, index: usize, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let tool_windows = &mut s.tool_windows;
    if let Some(requester) = tool_windows.requester.clone()
        && let Some(panel) = tool_windows.panels.get_mut(window)
    {
        panel.act_table(&requester, |table| table.select(index as u32));
    }
}

fn on_check(s: &mut State, window: &str, index: usize, column: usize, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    if let Some(panel) = tool_windows.panels.get_mut(window) {
        panel.act_table(&requester, |table| table.select(index as u32));
        panel.act_table(&requester, |table| table.toggle(index as u32, column));
    }
}

/// The rows the list shows now: the table asks for the pages around them. Returns whether it wants pages.
pub(super) fn show_rows_in_sight(
    state: &mut TableState,
    viewport: Option<ScrollPos>,
    row_height: f32,
) {
    let rows = state.table.row_count() as u32;
    let (top, count) = match viewport {
        Some(position) => (
            (position.offset[1] / row_height).max(0.).floor() as u32,
            (position.viewport[1] / row_height).ceil() as u32 + 1,
        ),
        None => (0, 20),
    };
    let top = top.min(rows);
    state.table.show(top..top.saturating_add(count).min(rows));
}

/// Every frame of a table that is shown: the pages around the rows in sight are asked for.
pub(super) fn follow_scroll(
    panel: &mut Panel,
    requester: &super::panel::Requester,
    row_height: f32,
) -> bool {
    if !panel.displayed {
        return false;
    }
    let viewport = panel.viewport;
    let Content::Table(state) = &mut panel.content else {
        return false;
    };
    show_rows_in_sight(state, viewport, row_height);
    if !state.table.has_requests() {
        return false;
    }
    panel.changed(requester);
    true
}
