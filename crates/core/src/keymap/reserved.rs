//! Keys that something else than the keymap takes (UI-1): the system, or typing in a text field.
//!
//! A binding of such keys is not an error: the user may want it, and a binding in a tree does not stop
//! anybody typing. The keymap says that it clashes, the settings window shows it.

use std::sync::OnceLock;

use super::{Binding, keys::Keys};
use crate::{
    api::keymap::Platform,
    condition::{Condition, ContextKeys, can_hold},
};

/// What takes the keys of a binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reserved {
    /// The operating system, its window manager or the convention of the platform. The application may
    /// never see the keys.
    System(SystemShortcut),
    /// The keys type or delete text, and the binding works where text is typed: in an editor or in the
    /// field of a palette.
    Typing,
}

/// A shortcut of a platform that an application should leave alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SystemShortcut {
    /// macOS: hide the application.
    HideApplication,
    /// macOS: hide the other applications.
    HideOthers,
    /// macOS: minimize the window.
    Minimize,
    /// Switch to another application.
    SwitchApplication,
    /// Switch to another window of the application.
    SwitchWindow,
    /// macOS: search the computer.
    Spotlight,
    /// Switch the keyboard layout or the input method.
    InputSource,
    /// macOS: the emoji and symbols.
    CharacterViewer,
    /// Take a picture of the screen.
    Screenshot,
    /// macOS: the list of applications to force to quit.
    ForceQuit,
    /// Lock the screen.
    LockScreen,
    /// Show the windows, the desktops or the overview.
    Overview,
    /// Switch to another desktop or workspace.
    SwitchDesktop,
    /// Windows and Linux: close the window.
    CloseWindow,
    /// Windows and Linux: the menu of the window.
    WindowMenu,
    /// Windows: the screen with Lock, Task Manager and Sign out; Linux: log out.
    SecureAttention,
    /// Windows: the Task Manager.
    TaskManager,
    /// Windows: the Start menu.
    StartMenu,
    /// Linux: run a command.
    RunCommand,
    /// Linux: open a terminal.
    Terminal,
    /// Linux: switch to a virtual console.
    VirtualConsole,
    /// Windows and Linux: the Windows key (Super) belongs to the system.
    SystemKey,
}

const MACOS: &[Platform] = &[Platform::Macos];
const WINDOWS: &[Platform] = &[Platform::Windows];
const LINUX: &[Platform] = &[Platform::Linux];
const WINDOWS_LINUX: &[Platform] = &[Platform::Windows, Platform::Linux];

/// The shortcuts of the platforms as they are by default. Shift with a key that is not a letter is written
/// both ways: macOS reports the character (`cmd-#`), a user may write `cmd-shift-3`.
const SYSTEM: &[(&[Platform], &str, SystemShortcut)] = {
    use SystemShortcut::*;
    &[
        (MACOS, "cmd-h", HideApplication),
        (MACOS, "cmd-alt-h", HideOthers),
        (MACOS, "cmd-m", Minimize),
        (MACOS, "cmd-alt-m", Minimize),
        (MACOS, "cmd-tab", SwitchApplication),
        (MACOS, "cmd-shift-tab", SwitchApplication),
        (MACOS, "cmd-`", SwitchWindow),
        (MACOS, "cmd-~", SwitchWindow),
        (MACOS, "cmd-shift-`", SwitchWindow),
        (MACOS, "cmd-space", Spotlight),
        (MACOS, "cmd-alt-space", Spotlight),
        (MACOS, "ctrl-space", InputSource),
        (MACOS, "ctrl-alt-space", InputSource),
        (MACOS, "ctrl-cmd-space", CharacterViewer),
        (MACOS, "cmd-#", Screenshot),
        (MACOS, "cmd-$", Screenshot),
        (MACOS, "cmd-%", Screenshot),
        (MACOS, "cmd-shift-3", Screenshot),
        (MACOS, "cmd-shift-4", Screenshot),
        (MACOS, "cmd-shift-5", Screenshot),
        (MACOS, "ctrl-cmd-#", Screenshot),
        (MACOS, "ctrl-cmd-$", Screenshot),
        (MACOS, "ctrl-cmd-shift-3", Screenshot),
        (MACOS, "ctrl-cmd-shift-4", Screenshot),
        (MACOS, "cmd-alt-escape", ForceQuit),
        (MACOS, "ctrl-cmd-q", LockScreen),
        (MACOS, "ctrl-up", Overview),
        (MACOS, "ctrl-down", Overview),
        (MACOS, "ctrl-left", SwitchDesktop),
        (MACOS, "ctrl-right", SwitchDesktop),
        (WINDOWS_LINUX, "alt-tab", SwitchWindow),
        (WINDOWS_LINUX, "alt-shift-tab", SwitchWindow),
        (WINDOWS_LINUX, "alt-f4", CloseWindow),
        (WINDOWS_LINUX, "alt-space", WindowMenu),
        (WINDOWS_LINUX, "ctrl-alt-delete", SecureAttention),
        (WINDOWS, "ctrl-shift-escape", TaskManager),
        (WINDOWS, "ctrl-escape", StartMenu),
        (WINDOWS, "alt-escape", SwitchWindow),
        (LINUX, "alt-f2", RunCommand),
        (LINUX, "ctrl-alt-t", Terminal),
        (LINUX, "ctrl-alt-l", LockScreen),
        (LINUX, "ctrl-alt-left", SwitchDesktop),
        (LINUX, "ctrl-alt-right", SwitchDesktop),
        (LINUX, "ctrl-alt-up", SwitchDesktop),
        (LINUX, "ctrl-alt-down", SwitchDesktop),
        (LINUX, "ctrl-alt-f1", VirtualConsole),
        (LINUX, "ctrl-alt-f2", VirtualConsole),
        (LINUX, "ctrl-alt-f3", VirtualConsole),
        (LINUX, "ctrl-alt-f4", VirtualConsole),
        (LINUX, "ctrl-alt-f5", VirtualConsole),
        (LINUX, "ctrl-alt-f6", VirtualConsole),
        (LINUX, "ctrl-alt-f7", VirtualConsole),
    ]
};

