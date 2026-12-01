//! A reader of JSON (RFC 8259) for `package.json`: the plugin depends on nothing but the plugin API (AR-3,
//! docs/decisions/0060), and of a `package.json` it needs a few fields. Strict, as `JSON.parse` of Node.js
//! is: a file that Node.js refuses is a broken package for npm too. What is wrong is said with its line and
//! column, which the user looks for in the editor.

use std::collections::HashMap;

/// A value of JSON. Numbers are not needed, so their value is not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Null,
    Bool(bool),
    Number,
    String(String),
    Array(Vec<Value>),
    /// The members in the order of the text. A name that comes twice keeps its first place and its last
    /// value, as `JSON.parse` does.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// The member of an object.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Object(members) => members
                .iter()
                .find(|(member, _)| member == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }
}

/// Where the text stops being JSON. Lines and columns start at 1; a column counts characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub kind: ErrorKind,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A character that cannot be there.
    Unexpected(char),
    /// The text ends before the value does.
    End,
    /// Values inside values deeper than [`DEPTH`].
    TooDeep,
}

/// How deep values may be inside each other: a `package.json` is a few levels deep, and a file of a
/// thousand `[` must not take the stack.
const DEPTH: usize = 128;

pub fn parse(text: &str) -> Result<Value, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser {
        chars: text.chars().peekable(),
        line: 1,
        column: 1,
    };
    parser.whitespace();
    let value = parser.value(0)?;
    parser.whitespace();
    match parser.chars.peek() {
        None => Ok(value),
        Some(&character) => Err(parser.error(ErrorKind::Unexpected(character))),
    }
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    /// Of the next character.
    line: usize,
    column: usize,
}

