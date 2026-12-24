//! The places of a name in one text (E16, docs/decisions/0180): where the variable, the function or the member at the caret
//! is read and written, and the ways out of a function. The contract of the plugins has no question for it yet, so the
//! structure of the code answers: a variable is looked for in the block that declares it, but not where another one of
//! the same name is declared inside, and a member everywhere a member of that name is — the type of what is before the
//! `.` is not known here.

use std::ops::Range;

use super::{Kind, ScopeKind, Separated, Structure, Token, TokenKind, read::is_of_a_name};

/// A place of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub range: Range<usize>,
    /// The name gets a value there: its declaration, an assignment.
    pub is_written: bool,
}

/// Longer lists are of no use to a person and cost time: a letter in a generated file.
pub const MOST: usize = 10_000;

const DECLARES: [&str; 11] = [
    "const",
    "let",
    "var",
    "function",
    "class",
    "interface",
    "type",
    "enum",
    "namespace",
    "import",
    "as",
];
/// The words of the language that are no names; the ones with places of their own are in [`Structure::exits_of`].
const WORDS: [&str; 41] = [
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];

/// The word that has a caret in it or at its edge; the letter behind the caret goes first.
pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let offset = offset.min(bytes.len());
    let before = bytes[..offset].iter().rev();
    let after = bytes[offset..].iter();
    let start = offset - before.take_while(|&&byte| is_of_a_name(byte)).count();
    let end = offset + after.take_while(|&&byte| is_of_a_name(byte)).count();
    let word = &text[start..end];
    let is_a_word = word
        .chars()
        .all(|letter| letter.is_alphanumeric() || matches!(letter, '_' | '$'));
    let is_a_number = word.starts_with(|first: char| first.is_ascii_digit());
    (start < end && is_a_word && !is_a_number).then_some(start..end)
}

/// The whole words of a text that are `word`, in their order.
fn words<'a>(
    text: &'a str,
    word: &'a str,
    range: Range<usize>,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let bytes = text.as_bytes();
    let found = text[range.clone()].match_indices(word);
    found
        .map(move |(at, _)| range.start + at..range.start + at + word.len())
        .filter(move |of| {
            let before = of
                .start
                .checked_sub(1)
                .is_some_and(|at| is_of_a_name(bytes[at]));
            let after = bytes.get(of.end).is_some_and(|&byte| is_of_a_name(byte));
            !before && !after
        })
}

/// The places of a selected text in a text: a part of one line that is no blank (ED-98). Case matters.
pub fn occurrences(text: &str, selected: &Range<usize>) -> Vec<Range<usize>> {
    let Some(wanted) = text.get(selected.clone()) else {
        return Vec::new();
    };
    if wanted.trim().is_empty() || wanted.contains('\n') {
        return Vec::new();
    }
    let found = text.match_indices(wanted);
    let found = found.map(|(at, _)| at..at + wanted.len());
    found.take(MOST).collect()
}

/// The byte that is next to a place, over the blanks.
fn next_byte(text: &str, from: usize) -> u8 {
    let mut after = text.as_bytes()[from..].iter();
    after
        .find(|byte| !byte.is_ascii_whitespace())
        .copied()
        .unwrap_or(0)
}

/// What stands before a place, without the blanks.
fn before(text: &str, to: usize) -> &str {
    text[..to].trim_end_matches([' ', '\t', '\n', '\r'])
}

/// The word that stands right before a place.
fn word_before(text: &str, to: usize) -> &str {
    let before = before(text, to);
    let start = before.bytes().rev().take_while(|&byte| is_of_a_name(byte));
    &before[before.len() - start.count()..]
}

