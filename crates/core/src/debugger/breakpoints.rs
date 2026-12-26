//! What stops the program, as the person set it (R7, R8, docs/decisions/0203). Here is what the inspector gets of it; the
//! window keeps the breakpoints with the files.

use std::path::PathBuf;

use super::source_map::Spot;

/// A breakpoint of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breakpoint {
    pub id: u64,
    /// The file, from the root of the disk.
    pub file: PathBuf,
    /// The place that the person marked. Column 0: the whole line.
    pub at: Spot,
    pub is_on: bool,
    /// It counts only while this expression is true.
    pub condition: Option<String>,
    /// What it writes to the console of the program.
    pub log: Option<Log>,
    /// Whether the program stops at it; one that only writes does not.
    pub suspends: bool,
}

/// What a breakpoint writes when the program comes to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Log {
    /// `Breakpoint hit: a.ts:5`.
    pub message: bool,
    pub stack: bool,
    /// The value of an expression.
    pub expression: Option<String>,
}

impl Breakpoint {
    pub fn new(id: u64, file: PathBuf, at: Spot) -> Self {
        Self {
            id,
            file,
            at,
            is_on: true,
            condition: None,
            log: None,
            suspends: true,
        }
    }

    /// The condition for the inspector, which stops where it is true: what is written is written by it. `None`: the
    /// program stops there each time.
    pub(super) fn expression(&self) -> Option<String> {
        let condition = self.condition.as_deref().map(str::trim);
        let condition = condition.filter(|condition| !condition.is_empty());
        let log = self.log.as_ref().and_then(|log| log.expression(self));
        let stops = match self.suspends {
            true => "true",
            false => "false",
        };
        // A line break ends a comment that the person left at the end.
        match (condition, log) {
            (None, None) if self.suspends => None,
            (None, None) => Some("false".into()),
            (Some(condition), None) if self.suspends => Some(condition.to_owned()),
            (Some(condition), None) => Some(format!("({condition}\n) && false")),
            (None, Some(log)) => Some(format!("({log}, {stops})")),
            (Some(condition), Some(log)) => Some(format!("({condition}\n) && ({log}, {stops})")),
        }
    }
}

impl Log {
    /// An expression that writes it.
    fn expression(&self, breakpoint: &Breakpoint) -> Option<String> {
        let mut parts = Vec::new();
        if self.message {
            let name = breakpoint.file.file_name().unwrap_or_default();
            let line = breakpoint.at.line + 1;
            let hit = format!("Breakpoint hit: {}:{line}", name.to_string_lossy());
            parts.push(quoted(&hit));
        }
        let expression = self.expression.as_deref().map(str::trim);
        if let Some(expression) = expression.filter(|expression| !expression.is_empty()) {
            // An error in it is written in its place: the program goes on.
            parts.push(format!(
                "(() => {{ try {{ return ({expression}\n) }} catch (error) {{ return String(error) }} }})()"
            ));
        }
        let write = match self.stack {
            true => "trace",
            false => "log",
        };
        let is_there = self.stack || !parts.is_empty();
        is_there.then(|| format!("console.{write}({})", parts.join(", ")))
    }
}

/// The text as a literal of JavaScript.
pub(super) fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn breakpoint() -> Breakpoint {
        Breakpoint::new(1, "/w/a.ts".into(), Spot::new(4, 0))
    }

    /// R8: a condition is what the person wrote; what does not stop is false after it has written.
    #[test]
    fn r8_the_condition_of_a_breakpoint() {
        let of = |condition: Option<&str>, log: Option<Log>, suspends: bool| {
            let breakpoint = Breakpoint {
                condition: condition.map(str::to_owned),
                log,
                suspends,
                ..breakpoint()
            };
            breakpoint.expression()
        };
        let message = || {
            Some(Log {
                message: true,
                ..Log::default()
            })
        };
        assert_eq!(of(None, None, true), None);
        assert_eq!(of(Some("  "), None, true), None);
        assert_eq!(of(None, None, false).unwrap(), "false");
        assert_eq!(of(Some("a > 1"), None, true).unwrap(), "a > 1");
        assert_eq!(of(Some("a"), None, false).unwrap(), "(a\n) && false");
        assert_eq!(
            of(None, message(), false).unwrap(),
            r#"(console.log("Breakpoint hit: a.ts:5"), false)"#
        );
        assert_eq!(
            of(Some("a // why"), message(), true).unwrap(),
            "(a // why\n) && (console.log(\"Breakpoint hit: a.ts:5\"), true)"
        );
        // A log without anything to write is none.
        assert_eq!(of(None, Some(Log::default()), true), None);
    }

    #[test]
    fn r8_what_a_breakpoint_writes() {
        let of = |stack: bool, expression: &str| {
            let log = Log {
                message: false,
                stack,
                expression: Some(expression.into()),
            };
            log.expression(&breakpoint())
        };
        assert_eq!(
            of(false, "a.b").unwrap(),
            "console.log((() => { try { return (a.b\n) } catch (error) { return String(error) } })())"
        );
        assert_eq!(of(true, " ").unwrap(), "console.trace()");
        assert_eq!(of(false, " "), None);
        assert_eq!(quoted("a\"\\\n"), r#""a\"\\\n""#);
    }
}
