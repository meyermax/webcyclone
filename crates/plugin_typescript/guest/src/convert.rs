//! One file: parse, refuse, erase, list the imports.

use oxc_allocator::Allocator;
use oxc_diagnostics::OxcDiagnostic;
use oxc_parser::{ParseOptions, Parser};
use oxc_span::SourceType;

use crate::{check, erase, output};

/// What the guest says about a file: a place is a range of byte offsets of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// `<area>.<reason>`, as `api-error.code`.
    pub code: &'static str,
    pub start: u32,
    pub end: u32,
    pub message: String,
    /// What should have been there.
    pub expected: String,
    /// What to write instead.
    pub fix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// `import … from`, `import "…"`, `export … from`: the module is loaded.
    Static,
    /// `import type`, `export type … from`: erased, nothing is loaded.
    Type,
    /// `import("…")` with a literal: loaded when the code runs.
    Dynamic,
}

impl ImportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Type => "type",
            Self::Dynamic => "dynamic",
        }
    }
}

/// A specifier as written, with the place of its string literal (quotes included).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub kind: ImportKind,
    pub start: u32,
    pub end: u32,
    pub specifier: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    pub javascript: String,
    pub imports: Vec<Import>,
}

/// The answer to the bytes of one file.
pub fn convert(input: &[u8]) -> Vec<u8> {
    let answer = match std::str::from_utf8(input) {
        Ok(source) => convert_text(source),
        Err(error) => {
            let at = error.valid_up_to() as u32;
            Err(vec![Problem {
                code: "plugin.not-text",
                start: at,
                end: at,
                message: "the file is not UTF-8 text".to_owned(),
                expected: "TypeScript in UTF-8".to_owned(),
                fix: "save the file in UTF-8".to_owned(),
            }])
        }
    };
    match answer {
        Ok(converted) => output::converted(&converted),
        Err(problems) => output::problems(&problems),
    }
}

/// TypeScript to JavaScript with the same lines and UTF-16 columns, or every problem of the file.
pub fn convert_text(source: &str) -> Result<Converted, Vec<Problem>> {
    let allocator = Allocator::default();
    // A plugin file is a module: strict, with `import` and `export` (QuickJS loads it as one).
    let source_type = SourceType::ts().with_module(true);
    let parsed = Parser::new(&allocator, source, source_type)
        .with_options(ParseOptions::default())
        .parse();
    if !parsed.diagnostics.is_empty() {
        return Err(syntax_problems(parsed.diagnostics.into_vec()));
    }
    let refused = check::refuse_not_erasable(&parsed.program);
    if !refused.is_empty() {
        return Err(refused);
    }
    let javascript = erase::erase(source, &parsed.program);
    let mut imports = Vec::new();
    for (specifier, requests) in &parsed.module_record.requested_modules {
        for request in requests {
            imports.push(Import {
                kind: if request.is_type {
                    ImportKind::Type
                } else {
                    ImportKind::Static
                },
                start: request.span.start,
                end: request.span.end,
                specifier: specifier.to_string(),
            });
        }
    }
    for dynamic in &parsed.module_record.dynamic_imports {
        let request = dynamic.module_request;
        let text = source[request.start as usize..request.end as usize].trim();
        // Only a string literal without escapes names a file before the code runs. Any other
        // expression is resolved by the engine when it runs, among the modules it was given.
        let quoted =
            |quote: char| text.len() >= 2 && text.starts_with(quote) && text.ends_with(quote);
        if (quoted('"') || quoted('\'')) && !text.contains('\\') {
            imports.push(Import {
                kind: ImportKind::Dynamic,
                start: request.start,
                end: request.end,
                specifier: text[1..text.len() - 1].to_owned(),
            });
        }
    }
    imports.sort_by_key(|import| (import.start, import.end));
    Ok(Converted {
        javascript,
        imports,
    })
}

fn syntax_problems(diagnostics: Vec<OxcDiagnostic>) -> Vec<Problem> {
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let labels = diagnostic.labels.as_slice();
            let primary = labels
                .iter()
                .find(|label| label.primary())
                .or_else(|| labels.first());
            let (start, end) = primary.map_or((0, 0), |label| {
                (label.offset(), label.offset() + label.len())
            });
            let mut message = diagnostic.message.to_string();
            if let Some(label) = primary.and_then(|label| label.label()) {
                message = format!("{message}: {label}");
            }
            let fix = diagnostic.help.as_deref().map_or_else(
                || "correct the TypeScript at this place".to_owned(),
                str::to_owned,
            );
            Problem {
                code: "typescript.syntax",
                start,
                end,
                message,
                expected: "TypeScript that parses".to_owned(),
                fix,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn javascript(source: &str) -> String {
        convert_text(source).expect("converted").javascript
    }

    #[test]
    fn pl1_types_become_blanks_and_places_stay() {
        let source = "const a: number = 1;\nfunction f<T>(x: T): T { return x; }\n";
        let js = javascript(source);
        assert_eq!(
            js,
            "const a         = 1;\nfunction f   (x   )    { return x; }\n"
        );
    }

    #[test]
    fn pl1_exports_from_with_types_are_erased() {
        assert_eq!(
            javascript(
                "export { type A, b } from \"./x.ts\";\nexport type { C } from \"./y.ts\";\n"
            ),
            "export {         b } from \"./x.ts\";\n;                               \n"
        );
    }

    #[test]
    fn pl1_a_comment_between_modifiers_is_not_taken_for_one() {
        // The comment is between the modifiers: the first `readonly` of the text is in it.
        let source = "class A {\n  private /* readonly */ readonly x = 1;\n}\n";
        let expected = format!(
            "class A {{\n  {} /* readonly */ {} x = 1;\n}}\n",
            " ".repeat(7),
            " ".repeat(8)
        );
        assert_eq!(javascript(source), expected);
    }

    #[test]
    fn pl1_the_imports_are_listed_with_their_places() {
        let source = "import type { A } from './a.ts';\nimport b from \"./b\";\nexport * from './c.js';\nconst d = import('./d.ts');\nconst e = import(name);\n";
        let imports = convert_text(source).expect("converted").imports;
        let found: Vec<_> = imports
            .iter()
            .map(|i| {
                (
                    i.kind,
                    i.specifier.as_str(),
                    &source[i.start as usize..i.end as usize],
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (ImportKind::Type, "./a.ts", "'./a.ts'"),
                (ImportKind::Static, "./b", "\"./b\""),
                (ImportKind::Static, "./c.js", "'./c.js'"),
                (ImportKind::Dynamic, "./d.ts", "'./d.ts'"),
            ]
        );
    }

    /// Why the converter runs in WASM (docs/decisions/0069): in a process, a deeply nested source
    /// overflows the stack of the parser, and the process aborts — nothing can catch it. Run it alone:
    /// `cargo test --manifest-path crates/plugin_typescript/guest/Cargo.toml -- --ignored`; it must end
    /// with `has overflowed its stack` and SIGABRT. In the module the same input is an error with a
    /// code (`pl16_harmful_sources_are_errors_and_the_next_conversion_works` of the host crate).
    #[test]
    #[ignore = "ends the process of the test on purpose"]
    fn pl16_in_process_a_deep_source_aborts_the_process() {
        let source = format!("const x = {}{};", "[".repeat(100_000), "]".repeat(100_000));
        let _ = convert_text(&source);
        panic!(
            "the parser survived a nesting of 100 000 in a process: the reason for WASM is gone"
        );
    }
}