impl Structure {
    /// The places of what is at the caret: of a name, of the ways out of a function for `return` and `throw`, of the
    /// places it waits for `await`. Nothing for the other words, in a string and in a comment.
    pub fn usages_at(&self, text: &str, offset: usize) -> Vec<Usage> {
        let Some(name) = word_at(text, offset).filter(|name| self.is_code(name.start)) else {
            return Vec::new();
        };
        let word = &text[name.clone()];
        let is_member = self.is_member(text, &name);
        if !is_member && WORDS.contains(&word) {
            return self.exits_of(text, &name);
        }
        let all = |range: Range<usize>| {
            words(text, word, range).filter(|place| self.is_code(place.start))
        };
        let found: Vec<Range<usize>> = if is_member {
            let members = all(0..text.len()).filter(|place| self.is_member(text, place));
            members.take(MOST).collect()
        } else {
            let block = self.block_that_declares(text, word, name.start);
            let range = block.map_or(0..text.len(), |node| self.reach(text, node));
            let names = all(range).filter(|place| !self.is_member(text, place));
            // Another variable of the same name in a block inside.
            names
                .filter(|place| self.block_that_declares(text, word, place.start) == block)
                .take(MOST)
                .collect()
        };
        let usages = found.into_iter().map(|range| Usage {
            is_written: self.is_written(text, &range),
            range,
        });
        usages.collect()
    }

    /// Whether a name is one of a member: behind a `.`, a key of an object, declared in a class or in a type.
    fn is_member(&self, text: &str, name: &Range<usize>) -> bool {
        let before = before(text, name.start);
        if before.ends_with('.') {
            return !before.ends_with("...");
        }
        if before.ends_with('#') {
            return true;
        }
        let Some(holder) = self.holder(name) else {
            return false;
        };
        if self.nodes[holder].kind != Kind::Braces {
            return false;
        }
        let next = next_byte(text, name.end);
        match self.separated(text, Some(holder)) {
            // `{key: value}`, `{method() {}}`; the value and `{shorthand}` are names.
            Some(Separated::ByCommas) => {
                let is_a_key = before.ends_with(['{', ',', ';']) || before.ends_with("*/");
                let is_a_method = matches!(word_before(text, name.start), "async" | "get" | "set");
                let is_in_an_enum = self
                    .scope_of(text, holder)
                    .is_some_and(|scope| scope.kind == ScopeKind::Enum);
                (is_a_key || is_a_method) && (matches!(next, b':' | b'(' | b'?') || is_in_an_enum)
            }
            Some(Separated::AsStatements) if self.is_among_members(text, holder) => {
                // The first word of the member that is no modifier: what follows a `=` and a `:` is a value or a type.
                let head = self.member_head(text, holder, name.start);
                !head
                    .iter()
                    .any(|token| matches!(&text[token.range.clone()], "=" | ":" | "extends" | "@"))
            }
            _ => false,
        }
    }

    /// The tokens of the member of a class that a place is in, up to the place.
    fn member_head(&self, text: &str, holder: usize, place: usize) -> Vec<Token> {
        let inside = self.nodes[holder].inside();
        let line = text[..place].rfind('\n').map_or(0, |feed| feed + 1);
        let tokens = self.tokens(text, Some(holder), line.max(inside.start)..place);
        let after = tokens
            .iter()
            .rposition(|token| match token.kind {
                TokenKind::Operator => &text[token.range.clone()] == ";",
                TokenKind::Node(node) => self.nodes[node].kind == Kind::Braces,
                _ => false,
            })
            .map_or(0, |at| at + 1);
        tokens[after..].to_vec()
    }

    /// Whether a name gets a value at a place.
    fn is_written(&self, text: &str, name: &Range<usize>) -> bool {
        if self.is_declared_at(text, name) {
            return true;
        }
        let after = text[name.end..].trim_start();
        let before = before(text, name.start);
        let is_assigned =
            after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>");
        let signs = [
            "+=", "-=", "*=", "/=", "%=", "**=", "&=", "|=", "^=", "<<=", ">>=", ">>>=", "&&=",
            "||=", "??=", "++", "--",
        ];
        is_assigned
            || signs.iter().any(|sign| after.starts_with(sign))
            || before.ends_with("++")
            || before.ends_with("--")
    }

