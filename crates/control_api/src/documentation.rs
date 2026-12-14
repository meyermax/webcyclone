//! The documentation for agents in the binary (AG-7; plan of stage 5, decision 4; docs/decisions/0100): every file of
//! `docs/agent` of the repository, put here by the build script of this crate, which walks the directory. `docs.list`,
//! `docs.get` and the resources of the bridge of MCP read only this, so all three give the same text, and nothing of
//! the disk is read when they answer: a path an agent sends is looked up in this list and never opened.
//!
//! - A page is a file of Markdown (`.md`); the other files are the files of the plugins the pages show — examples
//!   and recipes — which `docs.get` gives too.
//! - Paths are from the root of the documentation, with `/`: `README.md`, `recipes/first-command.md`. A link of a
//!   page is relative to the page, as in the repository; [`links`] turns it into such a path.
//! - The reading order of `docs.list` is the order in which the pages are linked, the overview first ([`OVERVIEW`]);
//!   pages no page links come last, by path.
//! - A page is given without its comments for the people who keep it ([`for_agent`]): the parts made from data
//!   (`<!-- made: rules -->`), the steps of a person a recipe runs as a test, that a page is generated (review B of
//!   stage 6, finding 18). The files in the repository keep them.

use std::{
    collections::{BTreeSet, VecDeque},
    sync::LazyLock,
};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::methods::docs::{DocPage, DocsGetAnswer};

include!(concat!(env!("OUT_DIR"), "/agent_docs.rs"));

/// The page an agent reads first, and the one `docs.get` gives without a path.
pub const OVERVIEW: &str = "README.md";

/// Where the documentation is in the repository.
pub const FOLDER: &str = "docs/agent";

/// The URI of a page among the resources of MCP: this and the path.
pub const URI_PREFIX: &str = "webcyclone://docs/";

/// The longest path `docs.get` reads.
pub const LONGEST_PATH: usize = 256;

/// The longest line about a page in `docs.list`, in characters.
pub const LONGEST_ABOUT: usize = 240;

/// The files as an agent reads them: a page without its comments, another file as it is; in the order of [`FILES`].
static SHOWN: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    FILES
        .iter()
        .map(|(path, text)| match is_page(path) {
            true => (*path, for_agent(text)),
            false => (*path, (*text).to_owned()),
        })
        .collect()
});

/// Every file of the documentation as an agent reads it: its path and its text, by path.
pub fn files() -> impl Iterator<Item = (&'static str, &'static str)> {
    SHOWN.iter().map(|(path, text)| (*path, text.as_str()))
}

/// The text of the file at `path` as an agent reads it, when the documentation has it.
pub fn file(path: &str) -> Option<&'static str> {
    SHOWN
        .binary_search_by(|(name, _)| (*name).cmp(path))
        .ok()
        .map(|index| SHOWN[index].1.as_str())
}

/// A page as an agent reads it: without the comments of HTML (`<!-- … -->`) outside of the blocks of code — what the
/// people who keep the page mark there, not for an agent —; a line that was only a comment goes with its end, and of
/// the empty lines left in a row one stays.
pub fn for_agent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut in_code, mut in_comment, mut last_empty) = (false, false, false);
    for line in text.split_inclusive('\n') {
        if !in_comment && line.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        if in_code || (!in_comment && line.trim_start().starts_with("```")) {
            out.push_str(line);
            last_empty = false;
            continue;
        }
        let mut kept = String::new();
        let mut rest = line;
        loop {
            if in_comment {
                match rest.find("-->") {
                    Some(end) => {
                        rest = &rest[end + 3..];
                        in_comment = false;
                    }
                    None => break,
                }
            } else {
                match rest.find("<!--") {
                    Some(start) => {
                        kept.push_str(&rest[..start]);
                        rest = &rest[start + 4..];
                        in_comment = true;
                    }
                    None => {
                        kept.push_str(rest);
                        break;
                    }
                }
            }
        }
        let empty = kept.trim().is_empty();
        if empty && !line.trim().is_empty() {
            // Only a comment: the line goes.
            continue;
        }
        if empty && last_empty {
            continue;
        }
        last_empty = empty;
        out.push_str(&kept);
    }
    out
}

/// The files under the folder at `path` (a link may name a folder: `examples/command/`), by path.
pub fn folder(path: &str) -> Vec<&'static str> {
    let prefix = format!("{}/", path.trim_end_matches('/'));
    FILES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| name.starts_with(&prefix))
        .collect()
}

/// Whether the file is a page: Markdown.
pub fn is_page(path: &str) -> bool {
    path.ends_with(".md")
}

/// The first heading of a page: its title.
pub fn title(text: &str) -> Option<&str> {
    let mut fenced = false;
    for line in text.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if !fenced && let Some(title) = line.strip_prefix("# ") {
            return Some(title.trim());
        }
    }
    None
}

