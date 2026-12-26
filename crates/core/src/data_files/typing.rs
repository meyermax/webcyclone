//! What the keys of a person do in a file of JSON or of YAML besides writing a letter (L22, LG-064, ED-48,
//! docs/decisions/0207), as in the reference: a comma comes with the next line, a name gets its quotes with the colon, and a
//! pasted piece the commas around it.

use std::ops::Range;

use super::{Slot, Step, Tree, Value, json};

/// A change of the text with the caret after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

impl Typed {
    fn new(range: Range<usize>, text: String, behind: usize) -> Self {
        let caret = range.start + text.len() - behind;
        Self { range, text, caret }
    }
}

/// `:` behind a name of a property: the name gets its quotes, the colon a blank.
pub fn colon(text: &str, at: usize) -> Option<Typed> {
    let tree = json::parse(text, true).tree;
    let (_, property) = tree.key_at(at)?;
    let is_behind = property.key_range.end == at;
    let has_colon = text[at..].trim_start().starts_with(':');
    if !is_behind || has_colon || property.key.is_empty() {
        return None;
    }
    let name = &text[property.key_range.clone()];
    let blank = if text[at..].starts_with(' ') { "" } else { " " };
    if name.starts_with(['"', '\'']) {
        let is_closed = name.len() > 1 && name.ends_with(&name[..1]);
        return is_closed.then(|| Typed::new(at..at, format!(":{blank}"), 0));
    }
    let quoted = serde_json::Value::from(name).to_string();
    let range = property.key_range.clone();
    Some(Typed::new(range, format!("{quoted}:{blank}"), 0))
}

/// The end of the value of a list or of an object that stands right before a byte; `None`: another thing does.
fn value_before(text: &str, tree: &Tree, at: usize) -> Option<usize> {
    let end = text[..at].trim_end().len();
    let holder = tree.at(at).or_else(|| tree.at(end))?;
    let mut around = Some(holder);
    // The caret may touch the value itself.
    while let Some(id) = around {
        let node = &tree.nodes[id];
        let is_a_value = !matches!(node.value, Value::Nothing) && !node.range.is_empty();
        if is_a_value && node.range.end == end && node.parent.is_some() {
            return Some(end);
        }
        around = node.parent;
    }
    // Behind it, in the object or in the list.
    let inside: Vec<usize> = match &tree.nodes[holder].value {
        Value::Object(properties) => properties.iter().map(|property| property.value).collect(),
        Value::Array(items) => items.clone(),
        _ => Vec::new(),
    };
    let mut inside = inside.into_iter().map(|id| &tree.nodes[id]);
    let is_there = inside.any(|node| node.range.end == end && !node.range.is_empty());
    is_there.then_some(end)
}

/// Enter behind a value that no comma follows: the comma comes with the new line. `unit`: a level of the indentation.
pub fn enter_in_json(text: &str, at: usize, unit: &str) -> Option<Typed> {
    let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end);
    if !text[at..line_end].trim().is_empty() || text[at..].trim_start().starts_with(',') {
        return None;
    }
    let tree = json::parse(text, true).tree;
    let end = value_before(text, &tree, at)?;
    let line = text[..end].rfind('\n').map_or(0, |feed| feed + 1);
    let written = &text[line..end];
    let indent = &written[..written.len() - written.trim_start().len()];
    // The bracket of the object may stand on the line too.
    let holder = tree
        .at(end)
        .and_then(|id| match tree.nodes[id].range.end == end {
            true => tree.nodes[id].parent,
            false => Some(id),
        })?;
    let opens_here = tree.nodes[holder].range.start >= line;
    let deeper = if opens_here { unit } else { "" };
    Some(Typed::new(end..at, format!(",\n{indent}{deeper}"), 0))
}

/// A quote or a bracket that is typed before another value: a comma stands behind its pair.
pub fn opened(text: &str, at: usize, sign: char) -> Option<Typed> {
    let close = match sign {
        '"' => '"',
        '{' => '}',
        '[' => ']',
        _ => return None,
    };
    let is_a_value = |sign: char| sign.is_alphanumeric() || matches!(sign, '"' | '{' | '[' | '-');
    let next = text[at..].trim_start().chars().next()?;
    // Right before a word the sign is typed for the word.
    if !is_a_value(next) || !text[at..].starts_with(char::is_whitespace) {
        return None;
    }
    let tree = json::parse(text, true).tree;
    let is_free = match json::slot(text, &tree, at)? {
        // A name has only quotes.
        Slot::Key { typed, .. } => typed.is_none() && sign == '"',
        Slot::Value {
            parent, written, ..
        } => parent.is_some() && written.quoted.is_none() && written.range.is_empty(),
    };
    is_free.then(|| Typed::new(at..at, format!("{sign}{close},"), 2))
}

