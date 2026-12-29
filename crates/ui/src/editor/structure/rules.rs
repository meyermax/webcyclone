//! The structure of a text in a language that the reader does not know by itself (PL-11, L14, docs/decisions/0215): one of a
//! plugin of the person, or a type of files the person described. The language says how its comments begin, which brackets it
//! has and which quotes; what is a string and what is a comment its grammar knows better, once it has read the text.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, LazyLock, PoisonError, RwLock},
};

use webcyclone_core::api::languages::{Delimiters, Language};

use super::{Kind, NO_PARENT, Node};

/// A string or a comment that the grammar of the language found, in the order of the text and apart.
pub type Known = (Range<usize>, Kind);

/// What a language says of its signs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    line_comment: Option<String>,
    block_comment: Option<(String, String)>,
    brackets: Vec<(String, String)>,
    quotes: Vec<char>,
}

impl Rules {
    pub fn of(language: &Language) -> Self {
        let pair = |of: &Delimiters| (of.open.clone(), of.close.clone());
        let is_whole = |(open, close): &(String, String)| !open.is_empty() && !close.is_empty();
        let closed = language.auto_closing.iter();
        // What closes with its own sign is a quote.
        let quotes = closed.filter(|of| of.open == of.close);
        let quotes = quotes.filter_map(|of| {
            let mut signs = of.open.chars();
            signs.next().filter(|_| signs.next().is_none())
        });
        Self {
            line_comment: language.comment.clone().filter(|mark| !mark.is_empty()),
            block_comment: language.block_comment.as_ref().map(pair).filter(is_whole),
            brackets: language
                .brackets
                .iter()
                .map(pair)
                .filter(|of| is_whole(of) && of.0 != of.1)
                .collect(),
            quotes: quotes.collect(),
        }
    }
}

/// The rules of the languages by their ids, for the places that have only the name of one: the texts are read on threads.
static SAID: LazyLock<RwLock<HashMap<String, Arc<Rules>>>> = LazyLock::new(RwLock::default);

/// The languages of the plugins are these from now on.
pub fn say(languages: impl IntoIterator<Item = (String, Rules)>) {
    let rules = languages.into_iter();
    let rules = rules.map(|(id, rules)| (id, Arc::new(rules))).collect();
    *SAID.write().unwrap_or_else(PoisonError::into_inner) = rules;
}

pub(super) fn of(language: &str) -> Option<Arc<Rules>> {
    let said = SAID.read().unwrap_or_else(PoisonError::into_inner);
    said.get(language).cloned()
}

/// Whether a sign that is a word, such as `end`, stands alone there; one that is none does everywhere.
fn stands_alone(text: &str, at: usize, sign: &str) -> bool {
    let is_of_a_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    let begins = sign.starts_with(is_of_a_word) && text[..at].ends_with(is_of_a_word);
    let ends = sign.ends_with(is_of_a_word) && text[at + sign.len()..].starts_with(is_of_a_word);
    !begins && !ends
}

fn kind_of(open: &str) -> Kind {
    match open {
        "{" => Kind::Braces,
        "[" => Kind::Brackets,
        _ => Kind::Parentheses,
    }
}

