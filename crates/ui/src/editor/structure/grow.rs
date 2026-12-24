//! The smallest piece of the code around a selection (ED-2): a word, a name with its members, an operation, an argument,
//! what is between two brackets, a statement, a block, and so on to the whole text.

use std::ops::Range;

use super::{Kind, Separated, Structure, Token, TokenKind, read::is_of_a_name};

/// Tells how tightly an operator holds what is around it: the smaller, the tighter. [`WALL`]: nothing goes over it.
fn strength(operator: &str) -> u8 {
    match operator {
        "!" | "~" | "++" | "--" => 1,
        "**" => 2,
        "*" | "/" | "%" => 3,
        "+" | "-" => 4,
        "<<" | ">>" | ">>>" => 5,
        "<" | ">" | "<=" | ">=" => 6,
        "==" | "!=" | "===" | "!==" => 7,
        "&" => 8,
        "^" => 9,
        "|" => 10,
        "&&" => 11,
        "||" | "??" => 12,
        "?" => 13,
        "=>" => 14,
        ":" => 15,
        "..." => 16,
        "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "&=" | "|=" | "^=" | "<<=" | ">>="
        | ">>>=" | "&&=" | "||=" | "??=" => 17,
        _ => WALL,
    }
}

/// The words that hold as operators do.
fn strength_of_a_word(word: &str) -> Option<u8> {
    Some(match word {
        "await" | "typeof" | "void" | "delete" | "new" | "keyof" => 1,
        "instanceof" | "in" | "as" | "satisfies" => 6,
        "return" | "throw" | "const" | "let" | "var" | "if" | "else" | "for" | "while" | "do"
        | "switch" | "case" | "default" | "function" | "class" | "import" | "export" | "try"
        | "catch" | "finally" | "type" | "interface" | "enum" | "extends" | "implements" | "of"
        | "yield" => WALL,
        _ => return None,
    })
}

const WALL: u8 = u8::MAX;
/// The weakest of the ones that are not walls.
const WEAKEST: u8 = 17;

/// The range without the blanks at its ends.
fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let content = &text[range.clone()];
    let start = range.start + content.len() - content.trim_start().len();
    start..start.max(range.start + content.trim_end().len())
}

/// The word that touches a caret or has a selection in it.
fn word_around(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    if !bytes[range.clone()].iter().all(|&byte| is_of_a_name(byte)) {
        return None;
    }
    let before = bytes[..range.start].iter().rev();
    let after = bytes[range.end..].iter();
    let start = range.start - before.take_while(|&&byte| is_of_a_name(byte)).count();
    let end = range.end + after.take_while(|&&byte| is_of_a_name(byte)).count();
    // An emoji and a dash are not letters though they are past ASCII.
    let word = &text[start..end];
    let is_a_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    if word.chars().all(is_a_word) {
        return (start < end).then_some(start..end);
    }
    let from = text[start..range.start].rfind(|letter| !is_a_word(letter));
    let from = from.map_or(start, |at| {
        let at = start + at;
        at + text[at..].chars().next().map_or(0, char::len_utf8)
    });
    let to = text[range.end..end].find(|letter| !is_a_word(letter));
    let to = to.map_or(end, |at| range.end + at);
    (from < to && text[range.clone()].chars().all(is_a_word)).then_some(from..to)
}

/// The smallest of what was found that is larger than a selection and has all of it.
struct Best<'a> {
    of: &'a Range<usize>,
    found: Option<Range<usize>>,
}

impl Best<'_> {
    fn offer(&mut self, range: Range<usize>) {
        let is_larger =
            range.start <= self.of.start && self.of.end <= range.end && range.len() > self.of.len();
        if is_larger
            && self
                .found
                .as_ref()
                .is_none_or(|found| range.len() < found.len())
        {
            self.found = Some(range);
        }
    }
}

impl Structure {
    /// The smallest piece of the code that is larger than a selection and has all of it; `None` when the selection is the
    /// whole text. Extend Selection selects it, again and again.
    pub fn grow(&self, text: &str, selection: &Range<usize>) -> Option<Range<usize>> {
        let mut best = Best {
            of: selection,
            found: None,
        };
        best.offer(word_around(text, selection).unwrap_or(selection.clone()));
        let mut node = self.around(selection);
        while best.found.is_none() {
            let inside = node.map_or(0..text.len(), |node| self.nodes[node].inside());
            if inside.start <= selection.start && selection.end <= inside.end {
                self.offer_the_level(text, node, &inside, &mut best);
                best.offer(trimmed(text, inside));
            }
            let Some(at) = node else {
                best.offer(0..text.len());
                break;
            };
            best.offer(self.nodes[at].range());
            node = self.parent(at);
        }
        best.found
    }

