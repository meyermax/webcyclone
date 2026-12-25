//! Paths and links in the text of the terminal (RUN-3): what is found in a line, and which file of the
//! project a path names. The search is in the text only; whether the file exists the view asks the core in the
//! background (`project.read-directory`), with a limit (AR-4), and underlines the path after the answer.
//!
//! The rule (report of the probe of the terminal, "Правило путей и ссылок"): OSC 8 of the cell first, then a
//! URL, then a path with a place — `:12:5`, `:12`, `(12,5)` of tsc, `, line 12` of Python; a row of the
//! stylish format of ESLint takes the file from the nearest line above that is only an absolute path. A
//! relative path is looked for in the directory of the group in the foreground when the line was written,
//! then in the one of the shell, then in the root of the project.

use std::{
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `http`, `https` or `mailto`: the core opens it with the system (`system.open-url`).
    Url(String),
    /// A path as it is written, with a line and a column from 1.
    File {
        path: String,
        line: Option<u32>,
        column: Option<u32>,
    },
}

/// A link in a line: byte offsets of the text that is underlined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub target: Target,
}

/// A file of the project at a place, as `editor.open-file` takes it: the path from the root, the line and the
/// column from 0. The column of the output is in UTF-16 already: tsc, ESLint and node count so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: Option<u32>,
    pub character: Option<u32>,
}

static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:https?://|file://|mailto:|ws://)[^\s<>"'`{}|\\^]+"#)
        .expect("the pattern of a URL")
});

/// A path: absolute, `~/`, `./`, `../`, with directories, or a file name with an extension; then a line
/// and a column as `:12:5`, `:12`, `(12,5)` (tsc) or `, line 12` (Python).
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
        (?P<path>
            (?:~|\.{1,2})?/(?:[\w@.+\-\[\]]+/)*[\w@.+\-\[\]]+   # /a/b, ~/a, ./a, ../a
          | (?:[\w@+\-][\w@.+\-]*/)+[\w@.+\-\[\]]+             # a/b/c
          | [\w@+\-][\w@+\-]*(?:\.[\w\-]+)*\.[A-Za-z][A-Za-z0-9]{0,7}  # name.ext
        )
        (?:
            \((?P<l1>\d+),(?P<c1>\d+)\)
          | :(?P<l2>\d+)(?::(?P<c2>\d+))?
          | "?,\ line\ (?P<l3>\d+)
        )?"#,
    )
    .expect("the pattern of a path")
});

/// The lines of the stylish format of ESLint under the path of a file: `  12:5  error  …`.
static ESLINT_ROW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s+(?P<line>\d+):(?P<column>\d+)\s+(?:error|warning)\s").expect("the pattern")
});

/// Whether a URL is the address that Node.js writes when it lets a debugger in: `Debugger listening on
/// ws://127.0.0.1:9229/04e8be6a-…`. The debugger attaches to it (R12, RN-34).
pub fn is_an_inspector(url: &str) -> bool {
    let place = url
        .strip_prefix("ws://")
        .and_then(|rest| rest.split_once('/'));
    let host = place.and_then(|(place, _)| place.rsplit_once(':'));
    host.is_some_and(|(host, port)| {
        let is_here = matches!(host, "127.0.0.1" | "localhost" | "0.0.0.0" | "[::1]");
        is_here && port.parse::<u16>().is_ok()
    })
}

/// Everything that looks like a link or a path in `line`. URLs win over paths inside them.
pub fn find(line: &str) -> Vec<Found> {
    let mut found = Vec::new();
    for url in URL.find_iter(line) {
        let text = trim_url(url.as_str());
        found.push(Found {
            start: url.start(),
            end: url.start() + text.len(),
            target: osc8(text),
        });
    }
    for captures in PATH.captures_iter(line) {
        let whole = captures.get(0).expect("the match");
        if found
            .iter()
            .any(|link| whole.start() < link.end && link.start < whole.end())
        {
            continue;
        }
        let path = captures.name("path").expect("the path").as_str();
        // `node:internal/…`, `webpack:///…`: schemes are not files.
        if line[..whole.start()].ends_with(':') && !path.starts_with('/') {
            continue;
        }
        // Version numbers, `1.2.3`, and plain words with dots are not paths.
        if path.chars().all(|c| c.is_ascii_digit() || c == '.') {
            continue;
        }
        let number = |names: [&str; 3]| {
            names
                .iter()
                .find_map(|name| captures.name(name))
                .and_then(|value| value.as_str().parse().ok())
        };
        let has_position = captures.name("l1").is_some() || captures.name("l2").is_some();
        let (path, end) = trim_path(path, whole.end(), has_position);
        found.push(Found {
            start: whole.start(),
            end,
            target: Target::File {
                path: path.to_owned(),
                line: number(["l1", "l2", "l3"]),
                column: number(["c1", "c2", "c2"]),
            },
        });
    }
    found.sort_by_key(|link| link.start);
    found
}

