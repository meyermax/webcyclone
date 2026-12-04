//! What a plugin wrote with `console` and the exceptions it did not catch (PL-18 shows them, step 11).

use std::{collections::VecDeque, sync::Mutex};

use crate::lock;

/// How many lines a plugin keeps: the oldest go first.
const LINES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
}

/// An exception that ended a call, where it was thrown: positions as QuickJS gives them, lines from 1, columns
/// from 1 in bytes of UTF-8 of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub message: String,
    /// The path of the module in the plugin: `lib/text.js`; empty when unknown.
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub stack: String,
}

#[derive(Default)]
pub(crate) struct Log {
    lines: Mutex<VecDeque<LogLine>>,
    last_exception: Mutex<Option<Exception>>,
}

impl Log {
    pub(crate) fn push(&self, level: Level, text: String) {
        let mut lines = lock(&self.lines);
        if lines.len() == LINES {
            lines.pop_front();
        }
        lines.push_back(LogLine { level, text });
    }

    pub(crate) fn exception(&self, exception: Exception) {
        let mut text = exception.message.clone();
        if !exception.stack.is_empty() {
            text = format!("{text}\n{}", exception.stack.trim_end());
        }
        self.push(Level::Error, text);
        *lock(&self.last_exception) = Some(exception);
    }

    pub(crate) fn lines(&self) -> Vec<LogLine> {
        lock(&self.lines).iter().cloned().collect()
    }

    pub(crate) fn last_exception(&self) -> Option<Exception> {
        lock(&self.last_exception).clone()
    }
}
