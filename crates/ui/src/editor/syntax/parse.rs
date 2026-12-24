//! The parser: its tokens, how nodes are made of what was read, and the way back when what was tried is something else.
//! What it reads is in [`statements`](super::statements), [`members`](super::members),
//! [`expressions`](super::expressions), [`types`](super::types) and [`jsx`](super::jsx); each of them gives `None` for
//! what it does not understand, and the list of statements or of members around it makes a [`Kind::Broken`] of it.

use std::{collections::HashSet, ops::Range};

use super::{
    Id, Kind, Node, Role, Syntax,
    lex::{self, Dialect, Token, TokenKind},
};

/// Code that is deeper than this is not read: the parser goes into what is inside of something by calling itself.
const DEEPEST: usize = 160;

/// A node and what it is for the one that will be around it.
pub(super) type Part = (Role, Id);

pub(super) struct Parser<'a> {
    pub text: &'a str,
    pub dialect: Dialect,
    nodes: Vec<Node>,
    /// The token that was not read yet.
    pub token: Token,
    /// Where the last token that was read ends.
    pub end: usize,
    depth: usize,
    pub around: Around,
    /// Where what looked like the parameters of an arrow function was none.
    pub no_arrows: HashSet<usize>,
}

/// What stands around an expression or a type and changes how it is read; brackets put it away.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Around {
    /// The head of a `for`: `in` is no operator.
    pub is_a_head: bool,
    /// Between `?` and `:`, where `(a): b => c` may be no function.
    pub is_a_choice: bool,
    /// Behind the `extends` of a type, whose `?` is not of another condition.
    pub is_a_condition: bool,
}

/// Where the parser was.
pub(super) struct Mark {
    token: Token,
    end: usize,
    nodes: usize,
}

pub(super) fn program(text: &str, dialect: Dialect) -> Syntax {
    // `#!/usr/bin/env node`.
    let begins = match text.starts_with("#!") {
        true => text.find('\n').unwrap_or(text.len()),
        false => 0,
    };
    let mut parser = Parser {
        text,
        dialect,
        nodes: Vec::new(),
        token: lex::next(text, begins),
        end: begins,
        depth: 0,
        around: Around::default(),
        no_arrows: HashSet::new(),
    };
    let mut items = Vec::new();
    while parser.token.kind != TokenKind::End {
        items.push((Role::Item, parser.or_broken(Parser::statement)));
    }
    let root = parser.node_at(Kind::Program, 0..text.len(), items);
    Syntax {
        nodes: parser.nodes,
        root,
    }
}

impl<'a> Parser<'a> {
    // The tokens.