/// What a link of OSC 8 or a URL in the text opens: a `file://` URL is a file, `:12:5` at its end a place.
pub fn osc8(uri: &str) -> Target {
    let Some(rest) = uri.strip_prefix("file://") else {
        return Target::Url(uri.to_owned());
    };
    // `file://host/path`: the host of this machine is empty or `localhost`.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decoded(path);
    match find(&decoded).into_iter().next() {
        // The whole path with its place; a name with a space is a path as it is.
        Some(Found {
            start: 0,
            end,
            target: Target::File { path, line, column },
        }) if end == decoded.len() => Target::File { path, line, column },
        _ => Target::File {
            path: decoded,
            line: None,
            column: None,
        },
    }
}

/// `%20` and the like of a path in a URL.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Whether the system opens the link (`system.open-url` takes these schemes only).
pub fn is_opened_by_the_system(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

/// A row of the stylish format of ESLint takes the file from the nearest path above it.
pub fn eslint_row(line: &str, file_above: &str) -> Option<Found> {
    let captures = ESLINT_ROW.captures(line)?;
    let start = captures.name("line")?.start();
    let end = captures.name("column")?.end();
    Some(Found {
        start,
        end,
        target: Target::File {
            path: file_above.trim().to_owned(),
            line: captures["line"].parse().ok(),
            column: captures["column"].parse().ok(),
        },
    })
}

fn trim_url(url: &str) -> &str {
    let mut end = url.len();
    loop {
        let text = &url[..end];
        let Some(last) = text.chars().last() else {
            break;
        };
        let unbalanced = |open: char, close: char| {
            last == close && text.matches(open).count() < text.matches(close).count()
        };
        if ".,;:!?'\"".contains(last) || unbalanced('(', ')') || unbalanced('[', ']') {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    &url[..end]
}

/// A path at the end of a sentence loses its dot; a path in brackets loses the bracket.
fn trim_path(path: &str, end: usize, has_position: bool) -> (&str, usize) {
    if has_position {
        return (path, end);
    }
    let trimmed = path.trim_end_matches(['.', ']']);
    (trimmed, end - (path.len() - trimmed.len()))
}

/// The files a path may name, in the order they are tried: absolute as it is, `~/` from the home directory,
/// relative from each of `directories` and then from `root`. The files of the project come first, by their paths from the
/// root; the ones out of it have their whole paths (R19, docs/decisions/0202).
pub fn candidates(
    path: &str,
    directories: &[PathBuf],
    root: &Path,
    home: Option<&Path>,
) -> Vec<String> {
    let path = Path::new(path);
    let absolute: Vec<PathBuf> = if let Ok(rest) = path.strip_prefix("~") {
        home.map(|home| home.join(rest)).into_iter().collect()
    } else if path.is_absolute() {
        vec![path.to_owned()]
    } else {
        let from = directories.iter().map(PathBuf::as_path).chain([root]);
        from.map(|directory| directory.join(path)).collect()
    };
    let (mut names, mut outside): (Vec<String>, Vec<String>) = Default::default();
    for file in absolute {
        let (into, name) = match in_project(&file, root) {
            Some(name) => (&mut names, name),
            None => {
                let file = normalized(&file);
                if file == normalized(root) {
                    continue;
                }
                (&mut outside, file.to_string_lossy().into_owned())
            }
        };
        if !into.contains(&name) {
            into.push(name);
        }
    }
    names.extend(outside);
    names
}

/// The path of a file from the root of the project, `None` for a file outside of it and for the root itself.
pub fn in_project(file: &Path, root: &Path) -> Option<String> {
    let file = normalized(file);
    let relative = file.strip_prefix(normalized(root)).ok()?;
    let name = relative.to_string_lossy().replace('\\', "/");
    (!name.is_empty()).then_some(name)
}

/// `..` and `.` taken out, without the disk.
fn normalized(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// The place `editor.open-file` opens for a file of the project and the position the output gave.
pub fn place(path: String, line: Option<u32>, column: Option<u32>) -> Place {
    Place {
        path,
        line: line.map(|line| line.saturating_sub(1)),
        character: line.and(column).map(|column| column.saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, line: Option<u32>, column: Option<u32>) -> Target {
        Target::File {
            path: path.to_owned(),
            line,
            column,
        }
    }

    fn targets(line: &str) -> Vec<Target> {
        find(line).into_iter().map(|link| link.target).collect()
    }

    #[test]
    fn run3_tsc_both_formats() {
        assert_eq!(
            targets("src/app.ts(12,5): error TS2322: Type 'string' is not assignable"),
            [file("src/app.ts", Some(12), Some(5))]
        );
        assert_eq!(
            targets("src/app.ts:12:5 - error TS2322: Type 'string'"),
            [file("src/app.ts", Some(12), Some(5))]
        );
    }

    #[test]
    fn run3_node_and_jest_traces() {
        assert_eq!(
            targets("    at Object.<anonymous> (/Users/x/p/src/sum.test.js:5:13)"),
            [file("/Users/x/p/src/sum.test.js", Some(5), Some(13))]
        );
        assert_eq!(
            targets("    at async run (file:///Users/x/p/main.mjs:3:7)"),
            [file("/Users/x/p/main.mjs", Some(3), Some(7))]
        );
        assert_eq!(
            targets("    at node:internal/main/run_main_module:28:49"),
            []
        );
        assert_eq!(
            targets("FAIL src/sum.test.ts"),
            [file("src/sum.test.ts", None, None)]
        );
        assert_eq!(
            targets("  File \"tool.py\", line 7, in <module>"),
            [file("tool.py", Some(7), None)]
        );
    }

    #[test]
    fn run3_eslint_stylish_rows_take_the_file_above() {
        assert_eq!(
            targets("/Users/x/p/src/a.js"),
            [file("/Users/x/p/src/a.js", None, None)]
        );
        let row = eslint_row(
            "  12:5  error  'x' is defined but never used  no-unused-vars",
            "/Users/x/p/src/a.js",
        );
        assert_eq!(
            row.map(|r| r.target),
            Some(file("/Users/x/p/src/a.js", Some(12), Some(5)))
        );
        assert_eq!(eslint_row("12:5 error", "/a"), None, "not indented");
    }

    #[test]
    fn run3_urls_and_words_that_are_not_paths() {
        assert_eq!(
            targets("see https://example.com/a_(b)/c?x=1, then."),
            [Target::Url("https://example.com/a_(b)/c?x=1".into())]
        );
        assert_eq!(
            targets("write to mailto:a@example.org."),
            [Target::Url("mailto:a@example.org".into())]
        );
        let inspector = "ws://127.0.0.1:9229/04e8be6a-88d6-415d";
        assert_eq!(
            targets(&format!("Debugger listening on {inspector}")),
            [Target::Url(inspector.into())]
        );
        assert!(is_an_inspector(inspector));
        for other in [
            "ws://example.com:9229/a",
            "http://127.0.0.1:9229/a",
            "ws://localhost/a",
        ] {
            assert!(!is_an_inspector(other), "{other}");
        }
        assert_eq!(targets("version 1.2.3 is out"), []);
        assert_eq!(targets("added 12 packages in 1.5s"), []);
        assert_eq!(
            targets("edit package.json."),
            [file("package.json", None, None)]
        );
        assert_eq!(
            targets("~/notes/a.md:3"),
            [file("~/notes/a.md", Some(3), None)]
        );
        assert_eq!(
            targets("../lib/x.ts:1:2"),
            [file("../lib/x.ts", Some(1), Some(2))]
        );
        assert!(is_opened_by_the_system("HTTPS://example.org"));
        assert!(!is_opened_by_the_system("ftp://example.org"));
        assert_eq!(
            osc8("file://localhost/Users/x/my%20file.ts"),
            file("/Users/x/my file.ts", None, None)
        );
    }

    /// RUN-3, R19: a relative path is tried from the directory of the line, then the shell's, then the root; the files of
    /// the project come before the ones out of it.
    #[test]
    fn run3_r19_the_files_a_path_may_name() {
        let root = Path::new("/project");
        let directories = [PathBuf::from("/project/sub"), PathBuf::from("/tmp")];
        assert_eq!(
            candidates("src/a.ts", &directories, root, None),
            ["sub/src/a.ts", "src/a.ts", "/tmp/src/a.ts"]
        );
        assert_eq!(
            candidates("../a.ts", &directories, root, None),
            ["a.ts", "/a.ts"],
            "from /project/sub; /tmp/../a.ts and /project/../a.ts are one file"
        );
        assert_eq!(
            candidates("/project/./b/../c.ts", &[], root, None),
            ["c.ts"]
        );
        assert_eq!(candidates("/etc/hosts", &[], root, None), ["/etc/hosts"]);
        assert_eq!(
            candidates("~/x.ts", &[], root, Some(Path::new("/Users/me"))),
            ["/Users/me/x.ts"]
        );
        assert!(candidates("/project", &[], root, None).is_empty());
        assert_eq!(in_project(Path::new("/project"), root), None);
        assert_eq!(
            place("a.ts".into(), Some(12), Some(5)),
            Place {
                path: "a.ts".into(),
                line: Some(11),
                character: Some(4)
            }
        );
        assert_eq!(place("a.ts".into(), None, Some(5)).character, None);
    }
}
