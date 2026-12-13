//! `inspect <module.wasm>`: validates a component and lists its imports, exports and custom sections, so that
//! a probe build can be checked without wasm-tools.

use wasmparser::{Parser, Payload, Validator, WasmFeatures};

fn main() {
    let path = std::env::args().nth(1).expect("usage: inspect <module.wasm>");
    let bytes = std::fs::read(&path).expect("the module reads");
    Validator::new_with_features(WasmFeatures::all())
        .validate_all(&bytes)
        .expect("the module is valid");
    println!("valid, {} bytes", bytes.len());
    for payload in Parser::new(0).parse_all(&bytes) {
        match payload.expect("the module parses") {
            Payload::ComponentImportSection(section) => {
                for import in section {
                    println!("import {}", import.expect("an import").name.name);
                }
            }
            Payload::ComponentExportSection(section) => {
                for export in section {
                    println!("export {}", export.expect("an export").name.name);
                }
            }
            Payload::CustomSection(custom) => {
                println!("custom {} ({} bytes)", custom.name(), custom.data().len());
            }
            _ => {}
        }
    }
}
