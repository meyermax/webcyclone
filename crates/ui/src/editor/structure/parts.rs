//! The tokens of a node, and the parts it is made of: the statements of a block, the members of a class, the elements of a
//! list, the arguments of a call, what an element of JSX has inside. They are found when they are asked for: a node keeps
//! nothing of them.
//!
//! Where a statement without a `;` ends is the rule of the language as far as the tokens say it: with its line, unless
//! the line or the next one cannot stand alone.

use std::ops::Range;

use super::{Code, Kind, Reading, Structure, read::is_of_a_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// A name, a word of the language or a number.
    Word,
    /// A node right inside: its index.
    Node(usize),
    /// `<` to `>` with the arguments of a type.
    Angles,
    Operator,
}

/// A token right inside of a node; what is in the nodes inside of it is not looked at. Comments are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// What stands between the parts of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Separated {
    /// Statements, the members of a class or of a type, the rules of a style: a `;`, the end of a line or of a block.
    AsStatements,
    /// Elements, arguments, properties: `,`, in the members of a type `;` too.
    ByCommas,
    /// What is between the tags of an element: the elements, the code and the lines of text.
    AsMarkup,
}

/// A statement, an element of a list or what an element of JSX has inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// A statement with its `;`, an element without its comma.
    pub range: Range<usize>,
    /// Where the comments right above it begin, without an empty line between them; its own start without them.
    pub from: usize,
}

/// The parts of a node and the one a place is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    /// The node they are in; `None`: the whole text.
    pub node: Option<usize>,
    pub separated: Separated,
    pub parts: Vec<Part>,
    /// The part with the place, by its number in `parts`.
    pub at: usize,
}

/// The operators of more than one character, the longer first.
const OPERATORS: [&str; 39] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "**", "<<", ">>", "::", "->", "~=", "$=", "@@", "##",
];

/// The words that cannot end a statement.
const GOES_ON_AFTER: [&str; 33] = [
    "abstract",
    "as",
    "async",
    "await",
    "case",
    "class",
    "const",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "finally",
    "function",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "keyof",
    "let",
    "namespace",
    "new",
    "of",
    "satisfies",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
];
/// The words that go on with the statement of the line before.
const GOES_ON_WITH: [&str; 11] = [
    "as",
    "catch",
    "else",
    "extends",
    "finally",
    "from",
    "implements",
    "in",
    "instanceof",
    "of",
    "satisfies",
];
/// How many nodes the type of what a function returns may have between the parameters and the block.
const TYPE_NODES: usize = 8;
/// The words before the parentheses of a head whose statement follows.
const HEADS: [&str; 4] = ["for", "if", "while", "with"];
/// The words before braces that have names or properties in them.
const BEFORE_A_LIST: [&str; 13] = [
    "await", "case", "const", "default", "export", "extends", "import", "in", "let", "of",
    "return", "typeof", "var",
];

impl Structure {
    /// The tokens right inside of a node, or outside of all, that are in `range` whole, in their order.
    pub fn tokens(&self, text: &str, node: Option<usize>, range: Range<usize>) -> Vec<Token> {
        let bytes = text.as_bytes();
        let mut tokens: Vec<Token> = Vec::new();
        let mut at = range.start;
        let lex = |from: usize, to: usize, tokens: &mut Vec<Token>| {
            let mut at = from;
            while at < to {
                let byte = bytes[at];
                if byte.is_ascii_whitespace() {
                    at += 1;
                    continue;
                }
                let (length, kind) = if is_of_a_name(byte) || byte == b'#' && at + 1 < to {
                    let rest = bytes[at + 1..to].iter();
                    let is_number = byte.is_ascii_digit();
                    let of_it = |byte: &&u8| is_of_a_name(**byte) || is_number && **byte == b'.';
                    (1 + rest.take_while(of_it).count(), TokenKind::Word)
                } else {
                    let rest = &bytes[at..to];
                    let mut long = OPERATORS.iter();
                    let long = long.find(|of| rest.starts_with(of.as_bytes()));
                    (long.map_or(1, |of| of.len()), TokenKind::Operator)
                };
                tokens.push(Token {
                    range: at..at + length,
                    kind,
                });
                at += length;
            }
        };
        for child in self.children(node, range.clone()) {
            let of = self.nodes[child].range();
            lex(at, of.start, &mut tokens);
            at = of.end.max(at);
            let is_whole = range.start <= of.start && of.end <= range.end;
            if is_whole && !self.nodes[child].kind.is_comment() {
                tokens.push(Token {
                    range: of,
                    kind: TokenKind::Node(child),
                });
            }
        }
        lex(at, range.end, &mut tokens);
        self.join_angles(text, tokens)
    }

