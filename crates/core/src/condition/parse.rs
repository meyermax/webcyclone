//! The parser of conditions.

use super::Condition;
use crate::{error::ErrorCode, syntax::SyntaxError};

pub(super) fn parse(text: &str) -> Result<Condition, SyntaxError> {
    let mut parser = Parser {
        text,
        at: 0,
        depth: 0,
    };
    if text.len() > Condition::MAX_LENGTH {
        let end = (0..=Condition::MAX_LENGTH)
            .rev()
            .find(|&end| text.is_char_boundary(end))
            .unwrap_or_default();
        return Err(parser.error(
            end,
            format!("the condition is {} bytes long", text.len()),
            format!("at most {} bytes", Condition::MAX_LENGTH),
            "make the condition simpler",
        ));
    }
    let condition = parser.any()?;
    match parser.peek() {
        None => Ok(condition),
        Some(_) => Err(parser.unexpected("`&&`, `||` or the end of the condition")),
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

const OPERAND: &str = "a key, `!` or `(`";

impl<'a> Parser<'a> {
    /// `a || b`
    fn any(&mut self) -> Result<Condition, SyntaxError> {
        self.list("||", Self::all, Condition::Any)
    }

    /// `a && b`
    fn all(&mut self) -> Result<Condition, SyntaxError> {
        self.list("&&", Self::comparison, Condition::All)
    }

    fn list(
        &mut self,
        operator: &str,
        operand: fn(&mut Self) -> Result<Condition, SyntaxError>,
        join: fn(Vec<Condition>) -> Condition,
    ) -> Result<Condition, SyntaxError> {
        let first = operand(self)?;
        if !self.eat(operator) {
            return Ok(first);
        }
        let mut operands = vec![first, operand(self)?];
        while self.eat(operator) {
            operands.push(operand(self)?);
        }
        Ok(join(operands))
    }

    /// `key == value`, `key != value` or an operand.
    fn comparison(&mut self) -> Result<Condition, SyntaxError> {
        self.peek();
        let start = self.at;
        let operand = self.operand()?;
        let is_equal = self.starts_with("==");
        if !is_equal && !self.starts_with("!=") {
            return Ok(operand);
        }
        let key = match operand {
            Condition::Key(key) if !self.text[start..].starts_with('(') => key,
            // `!a == b` would be read both as `!(a == b)` and as `(!a) == b`.
            _ => {
                return Err(self.error(
                    start,
                    "the left side of a comparison is not a key",
                    "`key == value` or `key != value`",
                    "put the comparison in parentheses",
                ));
            }
        };
        self.at += 2;
        let value = self.word("a value")?;
        let equal = Condition::Equal { key, value };
        Ok(if is_equal {
            equal
        } else {
            Condition::Not(Box::new(equal))
        })
    }

    /// `key`, `!a` or `(a)`
    fn operand(&mut self) -> Result<Condition, SyntaxError> {
        match self.peek() {
            Some('!') if !self.starts_with("!=") => {
                self.enter()?;
                self.at += 1;
                let operand = self.operand()?;
                self.depth -= 1;
                Ok(Condition::Not(Box::new(operand)))
            }
            Some('(') => {
                self.enter()?;
                self.at += 1;
                let condition = self.any()?;
                if !self.eat(")") {
                    return Err(self.unexpected("`&&`, `||` or `)`"));
                }
                self.depth -= 1;
                Ok(condition)
            }
            _ => Ok(Condition::Key(self.word(OPERAND)?)),
        }
    }

    fn enter(&mut self) -> Result<(), SyntaxError> {
        self.depth += 1;
        if self.depth <= Condition::MAX_DEPTH {
            return Ok(());
        }
        Err(self.error(
            self.at,
            "the condition is nested too deep",
            format!(
                "at most {} parentheses and `!` inside each other",
                Condition::MAX_DEPTH
            ),
            "make the condition simpler",
        ))
    }

    fn word(&mut self, expected: &str) -> Result<String, SyntaxError> {
        self.peek();
        let rest = &self.text[self.at..];
        let end = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
        if end == 0 {
            return Err(self.unexpected(expected));
        }
        self.at += end;
        Ok(rest[..end].to_owned())
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn starts_with(&mut self, token: &str) -> bool {
        self.peek();
        self.text[self.at..].starts_with(token)
    }

    /// The next character that is not a space; `at` moves to it.
    fn peek(&mut self) -> Option<char> {
        let rest = self.text[self.at..].trim_start();
        self.at = self.text.len() - rest.len();
        rest.chars().next()
    }

    fn unexpected(&mut self, expected: &str) -> SyntaxError {
        let found = self.peek();
        let rest = &self.text[self.at..];
        let message = match found {
            None => "the condition ends too early".to_owned(),
            // A comparison is easier to see whole.
            Some(_) if rest.starts_with("==") || rest.starts_with("!=") => {
                format!("unexpected `{}`", &rest[..2])
            }
            Some(found) => format!("unexpected `{found}`"),
        };
        let fix = match found {
            Some('&') => "write `&&`",
            Some('|') => "write `||`",
            Some('=') => "write `key == value`",
            Some(found) if !found.is_ascii() || "\"'".contains(found) => {
                "keys and values are ASCII letters, digits, `-`, `_` and `.`, without quotes"
            }
            _ => "correct the condition",
        };
        self.error(self.at, message, expected, fix)
    }

    fn error(
        &self,
        offset: usize,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: &str,
    ) -> SyntaxError {
        let code = ErrorCode::ConditionsSyntax;
        SyntaxError::new(code, self.text, offset, message, expected, fix)
    }
}

/// A character of a key or of a value: they are ids and names of the core and of plugins.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}
