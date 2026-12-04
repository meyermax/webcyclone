//! What a plugin wrote with `console` and the exceptions it did not catch (PL-18 shows them, step 11).

use std::{collections::VecDeque, sync::Mutex};

use crate::lock;

/// How many lines a plugin keeps: the oldest go first.
const LINES: usize = 1000;
/// How many bytes of text the lines of a plugin keep at most, together (PL-18): a plugin that writes long lines
/// keeps fewer of them.
const BYTES: usize = 1 << 20;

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
    lines: Mutex<Lines>,
    last_exception: Mutex<Option<Exception>>,
}

#[derive(Default)]
struct Lines {
    lines: VecDeque<LogLine>,
    bytes: usize,
}

impl Log {
    pub(crate) fn push(&self, level: Level, mut text: String) {
        if text.len() > BYTES {
            let mut end = BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        let mut lines = lock(&self.lines);
        lines.bytes += text.len();
        lines.lines.push_back(LogLine { level, text });
        while lines.lines.len() > LINES || lines.bytes > BYTES {
            let Some(oldest) = lines.lines.pop_front() else {
                break;
            };
            lines.bytes -= oldest.text.len();
        }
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
        lock(&self.lines).lines.iter().cloned().collect()
    }

    pub(crate) fn last_exception(&self) -> Option<Exception> {
        lock(&self.last_exception).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-18: the log of a plugin has a limit of lines and of bytes; the oldest lines go first.
    #[test]
    fn pl18_the_log_of_a_plugin_has_a_limit_of_size() {
        let log = Log::default();
        for number in 0..LINES + 10 {
            log.push(Level::Info, format!("{number}"));
        }
        let lines = log.lines();
        assert_eq!(lines.len(), LINES);
        assert_eq!(lines[0].text, "10");
        let long = "ё".repeat(BYTES / 4);
        for _ in 0..3 {
            log.push(Level::Warn, long.clone());
        }
        let lines = log.lines();
        let bytes: usize = lines.iter().map(|line| line.text.len()).sum();
        assert!(bytes <= BYTES, "{bytes}");
        assert_eq!(lines.last().map(|line| line.text.len()), Some(long.len()));
        log.push(Level::Error, "x".repeat(BYTES + 3));
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "one line of the whole size");
        assert_eq!(lines[0].text.len(), BYTES);
    }
}
