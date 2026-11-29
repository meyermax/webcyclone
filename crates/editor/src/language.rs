//! What a language server gives the editor: completion, hover and signatures (NAV-2), the places of names,
//! renaming, code actions, problems and formatting (step 7, docs/decisions/0033). Which language a file is
//! written in says `webcyclone_core::language_of`, which grammar reads it `crate::grammars`
//! (docs/decisions/0029).

mod assist;
mod completion;
mod popup;
mod tools;
mod windows;

pub use assist::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    FIND_USAGES, FORMAT_ON_SAVE, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, GO_TO_TYPE_DECLARATION,
    NEXT_ERROR, OPTIMIZE_IMPORTS, PARAMETER_INFO, PREVIOUS_ERROR, QUICK_DOCUMENTATION, REFORMAT,
    RENAME, SHOW_ERROR_DESCRIPTION, SHOW_INTENTIONS, SHOW_USAGES, SIGNATURE_ID, assist, clicks,
    keys, of as assist_of,
};
pub(crate) use assist::{add_commands, contributions, is_command};
pub(crate) use tools::save;
pub use tools::{NOTE_ID, PICK_ID, RENAME_ID};
pub(crate) use windows::Shared;
pub use windows::{FIND_WINDOW, PROBLEMS_WINDOW, TOGGLE_FIND, TOGGLE_PROBLEMS, connect_language};
