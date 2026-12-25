//! The margin before the text (E36, ED-84, ED-85, ED-91, docs/decisions/0180): how the lines are numbered, which marks stand
//! beside them, and the menu of the right button that changes both.

use rune::{PointerPress, Tx};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{languages::LineMarkKind, values::Value},
};

use super::{
    breadcrumbs::{self, BREADCRUMBS},
    menu::{self, Act, Item, Line, Menu, Place},
    settings::{self, choice, is_on},
    sticky::STICKY_LINES,
    vision::VISION,
    wraps,
};
use crate::{editor::blame, settings_window::pages::Page, window::State};

/// How the lines are numbered.
pub const LINE_NUMBERS: &str = "editor.line-numbers";
pub const ABSOLUTE: &str = "absolute";
pub const RELATIVE: &str = "relative";
pub const HYBRID: &str = "hybrid";
pub const HIDDEN: &str = "hidden";

pub const INDENT_GUIDES: &str = "editor.indent-guides";

/// The settings of the kinds of the marks of inheritance; `editor.inheritance-marks` turns them all.
pub const IMPLEMENTED: &str = "editor.gutter-implemented";
pub const IMPLEMENTS: &str = "editor.gutter-implements";
pub const OVERRIDDEN: &str = "editor.gutter-overridden";
pub const OVERRIDES: &str = "editor.gutter-overrides";

pub const TOGGLE_LINE_NUMBERS: &str = "editor.toggle-line-numbers";
pub const TOGGLE_INDENT_GUIDES: &str = "editor.toggle-indent-guides";
pub const CONFIGURE_ICONS: &str = "editor.configure-gutter-icons";

/// The page of the settings window where a person configures the marks.
const ICONS_IN_THE_SETTINGS: Page = Page::Own("gutter-icons");

/// The number a line has before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Numbers {
    /// Its place in the text, from one.
    #[default]
    Absolute,
    /// How far it is from the line of the caret.
    Relative,
    /// The same, the line of the caret with its place in the text.
    Hybrid,
    Hidden,
}

impl Numbers {
    pub fn of(settings: &SettingsStore) -> Self {
        match choice(settings, LINE_NUMBERS).as_str() {
            RELATIVE => Self::Relative,
            HYBRID => Self::Hybrid,
            HIDDEN => Self::Hidden,
            _ => Self::Absolute,
        }
    }

    /// What stands before the line `line` while the caret is on the line `caret`, both from zero.
    pub fn before(self, line: usize, caret: usize) -> String {
        let number = match self {
            Self::Hidden => return String::new(),
            Self::Absolute => line + 1,
            Self::Hybrid if line == caret => line + 1,
            Self::Relative | Self::Hybrid => line.abs_diff(caret),
        };
        number.to_string()
    }
}

/// Whether the person wants the marks of a kind.
pub(super) fn has_marks_of(settings: &SettingsStore, kind: LineMarkKind) -> bool {
    let key = match kind {
        LineMarkKind::Implemented => IMPLEMENTED,
        LineMarkKind::Implements => IMPLEMENTS,
        LineMarkKind::Overridden => OVERRIDDEN,
        LineMarkKind::Overrides => OVERRIDES,
    };
    is_on(settings, key)
}

/// The value the setting of the numbers gets when a person shows or hides them.
fn toggled(settings: &SettingsStore) -> Value {
    let next = match Numbers::of(settings) {
        Numbers::Hidden => ABSOLUTE,
        _ => HIDDEN,
    };
    Value::Text(next.to_owned())
}

/// Does a command of the margin; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    let Some(settings) = s.editor.link.as_ref().map(|link| link.settings.clone()) else {
        return false;
    };
    match command {
        TOGGLE_LINE_NUMBERS => settings::set(s, LINE_NUMBERS, toggled(&settings)),
        TOGGLE_INDENT_GUIDES => settings::toggle(s, INDENT_GUIDES),
        CONFIGURE_ICONS => crate::settings_window::open_at(s, ICONS_IN_THE_SETTINGS, tx),
        _ => return false,
    }
    true
}

