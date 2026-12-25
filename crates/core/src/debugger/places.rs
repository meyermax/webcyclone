//! Where a script is: the inspector names the files by URLs, the program by paths (R7, docs/decisions/0203).

use std::{
    ffi::OsString,
    fmt::Write as _,
    path::{Component, Path, PathBuf},
};

const FILE: &str = "file://";

/// The file of a script; `None` for the ones of Node.js itself (`node:fs`) and for a code without a file. An older loader
/// names a script by its path.
pub fn path_of(url: &str) -> Option<PathBuf> {
    let path = match url.strip_prefix(FILE) {
        Some(path) => decoded(path)?,
        None if Path::new(url).is_absolute() => url.into(),
        None => return None,
    };
    Some(normal(Path::new(&path)))
}

/// The text without `%20` and the like; `None` when it is spoilt.
pub(super) fn decoded(text: &str) -> Option<OsString> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes().iter();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'%' => {
                let mut digit = || char::from(*rest.next()?).to_digit(16);
                u8::try_from(digit()? << 4 | digit()?).ok()?
            }
            byte => *byte,
        });
    }
    String::from_utf8(bytes).ok().map(OsString::from)
}

/// The path without `.` and `..`, as its words say: nobody asks the disk.
pub(super) fn normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                // Nothing is over the root.
                normal.pop();
            }
            part => normal.push(part),
        }
    }
    normal
}

/// The regular expression of the inspector that finds the URL of the path, whichever signs of it are encoded there.
fn pattern(path: &Path) -> String {
    let mut pattern = String::new();
    for sign in path.to_string_lossy().chars() {
        match sign {
            '/' | '_' => pattern.push(sign),
            sign if sign.is_ascii_alphanumeric() => pattern.push(sign),
            sign if sign.is_ascii() => {
                // `\-` is right in an expression without the flag `u`, which the inspector does not set.
                let _ = write!(pattern, "(?:\\{sign}|%{:02X})", u32::from(sign));
            }
            sign => {
                let mut bytes = [0; 4];
                pattern.push_str("(?:");
                pattern.push(sign);
                pattern.push('|');
                for byte in sign.encode_utf8(&mut bytes).bytes() {
                    let _ = write!(pattern, "%{byte:02X}");
                }
                pattern.push(')');
            }
        }
    }
    pattern
}

/// The start of every pattern: a URL of a file, or its path.
const START: &str = "^(?:file://)?";

/// The scripts of the project in `root`: what it runs of its own, not its libraries.
pub fn pattern_of_the_project(root: &Path) -> String {
    let root = pattern(root);
    let root = root.trim_end_matches('/');
    format!(r"{START}{root}/(?!(?:.*/)?node_modules/).*\.[cm]?[jt]sx?$")
}

/// The scripts of these files.
pub fn pattern_of<'a>(files: impl IntoIterator<Item = &'a Path>) -> String {
    let files: Vec<String> = files.into_iter().map(pattern).collect();
    format!("{START}(?:{})$", files.join("|"))
}

/// The regular expression of a mask of files, as a person writes it: `**/generated/**`, `*.spec.ts`. `None`: an empty one.
pub fn pattern_of_a_mask(mask: &str) -> Option<String> {
    let mask = mask.trim().trim_start_matches("./");
    if mask.is_empty() {
        return None;
    }
    let mut pattern = String::from("(?:^|/)");
    let mut rest = mask;
    while let Some(sign) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**/") {
            pattern.push_str("(?:.*/)?");
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("**") {
            pattern.push_str(".*");
            rest = after;
            continue;
        }
        match sign {
            '*' => pattern.push_str("[^/]*"),
            '?' => pattern.push_str("[^/]"),
            sign => pattern.push_str(&self::pattern(Path::new(sign.encode_utf8(&mut [0; 4])))),
        }
        rest = &rest[sign.len_utf8()..];
    }
    pattern.push('$');
    Some(pattern)
}

/// What the person does not step into: the libraries of the project and Node.js itself (RN-56).
pub const LIBRARIES: [&str; 2] = ["/node_modules/", "^node:"];

/// Whether the file is of a library.
pub fn is_of_a_library(path: &Path) -> bool {
    let mut parts = path.components();
    parts.any(|part| part.as_os_str() == "node_modules")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R7: the file of a script by its URL, and what has no file.
    #[test]
    fn r7_the_file_of_a_script() {
        let of = |url: &str| path_of(url).map(|path| path.to_string_lossy().into_owned());
        assert_eq!(of("file:///work/src/a.ts").unwrap(), "/work/src/a.ts");
        assert_eq!(
            of("file:///work/a%20b/%D1%84%23.ts").unwrap(),
            "/work/a b/ф#.ts"
        );
        assert_eq!(of("/work/src/../a.js").unwrap(), "/work/a.js");
        for other in [
            "node:internal/x",
            "evalmachine.<anonymous>",
            "",
            "file:///a%2",
            "file:///%ff",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    #[test]
    fn r7_a_path_without_dots() {
        let of = |path: &str| normal(Path::new(path)).to_string_lossy().into_owned();
        assert_eq!(of("/a/./b/../c"), "/a/c");
        assert_eq!(of("/../a"), "/a");
        assert_eq!(of("a/b/../../c"), "c");
    }

    /// R7: the pattern has every sign that means something in an expression after a `\`, and the encoded one beside it.
    #[test]
    fn r7_the_patterns_of_the_files() {
        let files = [Path::new("/w/a.b/ф 1.ts"), Path::new("/w/c.js")];
        assert_eq!(
            pattern_of(files),
            r"^(?:file://)?(?:/w/a(?:\.|%2E)b/(?:ф|%D1%84)(?:\ |%20)1(?:\.|%2E)ts|/w/c(?:\.|%2E)js)$"
        );
        assert_eq!(
            pattern_of_the_project(Path::new("/w/")),
            r"^(?:file://)?/w/(?!(?:.*/)?node_modules/).*\.[cm]?[jt]sx?$"
        );
    }

    /// R7, RN-56: a mask of the settings as an expression.
    #[test]
    fn r7_rn56_the_pattern_of_a_mask() {
        let of = |mask: &str| pattern_of_a_mask(mask).unwrap();
        assert_eq!(of("**/generated/**"), r"(?:^|/)(?:.*/)?generated/.*$");
        assert_eq!(of("*.spec.ts"), r"(?:^|/)[^/]*(?:\.|%2E)spec(?:\.|%2E)ts$");
        assert_eq!(of(" ./src/a?.ts"), r"(?:^|/)src/a[^/](?:\.|%2E)ts$");
        assert_eq!(pattern_of_a_mask("  "), None);
    }

    #[test]
    fn r7_the_files_of_the_libraries() {
        assert!(is_of_a_library(Path::new("/w/node_modules/a/i.js")));
        assert!(!is_of_a_library(Path::new("/w/my_node_modules/i.js")));
    }
}
