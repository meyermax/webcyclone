//! The layer of documents and the editor tabs (ED-4, ED-5, ED-7, PL-6, PL-7). The editor itself is the one
//! of gpui-kit, with the patches of `third_party`; the parts without a window are in
//! `webcyclone_core::documents` (`docs/decisions/0024`).

mod disk_news;
mod document;
mod language;
mod plugin;
mod requests;
mod rope;
mod services;
mod tab;
mod tabs;

pub use document::{Document, FileFormat};
pub use language::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    FIND_USAGES, FIND_WINDOW, FORMAT_ON_SAVE, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION,
    GO_TO_TYPE_DECLARATION, NEXT_ERROR, NOTE_ID, OPTIMIZE_IMPORTS, PARAMETER_INFO, PICK_ID,
    PREVIOUS_ERROR, PROBLEMS_WINDOW, QUICK_DOCUMENTATION, REFORMAT, RENAME, RENAME_ID,
    SHOW_ERROR_DESCRIPTION, SHOW_INTENTIONS, SHOW_USAGES, SIGNATURE_ID, TOGGLE_FIND,
    TOGGLE_PROBLEMS, assist_of, connect_language,
};
pub use plugin::{
    AUTOSAVE, CLOSE_TAB, EditorPlugin, ForWindow, KEEP_CHANGES, OPEN_FILE, RELOAD_FROM_DISK, SAVE,
    SAVE_ALL, plugin,
};
pub use requests::EditorRequests;
pub use tab::{
    CONFLICT_BAR_ID, DELETED_BAR_ID, EDITOR_TAB_ID, EditorTab, KEEP_CHANGES_ID, RELOAD_FROM_DISK_ID,
};
pub use tabs::{DISCARD_CHANGES_ID, EditorTabs, KEEP_OPEN_ID, SAVE_CHANGES_ID};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
