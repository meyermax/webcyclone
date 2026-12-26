//! JSON as a tree, also of a text that is being typed: what is wrong is said, and the rest is read on.

use std::ops::Range;

use super::{
    DEEPEST, Id, Parsed, Problem, Property, Slot, Step, Tree, Value, Written, Wrong, same_keys,
};

/// JSON with comments has them, and commas after the last value, as the settings of TypeScript and of the editors do.
pub fn parse(text: &str, with_comments: bool) -> Parsed {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        end: 0,
        after_blanks: 0,
        with_comments,
        tree: Tree::default(),
        problems: Vec::new(),
    };
    // The mark of UTF-8 that some editors write.
    if text.starts_with('\u{feff}') {
        reader.at = '\u{feff}'.len_utf8();
    }
    reader.blanks();
    if reader.at < text.len() {
        reader.value(None, 0);
        reader.blanks();
        if reader.at < text.len() {
            let rest = reader.at..text.trim_end().len();
            reader.wrong(rest, Wrong::AfterTheEnd);
        }
    }
    reader.problems.sort_by_key(|problem| problem.range.start);
    Parsed {
        tree: reader.tree,
        problems: reader.problems,
    }
}

/// What may be written at a byte of the text; `None`: nothing, such as in a comment or behind a value.
pub fn slot(text: &str, tree: &Tree, at: usize) -> Option<Slot> {
    let Some(id) = tree.at(at) else {
        // A file without a value yet.
        let is_empty = tree.root().is_none() && text[..at].trim().is_empty();
        return is_empty.then_some(Slot::Value {
            parent: None,
            step: None,
            written: Written {
                range: at..at,
                quoted: None,
            },
        });
    };
    let nothing = Written {
        range: at..at,
        quoted: None,
    };
    let before = text[..at].trim_end();
    match &tree.nodes[id].value {
        Value::Object(properties) => {
            let typed = properties.iter().position(|own| own.has_key_at(at));
            if let Some(typed) = typed {
                let written = written(text, &properties[typed].key_range, at)?;
                return Some(Slot::Key {
                    object: id,
                    typed: Some(typed),
                    written,
                });
            }
            if before.ends_with(':') {
                let mut own = properties.iter().rev();
                let own = own.find(|property| property.key_range.end < at)?;
                return Some(Slot::Value {
                    parent: Some(id),
                    step: Some(Step::Key(own.key.clone())),
                    written: nothing,
                });
            }
            let is_free = at > tree.nodes[id].range.start && before.ends_with(['{', ',']);
            is_free.then_some(Slot::Key {
                object: id,
                typed: None,
                written: nothing,
            })
        }
        Value::Array(items) => {
            let is_free = at > tree.nodes[id].range.start && before.ends_with(['[', ',']);
            let number = items
                .iter()
                .take_while(|item| tree.nodes[**item].range.end < at);
            let number = number.count();
            is_free.then_some(Slot::Value {
                parent: Some(id),
                step: Some(Step::Item(number)),
                written: nothing,
            })
        }
        _ => Some(Slot::Value {
            parent: tree.nodes[id].parent,
            step: tree.path(id).pop(),
            written: written(text, &tree.nodes[id].range, at)?,
        }),
    }
}

/// A word or a string without its quotes; `None`: the byte is outside of the quotes.
fn written(text: &str, range: &Range<usize>, at: usize) -> Option<Written> {
    let own = &text[range.clone()];
    let Some(quote) = own
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''))
    else {
        return Some(Written {
            range: range.clone(),
            quoted: None,
        });
    };
    let has_end = own.len() > 1 && own.ends_with(quote);
    let inside = range.start + 1..range.end - usize::from(has_end);
    let is_inside = inside.start <= at && at <= inside.end;
    is_inside.then_some(Written {
        range: inside,
        quoted: Some(has_end),
    })
}

struct Reader<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    /// Where the last word or sign ends, and where the blanks behind it do.
    end: usize,
    after_blanks: usize,
    with_comments: bool,
    tree: Tree,
    problems: Vec<Problem>,
}

