//! The types. Most of them are a [`Kind::Type`] with the types in it: the refactorings ask only which names a type has,
//! where it begins and ends, and what the members of an object type are.

use super::{
    Id, Kind, Role,
    lex::TokenKind,
    parse::{Around, Parser, Part},
    statements::is_reserved,
};

/// The types of the language: names that are declared nowhere.
const OWN: [&str; 13] = [
    "any",
    "bigint",
    "boolean",
    "false",
    "never",
    "null",
    "number",
    "object",
    "string",
    "symbol",
    "true",
    "undefined",
    "unknown",
];

impl Parser<'_> {
    pub fn type_expression(&mut self) -> Option<Id> {
        self.deeper(Self::type_here)
    }

    /// `: type`.
    pub fn type_of_it(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        if self.eat(":") {
            parts.push((Role::Type, self.type_expression()?));
        }
        Some(())
    }

    /// What a function returns: a type, `a is T`, `asserts a`, `asserts a is T`.
    pub fn returned(&mut self) -> Option<Id> {
        let start = self.start();
        let mut parts = Vec::new();
        let asserts = self.is("asserts") && {
            let after = self.after();
            after.kind == TokenKind::Name && !after.is_on_a_new_line
        };
        if asserts {
            parts.push(self.word(Role::Modifier));
        }
        if self.is_a_name() && (asserts || self.is_after(&["is"])) {
            let kind = match self.is("this") {
                true => Kind::This,
                false => Kind::Name,
            };
            parts.push((Role::Name, self.leaf(kind)));
            if self.eat("is") {
                parts.push((Role::Type, self.type_expression()?));
            }
            return Some(self.node(Kind::Type, start, parts));
        }
        self.type_expression()
    }

    pub fn types_with_commas(&mut self, role: Role, parts: &mut Vec<Part>) -> Option<()> {
        loop {
            parts.push((role, self.type_expression()?));
            if !self.eat(",") {
                return Some(());
            }
        }
    }

    /// `<T extends A = B>`, when it is there.
    pub fn type_parameters(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        if self.eat("<") {
            parts.extend(self.list(">", Self::type_parameter)?);
        }
        Some(())
    }

    fn type_parameter(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = Vec::new();
        while self.is_one_of(&["const", "in", "out"]) && self.after().kind == TokenKind::Name {
            parts.push(self.word(Role::Modifier));
        }
        parts.push(self.binding(Role::Name)?);
        if self.eat("extends") {
            parts.push((Role::Extends, self.type_expression()?));
        }
        if self.eat("=") {
            parts.push((Role::Default, self.type_expression()?));
        }
        let id = self.node(Kind::TypeParameter, start, parts);
        Some((Role::TypeParameter, id))
    }

    /// `<string, T[]>`.
    pub fn type_arguments(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        self.expect("<")?;
        let types = self.list(">", |parser| {
            Some((Role::TypeArgument, parser.type_expression()?))
        })?;
        parts.extend(types);
        Some(())
    }

    fn type_here(&mut self) -> Option<Id> {
        let start = self.start();
        let may_be_a_function = self.is_one_of(&["(", "<"])
            || self.is("new")
            || self.is("abstract") && self.is_after(&["new"]);
        if may_be_a_function && let Some(found) = self.attempt(Self::function_type) {
            return Some(found);
        }
        let checked = self.joined("|", |parser| parser.joined("&", Self::prefixed))?;
        if !self.is("extends") || self.token.is_on_a_new_line {
            return Some(checked);
        }
        self.advance();
        let condition = Around {
            is_a_condition: true,
            ..Around::default()
        };
        let mut parts = vec![(Role::Item, checked)];
        let extended = self.with(condition, Self::type_expression)?;
        parts.push((Role::Item, extended));
        self.expect("?")?;
        parts.push((Role::Item, self.apart(Self::type_expression)?));
        self.expect(":")?;
        parts.push((Role::Item, self.apart(Self::type_expression)?));
        Some(self.node(Kind::Type, start, parts))
    }

    fn function_type(&mut self) -> Option<Id> {
        let start = self.start();
        let mut parts = Vec::new();
        while self.is_one_of(&["abstract", "new"]) {
            parts.push(self.word(Role::Modifier));
        }
        self.type_parameters(&mut parts)?;
        let at = self.start();
        self.expect("(")?;
        let parameters = self.list(")", Self::parameter)?;
        let parameters = self.node(Kind::Parameters, at, parameters);
        parts.push((Role::Parameters, parameters));
        self.expect("=>")?;
        parts.push((Role::Returns, self.returned()?));
        Some(self.node(Kind::FunctionType, start, parts))
    }

    /// Types with a sign between them, and one before the first of them, too.
    fn joined(&mut self, sign: &str, mut read: impl FnMut(&mut Self) -> Option<Id>) -> Option<Id> {
        let start = self.start();
        let leads = self.eat(sign);
        let first = read(self)?;
        if !self.is(sign) && !leads {
            return Some(first);
        }
        let mut parts = vec![(Role::Item, first)];
        while self.eat(sign) {
            parts.push((Role::Item, read(self)?));
        }
        Some(self.node(Kind::Type, start, parts))
    }

    /// `keyof T`, `readonly T[]`, `infer T extends U`, and the brackets behind a type.
    fn prefixed(&mut self) -> Option<Id> {
        let start = self.start();
        let goes_on = || {
            let after = self.after();
            matches!(after.kind, TokenKind::Name | TokenKind::Template)
                || matches!(&self.text[after.range], "(" | "[" | "{")
        };
        if self.is_one_of(&["keyof", "unique", "readonly"]) && goes_on() {
            self.advance();
            let of = self.deeper(Self::prefixed)?;
            return Some(self.node(Kind::Type, start, vec![(Role::Item, of)]));
        }
        if self.is("infer") && self.after().kind == TokenKind::Name {
            self.advance();
            let at = self.start();
            let mut parts = vec![self.binding(Role::Name)?];
            let is_in_a_condition = self.around.is_a_condition;
            let extended = self.attempt(|parser| {
                parser.expect("extends")?;
                let condition = Around {
                    is_a_condition: true,
                    ..Around::default()
                };
                let extended = parser.with(condition, Self::type_expression)?;
                // `infer U extends V ? …` is a condition, unless the `?` is the one of a condition around it.
                (is_in_a_condition || !parser.is("?")).then_some(extended)
            });
            parts.extend(extended.map(|extended| (Role::Extends, extended)));
            let id = self.node(Kind::TypeParameter, at, parts);
            return Some(self.node(Kind::Type, start, vec![(Role::TypeParameter, id)]));
        }
        let mut found = self.single()?;
        while self.is("[") && !self.token.is_on_a_new_line {
            self.advance();
            let mut parts = vec![(Role::Item, found)];
            if !self.is("]") {
                parts.push((Role::Index, self.apart(Self::type_expression)?));
            }
            self.expect("]")?;
            found = self.node(Kind::Type, start, parts);
        }
        Some(found)
    }

    fn single(&mut self) -> Option<Id> {
        let start = self.start();
        match self.token.kind {
            TokenKind::String | TokenKind::Number => return Some(self.leaf(Kind::Type)),
            TokenKind::Template => {
                let template = self.template(true)?;
                return Some(self.node(Kind::Type, start, vec![(Role::Item, template)]));
            }
            TokenKind::End => return None,
            TokenKind::Name | TokenKind::Sign => {}
        }
        match self.word_here() {
            "(" => {
                self.advance();
                let of = self.apart(Self::type_expression)?;
                self.expect(")")?;
                Some(self.node(Kind::Type, start, vec![(Role::Item, of)]))
            }
            "[" => {
                self.advance();
                let parts = self.list("]", Self::element_of_a_tuple)?;
                Some(self.node(Kind::Type, start, parts))
            }
            "{" => match self.attempt(Self::mapped) {
                Some(mapped) => Some(mapped),
                None => self.object_type(),
            },
            "-" => {
                self.advance();
                (self.token.kind == TokenKind::Number).then(|| self.advance())?;
                Some(self.node(Kind::Type, start, Vec::new()))
            }
            "typeof" => {
                self.advance();
                if self.is("import") {
                    let of = self.imported_type()?;
                    return Some(self.node(Kind::Type, start, vec![(Role::Item, of)]));
                }
                let mut parts = match self.is("this") {
                    true => vec![(Role::Name, self.leaf(Kind::This))],
                    false => vec![self.named(Kind::Name)?],
                };
                self.names_behind(&mut parts)?;
                Some(self.node(Kind::Type, start, parts))
            }
            "import" => self.imported_type(),
            "void" | "this" => Some(self.leaf(Kind::Type)),
            word if OWN.contains(&word) && !self.is_after(&["."]) => Some(self.leaf(Kind::Type)),
            _ => {
                let mut parts = vec![self.named(Kind::TypeReference)?];
                self.names_behind(&mut parts)?;
                Some(self.node(Kind::TypeName, start, parts))
            }
        }
    }

    fn named(&mut self, kind: Kind) -> Option<Part> {
        let is_one = self.is_a_name() && !is_reserved(self.word_here());
        is_one.then(|| (Role::Name, self.leaf(kind)))
    }

    /// `.b.C<D>`.
    fn names_behind(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        while self.eat(".") {
            if !self.is_a_name() {
                return None;
            }
            parts.push(self.word(Role::Key));
        }
        if self.is("<") && !self.token.is_on_a_new_line {
            self.type_arguments(parts)?;
        }
        Some(())
    }

    /// `import('a').B<C>`.
    fn imported_type(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("import")?;
        self.expect("(")?;
        if self.token.kind != TokenKind::String {
            return None;
        }
        let mut parts = vec![(Role::Source, self.leaf(Kind::String))];
        if self.eat(",") && self.is("{") {
            parts.push((Role::Value, self.object()?));
        }
        self.expect(")")?;
        self.names_behind(&mut parts)?;
        Some(self.node(Kind::Type, start, parts))
    }

    /// `a: string`, `b?: T`, `...c: T[]`, `T?`.
    fn element_of_a_tuple(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = self.rest_of_it();
        let is_named = self.is_a_name() && {
            let after = self.after();
            let next = &self.text[after.range.clone()];
            next == ":" || next == "?" && self.text[after.range.end..].trim_start().starts_with(':')
        };
        if is_named {
            parts.push(self.word(Role::Key));
            self.eat("?");
            self.expect(":")?;
        }
        parts.push((Role::Item, self.type_expression()?));
        self.eat("?");
        Some((Role::Item, self.node(Kind::Type, start, parts)))
    }

    /// `{ readonly [K in T as U]?: V }`.
    fn mapped(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("{")?;
        self.apart(|parser| {
            let signed = |parser: &mut Self, word: &str| {
                if parser.is_one_of(&["+", "-"]) {
                    parser.advance();
                }
                parser.eat(word);
            };
            signed(parser, "readonly");
            let at = parser.start();
            parser.expect("[")?;
            let mut parts = vec![parser.binding(Role::Name)?];
            parser.expect("in")?;
            parts.push((Role::Key, parser.type_expression()?));
            if parser.eat("as") {
                parts.push((Role::Default, parser.type_expression()?));
            }
            parser.expect("]")?;
            signed(parser, "?");
            parser.type_of_it(&mut parts)?;
            let member = parser.node(Kind::IndexSignature, at, parts);
            parser.eat(";");
            parser.expect("}")?;
            Some(parser.node(Kind::Type, start, vec![(Role::Item, member)]))
        })
    }
}