/// A piece of an object or of a list that goes in at a range with the commas it needs there; `None`: as it is.
pub fn pasted(text: &str, range: Range<usize>, content: &str) -> Option<String> {
    let own = content.trim();
    let begins_a_value = |text: &str| {
        let first = text.chars().next();
        first.is_some_and(|sign| sign.is_ascii_digit() || matches!(sign, '"' | '{' | '[' | '-'))
    };
    let is_a_word = ["true", "false", "null"].contains(&own.trim_end_matches(','));
    if !begins_a_value(own) && !is_a_word {
        return None;
    }
    // The piece has to be whole: it is read inside of brackets, as an object or as a list.
    let inner = own.trim_end_matches(',');
    let is_whole = [("{", "}"), ("[", "]")].into_iter().any(|(open, close)| {
        let parsed = json::parse(&format!("{open}{inner}{close}"), true);
        parsed.problems.is_empty()
    });
    let before = text[..range.start].trim_end();
    let after = text[range.end..].trim_start();
    let is_in_brackets = {
        let tree = json::parse(text, true).tree;
        let at = tree.at(range.start);
        at.is_some_and(|id| match &tree.nodes[id].value {
            Value::Object(_) | Value::Array(_) => tree.nodes[id].range.start < range.start,
            // In a string it is a text.
            Value::Text(_) => tree.nodes[id].range.end == range.start,
            _ => true,
        })
    };
    if !is_whole || !is_in_brackets {
        return None;
    }
    let comma_before = !before.is_empty() && !before.ends_with(['{', '[', ',', ':']);
    let comma_after = begins_a_value(after) || after.starts_with(['t', 'f', 'n']);
    let is_last = after.starts_with(['}', ']']);
    let (_, blanks) = content.split_at(content.trim_end().len());
    let start = content.len() - content.trim_start().len();
    let mut new = String::new();
    if comma_before {
        new.push(',');
    }
    new.push_str(&content[..start]);
    new.push_str(match is_last || comma_after {
        true => inner,
        false => own,
    });
    if comma_after {
        new.push(',');
    }
    new.push_str(blanks);
    (new != content).then_some(new)
}

/// Enter behind a key of YAML without a value, or behind `|`: the next line stands deeper than the key.
pub fn enter_in_yaml(text: &str, at: usize) -> Option<Typed> {
    let line = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let rest = text[at..].lines().next().unwrap_or_default();
    let written = &text[line..at];
    let key = written.trim_start_matches([' ', '-']);
    let is_open = |text: &str| {
        let text = text.trim_end();
        let value = text.rsplit_once(": ").map_or("", |(_, value)| value.trim());
        text.ends_with(':') || matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+")
    };
    if !rest.trim().is_empty() || key.starts_with('#') || !is_open(key) {
        return None;
    }
    let column = written.len() - key.len();
    Some(Typed::new(
        at..at,
        format!("\n{}", " ".repeat(column + 2)),
        0,
    ))
}

/// The way to the key or to the value at a byte as a person writes it: `scripts.build`, `items[2].name`, `a["b.c"]`.
pub fn way_to(tree: &Tree, at: usize) -> Option<String> {
    let id = match tree.key_at(at) {
        Some((_, property)) => property.value,
        None => tree.at(at)?,
    };
    let is_simple = |key: &str| {
        !key.is_empty()
            && key
                .chars()
                .all(|sign| sign.is_alphanumeric() || "_-$".contains(sign))
    };
    let mut way = String::new();
    for step in tree.path(id) {
        match step {
            Step::Key(key) if is_simple(&key) => {
                if !way.is_empty() {
                    way.push('.');
                }
                way.push_str(&key);
            }
            Step::Key(key) => {
                way.push_str(&format!("[{}]", serde_json::Value::from(key.as_str())));
            }
            Step::Item(number) => way.push_str(&format!("[{number}]")),
        }
    }
    (!way.is_empty()).then_some(way)
}

#[cfg(test)]
mod tests {
    use super::{super::yaml, *};

    fn split(marked: &str) -> (String, usize) {
        let at = marked.find('|').unwrap();
        (marked.replacen('|', "", 1), at)
    }

    /// The text after a key with the caret in it.
    fn after(marked: &str, key: impl Fn(&str, usize) -> Option<Typed>) -> Option<String> {
        let (text, at) = split(marked);
        let typed = key(&text, at)?;
        let mut new = text;
        new.replace_range(typed.range, &typed.text);
        new.insert(typed.caret, '|');
        Some(new)
    }

    fn check(cases: &[(&str, Option<&str>)], key: impl Fn(&str, usize) -> Option<Typed>) {
        for (text, expected) in cases {
            assert_eq!(after(text, &key).as_deref(), *expected, "{text}");
        }
    }

    #[test]
    fn l22_ed48_a_colon_gives_a_name_its_quotes() {
        check(
            &[
                ("{name|}", Some("{\"name\": |}")),
                ("{\n  name|\n}", Some("{\n  \"name\": |\n}")),
                ("{\"name\"|}", Some("{\"name\": |}")),
                ("{\"name\"| 1}", Some("{\"name\":| 1}")),
                ("{\"name|\"}", None),
                ("{\"a\": \"b\"|}", None),
                ("{\"a\"|: 1}", None),
                ("{\"a|", None),
                ("[a|]", None),
            ],
            colon,
        );
    }

