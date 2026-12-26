//! What is written in a text and leads somewhere without a language server (N26, NV-06, docs/decisions/0186): the address of
//! a page anywhere, the path of a file in a string or in a link of Markdown, a package in the lists of `package.json`.

use std::{
    ops::Range as Offsets,
    path::{Component, Path, PathBuf},
};

use webcyclone_core::ProjectPaths;

use crate::editor::structure::{Kind, Structure};

/// What a place of a text says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// The address of a page.
    Address(String),
    /// What may be the path of a file: the disk knows.
    Path(String),
    /// The name of a package in a list of `package.json`.
    Package(String),
}

/// How far from the pointer an address or a path is looked for: a line of a file that a program wrote has no end.
const NEAR: usize = 2048;
/// The lists of `package.json` whose keys are the names of packages.
const LISTS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];
/// How many directories up a package is looked for.
const LEVELS: usize = 32;

/// What is written at a byte of a file, with its place. `structure` is the one of `text`.
pub fn written_at(
    structure: &Structure,
    path: &str,
    text: &str,
    at: usize,
) -> Option<(Offsets<usize>, Written)> {
    if let Some(range) = address_at(text, at) {
        let address = text[range.clone()].to_owned();
        return Some((range, Written::Address(address)));
    }
    if structure.language_at(at) == "markdown" {
        let range = target_at(text, at)?;
        // The language knows the line of a heading (L27).
        let (path, part) = text[range.clone()]
            .split_once('#')
            .unwrap_or((&text[range.clone()], ""));
        if !part.is_empty() {
            return None;
        }
        let target = path.split('?').next()?;
        return (!target.is_empty()).then(|| (range.clone(), Written::Path(target.to_owned())));
    }
    let node = structure.around(&(at..at))?;
    let string = structure.nodes()[node];
    if string.kind != Kind::String {
        return None;
    }
    let range = string.inside();
    let word = text.get(range.clone())?;
    if word.is_empty() || word.len() > NEAR || word.contains(['\n', '\\']) || word.contains("://") {
        return None;
    }
    let is_a_key = text[string.range().end..].trim_start().starts_with(':');
    if is_a_key && path.rsplit('/').next() == Some("package.json") {
        let list = structure.scopes_around(text, at).pop()?;
        let is_a_package = LISTS.contains(&&text[list.name]);
        return is_a_package.then(|| (range, Written::Package(word.to_owned())));
    }
    let word = word.contains(['/', '.']).then(|| word.to_owned())?;
    Some((range, Written::Path(word)))
}