/// The lines of the menu.
fn lines(s: &State) -> Vec<Line> {
    let Some(settings) = s.editor.link.as_ref().map(|link| &link.settings) else {
        return Vec::new();
    };
    let numbers = |title: String, value: &str| menu::choice(s, title, LINE_NUMBERS, value);
    let front = s.editor.front();
    let is_wrapped = front.is_some_and(|tab| tab.parts.code_view.wraps.is_on());
    let annotate = blame::item(front);
    let mut lines = annotate.map_or_else(Vec::new, |item| vec![Line::Item(item), Line::Separator]);
    lines.extend([
        menu::command(
            t!("editor.code_view.commands.configure_gutter_icons").into_owned(),
            CONFIGURE_ICONS,
        ),
        Line::Separator,
        Line::Item(Item {
            title: t!("editor.code_view.commands.toggle_soft_wrap").into_owned(),
            is_checked: is_wrapped,
            act: Act::Command(wraps::TOGGLE),
        }),
        menu::command(
            t!("editor.code_view.commands.configure_soft_wrap").into_owned(),
            wraps::CONFIGURE,
        ),
        Line::Separator,
        Line::Title(t!("editor.code_view.margin.appearance").into_owned()),
        Line::Item(Item {
            title: t!("editor.code_view.commands.toggle_line_numbers").into_owned(),
            is_checked: Numbers::of(settings) != Numbers::Hidden,
            act: Act::Set(LINE_NUMBERS, toggled(settings)),
        }),
        menu::switch(
            s,
            t!("editor.code_view.commands.toggle_indent_guides").into_owned(),
            INDENT_GUIDES,
        ),
        menu::switch(
            s,
            t!("editor.code_view.commands.toggle_sticky_lines").into_owned(),
            STICKY_LINES,
        ),
        Line::Item(Item {
            title: t!("editor.code_view.commands.toggle_breadcrumbs").into_owned(),
            is_checked: choice(settings, BREADCRUMBS) != breadcrumbs::HIDDEN,
            act: Act::Set(
                BREADCRUMBS,
                Value::Text(breadcrumbs::toggled(settings).to_owned()),
            ),
        }),
        menu::switch(
            s,
            t!("editor.code_view.commands.toggle_code_vision").into_owned(),
            VISION,
        ),
        Line::Separator,
        Line::Title(t!("editor.code_view.margin.line_numbers").into_owned()),
        numbers(
            t!("editor.code_view.choices.absolute").into_owned(),
            ABSOLUTE,
        ),
        numbers(
            t!("editor.code_view.choices.relative").into_owned(),
            RELATIVE,
        ),
        numbers(t!("editor.code_view.choices.hybrid").into_owned(), HYBRID),
    ]);
    lines
}

/// The right button over the margin; `line`: over the number of a line, which has its breakpoint first (R8).
pub(crate) fn open_menu(s: &mut State, at: PointerPress, line: Option<usize>) {
    let mut lines = lines(s);
    if let Some(line) = line.filter(|_| !lines.is_empty()) {
        lines.splice(0..0, crate::editor::debugger::margin::lines(s, line));
    }
    if !lines.is_empty() {
        s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E36, ED-85: the number of a line in each of the ways to number them.
    #[test]
    fn e36_ed85_the_number_before_a_line() {
        let shown = |numbers: Numbers| [2, 5, 7].map(|line| numbers.before(line, 5));
        assert_eq!(shown(Numbers::Absolute), ["3", "6", "8"]);
        assert_eq!(shown(Numbers::Relative), ["3", "0", "2"]);
        assert_eq!(shown(Numbers::Hybrid), ["3", "6", "2"]);
        assert_eq!(shown(Numbers::Hidden), [""; 3]);
    }
}