impl Reader<'_> {
    fn wrong(&mut self, range: Range<usize>, wrong: Wrong) {
        self.problems.push(Problem { range, wrong });
    }

    fn byte(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// Goes over the blanks and the comments.
    fn blanks(&mut self) {
        if self.at != self.after_blanks {
            self.end = self.at;
        }
        self.over_the_blanks();
        self.after_blanks = self.at;
    }

    fn over_the_blanks(&mut self) {
        let text = self.text;
        loop {
            let rest = &text[self.at..];
            let length = match self.byte() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => 1,
                Some(b'/') if rest.starts_with("//") => {
                    self.comment(rest.find('\n').unwrap_or(rest.len()))
                }
                Some(b'/') if rest.starts_with("/*") => {
                    self.comment(rest.find("*/").map_or(rest.len(), |end| end + 2))
                }
                _ => return,
            };
            self.at += length;
        }
    }

    fn comment(&mut self, length: usize) -> usize {
        if !self.with_comments {
            self.wrong(self.at..self.at + length, Wrong::Comment);
        }
        length
    }

    /// Reads the value at the place; there is one, or it is `Nothing` and the reader stays.
    fn value(&mut self, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let Some(first) = self.byte() else {
            self.wrong(from..from, Wrong::NoValue);
            return self.tree.add(parent, from..from, Value::Nothing);
        };
        match first {
            b'{' | b'[' if depth >= DEEPEST => {
                self.over_the_brackets();
                self.tree.add(parent, from..self.at, Value::Nothing)
            }
            b'{' => self.object(parent, depth),
            b'[' => self.array(parent, depth),
            b'"' | b'\'' => {
                let text = self.string();
                self.tree.add(parent, from..self.at, Value::Text(text))
            }
            b',' | b'}' | b']' | b':' => {
                self.wrong(from..from + 1, Wrong::NoValue);
                self.tree.add(parent, from..from, Value::Nothing)
            }
            _ => {
                let word = self.word();
                let range = from..self.at;
                let value = self.value_of(word, &range);
                self.tree.add(parent, range, value)
            }
        }
    }

    /// The letters up to the next blank or sign of JSON; one at least.
    fn word(&mut self) -> Range<usize> {
        let from = self.at;
        let rest = &self.text[from..];
        let end = rest.find(|sign: char| sign.is_whitespace() || ",:{}[]\"'/".contains(sign));
        let end = end.unwrap_or(rest.len());
        let first = rest.chars().next().map_or(0, char::len_utf8);
        self.at = from + end.max(first);
        from..self.at
    }

    fn value_of(&mut self, word: Range<usize>, range: &Range<usize>) -> Value {
        let text = self.text;
        let word = &text[word];
        match word {
            "true" => return Value::Boolean(true),
            "false" => return Value::Boolean(false),
            "null" => return Value::Null,
            _ => {}
        }
        let is_a_number =
            word.starts_with(|sign: char| sign.is_ascii_digit() || "-+.".contains(sign));
        if !is_a_number {
            let word = word.to_owned();
            self.wrong(range.clone(), Wrong::UnknownWord(word));
            return Value::Nothing;
        }
        if !is_number(word) {
            self.wrong(range.clone(), Wrong::BadNumber);
        }
        word.parse().map_or(Value::Nothing, Value::Number)
    }

    /// Reads a string from its quote to its end, which is the end of the line at the latest.
    fn string(&mut self) -> String {
        let from = self.at;
        let quote = self.bytes[from];
        let mut text = String::new();
        let mut signs = self.text[from + 1..].char_indices();
        let mut end = None;
        while let Some((at, sign)) = signs.next() {
            let at = from + 1 + at;
            match sign {
                sign if u32::from(sign) == u32::from(quote) => {
                    end = Some(at + 1);
                    break;
                }
                '\n' => {
                    self.at = at;
                    self.wrong(from..at, Wrong::NoQuote);
                    return text;
                }
                '\\' => match signs.next() {
                    Some((_, 'u')) => {
                        let digits = self.text.get(at + 2..at + 6);
                        let code = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
                        if code.is_none() {
                            self.wrong(at..at + 2, Wrong::BadEscape);
                            continue;
                        }
                        // Two of them are one letter of a higher plane; the tree has a sign for it.
                        text.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
                        for _ in 0..4 {
                            signs.next();
                        }
                    }
                    Some((_, escaped)) => {
                        let read = match escaped {
                            '"' | '\\' | '/' => escaped,
                            'b' => '\u{8}',
                            'f' => '\u{c}',
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            _ => {
                                let end = at + 1 + escaped.len_utf8();
                                self.wrong(at..end, Wrong::BadEscape);
                                escaped
                            }
                        };
                        text.push(read);
                        if escaped == '\n' {
                            self.at = at + 1;
                            self.wrong(from..at + 1, Wrong::NoQuote);
                            return text;
                        }
                    }
                    None => break,
                },
                sign => text.push(sign),
            }
        }
        self.at = end.unwrap_or(self.text.len());
        if end.is_none() {
            self.wrong(from..self.at, Wrong::NoQuote);
        } else if quote == b'\'' {
            self.wrong(from..self.at, Wrong::WrongQuotes);
        }
        text
    }

    /// Goes over a bracket with everything in it.
    fn over_the_brackets(&mut self) {
        let mut open = 0_usize;
        while let Some(byte) = self.byte() {
            match byte {
                b'{' | b'[' => open += 1,
                b'}' | b']' => open -= 1,
                b'"' => {
                    self.string();
                    continue;
                }
                _ => {}
            }
            self.at += self.text[self.at..]
                .chars()
                .next()
                .map_or(1, char::len_utf8);
            if open == 0 {
                return;
            }
        }
    }

    fn array(&mut self, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let id = self.tree.add(parent, from..from, Value::Array(Vec::new()));
        let mut items = Vec::new();
        self.at += 1;
        let mut comma: Option<usize> = None;
        // Something else was said of the place between two values.
        let mut is_said = false;
        loop {
            self.blanks();
            match self.byte() {
                None => {
                    self.wrong(from..from + 1, Wrong::NotClosed('['));
                    break;
                }
                Some(b']') => {
                    self.last_comma(comma);
                    self.at += 1;
                    break;
                }
                // The bracket of somebody around: this one is not closed.
                Some(b'}') => {
                    self.wrong(from..from + 1, Wrong::NotClosed('['));
                    break;
                }
                Some(b',') => {
                    self.wrong(self.at..self.at + 1, Wrong::NoValue);
                    items.push(self.tree.add(Some(id), self.at..self.at, Value::Nothing));
                    comma = Some(self.at);
                    self.at += 1;
                    continue;
                }
                Some(b':') => {
                    self.wrong(self.at..self.at + 1, Wrong::Unexpected(':'));
                    self.at += 1;
                    is_said = true;
                    continue;
                }
                Some(_) => {}
            }
            if !items.is_empty() && comma.is_none() && !is_said {
                self.no_comma();
            }
            is_said = false;
            items.push(self.value(Some(id), depth + 1));
            self.blanks();
            comma = self.comma();
        }
        self.tree.nodes[id].range.end = self.at;
        self.tree.nodes[id].value = Value::Array(items);
        id
    }

    /// Goes over the comma at the place and says where it was.
    fn comma(&mut self) -> Option<usize> {
        let at = (self.byte() == Some(b',')).then_some(self.at);
        self.at += usize::from(at.is_some());
        at
    }

    fn last_comma(&mut self, comma: Option<usize>) {
        if let (Some(at), false) = (comma, self.with_comments) {
            self.wrong(at..at + 1, Wrong::LastComma);
        }
    }

    /// The last letter of the value before has to be followed by one.
    fn no_comma(&mut self) {
        let before = self.text[..self.end].char_indices().next_back();
        self.wrong(before.map_or(0, |(at, _)| at)..self.end, Wrong::NoComma);
    }

    /// Whether the word at the place is the value of the key before, whose colon is missing: no colon stands after it.
    fn is_the_value(&mut self) -> bool {
        let (at, problems) = (self.at, self.problems.len());
        match self.byte() {
            None | Some(b',' | b'}' | b']') => return false,
            Some(b'"' | b'\'') => drop(self.string()),
            Some(b'{' | b'[') => return true,
            Some(_) => drop(self.word()),
        }
        self.over_the_blanks();
        let is_a_key = self.byte() == Some(b':');
        self.at = at;
        self.problems.truncate(problems);
        !is_a_key
    }

    fn object(&mut self, parent: Option<Id>, depth: usize) -> Id {
        let from = self.at;
        let id = self.tree.add(parent, from..from, Value::Object(Vec::new()));
        let mut properties: Vec<Property> = Vec::new();
        self.at += 1;
        let mut comma: Option<usize> = None;
        loop {
            self.blanks();
            let start = self.at;
            match self.byte() {
                None => {
                    self.wrong(from..from + 1, Wrong::NotClosed('{'));
                    break;
                }
                Some(b'}') => {
                    self.last_comma(comma);
                    self.at += 1;
                    break;
                }
                Some(b']') => {
                    self.wrong(from..from + 1, Wrong::NotClosed('{'));
                    break;
                }
                Some(b',') => {
                    self.wrong(start..start + 1, Wrong::NoKey);
                    comma = Some(start);
                    self.at += 1;
                    continue;
                }
                Some(sign @ (b'[' | b'{')) => {
                    self.wrong(start..start + 1, Wrong::Unexpected(char::from(sign)));
                    self.over_the_brackets();
                    comma = self.comma();
                    continue;
                }
                Some(b':') => {
                    self.wrong(start..start + 1, Wrong::NoKey);
                    self.at += 1;
                    self.blanks();
                    self.value(Some(id), depth + 1);
                    self.blanks();
                    comma = self.comma();
                    continue;
                }
                Some(_) => {}
            }
            if !properties.is_empty() && comma.is_none() {
                self.no_comma();
            }
            let key = match self.byte() {
                Some(b'"' | b'\'') => self.string(),
                _ => {
                    let word = self.word();
                    self.wrong(word.clone(), Wrong::WrongQuotes);
                    self.text[word].to_owned()
                }
            };
            let key_range = start..self.at;
            self.blanks();
            let value = match self.byte() {
                Some(b':') => {
                    self.at += 1;
                    self.blanks();
                    self.value(Some(id), depth + 1)
                }
                _ => {
                    self.wrong(key_range.clone(), Wrong::NoColon);
                    match self.is_the_value() {
                        true => self.value(Some(id), depth + 1),
                        // The next key is typed already.
                        false => {
                            let end = key_range.end;
                            self.tree.add(Some(id), end..end, Value::Nothing)
                        }
                    }
                }
            };
            properties.push(Property {
                key,
                key_range,
                value,
            });
            self.blanks();
            comma = self.comma();
        }
        same_keys(&properties, &mut self.problems);
        self.tree.nodes[id].range.end = self.at;
        self.tree.nodes[id].value = Value::Object(properties);
        id
    }
}