    #[test]
    fn l22_ed48_a_comma_comes_with_the_next_line() {
        check(
            &[
                ("{\n  \"a\": 1|\n}", Some("{\n  \"a\": 1,\n  |\n}")),
                (
                    "{\n  \"a\": \"b\"|\n  \"c\": 1\n}",
                    Some("{\n  \"a\": \"b\",\n  |\n  \"c\": 1\n}"),
                ),
                (
                    "{\n  \"a\": {\n    \"b\": 1\n  }|\n}",
                    Some("{\n  \"a\": {\n    \"b\": 1\n  },\n  |\n}"),
                ),
                ("{\"a\": 1|\n}", Some("{\"a\": 1,\n  |\n}")),
                ("[\n  1 |\n]", Some("[\n  1,\n  |\n]")),
                ("{\n  \"a\": 1,|\n}", None),
                ("{\n  \"a\": 1|,\n}", None),
                ("{\n  \"a\":|\n}", None),
                ("{|\n}", None),
                ("{\n  \"a\": 1\n}|", None),
                ("{\"a\": \"b|\"}", None),
            ],
            |text, at| enter_in_json(text, at, "  "),
        );
    }

    #[test]
    fn l22_ed48_a_pair_before_a_value_has_a_comma() {
        let quote = |text: &str, at: usize| opened(text, at, '"');
        check(
            &[
                ("{\n  |\n  \"b\": 2\n}", Some("{\n  \"|\",\n  \"b\": 2\n}")),
                ("[| 1]", Some("[\"|\", 1]")),
                (
                    "{\"a\": |\n  \"b\": 2}",
                    Some("{\"a\": \"|\",\n  \"b\": 2}"),
                ),
                ("{\n  |\n}", None),
                ("[|1]", None),
                ("[\"a | b\"]", None),
            ],
            quote,
        );
        let brace = |text: &str, at: usize| opened(text, at, '{');
        check(
            &[
                ("[|\n  {}]", Some("[{|},\n  {}]")),
                ("{|\n  \"b\": 2}", None),
                ("[|{}]", None),
                ("{\"a\":|{\"b\": 1}}", None),
            ],
            brace,
        );
    }

    #[test]
    fn l22_ed48_what_is_pasted_has_its_commas() {
        let paste = |marked: &str, content: &str| {
            let (text, at) = split(marked);
            pasted(&text, at..at, content)
        };
        let of = |text: &str| Some(text.to_owned());
        assert_eq!(paste("{\n  |\n  \"b\": 1\n}", "\"a\": 1"), of("\"a\": 1,"));
        assert_eq!(
            paste("{\n  \"b\": 1\n  |\n}", "\"a\": 1,\n"),
            of(",\"a\": 1\n")
        );
        assert_eq!(paste("{\n  \"b\": 1,\n  |\n}", "\"a\": 1,"), of("\"a\": 1"));
        assert_eq!(paste("[1, |]", "2"), None);
        assert_eq!(paste("[1, |3]", "2"), of("2,"));
        assert_eq!(paste("{\"a\": |}", "{\"b\": 1}"), None);
        assert_eq!(paste("{\"a\": \"|\"}", "1,"), None, "in a string");
        assert_eq!(paste("[|]", "\"a"), None, "not whole");
        assert_eq!(paste("[1, |3]", "\"a"), None, "not whole before a value");
        assert_eq!(paste("|", "{\"a\": 1}"), None);
        assert_eq!(paste("[1, |]", "words"), None);
    }

    #[test]
    fn l22_ed48_the_line_below_a_key_of_yaml_is_deeper() {
        check(
            &[
                ("a:|", Some("a:\n  |")),
                ("a:\n  - b:|\nc: 1", Some("a:\n  - b:\n      |\nc: 1")),
                ("a: |-|\n", None),
                ("a: b|", None),
                ("a:| b", None),
                ("# a:|", None),
            ],
            enter_in_yaml,
        );
        let text = "  a: |-\n";
        assert_eq!(enter_in_yaml(text, 7).unwrap().text, "\n    ");
    }

    /// LG-069: the way to a key in both forms.
    #[test]
    fn l22_lg069_the_way_to_a_key() {
        let text = "{\"scripts\": {\"build\": 1, \"a.b\": [0, {\"c\": 2}]}}";
        let tree = json::parse(text, false).tree;
        let way = |what: &str| way_to(&tree, text.find(what).unwrap());
        assert_eq!(way("build").as_deref(), Some("scripts.build"));
        assert_eq!(way("2").as_deref(), Some("scripts[\"a.b\"][1].c"));
        assert_eq!(way("0").as_deref(), Some("scripts[\"a.b\"][0]"));
        assert_eq!(way("{\"scr"), None);
        let text = "on:\n  push:\n    - main\n";
        let tree = yaml::parse(text).documents.remove(0).tree;
        let way = |what: &str| way_to(&tree, text.find(what).unwrap());
        assert_eq!(way("push").as_deref(), Some("on.push"));
        assert_eq!(way("main").as_deref(), Some("on.push[0]"));
    }
}
