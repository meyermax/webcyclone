//! The converter of TypeScript of third-party plugins (docs/decisions/0072). It runs only inside the
//! WASM module of `crates/plugin_typescript`, a new instance for every file: the source of a plugin is
//! hostile input, and a parser that recurses on it overflows any stack (docs/decisions/0069).
//!
//! A WASI command: the TypeScript of one file comes on stdin, the answer goes to stdout ([`output`]).
//! It imports nothing but stdin, stdout, stderr, its arguments and its exit: the host gives no files, no
//! clock, no randomness, no network (`crates/plugin_typescript/src/sandbox.rs`).
//!
//! What it does to a file, in one parse:
//! 1. the errors of the parser, each with its place (`typescript.syntax`);
//! 2. what is more than types that can be erased, each with its place (`plugin.unsupported-syntax`,
//!    [`check`]);
//! 3. the types become blanks: every line and every UTF-16 column of the JavaScript is the one of the
//!    TypeScript, so no source map is needed ([`erase`]);
//! 4. the imports and the exports `… from` with their places, and whether only types are imported.

mod check;
mod convert;
mod erase;
mod output;

use std::io::{Read, Write};

fn main() {
    let mut input = Vec::new();
    // A failed read leaves an empty or a cut source: its answer is still an answer, the host knows the
    // length it gave.
    let _ = std::io::stdin().read_to_end(&mut input);
    let answer = convert::convert(&input);
    let mut stdout = std::io::stdout().lock();
    // The host limits what it takes; a refused write ends the answer short, which the host reports.
    let _ = stdout.write_all(&answer);
    let _ = stdout.flush();
}