/// Whether a word is a number of JSON: `-12.5e+3`, not `012`, `.5` nor `+1`.
fn is_number(word: &str) -> bool {
    let word = word.strip_prefix('-').unwrap_or(word);
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (number, power) = match word.split_once(['e', 'E']) {
        Some((number, power)) => (
            number,
            Some(power.strip_prefix(['+', '-']).unwrap_or(power)),
        ),
        None => (word, None),
    };
    let (whole, part) = match number.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (number, None),
    };
    let starts_right = whole == "0" || !whole.starts_with('0');
    digits(whole) && starts_right && part.is_none_or(digits) && power.is_none_or(digits)
}

#[cfg(test)]
mod tests {
    use super::{super::Step, *};

    /// What is wrong in a text, with the pieces it is said of.
    fn wrong(text: &str) -> Vec<(&str, Wrong)> {
        let problems = parse(text, false).problems.into_iter();
        problems
            .map(|problem| (&text[problem.range], problem.wrong))
            .collect()
    }

    /// The tree as JSON without blanks; `?` is a value that is not there.
    fn shown(tree: &Tree, id: Id) -> String {
        let list = |items: Vec<String>| items.join(",");
        match &tree.nodes[id].value {
            Value::Object(properties) => {
                let properties = properties.iter();
                let properties =
                    properties.map(|it| format!("{}:{}", it.key, shown(tree, it.value)));
                format!("{{{}}}", list(properties.collect()))
            }
            Value::Array(items) => {
                let items = items.iter().map(|item| shown(tree, *item));
                format!("[{}]", list(items.collect()))
            }
            Value::Text(text) => format!("{text:?}"),
            Value::Number(number) => number.to_string(),
            Value::Boolean(is) => is.to_string(),
            Value::Null => "null".into(),
            Value::Nothing => "?".into(),
        }
    }

