//! How big the rows of the tool windows and the columns of buttons at the edges of the main window are, and the
//! colors of the plate of a row (UI-14, docs/decisions/0138): one size for every window the core draws — trees,
//! lists, tables — and no setting of density. The numbers are here only; the windows, the tests and the pictures
//! take them from here.
//!
//! A selected row and the row under the pointer are a plate with rounded corners across the window, with a margin
//! on each side. The colors are the theme's: a selected row of the window with the focus has the color of a
//! selected row, of a window without it that color muted; the row under the pointer has the color of a row under
//! the pointer.
//!
//! The numbers of a row of a tree are in `webcyclone_view_api::elements`, so that a view of a plugin draws its trees as
//! the core does (UI-24, docs/decisions/0149); the names here are the core's.

use gpui_kit::{App, Hsla, Pixels, component::ActiveTheme as _, px};

/// The height of a row of a tree, a list or a table, and of the titles of the columns of a table: the reference's
/// `Tree.rowHeight` with its font of 13 (UI-17, docs/decisions/0142). One height for every row: a long list draws
/// only the rows in sight (`uniform_list`).
pub const ROW_HEIGHT: Pixels = webcyclone_view_api::elements::ROW_HEIGHT;

/// The size of the text of the interface: a tool window and its title, the tabs, the palettes, the status bar
/// (UI-17).
pub const TEXT_SIZE: Pixels = webcyclone_view_api::theme::UI_TEXT_SIZE;

/// The size of the icon of a row and of the mark of a busy node.
pub const ICON_SIZE: Pixels = webcyclone_view_api::elements::ICON_SIZE;

/// A button of the title of a tool window: a square of the reference's smallest button of a toolbar
/// (`ActionToolbar.DEFAULT_MINIMUM_BUTTON_SIZE`), with an icon of [`ICON_SIZE`] in its middle — the size the pictures
/// of the reference are drawn for (UI-14, UI-18, docs/decisions/0143).
pub const TITLE_BUTTON: Pixels = px(22.);

/// The place of the arrow of a node of a tree: also the room before the label of a node without one.
pub const CHEVRON_PLACE: Pixels = webcyclone_view_api::elements::CHEVRON_PLACE;

/// The size of the arrow in its place.
pub const CHEVRON_SIZE: Pixels = webcyclone_view_api::elements::CHEVRON_SIZE;

/// How much further right a node of a tree one level deeper is.
pub const INDENT: Pixels = webcyclone_view_api::elements::INDENT;

/// Between an edge of the window and the plate of a row.
pub const PLATE_MARGIN: Pixels = webcyclone_view_api::elements::PLATE_MARGIN;

/// The radius of the corners of the plate.
pub const PLATE_RADIUS: Pixels = webcyclone_view_api::elements::PLATE_RADIUS;

/// Between an edge of the plate and what the row shows.
pub const PADDING: Pixels = webcyclone_view_api::elements::PADDING;

/// Between the icon of a row and its label.
pub const ICON_GAP: Pixels = webcyclone_view_api::elements::ICON_GAP;

/// How much of the color of a selected row a selected row of a window without the focus has, over the background
/// of the window.
pub const WITHOUT_FOCUS: f32 = webcyclone_view_api::elements::WITHOUT_FOCUS;

/// Between the last character of the line of the caret and the annotation written after it (UI-22, docs/decisions/0146):
/// about three characters of the code font of 13.
pub const INLINE_ANNOTATION_GAP: Pixels = px(24.);

/// A part of the annotation after the line of the caret (UI-22, docs/decisions/0146): each has a color of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnnotationPart {
    /// Who changed the line last.
    Author,
    /// The date and the time of the change.
    Time,
    /// The first line of the message of the change.
    Summary,
    /// What the form of the text has between them: the comma, the dot.
    Separator,
}

/// The color of a part of the annotation after the line of the caret: a color the theme has already, of a role or of
/// the code — the contract of themes has no role for it (docs/decisions/0146, "Продолжение"). The nearest to the look
/// of the reference in the dark theme: the author lilac, the time muted pink, the message green, the comma and the
/// dot muted gray. Each part stands out from the background of the editor at least as much as the comments of the
/// code (`ui22_the_parts_of_the_text_have_their_colors`).
pub fn annotation_color(part: AnnotationPart, cx: &App) -> Hsla {
    use webcyclone_core::api::themes::ColorRole;
    let theme = cx.theme();
    let roles = crate::ThemeRoles::global(cx);
    let role = |role: ColorRole| crate::role_color(role, theme, &roles);
    let code = |name: &str| {
        let style = theme.highlight_theme.style.syntax.style(name);
        style.and_then(|style| style.color)
    };
    let muted = role(ColorRole::MutedForeground);
    match part {
        AnnotationPart::Author => role(ColorRole::Graph4),
        AnnotationPart::Time => code("property").unwrap_or(muted),
        AnnotationPart::Summary => code("string").unwrap_or(muted),
        AnnotationPart::Separator => muted,
    }
}

/// The width of a column of buttons at an edge of the main window.
pub const STRIPE_WIDTH: Pixels = px(40.);

/// A button of the column: a square with rounded corners.
pub const STRIPE_BUTTON: Pixels = px(32.);

/// The icon in a button of the column.
pub const STRIPE_ICON: Pixels = px(20.);

/// Between two buttons of the column, and between the buttons and the ends of the column.
pub const STRIPE_GAP: Pixels = px(4.);

/// Between two cards of the main window — the places of the tool windows and the editor area (UI-16,
/// docs/decisions/0142). The reference's `Island.borderWidth`: each card draws half of it around itself.
pub const ISLAND_GAP: Pixels = px(6.);

