//! What a view asks of the core.

use gpui_kit::{App, SharedString, Window};
use webcyclone_plugin_api::texts::Message;

/// What a view asks of the core in the main thread. The core gives each view one, for the plugin of the
/// view and the window of its project; the factory gets it and keeps it as long as the view needs it.
///
/// Everything else the view has from its plugin: its state and the services of the core (`Host`), which
/// the factory captured. A service of the core may be called from the main thread too, it returns at once;
/// `native-views.open` opens another tab, `tool-windows.toggle` hides the window.
pub trait ViewHost {
    /// A text of the plugin in the language of the interface (QA-4): the string resources of its manifest,
    /// in English where the language has none, the key itself where English has none either.
    fn text(&self, key: &str) -> SharedString;

    /// A message of the plugin in the language of the interface, with its arguments in place.
    fn message(&self, message: &Message) -> SharedString;

    /// Runs a command of the registry as the user does, by keys or from Find Action: with its condition
    /// where the focus is and counted (UI-4). A button of the view runs its command this way, so that
    /// what the button does is in Find Action too (docs/decisions/0016). The command runs after what is
    /// being done now: the view that asks may be in an update, and the command may be its own.
    fn run(&self, command: &str, window: &mut Window, cx: &mut App);
}