impl Parser<'_> {
    fn error(&self, kind: ErrorKind) -> ParseError {
        ParseError {
            kind,
            line: self.line,
            column: self.column,
        }
    }

    fn next(&mut self) -> Result<char, ParseError> {
        let character = self
            .chars
            .next()
            .ok_or_else(|| self.error(ErrorKind::End))?;
        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Ok(character)
    }

    fn peek(&mut self) -> Result<char, ParseError> {
        match self.chars.peek() {
            Some(&character) => Ok(character),
            None => Err(self.error(ErrorKind::End)),
        }
    }

    /// Takes the next character if it is this one.
    fn expect(&mut self, expected: char) -> Result<(), ParseError> {
        match self.peek()? {
            character if character == expected => self.next().map(drop),
            character => Err(self.error(ErrorKind::Unexpected(character))),
        }
    }

    fn whitespace(&mut self) {
        while let Some(' ' | '\t' | '\n' | '\r') = self.chars.peek() {
            let _ = self.next();
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, ParseError> {
        if depth > DEPTH {
            return Err(self.error(ErrorKind::TooDeep));
        }
        match self.peek()? {
            '{' => self.object(depth),
            '[' => self.array(depth),
            '"' => self.string().map(Value::String),
            't' => self.word("true", Value::Bool(true)),
            'f' => self.word("false", Value::Bool(false)),
            'n' => self.word("null", Value::Null),
            '-' | '0'..='9' => self.number(),
            character => Err(self.error(ErrorKind::Unexpected(character))),
        }
    }

    fn word(&mut self, word: &str, value: Value) -> Result<Value, ParseError> {
        for expected in word.chars() {
            self.expect(expected)?;
        }
        Ok(value)
    }

    fn object(&mut self, depth: usize) -> Result<Value, ParseError> {
        self.expect('{')?;
        let mut members: Vec<(String, Value)> = Vec::new();
        // Where each name is in `members`: a name that comes again is found at once, not by a search of all
        // the names before it, which made a file of 80 000 names cost 14 s (finding 9 of the review B).
        let mut places: HashMap<String, usize> = HashMap::new();
        self.whitespace();
        if self.peek()? == '}' {
            self.next()?;
            return Ok(Value::Object(members));
        }
        loop {
            self.whitespace();
            if self.peek()? != '"' {
                let character = self.peek()?;
                return Err(self.error(ErrorKind::Unexpected(character)));
            }
            let name = self.string()?;
            self.whitespace();
            self.expect(':')?;
            self.whitespace();
            let value = self.value(depth + 1)?;
            match places.get(&name) {
                Some(&place) => members[place].1 = value,
                None => {
                    places.insert(name.clone(), members.len());
                    members.push((name, value));
                }
            }
            self.whitespace();
            match self.next()? {
                ',' => continue,
                '}' => return Ok(Value::Object(members)),
                character => return Err(self.before(character)),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, ParseError> {
        self.expect('[')?;
        let mut items = Vec::new();
        self.whitespace();
        if self.peek()? == ']' {
            self.next()?;
            return Ok(Value::Array(items));
        }
        loop {
            self.whitespace();
            items.push(self.value(depth + 1)?);
            self.whitespace();
            match self.next()? {
                ',' => continue,
                ']' => return Ok(Value::Array(items)),
                character => return Err(self.before(character)),
            }
        }
    }

    /// The error of a character that was taken already: its place is one column back.
    fn before(&self, character: char) -> ParseError {
        ParseError {
            kind: ErrorKind::Unexpected(character),
            line: self.line,
            column: self.column.saturating_sub(1).max(1),
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.expect('"')?;
        let mut text = String::new();
        loop {
            let character = self.peek()?;
            match character {
                '"' => {
                    self.next()?;
                    return Ok(text);
                }
                '\\' => {
                    self.next()?;
                    self.escape(&mut text)?;
                }
                // Control characters are written as escapes.
                '\u{0}'..='\u{1f}' => return Err(self.error(ErrorKind::Unexpected(character))),
                _ => text.push(self.next()?),
            }
        }
    }

    fn escape(&mut self, text: &mut String) -> Result<(), ParseError> {
        let character = self.peek()?;
        let escaped = match character {
            '"' => '"',
            '\\' => '\\',
            '/' => '/',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                self.next()?;
                let unit = self.hex()?;
                // A pair of surrogates is one character; one alone is not text, as in `JSON.parse` of a
                // file that is read as UTF-8.
                let character = match unit {
                    0xd800..=0xdbff => {
                        self.expect('\\')?;
                        self.expect('u')?;
                        let low = self.hex()?;
                        let joined = (0xdc00..=0xdfff)
                            .contains(&low)
                            .then(|| 0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00));
                        joined.and_then(char::from_u32)
                    }
                    unit => char::from_u32(unit),
                };
                text.push(character.unwrap_or('\u{fffd}'));
                return Ok(());
            }
            character => return Err(self.error(ErrorKind::Unexpected(character))),
        };
        self.next()?;
        text.push(escaped);
        Ok(())
    }

    fn hex(&mut self) -> Result<u32, ParseError> {
        let mut unit = 0;
        for _ in 0..4 {
            let character = self.peek()?;
            let digit = character
                .to_digit(16)
                .ok_or_else(|| self.error(ErrorKind::Unexpected(character)))?;
            self.next()?;
            unit = unit * 16 + digit;
        }
        Ok(unit)
    }

    fn number(&mut self) -> Result<Value, ParseError> {
        if self.peek()? == '-' {
            self.next()?;
        }
        match self.peek()? {
            '0' => {
                self.next()?;
            }
            '1'..='9' => self.digits()?,
            character => return Err(self.error(ErrorKind::Unexpected(character))),
        }
        if self.chars.peek() == Some(&'.') {
            self.next()?;
            self.first_digit()?;
            self.digits()?;
        }
        if let Some('e' | 'E') = self.chars.peek() {
            self.next()?;
            if let Some('+' | '-') = self.chars.peek() {
                self.next()?;
            }
            self.first_digit()?;
            self.digits()?;
        }
        Ok(Value::Number)
    }

    fn first_digit(&mut self) -> Result<(), ParseError> {
        match self.peek()? {
            '0'..='9' => Ok(()),
            character => Err(self.error(ErrorKind::Unexpected(character))),
        }
    }

    fn digits(&mut self) -> Result<(), ParseError> {
        while let Some('0'..='9') = self.chars.peek() {
            self.next()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(members: &[(&str, Value)]) -> Value {
        let members = members.iter();
        Value::Object(
            members
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
        )
    }

    fn text(text: &str) -> Value {
        Value::String(text.into())
    }

    /// RUN-2, REL-1 (finding 9 of the review B): an object of very many names is read in time that grows
    /// with its size, not with its square; a name that comes again keeps its first place and its last value.
    #[test]
    fn rel1_an_object_of_many_names_takes_no_square_time() {
        let count = 100_000;
        let mut text = String::from("{\"a\": 1, ");
        for index in 0..count {
            text.push_str(&format!("\"key-{index:08}\": 0, "));
        }
        text.push_str("\"a\": \"last\"}");
        let began = std::time::Instant::now();
        let value = parse(&text).unwrap();
        let took = began.elapsed();
        assert!(
            took < std::time::Duration::from_secs(10),
            "{count} names took {took:?}: the search for a name that came before is quadratic"
        );
        let Value::Object(members) = &value else {
            panic!("an object");
        };
        assert_eq!(members.len(), count + 1);
        assert_eq!(members[0], ("a".into(), text_value("last")));
    }

    fn text_value(text: &str) -> Value {
        Value::String(text.into())
    }

    #[test]
    fn run2_a_package_json_is_read_with_its_order_and_its_escapes() {
        let source = "\u{feff}{\n  \"name\": \"@acme/веб\",\n  \"version\": \"1.0.0\",\n  \"private\": true,\n  \
                      \"scripts\": {\"build\": \"tsc -p .\", \"say\": \"echo \\\"hi\\\" \\u00e9\\ud83d\\ude00\\n\"},\n  \
                      \"workspaces\": [\"packages/*\"], \"n\": [-1.5e+3, 0, null, false]\n}\n";
        let value = parse(source).unwrap();
        assert_eq!(value.get("name"), Some(&text("@acme/веб")));
        let scripts = object(&[
            ("build", text("tsc -p .")),
            ("say", text("echo \"hi\" é😀\n")),
        ]);
        assert_eq!(value.get("scripts"), Some(&scripts));
        assert_eq!(
            value.get("workspaces"),
            Some(&Value::Array(vec![text("packages/*")]))
        );
        let numbers = vec![
            Value::Number,
            Value::Number,
            Value::Null,
            Value::Bool(false),
        ];
        assert_eq!(value.get("n"), Some(&Value::Array(numbers)));
        // A name twice: the first place, the last value.
        let twice = parse(r#"{"a": "1", "b": "2", "a": "3"}"#).unwrap();
        assert_eq!(twice, object(&[("a", text("3")), ("b", text("2"))]));
    }

    #[test]
    fn run2_what_is_not_json_is_said_with_its_line_and_column() {
        let error = |source: &str| parse(source).unwrap_err();
        let at = |kind, line, column| ParseError { kind, line, column };
        use ErrorKind::{End, TooDeep, Unexpected};
        assert_eq!(
            error("{\n  \"a\": \"1\",\n}"),
            at(Unexpected('}'), 3, 1),
            "a comma before the end"
        );
        assert_eq!(
            error("{\n  \"a\": \"1\"\n  \"b\": 2\n}"),
            at(Unexpected('"'), 3, 3)
        );
        assert_eq!(error("{\"a\": 1"), at(End, 1, 8));
        assert_eq!(error(""), at(End, 1, 1));
        assert_eq!(error("{'a': 1}"), at(Unexpected('\''), 1, 2));
        assert_eq!(error("{\"a\": 01}"), at(Unexpected('1'), 1, 8));
        assert_eq!(error("{\"a\": tru}"), at(Unexpected('}'), 1, 10));
        assert_eq!(error("{\"a\": \"x\ty\"}"), at(Unexpected('\t'), 1, 9));
        assert_eq!(error("{} {}"), at(Unexpected('{'), 1, 4));
        assert_eq!(error("{\"a\": \"\\x\"}"), at(Unexpected('x'), 1, 9));
        assert_eq!(error("// a comment\n{}"), at(Unexpected('/'), 1, 1));
        assert_eq!(error(&"[".repeat(1000)).kind, TooDeep);
        // Cyrillic counts as one column each.
        assert_eq!(error("{\"имя\" 1}"), at(Unexpected('1'), 1, 8));
    }
}
