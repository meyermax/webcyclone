//! Path (a) on T1: the parser of oxc and our own eraser. Types become spaces, so every line and every
//! UTF-16 column of the JavaScript is the one of the TypeScript, and no map is needed. The idea is the
//! one of `ts-blank-space` and of `swc_ts_fast_strip` in `strip-only` mode; this is a prototype to
//! measure it and to see how much code it is, not a finished eraser.
//!
//! - A declaration that is only a type (interface, type alias, `declare …`, overload, `import type`,
//!   `export type`) becomes spaces with a `;` in front: a line after it that starts with `(` or `[`
//!   does not join the line before it.
//! - A class member that is only a type (index signature, `declare` field, abstract member, overload)
//!   becomes `;` and spaces, which a class body allows.
//! - When the return type of an arrow function spans lines, its `)` moves to the end of the type:
//!   a line break between `)` and `=>` is a syntax error.
//! - What is more than a type is refused before (`t1::Erasable`).

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionExpression, Class, ClassElement, Declaration, ExportDefaultDeclarationKind,
    FormalParameter, ImportDeclarationSpecifier, MethodDefinitionType, Program,
    PropertyDefinitionType, Statement, TSAsExpression, TSNonNullExpression, TSSatisfiesExpression,
    TSThisParameter, TSTypeAnnotation, TSTypeParameterDeclaration, TSTypeParameterInstantiation,
    VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::{check as t1, problem::Problem};

/// TypeScript to JavaScript with the same lines and UTF-16 columns.
pub fn strip(path: &str, source: &str) -> Result<String, Vec<Problem>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(t1::problems(path, source, "typescript.syntax", parsed.diagnostics.into_vec()));
    }
    let refused = t1::refuse_not_erasable(path, source, &parsed.program);
    if !refused.is_empty() {
        return Err(refused);
    }
    let mut eraser = Eraser {
        source,
        edits: Vec::new(),
    };
    eraser.visit_program(&parsed.program);
    Ok(apply(source, eraser.edits))
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    /// Spaces, line breaks kept; with `;` in place of the first character.
    Blank { span: Span, semicolon: bool },
    /// One character written over a blank: the `)` of an arrow function.
    Put { at: u32, c: char },
}

struct Eraser<'s> {
    source: &'s str,
    edits: Vec<Edit>,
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
        self.edits.push(Edit::Blank { span, semicolon: true });
    }

    /// The span of `word` that comes first in `[from, to)`, as a whole word.
    fn word(&self, from: u32, to: u32, word: &str) -> Option<Span> {
        let text = &self.source[from as usize..to as usize];
        let mut start = 0;
        while let Some(found) = text[start..].find(word) {
            let at = start + found;
            let before = text[..at].chars().next_back();
            let after = text[at + word.len()..].chars().next();
            let is_ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
            if !is_ident(before) && !is_ident(after) {
                return Some(Span::new(from + at as u32, from + (at + word.len()) as u32));
            }
            start = at + word.len();
        }
        None
    }

    /// The first `c` at or after `from` that only white space separates from it.
    fn next_char(&self, from: u32, c: char) -> Option<u32> {
        let rest = &self.source[from as usize..];
        let skipped = rest.len() - rest.trim_start().len();
        rest[skipped..].starts_with(c).then(|| from + skipped as u32)
    }

    /// `?` or `!` after the name of a member, past the `]` of a computed name.
    fn after_key(&self, from: u32, c: char) -> Option<u32> {
        let rest = &self.source[from as usize..];
        let skipped = rest.len() - rest.trim_start_matches(|x: char| x.is_whitespace() || x == ']').len();
        rest[skipped..].starts_with(c).then(|| from + skipped as u32)
    }

    /// Modifiers that are only types between the start of a member and its name.
    fn modifiers(&mut self, from: u32, to: u32) {
        for word in ["public", "private", "protected", "readonly", "override", "declare", "abstract"] {
            if let Some(span) = self.word(from, to, word) {
                self.blank(span.start, span.end);
            }
        }
    }
}