    /// The pieces right inside of a node.
    fn offer_the_level(
        &self,
        text: &str,
        node: Option<usize>,
        inside: &Range<usize>,
        best: &mut Best,
    ) {
        let Some(separated) = self.separated(text, node) else {
            return match node.map(|node| (node, self.nodes[node].kind)) {
                Some((tag, Kind::Tag)) => self.offer_the_attribute(text, tag, inside, best),
                Some((_, Kind::RegularExpression)) => {}
                _ => offer_lines(text, inside, best),
            };
        };
        let selection = best.of.clone();
        let parts = self.parts(text, node);
        let at = parts.partition_point(|part| part.range.end < selection.start);
        // A caret between two parts belongs to both.
        for part in parts[at..].iter().take(2) {
            if selection.end < part.from {
                break;
            }
            if separated != Separated::AsMarkup {
                let tokens = self.tokens(text, node, part.range.clone());
                self.offer_expressions(text, &tokens, best);
            }
            best.offer(part.range.clone());
            best.offer(part.from..part.range.end);
        }
    }

    /// An attribute of an element: its value is a node, the name with it is not.
    fn offer_the_attribute(&self, text: &str, tag: usize, inside: &Range<usize>, best: &mut Best) {
        let tokens = self.tokens(text, Some(tag), inside.clone());
        let mut from = 0;
        for at in 0..tokens.len() {
            let next = tokens.get(at + 1);
            // `name="value"`, `on-click={…}`: until a blank.
            if next.is_none_or(|next| next.range.start > tokens[at].range.end) {
                best.offer(tokens[from].range.start..tokens[at].range.end);
                from = at + 1;
            }
        }
    }

    /// The names with their members and their calls, and the operations around a selection in one part.
    fn offer_expressions(&self, text: &str, tokens: &[Token], best: &mut Best) {
        let selection = best.of.clone();
        let touches = |token: &Token| match selection.is_empty() {
            true => token.range.start <= selection.start && selection.end <= token.range.end,
            false => token.range.start < selection.end && selection.start < token.range.end,
        };
        let Some(first) = tokens.iter().position(touches) else {
            return;
        };
        let last = tokens.iter().rposition(touches).unwrap_or(first);
        let (first, last) = match selection.is_empty() {
            // A caret between two tokens is at the word of the two.
            true if tokens[last].kind == TokenKind::Word => (last, last),
            true => (first, first),
            false => (first, last),
        };
        let word = |at: usize| &text[tokens[at].range.clone()];
        let range = |first: usize, last: usize| tokens[first].range.start..tokens[last].range.end;
        if strength_at(text, tokens, first).is_none() || first != last {
            best.offer(range(first, last));
        }
        // `a.b.c(d)`: from its start to the end of each member and call.
        let mut start = first;
        while start > 0 && is_chained(text, tokens, start) {
            start -= 1;
        }
        let mut end = last;
        let is_a_chain = (start + 1..=last).all(|at| is_chained(text, tokens, at));
        if is_a_chain && strength_at(text, tokens, start).is_none() {
            loop {
                if !matches!(word(end), "." | "?.") {
                    best.offer(range(start, end));
                }
                match end + 1 < tokens.len() && is_chained(text, tokens, end + 1) {
                    true => end += 1,
                    false => break,
                }
            }
        }
        // The operations, the tightest first.
        for limit in 1..=WEAKEST {
            let holds = |at: usize| strength_at(text, tokens, at).is_none_or(|of| of <= limit);
            // Two values side by side are two things: `if (a) {…}`.
            let apart = |at: usize| {
                let is_a_value = |at: usize| strength_at(text, tokens, at).is_none();
                is_a_value(at - 1) && is_a_value(at) && !is_chained(text, tokens, at)
            };
            if !(first..=last).all(holds) || (first + 1..=last).any(apart) {
                continue;
            }
            let (mut from, mut to) = (first, last);
            while from > 0 && holds(from - 1) && !apart(from) {
                from -= 1;
            }
            while to + 1 < tokens.len() && holds(to + 1) && !apart(to + 1) {
                to += 1;
            }
            best.offer(range(from, to));
        }
    }
}

