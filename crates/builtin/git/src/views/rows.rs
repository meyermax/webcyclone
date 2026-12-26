//! The lists of rows of the windows of the plugin, drawn as the trees of the core are (UI-14, docs/decisions/0138,
//! 0163, 0167): the changes and the shelf of the window Commit (UI-27), the branches and the files of a commit of the
//! window Git (UI-24, UI-26) — a plate in the margins of the window, the arrow of what expands, a flag, an icon, a name
//! that gives way after the muted words beside it. The files of a commit are lines instead, as in the reference of the
//! log: lower, over the whole width ([`Form`]).

use std::{borrow::Cow, cell::Cell, hash::Hash, ops::Range, rc::Rc};

use rune::{
    Color, El, GrowthSpec, KeyEvent, ScrollSpec, Span, TextStyle, Tx, TxHandler, col, el, row, text,
};
use webcyclone_plugin_api::{icons::Icon, themes::ColorRole};
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE};

use super::parts::{Given, PICTURE, row_height};

/// The height of a row of the trees of the core (`crates/ui/src/look.rs`), and the room at the ends of a row.
pub(super) const ROW: f32 = 24.;
pub(super) const PADDING: f32 = 8.;

/// The sizes of the rows of a list.
pub(super) struct Form {
    pub(super) height: f32,
    /// The room around the ground of a row, and its corners. Without both it is a line over the whole width, whose
    /// ground stays as it is when the focus goes elsewhere.
    pub(super) margin: f32,
    pub(super) radius: f32,
    pub(super) padding: f32,
    pub(super) indent: f32,
    /// The place of the arrow, and the pictures.
    pub(super) arrow: f32,
    pub(super) picture: f32,
    pub(super) gap: f32,
}

/// The plates of the trees of the core.
pub(super) const PLATE: Form = Form {
    height: ROW,
    margin: 6.,
    radius: 6.,
    padding: PADDING,
    indent: 18.,
    arrow: PICTURE,
    picture: PICTURE,
    gap: 6.,
};
/// How much of the color of the selected row it has while the focus is elsewhere.
const WITHOUT_FOCUS: f32 = 0.6;

/// How much of the color of a warning is under what a search found.
const FOUND: f32 = 0.35;

/// How much more of its width the muted text gives up than the name before it: in a narrow window the name is cut only
/// when nothing is left of what is beside it.
const DETAIL_GIVES_WAY: f32 = 10_000.;

/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE: usize = 10;

/// Where a list goes in the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    /// The row in sight, by the least move.
    Nearest(usize),
    /// The row in the middle.
    Center(usize),
    /// So many points from the start of the list.
    Offset(f32),
}

/// Where a list is scrolled to, as Rune said last, and whether the focus is in it.
pub(super) struct Place {
    /// The height of a row, and the one in Compact Mode when that is on (U14).
    own: f32,
    row: Cell<f32>,
    offset: Cell<f32>,
    viewport: Cell<f32>,
    focused: Cell<bool>,
    go: Cell<Option<Go>>,
}

impl Default for Place {
    fn default() -> Self {
        Self::of_rows(ROW)
    }
}

impl Place {
    /// The place of a list whose rows are so high.
    pub(super) fn of_rows(row: f32) -> Self {
        Self {
            own: row,
            row: Cell::new(row),
            offset: Cell::default(),
            viewport: Cell::default(),
            focused: Cell::default(),
            go: Cell::default(),
        }
    }

    /// The height of a row in this look.
    fn fit(&self, look: &Look) -> f32 {
        self.row.set(row_height(look, self.own));
        self.row.get()
    }

    /// Brings a row into sight in the next frame.
    pub(super) fn show(&self, row: usize) {
        self.go.set(Some(Go::Nearest(row)));
    }

    /// Brings a row to the middle in the next frame.
    pub(super) fn center(&self, row: usize) {
        self.go.set(Some(Go::Center(row)));
    }

    /// Brings a row to the top in the next frame, so much of it above the top ([`Place::top`]): what was read again
    /// keeps its place so.
    pub(super) fn scroll_to(&self, row: usize, within: f32) {
        let offset = row as f32 * self.row.get() + within;
        self.offset.set(offset);
        self.go.set(Some(Go::Offset(offset)));
    }

