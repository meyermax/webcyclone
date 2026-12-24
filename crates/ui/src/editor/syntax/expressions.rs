//! The expressions, by the strength of their operators.

use super::{
    Id, Kind, Role,
    lex::{self, TokenKind},
    parse::{Around, Parser, Part},
    statements::is_reserved,
};

/// How strong the operators between two values are; a stronger one takes its values first.
const COMPARES: u8 = 8;
const POWER: u8 = 12;

pub fn strength(operator: &str) -> Option<u8> {
    Some(match operator {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "==" | "!=" | "===" | "!==" => 7,
        "<" | ">" | "<=" | ">=" | "instanceof" | "in" | "as" | "satisfies" => COMPARES,
        "<<" | ">>" | ">>>" => 9,
        "+" | "-" => 10,
        "*" | "/" | "%" => 11,
        "**" => POWER,
        _ => return None,
    })
}

const ASSIGNS: [&str; 16] = [
    "=", "+=", "-=", "*=", "/=", "%=", "**=", "<<=", ">>=", ">>>=", "&=", "|=", "^=", "&&=", "||=",
    "??=",
];

impl Parser<'_> {
    /// An expression with the commas of a sequence.
    pub fn expression(&mut self) -> Option<Id> {
        let start = self.start();
        let first = self.assignment()?;
        if !self.is(",") {
            return Some(first);
        }
        let mut parts = vec![(Role::Item, first)];
        while self.eat(",") {
            parts.push((Role::Item, self.assignment()?));
        }
        Some(self.node(Kind::Sequence, start, parts))
    }

    /// An expression as it stands between commas.
    pub fn assignment(&mut self) -> Option<Id> {
        self.deeper(Self::assignment_here)
    }

    fn assignment_here(&mut self) -> Option<Id> {
        if let Some(arrow) = self.arrow() {
            return Some(arrow);
        }
        let start = self.start();
        if self.is("yield") && !self.is_after(&["=", ".", ",", ")"]) {
            return self.yielded(start);
        }
        let left = self.conditional()?;
        let end = self.operator_end();
        let operator = &self.text[self.start()..end];
        if self.token.kind != TokenKind::Sign || !ASSIGNS.contains(&operator) {
            return Some(left);
        }
        let operator = self.operator_to(end);
        let right = self.assignment()?;
        let parts = vec![(Role::Left, left), operator, (Role::Right, right)];
        Some(self.node(Kind::Assignment, start, parts))
    }

    /// Where the operator that begins with the next token ends: the lexer gives each `>` alone.
    fn operator_end(&self) -> usize {
        match self.is(">") {
            true => lex::greater(self.text, self.start()),
            false => self.token.range.end,
        }
    }

    /// The operator up to a place.
    fn operator_to(&mut self, end: usize) -> Part {
        let start = self.start();
        self.go_to(end);
        (Role::Operator, self.node(Kind::Word, start, Vec::new()))
    }

    fn yielded(&mut self, start: usize) -> Option<Id> {
        self.advance();
        let mut parts = Vec::new();
        if self.is("*") {
            parts.push(self.word(Role::Operator));
        }
        let ends = self.is_one_of(&[")", "]", "}", ",", ";", ":"])
            || self.token.is_on_a_new_line
            || self.token.kind == TokenKind::End;
        if !ends {
            parts.push((Role::Value, self.assignment()?));
        }
        Some(self.node(Kind::Yield, start, parts))
    }

    // The arrow functions.

    /// An arrow function, when there is one; otherwise the parser is where it was.
    fn arrow(&mut self) -> Option<Id> {
        let start = self.start();
        let may_be = match self.token.kind {
            TokenKind::Sign => self.is_one_of(&["(", "<"]),
            TokenKind::Name => {
                let after = self.after();
                let next = &self.text[after.range.clone()];
                let is_async = self.is("async")
                    && !after.is_on_a_new_line
                    && (after.kind == TokenKind::Name || matches!(next, "(" | "<"));
                next == "=>" || is_async
            }
            _ => false,
        };
        if !may_be || self.no_arrows.contains(&start) {
            return None;
        }
        let found = self.attempt(Self::arrow_here);
        if found.is_none() {
            self.no_arrows.insert(start);
        }
        found
    }

    fn arrow_here(&mut self) -> Option<Id> {
        let start = self.start();
        let mut parts = Vec::new();
        if self.is("async") && !self.is_after(&["=>"]) {
            parts.push(self.word(Role::Modifier));
        }
        let mut has_a_type = false;
        if self.is_a_name() {
            let at = self.start();
            let name = self.binding(Role::Name)?;
            let parameter = self.node(Kind::Parameter, at, vec![name]);
            let parameters = self.node(Kind::Parameters, at, vec![(Role::Item, parameter)]);
            parts.push((Role::Parameters, parameters));
        } else {
            self.signature(&mut parts)?;
            has_a_type = parts.iter().any(|(role, _)| *role == Role::Returns);
        }
        if self.token.is_on_a_new_line {
            return None;
        }
        self.expect("=>")?;
        let body = match self.is("{") {
            true => self.body()?,
            false => self.assignment()?,
        };
        // `a ? (b) : c => d`: the `:` was the one of the condition.
        if has_a_type && self.around.is_a_choice && !self.is(":") {
            return None;
        }
        parts.push((Role::Body, body));
        Some(self.node(Kind::Arrow, start, parts))
    }

    // The operators.

    fn conditional(&mut self) -> Option<Id> {
        let start = self.start();
        let test = self.binary(0)?;
        if !self.eat("?") {
            return Some(test);
        }
        let choice = Around {
            is_a_choice: true,
            ..Around::default()
        };
        let then = self.with(choice, Self::assignment)?;
        self.expect(":")?;
        let or_else = self.assignment()?;
        let parts = vec![
            (Role::Test, test),
            (Role::Then, then),
            (Role::Else, or_else),
        ];
        Some(self.node(Kind::Conditional, start, parts))
    }

    /// The values between operators that are stronger than `than`. A long sum is read in a loop, not deeper and deeper.
    fn binary(&mut self, than: u8) -> Option<Id> {
        let start = self.start();
        let mut left = self.unary()?;
        loop {
            let end = self.operator_end();
            let operator = &self.text[self.start()..end];
            let is_one = match self.token.kind {
                TokenKind::Sign => true,
                TokenKind::Name => match operator {
                    "in" => !self.around.is_a_head,
                    "as" | "satisfies" => !self.token.is_on_a_new_line,
                    _ => true,
                },
                _ => false,
            };
            let strength = strength(operator).filter(|own| is_one && *own > than);
            let Some(strength) = strength else {
                return Some(left);
            };
            let is_a_cast = matches!(operator, "as" | "satisfies");
            let operator = self.operator_to(end);
            if is_a_cast {
                let of = match self.is("const") {
                    true => self.leaf(Kind::Type),
                    false => self.type_expression()?,
                };
                let parts = vec![(Role::Value, left), operator, (Role::Type, of)];
                left = self.node(Kind::Cast, start, parts);
                continue;
            }
            // `a ** b ** c` begins at its end.
            let than = match strength {
                POWER => POWER - 1,
                own => own,
            };
            let right = self.deeper(|parser| parser.binary(than))?;
            let parts = vec![(Role::Left, left), operator, (Role::Right, right)];
            left = self.node(Kind::Binary, start, parts);
        }
    }

    fn unary(&mut self) -> Option<Id> {
        self.deeper(Self::unary_here)
    }

    fn unary_here(&mut self) -> Option<Id> {
        let start = self.start();
        if self.is_one_of(&["!", "~", "+", "-", "typeof", "void", "delete"]) {
            let operator = self.word(Role::Operator);
            let value = self.unary()?;
            return Some(self.node(Kind::Unary, start, vec![operator, (Role::Value, value)]));
        }
        if self.is_one_of(&["++", "--"]) {
            let operator = self.word(Role::Operator);
            let value = self.unary()?;
            return Some(self.node(Kind::Update, start, vec![operator, (Role::Value, value)]));
        }
        if self.is("await") && !self.is_after(&["=", ".", ",", ")", ";"]) {
            self.advance();
            let value = self.unary()?;
            return Some(self.node(Kind::Await, start, vec![(Role::Value, value)]));
        }
        if self.is("<") && !self.dialect.elements {
            // `<T>a`.
            self.advance();
            let of = match self.is("const") {
                true => self.leaf(Kind::Type),
                false => self.apart(Self::type_expression)?,
            };
            self.expect(">")?;
            let value = self.unary()?;
            let parts = vec![(Role::Type, of), (Role::Value, value)];
            return Some(self.node(Kind::Cast, start, parts));
        }
        let value = self.chain()?;
        if self.is_one_of(&["++", "--"]) && !self.token.is_on_a_new_line {
            let operator = self.word(Role::Operator);
            return Some(self.node(Kind::Update, start, vec![(Role::Value, value), operator]));
        }
        Some(value)
    }

    // The chains of members and calls.

    /// `a.b[c](d)`.
    pub fn chain(&mut self) -> Option<Id> {
        let start = self.start();
        let first = match self.is("new") {
            true => self.created()?,
            false => self.primary()?,
        };
        self.links(start, first, true)
    }

    fn created(&mut self) -> Option<Id> {
        let start = self.start();
        self.advance();
        if self.eat(".") {
            self.expect("target")?;
            return Some(self.node(Kind::Meta, start, Vec::new()));
        }
        let at = self.start();
        let first = match self.is("new") {
            true => self.deeper(Self::created)?,
            false => self.primary()?,
        };
        let callee = self.links(at, first, false)?;
        let mut parts = vec![(Role::Callee, callee)];
        if self.is("<")
            && let Some(types) = self.attempt(Self::types_of_a_call)
        {
            parts.extend(types);
        }
        if self.eat("(") {
            parts.extend(self.arguments()?);
        }
        Some(self.node(Kind::New, start, parts))
    }

    fn types_of_a_call(&mut self) -> Option<Vec<Part>> {
        let mut types = Vec::new();
        self.type_arguments(&mut types)?;
        let is_called = self.is("(") || self.token.kind == TokenKind::Template;
        is_called.then_some(types)
    }

    fn arguments(&mut self) -> Option<Vec<Part>> {
        self.list(")", |parser| {
            let value = match parser.is("...") {
                true => parser.spread()?,
                false => parser.assignment()?,
            };
            Some((Role::Argument, value))
        })
    }

    fn links(&mut self, start: usize, first: Id, calls: bool) -> Option<Id> {
        let mut value = first;
        loop {
            if self.token.kind == TokenKind::Template {
                let template = self.template(false)?;
                let parts = vec![(Role::Callee, value), (Role::Value, template)];
                value = self.node(Kind::TaggedTemplate, start, parts);
                continue;
            }
            if self.token.kind != TokenKind::Sign {
                return Some(value);
            }
            let mut parts = vec![(Role::Object, value)];
            match self.word_here() {
                "." => {
                    self.advance();
                    if !self.is_a_name() {
                        return None;
                    }
                    parts.push(self.word(Role::Name));
                    value = self.node(Kind::Member, start, parts);
                }
                "?." if calls => {
                    let operator = self.word(Role::Operator);
                    parts.push(operator);
                    if self.is_a_name() {
                        parts.push(self.word(Role::Name));
                        value = self.node(Kind::Member, start, parts);
                    } else if self.eat("[") {
                        parts.push((Role::Index, self.apart(Self::expression)?));
                        self.expect("]")?;
                        value = self.node(Kind::Index, start, parts);
                    } else {
                        let mut parts = vec![(Role::Callee, value), operator];
                        if self.is("<") {
                            self.type_arguments(&mut parts)?;
                        }
                        self.expect("(")?;
                        parts.extend(self.arguments()?);
                        value = self.node(Kind::Call, start, parts);
                    }
                }
                "[" => {
                    self.advance();
                    parts.push((Role::Index, self.apart(Self::expression)?));
                    self.expect("]")?;
                    value = self.node(Kind::Index, start, parts);
                }
                "!" if !self.token.is_on_a_new_line => {
                    self.advance();
                    value = self.node(Kind::NonNull, start, vec![(Role::Value, value)]);
                }
                "(" if calls => {
                    self.advance();
                    let mut parts = vec![(Role::Callee, value)];
                    parts.extend(self.arguments()?);
                    value = self.node(Kind::Call, start, parts);
                }
                "<" if calls => {
                    let Some(types) = self.attempt(Self::types_of_a_call) else {
                        return Some(value);
                    };
                    let mut parts = vec![(Role::Callee, value)];
                    parts.extend(types);
                    if self.eat("(") {
                        parts.extend(self.arguments()?);
                        value = self.node(Kind::Call, start, parts);
                    } else {
                        parts.push((Role::Value, self.template(false)?));
                        value = self.node(Kind::TaggedTemplate, start, parts);
                    }
                }
                _ => return Some(value),
            }
        }
    }

    // The values.

    pub fn primary(&mut self) -> Option<Id> {
        match self.token.kind {
            TokenKind::Number => Some(self.leaf(Kind::Number)),
            TokenKind::String => Some(self.leaf(Kind::String)),
            TokenKind::Template => self.template(false),
            TokenKind::End => None,
            TokenKind::Sign => self.primary_of_signs(),
            TokenKind::Name => self.primary_of_words(),
        }
    }

    fn primary_of_signs(&mut self) -> Option<Id> {
        let start = self.start();
        match self.word_here() {
            "(" => {
                self.advance();
                let value = self.apart(Self::expression)?;
                self.expect(")")?;
                Some(self.node(Kind::Parenthesized, start, vec![(Role::Value, value)]))
            }
            "[" => self.array(),
            "{" => self.object(),
            "/" | "/=" => {
                let end = lex::regular_expression_end(self.text, start)?;
                self.go_to(end);
                Some(self.node(Kind::RegularExpression, start, Vec::new()))
            }
            "<" if self.dialect.elements => self.deeper(Self::element),
            "@" => {
                let decorators = self.decorators()?;
                self.class(start, decorators)
            }
            _ => None,
        }
    }

    fn primary_of_words(&mut self) -> Option<Id> {
        let start = self.start();
        match self.word_here() {
            "this" => Some(self.leaf(Kind::This)),
            "super" => Some(self.leaf(Kind::Super)),
            "true" | "false" | "null" => Some(self.leaf(Kind::Constant)),
            "function" => self.function(start, Vec::new()),
            "class" => self.class(start, Vec::new()),
            "async" if self.is_after(&["function"]) => {
                let modifier = self.word(Role::Modifier);
                self.function(start, vec![modifier])
            }
            "import" => {
                self.advance();
                if self.eat(".") {
                    // `import.meta`.
                    self.is_a_name().then(|| self.advance())?;
                } else if !self.is("(") {
                    return None;
                }
                Some(self.node(Kind::Meta, start, Vec::new()))
            }
            // `#field in object`.
            word if word.starts_with('#') => Some(self.leaf(Kind::Word)),
            word if is_reserved(word) => None,
            _ => Some(self.leaf(Kind::Name)),
        }
    }

    fn array(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("[")?;
        self.apart(|parser| {
            let mut parts = Vec::new();
            loop {
                // `[, a]`.
                while parser.eat(",") {}
                if parser.eat("]") {
                    return Some(parser.node(Kind::Array, start, parts));
                }
                let item = match parser.is("...") {
                    true => parser.spread()?,
                    false => parser.assignment()?,
                };
                parts.push((Role::Item, item));
                if !parser.is_one_of(&[",", "]"]) {
                    return None;
                }
            }
        })
    }

    /// A template with the expressions in it, or with the types when it is a type.
    pub fn template(&mut self, of_types: bool) -> Option<Id> {
        let start = self.start();
        let bytes = self.text.as_bytes();
        let mut at = self.token.range.end;
        let mut parts = Vec::new();
        loop {
            match bytes.get(at)? {
                b'\\' => at += 2,
                b'`' => {
                    self.go_to(at + 1);
                    return Some(self.node(Kind::Template, start, parts));
                }
                b'$' if bytes.get(at + 1) == Some(&b'{') => {
                    self.go_to(at + 2);
                    let item = match of_types {
                        true => self.apart(Self::type_expression)?,
                        false => self.apart(Self::expression)?,
                    };
                    parts.push((Role::Item, item));
                    if !self.is("}") {
                        return None;
                    }
                    at = self.token.range.end;
                }
                _ => at += 1,
            }
        }
    }
}