/// The address around a byte: from its scheme to the blank, the quote or the bracket that ends it.
pub(super) fn address_at(text: &str, at: usize) -> Option<Offsets<usize>> {
    let ends = |character: char| {
        character.is_whitespace()
            || character.is_control()
            || matches!(
                character,
                '"' | '\'' | '`' | '<' | '>' | '|' | '\\' | '^' | '{' | '}'
            )
    };
    let from = text.ceil_char_boundary(at.saturating_sub(NEAR));
    let to = text.floor_char_boundary(at.saturating_add(NEAR));
    let before = text.get(from..at)?;
    let start = before.rfind(ends).map_or(from, |last| {
        last + before[last..].chars().next().map_or(0, char::len_utf8)
    });
    let end = text[at..to].find(ends).map_or(to, |next| at + next);
    let word = &text[start..end];
    let schemes = ["https://", "http://"];
    let begins = |(place, _): (usize, &str)| (start + place <= at).then_some(start + place);
    let start = schemes
        .iter()
        .flat_map(|scheme| word.match_indices(scheme).filter_map(begins))
        .max()?;
    // The rest of a template is not known: `https://${host}/`.
    if text[start..end].ends_with('$') && text[end..].starts_with('{') {
        return None;
    }
    // The mark of the sentence after an address is not a part of it, nor is a bracket that closes one before it.
    let mut address = &text[start..end];
    while let Some(last) = address.chars().next_back() {
        let count = |of: char| address.matches(of).count();
        let is_after = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' | '_' => true,
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            _ => false,
        };
        if !is_after {
            break;
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    let host = address.split_once("//").map(|(_, rest)| rest)?;
    let has_a_host = host.starts_with(|first: char| first.is_alphanumeric() || first == '[');
    let end = start + address.len();
    (has_a_host && at < end).then_some(start..end)
}

/// The target of a link of Markdown around a byte: what is in the parentheses after `]`.
fn target_at(text: &str, at: usize) -> Option<Offsets<usize>> {
    let line = text[..at].rfind('\n').map_or(0, |before| before + 1);
    let from = line.max(text.ceil_char_boundary(at.saturating_sub(NEAR)));
    let start = from + text[from..at].rfind("](")? + 2;
    let to = text.floor_char_boundary(at.saturating_add(NEAR));
    let end = at + text[at..to].find([')', '\n', ' '])?;
    let is_a_target = start <= at && start < end && !text[start..at].contains([')', ' ']);
    is_a_target.then_some(start..end)
}

/// Where the file of `written` may be, for a text in the file `name`; the first one that is there is it.
pub fn candidates(paths: &ProjectPaths, name: &str, written: &Written) -> Vec<PathBuf> {
    let Ok(file) = paths.absolute(name) else {
        return Vec::new();
    };
    let Some(directory) = file.parent() else {
        return Vec::new();
    };
    let root = paths.root();
    match written {
        Written::Address(_) => Vec::new(),
        Written::Path(path) => {
            let of_the_file = directory.join(path);
            let of_the_root = root.join(path.trim_start_matches('/'));
            let candidates = match path {
                path if path.starts_with('/') => vec![of_the_root],
                path if path.starts_with("./") || path.starts_with("../") => vec![of_the_file],
                _ => vec![of_the_file, of_the_root],
            };
            candidates
                .iter()
                .filter_map(|at| without_dots(at))
                .collect()
        }
        Written::Package(package) => {
            let is_a_name = |part: Component<'_>| matches!(part, Component::Normal(_));
            if !Path::new(package).components().all(is_a_name) {
                return Vec::new();
            }
            let of = |directory: &Path| {
                directory
                    .join("node_modules")
                    .join(package)
                    .join("package.json")
            };
            directory.ancestors().take(LEVELS).map(of).collect()
        }
    }
}

/// A path without `.` and `..`; `None` when it climbs over the root of the file system.
fn without_dots(path: &Path) -> Option<PathBuf> {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !plain.pop() {
                    return None;
                }
            }
            part => plain.push(part),
        }
    }
    Some(plain)
}