    /// The list is drawn again after it was not: Rune scrolls it to its start, it goes back where it was.
    pub(super) fn come_back(&self) {
        if self.go.get().is_none() {
            self.go.set(Some(Go::Offset(self.offset.get())));
        }
    }

    /// The row at the top of the list and how much of it is above the top.
    pub(super) fn top(&self) -> (usize, f32) {
        let offset = self.offset.get().max(0.);
        let row = (offset / self.row.get()).floor();
        (row as usize, offset - row * self.row.get())
    }

    pub(super) fn set_focused(&self, focused: bool) {
        self.focused.set(focused);
    }

    pub(super) fn is_focused(&self) -> bool {
        self.focused.get()
    }

    /// Where the list is scrolled to and the height of what is in sight.
    pub(super) fn sight(&self) -> (f32, f32) {
        (self.offset.get(), self.viewport.get())
    }

    /// How many rows Page Up and Page Down go: the ones in sight but one.
    pub(super) fn page(&self) -> isize {
        let in_sight = match self.viewport.get() {
            height if height > 0. => (height / self.row.get()) as usize,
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
        let (offset, high) = (self.offset.get(), self.row.get());
        let y = match go {
            Go::Nearest(row) => {
                let top = row as f32 * high;
                match top {
                    top if top < offset => top,
                    top if top + high > offset + height => top + high - height,
                    _ => return,
                }
            }
            Go::Center(row) => row as f32 * high - (height - high) / 2.,
            Go::Offset(offset) => offset,
        };
        tx.scroll_to_y(key, y.max(0.));
    }
}

/// What a list is made of.
pub(super) struct List<'a> {
    pub(super) key: &'static str,
    /// `tree`, or `list` of rows that are not under each other.
    pub(super) role: &'static str,
    pub(super) label: String,
    /// What the conditions of the keys of its rows ask for (`crate::keys`).
    pub(super) contexts: Vec<&'static str>,
    pub(super) place: &'a Rc<Place>,
    pub(super) look: &'a Look,
}

impl List<'_> {
    /// The list: of its `count` rows the ones in sight only are built, `version` says when what they show changed.
    pub(super) fn draw(
        self,
        count: usize,
        keys: impl Fn(usize) -> String + 'static,
        build: impl Fn(usize, bool) -> El + 'static,
        version: impl Hash,
        on_key: impl Fn(&KeyEvent, &mut Tx) -> bool + 'static,
    ) -> El {
        let focused = self.place.focused.get();
        let height = self.place.fit(self.look);
        let rows = col()
            .key(format!("{}-rows", self.key))
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows_erased(
                count,
                height,
                move |_, index| Cow::Owned(keys(index)),
                move |_, index| build(index, focused),
            )
            .virtual_rows_version((focused, height.to_bits(), version));
        self.around(rows, on_key)
    }

    /// The list around its rows, or around the words in their place: what scrolls, has the focus and hears the keys.
    pub(super) fn around(
        self,
        content: El,
        on_key: impl Fn(&KeyEvent, &mut Tx) -> bool + 'static,
    ) -> El {
        let (scrolled, focus) = (self.place.clone(), self.place.clone());
        let mut list = col()
            .key(self.key)
            .role(self.role)
            .label(self.label)
            .focusable(true)
            .no_focus_ring();
        for context in self.contexts {
            list = list.key_context(context);
        }
        list.w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .on_scroll_offset(move |at| {
                scrolled.offset.set(at.offset[1]);
                scrolled.viewport.set(at.viewport[1]);
            })
            .on_focus_within_change_any(move |inside, _tx: &mut Tx| focus.set_focused(inside))
            .on_key_any(on_key)
            .child(content)
    }
}

/// A key made of an id: `/` in a key of Rune is a path.
pub(super) fn escaped(prefix: &str, id: &str) -> String {
    format!("{prefix}:{}", id.replace('%', "%25").replace('/', "%2F"))
}

