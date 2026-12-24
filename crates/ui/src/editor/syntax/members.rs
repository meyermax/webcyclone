//! The members of classes, types and objects, and the parameters of functions.

use super::{
    Id, Kind, Role,
    lex::TokenKind,
    parse::{Parser, Part},
};

const MODIFIERS: [&str; 12] = [
    "public",
    "private",
    "protected",
    "static",
    "readonly",
    "abstract",
    "override",
    "declare",
    "accessor",
    "async",
    "get",
    "set",
];

impl Parser<'_> {
    pub fn class_member(&mut self) -> Option<Id> {
        let start = self.start();
        if self.is(";") {
            return Some(self.leaf(Kind::Empty));
        }
        let mut parts = self.decorators()?;
        if self.is("static") && self.is_after(&["{"]) {
            self.advance();
            parts.push((Role::Body, self.body()?));
            return Some(self.node(Kind::StaticBlock, start, parts));
        }
        self.modifiers(&mut parts);
        if self.is("[")
            && let Some(index) = self.index_signature(start, &parts)
        {
            return self.ended(index);
        }
        parts.push((Role::Key, self.member_name()?));
        if self.is_one_of(&["?", "!"]) {
            parts.push(self.word(Role::Operator));
        }
        if self.is_one_of(&["(", "<"]) {
            self.signature(&mut parts)?;
            if self.is("{") {
                parts.push((Role::Body, self.body()?));
                return Some(self.node(Kind::Method, start, parts));
            }
            let id = self.node(Kind::Method, start, parts);
            return self.ended(id);
        }
        self.type_of_it(&mut parts)?;
        self.value_of_it(&mut parts)?;
        let id = self.node(Kind::Field, start, parts);
        self.ended(id)
    }

    /// The words before the name of a member; each of them may be the name.
    fn modifiers(&mut self, parts: &mut Vec<Part>) {
        while self.is_one_of(&MODIFIERS) {
            let after = self.after();
            let next = &self.text[after.range.clone()];
            let goes_on = match after.kind {
                TokenKind::Name | TokenKind::String | TokenKind::Number => true,
                TokenKind::Sign => matches!(next, "[" | "*" | "{"),
                _ => false,
            };
            // `get` alone in its line is a field.
            let is_alone = after.is_on_a_new_line && self.is_one_of(&["async", "get", "set"]);
            if !goes_on || is_alone {
                break;
            }
            parts.push(self.word(Role::Modifier));
        }
        if self.is("*") {
            parts.push(self.word(Role::Modifier));
        }
    }

    /// The name of a member or of a property: `a`, `'a'`, `1`, `[a]`, `#a`.
    pub fn member_name(&mut self) -> Option<Id> {
        match self.token.kind {
            TokenKind::Name => Some(self.leaf(Kind::Word)),
            TokenKind::String => Some(self.leaf(Kind::String)),
            TokenKind::Number => Some(self.leaf(Kind::Number)),
            _ => {
                let start = self.start();
                self.expect("[")?;
                let value = self.apart(Self::assignment)?;
                self.expect("]")?;
                Some(self.node(Kind::Computed, start, vec![(Role::Value, value)]))
            }
        }
    }

    /// `[key: string]: T`. `None` leaves the parser at the `[`: it is a name that is computed.
    fn index_signature(&mut self, start: usize, before: &[Part]) -> Option<Id> {
        let before = before.to_vec();
        self.attempt(|parser| {
            parser.expect("[")?;
            let mut parts = before;
            parts.push(parser.binding(Role::Name)?);
            parser.expect(":")?;
            parts.push((Role::Key, parser.type_expression()?));
            parser.expect("]")?;
            parser.type_of_it(&mut parts)?;
            Some(parser.node(Kind::IndexSignature, start, parts))
        })
    }

    /// `{ a: string; b(): void }`.
    pub fn object_type(&mut self) -> Option<Id> {
        self.deeper(|parser| {
            let start = parser.start();
            parser.expect("{")?;
            parser.apart(|parser| {
                let mut members = Vec::new();
                while parser.token.kind != TokenKind::End && !parser.is("}") {
                    members.push((Role::Item, parser.or_broken(Self::type_member)));
                }
                parser.expect("}")?;
                Some(parser.node(Kind::ObjectType, start, members))
            })
        })
    }

    fn type_member(&mut self) -> Option<Id> {
        let start = self.start();
        let mut parts = Vec::new();
        let is_new = self.is("new") && self.is_after(&["(", "<"]);
        if is_new {
            parts.push(self.word(Role::Modifier));
        }
        if self.is_one_of(&["(", "<"]) {
            self.signature(&mut parts)?;
            let id = self.node(Kind::CallSignature, start, parts);
            return self.end_of_a_member(id);
        }
        self.modifiers(&mut parts);
        if self.is("[")
            && let Some(index) = self.index_signature(start, &parts)
        {
            return self.end_of_a_member(index);
        }
        parts.push((Role::Key, self.member_name()?));
        if self.is("?") {
            parts.push(self.word(Role::Operator));
        }
        let kind = match self.is_one_of(&["(", "<"]) {
            true => {
                self.signature(&mut parts)?;
                Kind::Method
            }
            false => {
                self.type_of_it(&mut parts)?;
                Kind::Field
            }
        };
        let id = self.node(kind, start, parts);
        self.end_of_a_member(id)
    }

    /// The members of a type are separated by `;`, `,` or their lines. The separator is not of the member.
    fn end_of_a_member(&mut self, id: Id) -> Option<Id> {
        match self.eat(",") {
            true => Some(id),
            false => self.semicolon().map(|()| id),
        }
    }

    // The functions.

    /// The types, the parameters and what is returned.
    pub fn signature(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        self.type_parameters(parts)?;
        let start = self.start();
        self.expect("(")?;
        let parameters = self.list(")", Self::parameter)?;
        let parameters = self.node(Kind::Parameters, start, parameters);
        parts.push((Role::Parameters, parameters));
        if self.eat(":") {
            parts.push((Role::Returns, self.returned()?));
        }
        Some(())
    }

    pub fn parameter(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = self.decorators()?;
        while self.is_one_of(&["public", "private", "protected", "readonly", "override"]) {
            let after = self.after();
            let next = &self.text[after.range.clone()];
            if after.kind != TokenKind::Name && !matches!(next, "{" | "[") {
                break;
            }
            parts.push(self.word(Role::Modifier));
        }
        parts.extend(self.rest_of_it());
        match self.is("this") {
            true => parts.push(self.word(Role::Key)),
            false => parts.push((Role::Name, self.pattern()?)),
        }
        if self.is("?") {
            parts.push(self.word(Role::Operator));
        }
        self.type_of_it(&mut parts)?;
        self.value_of_it(&mut parts)?;
        Some((Role::Item, self.node(Kind::Parameter, start, parts)))
    }

    // The objects.

    pub fn object(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("{")?;
        let parts = self.list("}", Self::property)?;
        Some(self.node(Kind::Object, start, parts))
    }

    fn property(&mut self) -> Option<Part> {
        let start = self.start();
        if self.is("...") {
            return Some((Role::Item, self.spread()?));
        }
        let mut parts = Vec::new();
        self.modifiers(&mut parts);
        let is_a_name = self.is_a_name();
        let key = self.member_name()?;
        parts.push((Role::Key, key));
        if self.is_one_of(&["(", "<"]) {
            self.signature(&mut parts)?;
            parts.push((Role::Body, self.body()?));
            return Some((Role::Item, self.node(Kind::Method, start, parts)));
        }
        if self.eat(":") {
            parts.push((Role::Value, self.assignment()?));
            return Some((Role::Item, self.node(Kind::Property, start, parts)));
        }
        if !is_a_name || parts.len() > 1 {
            return None;
        }
        // `{ a }`, and `{ a = 1 }` where the object is a pattern.
        self.becomes(key, Kind::Name);
        let mut parts = vec![(Role::Value, key)];
        if self.eat("=") {
            parts.push((Role::Default, self.assignment()?));
        }
        Some((Role::Item, self.node(Kind::Shorthand, start, parts)))
    }

    /// `...a`.
    pub fn spread(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("...")?;
        let value = self.assignment()?;
        Some(self.node(Kind::Spread, start, vec![(Role::Value, value)]))
    }
}
