//! The column of the tool windows beside the files of Recent Files (NV-89, N38, docs/decisions/0185), each with its keys:
//! Left and Right go from one column to the other, the query is for both.

use rune::{El, TextStyle, Tx, col, el, row, text};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{Palette, Row, Target};
use crate::{
    icons,
    surface::{self, LIST_PADDING, ROW_HEIGHT, ROW_PADDING},
    window::State,
};

/// The list of the windows.
pub const SIDE_ID: &str = "palette-side";
pub(super) const WIDTH: f32 = 220.;
const ICON: f32 = 16.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// The key of the element of a window in the column.
pub fn row_key(index: usize) -> String {
    format!("palette-side-row-{index}")
}

/// The windows, and the highlighted one while the highlight is in their column.
#[derive(Default)]
pub struct Side {
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
}

impl Side {
    /// The windows for a query that changed: the highlight is among the files, if there are any.
    pub(super) fn put(&mut self, rows: Vec<Row>, has_files: bool, fresh: bool) {
        self.rows = rows;
        let last = self.rows.len().checked_sub(1);
        self.selected = match (has_files, fresh) {
            (false, _) => last.map(|last| self.selected.unwrap_or(0).min(last)),
            (true, true) => None,
            (true, false) => self.selected.and_then(|at| Some(at.min(last?))),
        };
    }
}

/// Left and Right: the highlight goes to the other column, to the row beside it.
pub(super) fn cross(palette: &mut Palette, to_windows: bool, tx: &mut Tx) {
    match (to_windows, palette.side.selected) {
        (true, None) if !palette.side.rows.is_empty() => {
            let last = palette.side.rows.len() - 1;
            let at = palette.selected.unwrap_or(0).min(last);
            palette.side.selected = Some(at);
            tx.scroll_into_view(row_key(at));
        }
        (false, Some(at)) if !palette.rows.is_empty() => {
            let at = at.min(palette.rows.len() - 1);
            palette.side.selected = None;
            palette.selected = Some(at);
            tx.scroll_into_view(super::view::row_key(at));
        }
        _ => {}
    }
}

/// Moves the highlight in the column of the windows, around the ends for one row. Whether it is there.
pub(super) fn step(side: &mut Side, by: isize, tx: &mut Tx) -> bool {
    let Some(at) = side.selected else {
        return false;
    };
    let count = side.rows.len() as isize;
    if count > 0 {
        let next = match by.abs() {
            1 => (at as isize + by).rem_euclid(count),
            _ => (at as isize + by).clamp(0, count - 1),
        };
        side.selected = Some(next as usize);
        tx.scroll_into_view(row_key(next as usize));
    }
    true
}

/// Shows a window with the focus in it and closes the palette.
pub(super) fn choose(s: &mut State, index: usize, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.as_ref() else {
        return;
    };
    let row = palette.side.rows.get(index);
    if let Some(target @ Target::ToolWindow(_)) = row.map(|row| row.target.clone()) {
        super::open_target(s, &target, tx);
    }
}

/// The column.
pub(super) fn view(side: &Side, title: String, height: f32, look: &Look) -> El {
    let rows = side.rows.iter().enumerate().map(|(index, found)| {
        let on = side.selected == Some(index);
        let icon = match &found.decor.icon {
            Some(icon) => icons::element(icon, look.dark, ICON).a11y_hidden(),
            None => el().w(ICON),
        };
        let name = text(found.label.as_str())
            .truncate()
            .shrink()
            .font(TEXT)
            .color(look.popup_text());
        let keys = found.keys.as_ref();
        let keys = keys.map(|keys| surface::key_plates(keys, look));
        row()
            .key(row_key(index))
            .role("option")
            .label(found.label.clone())
            .says_selected(on)
            .h(ROW_HEIGHT)
            .px(ROW_PADDING)
            .gap(8.)
            .center_y()
            .radius(surface::ROW_RADIUS)
            .fill(surface::row_ground(on, look))
            .on_press(move |s: &mut State, tx: &mut Tx| choose(s, index, tx))
            .child(icon)
            .child(name)
            .child(el().grow(1.))
            .children(keys)
    });
    col()
        .key(SIDE_ID)
        .role("listbox")
        .label(title)
        .w(WIDTH)
        .h(height)
        .padding(LIST_PADDING)
        .border_sides([0., 1., 0., 0.], look.border())
        .scroll(rune::ScrollSpec::default())
        .children(rows)
}