    /// Whether a place of a name declares it: `const name`, a parameter, a name that is taken out of an object, a member of
    /// a class.
    fn is_declared_at(&self, text: &str, name: &Range<usize>) -> bool {
        let word = word_before(text, name.start);
        if DECLARES.contains(&word) || word == "catch" {
            return true;
        }
        // `function* name`.
        if before(text, name.start).ends_with("function*") {
            return true;
        }
        let Some(mut holder) = self.holder(name) else {
            // `const a = 1, name = 2;`
            return self.is_among_declared(text, None, name);
        };
        if self.nodes[holder].kind == Kind::Braces && self.is_member(text, name) {
            return !before(text, name.start).ends_with('.');
        }
        // Out of the patterns `{a, b: [name]}`, unless the name is a default value or a key.
        let is_a_value = before(text, name.start).ends_with(['=', '>', '(', '.'])
            && !before(text, name.start).ends_with("...")
            && self.nodes[holder].inside().start != before(text, name.start).len();
        if is_a_value {
            return false;
        }
        loop {
            let node = &self.nodes[holder];
            match node.kind {
                Kind::Parentheses => return self.are_parameters(text, holder, name),
                Kind::Braces | Kind::Brackets => {
                    let is_a_list = self.separated(text, Some(holder)) == Some(Separated::ByCommas);
                    if !is_a_list {
                        return self.is_among_declared(text, Some(holder), name);
                    }
                    let word = word_before(text, node.range().start);
                    if matches!(word, "const" | "let" | "var" | "import") {
                        return true;
                    }
                }
                _ => return false,
            }
            match self.parent(holder) {
                Some(parent) => holder = parent,
                None => return false,
            }
        }
    }

    /// `const a = 1, name = 2`: whether a name follows a comma of a declaration.
    fn is_among_declared(&self, text: &str, holder: Option<usize>, name: &Range<usize>) -> bool {
        if !before(text, name.start).ends_with(',') {
            return false;
        }
        let from = holder.map_or(0, |holder| self.nodes[holder].inside().start);
        let mut near = name.start.saturating_sub(512).max(from);
        while !text.is_char_boundary(near) {
            near += 1;
        }
        let tokens = self.tokens(text, holder, near..name.start);
        let statements = self.statements(text, &tokens, true);
        let statement = statements.last().map(|of| &text[of.clone()]);
        let mut words = ["const ", "let ", "var "].iter();
        statement.is_some_and(|statement| words.any(|word| statement.starts_with(word)))
    }

    /// Whether the parentheses around a name are the parameters of a function, and the name is one of them and not a type
    /// nor a default value.
    fn are_parameters(&self, text: &str, node: usize, name: &Range<usize>) -> bool {
        let range = self.nodes[node].range();
        let after = text[range.end..].trim_start();
        let is_an_arrow = after.starts_with("=>")
            || after.starts_with(':') && {
                let near = after
                    .char_indices()
                    .nth(200)
                    .map_or(after.len(), |(at, _)| at);
                let after = &after[..near];
                after
                    .find("=>")
                    .is_some_and(|arrow| !after[..arrow].contains([';', '\n']))
            };
        let begins_a_body = {
            let parent = self.parent(node);
            let mut next = self.children(parent, range.end..text.len().min(range.end + 512));
            next.find(|at| self.nodes[*at].kind == Kind::Braces)
                .is_some_and(|braces| {
                    let between = &text[range.end..self.nodes[braces].range().start];
                    !between.contains([';', '=', ',']) && self.is_a_function(text, braces)
                })
        };
        if !(is_an_arrow || begins_a_body) {
            return false;
        }
        let tokens = self.tokens(
            text,
            Some(node),
            self.nodes[node].inside().start..name.start,
        );
        let parameter = tokens
            .iter()
            .rposition(|token| &text[token.range.clone()] == ",")
            .map_or(0, |at| at + 1);
        !tokens[parameter..]
            .iter()
            .any(|token| matches!(&text[token.range.clone()], ":" | "="))
    }

    /// The innermost block around a place that declares a name; `None`: the text, or nothing here does.
    fn block_that_declares(&self, text: &str, word: &str, place: usize) -> Option<usize> {
        let mut at = self.around(&(place..place + word.len()));
        while let Some(node) = at {
            if self.nodes[node].kind == Kind::Braces
                && self.separated(text, Some(node)) == Some(Separated::AsStatements)
            {
                let reach = self.reach(text, node);
                let mut inside = words(text, word, reach.clone());
                let is_declared = inside.any(|name| {
                    self.is_code(name.start)
                        && self.block_of(text, &name) == Some(node)
                        && !self.is_member(text, &name)
                        && self.is_declared_at(text, &name)
                });
                if is_declared {
                    return Some(node);
                }
            }
            at = self.parent(node);
        }
        None
    }

