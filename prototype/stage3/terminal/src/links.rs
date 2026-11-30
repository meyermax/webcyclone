//! Paths and links in the text of the terminal (RUN-3): what is found in a line, and which file a path
//! names. The search is in the text only; whether the file exists is asked of the disk later, off the
//! thread that draws (AR-4).

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Url(String),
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

static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:https?|ftp|file)://[^\s<>"'`{}|\\^]+"#).expect("the pattern of a URL")
});

/// A path: absolute, `~/`, `./`, `../`, with directories, or a file name with an extension; then a line
/// and a column as `:12:5`, `:12`, `(12,5)` (tsc) or `, line 12` (Python).
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?P<path>
            (?:~|\.{1,2})?/(?:[\w@.+\-\[\]]+/)*[\w@.+\-\[\]]+   # /a/b, ~/a, ./a, ../a
          | (?:[\w@+\-][\w@.+\-]*/)+[\w@.+\-\[\]]+             # a/b/c
          | [\w@+\-][\w@+\-]*(?:\.[\w\-]+)*\.[A-Za-z][A-Za-z0-9]{0,7}  # name.ext
        )
        (?:
            \((?P<l1>\d+),(?P<c1>\d+)\)
          | :(?P<l2>\d+)(?::(?P<c2>\d+))?
          | ,\ line\ (?P<l3>\d+)
        )?",
    )
    .expect("the pattern of a path")
});

/// The lines of the stylish format of ESLint under the path of a file: `  12:5  error  …`.
static ESLINT_ROW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s+(?P<line>\d+):(?P<column>\d+)\s+(?:error|warning)\s").expect("the pattern")
});

/// Everything that looks like a link or a path in `line`. URLs win over paths inside them.
pub fn find(line: &str) -> Vec<Found> {
    let mut found = Vec::new();
    for url in URL.find_iter(line) {
        let text = trim_url(url.as_str());
        found.push(Found {
            start: url.start(),
            end: url.start() + text.len(),
            target: Target::Url(text.to_owned()),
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
        let number = |a: &str, b: &str, c: &str| {
            [a, b, c]
                .iter()
                .find_map(|name| captures.name(name))
                .and_then(|value| value.as_str().parse().ok())
        };
        let (path, end) = trim_path(
            path,
            whole.end(),
            captures.name("l1").is_some() || captures.name("l2").is_some(),
        );
        found.push(Found {
            start: whole.start(),
            end,
            target: Target::File {
                path: path.to_owned(),
                line: number("l1", "l2", "l3"),
                column: number("c1", "c2", "c2"),
            },
        });
    }
    found.sort_by_key(|link| link.start);
    found
}

/// A row of the stylish format of ESLint takes the file from the nearest path above it.
pub fn eslint_row(line: &str, file_above: &str) -> Option<Found> {
    let captures = ESLINT_ROW.captures(line)?;
    let (start, end) = {
        let line_match = captures.name("line")?;
        (line_match.start(), captures.name("column")?.end())
    };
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

/// The file a path names: absolute as it is, `~/` from the home directory, a relative one from the first
/// of `directories` where it exists. Reads the disk.
pub fn resolve(path: &str, directories: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    let path = path.strip_prefix("file://").unwrap_or(path);
    if let Some(rest) = path.strip_prefix("~/") {
        let file = home?.join(rest);
        return file.exists().then_some(file);
    }
    let path = Path::new(path);
    if path.is_absolute() {
        return path.exists().then(|| path.to_owned());
    }
    directories
        .iter()
        .map(|directory| directory.join(path))
        .find(|file| file.exists())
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
            [Target::Url("file:///Users/x/p/main.mjs:3:7".into())]
        );
        assert_eq!(
            targets("    at node:internal/main/run_main_module:28:49"),
            []
        );
        assert_eq!(
            targets("FAIL src/sum.test.ts"),
            [file("src/sum.test.ts", None, None)]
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
    }

    #[test]
    fn run3_urls_and_words_that_are_not_paths() {
        assert_eq!(
            targets("see https://example.com/a_(b)/c?x=1, then."),
            [Target::Url("https://example.com/a_(b)/c?x=1".into())]
        );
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
    }
}
