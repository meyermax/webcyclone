//! The settings of the splits (E53, ED-22, docs/decisions/0177): both are off at first, as the splits were before them.

use webcyclone_core::api::{
    settings::Setting,
    values::{Value, ValueKind},
};

use crate::editor::{Editor, code_view::settings::is_on};

/// A file that opens and has a tab in another split only is shown there, not in the split the person works in.
pub const TO_THE_OPEN_TAB: &str = "editor.splits-go-to-open-tab";
/// The parts of splits in splits are even after one is made or goes.
pub const EVEN: &str = "editor.splits-even";

/// Whether the person turned a setting on.
pub(in crate::editor) fn wants(editor: &Editor, key: &str) -> bool {
    let link = editor.link.as_ref();
    link.is_some_and(|link| is_on(&link.settings, key))
}

pub(super) fn contributions() -> [Setting; 2] {
    let switch = |key: &str, description_key: &str| Setting {
        key: key.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    };
    [
        switch(TO_THE_OPEN_TAB, "editor.splits.settings.to_the_open_tab"),
        switch(EVEN, "editor.splits.settings.even"),
    ]
}
