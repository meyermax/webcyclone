//! What the person chose for the tool windows as a whole (U54, UI-31…UI-35, docs/decisions/0188): the names under the
//! buttons at the edges and whether the buttons are there, which side the corners of the window belong to, whether the two
//! windows of a side stand beside one another, and whether each window has a size of its own. They are settings of the
//! person; Hide Side and Hide Bottom are commands beside Hide All Tool Windows.

use webcyclone_core::{
    SettingsStore,
    api::{
        commands::Command,
        manifest::Contribution,
        settings::Setting,
        tool_windows::Dock,
        values::{Value, ValueKind},
    },
};

use super::MoveFocus;
use crate::{editor::code_view::settings, window::State};

pub const NAMES: &str = "ui.tool-window-names";
pub const BARS: &str = "ui.tool-window-bars";
pub const WIDESCREEN: &str = "ui.widescreen-tool-windows";
pub const BESIDE_LEFT: &str = "ui.side-by-side-left";
pub const BESIDE_RIGHT: &str = "ui.side-by-side-right";
pub const OWN_SIZES: &str = "ui.size-of-each-tool-window";

pub const TOGGLE_NAMES: &str = "ui.toggle-tool-window-names";
pub const TOGGLE_BARS: &str = "ui.toggle-tool-window-bars";
pub const HIDE_SIDES: &str = "ui.hide-side-tool-windows";
pub const HIDE_BOTTOM: &str = "ui.hide-bottom-tool-windows";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// The name of a window is under the icon of its button (UI-33).
    pub has_names: bool,
    /// The columns of buttons are there (UI-34).
    pub has_bars: bool,
    /// The sides are as high as the room, and the bottom is between them (UI-32).
    pub is_widescreen: bool,
    /// The two windows of the side stand beside one another (UI-32).
    pub is_beside_left: bool,
    pub is_beside_right: bool,
    /// Each window has a size of its own, not its place (UI-31).
    pub has_own_sizes: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            has_names: false,
            has_bars: true,
            is_widescreen: false,
            is_beside_left: false,
            is_beside_right: false,
            has_own_sizes: false,
        }
    }
}

impl Options {
    pub(super) fn of(settings: &SettingsStore) -> Self {
        let is_on = |key| settings::is_on(settings, key);
        Self {
            has_names: is_on(NAMES),
            has_bars: is_on(BARS),
            is_widescreen: is_on(WIDESCREEN),
            is_beside_left: is_on(BESIDE_LEFT),
            is_beside_right: is_on(BESIDE_RIGHT),
            has_own_sizes: is_on(OWN_SIZES),
        }
    }
}

/// The settings and the commands, for the plugin `ui`.
pub(crate) fn contributions() -> impl Iterator<Item = Contribution> {
    let settings = [
        (NAMES, false, "settings.tool_window_names"),
        (BARS, true, "settings.tool_window_bars"),
        (WIDESCREEN, false, "settings.widescreen_tool_windows"),
        (BESIDE_LEFT, false, "settings.side_by_side_left"),
        (BESIDE_RIGHT, false, "settings.side_by_side_right"),
        (OWN_SIZES, false, "settings.size_of_each_tool_window"),
    ];
    let commands = [
        (TOGGLE_NAMES, "commands.toggle_tool_window_names"),
        (TOGGLE_BARS, "commands.toggle_tool_window_bars"),
        (HIDE_SIDES, "commands.hide_side_tool_windows"),
        (HIDE_BOTTOM, "commands.hide_bottom_tool_windows"),
    ];
    let settings = settings.into_iter().map(|(key, default, description)| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    let commands = commands.into_iter().map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    });
    settings.chain(commands)
}

/// Whether the window does the command here.
pub fn is_command(command: &str) -> bool {
    [TOGGLE_NAMES, TOGGLE_BARS, HIDE_SIDES, HIDE_BOTTOM].contains(&command)
}

/// Runs a command of this module; the answer says where the focus goes.
pub(super) fn run(s: &mut State, command: &str) -> Option<MoveFocus> {
    match command {
        TOGGLE_NAMES => toggle_names(s),
        TOGGLE_BARS => {
            let has_bars = s.shell.places.options.has_bars;
            settings::set(s, BARS, Value::Boolean(!has_bars));
        }
        HIDE_SIDES => return s.shell.places.hide_sides(&[Dock::Left, Dock::Right]),
        HIDE_BOTTOM => return s.shell.places.hide_sides(&[Dock::Bottom]),
        _ => {}
    }
    None
}

pub(super) fn toggle_names(s: &mut State) {
    let has_names = s.shell.places.options.has_names;
    settings::set(s, NAMES, Value::Boolean(!has_names));
}
