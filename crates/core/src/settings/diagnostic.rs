//! What is wrong with the settings files (AG-6).

use std::path::{Path, PathBuf};

use super::SettingsLayer;
use crate::{api::errors::ApiError, error::ErrorCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsSeverity {
    /// Something in the file has no effect or could not be written.
    Error,
    /// A key that no registered setting has. It stays in the file: its plugin may come back.
    Note,
}

/// One finding in a settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsDiagnostic {
    pub severity: SettingsSeverity,
    pub layer: SettingsLayer,
    pub file: PathBuf,
    /// Counted from 1. `None` when it is about the file as a whole.
    pub line: Option<usize>,
    /// The key in the file. `None` when it is not about a single setting.
    pub key: Option<String>,
    /// What it is, what was expected and how to fix it. Its place names the file, the line and the key.
    pub error: ApiError,
}

/// A diagnostic without the file it is in.
#[derive(Clone, Debug)]
pub(super) struct Problem {
    pub(super) code: ErrorCode,
    pub(super) line: Option<usize>,
    pub(super) column: Option<usize>,
    pub(super) key: Option<String>,
    pub(super) message: String,
    pub(super) expected: Box<str>,
    pub(super) fix: &'static str,
}

impl Problem {
    /// A problem of the file as a whole.
    pub(super) fn of_file(
        code: ErrorCode,
        message: String,
        expected: &'static str,
        fix: &'static str,
    ) -> Self {
        Self {
            code,
            line: None,
            column: None,
            key: None,
            message,
            expected: expected.into(),
            fix,
        }
    }

    pub(super) fn in_file(
        self,
        severity: SettingsSeverity,
        layer: SettingsLayer,
        file: &Path,
    ) -> SettingsDiagnostic {
        let mut place = file.display().to_string();
        if let Some(line) = self.line {
            place += &format!(", line {line}");
        }
        if let Some(column) = self.column {
            place += &format!(", column {column}");
        }
        if let Some(key) = &self.key {
            place += &format!(", setting {key}");
        }
        SettingsDiagnostic {
            severity,
            layer,
            file: file.to_owned(),
            line: self.line,
            key: self.key,
            error: self
                .code
                .error(place, self.message, self.expected, self.fix),
        }
    }
}
