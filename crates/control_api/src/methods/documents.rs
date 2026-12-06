//! `documents.*`: the files open in the editor of a project and where the person is in them (AG-2). What the core
//! keeps for plugins (`core::documents::DocumentStore`, `documents.wit`): the selection is the one of the editor that
//! has the focus or had it last; other editors and other carets are not kept.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::{Nothing, Position, Range},
};

/// The open documents of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentsListAnswer {
    /// By path.
    pub documents: Vec<OpenDocument>,
    /// The editor that has the focus, or had it last; absent when none was focused or it shows a file outside of
    /// the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<ActiveEditor>,
}

/// A file of the project open in the editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenDocument {
    /// Relative to the root of the project with `/`.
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
    /// Relative to the root of the project with `/`, as `documents.list` gives it.
    pub path: String,
    /// The version of this text: the one `documents.list` gives while nothing changed.
    pub version: u32,
    /// The text is not the file on the disk.
    pub modified: bool,
    /// Its line breaks may be other ones than the file has; positions are the same. Without a byte order mark.
    pub text: String,
}

/// The refusals of `documents.*`, in the words of the control API.
pub mod refusals {
    use super::{ApiError, ErrorCode};

    /// No document with this name is open in the project.
    pub fn not_open(path: &str) -> ApiError {
        ErrorCode::DocumentsNotOpen.error(
            format!("documents.text, params.path {path:?}"),
            format!("no document {path:?} is open in the project"),
            "the path of an open document of the project, as documents.list gives it",
            "call documents.list for the open documents; read a file that is not open from the disk",
        )
    }

    /// An open document that is not one of the project: outside of its root by its name, or by its real path.
    pub fn outside_root(path: &str, why: &str) -> ApiError {
        ErrorCode::ProjectOutsideRoot.error(
            format!("documents.text, params.path {path:?}"),
            format!("the document is not one of the project: {why}"),
            "a document inside the root of the project, by its real path",
            "read the documents of the project only: documents.list names them",
        )
    }

    /// The answer would be longer than the method may give.
    pub fn too_large(path: &str, bytes: usize, most: usize, modified: bool) -> ApiError {
        let fix = match modified {
            false => "the text is the file on the disk: read the file in parts from the disk",
            true => {
                "the text is not saved: ask the person to save it, then read the file in parts from the disk"
            }
        };
        ErrorCode::ControlAnswerTooLarge.error(
            format!("documents.text, params.path {path:?}"),
            format!("the text would make an answer of {bytes} bytes, more than {most}"),
            format!("a document whose text makes an answer of at most {most} bytes"),
            fix,
        )
    }
}

methods! {
    DocumentsList(Nothing) -> DocumentsListAnswer {
        name: "documents.list",
        summary: "The files open in the editor of a project, which are not saved, and the selection.",
        text: "The documents of the project only: a file outside of its root that is open in its window (the \
               settings, a file of another project) is not named. `active` is the editor that has the focus, or had \
               it last, when it shows a document of the project: its selection and caret in lines and UTF-16 code \
               units from zero, as the contract of plugins counts them (`👋` is 2). The selections of other editors \
               and other carets are not known. `version` grows with every change of a text: the selection and the \
               text of `documents.text` are of one version when their versions are equal. `modified`: the text is \
               not the file on the disk — take it with `documents.text`; a saved file is on the disk. A project of \
               the last run that waits for the person to look at it is put together as when they look at it, \
               without coming to the front; while its documents are opening again the answer is `project.opening`: \
               call again in a moment. Reading changes nothing.",
        kind: Kind::Read(&[Source::Documents]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: MIB, ..Limits::SMALL },
        example: Example {
            input: "{}",
            output: r#"{"documents":[{"path":"src/cart.ts","language":"typescript","version":17,"modified":true}],"active":{"path":"src/cart.ts","version":17,"selection":{"start":{"line":4,"character":2},"end":{"line":4,"character":9}},"caret":{"line":4,"character":9}}}"#,
        },
        errors: &[ErrorCode::ProjectOpening],
        since: "0.1.0",
    }

    DocumentsText(DocumentsTextInput) -> DocumentsTextAnswer {
        name: "documents.text",
        summary: "The current text of a document open in a project, with the changes that are not saved.",
        text: "The text as the editor has it, what is not saved too (`modified`), with its `version`. Line breaks \
               are `\\n` whatever the file has; the positions of the other answers count lines and UTF-16 code units \
               of this text. Only a document of the project, by its real path: a file outside of its root, or a link \
               of the project that leads out of it, is `project.outside-root`. A path that is not open is \
               `documents.not-open`: read a closed file from the disk. A path with `./` or a doubled `/`, and one in \
               another case where the file system ignores the case, names the same document: the answer names it as \
               `documents.list` does. A text whose answer would be over 16 MiB is \
               `control.answer-too-large` with its size: read a saved file from the disk (the editor opens files of at \
               most 32 MiB). Reading changes nothing: \
               not the focus, not the selection.",
        kind: Kind::Read(&[Source::Documents]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 16 * MIB, time: std::time::Duration::from_secs(5) },
        example: Example {
            input: r#"{"path":"src/cart.ts"}"#,
            output: r#"{"path":"src/cart.ts","version":17,"modified":true,"text":"export const total = 0;\n"}"#,
        },
        errors: &[
            ErrorCode::DocumentsNotOpen,
            ErrorCode::ProjectOutsideRoot,
            ErrorCode::ProjectInvalidPath,
            ErrorCode::ControlAnswerTooLarge,
            ErrorCode::ProjectOpening,
        ],
        since: "0.1.0",
    }
}
