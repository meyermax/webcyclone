//! The calculator of Search Everywhere (N56, NV-66, docs/decisions/0185): `=2*24`, or an expression without the sign,
//! is worked out in the first row, and Enter copies the result.

use super::{Decor, Row, Target};

/// Expressions inside of each other: more of them are no expression a person types.
const DEEPEST: usize = 50;

/// The row of an expression; `None`: the query is none.
pub(super) fn row(query: &str) -> Option<Row> {
    let value = value(query)?;
    Some(Row {
        detail: Some(rust_i18n::t!("search_everywhere.copies").into_owned()),
        matches: Vec::new(),
        keys: None,
        available: true,
        group: Some(rust_i18n::t!("search_everywhere.calculator").into_owned()),
        target: Target::Copy(value.clone()),
        decor: Decor::default(),
        label: value,
    })
}

/// What an expression gives. Without the sign `=` it has to do something with two numbers, and `2026-12-25` is a date,
/// not a subtraction.
pub(super) fn value(query: &str) -> Option<String> {
    let query = query.trim();
    let asked = query.strip_prefix('=');
    let mut reader = Reader {
        rest: asked.unwrap_or(query).trim_end(),
        depth: 0,
        operations: 0,
    };
    let value = reader.sum()?;
    let is_whole = reader.next().is_none();
    let is_dashes = !query.contains(|character| !matches!(character, '0'..='9' | '-' | '.'));
    let is_meant = asked.is_some() || (reader.operations > 0 && !is_dashes);
    (is_whole && is_meant && value.is_finite()).then(|| written(value))
}

/// As a person writes a number: without what the arithmetic of the machine adds at its end.
fn written(value: f64) -> String {
    if value.abs() >= 1e15 {
        return format!("{value:e}");
    }
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "" | "-" | "-0" | "0" if value != 0. => format!("{value:e}"),
        "-0" => "0".to_owned(),
        text => text.to_owned(),
    }
}

/// Reads an expression from its beginning. Every step gives nothing when what comes is none.
struct Reader<'a> {
    rest: &'a str,
    depth: usize,
    /// How many times two numbers became one.
    operations: usize,
}

impl Reader<'_> {
    /// The next character that is no space.
    fn next(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn takes(&mut self, sign: &str) -> bool {
        self.next();
        match self.rest.strip_prefix(sign) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.takes("+") {
                value += self.product()?;
            } else if self.takes("-") {
                value -= self.product()?;
            } else {
                return Some(value);
            }
            self.operations += 1;
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.signed()?;
        loop {
            if self.takes("*") {
                value *= self.signed()?;
            } else if self.takes("/") {
                value /= self.signed()?;
            } else if self.takes("%") {
                value %= self.signed()?;
            } else {
                return Some(value);
            }
            self.operations += 1;
        }
    }

    /// A power with the signs before it: `-2^2` is `-(2^2)`.
    fn signed(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let value = if self.takes("-") {
            -self.signed()?
        } else {
            let base = self.one()?;
            match self.takes("^") || self.takes("**") {
                true => {
                    self.operations += 1;
                    base.powf(self.signed()?)
                }
                false => base,
            }
        };
        self.depth -= 1;
        Some(value)
    }

    /// A number, an expression in brackets, a constant or a function.
    fn one(&mut self) -> Option<f64> {
        if self.takes("(") {
            let value = self.sum()?;
            return self.takes(")").then_some(value);
        }
        let first = self.next()?;
        let is_of = |character: char| match first.is_ascii_alphabetic() {
            true => character.is_ascii_alphanumeric(),
            false => character.is_ascii_digit() || character == '.',
        };
        let end = self.rest.find(|character| !is_of(character));
        let (word, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        self.rest = rest;
        if !first.is_ascii_alphabetic() {
            return word.parse().ok();
        }
        match word {
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        let function: fn(f64) -> f64 = match word {
            "sqrt" => f64::sqrt,
            "abs" => f64::abs,
            "round" => f64::round,
            "floor" => f64::floor,
            "ceil" => f64::ceil,
            "sin" => f64::sin,
            "cos" => f64::cos,
            "tan" => f64::tan,
            "ln" => f64::ln,
            "log" => f64::log10,
            _ => return None,
        };
        if !self.takes("(") {
            return None;
        }
        let value = self.sum()?;
        self.operations += 1;
        self.takes(")").then(|| function(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(cases: &[(&str, &str)]) {
        for (query, expected) in cases {
            assert_eq!(value(query).as_deref(), Some(*expected), "{query}");
        }
    }

    /// N56, NV-66: the signs in their order, the brackets, the functions; the result is written as a person does.
    #[test]
    fn n56_nv66_an_expression_is_worked_out() {
        all(&[
            ("=2*24", "48"),
            ("= 2 + 3 * 4", "14"),
            ("(2 + 3) * 4", "20"),
            ("10 / 4", "2.5"),
            ("10 % 4", "2"),
            ("=10-3-2", "5"),
            ("10 - 3", "7"),
            ("2 ^ 3 ^ 2", "512"),
            ("2**10", "1024"),
            ("=-2^2", "-4"),
            ("2 * -3", "-6"),
            ("0.1 + 0.2", "0.3"),
            ("sqrt(16) + abs(-1)", "5"),
            ("=round(2*pi)", "6"),
            ("=round(5/2)", "3"),
            ("=7", "7"),
            ("=0", "0"),
            ("=1/3", "0.3333333333"),
            ("=10^20", "1e20"),
            ("=1/10^12", "1e-12"),
        ]);
    }

    /// N56, NV-66: names, dates, halves of an expression and what has no result are no expressions.
    #[test]
    fn n56_nv66_other_queries_are_not() {
        let deep = format!("={}1{}", "(".repeat(500), ")".repeat(500));
        let signs = format!("={}1", "-".repeat(5000));
        let queries = [
            "",
            "=",
            "7",
            "2026-12-25",
            "10-3",
            "2*",
            "2 3",
            "(2*3",
            "2*3)",
            "1.2.3*4",
            "a*b",
            "index.ts",
            "=1/0",
            "=sqrt(-1)",
            "=foo(1)",
            "sqrt 4",
            "sqrt 4)",
            "pi",
            "(7)",
            "src/a",
            &deep,
            &signs,
        ];
        for query in queries {
            assert_eq!(value(query), None, "{query}");
        }
    }
}