    /// The arguments of types are one token: `Map<string, number>` has no comma of a list.
    fn join_angles(&self, text: &str, tokens: Vec<Token>) -> Vec<Token> {
        let word = |token: &Token| &text[token.range.clone()];
        let mut joined: Vec<Token> = Vec::with_capacity(tokens.len());
        let mut at = 0;
        while let Some(token) = tokens.get(at) {
            let is_after_a_name = joined.last().is_some_and(|before| {
                before.kind == TokenKind::Word && before.range.end == token.range.start
            });
            if word(token) == "<" && is_after_a_name {
                let mut depth = 0_usize;
                let mut end = None;
                for (index, token) in tokens.iter().enumerate().skip(at) {
                    let is_in_a_type = match token.kind {
                        TokenKind::Word | TokenKind::Node(_) | TokenKind::Angles => true,
                        TokenKind::Operator => match word(token) {
                            "<" => {
                                depth += 1;
                                true
                            }
                            shut @ (">" | ">>" | ">>>") => {
                                depth = depth.saturating_sub(shut.len());
                                if depth == 0 {
                                    end = Some(index);
                                }
                                end.is_none()
                            }
                            of => {
                                [",", ".", "|", "&", "=>", "?", ":", "=", "...", "-"].contains(&of)
                            }
                        },
                    };
                    if !is_in_a_type {
                        break;
                    }
                }
                if let Some(end) = end {
                    joined.push(Token {
                        range: token.range.start..tokens[end].range.end,
                        kind: TokenKind::Angles,
                    });
                    at = end + 1;
                    continue;
                }
            }
            joined.push(token.clone());
            at += 1;
        }
        joined
    }

    /// The code a node has inside; `None` for a string, a comment, the text between tags.
    pub(super) fn code_in(&self, node: Option<usize>) -> Option<Code> {
        let of_the_text = |range: &Range<usize>| match self.reading_at(range) {
            Reading::Code(code) => Some(code),
            Reading::Markup | Reading::Prose => None,
        };
        let Some(node) = node.map(|node| &self.nodes[node]) else {
            return match self.reading {
                Reading::Code(code) => Some(code),
                Reading::Markup | Reading::Prose => None,
            };
        };
        match node.kind {
            kind if kind.is_brackets() => of_the_text(&node.range()),
            Kind::Element if self.reading == Reading::Markup => {
                of_the_text(&node.inside()).filter(|_| !node.inside().is_empty())
            }
            _ => None,
        }
    }

    /// What separates the parts of a node; `None` for one without parts.
    pub fn separated(&self, text: &str, node: Option<usize>) -> Option<Separated> {
        let kind = node.map(|node| self.nodes[node].kind);
        let Some(code) = self.code_in(node) else {
            let is_markup = match kind {
                None => self.reading == Reading::Markup,
                Some(kind) => kind == Kind::Element,
            };
            return is_markup.then_some(Separated::AsMarkup);
        };
        if code.data {
            return Some(Separated::ByCommas);
        }
        Some(match kind {
            None | Some(Kind::Element) => Separated::AsStatements,
            Some(Kind::Braces) if !code.script => Separated::AsStatements,
            Some(Kind::Braces) => {
                let start = node.map_or(0, |node| self.nodes[node].range().start);
                let parent = node.and_then(|node| self.parent(node));
                match self.is_a_block(text, parent, start) {
                    true => Separated::AsStatements,
                    false => Separated::ByCommas,
                }
            }
            Some(_) => Separated::ByCommas,
        })
    }

    /// Whether the braces that begin at a byte have statements or members in them, not names and values: what stands
    /// before them says it.
    fn is_a_block(&self, text: &str, around: Option<usize>, start: usize) -> bool {
        let from = around.map_or(0, |node| self.nodes[node].inside().start);
        let read = |bytes: usize| {
            let mut near = start.saturating_sub(bytes).max(from);
            while !text.is_char_boundary(near) {
                near += 1;
            }
            self.tokens(text, around, near..start)
        };
        // Two words say it, mostly; the arguments of a type may begin far before their `>`.
        let mut before = read(64);
        let ends_a_type = |last: &Token| text[last.range.clone()].starts_with('>');
        if before.len() < 3 || before.last().is_some_and(ends_a_type) {
            before = read(512);
        }
        self.is_a_block_behind(text, around, &before, start)
    }

