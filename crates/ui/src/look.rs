//! The sizes of the window (UI-14, UI-16, UI-17, docs/decisions/0138, 0142): the numbers are the ones of
//! `crates/ui/src/look.rs` and `crates/view_api/src/elements.rs` of `main`, in points of Rune. The stations take them
//! from here; a number of a station alone stays in its module.
//!
//! The ones that Compact Mode makes smaller are [`Measures`] of the look (U14, docs/decisions/0188): what draws reads
//! `look.measures()`, and the constants here are the ones without it.

use webcyclone_view_api::Measures;

const REGULAR: Measures = Measures::REGULAR;

/// The height of a row of a tree, a list or a table, and of the titles of the columns of a table (UI-17).
pub const ROW_HEIGHT: f32 = REGULAR.row;
/// The size of the icon of a row.
pub const ICON_SIZE: f32 = 16.;
/// The place of the arrow of a node of a tree.
pub const CHEVRON_PLACE: f32 = 16.;
pub const CHEVRON_SIZE: f32 = 14.;
/// How much further right a node of a tree one level deeper is.
pub const INDENT: f32 = REGULAR.indent;
/// Between an edge of the window and the plate of a row; the radius of the plate; between the plate and what the row
/// shows; between the icon of a row and its label.
pub const PLATE_MARGIN: f32 = 6.;
pub const PLATE_RADIUS: f32 = 6.;
pub const PADDING: f32 = 8.;
pub const ICON_GAP: f32 = 6.;
/// How much of the color of a selected row a selected row of a window without the focus has.
pub const WITHOUT_FOCUS: f32 = 0.6;
/// A button of the title of a tool window (UI-14, docs/decisions/0143).
pub const TITLE_BUTTON: f32 = REGULAR.title_button;

/// The title bar of the window, drawn by the window with the controls of the system over it.
pub const TITLE_BAR_HEIGHT: f32 = 32.;
/// The bar of the editor tabs.
pub const TAB_BAR_HEIGHT: f32 = REGULAR.title;
/// The status bar.
pub const STATUS_BAR_HEIGHT: f32 = REGULAR.status_bar;

/// The columns of buttons at the edges of the window (UI-19): their width, a button, its icon, between the buttons.
pub const STRIPE_WIDTH: f32 = REGULAR.stripe;
pub const STRIPE_BUTTON: f32 = REGULAR.stripe_button;
pub const STRIPE_ICON: f32 = REGULAR.stripe_icon;
pub const STRIPE_GAP: f32 = REGULAR.stripe_gap;

/// Between two cards of the window (UI-16, docs/decisions/0142): each card draws half of it around itself.
pub const ISLAND_GAP: f32 = REGULAR.gap;
/// The band each card has on every side, of the color of the underlay: half the gap.
pub const ISLAND_MARGIN: f32 = REGULAR.gap / 2.;
/// The radius of the corners of a card: Rune clips the card to it (`clip_rounded`), no squares cover the corners.
pub const ISLAND_RADIUS: f32 = 10.;
/// Before the first tab of the editors: the rounded corner of their card would cut it.
pub const EDITOR_TABS_INSET: f32 = 8.;

/// A tab of the editors: from its edges to what it shows, between the icon and the name, the icon, the button that closes
/// it.
pub const TAB_PADDING: f32 = REGULAR.tab_padding;
pub const TAB_GAP: f32 = 4.;
pub const TAB_ICON: f32 = 14.;
pub const TAB_CLOSE: f32 = 20.;

/// The width of the places at the left and the right, and the height of the place at the bottom, before the person
/// changes them (`crate::shell::places` keeps what the person chooses): the sizes of `main`, with the band of half the
/// gap on each side of the card, so the card of a side place is 274 wide.
pub const SIDE_PLACE_WIDTH: f32 = 280.;
pub const BOTTOM_PLACE_HEIGHT: f32 = 200.;

/// The mark in the edge of a place under the pointer, and while it is dragged: its thickness, its length and how much of
/// the muted color it has.
pub const EDGE_MARK: f32 = 3.;
pub const EDGE_MARK_HOVERED: (f32, f32) = (20., 0.35);
pub const EDGE_MARK_DRAGGED: (f32, f32) = (44., 0.9);

/// The thin line between the buttons of the built-in plugins and of third-party ones on a stripe (UI-19).
pub const STRIPE_SEPARATOR: f32 = 1.;