fn is_type_only(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::TSInterfaceDeclaration(_)
        | Statement::TSTypeAliasDeclaration(_)
        | Statement::TSGlobalDeclaration(_)
        | Statement::TSExternalModuleDeclaration(_) => true,
        Statement::TSNamespaceDeclaration(namespace) => namespace.declare || !t1::namespace_has_values(&namespace.body),
        Statement::TSEnumDeclaration(declaration) => declaration.declare,
        Statement::VariableDeclaration(declaration) => declaration.declare,
        Statement::FunctionDeclaration(function) => function.declare || function.body.is_none(),
        Statement::ClassDeclaration(class) => class.declare,
        Statement::ImportDeclaration(import) => import.import_kind.is_type(),
        Statement::ExportNamedDeclaration(export) => export.export_kind.is_type(),
        Statement::ExportAllDeclaration(export) => export.export_kind.is_type(),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSInterfaceDeclaration(_)
            | Declaration::TSTypeAliasDeclaration(_)
            | Declaration::TSGlobalDeclaration(_)
            | Declaration::TSExternalModuleDeclaration(_) => true,
            Declaration::TSNamespaceDeclaration(namespace) => {
                namespace.declare || !t1::namespace_has_values(&namespace.body)
            }
            Declaration::FunctionDeclaration(function) => function.declare || function.body.is_none(),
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
                        let end = self.next_char(specifier.span.end, ',').map_or(specifier.span.end, |at| at + 1);
                        self.blank(specifier.span.start, end);
                    }
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        let end = self.next_char(specifier.span.end, ',').map_or(specifier.span.end, |at| at + 1);
                        self.blank(specifier.span.start, end);
                    }
                }
            }
            _ => walk::walk_statement(self, it),
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if it.r#abstract
            && let Some(span) = self.word(it.span.start, it.body.span.start, "abstract")
        {
            self.blank(span.start, span.end);
        }
        if let (Some(first), Some(last)) = (it.implements.first(), it.implements.last())
            && let Some(keyword) = self.word(it.span.start, first.span.start, "implements")
        {
            self.blank(keyword.start, last.span.end);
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
                if property.declare || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition {
                    self.statement(property.span);
                    return;
                }
                let key = property.key.span();
                self.modifiers(property.span.start, key.start);
                if (property.optional || property.definite)
                    && let Some(at) = self.after_key(key.end, if property.optional { '?' } else { '!' })
                {
                    self.blank(at, at + 1);
                }
                walk::walk_property_definition(self, property);
            }
            ClassElement::MethodDefinition(method) => {
                if method.r#type == MethodDefinitionType::TSAbstractMethodDefinition || method.value.body.is_none() {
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
        let end = self.next_char(it.span.end, ',').map_or(it.span.end, |at| at + 1);
        self.blank(it.span.start, end);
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
            let annotation = &self.source[return_type.span.start as usize..return_type.span.end as usize];
            if annotation.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
                let before = &self.source[..return_type.span.start as usize];
                if let Some(paren) = before.rfind(')') {
                    self.blank(paren as u32, paren as u32 + 1);
                    let last = self.source[..return_type.span.end as usize]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(at, _)| at as u32);
                    self.edits.push(Edit::Put { at: last, c: ')' });
                }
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

    fn visit_ts_as_expression(&mut self, it: &TSAsExpression<'a>) {
        self.blank(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_ts_satisfies_expression(&mut self, it: &TSSatisfiesExpression<'a>) {
        self.blank(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_ts_non_null_expression(&mut self, it: &TSNonNullExpression<'a>) {
        self.blank(it.expression.span().end, it.span.end);
        self.visit_expression(&it.expression);
    }

    fn visit_program(&mut self, it: &Program<'a>) {
        walk::walk_program(self, it);
    }
}

fn apply(source: &str, mut edits: Vec<Edit>) -> String {
    let mut blank = vec![false; source.len()];
    let mut semicolon = Vec::new();
    let mut put = Vec::new();
    edits.sort_by_key(|edit| match edit {
        Edit::Blank { span, .. } => span.start,
        Edit::Put { at, .. } => *at,
    });
    for edit in edits {
        match edit {
            Edit::Blank { span, semicolon: lead } => {
                if lead && !blank[span.start as usize] {
                    semicolon.push(span.start as usize);
                }
                blank[span.start as usize..span.end as usize].fill(true);
            }
            Edit::Put { at, c } => put.push((at as usize, c)),
        }
    }
    let mut out = String::with_capacity(source.len());
    for (index, c) in source.char_indices() {
        if !blank[index] {
            out.push(c);
            continue;
        }
        if let Some(&(_, put)) = put.iter().find(|(at, _)| *at == index) {
            out.push(put);
            continue;
        }
        if semicolon.binary_search(&index).is_ok() {
            out.push(';');
            continue;
        }
        match c {
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => out.push(c),
            _ => (0..c.len_utf16()).for_each(|_| out.push(' ')),
        }
    }
    out
}