/// The name in the project of the first of the files that is there. Reads the disk: not on the thread that draws (AR-4).
pub fn first_file(paths: &ProjectPaths, candidates: &[PathBuf]) -> Option<String> {
    let file = candidates.iter().find(|file| file.is_file())?;
    paths.name(file.to_str()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is written at the `|` of a sample.
    fn at(path: &str, language: &str, sample: &str) -> Option<(String, Written)> {
        let at = sample.find('|').expect("the place");
        let text = sample.replacen('|', "", 1);
        let structure = Structure::of(language, &text);
        let (range, written) = written_at(&structure, path, &text, at)?;
        Some((text[range].to_owned(), written))
    }

    fn address(sample: &str) -> Option<String> {
        match at("a.ts", "typescript", sample)? {
            (shown, Written::Address(address)) => {
                assert_eq!(shown, address);
                Some(address)
            }
            other => panic!("{other:?}"),
        }
    }

    /// N26, NV-06: an address is found in a string, in a comment and between words, without what is after it.
    #[test]
    fn n26_an_address_is_found_with_its_ends() {
        let whole = Some("https://example.com/a?b=c#d".to_owned());
        for sample in [
            "const a = 'https://exa|mple.com/a?b=c#d';",
            "// see |https://example.com/a?b=c#d.",
            "// (https://example.com/a?b=c#|d), and more",
            "/* [the guide](htt|ps://example.com/a?b=c#d)! */",
            "// <https://example.com/|a?b=c#d>",
        ] {
            assert_eq!(address(sample), whole, "{sample}");
        }
        let wiki = "// http://example.com/A_(b|)";
        assert_eq!(address(wiki).as_deref(), Some("http://example.com/A_(b)"));
        let second = "// http://a.org,http://b.o|rg";
        assert_eq!(address(second).as_deref(), Some("http://b.org"));
        for sample in [
            "// |see https://example.com",
            "// https://example.com |and",
            "// https://example.com|. And",
            "// https:/|/",
            "const a = `https://|${host}/a`;",
            "const a = ftp|.example;",
        ] {
            assert_eq!(address(sample), None, "{sample}");
        }
    }

    /// N26, NV-06: a string with a dot or a slash may be a path; a word, a string of several lines and a name in the code are
    /// not. In Markdown the target of a link is one, without the heading after `#`.
    #[test]
    fn n26_a_path_is_in_a_string_or_in_a_link() {
        let path = |language: &str, sample: &str| match at("src/a", language, sample) {
            Some((shown, Written::Path(path))) => Some((shown, path)),
            None => None,
            other => panic!("{other:?}"),
        };
        let same = |path: &str| Some((path.to_owned(), path.to_owned()));
        assert_eq!(
            path("typescript", "read('./da|ta.json')"),
            same("./data.json")
        );
        assert_eq!(path("typescript", "read('da|ta.json')"), same("data.json"));
        assert_eq!(
            path("json", "{\"main\": \"dist/|index.js\"}"),
            same("dist/index.js")
        );
        for sample in [
            "read('da|ta')",
            "read.da|ta",
            "read('a\\\\|b.c')",
            "read('', |'a.b')",
        ] {
            assert_eq!(path("typescript", sample), None, "{sample}");
        }
        let target = same("b.md");
        assert_eq!(path("markdown", "See [b](b.m|d) and (c.md)"), target);
        for sample in [
            "See [b](b.m|d#part)",
            "See [b|](b.md)",
            "See [b](b.md) |and",
            "(c.|md)",
            "[b](#pa|rt)",
        ] {
            assert_eq!(path("markdown", sample), None, "{sample}");
        }
    }

    /// N26, NV-06: a key of the lists of packages of `package.json` is a package, there only.
    #[test]
    fn n26_a_package_is_a_key_of_a_list_of_package_json() {
        let text = "{\"name\": \"x\", \"devDependencies\": {\"@a/|b\": \"^1.0.0\"}}";
        let package = |path: &str| at(path, "json", text).map(|(_, written)| written);
        let name = "@a/b".to_owned();
        assert_eq!(
            package("app/package.json"),
            Some(Written::Package(name.clone()))
        );
        assert_eq!(package("app/other.json"), Some(Written::Path(name)));
        let other = "{\"scripts\": {\"a/|b\": \"^1.0.0\"}}";
        assert_eq!(at("package.json", "json", other), None);
        let value = "{\"dependencies\": {\"a\": \"1.|0\"}}";
        let value = at("package.json", "json", value).map(|(_, written)| written);
        assert_eq!(value, Some(Written::Path("1.0".into())));
    }

    /// N26, NV-06: a path is looked for beside its file and then from the root of the project, one from `/` from the root, one
    /// from `.` beside the file; a package in the `node_modules` above the file.
    #[test]
    fn n26_where_a_written_file_may_be() {
        let paths = ProjectPaths::new(Path::new("/work/app")).unwrap();
        let of = |written: Written| -> Vec<String> {
            let candidates = candidates(&paths, "src/deep/a.ts", &written);
            let shown = candidates
                .iter()
                .map(|at| at.to_string_lossy().into_owned());
            shown.collect()
        };
        let path = |path: &str| of(Written::Path(path.into()));
        assert_eq!(
            path("b/c.json"),
            ["/work/app/src/deep/b/c.json", "/work/app/b/c.json"]
        );
        assert_eq!(path("../c.json"), ["/work/app/src/c.json"]);
        assert_eq!(path("./c.json"), ["/work/app/src/deep/c.json"]);
        assert_eq!(path("/c.json"), ["/work/app/c.json"]);
        assert_eq!(
            path("../../../../../../c"),
            [""; 0],
            "over the root of the disk"
        );
        let package = of(Written::Package("@a/b".into()));
        assert_eq!(
            package[..3],
            [
                "/work/app/src/deep/node_modules/@a/b/package.json",
                "/work/app/src/node_modules/@a/b/package.json",
                "/work/app/node_modules/@a/b/package.json",
            ]
        );
        assert_eq!(of(Written::Package("../b".into())), [""; 0]);
    }
}
