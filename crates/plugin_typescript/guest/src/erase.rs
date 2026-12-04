//! Types become blanks, so every line and every UTF-16 column of the JavaScript is the one of the
//! TypeScript and no source map is needed. The idea of `ts-blank-space` and of `swc_ts_fast_strip` in
//! `strip-only` mode; the code grew from the probe of step 1 (`prototype/stage4/typescript/probe`).
//!
//! - A declaration that is only a type (`interface`, `type`, `declare …`, an overload, `import type`,
//!   `export type`) becomes blanks with a `;` in place of its first character: a next line that starts
//!   with `(` or `[` does not join the line before it.
//! - A class member that is only a type (an index signature, a `declare` field, an abstract member, an
//!   overload) becomes `;` and blanks, which a class body allows.
//! - When the return type of an arrow function spans lines, its `)` moves to the end of the type: a line
//!   break between `)` and `=>` is a syntax error.
//! - `x as T`, `x satisfies T` and `f<T>` that TypeScript ended by inserting a semicolon before `(`, `[` or
//!   `` ` `` on the next line get that `;`: blanks alone would join the lines into a call or an index.
//! - A character that is replaced keeps its UTF-16 length: a blank per code unit.
//! - What is more than a type is refused before ([`crate::check`]).

use oxc_ast::ast::{
    ArrowFunctionExpression, Class, ClassElement, Declaration, ExportDefaultDeclarationKind,
    FormalParameter, ImportDeclarationSpecifier, MethodDefinitionType, Program,
    PropertyDefinitionType, Statement, TSAsExpression, TSInstantiationExpression,
    TSNonNullExpression, TSSatisfiesExpression, TSThisParameter, TSTypeAnnotation,
    TSTypeParameterDeclaration, TSTypeParameterInstantiation, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};

use crate::check;

/// The JavaScript of a parsed program that [`check::refuse_not_erasable`] accepted.
pub fn erase(source: &str, program: &Program<'_>) -> String {
    let mut eraser = Eraser {
        source,
        edits: Vec::new(),
    };
    eraser.visit_program(program);
    apply(source, eraser.edits)
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    /// Blanks, line breaks kept; with `;` in place of the first character.
    Blank { span: Span, semicolon: bool },
    /// One character written over a blank: the `)` of an arrow function.
    Put { at: u32, c: char },
}

struct Eraser<'s> {
    source: &'s str,
    edits: Vec<Edit>,
}

fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_identifier(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '\u{200C}' | '\u{200D}')
}