    pub fn word_here(&self) -> &'a str {
        &self.text[self.token.range.clone()]
    }

    /// Where the next token begins: where a node that is read now does.
    pub fn start(&self) -> usize {
        self.token.range.start
    }

    pub fn is(&self, what: &str) -> bool {
        matches!(self.token.kind, TokenKind::Name | TokenKind::Sign) && self.word_here() == what
    }

    pub fn is_one_of(&self, what: &[&str]) -> bool {
        what.iter().any(|what| self.is(what))
    }

    pub fn is_a_name(&self) -> bool {
        self.token.kind == TokenKind::Name
    }

    /// The token behind the next one.
    pub fn after(&self) -> Token {
        lex::next(self.text, self.token.range.end)
    }

    pub fn is_after(&self, what: &[&str]) -> bool {
        let after = self.after();
        matches!(after.kind, TokenKind::Name | TokenKind::Sign)
            && what.contains(&&self.text[after.range])
    }

    pub fn advance(&mut self) {
        self.go_to(self.token.range.end);
    }

    /// Goes on behind a place that only the caller can find: the end of a regular expression, a tag.
    pub fn go_to(&mut self, end: usize) {
        self.end = end;
        self.token = lex::next(self.text, end);
    }

    pub fn eat(&mut self, what: &str) -> bool {
        let is_it = self.is(what);
        if is_it {
            self.advance();
        }
        is_it
    }

    pub fn expect(&mut self, what: &str) -> Option<()> {
        self.eat(what).then_some(())
    }

    /// The end of a statement: its `;`, or the end of its line or of the block.
    pub fn semicolon(&mut self) -> Option<()> {
        let ends = self.eat(";")
            || self.is("}")
            || self.token.kind == TokenKind::End
            || self.token.is_on_a_new_line;
        ends.then_some(())
    }

    // The nodes.

    pub fn node_at(&mut self, kind: Kind, range: Range<usize>, parts: Vec<Part>) -> Id {
        let id = Id(self.nodes.len() as u32);
        let mut children = Vec::with_capacity(parts.len());
        for (role, child) in parts {
            let node = &mut self.nodes[child.0 as usize];
            node.parent = Some(id);
            node.role = role;
            children.push(child);
        }
        self.nodes.push(Node {
            kind,
            role: Role::Item,
            range,
            parent: None,
            children,
        });
        id
    }

    /// A node from a place to the end of what was read.
    pub fn node(&mut self, kind: Kind, start: usize, parts: Vec<Part>) -> Id {
        self.node_at(kind, start..self.end.max(start), parts)
    }

    /// The next token as a node without anything in it.
    pub fn leaf(&mut self, kind: Kind) -> Id {
        let start = self.start();
        self.advance();
        self.node(kind, start, Vec::new())
    }

    pub fn word(&mut self, role: Role) -> Part {
        (role, self.leaf(Kind::Word))
    }

    /// A node that turned out to be another one.
    pub fn becomes(&mut self, id: Id, kind: Kind) {
        self.nodes[id.0 as usize].kind = kind;
    }

    /// The names in a node are no names of this text.
    pub fn names_nothing(&mut self, id: Id) {
        for child in self.nodes[id.0 as usize].children.clone() {
            self.becomes(child, Kind::Word);
        }
    }

    /// A statement with its end.
    pub fn ended(&mut self, id: Id) -> Option<Id> {
        self.semicolon()?;
        self.nodes[id.0 as usize].range.end = self.end;
        Some(id)
    }

    // The way back.

    pub fn mark(&self) -> Mark {
        Mark {
            token: self.token.clone(),
            end: self.end,
            nodes: self.nodes.len(),
        }
    }

    pub fn back(&mut self, mark: Mark) {
        self.nodes.truncate(mark.nodes);
        self.token = mark.token;
        self.end = mark.end;
    }

    /// Reads what may be something else: `None` leaves the parser where it was.
    pub fn attempt<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let mark = self.mark();
        let found = read(self);
        if found.is_none() {
            self.back(mark);
        }
        found
    }

    /// Reads what may have itself inside.
    pub fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        let found = read(self);
        self.depth -= 1;
        found
    }

    /// Reads with something else around.
    pub fn with<T>(&mut self, around: Around, read: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.around, around);
        let found = read(self);
        self.around = before;
        found
    }

    /// Reads what is in brackets: what stands around them does not matter.
    pub fn apart<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
        self.with(Around::default(), read)
    }

    /// The parts of a list between brackets, with commas: from behind the opening one to behind the closing one.
    pub fn list(
        &mut self,
        close: &str,
        mut read: impl FnMut(&mut Self) -> Option<Part>,
    ) -> Option<Vec<Part>> {
        self.apart(|parser| {
            let mut parts = Vec::new();
            loop {
                if parser.eat(close) {
                    return Some(parts);
                }
                parts.push(read(parser)?);
                if !parser.is(close) {
                    parser.expect(",")?;
                }
            }
        })
    }

    /// A statement or a member; what is not understood goes in one piece to where the next one seems to begin.
    pub fn or_broken(&mut self, read: impl FnOnce(&mut Self) -> Option<Id>) -> Id {
        let (mark, start) = (self.mark(), self.start());
        let (around, depth) = (self.around, self.depth);
        if let Some(found) = read(self)
            && self.end > start
        {
            return found;
        }
        self.back(mark);
        (self.around, self.depth) = (around, depth);
        self.skip();
        self.node(Kind::Broken, start, Vec::new())
    }

    fn skip(&mut self) {
        let mut open = 0_usize;
        loop {
            if self.token.kind == TokenKind::End {
                return;
            }
            let word = self.word_here();
            match self.token.kind {
                TokenKind::Template => {
                    self.go_to(lex::template_end(self.text, self.start()));
                    continue;
                }
                TokenKind::Sign => match word {
                    "{" | "(" | "[" => open += 1,
                    "}" | ")" | "]" => open = open.saturating_sub(1),
                    ";" if open == 0 => return self.advance(),
                    _ => {}
                },
                _ => {}
            }
            self.advance();
            let ends = self.token.is_on_a_new_line || self.is("}");
            if open == 0 && ends {
                return;
            }
        }
    }
}