    /// The same by the tokens before the braces, the last two at least.
    fn is_a_block_behind(
        &self,
        text: &str,
        around: Option<usize>,
        before: &[Token],
        start: usize,
    ) -> bool {
        let word = |back: usize| {
            let at = before.len().checked_sub(back)?;
            Some((&text[before[at].range.clone()], before[at].kind))
        };
        match word(1) {
            None => around.is_none_or(|node| self.nodes[node].kind == Kind::Braces),
            Some((last, TokenKind::Word)) => {
                !BEFORE_A_LIST.contains(&last) && !word(2).is_some_and(|(of, _)| of == "enum")
            }
            Some((_, TokenKind::Node(_) | TokenKind::Angles)) => true,
            Some((":", _)) => {
                // `case 1: {`, unlike the value of a property and a type.
                let line = text[..start].rfind('\n').map_or(0, |feed| feed + 1);
                let line = text[line..start].trim_start();
                line.starts_with("case ") || line.starts_with("default")
            }
            Some((last, _)) => matches!(last, "=>" | ";"),
        }
    }

    /// Whether a node is the block of a function or of a method: behind its parameters, with the type of what it returns
    /// between them, or behind `=>`.
    pub fn is_a_function(&self, text: &str, node: usize) -> bool {
        let braces = &self.nodes[node];
        let parent = self.parent(node);
        let is_script = self.code_in(Some(node)).is_some_and(|code| code.script);
        if braces.kind != Kind::Braces || !is_script {
            return false;
        }
        let from = parent.map_or(0, |parent| self.nodes[parent].inside().start);
        let start = braces.range().start;
        let before = text[from..start].trim_end();
        if before.ends_with("=>") {
            return true;
        }
        // The node right before, the parameters or a part of the type.
        let behind = from..from + before.len();
        let mut last = None;
        let mut at = behind.end;
        for _ in 0..TYPE_NODES {
            let near = at.saturating_sub(1).max(behind.start)..at;
            let Some(child) = self.child_before(parent, near) else {
                break;
            };
            last = Some(child);
            if self.nodes[child].kind == Kind::Parentheses {
                break;
            }
            at = self.nodes[child].range().start;
        }
        let Some(parameters) = last.filter(|at| self.nodes[*at].kind == Kind::Parentheses) else {
            return false;
        };
        let parameters = self.nodes[parameters].range();
        // `if (a) b = {`, `for (…) {`: neither a type nor a name before the parentheses.
        let returned = &text[parameters.end..start];
        let returned = returned.trim();
        // Behind the whole type: the braces of `(): {a: b}` and `(): A<{b: c}>` are a part of it.
        let is_whole =
            returned.ends_with(|last: char| last.is_alphanumeric() || "_$>]})'\"`".contains(last));
        let is_a_type = returned.is_empty() || returned.starts_with(':') && is_whole;
        let head = text[from..parameters.start].trim_end();
        let name = head.rsplit(|letter: char| !letter.is_alphanumeric()).next();
        let is_a_head = matches!(
            name,
            Some("if" | "for" | "while" | "switch" | "catch" | "with")
        );
        is_a_type && !returned.contains([';', '=']) && !is_a_head
    }

    /// The last node right inside of `parent` that begins before the end of `near`.
    fn child_before(&self, parent: Option<usize>, near: Range<usize>) -> Option<usize> {
        let before = self
            .nodes
            .partition_point(|node| (node.start as usize) < near.end);
        let mut at = before.checked_sub(1)?;
        while self.parent(at) != parent {
            at = self.parent(at)?;
        }
        Some(at)
    }

