//! For comparison with T1: `swc_ts_fast_strip` 61.0.0, what Node.js uses to run TypeScript.
//!
//! `strip-only` replaces types with spaces, so lines and UTF-16 columns of the JavaScript are the
//! ones of the source and no map is needed (path (a)). `transform` also rewrites enums, namespaces
//! and parameter properties and prints anew, with a map (path (b)).

use std::sync::{Arc, Mutex};

use swc_common::{
    errors::{DiagnosticBuilder, Emitter, Handler, HANDLER},
    sync::Lrc,
    BytePos, Globals, SourceMap, GLOBALS,
};
use swc_ts_fast_strip::{operate, Options};

use crate::problem::Problem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    StripOnly,
    Transform,
}

pub struct Js {
    pub code: String,
    pub map: Option<String>,
}

#[derive(Clone, Default)]
struct Collected(Arc<Mutex<Vec<(Option<BytePos>, String)>>>);

impl Emitter for Collected {
    fn emit(&mut self, db: &mut DiagnosticBuilder<'_>) {
        let span = db.span.primary_span().map(|span| span.lo);
        self.0.lock().unwrap().push((span, db.message()));
    }
}

pub fn transform(path: &str, source: &str, mode: Mode, source_map: bool) -> Result<Js, Vec<Problem>> {
    let options = format!(
        r#"{{"module":true,"filename":{},"mode":"{}","sourceMap":{}}}"#,
        serde_json::to_string(path).unwrap(),
        match mode {
            Mode::StripOnly => "strip-only",
            Mode::Transform => "transform",
        },
        source_map,
    );
    let options: Options = serde_json::from_str(&options).expect("options");
    let collected = Collected::default();
    let handler = Handler::with_emitter(true, false, Box::new(collected.clone()));
    let cm: Lrc<SourceMap> = Default::default();
    let result = GLOBALS.set(&Globals::new(), || {
        HANDLER.set(&handler, || operate(&cm, &handler, source.to_owned(), options))
    });
    match result {
        Ok(output) => Ok(Js {
            code: output.code,
            map: output.map,
        }),
        Err(error) => {
            let collected = collected.0.lock().unwrap();
            let code = match error.code {
                swc_ts_fast_strip::ErrorCode::UnsupportedSyntax => "plugin.unsupported-syntax",
                _ => "typescript.syntax",
            };
            if collected.is_empty() {
                return Err(vec![Problem::at(path, source, code, 0, error.to_string(), "")]);
            }
            Err(collected
                .iter()
                .map(|(lo, message)| {
                    let offset = lo.map_or(0, |lo| cm.lookup_byte_offset(lo).pos.0);
                    Problem::at(path, source, code, offset, message.clone(), "")
                })
                .collect())
        }
    }
}
