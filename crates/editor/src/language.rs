//! What a language server gives the editor (NAV-2): completion, hover and signatures. Which language a
//! file is written in says `webcyclone_core::language_of`, which grammar reads it `crate::grammars`
//! (docs/decisions/0029).

mod assist;
mod completion;
mod popup;

pub use assist::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    PARAMETER_INFO, QUICK_DOCUMENTATION, SIGNATURE_ID, assist, keys, of as assist_of,
};
pub(crate) use assist::{add_commands, contributions, is_command};