impl Eraser<'_> {
    fn blank(&mut self, start: u32, end: u32) {
        if start < end {
            self.edits.push(Edit::Blank {
                span: Span::new(start, end),
                semicolon: false,
            });
        }
    }

    fn statement(&mut self, span: Span) {
        if span.start < span.end {
            self.edits.push(Edit::Blank {
                span,
                semicolon: true,
            });
        }
    }

    /// The offset of the first character at or after `from` that is neither white space nor a comment.
    fn skip_trivia(&self, from: u32) -> u32 {
        let text = &self.source[from as usize..];
        let mut chars = text.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            if c.is_whitespace() || c == '\u{FEFF}' {
                continue;
            }
            if c == '/' {
                match chars.peek() {
                    Some((_, '/')) => {
                        for (_, c) in chars.by_ref() {
                            if is_line_break(c) {
                                break;
                            }
                        }
                        continue;
                    }
                    Some((_, '*')) => {
                        chars.next();
                        let mut star = false;
                        for (_, c) in chars.by_ref() {
                            if star && c == '/' {
                                break;
                            }
                            star = c == '*';
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            return from + at as u32;
        }
        self.source.len() as u32
    }

    /// The first `c` at or after `from` that only white space and comments separate from it.
    fn next_char(&self, from: u32, c: char) -> Option<u32> {
        let at = self.skip_trivia(from);
        self.source[at as usize..].starts_with(c).then_some(at)
    }

    /// `?` or `!` after the name of a member, past the `]` of a computed name.
    fn after_key(&self, from: u32, c: char) -> Option<u32> {
        let mut at = self.skip_trivia(from);
        if self.source[at as usize..].starts_with(']') {
            at = self.skip_trivia(at + 1);
        }
        self.source[at as usize..].starts_with(c).then_some(at)
    }

    /// The first `word` in `[from, to)` that is a whole word outside of comments.
    fn word(&self, from: u32, to: u32, word: &str) -> Option<Span> {
        let mut at = from;
        while at < to {
            at = self.skip_trivia(at);
            if at >= to {
                return None;
            }
            let rest = &self.source[at as usize..to as usize];
            let length = rest.find(|c: char| !is_identifier(c)).unwrap_or(rest.len());
            if length == 0 {
                at += rest.chars().next().map_or(1, char::len_utf8) as u32;
                continue;
            }
            if &rest[..length] == word {
                return Some(Span::new(at, at + length as u32));
            }
            at += length as u32;
        }
        None
    }

    /// Modifiers that are only types between the start of a member and its name.
    fn modifiers(&mut self, from: u32, to: u32) {
        for word in [
            "public",
            "private",
            "protected",
            "readonly",
            "override",
            "declare",
            "abstract",
        ] {
            if let Some(span) = self.word(from, to, word) {
                self.blank(span.start, span.end);
            }
        }
    }

    /// The blanks after an expression that TypeScript ended with an inserted semicolon: `(`, `[` and
    /// `` ` `` cannot continue `x as T` or `f<T>`, but they continue `x` once the type is gone.
    fn blank_after_expression(&mut self, start: u32, end: u32) {
        let next = self.skip_trivia(end);
        let ended = self.source[next as usize..].starts_with(['(', '[', '`']);
        if start < end {
            self.edits.push(Edit::Blank {
                span: Span::new(start, end),
                semicolon: ended,
            });
        }
    }
}

fn is_type_only(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::TSInterfaceDeclaration(_)
        | Statement::TSTypeAliasDeclaration(_)
        | Statement::TSGlobalDeclaration(_)
        | Statement::TSExternalModuleDeclaration(_)
        | Statement::TSNamespaceExportDeclaration(_) => true,
        Statement::TSNamespaceDeclaration(namespace) => {
            namespace.declare || !check::namespace_has_values(&namespace.body)
        }
        Statement::TSEnumDeclaration(declaration) => declaration.declare,
        Statement::TSImportEqualsDeclaration(declaration) => declaration.import_kind.is_type(),
        Statement::VariableDeclaration(declaration) => declaration.declare,
        Statement::FunctionDeclaration(function) => function.declare || function.body.is_none(),
        Statement::ClassDeclaration(class) => class.declare,
        Statement::ImportDeclaration(import) => import.import_kind.is_type(),
        Statement::ExportNamedDeclaration(export) => export.export_kind.is_type(),
        Statement::ExportFromDeclaration(export) => export.export_kind.is_type(),
        Statement::ExportAllDeclaration(export) => export.export_kind.is_type(),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSInterfaceDeclaration(_)
            | Declaration::TSTypeAliasDeclaration(_)
            | Declaration::TSGlobalDeclaration(_)
            | Declaration::TSExternalModuleDeclaration(_) => true,
            Declaration::TSNamespaceDeclaration(namespace) => {
                namespace.declare || !check::namespace_has_values(&namespace.body)
            }
            Declaration::TSImportEqualsDeclaration(declaration) => {
                declaration.import_kind.is_type()
            }
            Declaration::FunctionDeclaration(function) => {
                function.declare || function.body.is_none()
            }
            other => other.declare(),
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => true,
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => function.body.is_none(),
            _ => false,
        },
        _ => false,
    }
}

impl Eraser<'_> {
    /// A specifier `type X` of a list, with the comma after it.
    fn type_specifier(&mut self, span: Span) {
        let end = self.next_char(span.end, ',').map_or(span.end, |at| at + 1);
        self.blank(span.start, end);
    }
}

