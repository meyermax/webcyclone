//! What is more than types that can be erased: TypeScript refuses it with `erasableSyntaxOnly`, and the
//! decorators and `accessor`, which TypeScript passes but QuickJS does not run (docs/decisions/0072).
//! Each one is a problem with its place, what was expected and what to write instead.

use oxc_ast::ast::{
    AccessorProperty, Declaration, Decorator, FormalParameter, Program, Statement,
    TSEnumDeclaration, TSExportAssignment, TSImportEqualsDeclaration, TSNamespaceDeclaration,
    TSNamespaceDeclarationBody, TSTypeAssertion,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;

use crate::convert::Problem;

pub const CODE: &str = "plugin.unsupported-syntax";

/// Every construct of the program that cannot be erased, in the order of the source.
pub fn refuse_not_erasable(program: &Program<'_>) -> Vec<Problem> {
    let mut check = Erasable::default();
    check.visit_program(program);
    check
        .found
        .sort_by_key(|problem| (problem.start, problem.end));
    check.found
}

#[derive(Default)]
struct Erasable {
    found: Vec<Problem>,
}

impl Erasable {
    fn refuse(&mut self, span: Span, message: &str, expected: &str, fix: &str) {
        self.found.push(Problem {
            code: CODE,
            start: span.start,
            end: span.end,
            message: message.to_owned(),
            expected: expected.to_owned(),
            fix: fix.to_owned(),
        });
    }
}

impl<'a> Visit<'a> for Erasable {
    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        if !it.declare {
            self.refuse(
                it.span,
                "an enum is code, not only a type, and a plugin may only use types that can be erased",
                "TypeScript whose types can be erased (`erasableSyntaxOnly`)",
                "use a union of string literals and an object with `as const`",
            );
        }
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        if !it.declare && namespace_has_values(&it.body) {
            self.refuse(
                it.span,
                "a namespace with values is code, not only a type",
                "TypeScript whose types can be erased (`erasableSyntaxOnly`)",
                "use a module: a file of its own with `export`",
            );
            // The inner ones are the same refusal.
            return;
        }
        walk::walk_ts_namespace_declaration(self, it);
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        if it.accessibility.is_some() || it.readonly || it.r#override {
            self.refuse(
                it.span,
                "a parameter property assigns a field, which is code, not only a type",
                "TypeScript whose types can be erased (`erasableSyntaxOnly`)",
                "declare the field in the class and assign it in the constructor",
            );
        }
        walk::walk_formal_parameter(self, it);
    }

    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        if !it.import_kind.is_type() {
            self.refuse(
                it.span,
                "`import x = …` is not an import of a module",
                "an ES module import",
                "write `import x from \"./file.ts\"` or `import * as x from \"./file.ts\"`",
            );
        }
    }

    fn visit_ts_export_assignment(&mut self, it: &TSExportAssignment<'a>) {
        self.refuse(
            it.span,
            "`export =` is not an export of a module",
            "an ES module export",
            "write `export default …` or `export const …`",
        );
        walk::walk_ts_export_assignment(self, it);
    }

    fn visit_ts_type_assertion(&mut self, it: &TSTypeAssertion<'a>) {
        self.refuse(
            it.span,
            "the type assertion `<T>x` cannot be erased",
            "TypeScript whose types can be erased (`erasableSyntaxOnly`)",
            "write `x as T`",
        );
        walk::walk_ts_type_assertion(self, it);
    }

    fn visit_accessor_property(&mut self, it: &AccessorProperty<'a>) {
        self.refuse(
            it.span,
            "an auto-accessor (`accessor x`): the engine of plugins does not run it",
            "a field, a getter or a setter",
            "write a private field `#x` with a getter and a setter",
        );
        walk::walk_accessor_property(self, it);
    }

    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        self.refuse(
            it.span,
            "a decorator: the engine of plugins does not run it",
            "a class or a member without decorators",
            "call the function on the class or on the method yourself",
        );
        walk::walk_decorator(self, it);
    }
}

/// Whether a namespace declares anything that exists when the code runs.
pub fn namespace_has_values(body: &TSNamespaceDeclarationBody<'_>) -> bool {
    match body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
            !inner.declare && namespace_has_values(&inner.body)
        }
        TSNamespaceDeclarationBody::TSModuleBlock(block) => {
            block.body.iter().any(statement_has_value)
        }
    }
}

fn statement_has_value(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::TSInterfaceDeclaration(_) | Statement::TSTypeAliasDeclaration(_) => false,
        Statement::TSNamespaceDeclaration(inner) => {
            !inner.declare && namespace_has_values(&inner.body)
        }
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSInterfaceDeclaration(_) | Declaration::TSTypeAliasDeclaration(_) => {
                false
            }
            Declaration::TSNamespaceDeclaration(inner) => {
                !inner.declare && namespace_has_values(&inner.body)
            }
            other => !other.declare(),
        },
        Statement::ExportNamedDeclaration(export) => {
            !export.export_kind.is_type() && !export.specifiers.is_empty()
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use crate::convert::convert_text;

    fn refused(source: &str) -> Vec<(String, String)> {
        let problems = convert_text(source).expect_err("refused");
        problems
            .iter()
            .map(|problem| {
                (
                    problem.code.to_owned(),
                    source[problem.start as usize..problem.end as usize].to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn pl1_what_cannot_be_erased_is_refused_with_its_place() {
        let cases = [
            ("enum Mode { Fast }", "enum Mode { Fast }"),
            ("const enum Mode { Fast }", "const enum Mode { Fast }"),
            (
                "namespace N { export const x = 1; }",
                "namespace N { export const x = 1; }",
            ),
            (
                "class A { constructor(private x: number) {} }",
                "private x: number",
            ),
            ("import fs = require('fs');", "import fs = require('fs');"),
            ("export = 1;", "export = 1;"),
            ("const x = <number>y;", "<number>y"),
            ("class A { accessor x = 1; }", "accessor x = 1;"),
            ("@sealed class A {}", "@sealed"),
        ];
        for (source, place) in cases {
            assert_eq!(
                refused(source),
                [("plugin.unsupported-syntax".to_owned(), place.to_owned())],
                "{source}"
            );
        }
    }

    #[test]
    fn pl1_what_only_declares_types_is_not_refused() {
        for source in [
            "declare enum Mode { Fast }",
            "namespace Types { export type A = string; export interface B {} }",
            "declare namespace N { const x: number; }",
            "import type fs = require('fs');",
            "class A { private readonly x = 1; constructor(x: number) {} }",
        ] {
            assert!(convert_text(source).is_ok(), "{source}");
        }
    }
}
