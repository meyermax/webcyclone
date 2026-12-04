//! What only needs the parser of oxc (0.161.0): the imports of a file, the errors of the parser with
//! their places, and the check that refuses what is more than types that can be erased.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    AccessorProperty, Decorator, FormalParameter, Statement, TSEnumDeclaration, TSExportAssignment,
    TSImportEqualsDeclaration, TSNamespaceDeclaration, TSNamespaceDeclarationBody, TSTypeAssertion,
};
use oxc_ast_visit::{Visit, walk};
use oxc_diagnostics::OxcDiagnostic;
use oxc_parser::Parser;
use oxc_span::{SourceType, Span};

use crate::problem::Problem;

/// An `import` or `export … from` of a file, with the place of its specifier.
#[derive(Clone, Debug)]
pub struct Import {
    pub specifier: String,
    /// Byte offset of the specifier with its quotes.
    pub start: u32,
    /// `import type`: erased, nothing is loaded.
    pub type_only: bool,
}

/// What is more than erasable types, each with its place.
pub fn refuse_not_erasable(path: &str, source: &str, program: &oxc_ast::ast::Program<'_>) -> Vec<Problem> {
    let mut check = Erasable::default();
    check.visit_program(program);
    check
        .found
        .into_iter()
        .map(|(span, what, fix)| Problem::at(path, source, "plugin.unsupported-syntax", span.start, what, fix))
        .collect()
}

/// Only parse: what a reload costs before it transforms, and the imports of the file.
pub fn imports(path: &str, source: &str) -> Result<Vec<Import>, Vec<Problem>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(problems(path, source, "typescript.syntax", parsed.diagnostics.into_vec()));
    }
    let mut imports = Vec::new();
    for (specifier, requests) in &parsed.module_record.requested_modules {
        for request in requests {
            imports.push(Import {
                specifier: specifier.to_string(),
                start: request.span.start,
                type_only: request.is_type,
            });
        }
    }
    for dynamic in &parsed.module_record.dynamic_imports {
        let text = &source[dynamic.module_request.start as usize..dynamic.module_request.end as usize];
        let literal = text.trim();
        let specifier = if (literal.starts_with('"') && literal.ends_with('"'))
            || (literal.starts_with('\'') && literal.ends_with('\''))
        {
            literal[1..literal.len() - 1].to_owned()
        } else {
            // Not a literal: the engine resolves it at run time by the same rules.
            continue;
        };
        imports.push(Import {
            specifier,
            start: dynamic.module_request.start,
            type_only: false,
        });
    }
    imports.sort_by_key(|import| import.start);
    Ok(imports)
}

pub fn problems(path: &str, source: &str, code: &'static str, diagnostics: Vec<OxcDiagnostic>) -> Vec<Problem> {
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let offset = diagnostic
                .labels
                .iter()
                .find(|label| label.primary())
                .or_else(|| diagnostic.labels.first())
                .map_or(0, |label| label.offset());
            let mut message = diagnostic.message.to_string();
            if let Some(label) = diagnostic.labels.first().and_then(|label| label.label()) {
                message = format!("{message}: {label}");
            }
            let fix = diagnostic.help.as_deref().unwrap_or("").to_owned();
            Problem::at(path, source, code, offset, message, fix)
        })
        .collect()
}

/// What TypeScript's `erasableSyntaxOnly` refuses, and decorators, which QuickJS does not parse.
#[derive(Default)]
struct Erasable {
    found: Vec<(Span, String, String)>,
}

impl Erasable {
    fn refuse(&mut self, span: Span, what: &str, fix: &str) {
        self.found.push((span, what.to_owned(), fix.to_owned()));
    }
}

impl<'a> Visit<'a> for Erasable {
    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        if !it.declare {
            self.refuse(
                it.span,
                "an enum is code, not only a type, and plugins may only use types that can be erased",
                "use a union of string literals and an object with `as const`",
            );
        }
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        if !it.declare && namespace_has_values(&it.body) {
            self.refuse(
                it.span,
                "a namespace with values is code, not only a type",
                "use a module: a file of its own with `export`",
            );
        }
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        if it.accessibility.is_some() || it.readonly || it.r#override {
            self.refuse(
                it.span,
                "a parameter property assigns a field, which is code, not only a type",
                "declare the field in the class and assign it in the constructor",
            );
        }
        walk::walk_formal_parameter(self, it);
    }

    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        if !it.import_kind.is_type() {
            self.refuse(it.span, "`import x = …` is not a module import", "use `import … from`");
        }
    }

    fn visit_ts_export_assignment(&mut self, it: &TSExportAssignment<'a>) {
        self.refuse(it.span, "`export =` is not a module export", "use `export default` or `export const`");
    }

    fn visit_ts_type_assertion(&mut self, it: &TSTypeAssertion<'a>) {
        self.refuse(it.span, "the assertion `<T>x`", "write `x as T`");
        walk::walk_ts_type_assertion(self, it);
    }

    fn visit_accessor_property(&mut self, it: &AccessorProperty<'a>) {
        self.refuse(
            it.span,
            "an auto-accessor (`accessor x`): the engine of plugins does not run them",
            "write a private field with a getter and a setter",
        );
        walk::walk_accessor_property(self, it);
    }

    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        self.refuse(
            it.span,
            "a decorator: the engine of plugins does not run them",
            "call the function on the class or the method yourself",
        );
    }
}

pub fn namespace_has_values(body: &TSNamespaceDeclarationBody<'_>) -> bool {
    match body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
            !inner.declare && namespace_has_values(&inner.body)
        }
        TSNamespaceDeclarationBody::TSModuleBlock(block) => block.body.iter().any(statement_has_value),
    }
}

fn statement_has_value(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::TSInterfaceDeclaration(_) | Statement::TSTypeAliasDeclaration(_) => false,
        Statement::TSNamespaceDeclaration(inner) => !inner.declare && namespace_has_values(&inner.body),
        Statement::ExportDeclaration(export) => match &export.declaration {
            oxc_ast::ast::Declaration::TSInterfaceDeclaration(_)
            | oxc_ast::ast::Declaration::TSTypeAliasDeclaration(_) => false,
            oxc_ast::ast::Declaration::TSNamespaceDeclaration(inner) => {
                !inner.declare && namespace_has_values(&inner.body)
            }
            other => !other.declare(),
        },
        Statement::ExportNamedDeclaration(_) => false,
        _ => true,
    }
}