/// The nodes of a text. `known`: the strings and the comments of its grammar; without them the signs of the language say
/// what they are.
pub(super) fn read(rules: &Rules, text: &str, known: Option<&[Known]>) -> Vec<Node> {
    let mut reader = Reader {
        text,
        at: 0,
        nodes: Vec::new(),
    };
    // The bytes a sign may begin with: everything else is passed.
    let mut begins = [false; 256];
    let marks = rules.line_comment.iter();
    let marks = marks.chain(rules.block_comment.iter().map(|(open, _)| open));
    let marks = marks.filter(|_| known.is_none());
    let brackets = rules
        .brackets
        .iter()
        .flat_map(|(open, close)| [open, close]);
    for byte in marks.chain(brackets).filter_map(|sign| sign.bytes().next()) {
        begins[usize::from(byte)] = true;
    }
    for quote in &rules.quotes {
        begins[usize::from(quote.encode_utf8(&mut [0; 4]).as_bytes()[0])] = true;
    }
    let mut pieces = known.unwrap_or_default().iter().peekable();
    // The brackets that wait for their pair: which ones they are and where they are.
    let mut open: Vec<(usize, usize)> = Vec::new();
    while let Some(byte) = text.as_bytes().get(reader.at) {
        if let Some((range, kind)) = pieces.next_if(|(range, _)| range.start <= reader.at) {
            if reader.at < range.end {
                reader.piece(range.end, *kind);
            }
            continue;
        }
        if !begins[usize::from(*byte)] {
            reader.at += 1;
            continue;
        }
        let is_read = known.is_none() && reader.comment(rules) || reader.string(rules);
        if !is_read && !reader.bracket(rules, &mut open) {
            reader.at += text[reader.at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    reader.nodes
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    nodes: Vec<Node>,
}

impl Reader<'_> {
    fn push(&mut self, kind: Kind, range: Range<usize>, (open, close): (usize, usize)) {
        // The places are kept in four bytes, as in a text of a language the reader knows.
        self.nodes.push(Node {
            kind,
            start: range.start as u32,
            end: range.end as u32,
            open: open as u32,
            close: close as u32,
            parent: NO_PARENT,
        });
        self.at = range.end;
    }

    /// A string or a comment of the grammar, from here to `end`.
    fn piece(&mut self, end: usize, kind: Kind) {
        let own = &self.text[self.at..end];
        let quote = own.chars().next().filter(|sign| "\"'`".contains(*sign));
        let is_quoted = quote.is_some_and(|quote| own.len() > 1 && own.ends_with(quote));
        let quotes = match kind == Kind::String && is_quoted {
            true => (1, 1),
            false => (0, 0),
        };
        self.push(kind, self.at..end, quotes);
    }

    /// To the end of the line the reader is in.
    fn end_of_line(&self) -> usize {
        let rest = &self.text[self.at..];
        self.at + rest.find('\n').unwrap_or(rest.len())
    }

    fn comment(&mut self, rules: &Rules) -> bool {
        let rest = &self.text[self.at..];
        let block = rules.block_comment.as_ref();
        let block = block.filter(|(open, _)| rest.starts_with(open.as_str()));
        let line = rules.line_comment.as_ref();
        let line = line.filter(|mark| rest.starts_with(mark.as_str()));
        // `--[[` begins with the `--` of a line.
        let is_a_block =
            block.is_some_and(|(open, _)| line.is_none_or(|mark| mark.len() < open.len()));
        if let Some((open, close)) = block.filter(|_| is_a_block) {
            let inside = &rest[open.len()..];
            let (end, ends_with) = match inside.find(close.as_str()) {
                Some(end) => (open.len() + end + close.len(), close.len()),
                None => (rest.len(), 0),
            };
            let range = self.at..self.at + end;
            self.push(Kind::BlockComment, range, (open.len(), ends_with));
            return true;
        }
        if let Some(mark) = line {
            self.push(
                Kind::LineComment,
                self.at..self.end_of_line(),
                (mark.len(), 0),
            );
        }
        line.is_some()
    }

    /// A string ends in its line; a quote without a pair there is an apostrophe.
    fn string(&mut self, rules: &Rules) -> bool {
        let line = &self.text[self.at..self.end_of_line()];
        let mut signs = line.char_indices();
        let quote = signs.next().map(|(_, sign)| sign);
        let Some(quote) = quote.filter(|sign| rules.quotes.contains(sign)) else {
            return false;
        };
        while let Some((at, sign)) = signs.next() {
            if sign == '\\' {
                signs.next();
            } else if sign == quote {
                let long = quote.len_utf8();
                self.push(Kind::String, self.at..self.at + at + long, (long, long));
                return true;
            }
        }
        false
    }

    /// A bracket that closes one further out leaves the ones between without a pair.
    fn bracket(&mut self, rules: &Rules, open: &mut Vec<(usize, usize)>) -> bool {
        let (text, at) = (self.text, self.at);
        let is_here = |sign: &str| text[at..].starts_with(sign) && stands_alone(text, at, sign);
        let pairs = rules.brackets.iter().enumerate();
        // The longest sign counts: `end if` before `end`.
        let found = pairs.filter_map(|(pair, (opens, closes))| {
            let opens = is_here(opens).then_some((opens.len(), pair, false));
            opens.max(is_here(closes).then_some((closes.len(), pair, true)))
        });
        let Some((length, pair, is_a_close)) = found.max() else {
            return false;
        };
        self.at += length;
        if !is_a_close {
            open.push((pair, at));
            return true;
        }
        let Some(of) = open.iter().rposition(|(own, _)| *own == pair) else {
            return true;
        };
        let (_, start) = open[of];
        open.truncate(of);
        let (opens, closes) = &rules.brackets[pair];
        let signs = (opens.len(), closes.len());
        self.push(kind_of(opens), start..at + length, signs);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::structure::Structure;

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        let all = all.iter();
        all.map(|(open, close)| ((*open).to_owned(), (*close).to_owned()))
            .collect()
    }

    fn rules() -> Rules {
        Rules {
            line_comment: Some("--".into()),
            block_comment: Some(("--[[".into(), "]]".into())),
            brackets: pairs(&[("(", ")"), ("[", "]"), ("{", "}"), ("do", "end")]),
            quotes: vec!['"', '\''],
        }
    }

    /// The nodes as `Kind text`, each after the ones around it.
    fn nodes(text: &str, known: Option<&[Known]>) -> Vec<String> {
        let nodes = read(&rules(), text, known).into_iter();
        let mut nodes: Vec<_> = nodes.map(|node| (node.range(), node.kind)).collect();
        nodes.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
        let nodes = nodes.into_iter();
        nodes
            .map(|(range, kind)| format!("{kind:?} {}", &text[range]))
            .collect()
    }

    /// PL-11: the brackets of a language have their pairs, but the ones in its strings and in its comments; a word that is a
    /// bracket stands alone, and an apostrophe begins no string.
    #[test]
    fn pl11_the_signs_of_a_language_say_its_structure() {
        let found = nodes("f({\"a)\", 'b\\'('}) -- )\n", None);
        let expected = [
            "Parentheses ({\"a)\", 'b\\'('})",
            "Braces {\"a)\", 'b\\'('}",
            "String \"a)\"",
            "String 'b\\'('",
            "LineComment -- )",
        ];
        assert_eq!(found, expected);
        let found = nodes("do undo(ends) --[[ (\nend ]] end_ end", None);
        let expected = [
            "Parentheses do undo(ends) --[[ (\nend ]] end_ end",
            "Parentheses (ends)",
            "BlockComment --[[ (\nend ]]",
        ];
        assert_eq!(found, expected);
        assert_eq!(nodes("it's (a\n", None), Vec::<String>::new());
        assert_eq!(nodes("(a[b)c]", None), ["Parentheses (a[b)"]);
        assert_eq!(nodes("--[[ é (", None), ["BlockComment --[[ é ("]);
    }

    /// PL-11: what the grammar has found counts instead of the signs of comments; a string it did not name is one by its
    /// quotes.
    #[test]
    fn pl11_the_grammar_knows_the_strings_and_the_comments() {
        let text = "a(<<)>> '(' -- ) /) (";
        let at = |part: &str| {
            let start = text.find(part).unwrap();
            start..start + part.len()
        };
        let known = [(at("<<)>>"), Kind::String), (at("/)"), Kind::LineComment)];
        let found = nodes(text, Some(&known));
        let expected = [
            "Parentheses (<<)>> '(' -- )",
            "String <<)>>",
            "String '('",
            "LineComment /)",
        ];
        assert_eq!(found, expected);
    }

    /// REL-1: whatever the text is, the nodes are in each other or apart, on whole letters.
    #[test]
    fn pl11_rel1_the_nodes_of_any_text_are_nested() {
        let pieces = [
            "(", ")", "[", "]", "{", "}", "do", "end", " ", "\n", "\"", "'", "\\", "é", "--",
            "--[[", "]]", "x",
        ];
        say([("rules-of-the-tests".to_owned(), rules())]);
        for seed in 1..=300_u64 {
            let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut text = String::new();
            for _ in 0..40 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                text.push_str(pieces[(state % pieces.len() as u64) as usize]);
            }
            let structure = Structure::of("rules-of-the-tests", &text);
            for (at, node) in structure.nodes().iter().enumerate() {
                let range = node.range();
                assert!(text.get(range.clone()).is_some(), "{text:?} {range:?}");
                assert!(node.inside().start <= node.inside().end, "{text:?}");
                let Some(parent) = structure.parent(at) else {
                    continue;
                };
                let around = structure.nodes()[parent].range();
                assert!(
                    around.start <= range.start && range.end <= around.end,
                    "{text:?}"
                );
            }
        }
    }
}
