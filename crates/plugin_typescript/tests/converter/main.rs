//! The converter of TypeScript as its callers see it: the module in its sandbox, on the samples of the
//! probe of step 1 (`tests/samples`, copied from `prototype/stage4/typescript/samples`), on harmful input and
//! on folders with symbolic links.

mod differences;
mod folder;
mod harmful;
mod module;
mod samples;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use futures_lite::future::block_on;
use webcyclone_plugin_typescript::{Code, Converted, Converter, Limits, Problem};

/// The converter of this process. The compiled code is cached for the processes of the other tests.
pub fn converter() -> Converter {
    static CONVERTER: OnceLock<Converter> = OnceLock::new();
    CONVERTER
        .get_or_init(|| {
            block_on(Converter::start(Some(cache_directory()))).expect("the converter starts")
        })
        .clone()
}

pub fn cache_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-typescript-cache")
}

pub fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples")
}

pub fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// One file as a plugin of its own.
pub fn convert_one(path: &str, text: &str) -> Result<Converted, Vec<Problem>> {
    convert(&[(path, text)], path)
}

pub fn convert(files: &[(&str, &str)], entry: &str) -> Result<Converted, Vec<Problem>> {
    convert_with(files, entry, Limits::default())
}

pub fn convert_with(
    files: &[(&str, &str)],
    entry: &str,
    limits: Limits,
) -> Result<Converted, Vec<Problem>> {
    let files: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect();
    block_on(converter().convert(files, entry.to_owned(), limits))
}

/// One file without its imports: the JavaScript, or the problems as text.
pub fn converter_one_file(path: &str, text: &str) -> Result<String, Vec<String>> {
    block_on(converter().convert_file(path.to_owned(), text.to_owned(), Limits::default()))
        .map(|file| file.javascript)
        .map_err(|problems| problems.iter().map(ToString::to_string).collect())
}

/// The codes and places of problems, as people read them: `file:line:column [code]`.
pub fn places(problems: &[Problem]) -> Vec<String> {
    problems
        .iter()
        .map(|problem| match &problem.place {
            Some(place) => format!("{place} [{}]", problem.code),
            None => format!("[{}]", problem.code),
        })
        .collect()
}

pub fn codes(problems: &[Problem]) -> Vec<Code> {
    problems.iter().map(|problem| problem.code).collect()
}

/// PL-1: the JavaScript has every line and every UTF-16 column of the TypeScript. A code unit of the source is
/// either kept, or blanked (a blank, or `;` and `)` that the eraser writes over blanks); a line break is
/// always kept.
pub fn assert_same_places(path: &str, source: &str, javascript: &str) {
    let source: Vec<u16> = source.encode_utf16().collect();
    let javascript: Vec<u16> = javascript.encode_utf16().collect();
    assert_eq!(
        javascript.len(),
        source.len(),
        "{path}: the JavaScript has another length in UTF-16"
    );
    let mut line = 1;
    let mut column = 1;
    for (index, (s, j)) in source.iter().zip(&javascript).enumerate() {
        let is_break = [u16::from(b'\n'), u16::from(b'\r'), 0x2028, 0x2029].contains(s);
        let blanked = [u16::from(b' '), u16::from(b';'), u16::from(b')')].contains(j);
        assert!(
            s == j || (!is_break && blanked),
            "{path}:{line}:{column} (unit {index}): {:?} became {:?}",
            char::from_u32(u32::from(*s)),
            char::from_u32(u32::from(*j)),
        );
        if *s == u16::from(b'\n') {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
}
