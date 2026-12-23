//! The list of rows of a tab of the window Commit: the changes and the entries of the shelf are drawn alike, as the trees
//! of the core are (UI-14, UI-27, docs/decisions/0138, 0153, 0163) — a plate in the margins of the window, the arrow of
//! what expands, a flag, an icon, a name that gives way after the muted words beside it.

use std::{borrow::Cow, cell::Cell, hash::Hash, rc::Rc};

use rune::{
    Color, El, GrowthSpec, KeyEvent, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text,
};
use webcyclone_plugin_api::icons::Icon;
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE};

use super::super::parts::Given;

/// The sizes of a row, the ones of the trees of the core (`crates/ui/src/look.rs`).
pub(super) const ROW: f32 = 24.;
const INDENT: f32 = 18.;
const PLATE_MARGIN: f32 = 6.;
const PLATE_RADIUS: f32 = 6.;
const PADDING: f32 = 8.;
const ICON_GAP: f32 = 6.;
const CHEVRON_PLACE: f32 = 16.;
/// How much of the color of the selected row it has while the focus is elsewhere.
const WITHOUT_FOCUS: f32 = 0.6;

/// How much more of its width the muted text gives up than the name before it: in a narrow window the name is cut only
/// when nothing is left of what is beside it.
const DETAIL_GIVES_WAY: f32 = 10_000.;

/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE: usize = 10;

/// Where a row comes in the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Go {
    /// In sight, by the least move.
    Nearest(usize),
    Center(usize),
}

/// Where a list is scrolled to, as Rune said last, and whether the focus is in it.
#[derive(Default)]
pub(super) struct Place {
    offset: Cell<f32>,
    viewport: Cell<f32>,
    focused: Cell<bool>,
    go: Cell<Option<Go>>,
}

impl Place {
    /// Brings a row into sight in the next frame.
    pub(super) fn show(&self, row: usize) {
        self.go.set(Some(Go::Nearest(row)));
    }

    /// Brings a row to the middle in the next frame.
    pub(super) fn center(&self, row: usize) {
        self.go.set(Some(Go::Center(row)));
    }

    pub(super) fn set_focused(&self, focused: bool) {
        self.focused.set(focused);
    }

    pub(super) fn is_focused(&self) -> bool {
        self.focused.get()
    }

    /// How many rows Page Up and Page Down go: the ones in sight but one.
    pub(super) fn page(&self) -> isize {
        let in_sight = match self.viewport.get() {
            height if height > 0. => (height / ROW) as usize,
            _ => PAGE,
        };
        in_sight.saturating_sub(1).max(1) as isize
    }

    /// Scrolls the list `key` to what [`Place::show`] and [`Place::center`] asked for, once the list was laid out.
    pub(super) fn settle(&self, key: &str, tx: &mut Tx) {
        let height = self.viewport.get();
        if height <= 0. {
            return;
        }
        let Some(go) = self.go.take() else {
            return;
        };
        let offset = self.offset.get();
        let y = match go {
            Go::Nearest(row) => {
                let top = row as f32 * ROW;
                match top {
                    top if top < offset => top,
                    top if top + ROW > offset + height => top + ROW - height,
                    _ => return,
                }
            }
            Go::Center(row) => row as f32 * ROW - (height - ROW) / 2.,
        };
        tx.scroll_to_y(key, y.max(0.));
    }
}

/// What a list is made of.
pub(super) struct List<'a> {
    pub(super) key: &'static str,
    pub(super) label: String,
    /// What the conditions of the keys of its rows ask for (`crate::keys`).
    pub(super) context: &'static str,
    pub(super) count: usize,
    pub(super) place: &'a Rc<Place>,
}

impl List<'_> {
    /// The list: the rows in sight only are built, `version` says when what they show changed.
    pub(super) fn draw(
        self,
        keys: impl Fn(usize) -> String + 'static,
        build: impl Fn(usize, bool) -> El + 'static,
        version: impl Hash,
        on_key: impl Fn(&KeyEvent, &mut Tx) -> bool + 'static,
    ) -> El {
        let focused = self.place.focused.get();
        let rows = col()
            .key(format!("{}-rows", self.key))
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows_erased(
                self.count,
                ROW,
                move |_, index| Cow::Owned(keys(index)),
                move |_, index| build(index, focused),
            )
            .virtual_rows_version((focused, version));
        let (scrolled, focus) = (self.place.clone(), self.place.clone());
        col()
            .key(self.key)
            .role("tree")
            .label(self.label)
            .focusable(true)
            .no_focus_ring()
            .key_context(self.context)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .on_scroll_offset(move |at| {
                scrolled.offset.set(at.offset[1]);
                scrolled.viewport.set(at.viewport[1]);
            })
            .on_focus_within_change_any(move |inside, _tx: &mut Tx| focus.set_focused(inside))
            .on_key_any(on_key)
            .child(rows)
    }
}