impl<'a> Visit<'a> for Eraser<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if is_type_only(it) {
            self.statement(it.span());
            return;
        }
        match it {
            Statement::ImportDeclaration(import) => {
                for specifier in import.specifiers.iter().flatten() {
                    if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier
                        && specifier.import_kind.is_type()
                    {
                        self.type_specifier(specifier.span);
                    }
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        self.type_specifier(specifier.span);
                    }
                }
            }
            Statement::ExportFromDeclaration(export) => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        self.type_specifier(specifier.span);
                    }
                }
            }
            _ => walk::walk_statement(self, it),
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if it.r#abstract {
            let end = it
                .id
                .as_ref()
                .map_or(it.body.span.start, |id| id.span.start);
            if let Some(span) = self.word(it.span.start, end, "abstract") {
                self.blank(span.start, span.end);
            }
        }
        if let (Some(first), Some(last)) = (it.implements.first(), it.implements.last()) {
            // `implements` comes after the name, the type parameters and `extends`.
            let mut from = it.id.as_ref().map_or(it.span.start, |id| id.span.end);
            if let Some(parameters) = &it.type_parameters {
                from = from.max(parameters.span.end);
            }
            if let Some(heritage) = &it.heritage {
                from = from.max(heritage.expression.span().end);
                if let Some(arguments) = &heritage.type_arguments {
                    from = from.max(arguments.span.end);
                }
            }
            if let Some(keyword) = self.word(from, first.span.start, "implements") {
                self.blank(keyword.start, last.span.end);
            }
        }
        if let Some(parameters) = &it.type_parameters {
            self.visit_ts_type_parameter_declaration(parameters);
        }
        if let Some(heritage) = &it.heritage {
            self.visit_expression(&heritage.expression);
            if let Some(arguments) = &heritage.type_arguments {
                self.visit_ts_type_parameter_instantiation(arguments);
            }
        }
        for element in &it.body.body {
            self.visit_class_element(element);
        }
    }

    fn visit_class_element(&mut self, it: &ClassElement<'a>) {
        match it {
            ClassElement::TSIndexSignature(signature) => self.statement(signature.span),
            ClassElement::PropertyDefinition(property) => {
                if property.declare
                    || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
                {
                    self.statement(property.span);
                    return;
                }
                let key = property.key.span();
                self.modifiers(property.span.start, key.start);
                if (property.optional || property.definite)
                    && let Some(at) =
                        self.after_key(key.end, if property.optional { '?' } else { '!' })
                {
                    self.blank(at, at + 1);
                }
                walk::walk_property_definition(self, property);
            }
            ClassElement::MethodDefinition(method) => {
                if method.r#type == MethodDefinitionType::TSAbstractMethodDefinition
                    || method.value.body.is_none()
                {
                    self.statement(method.span);
                    return;
                }
                let key = method.key.span();
                self.modifiers(method.span.start, key.start);
                if method.optional
                    && let Some(at) = self.after_key(key.end, '?')
                {
                    self.blank(at, at + 1);
                }
                walk::walk_method_definition(self, method);
            }
            other => walk::walk_class_element(self, other),
        }
    }

    fn visit_ts_this_parameter(&mut self, it: &TSThisParameter<'a>) {
        self.type_specifier(it.span);
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        if it.optional
            && let Some(at) = self.next_char(it.pattern.span().end, '?')
        {
            self.blank(at, at + 1);
        }
        walk::walk_formal_parameter(self, it);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if let Some(return_type) = &it.return_type {
            let annotation =
                &self.source[return_type.span.start as usize..return_type.span.end as usize];
            let paren = it.params.span.end.checked_sub(1);
            if annotation.contains(is_line_break)
                && let Some(paren) =
                    paren.filter(|at| self.source.as_bytes().get(*at as usize) == Some(&b')'))
            {
                self.blank(paren, paren + 1);
                let last = annotation
                    .char_indices()
                    .next_back()
                    .map_or(0, |(at, _)| at as u32);
                self.edits.push(Edit::Put {
                    at: return_type.span.start + last,
                    c: ')',
                });
            }
        }
        walk::walk_arrow_function_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if it.definite
            && let Some(at) = self.next_char(it.id.span().end, '!')
        {
            self.blank(at, at + 1);
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_ts_type_annotation(&mut self, it: &TSTypeAnnotation<'a>) {
        self.blank(it.span.start, it.span.end);
    }

    fn visit_ts_type_parameter_declaration(&mut self, it: &TSTypeParameterDeclaration<'a>) {
        self.blank(it.span.start, it.span.end);
    }

    fn visit_ts_type_parameter_instantiation(&mut self, it: &TSTypeParameterInstantiation<'a>) {
        self.blank(it.span.start, it.span.end);
    }

    fn visit_ts_instantiation_expression(&mut self, it: &TSInstantiationExpression<'a>) {
        self.blank_after_expression(it.type_arguments.span.start, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_ts_as_expression(&mut self, it: &TSAsExpression<'a>) {
        self.blank_after_expression(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_ts_satisfies_expression(&mut self, it: &TSSatisfiesExpression<'a>) {
        self.blank_after_expression(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_ts_non_null_expression(&mut self, it: &TSNonNullExpression<'a>) {
        self.blank(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }
}

/// The source with the edits, in one pass: an edit costs no more than its characters.
fn apply(source: &str, mut edits: Vec<Edit>) -> String {
    let mut blank = vec![false; source.len()];
    let mut semicolons = Vec::new();
    let mut puts = Vec::new();
    edits.sort_by_key(|edit| match edit {
        Edit::Blank { span, .. } => (span.start, 0),
        Edit::Put { at, .. } => (*at, 1),
    });
    for edit in edits {
        match edit {
            Edit::Blank { span, semicolon } => {
                let (start, end) = (span.start as usize, (span.end as usize).min(source.len()));
                if start >= end {
                    continue;
                }
                // A `;` inside of a blank that is already there would add a statement where none was.
                if semicolon && !blank[start] {
                    semicolons.push(start);
                }
                blank[start..end].fill(true);
            }
            Edit::Put { at, c } => puts.push((at as usize, c)),
        }
    }
    let mut semicolons = semicolons.into_iter().peekable();
    let mut puts = puts.into_iter().peekable();
    let mut out = String::with_capacity(source.len());
    for (index, c) in source.char_indices() {
        while semicolons.next_if(|at| *at < index).is_some() {}
        while puts.next_if(|(at, _)| *at < index).is_some() {}
        if !blank[index] {
            out.push(c);
            continue;
        }
        if is_line_break(c) {
            out.push(c);
            continue;
        }
        let written = if let Some((_, put)) = puts.next_if(|(at, _)| *at == index) {
            Some(put)
        } else if semicolons.next_if(|at| *at == index).is_some() {
            Some(';')
        } else {
            None
        };
        let blanks = match written {
            Some(written) => {
                out.push(written);
                c.len_utf16() - 1
            }
            None => c.len_utf16(),
        };
        out.extend(std::iter::repeat_n(' ', blanks));
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::convert::convert_text;

    fn javascript(source: &str) -> String {
        convert_text(source).expect("converted").javascript
    }

    #[test]
    fn pl1_a_multiline_return_type_of_an_arrow_moves_its_paren() {
        assert_eq!(
            javascript("const f = (a: number):\n  number => a;"),
            "const f = (a          \n       ) => a;"
        );
    }

    #[test]
    fn pl1_an_assertion_that_typescript_ended_keeps_its_end() {
        assert_eq!(
            javascript("const a = b as any\n[1].forEach(f)"),
            "const a = b;      \n[1].forEach(f)"
        );
        assert_eq!(
            javascript("const a = b as any\n+ 1"),
            "const a = b       \n+ 1"
        );
        assert_eq!(
            javascript("const g = f<string>\n[1].map(h)"),
            "const g = f;       \n[1].map(h)"
        );
    }

    #[test]
    fn pl1_a_replaced_character_keeps_its_utf16_length() {
        // `𝒳` takes two code units: the `)` that replaces it is followed by a blank.
        assert_eq!(
            javascript("const f = (a):\n  𝒳 => a;"),
            "const f = (a  \n  )  => a;"
        );
        // A blanked `🌍` takes two blanks, a blanked `ё` one.
        assert_eq!(javascript("let a: \"🌍ё\" = 1;"), "let a        = 1;");
    }
}