/// The band each card has on every side, of the color of the underlay: half the gap. It is also what is between a
/// card and the columns of buttons, the title bar and the status bar, as in the reference.
pub const ISLAND_MARGIN: Pixels = px(3.);

/// The radius of the corners of a card: the reference's `Island.arc` is 20, a diameter.
pub const ISLAND_RADIUS: Pixels = px(10.);

/// Before the first tab of the editors: the rounded corner of their card would cut it. 8 px leave a tab less than a
/// quarter of a pixel of the corner.
pub const EDITOR_TABS_INSET: Pixels = px(8.);

/// Element id of the band of a card.
pub const ISLAND_ID: &str = "island";

/// Element ids of the squares that round the corners of a card: top left, top right, bottom left, bottom right.
pub const ISLAND_CORNER_IDS: [&str; 4] = [
    "island-corner-top-left",
    "island-corner-top-right",
    "island-corner-bottom-left",
    "island-corner-bottom-right",
];

/// Element id of a card in its band.
pub const ISLAND_CARD_ID: &str = "island-card";

/// The color the cards lie on, and of the gaps between them: the one of the title bar, which the reference gives
/// its window behind the cards too (`MainWindow.background`, `MainToolbar.background`). The columns of buttons lie on
/// it.
pub fn underlay(cx: &App) -> Hsla {
    cx.theme().title_bar
}

/// The background of the card of a place: the one of the tool windows.
pub fn tool_window_card(cx: &App) -> Hsla {
    cx.theme().sidebar
}

/// The thin line between the buttons of the built-in plugins and the ones of third-party plugins in a group of a
/// column (UI-19).
pub const STRIPE_SEPARATOR: Pixels = px(1.);

/// The color of that line: the one of the borders of the theme.
pub fn stripe_separator(cx: &App) -> Hsla {
    cx.theme().border
}

/// How a row is drawn: its plate, if it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowLook {
    /// Selected, the focus in its window.
    Selected,
    /// Selected, the focus elsewhere.
    SelectedWithoutFocus,
    /// Not selected: a plate only under the pointer.
    Plain,
}

impl RowLook {
    /// Of a row that is selected or not, in a window with the focus or without.
    pub fn of(selected: bool, window_has_focus: bool) -> Self {
        match (selected, window_has_focus) {
            (false, _) => Self::Plain,
            (true, true) => Self::Selected,
            (true, false) => Self::SelectedWithoutFocus,
        }
    }

    /// The color of the plate; none for a row that is not selected.
    pub fn background(self, cx: &App) -> Option<Hsla> {
        let selected = cx.theme().list_active;
        match self {
            Self::Selected => Some(selected),
            Self::SelectedWithoutFocus => Some(selected.opacity(WITHOUT_FOCUS)),
            Self::Plain => None,
        }
    }
}

/// The color of the plate of the row under the pointer: the theme's row under the pointer.
pub fn hovered_row(cx: &App) -> Hsla {
    cx.theme().list_hover
}

/// The background of the button at an edge of a window that is shown while the focus is elsewhere: the color of a
/// selected row, which the theme makes stand out on the column.
pub fn shown_button(cx: &App) -> Hsla {
    cx.theme().list_active
}

/// A tab of the content of a tool window in its title (UI-25, docs/decisions/0150): as high as a button of the title,
/// the label between paddings of its own, the corners of a plate.
pub const CONTENT_TAB_HEIGHT: Pixels = TITLE_BUTTON;
pub const CONTENT_TAB_PADDING: Pixels = px(8.);
pub const CONTENT_TAB_GAP: Pixels = px(2.);
/// From the name of the window to its first tab, besides the gap between the parts of the title.
pub const CONTENT_TABS_MARGIN: Pixels = px(4.);

/// How a tab of the content of a tool window is drawn: the one shown has the plate of a selected row, with the color of
/// the text of the window; the others have no plate, muted text, and the plate of the row under the pointer when it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentTabLook {
    Shown,
    Other,
}

impl ContentTabLook {
    pub fn of(shown: bool) -> Self {
        match shown {
            true => Self::Shown,
            false => Self::Other,
        }
    }

    /// The plate: the one of a selected row, as the button of a window that is shown at the edge (`shown_button`).
    pub fn background(self, cx: &App) -> Option<Hsla> {
        match self {
            Self::Shown => Some(shown_button(cx)),
            Self::Other => None,
        }
    }

    /// The color of the label.
    pub fn foreground(self, cx: &App) -> Hsla {
        match self {
            Self::Shown => cx.theme().sidebar_foreground,
            Self::Other => cx.theme().muted_foreground,
        }
    }
}

/// The window Find in Files (UI-21, docs/decisions/0145): its width and height when the main window has room for
/// them; a smaller main window makes it smaller, the preview first.
pub const FIND_IN_FILES_WIDTH: Pixels = px(960.);
pub const FIND_IN_FILES_HEIGHT: Pixels = px(720.);

/// The rows of lines found that the list of Find in Files has room for; the preview has the rest of the height.
pub const FIND_IN_FILES_ROWS: usize = 9;

/// The height of the top row of Find in Files (the title, the counter and the mask of files), of the row of the
/// scopes, of the title of the preview and of the bottom row.
pub const FIND_IN_FILES_BAR: Pixels = px(36.);

/// The width of the field of the mask of files and of the field of the directory.
pub const FIND_IN_FILES_FIELD: Pixels = px(200.);

/// The widest the name of the file and the number of the line on the right of a row may be: the line has the rest.
pub const FIND_IN_FILES_PLACE: Pixels = px(240.);