/// The plate of a row: of the selected one, paler while the focus is elsewhere, or of the one under the pointer.
fn ground(plate: El, selected: bool, focused: bool, look: &Look) -> El {
    match (selected, focused) {
        (true, true) => plate.fill(look.selected_row()),
        (true, false) => plate.fill(look.selected_row().alpha(WITHOUT_FOCUS)),
        _ => plate.hover(look.hover()),
    }
}

/// The arrow of a row that expands.
pub(super) struct Arrow {
    pub(super) key: String,
    pub(super) expanded: bool,
    pub(super) press: TxHandler,
}

/// A row as it is drawn.
pub(super) struct Row {
    pub(super) form: &'static Form,
    /// What a reader of the screen hears.
    pub(super) spoken: String,
    pub(super) description: Option<String>,
    /// How deep it is under the top level, which is 0.
    pub(super) depth: usize,
    pub(super) arrow: Option<Arrow>,
    pub(super) flag: Option<El>,
    pub(super) icon: Option<Icon>,
    /// The color of an icon of one color; its own without it.
    pub(super) tint: Option<Color>,
    pub(super) label: String,
    /// What a search found in the label, in bytes.
    pub(super) found: Vec<Range<usize>>,
    pub(super) color: Color,
    /// The name of a section.
    pub(super) strong: bool,
    /// Muted, after the label, and never cut: a few signs.
    pub(super) counts: Option<String>,
    /// Muted, after the label.
    pub(super) detail: Option<String>,
    /// Muted, at the right.
    pub(super) time: Option<String>,
    /// What can be done about the row, at the right.
    pub(super) act: Option<El>,
    pub(super) selected: bool,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            form: &PLATE,
            spoken: String::new(),
            description: None,
            depth: 0,
            arrow: None,
            flag: None,
            icon: None,
            tint: None,
            label: String::new(),
            found: Vec::new(),
            color: Color::TRANSPARENT,
            strong: false,
            counts: None,
            detail: None,
            time: None,
            act: None,
            selected: false,
        }
    }
}

impl Row {
    /// The row; the one who draws it adds what a press does.
    pub(super) fn draw(self, given: &Given, look: &Look, focused: bool) -> El {
        let form = self.form;
        let height = row_height(look, form.height);
        let indent = form.indent.min(look.measures().indent);
        let mut arrow = row().size(form.arrow, height).shrink_by(0.).center_y();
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
                .child(
                    given
                        .glyph_of(picture, form.picture, look, Some(look.muted()))
                        .a11y_hidden(),
                )
                .keyboard_focus_only()
                .tab_index(-1)
                .on_press(press);
        }
        let weight = if self.strong { 600. } else { 400. };
        let mut label = text(self.label)
            .font(TextStyle::new(UI_TEXT_SIZE, weight))
            .color(self.color)
            .truncate()
            .min_w(0.)
            .shrink();
        if !self.found.is_empty() {
            let ground = look.color(ColorRole::Warning).alpha(FOUND);
            let found = self.found.iter();
            let found = found.map(|range| Span::new(range.start, range.end).bg(ground, 0.));
            label = label.spans(found.collect::<Vec<_>>());
        }
        let mut plate = row()
            .w_full()
            .h_full()
            .min_w(0.)
            .center_y()
            .radius(form.radius)
            .pl(form.padding + indent * self.depth as f32)
            .pr(PADDING)
            .child(arrow)
            .children(self.flag);
        if let Some(icon) = &self.icon {
            let icon = given.icon_of(icon, form.picture, look, self.tint);
            plate = plate.child(row().pl(form.gap).child(icon.a11y_hidden()));
        }
        plate = plate.child(el().w(form.gap)).child(label);
        if let Some(counts) = self.counts {
            let counts = text(counts).color(look.muted()).nowrap().shrink_by(0.);
            plate = plate.child(el().w(PADDING).shrink_by(0.)).child(counts);
        }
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
        plate = plate.children(self.act);
        plate = match form.margin > 0. {
            true => ground(plate, self.selected, focused, look),
            false if self.selected => plate.fill(look.selected_row()),
            false => plate,
        };
        let mut item = row()
            .role("treeitem")
            .label(self.spoken)
            .level(self.depth as u32 + 1)
            .says_selected(self.selected)
            .w_full()
            .h(height)
            .px(form.margin)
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