/// The keys that change text where they are typed, besides the characters.
const EDITING_KEYS: [&str; 5] = ["space", "enter", "tab", "backspace", "delete"];

/// The context keys of the places where text is typed (`keymap.wit`): an editor tab in the main window.
/// The field of a palette has no context keys at all.
const MAIN_WINDOW: &str = "main-window";
const EDITOR: &str = "editor";
const TOOL_WINDOW: &str = "tool-window";
const TOOL_WINDOW_CONTENT: &str = "tool-window-content";

/// The system shortcuts of a platform, parsed.
pub fn system_shortcuts(platform: Platform) -> Vec<(Keys, SystemShortcut)> {
    static PARSED: OnceLock<Vec<(&'static [Platform], Keys, SystemShortcut)>> = OnceLock::new();
    let parsed = PARSED.get_or_init(|| {
        let shortcuts = SYSTEM.iter();
        shortcuts
            .map(|(platforms, keys, shortcut)| {
                let keys = Keys::parse(keys).expect("the list of the platforms is correct");
                (*platforms, keys, *shortcut)
            })
            .collect()
    });
    let here = parsed
        .iter()
        .filter(|(platforms, ..)| platforms.contains(&platform));
    here.map(|(_, keys, shortcut)| (keys.clone(), *shortcut))
        .collect()
}

/// What takes the keys of a binding on a platform besides the keymap.
pub(super) fn reserved(binding: &Binding, platform: Platform) -> Vec<Reserved> {
    let mut reserved = Vec::new();
    for keystroke in binding.keys.keystrokes() {
        // The system takes the keys wherever they are in a chord.
        let system = system_shortcuts(platform).into_iter();
        let mut system = system.filter(|(keys, _)| keys.keystrokes() == [keystroke.clone()]);
        if let Some((_, shortcut)) = system.next()
            && !reserved.contains(&Reserved::System(shortcut))
        {
            reserved.push(Reserved::System(shortcut));
        }
        let is_system_key = keystroke.modifiers.cmd && platform != Platform::Macos;
        if is_system_key && !reserved.contains(&Reserved::System(SystemShortcut::SystemKey)) {
            reserved.push(Reserved::System(SystemShortcut::SystemKey));
        }
    }
    if types_text(&binding.keys, platform) && works_where_text_is_typed(binding.when.as_ref()) {
        reserved.push(Reserved::Typing);
    }
    reserved
}

/// Whether the first keystroke types or deletes text. Option with a character types one on macOS. Ctrl
/// with Alt is AltGr of some layouts on Windows and Linux; that depends on the layout and is not counted.
pub(crate) fn types_text(keys: &Keys, platform: Platform) -> bool {
    if keys.doubled_modifier().is_some() {
        return false;
    }
    let first = &keys.keystrokes()[0];
    let modifiers = first.modifiers;
    let is_alt_typing = !modifiers.alt || platform == Platform::Macos;
    let mut characters = first.key.chars();
    let is_character = characters.next().is_some() && characters.next().is_none();
    !modifiers.ctrl
        && !modifiers.cmd
        && !modifiers.function
        && is_alt_typing
        && (is_character || EDITING_KEYS.contains(&first.key.as_str()))
}

/// Whether the binding works in the field of a palette, where no context key is set, or in an editor tab.
fn works_where_text_is_typed(when: Option<&Condition>) -> bool {
    let Some(when) = when else {
        return true;
    };
    if when.holds(&ContextKeys::default()) {
        return true;
    }
    let key = |name: &str| Condition::Key(name.to_owned());
    let not = |name: &str| Condition::Not(Box::new(key(name)));
    let in_editor = Condition::All(vec![
        when.clone(),
        key(MAIN_WINDOW),
        key(EDITOR),
        not(TOOL_WINDOW),
        not(TOOL_WINDOW_CONTENT),
    ]);
    can_hold(&in_editor)
}

/// The names of the context keys that the check of typing relies on, for the test that compares them with
/// the interface.
pub fn typing_context_keys() -> [&'static str; 4] {
    [MAIN_WINDOW, EDITOR, TOOL_WINDOW, TOOL_WINDOW_CONTENT]
}
