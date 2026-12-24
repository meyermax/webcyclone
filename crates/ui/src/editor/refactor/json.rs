//! The configurations of a project, read (N17): JSON with comments and with commas after the last value, as TypeScript
//! takes it. What is not JSON is nothing: a configuration that is being typed says nothing of the paths.

/// A value: only what the refactorings ask of a configuration is told apart.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
    /// A number, `true`, `false`, `null`.
    Other,
}

impl Json {
    pub fn read(text: &str) -> Option<Self> {
        let mut reader = Reader { text, at: 0 };
        let value = reader.value(0)?;
        reader.skip();
        (reader.at == text.len()).then_some(value)
    }

    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Object(entries) = self else {
            return None;
        };
        // The last one wins, as everywhere.
        let mut entries = entries.iter().rev();
        entries.find(|(own, _)| own == key).map(|(_, value)| value)
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The texts of a list, or the one text.
    pub fn texts(&self) -> Vec<&str> {
        match self {
            Self::List(values) => values.iter().filter_map(Self::text).collect(),
            value => value.text().into_iter().collect(),
        }
    }
}

/// Deeper than this no configuration is.
const DEEPEST: usize = 64;

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    /// Over the spaces and the comments.
    fn skip(&mut self) {
        loop {
            let rest = self.rest();
            let spaces = rest.len()
                - rest
                    .trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n'])
                    .len();
            self.at += spaces;
            let rest = self.rest();
            let comment = match rest.get(..2) {
                Some("//") => rest.find('\n').unwrap_or(rest.len()),
                Some("/*") => rest.find("*/").map_or(rest.len(), |end| end + 2),
                _ => return,
            };
            self.at += comment;
        }
    }

    fn takes(&mut self, what: char) -> bool {
        self.skip();
        let is_it = self.rest().starts_with(what);
        if is_it {
            self.at += what.len_utf8();
        }
        is_it
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > DEEPEST {
            return None;
        }
        if self.takes('{') {
            let mut entries = Vec::new();
            while !self.takes('}') {
                let key = self.string()?;
                if !self.takes(':') {
                    return None;
                }
                entries.push((key, self.value(depth + 1)?));
                if !self.takes(',') && !self.rest().starts_with('}') {
                    return None;
                }
            }
            return Some(Json::Object(entries));
        }
        if self.takes('[') {
            let mut values = Vec::new();
            while !self.takes(']') {
                values.push(self.value(depth + 1)?);
                if !self.takes(',') && !self.rest().starts_with(']') {
                    return None;
                }
            }
            return Some(Json::List(values));
        }
        if self.rest().starts_with('"') {
            return self.string().map(Json::Text);
        }
        let rest = self.rest();
        let end =
            rest.find(|letter: char| !(letter.is_ascii_alphanumeric() || "+-.".contains(letter)));
        let end = end.unwrap_or(rest.len());
        self.at += end;
        (end > 0).then_some(Json::Other)
    }

    fn string(&mut self) -> Option<String> {
        if !self.takes('"') {
            return None;
        }
        let mut text = String::new();
        loop {
            let letter = self.rest().chars().next()?;
            self.at += letter.len_utf8();
            match letter {
                '"' => return Some(text),
                '\n' => return None,
                '\\' => {
                    let escaped = self.rest().chars().next()?;
                    self.at += escaped.len_utf8();
                    text.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'u' => {
                            let code = self.rest().get(..4)?;
                            let code = u32::from_str_radix(code, 16).ok()?;
                            self.at += 4;
                            char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
                        }
                        other => other,
                    });
                }
                _ => text.push(letter),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n17_a_configuration_with_comments_is_read() {
        let text = "{\n  // the paths\n  \"a\": { \"b\": [\"x\\u0041\\\"\", 1, true,], /* c */ },\n  \"d\": \"e\",\n}\n";
        let read = Json::read(text).unwrap();
        let list = read.get("a").and_then(|a| a.get("b")).unwrap();
        assert_eq!(list.texts(), ["xA\""]);
        assert_eq!(read.get("d").and_then(Json::text), Some("e"));
        assert_eq!(read.get("d").unwrap().texts(), ["e"]);
        assert_eq!(read.get("f"), None);
    }

    #[test]
    fn n17_what_is_not_a_configuration_is_nothing() {
        for text in [
            "",
            "{",
            "{ \"a\" }",
            "{ \"a\": 1 } x",
            "[1 2]",
            "{ \"a\n\": 1 }",
        ] {
            assert_eq!(Json::read(text), None, "{text}");
        }
        assert_eq!(Json::read(&"[".repeat(1000)), None);
    }
}
