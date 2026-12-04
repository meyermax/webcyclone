//! Variant T3: the converter of T1 inside WASM. A command: TypeScript on stdin, JavaScript (and the map
//! after a line `//# map:`) on stdout; errors on stdout with exit code 1. The code is the one of the
//! probe of T1 (`../../probe/src`).

#![allow(dead_code)]

#[path = "../../../probe/src/blank.rs"]
mod blank;
#[path = "../../../probe/src/check.rs"]
mod check;
#[path = "../../../probe/src/position.rs"]
mod position;
#[path = "../../../probe/src/problem.rs"]
mod problem;
#[cfg(feature = "transform")]
#[path = "../../../probe/src/t1.rs"]
mod t1;

use std::io::{Read, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "oxc".into());
    let mut source = String::new();
    std::io::stdin().read_to_string(&mut source).expect("stdin");
    let result = match mode.as_str() {
        "oxc-blank" => blank::strip("plugin.ts", &source).map(|code| (code, None::<String>)),
        #[cfg(not(feature = "transform"))]
        other => panic!("{other}: built without `transform`"),
        #[cfg(feature = "transform")]
        _ => t1::transform(
            "plugin.ts",
            &source,
            t1::Options {
                source_map: mode != "oxc-no-map",
                erasable_only: false,
            },
        )
        .map(|js| (js.code, js.map)),
    };
    let mut out = std::io::stdout().lock();
    match result {
        Ok((code, map)) => {
            out.write_all(code.as_bytes()).unwrap();
            if let Some(map) = map {
                write!(out, "\n//# map: {map}").unwrap();
            }
        }
        Err(problems) => {
            for problem in problems {
                writeln!(out, "{problem}").unwrap();
            }
            std::process::exit(1);
        }
    }
}
