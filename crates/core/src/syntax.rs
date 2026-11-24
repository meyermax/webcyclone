//! Errors in the small languages of the core: conditions and keys.

use crate::{api::errors::ApiError, error::ErrorCode};

/// Why a text is not a condition or not keys, and where in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub(crate) code: ErrorCode,
    /// In bytes from the start of the text.
    pub(crate) offset: usize,
    /// In characters from the start of the text, the first one is 1.
    pub column: usize,
    pub message: String,
    pub expected: String,
    pub fix: String,
}

impl SyntaxError {
    /// `offset` is a boundary between characters of `text`.
    pub(crate) fn new(
        code: ErrorCode,
        text: &str,
        offset: usize,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            offset,
            column: text[..offset].chars().count() + 1,
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }

    /// The error of the text that is at `place`.
    pub(crate) fn at(self, place: &str) -> ApiError {
        let place = format!("{place}, column {}", self.column);
        self.at_exactly(place)
    }

    /// The same when `place` already says the position.
    pub(crate) fn at_exactly(self, place: String) -> ApiError {
        self.code
            .error(place, self.message, self.expected, self.fix)
    }
}