    /// The text where the names of a block are known: the block, the parameters before it too.
    fn reach(&self, text: &str, node: usize) -> Range<usize> {
        let range = self.nodes[node].range();
        let head = self.head_of(text, node);
        let is_a_loop = head
            .first()
            .is_some_and(|first| matches!(&text[first.range.clone()], "for" | "catch" | "try"));
        if !is_a_loop && !self.is_a_function(text, node) {
            return range;
        }
        let parameters = head.iter().rev().find_map(|token| match token.kind {
            TokenKind::Node(of) if self.nodes[of].kind == Kind::Parentheses => {
                Some(token.range.start)
            }
            _ => None,
        });
        let is_an_arrow = head
            .last()
            .is_some_and(|last| &text[last.range.clone()] == "=>");
        // `name => {`.
        let alone = || {
            let name = head.len().checked_sub(2).map(|at| &head[at]);
            name.filter(|name| is_an_arrow && name.kind == TokenKind::Word)
                .map(|name| name.range.start)
        };
        let from = match is_an_arrow {
            true => alone().or(parameters),
            false => parameters,
        };
        from.unwrap_or(range.start)..range.end
    }

    /// The block whose names a place declares: the one around it, or the one behind the parameters it is in.
    fn block_of(&self, text: &str, name: &Range<usize>) -> Option<usize> {
        let mut at = self.around(name);
        while let Some(node) = at {
            if self.nodes[node].kind == Kind::Braces
                && self.separated(text, Some(node)) == Some(Separated::AsStatements)
            {
                return Some(node);
            }
            if self.nodes[node].kind == Kind::Parentheses {
                let end = self.nodes[node].range().end;
                let parent = self.parent(node);
                let mut next = self.children(parent, end..text.len().min(end + 512));
                let body = next.find(|at| self.nodes[*at].kind == Kind::Braces);
                let body = body
                    .filter(|body| self.reach(text, *body).start == self.nodes[node].range().start);
                if body.is_some() {
                    return body;
                }
            }
            at = self.parent(node);
        }
        None
    }

    /// The ways out of the function around `return`, `throw`, `await`, `yield` and `async`: each word that is the same
    /// kind of a way, right in that function; of `break` and `continue` the loop they leave.
    fn exits_of(&self, text: &str, word: &Range<usize>) -> Vec<Usage> {
        let wanted: &[&str] = match &text[word.clone()] {
            "return" | "throw" => &["return", "throw"],
            "await" | "async" => &["await", "async"],
            "yield" => &["yield"],
            _ => return Vec::new(),
        };
        let function_of = |place: &Range<usize>| {
            let mut at = self.around(place);
            while let Some(node) = at.filter(|node| !self.is_a_function(text, *node)) {
                at = self.parent(node);
            }
            at
        };
        // `async` stands before the function it is of.
        let of_async = |place: &Range<usize>| {
            let level = self.holder(place);
            let near = place.end..text.len().min(place.end + NEAR);
            let mut next = self.children(level, near);
            next.find(|node| self.is_a_function(text, *node))
        };
        let function = |place: &Range<usize>| match &text[place.clone()] {
            "async" => of_async(place),
            _ => function_of(place),
        };
        let around = function(word);
        let range = around.map_or(0..text.len(), |node| {
            let range = self.nodes[node].range();
            let head = self.head_of(text, node);
            head.first().map_or(range.start, |first| first.range.start)..range.end
        });
        let mut found: Vec<Range<usize>> = wanted
            .iter()
            .flat_map(|of| words(text, of, range.clone()))
            .filter(|place| self.is_code(place.start) && !self.is_member(text, place))
            .filter(|place| function(place) == around)
            .take(MOST)
            .collect();
        found.sort_by_key(|place| place.start);
        let exits = found.into_iter();
        exits
            .map(|range| Usage {
                range,
                is_written: false,
            })
            .collect()
    }
}

/// How far behind `async` its function begins at most.
const NEAR: usize = 2048;