    /// The parts of a node, or of the whole text, in their order.
    pub fn parts(&self, text: &str, node: Option<usize>) -> Vec<Part> {
        let range = node.map_or(0..text.len(), |node| self.nodes[node].inside());
        let ranges = match self.separated(text, node) {
            None => return Vec::new(),
            Some(Separated::AsMarkup) => self.pieces_of_markup(text, node, range.clone()),
            Some(Separated::ByCommas) => {
                let tokens = self.tokens(text, node, range.clone());
                by_commas(text, &tokens)
            }
            Some(Separated::AsStatements) => {
                let tokens = self.tokens(text, node, range.clone());
                let script = self.code_in(node).is_some_and(|code| code.script);
                self.statements(text, &tokens, script)
            }
        };
        let mut end_before = range.start;
        let mut parts = Vec::with_capacity(ranges.len());
        for range in ranges {
            let from = self.comments_above(text, node, end_before..range.start);
            end_before = range.end;
            parts.push(Part { range, from });
        }
        parts
    }

    /// Where the comments begin that stand right above what follows `gap`: without an empty line after them, and not behind
    /// the code of a line before.
    fn comments_above(&self, text: &str, node: Option<usize>, gap: Range<usize>) -> usize {
        let comments = self.children(node, gap.clone());
        let comments = comments.filter(|child| self.nodes[*child].kind.is_comment());
        let comments: Vec<_> = comments.map(|child| self.nodes[child].range()).collect();
        let mut from = gap.end;
        for comment in comments.iter().rev() {
            let feeds = text[comment.end..from].matches('\n').count();
            let line = text[..comment.start].rfind('\n').map_or(0, |feed| feed + 1);
            let begins_its_line = text[line..comment.start].trim().is_empty();
            if feeds > 1 || feeds == 1 && !begins_its_line {
                break;
            }
            from = comment.start;
        }
        from
    }

    /// The elements, the code and the lines of text between two tags.
    fn pieces_of_markup(
        &self,
        text: &str,
        node: Option<usize>,
        range: Range<usize>,
    ) -> Vec<Range<usize>> {
        let mut pieces = Vec::new();
        let lines = |gap: Range<usize>, pieces: &mut Vec<Range<usize>>| {
            let mut start = gap.start;
            for line in text[gap].split('\n') {
                let content = line.trim();
                if !content.is_empty() {
                    let from = start + line.len() - line.trim_start().len();
                    pieces.push(from..from + content.len());
                }
                start += line.len() + 1;
            }
        };
        let mut at = range.start;
        for child in self.children(node, range.clone()) {
            let child = &self.nodes[child];
            let of = child.range();
            lines(at..of.start.max(at), &mut pieces);
            at = of.end;
            if !child.kind.is_comment() {
                pieces.push(of);
            }
        }
        lines(at..range.end.max(at), &mut pieces);
        pieces
    }

    /// The statements among the tokens of a block.
    pub(super) fn statements(
        &self,
        text: &str,
        tokens: &[Token],
        script: bool,
    ) -> Vec<Range<usize>> {
        let word = |token: &Token| &text[token.range.clone()];
        let kind_of = |token: &Token| match token.kind {
            TokenKind::Node(node) => Some(self.nodes[node].kind),
            _ => None,
        };
        let is_a_line_apart =
            |a: &Token, b: &Token| text[a.range.end..b.range.start].contains('\n');
        let mut found = Vec::new();
        let mut first = 0;
        for (at, token) in tokens.iter().enumerate() {
            let next = tokens.get(at + 1);
            let is_a_semicolon = token.kind == TokenKind::Operator && word(token) == ";";
            let ends = match next {
                None => true,
                _ if is_a_semicolon => true,
                Some(next) if next.kind == TokenKind::Operator && word(next) == ";" => false,
                Some(next) if kind_of(token) == Some(Kind::Braces) => {
                    let apart = is_a_line_apart(token, next);
                    let is_a_block = !script || self.is_a_block_token(text, &tokens[..=at]);
                    let goes_on = script && goes_on_after_braces(word(next), next.kind, apart);
                    let is_the_end_of_do = word(next) == "while" && word(&tokens[first]) == "do";
                    (is_a_block || apart) && !goes_on && !is_the_end_of_do
                }
                Some(next) if script && is_a_line_apart(token, next) => {
                    let statement = &tokens[first..=at];
                    !(cannot_end(statement, text)
                        || goes_on_with(word(next), next.kind)
                        // The body of a function or of a class on the next line.
                        || kind_of(next) == Some(Kind::Braces))
                }
                Some(_) => false,
            };
            if ends {
                let range = tokens[first].range.start..token.range.end;
                // A `;` alone is no statement.
                if !(is_a_semicolon && first == at) {
                    found.push(range);
                }
                first = at + 1;
            }
        }
        found
    }