    fn read(text: &str) -> String {
        let tree = parse(text, true).tree;
        tree.root().map_or(String::new(), |root| shown(&tree, root))
    }

    /// LG-061: a right text has nothing wrong, whatever is in it.
    #[test]
    fn l3_lg061_a_right_text_is_a_tree() {
        let text = "\u{feff} {\"a\": [1, -2.5e+3, 0], \"б\": {\"c\": \"d\\n\\u0041\\\"\"}, \"e\": null, \"f\": true} \n";
        assert_eq!(wrong(text), []);
        assert_eq!(
            read(text),
            "{a:[1,-2500,0],б:{c:\"d\\nA\\\"\"},e:null,f:true}"
        );
        for text in ["", " \n", "1", "\"a\"", "[]", "{}", "[[], {}]"] {
            assert_eq!(wrong(text), [], "{text}");
        }
        assert_eq!(parse("", false).tree.root(), None);
    }

    /// LG-061: what is wrong is said where it is, once, and the rest is read.
    #[test]
    fn l3_lg061_what_is_wrong_is_said() {
        for (text, expected, tree) in [
            ("{\"a\": 1,}", vec![(",", Wrong::LastComma)], "{a:1}"),
            ("[1, 2, ]", vec![(",", Wrong::LastComma)], "[1,2]"),
            ("[1 2]", vec![("1", Wrong::NoComma)], "[1,2]"),
            (
                "{\"a\": 1\n \"b\": 2}",
                vec![("1", Wrong::NoComma)],
                "{a:1,b:2}",
            ),
            ("{\"a\" 1}", vec![("\"a\"", Wrong::NoColon)], "{a:1}"),
            (
                "{\"a\"\n\"b\": 1}",
                vec![("\"a\"", Wrong::NoColon), ("\"", Wrong::NoComma)],
                "{a:?,b:1}",
            ),
            ("{\"a\": }", vec![("}", Wrong::NoValue)], "{a:?}"),
            (
                "{\"a\":",
                vec![("{", Wrong::NotClosed('{')), ("", Wrong::NoValue)],
                "{a:?}",
            ),
            ("[1,,2]", vec![(",", Wrong::NoValue)], "[1,?,2]"),
            ("{, \"a\": 1}", vec![(",", Wrong::NoKey)], "{a:1}"),
            (
                "{\"a\": 1, \"a\": 2}",
                vec![("\"a\"", Wrong::SameKey("a".into()))],
                "{a:1,a:2}",
            ),
            (
                "{a: 'b'}",
                vec![("a", Wrong::WrongQuotes), ("'b'", Wrong::WrongQuotes)],
                "{a:\"b\"}",
            ),
            ("[\"a\n, 1]", vec![("\"a", Wrong::NoQuote)], "[\"a\",1]"),
            (
                "[\"a",
                vec![("[", Wrong::NotClosed('[')), ("\"a", Wrong::NoQuote)],
                "[\"a\"]",
            ),
            (
                "[\"\\x\\u12\"]",
                vec![("\\x", Wrong::BadEscape), ("\\u", Wrong::BadEscape)],
                "[\"x12\"]",
            ),
            (
                "[01, .5, 1., +1]",
                vec![
                    ("01", Wrong::BadNumber),
                    (".5", Wrong::BadNumber),
                    ("1.", Wrong::BadNumber),
                    ("+1", Wrong::BadNumber),
                ],
                "[1,0.5,1,1]",
            ),
            (
                "[True, undefined]",
                vec![
                    ("True", Wrong::UnknownWord("True".into())),
                    ("undefined", Wrong::UnknownWord("undefined".into())),
                ],
                "[?,?]",
            ),
            ("{} []", vec![("[]", Wrong::AfterTheEnd)], "{}"),
            ("[{\"a\": 1]", vec![("{", Wrong::NotClosed('{'))], "[{a:1}]"),
            ("{\"a\": [1}", vec![("[", Wrong::NotClosed('['))], "{a:[1]}"),
            (
                "{[1], \"a\": 1}",
                vec![("[", Wrong::Unexpected('['))],
                "{a:1}",
            ),
            ("[1: 2]", vec![(":", Wrong::Unexpected(':'))], "[1,2]"),
            (
                "[é 1]",
                vec![("é", Wrong::NoComma), ("é", Wrong::UnknownWord("é".into()))],
                "[?,1]",
            ),
            (
                "// a\n[/* b */]",
                vec![("// a", Wrong::Comment), ("/* b */", Wrong::Comment)],
                "[]",
            ),
        ] {
            let mut found = wrong(text);
            let mut expected = expected;
            let by_place = |one: &(&str, Wrong)| format!("{one:?}");
            found.sort_by_key(by_place);
            expected.sort_by_key(by_place);
            assert_eq!(found, expected, "{text}");
            assert_eq!(read(text), tree, "{text}");
        }
    }

