//! The settings of the kinds of files (docs/decisions/0177): the indentation of a file that says nothing itself (E52, ED-154),
//! which is about the files that open from now on — an open one is changed in the status bar — and the code around the marks
//! of the stripe (E57, ED-111).

use webcyclone_core::{
    api::{
        documents::Indentation,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
    documents::editorconfig::DEFAULT_INDENTATION,
};

use super::indents::Said;
use crate::editor::Editor;

/// How many spaces a level is, or how wide a tab is shown.
pub const SIZE: &str = "editor.indent-size";
/// A level is a tab.
pub const WITH_TABS: &str = "editor.indent-with-tabs";
/// Whether the text of a file says its indentation.
pub const DETECTS: &str = "editor.detect-indents";

/// Whether a mark of the stripe shows the code around it ([`super::lens`]).
pub const CODE_LENS: &str = "editor.code-lens";

/// The sizes a person may write; another one is the standard one.
const SIZES: std::ops::RangeInclusive<f64> = 1. ..=16.;

fn get(editor: &Editor, key: &str) -> Option<Value> {
    let link = editor.link.as_ref()?;
    link.settings.get(key.into()).ok()
}

/// Whether a setting that is on or off is on.
pub(super) fn is_on(editor: &Editor, key: &str) -> bool {
    get(editor, key) == Some(Value::Boolean(true))
}

/// The indentation of a file that opens.
pub(in crate::editor) fn indentation_of(editor: &Editor, said: Said) -> Indentation {
    let size = match get(editor, SIZE) {
        Some(Value::Number(size)) if SIZES.contains(&size) => size.round() as u32,
        _ => DEFAULT_INDENTATION.size,
    };
    let by_default = Indentation {
        size,
        tabs: is_on(editor, WITH_TABS),
    };
    let detects = get(editor, DETECTS) != Some(Value::Boolean(false));
    said.with(by_default, detects)
}

pub(super) fn contributions() -> [Setting; 4] {
    let setting = |key: &str, kind, default, description_key: &str| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    };
    [
        setting(
            SIZE,
            ValueKind::Number,
            Value::Number(DEFAULT_INDENTATION.size.into()),
            "editor.kinds.settings.indent_size",
        ),
        setting(
            WITH_TABS,
            ValueKind::Boolean,
            Value::Boolean(DEFAULT_INDENTATION.tabs),
            "editor.kinds.settings.indent_with_tabs",
        ),
        setting(
            DETECTS,
            ValueKind::Boolean,
            Value::Boolean(true),
            "editor.kinds.settings.detect_indents",
        ),
        setting(
            CODE_LENS,
            ValueKind::Boolean,
            Value::Boolean(true),
            "editor.kinds.settings.code_lens",
        ),
    ]
}
