//! Variant T1: `oxc` in the process of the application (oxc 0.161.0).
//!
//! Parse, check what plugins may not use, transform TypeScript to JavaScript without lowering the
//! syntax, print with or without a source map.

use std::path::Path;

use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

use crate::check::{problems, refuse_not_erasable};
#[allow(unused_imports)]
pub use crate::check::imports;
use crate::problem::Problem;

/// What a file of a plugin becomes.
pub struct Js {
    pub code: String,
    /// JSON of a source map, when it was asked for.
    pub map: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub source_map: bool,
    /// Refuse what is more than erasable types (enum, namespace with values, parameter properties,
    /// `import =`, `export =`, `<T>x`, decorators) with an error at its place.
    pub erasable_only: bool,
}

/// TypeScript to JavaScript. `path` names the file in the map and in errors.
pub fn transform(path: &str, source: &str, options: Options) -> Result<Js, Vec<Problem>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(problems(path, source, "typescript.syntax", parsed.diagnostics.into_vec()));
    }
    let mut program = parsed.program;
    if options.erasable_only {
        let refused = refuse_not_erasable(path, source, &program);
        if !refused.is_empty() {
            return Err(refused);
        }
    }
    let semantic = SemanticBuilder::new()
        .with_excess_capacity(2.0)
        .with_enum_eval(true)
        .build(&program);
    if !semantic.diagnostics.is_empty() {
        return Err(problems(path, source, "typescript.syntax", semantic.diagnostics.into_vec()));
    }
    let scoping = semantic.semantic.into_scoping();
    let transform_options = TransformOptions::default();
    let transformed = Transformer::new(&allocator, Path::new(path), &transform_options)
        .build_with_scoping(scoping, &mut program);
    if transformed.diagnostics.has_errors() {
        return Err(problems(path, source, "typescript.transform", transformed.diagnostics.into_vec()));
    }
    let printed = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path: options.source_map.then(|| path.into()),
            ..CodegenOptions::default()
        })
        .build(&program);
    Ok(Js {
        code: printed.code,
        map: printed.map.map(|map| map.to_json_string()),
    })
}