    /// The settings of TypeScript have comments and commas at the end.
    #[test]
    fn l3_lg061_json_with_comments_has_them() {
        let text = "// a\n{ /* b */ \"c\": [1, 2,], // d\n}";
        assert_eq!(parse(text, true).problems, []);
        assert_eq!(read(text), "{c:[1,2]}");
    }

    /// The values around a place and the way to it.
    #[test]
    fn l3_the_tree_says_what_is_at_a_place() {
        let text = "{\"a\": {\"b\": [1, {\"c\": 23}]}, \"d\": 4}";
        let tree = parse(text, false).tree;
        let at = |what: &str| text.find(what).unwrap();
        let path = tree.path(tree.at(at("3")).unwrap());
        let key = |key: &str| Step::Key(key.into());
        assert_eq!(path, [key("a"), key("b"), Step::Item(1), key("c")]);
        let (object, property) = tree.key_at(at("c\"")).unwrap();
        assert_eq!(property.key, "c");
        assert_eq!(tree.path(object), path[..3]);
        assert!(tree.key_at(at("23")).is_none());
        let of_a = tree.get(0, "a").unwrap();
        assert!(tree.get(of_a, "b").is_some() && tree.get(of_a, "d").is_none());
        assert_eq!(tree.at(text.len() + 1), None);
    }

