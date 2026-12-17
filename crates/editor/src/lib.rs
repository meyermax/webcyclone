//! The layer of documents and the editor tabs (ED-4, ED-5, ED-7, PL-6, PL-7), and the functions of the
//! editor (ED-1…ED-4, ED-7): grammars, actions, search and replace, folding, the menu of the right button.
//! The editor itself is the one of gpui-kit, with the patches of `third_party`; the parts without a window
//! are in `webcyclone_core::documents` (`docs/decisions/0024`, `0029`).

mod actions;
mod changes;
mod decorations;
mod disk_news;
mod document;
mod files;
mod find;
mod find_panel;
mod folding;
mod go_to_line;
mod grammars;
pub mod gutter;
pub mod history;
mod language;
mod lines;
mod plugin;
mod plugin_grammar;
mod plugin_languages;
mod requests;
mod rope;
mod selection;
mod services;
mod tab;
mod tabs;

pub use actions::*;
pub use changes::{
    BIG_TEXT_LINES, Changes, INLINE_ANNOTATIONS, INLINE_PAUSE, LONGEST_WAIT, Label, PANEL_LINES,
    RULER_MARKS, ShownChange, TYPING_PAUSE, Timings, date, date_time, ruler_runs,
};
pub use decorations::{
    DECORATION_ICON_ID, DrawnIcon, FILL, ICON_SLOT, PluginDecorations, ShownIcon, ShownKind,
};
pub use document::{Document, FileFormat, RETRY_FIRST, RETRY_LONGEST, Unwritten};
pub use files::{
    COPY_FILE, DELETE_DETAIL_ID, DELETE_FILE, DELETE_ID, DELETE_QUESTION_ID, KEEP_ID, MOVE_FILE,
    OPEN_IN_RIGHT_SPLIT, REVEAL_FILE,
};
pub use find::Query;
pub use find_panel::{
    CLOSE_FIND_ID, FIND_COUNTER_ID, FIND_FIELD_ID, FIND_NEXT_ID, FIND_PANEL_ID, FIND_PREVIOUS_ID,
    FindPanel, FindState, IN_SELECTION_ID, MATCH_CASE_ID, REGEX_ID, REPLACE_ALL_ID,
    REPLACE_FIELD_ID, REPLACE_MATCH_ID, WHOLE_WORDS_ID,
};
pub use go_to_line::{GO_TO_LINE_FIELD_ID, GO_TO_LINE_ID};
pub use history::mark_jump;
pub use language::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    FIND_USAGES, FIND_WINDOW, FORMAT_ON_SAVE, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION,
    GO_TO_TYPE_DECLARATION, NEXT_ERROR, NOTE_ID, OPTIMIZE_IMPORTS, PARAMETER_INFO, PICK_ID,
    PREVIOUS_ERROR, PROBLEMS_WINDOW, QUICK_DOCUMENTATION, REFORMAT, RENAME, RENAME_ID,
    SHOW_ERROR_DESCRIPTION, SHOW_INTENTIONS, SHOW_USAGES, SIGNATURE_ID, TOGGLE_FIND,
    TOGGLE_PROBLEMS, assist_of, connect_language, find_window_of,
};
pub use language::{
    Drawn, GO_TO_SUPER_METHOD, INHERITANCE_MARKS, LINE_MARK_ID, LineMarks, MARGIN, PAUSE, SLOT,
};
pub use plugin::{
    AUTOSAVE, CLOSE_OTHER_TABS, CLOSE_TAB, CREATE_DIRECTORY, CREATE_FILE, EditorPlugin, ForWindow,
    KEEP_CHANGES, OPEN_FILE, RELOAD_FROM_DISK, SAVE, SAVE_ALL, SavedFile, connect_decorations,
    connect_grammars, connect_saves, connect_vcs, plugin,
};
pub use plugin_grammar::{Colours, ColoursFuture, GrammarSession, Grammars, TextChange};
pub use plugin_languages::PLUGIN_LANGUAGE_PREFIX;
pub use requests::EditorRequests;
pub use tab::{
    BAR_TEXT_ID, CONFLICT_BAR_ID, COPY_TEXT_ID, DELETED_BAR_ID, EDITOR_TAB_ID, EDITOR_TEXT_ID,
    EditorTab, KEEP_CHANGES_ID, RELOAD_FROM_DISK_ID, TRY_AGAIN_ID, TabState, UNWRITTEN_BAR_ID,
};
pub use tabs::{
    CLOSE_ADVICE_ID, CLOSE_QUESTION_ID, CLOSE_REASON_ID, DISCARD_CHANGES_ID, EditorTabs,
    KEEP_OPEN_ID, KEEP_WORKING_ID, LEAVE_ANYWAY_ID, Leaving, QUIT_ADVICE_ID, QUIT_MARKS_ID,
    QUIT_QUESTION_ID, QUIT_QUESTION_TITLE_ID, QUIT_WITHOUT_SAVING_ID, Quit, SAVE_AND_QUIT_ID,
    SAVE_CHANGES_ID, TabPlace, TabPlaces, ask_before_leaving,
};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
