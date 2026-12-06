//! `documents.*`: the files open in the editor of a project and where the person is in them (AG-2). What the core
//! keeps for plugins (`core::documents::DocumentStore`, `documents.wit`): the selection is the one of the editor that
//! has the focus or had it last; other editors and other carets are not kept.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::{Nothing, Position, Range},
};

/// The open documents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentsListAnswer {
    /// By path.
    pub documents: Vec<OpenDocument>,
    /// The editor that has the focus, or had it last; absent when none was focused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<ActiveEditor>,
}

/// A file open in the editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenDocument {
    /// Relative to the root of the project with `/`; absolute for a file outside of it.
    pub path: String,
    /// `typescript`, `json`, …, `plaintext`, or the id of a language of a plugin.
    pub language: String,
    /// Grows with every change of its text.
    pub version: u32,
    /// It has changes that are not on the disk, or its file is gone.
    pub modified: bool,
}

/// Where the person is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActiveEditor {
    pub path: String,
    /// The version of the text the positions belong to.
    pub version: u32,
    /// Empty when nothing is selected.
    pub selection: Range,
    /// The end of the selection that moves.
    pub caret: Position,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentsTextInput {
    /// The path of an open document of the project, as `documents.list` gives it.
    pub path: String,
}

/// The text of an open document, with the changes that are not saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentsTextAnswer {
    pub path: String,
    pub version: u32,
    pub modified: bool,
    /// Its line breaks may be other ones than the file has; positions are the same. Without a byte order mark.
    pub text: String,
}

methods! {
    DocumentsList(Nothing) -> DocumentsListAnswer {
        name: "documents.list",
        summary: "The files open in the editor of a project, which are not saved, and the selection.",
        text: "`active` is the editor that has the focus, or had it last: its selection and caret in lines and \
               UTF-16 columns from zero. The selections of other editors are not known. Take a text that is not \
               saved with `documents.text`; a saved file is on the disk.",
        kind: Kind::Read(&[Source::Documents]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: MIB, ..Limits::SMALL },
        example: Example {
            input: "{}",
            output: r#"{"documents":[{"path":"src/cart.ts","language":"typescript","version":17,"modified":true}],"active":{"path":"src/cart.ts","version":17,"selection":{"start":{"line":4,"character":2},"end":{"line":4,"character":9}},"caret":{"line":4,"character":9}}}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    DocumentsText(DocumentsTextInput) -> DocumentsTextAnswer {
        name: "documents.text",
        summary: "The current text of a document open in a project, with the changes that are not saved.",
        text: "Only a document of the project: a file outside of its root is `project.outside-root`. A path that \
               is not open is `documents.not-open`; read a closed file from the disk. A text over the limit of the \
               answer is `control.answer-too-large`.",
        kind: Kind::Read(&[Source::Documents]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 16 * MIB, time: std::time::Duration::from_secs(5) },
        example: Example {
            input: r#"{"path":"src/cart.ts"}"#,
            output: r#"{"path":"src/cart.ts","version":17,"modified":true,"text":"export const total = 0;\n"}"#,
        },
        errors: &[ErrorCode::DocumentsNotOpen, ErrorCode::ProjectOutsideRoot],
        since: "0.1.0",
    }
}
