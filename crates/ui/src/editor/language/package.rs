//! The documentation of a package (N29, NV-26, docs/decisions/0186): its name, version, description and page out of its own
//! `package.json` in `node_modules`, over its name in an `import` and in the lists of `package.json`. The version is the one
//! that is installed; the latest one is known from the check of the day ([`latest`]), nothing is asked for it here.

pub mod latest;

use std::{fs::File, io::Read as _, ops::Range as Offsets, path::PathBuf};

use webcyclone_core::api::{languages::HoverText, text::Range};

use self::latest::Known;
use super::{
    Here,
    link::written::{self, Written},
    text,
};
use crate::editor::{
    Editor,
    structure::{Kind, Structure},
};

/// A longer file is not one a person wrote.
const LONGEST: u64 = 1024 * 1024;

/// A package a person asks about, with the files that may be its own.
pub(super) struct Package {
    name: String,
    range: Range,
    files: Vec<PathBuf>,
    known: Option<Known>,
}

/// The package whose name is at a byte of the text in front.
pub(super) fn at(editor: &Editor, here: &Here, at: usize) -> Option<Package> {
    let paths = &editor.link.as_ref()?.paths;
    let structure = editor.front()?.structure()?;
    let path = &here.record.path;
    let (range, name) = name_at(structure, path, &here.text, at)?;
    let files = written::candidates(paths, path, &Written::Package(name.clone()));
    let position = |at| text::position(&here.text, at);
    let known = editor.parts.packages.of(&name);
    Some(Package {
        name,
        range: Range::new(position(range.start), position(range.end)),
        files,
        known,
    })
}

impl Package {
    /// Reads the disk: not on the thread that draws (AR-4). `None`: it is not installed, and nothing is known of it.
    pub(super) fn read(self) -> Option<HoverText> {
        let mut json = String::new();
        match self.files.iter().find_map(|file| File::open(file).ok()) {
            Some(file) => {
                file.take(LONGEST).read_to_string(&mut json).ok()?;
            }
            None if self.known.as_ref().is_some_and(Known::has_a_version) => {}
            None => return None,
        }
        Some(HoverText {
            contents: documentation(&self.name, &json, self.known.as_ref()),
            range: Some(self.range),
        })
    }
}

/// The name of a package at a byte: a key of the lists of `package.json`, or what an `import` or a `require` is from.
fn name_at(
    structure: &Structure,
    path: &str,
    text: &str,
    at: usize,
) -> Option<(Offsets<usize>, String)> {
    if let Some((range, Written::Package(name))) = written::written_at(structure, path, text, at) {
        return Some((range, name));
    }
    let is_a_script = matches!(
        structure.language_at(at),
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact"
    );
    let string = structure.nodes()[structure.around(&(at..at)).filter(|_| is_a_script)?];
    if string.kind != Kind::String {
        return None;
    }
    let before = &text[..string.range().start];
    let line = before.rfind('\n').map_or(0, |end| end + 1);
    let before = before[line..].trim_end();
    let is_from = ["from", "import", "import(", "require("]
        .iter()
        .any(|word| before.ends_with(word));
    let range = string.inside();
    let name = package_of(text.get(range.clone()).filter(|_| is_from)?)?;
    Some((range, name.to_owned()))
}

/// The package of what is imported: `@a/b` of `@a/b/c`; `None` for a file and for a module of Node.
fn package_of(module: &str) -> Option<&str> {
    let mut parts = module.match_indices('/').map(|(at, _)| at);
    let end = match module.starts_with('@') {
        true => {
            parts.next()?;
            parts.next()
        }
        false => parts.next(),
    };
    let name = &module[..end.unwrap_or(module.len())];
    let is_part = |character: char| {
        character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '@' | '/')
    };
    let is_a_name = !name.is_empty() && !name.starts_with('.') && name.chars().all(is_part);
    is_a_name.then_some(name)
}

