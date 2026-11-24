//! Editor tabs. The editor itself is the one of gpui-kit, the layer of documents comes on stage 2.

mod file;
mod language;
mod plugin;
mod tab;
mod tabs;

pub use plugin::{OPEN_FILE, plugin};
pub use tab::{EDITOR_TAB_ID, EditorTab};
pub use tabs::{EditorTabs, TabRequests};
