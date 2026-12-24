//! The settings of the indentation (E52, ED-154, docs/decisions/0177): what a file has that says nothing itself. They are
//! about the files that open from now on: an open one is changed in the status bar.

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

/// The sizes a person may write; another one is the standard one.
const SIZES: std::ops::RangeInclusive<f64> = 1. ..=16.;

fn get(editor: &Editor, key: &str) -> Option<Value> {
    let link = editor.link.as_ref()?;
    link.settings.get(key.into()).ok()
}

/// The indentation of a file that opens.
pub(in crate::editor) fn indentation_of(editor: &Editor, said: Said) -> Indentation {
    let size = match get(editor, SIZE) {
        Some(Value::Number(size)) if SIZES.contains(&size) => size.round() as u32,
        _ => DEFAULT_INDENTATION.size,
    };
    let by_default = Indentation {
        size,
        tabs: get(editor, WITH_TABS) == Some(Value::Boolean(true)),
    };
    let detects = get(editor, DETECTS) != Some(Value::Boolean(false));
    said.with(by_default, detects)
}

pub(super) fn contributions() -> [Setting; 3] {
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
    ]
}