/// How tightly the token holds what is around it, if it is an operator; `None`: a value.
fn strength_at(text: &str, tokens: &[Token], at: usize) -> Option<u8> {
    let word = |at: usize| &text[tokens[at].range.clone()];
    let after = at.checked_sub(1).map(word);
    match tokens[at].kind {
        TokenKind::Word if matches!(after, Some("." | "?.")) => None,
        TokenKind::Word => strength_of_a_word(word(at)),
        TokenKind::Node(_) | TokenKind::Angles => None,
        // Members are no operation: see `is_chained`.
        TokenKind::Operator if matches!(word(at), "." | "?." | "#" | "@") => None,
        TokenKind::Operator if is_not_null(text, tokens, at) => None,
        TokenKind::Operator => {
            let is_sign = matches!(word(at), "+" | "-")
                && at
                    .checked_sub(1)
                    .is_none_or(|before| strength_at(text, tokens, before).is_some());
            // `a?: string` has no condition.
            let is_optional =
                word(at) == "?" && tokens.get(at + 1).is_some_and(|_| word(at + 1) == ":");
            // The `:` of a condition holds as its `?` does.
            let is_of_a_condition = word(at) == ":"
                && tokens[..at].iter().enumerate().any(|(before, token)| {
                    &text[token.range.clone()] == "?" && word(before + 1) != ":"
                });
            Some(match (is_sign, is_optional, is_of_a_condition) {
                (true, ..) => 1,
                (_, true, _) => strength(":"),
                (.., true) => strength("?"),
                _ => strength(word(at)),
            })
        }
    }
}

/// Whether a token is the `!` right behind a value that says it is not null.
fn is_not_null(text: &str, tokens: &[Token], at: usize) -> bool {
    let Some(before) = at.checked_sub(1) else {
        return false;
    };
    &text[tokens[at].range.clone()] == "!"
        && tokens[before].range.end == tokens[at].range.start
        && strength_at(text, tokens, before).is_none()
}

/// Whether a token goes on with the value before it: a member, a call, an index, the arguments of a type.
fn is_chained(text: &str, tokens: &[Token], at: usize) -> bool {
    let word = |at: usize| &text[tokens[at].range.clone()];
    let Some(before) = at.checked_sub(1) else {
        return false;
    };
    let is_a_value = strength_at(text, tokens, before).is_none();
    match tokens[at].kind {
        TokenKind::Operator => {
            let is_a_member = matches!(word(at), "." | "?.");
            is_a_value && is_a_member || is_not_null(text, tokens, at)
        }
        TokenKind::Word => matches!(word(before), "." | "?." | "#" | "@"),
        TokenKind::Node(_) | TokenKind::Angles => {
            is_a_value && word(at).starts_with(['(', '[', '`', '<'])
        }
    }
}

/// The lines, the paragraphs and the text of what has no code in it: a comment, a string of several lines, prose.
fn offer_lines(text: &str, inside: &Range<usize>, best: &mut Best) {
    let selection = best.of.clone();
    let content = &text[inside.clone()];
    let (from, to) = (selection.start - inside.start, selection.end - inside.start);
    let line_start = content[..from].rfind('\n').map_or(0, |at| at + 1);
    let line_end = content[to..].find('\n').map_or(content.len(), |at| to + at);
    let place = |range: Range<usize>| inside.start + range.start..inside.start + range.end;
    best.offer(trimmed(text, place(line_start..line_end)));
    let mut start = line_start;
    while start > 0 {
        let before = content[..start - 1].rfind('\n').map_or(0, |at| at + 1);
        if content[before..start - 1].trim().is_empty() {
            break;
        }
        start = before;
    }
    let mut end = line_end;
    while end < content.len() {
        let after = content[end + 1..].find('\n');
        let after = after.map_or(content.len(), |at| end + 1 + at);
        if content[end + 1..after].trim().is_empty() {
            break;
        }
        end = after;
    }
    best.offer(trimmed(text, place(start..end)));
}
