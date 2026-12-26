//! The colors of the theme as Rune draws them (docs/decisions/0155): the roles of the contract (`themes`) and what
//! the islands of the main window take from them (docs/decisions/0142). The core and a plugin with views read the
//! same [`Look`], so a view of a plugin has the colors of the window around it.

use std::collections::BTreeMap;

use rune::Color;
use webcyclone_plugin_api::themes::{Appearance, Color as ThemeColor, ColorRole, Theme};

use crate::Measures;

/// The size of the text of the interface: a tool window and its title, the tabs, the palettes, the status bar
/// (UI-17, docs/decisions/0142).
pub const UI_TEXT_SIZE: f32 = 13.;

/// The standard family of the code, which the window carries, and its size (UI-15, docs/decisions/0141).
pub const CODE_FAMILY: &str = "JetBrains Mono NL";
pub const CODE_SIZE: f32 = 13.;
/// The height of its line until the window says the one of the settings.
const CODE_LINE: f32 = 22.;

/// The colors of one theme, or of the standard look without one, and the font of the code.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The id of the theme; empty for the standard look.
    pub id: String,
    pub dark: bool,
    /// The colors the theme lists. A role it does not list has the color of another role, or of the standard look of
    /// its appearance ([`Look::color`]).
    roles: BTreeMap<ColorRole, Color>,
    /// The font of the code, as the settings of the editor give it (UI-15): a view that shows code or a terminal draws
    /// with it. The monospaced slot of Rune (`El::mono`) has the family too.
    pub code_family: String,
    pub code_size: f32,
    /// The height of a line of the code in points, as the editors have it: the lines of a difference are as high.
    pub code_line: f32,
    /// Compact Mode (U14, docs/decisions/0188): the rows and the bars are lower.
    pub is_compact: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self::standard(false)
    }
}

impl Look {
    /// The look of a theme of the registry.
    pub fn of(theme: &Theme) -> Self {
        let roles = theme
            .colors
            .iter()
            .map(|color| (color.role, rune_color(color.color)));
        Self {
            id: theme.id.clone(),
            dark: theme.appearance == Appearance::Dark,
            roles: roles.collect(),
            code_family: CODE_FAMILY.into(),
            code_size: CODE_SIZE,
            code_line: CODE_LINE,
            is_compact: false,
        }
    }

    /// The standard look of an appearance: no theme lists a color.
    pub fn standard(dark: bool) -> Self {
        Self {
            id: String::new(),
            dark,
            roles: BTreeMap::new(),
            code_family: CODE_FAMILY.into(),
            code_size: CODE_SIZE,
            code_line: CODE_LINE,
            is_compact: false,
        }
    }