    /// The places where something may be written, `|` is the caret.
    #[test]
    fn l3_lg062_what_may_be_written_at_a_place() {
        let slot_of = |marked: &str| {
            let at = marked.find('|').unwrap();
            let text = marked.replacen('|', "", 1);
            let found = slot(&text, &parse(&text, true).tree, at)?;
            let (what, written) = match found {
                Slot::Key { typed, written, .. } => (format!("key {typed:?}"), written),
                Slot::Value { step, written, .. } => (format!("value {step:?}"), written),
            };
            let own = text[written.range].to_owned();
            Some(format!("{what} {own:?} {:?}", written.quoted))
        };
        for (text, expected) in [
            ("|", Some("value None \"\" None")),
            ("{|}", Some("key None \"\" None")),
            ("{\"a\": 1, |}", Some("key None \"\" None")),
            ("{\"a\": 1 |}", None),
            ("{\"na|m\"}", Some("key Some(0) \"nam\" Some(true)")),
            ("{\"na|", Some("key Some(0) \"na\" Some(false)")),
            ("{\"b\": 1, na|}", Some("key Some(1) \"na\" None")),
            ("{|\"a\": 1}", None),
            ("{\"a\": |}", Some("value Some(Key(\"a\")) \"\" None")),
            ("{\"a\":|\n}", Some("value Some(Key(\"a\")) \"\" None")),
            ("{\"a\": tr|}", Some("value Some(Key(\"a\")) \"tr\" None")),
            (
                "{\"a\": \"b|\"}",
                Some("value Some(Key(\"a\")) \"b\" Some(true)"),
            ),
            ("[|]", Some("value Some(Item(0)) \"\" None")),
            ("[1, |]", Some("value Some(Item(1)) \"\" None")),
            ("[1, \"|\"]", Some("value Some(Item(1)) \"\" Some(true)")),
            ("|{}", None),
            ("{}|", None),
        ] {
            assert_eq!(slot_of(text).as_deref(), expected, "{text}");
        }
    }