/// What a page is about: the first sentence of its first paragraph of prose after the title — not a notice that it
/// is generated, not a heading, a list, a table, a block of code or a comment — on one line.
pub fn about(text: &str) -> Option<String> {
    let after = text.split_once('\n').map_or("", |(_, rest)| rest);
    let paragraph = after
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .find(|paragraph| {
            !paragraph.starts_with("Generated")
                && !paragraph.starts_with(['#', '-', '*', '|', '>', '`', '<'])
                && !paragraph.starts_with(|first: char| first.is_ascii_digit())
        })?;
    let line: String = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
    let sentence = match line.find(". ") {
        Some(end) => &line[..=end],
        None => line.as_str(),
    };
    if sentence.chars().count() <= LONGEST_ABOUT {
        return Some(sentence.to_owned());
    }
    let mut cut: String = sentence.chars().take(LONGEST_ABOUT - 1).collect();
    if let Some(space) = cut.rfind(' ') {
        cut.truncate(space);
    }
    cut.push('…');
    Some(cut)
}

/// The targets of the links of the page at `page`, as paths from the root of the documentation, in their order; a
/// fragment (`#…`) is dropped. Links to the web and to places of the same page are not here. A link that leads out of
/// the documentation keeps its `..` (`../x.md`): no file has such a path, so the test of the links names it.
pub fn links(page: &str, text: &str) -> Vec<String> {
    let base: Vec<&str> = match page.rsplit_once('/') {
        Some((dir, _)) => dir.split('/').collect(),
        None => Vec::new(),
    };
    let mut found = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut rest = line;
        while let Some(start) = rest.find("](") {
            let after = &rest[start + 2..];
            let Some(end) = after.find(')') else { break };
            let target = after[..end].trim();
            rest = &after[end..];
            let target = target.split_once('#').map_or(target, |(path, _)| path);
            if target.is_empty() || target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            found.push(resolve(&base, target));
        }
    }
    found
}

fn resolve(base: &[&str], target: &str) -> String {
    let mut parts: Vec<&str> = base.to_vec();
    let mut outside = 0;
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    outside += 1;
                }
            }
            part => parts.push(part),
        }
    }
    let mut path = "../".repeat(outside);
    path.push_str(&parts.join("/"));
    path
}

/// The pages in the order of reading: the overview, then each page where it is first linked, then the pages no page
/// links, by path.
pub fn reading_order() -> Vec<&'static str> {
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    if file(OVERVIEW).is_some() {
        queue.push_back(OVERVIEW.to_owned());
        seen.insert(OVERVIEW.to_owned());
    }
    while let Some(path) = queue.pop_front() {
        let Some((name, text)) = FILES.iter().find(|(name, _)| *name == path) else {
            continue;
        };
        order.push(*name);
        for link in links(name, text) {
            if is_page(&link) && file(&link).is_some() && seen.insert(link.clone()) {
                queue.push_back(link);
            }
        }
    }
    for (name, _) in FILES {
        if is_page(name) && !seen.contains(*name) {
            order.push(name);
        }
    }
    order
}

/// The pages for `docs.list` and the resources of MCP, in the order of reading. A page without a heading is named
/// by its path.
pub fn pages() -> Vec<DocPage> {
    reading_order()
        .into_iter()
        .map(|path| {
            let text = file(path).unwrap_or_default();
            DocPage {
                path: path.to_owned(),
                title: title(text).unwrap_or(path).to_owned(),
                about: about(text).unwrap_or_default(),
            }
        })
        .collect()
}

/// Why `path` cannot name a file of the documentation, whatever files it has.
pub fn path_problem(path: &str) -> Option<&'static str> {
    if path.is_empty() {
        return Some("it is empty");
    }
    if path.len() > LONGEST_PATH {
        return Some("it is longer than 256 bytes");
    }
    if path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Some("it has a space, a line break or a control character");
    }
    if path.starts_with('/') || path.starts_with('~') || path.contains(':') {
        return Some("it is absolute; paths are from the root of the documentation");
    }
    if path.contains('\\') {
        return Some("it has `\\`; the parts of a path are joined with `/`");
    }
    if path
        .trim_end_matches('/')
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Some(
            "it has an empty part, `.` or `..`; paths are from the root of the documentation",
        );
    }
    None
}

/// The paths of the documentation nearest to `path`, at most `count`: the same name of a file first, then by how
/// many characters differ.
pub fn nearest(path: &str, count: usize) -> Vec<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut scored: Vec<(bool, usize, &'static str)> = FILES
        .iter()
        .map(|(candidate, _)| {
            let same_name = candidate.rsplit('/').next() == Some(name);
            (!same_name, distance(path, candidate), *candidate)
        })
        .collect();
    scored.sort();
    scored
        .into_iter()
        .take(count)
        .map(|(_, _, candidate)| candidate)
        .collect()
}

/// How many characters to insert, remove or change to make `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let replaced = previous + usize::from(ca != *cb);
            previous = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(previous + 1);
        }
    }
    row[b.len()]
}

