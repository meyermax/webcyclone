//! The measures of the interface that Compact Mode makes smaller (UI-14, UI-16, UI-17, U14, docs/decisions/0142, 0188),
//! all in one place. The window and the views of plugins take them from the look ([`crate::Look::measures`]).

/// In points of Rune.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    /// The height of a row of a tree, a list or a table, and of the titles of the columns of a table.
    pub row: f32,
    /// How much further right a node of a tree one level deeper is.
    pub indent: f32,
    /// The title of a tool window, and the bar of the tabs of the editors.
    pub title: f32,
    /// A button of the title of a tool window.
    pub title_button: f32,
    /// From the edges of a tab of the editors to what it shows.
    pub tab_padding: f32,
    pub status_bar: f32,
    /// The columns of buttons at the edges of the window: their width, a button, its icon, between the buttons.
    pub stripe: f32,
    pub stripe_button: f32,
    pub stripe_icon: f32,
    pub stripe_gap: f32,
    /// Between two cards of the window: each card draws half of it around itself.
    pub gap: f32,
}

impl Measures {
    pub const REGULAR: Self = Self {
        row: 24.,
        indent: 18.,
        title: 32.,
        title_button: 22.,
        tab_padding: 12.,
        status_bar: 24.,
        stripe: 40.,
        stripe_button: 32.,
        stripe_icon: 20.,
        stripe_gap: 4.,
        gap: 6.,
    };

    pub const COMPACT: Self = Self {
        row: 20.,
        indent: 16.,
        title: 26.,
        title_button: 20.,
        tab_padding: 8.,
        status_bar: 20.,
        stripe: 32.,
        stripe_button: 26.,
        stripe_icon: 16.,
        stripe_gap: 2.,
        gap: 4.,
    };

    /// The band a card has on every side.
    pub fn margin(&self) -> f32 {
        self.gap / 2.
    }
}
