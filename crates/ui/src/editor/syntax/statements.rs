//! The statements and the declarations.

use super::{
    Id, Kind, Role,
    lex::TokenKind,
    parse::{Around, Parser, Part},
};

/// The words that are no names of variables.
const RESERVED: [&str; 35] = [
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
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
    "import",
    "in",
    "instanceof",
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
    "var",
    "void",
    "while",
];
/// The words behind a name that is no first word of a declaration: `type as string`.
const OPERATORS: [&str; 6] = ["as", "in", "instanceof", "is", "of", "satisfies"];

pub(super) fn is_reserved(word: &str) -> bool {
    RESERVED.contains(&word) || word == "with"
}

impl Parser<'_> {
    pub fn statement(&mut self) -> Option<Id> {
        self.deeper(|parser| parser.apart(Self::statement_here))
    }

    fn statement_here(&mut self) -> Option<Id> {
        let start = self.start();
        if self.begins_a_declaration() {
            return self.declaration(start, Vec::new());
        }
        if !matches!(self.token.kind, TokenKind::Name | TokenKind::Sign) {
            return self.expression_statement(start);
        }
        match self.word_here() {
            "{" => self.block(),
            ";" => Some(self.leaf(Kind::Empty)),
            "@" => {
                let decorators = self.decorators()?;
                match self.is("export") {
                    true => self.export(start, decorators),
                    false => self.declaration(start, decorators),
                }
            }
            "import" if !self.is_after(&["(", "."]) => self.import(start, Vec::new()),
            "export" => self.export(start, Vec::new()),
            "if" => self.condition(start),
            "for" => self.for_statement(start),
            "while" => {
                self.advance();
                let test = self.in_parentheses()?;
                let body = self.statement()?;
                let parts = vec![(Role::Test, test), (Role::Body, body)];
                Some(self.node(Kind::While, start, parts))
            }
            "do" => {
                self.advance();
                let body = self.statement()?;
                self.expect("while")?;
                let test = self.in_parentheses()?;
                self.eat(";");
                let parts = vec![(Role::Body, body), (Role::Test, test)];
                Some(self.node(Kind::DoWhile, start, parts))
            }
            "return" => self.with_a_value(Kind::Return),
            "throw" => self.with_a_value(Kind::Throw),
            "break" => self.with_a_label(Kind::Break),
            "continue" => self.with_a_label(Kind::Continue),
            "try" => self.try_statement(start),
            "switch" => self.switch(start),
            "debugger" => {
                let id = self.leaf(Kind::Empty);
                self.ended(id)
            }
            _ if self.is_a_name() && self.is_after(&[":"]) => {
                let label = self.word(Role::Label);
                self.expect(":")?;
                let body = self.statement()?;
                Some(self.node(Kind::Labeled, start, vec![label, (Role::Body, body)]))
            }
            _ => self.expression_statement(start),
        }
    }

    fn expression_statement(&mut self, start: usize) -> Option<Id> {
        let value = self.expression()?;
        let id = self.node(Kind::ExpressionStatement, start, vec![(Role::Value, value)]);
        self.ended(id)
    }

    pub fn block(&mut self) -> Option<Id> {
        let start = self.start();
        self.expect("{")?;
        let mut items = Vec::new();
        while self.token.kind != TokenKind::End && !self.is("}") {
            items.push((Role::Item, self.or_broken(Self::statement)));
        }
        self.expect("}")?;
        Some(self.node(Kind::Block, start, items))
    }

    /// The expression of the head of a statement.
    fn in_parentheses(&mut self) -> Option<Id> {
        self.expect("(")?;
        let value = self.expression()?;
        self.expect(")")?;
        Some(value)
    }

    fn condition(&mut self, start: usize) -> Option<Id> {
        self.advance();
        let test = self.in_parentheses()?;
        let mut parts = vec![(Role::Test, test), (Role::Then, self.statement()?)];
        if self.eat("else") {
            parts.push((Role::Else, self.statement()?));
        }
        Some(self.node(Kind::If, start, parts))
    }

    fn for_statement(&mut self, start: usize) -> Option<Id> {
        self.advance();
        let mut parts = Vec::new();
        if self.is("await") {
            parts.push(self.word(Role::Modifier));
        }
        self.expect("(")?;
        let head = Around {
            is_a_head: true,
            ..Around::default()
        };
        let first = match self.is(";") {
            true => None,
            false => Some(self.with(head, |parser| {
                let start = parser.start();
                match parser.begins_a_declaration() {
                    true => parser.variables(start, Vec::new()),
                    false => parser.expression(),
                }
            })?),
        };
        if let Some(left) = first.filter(|_| self.is_one_of(&["of", "in"])) {
            parts.push((Role::Left, left));
            parts.push(self.word(Role::Operator));
            parts.push((Role::Right, self.expression()?));
            self.expect(")")?;
            parts.push((Role::Body, self.statement()?));
            return Some(self.node(Kind::ForEach, start, parts));
        }
        parts.extend(first.map(|first| (Role::Start, first)));
        self.expect(";")?;
        if !self.is(";") {
            parts.push((Role::Test, self.expression()?));
        }
        self.expect(";")?;
        if !self.is(")") {
            parts.push((Role::Update, self.expression()?));
        }
        self.expect(")")?;
        parts.push((Role::Body, self.statement()?));
        Some(self.node(Kind::For, start, parts))
    }

    fn with_a_value(&mut self, kind: Kind) -> Option<Id> {
        let start = self.start();
        self.advance();
        let ends = self.is_one_of(&[";", "}"])
            || self.token.is_on_a_new_line
            || self.token.kind == TokenKind::End;
        let mut parts = Vec::new();
        if !ends {
            parts.push((Role::Value, self.expression()?));
        }
        let id = self.node(kind, start, parts);
        self.ended(id)
    }

    fn with_a_label(&mut self, kind: Kind) -> Option<Id> {
        let start = self.start();
        self.advance();
        let mut parts = Vec::new();
        if self.is_a_name() && !self.token.is_on_a_new_line {
            parts.push(self.word(Role::Label));
        }
        let id = self.node(kind, start, parts);
        self.ended(id)
    }

    fn try_statement(&mut self, start: usize) -> Option<Id> {
        self.advance();
        let mut parts = vec![(Role::Body, self.block()?)];
        if self.is("catch") {
            let start = self.start();
            self.advance();
            let mut caught = Vec::new();
            if self.eat("(") {
                caught.push((Role::Name, self.pattern()?));
                self.type_of_it(&mut caught)?;
                self.expect(")")?;
            }
            caught.push((Role::Body, self.block()?));
            let handler = self.node(Kind::Catch, start, caught);
            parts.push((Role::Handler, handler));
        }
        if self.eat("finally") {
            parts.push((Role::Finally, self.block()?));
        }
        Some(self.node(Kind::Try, start, parts))
    }

    fn switch(&mut self, start: usize) -> Option<Id> {
        self.advance();
        let mut parts = vec![(Role::Value, self.in_parentheses()?)];
        self.expect("{")?;
        while !self.eat("}") {
            let start = self.start();
            let mut case = Vec::new();
            if self.eat("case") {
                case.push((Role::Test, self.expression()?));
            } else {
                self.expect("default")?;
            }
            self.expect(":")?;
            while self.token.kind != TokenKind::End && !self.is_one_of(&["case", "default", "}"]) {
                case.push((Role::Item, self.or_broken(Self::statement)));
            }
            parts.push((Role::Item, self.node(Kind::Case, start, case)));
        }
        Some(self.node(Kind::Switch, start, parts))
    }

    // The declarations.

    /// Whether the next word begins a declaration; most of them are names too: `type = 1`.
    fn begins_a_declaration(&self) -> bool {
        if !self.is_a_name() {
            return false;
        }
        let word = self.word_here();
        if matches!(word, "const" | "var" | "function" | "class" | "enum") {
            return true;
        }
        let after = self.after();
        let next = &self.text[after.range.clone()];
        let is_a_name =
            after.kind == TokenKind::Name && !after.is_on_a_new_line && !OPERATORS.contains(&next);
        match word {
            "let" => after.kind == TokenKind::Name || matches!(next, "[" | "{"),
            "async" => next == "function" && !after.is_on_a_new_line,
            "abstract" => next == "class",
            "using" | "interface" | "type" | "namespace" | "declare" => is_a_name,
            "module" => is_a_name || after.kind == TokenKind::String,
            _ => false,
        }
    }

    /// A declaration behind its decorators and the words `export` and `default`.
    pub fn declaration(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        while self.is_one_of(&["declare", "abstract", "async"])
            || self.is("const") && self.is_after(&["enum"])
        {
            parts.push(self.word(Role::Modifier));
        }
        match self.word_here() {
            "const" | "let" | "var" | "using" => {
                let id = self.variables(start, parts)?;
                self.ended(id)
            }
            "function" => self.function(start, parts),
            "class" => self.class(start, parts),
            "interface" => {
                self.advance();
                parts.push(self.binding(Role::Name)?);
                self.type_parameters(&mut parts)?;
                if self.eat("extends") {
                    self.types_with_commas(Role::Extends, &mut parts)?;
                }
                parts.push((Role::Body, self.object_type()?));
                Some(self.node(Kind::Interface, start, parts))
            }
            "type" => {
                self.advance();
                parts.push(self.binding(Role::Name)?);
                self.type_parameters(&mut parts)?;
                self.expect("=")?;
                parts.push((Role::Value, self.type_expression()?));
                let id = self.node(Kind::TypeAlias, start, parts);
                self.ended(id)
            }
            "enum" => {
                self.advance();
                parts.push(self.binding(Role::Name)?);
                let body = self.start();
                self.expect("{")?;
                let members = self.list("}", Self::enum_member)?;
                parts.push((Role::Body, self.node(Kind::Members, body, members)));
                Some(self.node(Kind::Enum, start, parts))
            }
            "namespace" | "module" | "global" => {
                if !self.is("global") {
                    self.advance();
                }
                if self.token.kind == TokenKind::String {
                    parts.push((Role::Source, self.leaf(Kind::String)));
                } else {
                    parts.push(self.binding(Role::Name)?);
                }
                while self.eat(".") {
                    parts.push(self.word(Role::Key));
                }
                if self.is("{") {
                    parts.push((Role::Body, self.block()?));
                    return Some(self.node(Kind::Namespace, start, parts));
                }
                let id = self.node(Kind::Namespace, start, parts);
                self.ended(id)
            }
            _ => None,
        }
    }

    fn enum_member(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = vec![(Role::Key, self.member_name()?)];
        self.value_of_it(&mut parts)?;
        Some((Role::Item, self.node(Kind::EnumMember, start, parts)))
    }

    /// `const a = 1, b`, without its end: also in the head of a `for`.
    pub fn variables(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        parts.push(self.word(Role::Modifier));
        loop {
            let at = self.start();
            let mut declarator = vec![(Role::Name, self.pattern()?)];
            // `let a!: string`.
            if self.is("!") {
                declarator.push(self.word(Role::Operator));
            }
            self.type_of_it(&mut declarator)?;
            self.value_of_it(&mut declarator)?;
            let declarator = self.node(Kind::Declarator, at, declarator);
            parts.push((Role::Item, declarator));
            if !self.eat(",") {
                return Some(self.node(Kind::Variables, start, parts));
            }
        }
    }

    /// `= value`.
    pub fn value_of_it(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        if self.eat("=") {
            parts.push((Role::Value, self.assignment()?));
        }
        Some(())
    }

    /// `function name(…) {…}` from the word, as a statement and as an expression.
    pub fn function(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        self.expect("function")?;
        if self.is("*") {
            parts.push(self.word(Role::Modifier));
        }
        if self.is_a_name() {
            parts.push(self.binding(Role::Name)?);
        }
        self.signature(&mut parts)?;
        if self.is("{") {
            parts.push((Role::Body, self.body()?));
            return Some(self.node(Kind::Function, start, parts));
        }
        // An overload.
        let id = self.node(Kind::Function, start, parts);
        self.ended(id)
    }

    /// The block of a function: what stands around the function does not matter in it.
    pub fn body(&mut self) -> Option<Id> {
        self.apart(Self::block)
    }

    pub fn class(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        self.expect("class")?;
        if self.is_a_name() && !self.is_one_of(&["extends", "implements"]) {
            parts.push(self.binding(Role::Name)?);
        }
        self.type_parameters(&mut parts)?;
        if self.eat("extends") {
            parts.push((Role::Extends, self.chain()?));
            if self.is("<") {
                self.type_arguments(&mut parts)?;
            }
        }
        if self.eat("implements") {
            self.types_with_commas(Role::Implements, &mut parts)?;
        }
        let body = self.start();
        self.expect("{")?;
        let mut members = Vec::new();
        while self.token.kind != TokenKind::End && !self.is("}") {
            let member = self.or_broken(|parser| parser.apart(Self::class_member));
            members.push((Role::Item, member));
        }
        self.expect("}")?;
        parts.push((Role::Body, self.node(Kind::Members, body, members)));
        Some(self.node(Kind::Class, start, parts))
    }

    pub fn decorators(&mut self) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        while self.is("@") {
            let start = self.start();
            self.advance();
            let value = self.chain()?;
            let decorator = self.node(Kind::Decorator, start, vec![(Role::Value, value)]);
            parts.push((Role::Decorator, decorator));
        }
        Some(parts)
    }

    // The modules.

    fn import(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        self.expect("import")?;
        if self.token.kind == TokenKind::String {
            return self.source(Kind::Import, start, parts);
        }
        if self.is("type") {
            let after = self.after();
            let next = &self.text[after.range.clone()];
            if matches!(next, "{" | "*") || after.kind == TokenKind::Name && next != "from" {
                parts.push(self.word(Role::Modifier));
            }
        }
        if self.is_a_name() {
            let at = self.start();
            let name = self.binding(Role::Name)?;
            if self.eat("=") {
                parts.push(name);
                parts.push((Role::Value, self.expression()?));
                let id = self.node(Kind::ImportEquals, start, parts);
                return self.ended(id);
            }
            let named = self.node(Kind::ImportedDefault, at, vec![name]);
            parts.push((Role::Item, named));
            if self.is("from") {
                self.advance();
                return self.source(Kind::Import, start, parts);
            }
            self.expect(",")?;
        }
        let at = self.start();
        if self.eat("*") {
            self.expect("as")?;
            let name = self.binding(Role::Name)?;
            let named = self.node(Kind::ImportedAll, at, vec![name]);
            parts.push((Role::Item, named));
        } else {
            self.expect("{")?;
            parts.extend(self.list("}", Self::imported)?);
        }
        self.expect("from")?;
        self.source(Kind::Import, start, parts)
    }

    /// `a`, `a as b`, `type a`, `default as a` between the braces of an import.
    fn imported(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = Vec::new();
        self.word_type(&mut parts);
        let is_a_name = self.is_a_name();
        if !is_a_name && self.token.kind != TokenKind::String {
            return None;
        }
        if self.is_after(&["as"]) {
            parts.push(self.word(Role::Key));
            self.expect("as")?;
        }
        parts.push(self.binding(Role::Name)?);
        Some((Role::Item, self.node(Kind::Imported, start, parts)))
    }

    /// The word `type` before a name in braces, unless it is the name.
    fn word_type(&mut self, parts: &mut Vec<Part>) {
        if self.is("type") && !self.is_after(&[",", "}", "as"]) {
            parts.push(self.word(Role::Modifier));
        }
    }

    /// The name of the module with what an import says of it, and the end of the statement.
    fn source(&mut self, kind: Kind, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        if self.token.kind != TokenKind::String {
            return None;
        }
        parts.push((Role::Source, self.leaf(Kind::String)));
        if self.is_one_of(&["with", "assert"]) && !self.token.is_on_a_new_line {
            self.advance();
            parts.push((Role::Value, self.primary()?));
        }
        let id = self.node(kind, start, parts);
        self.ended(id)
    }

    fn export(&mut self, start: usize, mut parts: Vec<Part>) -> Option<Id> {
        parts.push(self.word(Role::Modifier));
        if self.is("default") {
            parts.push(self.word(Role::Modifier));
            if self.begins_a_declaration() || self.is("@") {
                parts.extend(self.decorators()?);
                return self.declaration(start, parts);
            }
            parts.push((Role::Value, self.assignment()?));
            let id = self.node(Kind::ExportValue, start, parts);
            return self.ended(id);
        }
        if self.eat("=") {
            parts.push((Role::Value, self.expression()?));
            let id = self.node(Kind::ExportValue, start, parts);
            return self.ended(id);
        }
        if self.is("import") {
            return self.import(start, parts);
        }
        if self.is("@") {
            parts.extend(self.decorators()?);
        }
        if self.begins_a_declaration() {
            return self.declaration(start, parts);
        }
        if self.eat("as") {
            // `export as namespace React;`
            self.expect("namespace")?;
            parts.push(self.word(Role::Key));
            let id = self.node(Kind::Export, start, parts);
            return self.ended(id);
        }
        if self.is("type") {
            parts.push(self.word(Role::Modifier));
        }
        if self.is("*") {
            parts.push(self.word(Role::Operator));
            if self.eat("as") {
                parts.push(self.word(Role::Key));
            }
            self.expect("from")?;
            return self.source(Kind::Export, start, parts);
        }
        self.expect("{")?;
        let names = self.list("}", Self::exported)?;
        let values: Vec<Id> = names.iter().map(|(_, name)| *name).collect();
        parts.extend(names);
        if !self.eat("from") {
            let id = self.node(Kind::Export, start, parts);
            return self.ended(id);
        }
        // The names are the ones of the other module.
        for name in values {
            self.names_nothing(name);
        }
        self.source(Kind::Export, start, parts)
    }

    fn exported(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = Vec::new();
        self.word_type(&mut parts);
        let is_a_name = self.is_a_name() && !is_reserved(self.word_here());
        let value = match is_a_name {
            true => self.leaf(Kind::Name),
            false => self.leaf(Kind::Word),
        };
        parts.push((Role::Value, value));
        if self.eat("as") {
            parts.push(self.word(Role::Name));
        }
        Some((Role::Item, self.node(Kind::Exported, start, parts)))
    }

    // The names and the patterns.

    /// A name that is declared here.
    pub fn binding(&mut self, role: Role) -> Option<Part> {
        let is_one = self.is_a_name() && !is_reserved(self.word_here());
        is_one.then(|| (role, self.leaf(Kind::Binding)))
    }

    /// What a declaration gives names to: a name, `{ a, b: c = 1 }`, `[a, ...b]`.
    pub fn pattern(&mut self) -> Option<Id> {
        self.deeper(|parser| {
            let start = parser.start();
            if parser.eat("[") {
                let parts = parser.elements_of_a_pattern()?;
                return Some(parser.node(Kind::ArrayPattern, start, parts));
            }
            if parser.eat("{") {
                let parts = parser.list("}", Self::property_of_a_pattern)?;
                return Some(parser.node(Kind::ObjectPattern, start, parts));
            }
            parser.binding(Role::Name).map(|(_, id)| id)
        })
    }

    fn elements_of_a_pattern(&mut self) -> Option<Vec<Part>> {
        self.apart(|parser| {
            let mut parts = Vec::new();
            loop {
                // `[, a]`.
                while parser.eat(",") {}
                if parser.eat("]") {
                    return Some(parts);
                }
                let start = parser.start();
                let mut part = parser.rest_of_it();
                part.push((Role::Name, parser.pattern()?));
                parser.value_of_it(&mut part)?;
                let part = parser.node(Kind::PatternPart, start, part);
                parts.push((Role::Item, part));
                if !parser.is_one_of(&[",", "]"]) {
                    return None;
                }
            }
        })
    }

    fn property_of_a_pattern(&mut self) -> Option<Part> {
        let start = self.start();
        let mut parts = self.rest_of_it();
        if self.is_a_name() && !self.is_after(&[":"]) {
            parts.push(self.binding(Role::Name)?);
        } else {
            parts.push((Role::Key, self.member_name()?));
            self.expect(":")?;
            parts.push((Role::Name, self.pattern()?));
        }
        self.value_of_it(&mut parts)?;
        Some((Role::Item, self.node(Kind::PatternPart, start, parts)))
    }

    /// `...` before a name.
    pub fn rest_of_it(&mut self) -> Vec<Part> {
        match self.is("...") {
            true => vec![self.word(Role::Operator)],
            false => Vec::new(),
        }
    }
}