    /// A text of many brackets does not end the program, and a long one is read in no time that a person sees.
    #[test]
    fn l3_pf1_a_deep_or_a_long_text_is_read() {
        let deep = "[".repeat(100_000);
        assert!(!parse(&deep, false).problems.is_empty());
        let deep = format!("{}{}", "[".repeat(1_000), "]".repeat(1_000));
        assert_eq!(parse(&deep, false).problems, []);
        let long = format!(
            "[{}1]",
            "{\"name\": \"value\", \"n\": 12},\n".repeat(20_000)
        );
        let started = std::time::Instant::now();
        assert_eq!(parse(&long, false).problems, []);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    /// Whether a value of the tree is the one that `serde_json` has read.
    fn is_the_same(tree: &Tree, id: Id, other: &serde_json::Value) -> bool {
        use serde_json::Value as Json;

        match (&tree.nodes[id].value, other) {
            (Value::Object(own), Json::Object(others)) => {
                own.len() == others.len()
                    && own.iter().all(|property| {
                        let other = others.get(&property.key);
                        other.is_some_and(|other| is_the_same(tree, property.value, other))
                    })
            }
            (Value::Array(own), Json::Array(others)) => {
                let mut both = own.iter().zip(others);
                own.len() == others.len() && both.all(|(id, other)| is_the_same(tree, *id, other))
            }
            (Value::Text(own), Json::String(other)) => own == other,
            (Value::Number(own), Json::Number(other)) => Some(*own) == other.as_f64(),
            (Value::Boolean(own), Json::Bool(other)) => own == other,
            (Value::Null, Json::Null) => true,
            _ => false,
        }
    }

    /// LG-061: the files of JSON of this repository, written by many hands and programs, are read as `serde_json` reads
    /// them.
    #[test]
    fn l3_lg061_the_files_of_this_repository() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let places = [
            "scripts/benchmark",
            "docs/plans/stage-0",
            "crates/app/tests",
        ];
        let mut waiting = places.map(|place| root.join(place)).to_vec();
        let mut read = 0;
        while let Some(directory) = waiting.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    waiting.push(path);
                    continue;
                }
                if path.extension().is_none_or(|extension| extension != "json") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                // One that is wrong on purpose is of another test.
                let Ok(other) = serde_json::from_str(&text) else {
                    continue;
                };
                let own = parse(&text, false);
                assert_eq!(own.problems, [], "{}", path.display());
                let is_right = is_the_same(&own.tree, own.tree.root().unwrap(), &other);
                assert!(is_right, "{}", path.display());
                read += 1;
            }
        }
        assert!(read > 50, "{read}");
    }
}
