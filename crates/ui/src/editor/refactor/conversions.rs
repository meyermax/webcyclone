//! The refactorings that ask nothing and change the text in front (N48, docs/decisions/0187): each one is an entry of
//! [`ALL`]. Refactor This has the ones that can be done at the caret.

use rust_i18n::t;
use webcyclone_core::api::errors::ApiError;

use super::{
    code::{Code, Draft, Refused},
    destructure::{self, DESTRUCTURE},
    exports::{self, CONVERT_EXPORT},
    introduce::{code_in_front, refuse, unit_in},
    signature::{
        function_at,
        object::{CONVERT_PARAMETERS, object_of},
    },
    whole_imports::{self, CONVERT_IMPORT},
};
use crate::{
    editor::{Tab, edits},
    window::State,
};

pub struct Conversion {
    command: &'static str,
    title: fn() -> String,
    /// The edits at a caret; the last argument is one more level of the indentation.
    drafted: fn(&Code, usize, &str) -> Result<Draft, Refused>,
}

static ALL: [Conversion; 2] = [
    Conversion {
        command: CONVERT_IMPORT,
        title: || t!("editor.refactor.commands.convert_import").into_owned(),
        drafted: |code, caret, _| whole_imports::converted(code, caret),
    },
    Conversion {
        command: DESTRUCTURE,
        title: || t!("editor.refactor.commands.introduce_destructuring").into_owned(),
        drafted: destructure::destructured,
    },
];

pub fn by(command: &str) -> Option<&'static Conversion> {
    ALL.iter().find(|conversion| conversion.command == command)
}

/// The commands that can be done at the caret of a tab, with their titles.
pub(super) fn possible(tab: &Tab, code: Option<&Code>) -> Vec<(&'static str, String)> {
    let Some(code) = code else {
        return Vec::new();
    };
    let caret = tab.edit.focus;
    let mut found = Vec::new();
    if exports::export_at(code, caret, &tab.name).is_ok() {
        let title = t!("editor.refactor.commands.convert_export");
        found.push((CONVERT_EXPORT, title.into_owned()));
    }
    let function = function_at(code, caret);
    if function.is_ok_and(|function| object_of(code, &function).is_ok()) {
        let title = t!("editor.refactor.commands.convert_parameters");
        found.push((CONVERT_PARAMETERS, title.into_owned()));
    }
    let possible = ALL
        .iter()
        .filter(|conversion| (conversion.drafted)(code, caret, "  ").is_ok());
    found.extend(possible.map(|conversion| (conversion.command, (conversion.title)())));
    found
}

pub fn convert(s: &mut State, conversion: &Conversion) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let caret = editor.tab(id).map(|tab| tab.edit.focus);
    let unit = unit_in(editor, id);
    match (conversion.drafted)(&code, caret.unwrap_or_default(), &unit) {
        Ok(draft) => {
            edits::make(editor, id, &draft.named("").edits, None);
        }
        Err(refused) => refuse(editor, &refused),
    }
    Ok(())
}