/// What is said of a package out of its `package.json`, and what the check of the day knows.
fn documentation(name: &str, json: &str, known: Option<&Known>) -> String {
    let installed = text_field(json, "version");
    let version = installed.as_deref().unwrap_or_default();
    let mut said = format!("**{name}** {version}").trim_end().to_owned();
    if let Some(words) = known.and_then(|known| known.words(installed.as_deref())) {
        said.push_str("\n\n");
        said.push_str(&words);
    }
    if let Some(description) = text_field(json, "description") {
        said.push_str("\n\n");
        said.push_str(description.trim());
    }
    let page = text_field(json, "homepage").filter(|page| {
        let is_plain = |character: char| !character.is_whitespace() && !"<>".contains(character);
        (page.starts_with("https://") || page.starts_with("http://")) && page.chars().all(is_plain)
    });
    let page = page.unwrap_or_else(|| format!("https://www.npmjs.com/package/{name}"));
    said.push_str(&format!("\n\n<{page}>"));
    said
}

/// The text of a field of the outer object of a JSON.
fn text_field(json: &str, name: &str) -> Option<String> {
    let mut depth = 0_u32;
    let mut key = "";
    let mut is_value = false;
    let mut at = 0;
    while let Some(found) = json[at..].find(['"', '{', '}', '[', ']', ':', ',']) {
        at += found + 1;
        match json.as_bytes()[at - 1] {
            b'"' => {
                let start = at;
                loop {
                    at += json[at..].find(['"', '\\'])? + 1;
                    if json.as_bytes()[at - 1] == b'"' {
                        break;
                    }
                    at += json[at..].chars().next()?.len_utf8();
                }
                let word = &json[start..at - 1];
                match is_value {
                    true if depth == 1 && key == name => return unescaped(word),
                    false if depth == 1 => key = word,
                    _ => {}
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b':' if depth == 1 => is_value = true,
            b',' if depth == 1 => is_value = false,
            _ => {}
        }
    }
    None
}

/// The characters of a string of JSON.
fn unescaped(word: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::with_capacity(word.len());
    let mut rest = word.chars();
    while let Some(character) = rest.next() {
        let character = match character {
            '\\' => match rest.next()? {
                'n' => '\n',
                't' => '\t',
                'r' | 'b' | 'f' => ' ',
                'u' => {
                    let digits: String = rest.by_ref().take(4).collect();
                    units.push(u16::from_str_radix(&digits, 16).ok()?);
                    continue;
                }
                other => other,
            },
            other => other,
        };
        units.extend(character.encode_utf16(&mut [0; 2]).iter());
    }
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N29, NV-26: a package is named by an `import`, a `require` and a key of `package.json`; a file, a module of Node and
    /// another string are none.
    #[test]
    fn n29_nv26_the_name_of_a_package() {
        let name = |path: &str, language: &str, sample: &str| {
            let at = sample.find('|').expect("the place");
            let text = sample.replacen('|', "", 1);
            let structure = Structure::of(language, &text);
            name_at(&structure, path, &text, at).map(|(_, name)| name)
        };
        let of = |sample: &str| name("a.ts", "typescript", sample);
        assert_eq!(of("import a from 're|act';").as_deref(), Some("react"));
        assert_eq!(of("import '@a/b|/c.css';").as_deref(), Some("@a/b"));
        assert_eq!(of("const a = require('a|/b');").as_deref(), Some("a"));
        for sample in [
            "import a from './re|act';",
            "import a from 'node:f|s';",
            "const a = 're|act';",
            "import a from '@|a';",
        ] {
            assert_eq!(of(sample), None, "{sample}");
        }
        let json = "{\"dependencies\": {\"re|act\": \"1\"}}";
        assert_eq!(name("package.json", "json", json).as_deref(), Some("react"));
    }

    /// N29, NV-26: what is said of a package is out of the fields of its own file; without a page there is the one of npm.
    #[test]
    fn n29_nv26_the_documentation_of_a_package() {
        let json = r#"{"a": {"version": "0"}, "b": ["version", "1"], "version": "1.2.3",
            "description": "Says \"hello\" \u044f\n", "homepage": "https://example.com/a"}"#;
        assert_eq!(
            documentation("a", json, None),
            "**a** 1.2.3\n\nSays \"hello\" я\n\n<https://example.com/a>"
        );
        let page = "\n\n<https://www.npmjs.com/package/@a/b>";
        assert_eq!(documentation("@a/b", "{}", None), format!("**@a/b**{page}"));
        let odd = r#"{"homepage": "javascript:alert(1)"}"#;
        assert_eq!(documentation("@a/b", odd, None), format!("**@a/b**{page}"));
        assert_eq!(text_field("{\"version\": \"1", "version"), None);
        assert_eq!(
            text_field("{\"version\": 1, \"a\": \"b\"}", "version"),
            None
        );
    }
}