fn quoted(paths: &[&str]) -> String {
    let quoted: Vec<String> = paths.iter().map(|path| format!("`{path}`")).collect();
    quoted.join(", ")
}

/// The answer of `docs.get`: the file at `path`, the overview without one.
pub fn get(path: Option<&str>) -> Result<DocsGetAnswer, ApiError> {
    let path = path.unwrap_or(OVERVIEW);
    let place = "docs.get: `path`";
    let inside = folder(path);
    if !inside.is_empty() && file(path).is_none() && path_problem(path).is_none() {
        let shown: Vec<&str> = inside.iter().take(20).copied().collect();
        return Err(ErrorCode::DocsNotFound.error(
            place,
            format!("`{path}` is a folder of the documentation, not a file"),
            "the path of a file",
            format!("get one of its files: {}", quoted(&shown)),
        ));
    }
    if let Some(problem) = path_problem(path) {
        let shown: String = path.chars().take(80).collect();
        return Err(ErrorCode::ControlInvalidParams.error(
            place,
            format!("`{}` is not a path of the documentation: {problem}", shown.escape_debug()),
            "a path from docs.list, from the root of the documentation: `README.md`, `recipes/first-command.md`",
            format!(
                "a link `../errors.md` of a page in `recipes/` is `errors.md`; the nearest paths: {}",
                quoted(&nearest(path, 3))
            ),
        ));
    }
    match file(path) {
        Some(text) => Ok(DocsGetAnswer {
            path: path.to_owned(),
            text: text.to_owned(),
        }),
        None => Err(ErrorCode::DocsNotFound.error(
            place,
            format!("the documentation has no file `{path}`"),
            "a path from docs.list, or a link of a page made a path from the root of the documentation",
            format!(
                "the nearest paths: {}; docs.list lists every page",
                quoted(&nearest(path, 3))
            ),
        )),
    }
}

/// The URI of the resource of MCP of the file at `path`.
pub fn uri(path: &str) -> String {
    format!("{URI_PREFIX}{path}")
}

/// The path of the file a URI of a resource names, when it is one of the documentation.
pub fn path_of(uri: &str) -> Option<&'static str> {
    let path = uri.strip_prefix(URI_PREFIX)?;
    path_problem(path).is_none().then_some(())?;
    FILES
        .binary_search_by(|(name, _)| (*name).cmp(path))
        .ok()
        .map(|index| FILES[index].0)
}

/// The type of a file of the documentation among the resources of MCP.
pub fn mime_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("md") => "text/markdown",
        Some("ts") => "text/typescript",
        Some("toml") => "application/toml",
        Some("json") => "application/json",
        _ => "text/plain",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag7_a_link_is_made_a_path_from_the_root() {
        let text = "See [the errors](../errors.md#codes), [a file](first/src/main.ts), [web](https://x.y/a.md), \
                    [here](#top) and [out](../../x.md).\n```\n[not](a.md)\n```\n";
        assert_eq!(
            links("recipes/a.md", text),
            ["errors.md", "recipes/first/src/main.ts", "../x.md"]
        );
        assert_eq!(links("README.md", "[a](./recipes/b.md)"), ["recipes/b.md"]);
    }

    #[test]
    fn ag7_the_title_and_the_line_about_a_page() {
        let text = "# Recipes\n\nGenerated from the data; do not edit.\n\n## Part\n\nHow to make a plugin \
                    with a command. Then more.\n";
        assert_eq!(title(text), Some("Recipes"));
        assert_eq!(
            about(text).as_deref(),
            Some("How to make a plugin with a command.")
        );
        let long = format!("# T\n\n{}\n", "word ".repeat(100));
        let line = about(&long).unwrap();
        assert!(
            line.chars().count() <= LONGEST_ABOUT && line.ends_with('…'),
            "{line}"
        );
        assert_eq!(about("# T\n"), None);
    }

    #[test]
    fn ag7_sec1_a_path_is_untrusted_input() {
        for path in [
            "",
            "/etc/passwd",
            "~/x.md",
            "../x.md",
            "a/../b.md",
            "./a.md",
            "a//b.md",
            "a\\b.md",
            "C:/x.md",
            "a b.md",
            "a\nb.md",
            "x.md\0",
        ] {
            assert!(path_problem(path).is_some(), "{path:?}");
            let refused = get(Some(path)).unwrap_err();
            assert_eq!(refused.code, "control.invalid-params", "{path:?}");
        }
        assert!(path_problem(&"a".repeat(257)).is_some());
        for path in [
            "README.md",
            "recipes/first-command.md",
            "points/README.md",
            "a/b/c.d.ts",
        ] {
            assert_eq!(path_problem(path), None, "{path}");
        }
    }

    #[test]
    fn ag7_the_nearest_names_put_the_same_file_name_first() {
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("", "ab"), 2);
    }
}