    /// Whether the last of the tokens is a block. What was read before it is not read again.
    fn is_a_block_token(&self, text: &str, tokens: &[Token]) -> bool {
        let Some((token, before)) = tokens.split_last() else {
            return false;
        };
        let TokenKind::Node(node) = token.kind else {
            return false;
        };
        let (around, start) = (self.parent(node), token.range.start);
        match before.len() {
            0..3 => self.is_a_block(text, around, start),
            _ => self.is_a_block_behind(text, around, before, start),
        }
    }

    /// The parts around a place, the innermost first: the statement or the element it is in, the one that one is in, and
    /// so on to the statement of the whole text. A place in the comments right above a part is in the part.
    pub fn levels(&self, text: &str, offset: usize) -> Vec<Level> {
        let mut levels = Vec::new();
        let mut node = self.holder(&(offset..offset));
        loop {
            if let Some(separated) = self.separated(text, node) {
                let parts = self.parts(text, node);
                let at = parts.partition_point(|part| part.range.end < offset);
                if parts.get(at).is_some_and(|part| part.from <= offset) {
                    levels.push(Level {
                        node,
                        separated,
                        parts,
                        at,
                    });
                }
            }
            match node {
                Some(inner) => node = self.parent(inner),
                None => return levels,
            }
        }
    }
}

/// The elements of a list: what is between its commas, or between the `;` of the members of a type.
fn by_commas(text: &str, tokens: &[Token]) -> Vec<Range<usize>> {
    let is_separator = |token: &Token| {
        token.kind == TokenKind::Operator && matches!(&text[token.range.clone()], "," | ";")
    };
    let elements = tokens.split(is_separator);
    let elements = elements.filter_map(|element| {
        let (first, last) = (element.first()?, element.last()?);
        Some(first.range.start..last.range.end)
    });
    elements.collect()
}

fn goes_on_after_braces(next: &str, kind: TokenKind, apart: bool) -> bool {
    match kind {
        TokenKind::Word => {
            GOES_ON_WITH.contains(&next) && (next != "from" && next != "of" || !apart)
        }
        TokenKind::Node(_) | TokenKind::Angles => !apart && next.starts_with(['(', '[', '`']),
        TokenKind::Operator => !matches!(next, "@" | "++" | "--" | "!" | "~" | "..." | "*"),
    }
}

/// Whether a line that begins so goes on with the statement of the line before.
fn goes_on_with(next: &str, kind: TokenKind) -> bool {
    match kind {
        TokenKind::Word => GOES_ON_WITH.contains(&next),
        TokenKind::Node(_) | TokenKind::Angles => next.starts_with(['(', '[', '`']),
        TokenKind::Operator => !matches!(next, "@" | "++" | "--" | "!" | "~" | "..."),
    }
}

/// Whether the tokens of a statement so far ask for more: an operator without what follows it, a head without its
/// statement, decorators without what they decorate.
fn cannot_end(statement: &[Token], text: &str) -> bool {
    let word = |token: &Token| &text[token.range.clone()];
    let Some(last) = statement.last() else {
        return true;
    };
    let before = statement
        .len()
        .checked_sub(2)
        .map(|at| word(&statement[at]));
    // `@Injectable()`, `@angular.Input`: only names and arguments after each `@`.
    let decorators = statement.iter().enumerate().all(|(at, token)| {
        let after = at.checked_sub(1).map(|at| word(&statement[at]));
        match token.kind {
            TokenKind::Operator => matches!(word(token), "@" | "."),
            TokenKind::Word => matches!(after, Some("@" | ".")),
            TokenKind::Node(_) | TokenKind::Angles => word(token).starts_with(['(', '<']),
        }
    });
    if decorators {
        return true;
    }
    match last.kind {
        // `a.default` is a name.
        TokenKind::Word => {
            GOES_ON_AFTER.contains(&word(last)) && !matches!(before, Some("." | "?."))
        }
        TokenKind::Operator => !matches!(word(last), "++" | "--" | "!"),
        TokenKind::Node(_) => {
            let is_a_head = before.is_some_and(|before| HEADS.contains(&before));
            // `do … while (a)` ends with its condition.
            let is_the_end = before == Some("while")
                && statement.first().is_some_and(|first| word(first) == "do");
            word(last).starts_with('(') && is_a_head && !is_the_end
        }
        TokenKind::Angles => false,
    }
}
