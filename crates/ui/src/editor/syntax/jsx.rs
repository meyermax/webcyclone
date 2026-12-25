//! The elements of JSX: what is between the tags is text and not tokens.

use super::{
    Id, Kind, Role,
    parse::{Parser, Part},
};

impl Parser<'_> {
    /// An element or a fragment, from its `<`.
    pub fn element(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("<")?;
        let mut parts = Vec::new();
        if !self.is(">") {
            parts.push((Role::Tag, self.tag()?));
            if self.is("<") {
                self.type_arguments(&mut parts)?;
            }
            while !self.is_one_of(&[">", "/"]) {
                parts.push((Role::Attribute, self.attribute()?));
            }
        }
        if self.eat("/") {
            self.expect(">")?;
            return Some(self.node(Kind::Element, start, parts));
        }
        let mut at = self.token.range.end;
        loop {
            let stop = at + self.text[at..].find(['<', '{'])?;
            if !self.text[at..stop].trim().is_empty() {
                let words = self.node_at(Kind::Text, at..stop, Vec::new());
                parts.push((Role::Item, words));
            }
            self.go_to(stop);
            if self.is("{") {
                let hole = self.hole()?;
                parts.push((Role::Item, hole));
            } else if self.is_after(&["/"]) {
                self.advance();
                self.advance();
                if !self.is(">") {
                    parts.push((Role::ClosingTag, self.tag()?));
                }
                self.expect(">")?;
                return Some(self.node(Kind::Element, start, parts));
            } else {
                let element = self.deeper(Self::element)?;
                parts.push((Role::Item, element));
            }
            at = self.end;
        }
    }

    /// The code in braces, with them: `{a}`, `{...a}`, `{/* a comment */}`.
    fn hole(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("{")?;
        let mut parts: Vec<Part> = Vec::new();
        if !self.is("}") {
            let value = match self.is("...") {
                true => self.spread()?,
                false => self.apart(Self::expression)?,
            };
            parts.push((Role::Value, value));
        }
        self.expect("}")?;
        Some(self.node(Kind::Hole, start, parts))
    }

    /// `div`, `my-element`, `svg:path`, `Menu.Item`: a name of the text when it is a component.
    fn tag(&mut self) -> Option<Id> {
        let start = self.start();
        if self.is("this") {
            let this = self.leaf(Kind::This);
            return self.members_of(start, this);
        }
        let id = self.name_with_hyphens()?;
        let word = &self.text[start..self.end];
        let is_a_component =
            word.starts_with(|first: char| first.is_uppercase() || matches!(first, '_' | '$'));
        if self.is(".") || is_a_component && !word.contains(['-', ':']) {
            self.becomes(id, Kind::Name);
        }
        self.members_of(start, id)
    }

    fn members_of(&mut self, start: usize, object: Id) -> Option<Id> {
        let mut value = object;
        while self.eat(".") {
            if !self.is_a_name() {
                return None;
            }
            let parts = vec![(Role::Object, value), self.word(Role::Name)];
            value = self.node(Kind::Member, start, parts);
        }
        Some(value)
    }

    /// A name of an element or of an attribute, with the `-` and the `:` in it.
    fn name_with_hyphens(&mut self) -> Option<Id> {
        if !self.is_a_name() {
            return None;
        }
        let start = self.start();
        let end = self.token.range.end;
        let is_of_it =
            |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | ':' | '_' | '$');
        let rest = &self.text[end..];
        let end = rest
            .find(|letter: char| !is_of_it(letter))
            .map_or(self.text.len(), |at| end + at);
        self.go_to(end);
        Some(self.node(Kind::Word, start, Vec::new()))
    }

    fn attribute(&mut self) -> Option<Id> {
        let start = self.start();
        if self.is("{") {
            return self.hole();
        }
        let mut parts = vec![(Role::Key, self.name_with_hyphens()?)];
        if self.is("=") {
            let from = self.token.range.end;
            let blanks = self.text[from..].len() - self.text[from..].trim_start().len();
            let at = from + blanks;
            let value = match *self.text.as_bytes().get(at)? {
                // A string of an attribute has no escapes and may have more lines than one.
                quote @ (b'"' | b'\'') => {
                    let quote = char::from(quote);
                    let end = at + 1 + self.text[at + 1..].find(quote)? + 1;
                    let value = self.node_at(Kind::String, at..end, Vec::new());
                    self.go_to(end);
                    value
                }
                b'{' => {
                    self.go_to(at);
                    self.hole()?
                }
                _ => {
                    self.go_to(at);
                    self.deeper(Self::element)?
                }
            };
            parts.push((Role::Value, value));
        }
        Some(self.node(Kind::Attribute, start, parts))
    }
}