    pub fn measures(&self) -> &'static Measures {
        match self.is_compact {
            true => &Measures::COMPACT,
            false => &Measures::REGULAR,
        }
    }

    /// The color of a role: the theme's, else the one the contract names for the role (`vcs-*`, `terminal-*`), else
    /// the standard color of the appearance.
    pub fn color(&self, role: ColorRole) -> Color {
        if let Some(color) = self.roles.get(&role) {
            return *color;
        }
        match instead_of(role) {
            Some(other) => self.color(other),
            None => standard(role, self.dark),
        }
    }

    /// What the cards lie on, and the gaps between them: the color of the title bar (docs/decisions/0142).
    pub fn underlay(&self) -> Color {
        self.color(ColorRole::TitleBarBackground)
    }

    /// The card of a tool window.
    pub fn tool_card(&self) -> Color {
        self.color(ColorRole::PanelBackground)
    }

    /// The card of the editors.
    pub fn editor_card(&self) -> Color {
        self.color(ColorRole::Background)
    }

    pub fn text(&self) -> Color {
        self.color(ColorRole::Foreground)
    }

    pub fn muted(&self) -> Color {
        self.color(ColorRole::MutedForeground)
    }

    pub fn accent(&self) -> Color {
        self.color(ColorRole::Accent)
    }

    pub fn border(&self) -> Color {
        self.color(ColorRole::Border)
    }

    /// A line that is seen on this ground. The border of a dark theme is the color of its popups: a line on them, and the
    /// edge of them, have the border of a field.
    pub fn line_on(&self, ground: Color) -> Color {
        match self.border() == ground.alpha(1.) {
            true => self.field_border(),
            false => self.border(),
        }
    }

    pub fn hover(&self) -> Color {
        self.color(ColorRole::RowHoverBackground)
    }

    pub fn selected_row(&self) -> Color {
        self.color(ColorRole::RowSelectedBackground)
    }

    pub fn popup(&self) -> Color {
        self.color(ColorRole::PopupBackground)
    }

    /// The text of a tool window: its title and its rows.
    pub fn panel_text(&self) -> Color {
        self.color(ColorRole::PanelForeground)
    }

    /// The text of a popup, of its highlighted row too.
    pub fn popup_text(&self) -> Color {
        self.color(ColorRole::PopupForeground)
    }

    /// The ground of a field and of a button with a border (RS-12, docs/decisions/0173).
    pub fn field(&self) -> Color {
        match self.dark {
            true => self.field_border().alpha(0.3),
            false => self.editor_card(),
        }
    }

    /// The border of a field, of a button that has one and of a box without a mark.
    pub fn field_border(&self) -> Color {
        self.color(ColorRole::InputBorder)
    }

    /// The ground of a switch of a bar that is on. The theme has no role for it: it is the same in every theme of an appearance
    /// (docs/decisions/0173), a grey that is seen on the grounds of the bars.
    pub fn button_on(&self) -> Color {
        match self.dark {
            true => Color::srgba_u8(0x43, 0x45, 0x4a, 255),
            false => Color::srgba_u8(0xd4, 0xd4, 0xd4, 255),
        }
    }

    /// The ground under the pointer of a button that has none at rest.
    pub fn button_hover(&self) -> Color {
        match self.dark {
            true => self.selected_row().alpha(0.5),
            false => self.selected_row(),
        }
    }

    /// What is written or drawn on the accent: the text of the main button, the mark of a check box (RS-12).
    pub fn on_accent(&self) -> Color {
        self.color(ColorRole::AccentForeground)
    }
}

/// The role whose color a role has when a theme does not list it, as the contract says.
fn instead_of(role: ColorRole) -> Option<ColorRole> {
    use ColorRole::*;
    Some(match role {
        VcsAdded => Success,
        VcsModified | VcsRenamed => Info,
        VcsDeleted => MutedForeground,
        VcsUntracked | VcsConflicted => Error,
        VcsIgnored => Warning,
        TerminalForeground => Foreground,
        TerminalBackground => Background,
        TerminalCursor => Caret,
        TerminalSelection => Selection,
        PanelForeground | PopupForeground | TabActiveForeground => Foreground,
        FocusBorder | Link | Caret => Accent,
        InputBorder | Scrollbar => Border,
        StatusBarBackground => TitleBarBackground,
        TabBarBackground => PanelBackground,
        TabActiveBackground | RowSelectedBackground => Selection,
        Graph1 => Info,
        Graph2 => Success,
        Graph3 => Warning,
        Graph4 => Error,
        _ => return None,
    })
}

/// The standard look without a theme: neutral grays and a blue accent.
fn standard(role: ColorRole, dark: bool) -> Color {
    use ColorRole::*;
    let (light, dark_color) = match role {
        Background => (0xfafafa, 0x1e1f22),
        Foreground => (0x1f2023, 0xc9cbd0),
        MutedForeground => (0x5f636b, 0x9a9ea6),
        Border => (0xd6d8dc, 0x393b40),
        Accent => (0x2f6fdf, 0x3871e1),
        AccentForeground => (0xffffff, 0xffffff),
        Selection => (0xcfdcf7, 0x2a4371),
        PanelBackground => (0xf1f2f4, 0x1b1c1f),
        TitleBarBackground => (0xe6e8eb, 0x26282c),
        RowHoverBackground => (0xe3e5e9, 0x2a2b2e),
        PopupBackground => (0xffffff, 0x2b2d30),
        MutedBackground => (0xeceef1, 0x2b2d30),
        Error => (0xc4314b, 0xf57e84),
        Warning => (0x9a6700, 0xd59637),
        Success => (0x2b7a3d, 0x6db083),
        Info => (0x2f6fdf, 0x71a1fe),
        AnsiBlack | AnsiBrightBlack => (0x1f2023, 0x55585e),
        AnsiWhite | AnsiBrightWhite => (0xd6d8dc, 0xdfe1e5),
        AnsiRed | AnsiBrightRed => (0xc4314b, 0xf57e84),
        AnsiGreen | AnsiBrightGreen => (0x2b7a3d, 0x6db083),
        AnsiYellow | AnsiBrightYellow => (0x9a6700, 0xd59637),
        AnsiBlue | AnsiBrightBlue => (0x2f6fdf, 0x71a1fe),
        AnsiMagenta | AnsiBrightMagenta => (0x8a3fb0, 0xc77dbb),
        AnsiCyan | AnsiBrightCyan => (0x0f7a80, 0x2aacb8),
        _ => (0x5f636b, 0x9a9ea6),
    };
    Color::srgb(if dark { dark_color } else { light })
}