/// A key made of an id: `/` in a key of Rune is a path.
pub(super) fn escaped(prefix: &str, id: &str) -> String {
    format!("{prefix}:{}", id.replace('%', "%25").replace('/', "%2F"))
}

/// The arrow of a row that expands.
pub(super) struct Arrow {
    pub(super) key: String,
    pub(super) expanded: bool,
    pub(super) press: TxHandler,
}

/// A row as it is drawn.
pub(super) struct Row {
    /// What a reader of the screen hears.
    pub(super) spoken: String,
    pub(super) description: Option<String>,
    /// How deep it is under the top level, which is 0.
    pub(super) depth: usize,
    pub(super) arrow: Option<Arrow>,
    pub(super) flag: Option<El>,
    pub(super) icon: Option<Icon>,
    pub(super) label: String,
    pub(super) color: Color,
    /// The name of a section.
    pub(super) strong: bool,
    /// Muted, after the label.
    pub(super) detail: Option<String>,
    /// Muted, at the right.
    pub(super) time: Option<String>,
    pub(super) selected: bool,
}

impl Row {
    /// The row; the one who draws it adds what a press does.
    pub(super) fn draw(self, given: &Given, look: &Look, focused: bool) -> El {
        let mut arrow = row().size(CHEVRON_PLACE, ROW).center_y();
        let expanded = self.arrow.as_ref().map(|arrow| arrow.expanded);
        if let Some(Arrow {
            key,
            expanded,
            press,
        }) = self.arrow
        {
            let picture = match expanded {
                true => Glyph::Expanded,
                false => Glyph::Collapsed,
            };
            arrow = arrow
                .key(key)
                .child(given.glyph(picture, look, Some(look.muted())).a11y_hidden())
                .keyboard_focus_only()
                .tab_index(-1)
                .on_press(press);
        }
        let weight = if self.strong { 600. } else { 400. };
        let label = text(self.label)
            .font(TextStyle::new(UI_TEXT_SIZE, weight))
            .color(self.color)
            .truncate()
            .min_w(0.)
            .shrink();
        let mut plate = row()
            .w_full()
            .h_full()
            .min_w(0.)
            .center_y()
            .radius(PLATE_RADIUS)
            .pl(PADDING + INDENT * self.depth as f32)
            .pr(PADDING)
            .child(arrow)
            .children(self.flag);
        if let Some(icon) = &self.icon {
            let icon = given.icon(icon, look, None).a11y_hidden();
            plate = plate.child(row().pl(ICON_GAP).child(icon));
        }
        plate = plate.child(el().w(ICON_GAP)).child(label);
        if let Some(detail) = self.detail {
            let detail = text(detail)
                .color(look.muted())
                .truncate()
                .min_w(0.)
                .shrink_by(DETAIL_GIVES_WAY);
            plate = plate.child(el().w(PADDING)).child(detail);
        }
        plate = plate.child(el().grow(1.));
        if let Some(time) = self.time {
            plate = plate.child(text(time).color(look.muted()).pl(PADDING).nowrap());
        }
        plate = match (self.selected, focused) {
            (true, true) => plate.fill(look.selected_row()),
            (true, false) => plate.fill(look.selected_row().alpha(WITHOUT_FOCUS)),
            _ => plate.hover(look.hover()),
        };
        let mut item = row()
            .role("treeitem")
            .label(self.spoken)
            .level(self.depth as u32 + 1)
            .says_selected(self.selected)
            .w_full()
            .h(ROW)
            .px(PLATE_MARGIN)
            .child(plate);
        if let Some(description) = self.description {
            item = item.description(description);
        }
        if let Some(expanded) = expanded {
            item = item.expanded(expanded);
        }
        item
    }
}