/// A color of the contract as Rune has it.
pub fn rune_color(color: ThemeColor) -> Color {
    Color::srgba_u8(color.red, color.green, color.blue, color.alpha)
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::themes::{Color as ContractColor, ThemeColor};

    use super::*;

    fn theme(appearance: Appearance, colors: &[(ColorRole, u8)]) -> Theme {
        let colors = colors.iter().map(|&(role, value)| ThemeColor {
            role,
            color: ContractColor {
                red: value,
                green: value,
                blue: value,
                alpha: 255,
            },
        });
        Theme {
            id: "sample.theme".into(),
            name_key: "theme".into(),
            appearance,
            colors: colors.collect(),
        }
    }

    /// RS-12: a field and a button have the grounds of `main`: in a dark theme a field is a veil of its border and a button
    /// under the pointer half as bright as the selected row; in a light one a field is as the editors, a button as the
    /// selected row.
    #[test]
    fn rs12_the_grounds_of_a_field_and_of_a_button() {
        let colors = [
            (ColorRole::InputBorder, 40),
            (ColorRole::Background, 50),
            (ColorRole::RowSelectedBackground, 60),
        ];
        let gray = |value: u8| Color::srgba_u8(value, value, value, 255);
        let dark = Look::of(&theme(Appearance::Dark, &colors));
        assert_eq!(dark.field(), gray(40).alpha(0.3));
        assert_eq!(dark.button_hover(), gray(60).alpha(0.5));
        let light = Look::of(&theme(Appearance::Light, &colors));
        assert_eq!((light.field(), light.button_hover()), (gray(50), gray(60)));
        assert_eq!(light.field_border(), gray(40));
    }

    /// RS-12: the lines of a menu are seen in a theme whose border is the ground of its popups, and are the border in
    /// every other one.
    #[test]
    fn rs12_a_line_is_seen_on_its_ground() {
        let gray = |value: u8| Color::srgba_u8(value, value, value, 255);
        let colors = [
            (ColorRole::Border, 38),
            (ColorRole::PopupBackground, 38),
            (ColorRole::InputBorder, 64),
        ];
        let look = Look::of(&theme(Appearance::Dark, &colors));
        assert_eq!(look.line_on(look.popup()), gray(64));
        assert_eq!(look.line_on(look.popup().alpha(0.4)), gray(64));
        assert_eq!(look.line_on(gray(30)), gray(38));
    }

    /// RU-3: the islands take the colors of the roles of the theme, and a role the theme does not list has the color
    /// of the role the contract names for it.
    #[test]
    fn ru3_the_islands_have_the_colors_of_the_roles_of_the_theme() {
        let look = Look::of(&theme(
            Appearance::Dark,
            &[
                (ColorRole::TitleBarBackground, 10),
                (ColorRole::PanelBackground, 20),
                (ColorRole::Background, 30),
                (ColorRole::Success, 40),
            ],
        ));
        assert!(look.dark);
        assert_eq!(look.underlay(), Color::srgba_u8(10, 10, 10, 255));
        assert_eq!(look.tool_card(), Color::srgba_u8(20, 20, 20, 255));
        assert_eq!(look.editor_card(), Color::srgba_u8(30, 30, 30, 255));
        assert_eq!(
            look.color(ColorRole::VcsAdded),
            Color::srgba_u8(40, 40, 40, 255)
        );
        // Neither the role nor the one it falls back to: the standard color of the appearance.
        assert_eq!(look.accent(), Look::standard(true).accent());
        assert_ne!(look.accent(), Look::standard(false).accent());
    }
}
