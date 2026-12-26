//! The links of a Markdown text (L27, LG-080, ED-147): where they are, which of them lead nowhere, and what may stand in one
//! that is written now.

use std::{
    collections::BTreeMap,
    fs,
    ops::Range,
    path::{Component, Path, PathBuf},
};

use super::fences::{Fences, is_in_a_code};
use crate::editor::{
    markdown::{
        addresses::{self, Address},
        html, pieces,
    },
    typing::change::{line_end, line_start},
};

/// More files of a directory than this are not looked at.
const MOST: usize = 2000;
/// The headings of a longer text are not read.
const LONGEST: u64 = 1024 * 1024;

/// What is wrong with a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// There is no such file.
    File,
    /// The text it leads to has no such heading.
    Heading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading,
    Directory,
    File,
}

/// What may stand in a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub kind: Kind,
    pub label: String,
    pub detail: Option<String>,
    /// What is written, in the place of [`Offers::replaced`].
    pub new: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offers {
    pub replaced: Range<usize>,
    pub offers: Vec<Offer>,
}

/// The address that begins at a byte of a line, without `<>`; `None` when no `)` ends the link.
fn target_from(line: &str, from: usize) -> Option<Range<usize>> {
    let start = from + (line[from..].len() - line[from..].trim_start().len());
    let (range, after) = match line[start..].strip_prefix('<') {
        Some(inside) => {
            let end = start + 1 + inside.find('>')?;
            (start + 1..end, end + 1)
        }
        None => {
            let mut depth = 0;
            let end = line[start..].find(|sign: char| {
                match sign {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth < 0 || sign.is_whitespace()
            });
            let end = start + end?;
            (start..end, end)
        }
    };
    let rest = line[after..].trim_start();
    // A title may stand after it.
    let has_an_end = rest.starts_with(')')
        || rest.starts_with(['"', '\'', '(']) && rest[1..].trim_end().contains(')');
    (has_an_end && !range.is_empty()).then_some(range)
}

/// The address of `[name]: address`.
fn of_a_reference(line: &str) -> Option<Range<usize>> {
    let words = line.trim_start();
    if !words.starts_with('[') || words.starts_with("[^") {
        return None;
    }
    let after = line.len() - words.len() + words.find("]:")? + 2;
    let start = after + (line[after..].len() - line[after..].trim_start().len());
    let range = match line[start..].strip_prefix('<') {
        Some(inside) => start + 1..start + 1 + inside.find('>')?,
        None => {
            let end = line[start..].find(char::is_whitespace);
            start..end.map_or(line.len(), |end| start + end)
        }
    };
    (!range.is_empty()).then_some(range)
}

/// The addresses of a line.
fn targets_of(line: &str, is_a_comment: &mut bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    if !*is_a_comment && let Some(range) = of_a_reference(line) {
        return vec![range];
    }
    while at < line.len() {
        let rest = &line[at..];
        if *is_a_comment {
            let Some(end) = rest.find("-->") else {
                break;
            };
            *is_a_comment = false;
            at += end + 3;
        } else if rest.starts_with("<!--") {
            *is_a_comment = true;
            at += 4;
        } else if let Some(rest) = rest.strip_prefix('\\') {
            at += 1 + rest.chars().next().map_or(0, char::len_utf8);
        } else if rest.starts_with('`') {
            let count = rest.len() - rest.trim_start_matches('`').len();
            at += count;
            at += end_of_a_code(&line[at..], count).unwrap_or(0);
        } else if rest.starts_with("](") {
            at += 2;
            if let Some(range) = target_from(line, at) {
                at = range.end;
                found.push(range);
            }
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    found
}

/// How far the code goes that `count` signs began: after as many of them in a row.
fn end_of_a_code(rest: &str, count: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(next) = rest[at..].find('`') {
        let start = at + next;
        let signs = rest[start..].len() - rest[start..].trim_start_matches('`').len();
        at = start + signs;
        if signs == count {
            return Some(at);
        }
    }
    None
}

/// Where the addresses of the links and of the pictures of a text are.
pub fn all(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut fences = Fences::default();
    let mut is_a_comment = false;
    let mut start = html::settings_before(text);
    while start < text.len() {
        let end = line_end(text, start);
        let line = &text[start..end];
        if !fences.has(line) {
            let targets = targets_of(line, &mut is_a_comment).into_iter();
            found.extend(targets.map(|range| start + range.start..start + range.end));
        }
        start = end + 1;
    }
    found
}

/// The names that a link to a text may have after `#`: the headings, and what its tags are called.
fn names_of(text: &str) -> Vec<String> {
    let headings = pieces::outline(text).into_iter();
    let mut names: Vec<String> = headings.map(|heading| heading.name).collect();
    for sign in ["id=\"", "name=\"", "id='", "name='"] {
        let quote = if sign.ends_with('"') { '"' } else { '\'' };
        let parts = text.split(sign).skip(1);
        let of_the_tags = parts.filter_map(|part| part.split_once(quote));
        names.extend(of_the_tags.map(|(name, _)| name.to_lowercase()));
    }
    names
}

fn is_markdown(file: &Path) -> bool {
    let extension = file.extension().and_then(|it| it.to_str());
    extension.is_some_and(|it| ["md", "markdown"].contains(&it.to_ascii_lowercase().as_str()))
}

fn read(file: &Path) -> Option<String> {
    let is_short = fs::metadata(file).is_ok_and(|it| it.is_file() && it.len() <= LONGEST);
    is_short.then(|| fs::read_to_string(file).ok())?
}

/// The heading an address has after `#`, with small letters; not a line of a file, `#L10`.
fn heading_of(target: &str) -> Option<String> {
    let (_, name) = target.split_once('#')?;
    let is_a_line = name
        .strip_prefix('L')
        .is_some_and(|it| it.starts_with(|sign: char| sign.is_ascii_digit()));
    let name = crate::editor::language::documentation::decoded(name)?;
    (!name.is_empty() && !is_a_line).then(|| name.to_lowercase())
}

/// The links of a text in `file` that lead nowhere. What is out of the project is not looked for.
pub fn wrong(text: &str, file: &Path, root: &Path) -> Vec<(Range<usize>, Wrong)> {
    let mut own: Option<Vec<String>> = None;
    let mut others: BTreeMap<PathBuf, Option<Vec<String>>> = BTreeMap::new();
    let mut found = Vec::new();
    for range in all(text) {
        let target = &text[range.clone()];
        let wrong = match addresses::of(target, file, root) {
            Some(Address::Heading(name)) => {
                let names = own.get_or_insert_with(|| names_of(text));
                // GitHub goes to the top of the page.
                let is_there = name == "top" || names.contains(&name.to_lowercase());
                (!is_there).then_some(Wrong::Heading)
            }
            Some(Address::File { file: to, .. }) if !to.exists() => Some(Wrong::File),
            Some(Address::File { file: to, .. }) => {
                let heading = heading_of(target).filter(|_| is_markdown(&to));
                heading.and_then(|heading| {
                    let names = others.entry(to.clone());
                    let names = names.or_insert_with(|| read(&to).map(|text| names_of(&text)));
                    let names = names.as_ref()?;
                    (!names.contains(&heading)).then_some(Wrong::Heading)
                })
            }
            Some(Address::Page(_)) | None => None,
        };
        found.extend(wrong.map(|wrong| (range, wrong)));
    }
    found
}

/// Where a link leads: the file, and the line from zero.
pub fn leads(text: &str, at: usize, file: &Path, root: &Path) -> Option<(PathBuf, u32)> {
    let mut targets = all(text).into_iter();
    let range = targets.find(|range| range.start <= at && at <= range.end)?;
    let target = &text[range];
    match addresses::of(target, file, root)? {
        Address::Page(_) => None,
        Address::Heading(name) => Some((file.to_owned(), pieces::line_of(text, &name)?)),
        Address::File { file, line } => {
            let line = line.or_else(|| {
                let heading = heading_of(target).filter(|_| is_markdown(&file))?;
                pieces::line_of(&read(&file)?, &heading)
            });
            file.is_file().then(|| (file, line.unwrap_or(0)))
        }
    }
}

/// The address the caret is in, also of a link without an end yet.
fn written_at(text: &str, caret: usize) -> Option<Range<usize>> {
    let line = line_start(text, caret);
    let before = &text[line..caret];
    let start = match before.rfind("](") {
        Some(at) => at + 2,
        None => {
            let words = before.trim_start();
            let is_a_reference = words.starts_with('[') && !words.starts_with("[^");
            let after = before.find("]:").filter(|_| is_a_reference)? + 2;
            after + (before[after..].len() - before[after..].trim_start().len())
        }
    };
    let has_angles = before[start..].starts_with('<');
    let start = start + usize::from(has_angles);
    let ends = |sign: char| match has_angles {
        true => sign == '>',
        false => sign.is_whitespace() || sign == ')',
    };
    let is_in_a_word = before[..start].matches('`').count() % 2 == 1;
    if before[start..].contains(ends) || is_in_a_word || is_in_a_code(text, caret) {
        return None;
    }
    let rest = &text[caret..line_end(text, caret)];
    let end = caret + rest.find(ends).unwrap_or(rest.len());
    Some(line + start..end)
}

/// A path as an address has it.
pub fn encoded(path: &str) -> String {
    let mut written = String::with_capacity(path.len());
    for sign in path.chars() {
        match sign {
            ' ' => written.push_str("%20"),
            '%' => written.push_str("%25"),
            '(' => written.push_str("%28"),
            ')' => written.push_str("%29"),
            '<' => written.push_str("%3C"),
            '>' => written.push_str("%3E"),
            '#' => written.push_str("%23"),
            '?' => written.push_str("%3F"),
            _ => written.push(sign),
        }
    }
    written
}

/// How a text in `file` names another file: from its own directory.
pub fn relative(file: &Path, to: &Path) -> Option<String> {
    let folder = file.parent()?;
    let same = folder.components().zip(to.components());
    let same = same.take_while(|(one, other)| one == other).count();
    let up = folder.components().count() - same;
    let down = to.components().skip(same).map(|part| match part {
        Component::Normal(name) => name.to_str().map(encoded),
        _ => None,
    });
    let mut parts = vec!["..".to_owned(); up];
    parts.extend(down.collect::<Option<Vec<String>>>()?);
    Some(parts.join("/"))
}

fn headings(text: &str, sign: &str) -> Vec<Offer> {
    let headings = pieces::outline(text).into_iter();
    let offers = headings.map(|heading| Offer {
        kind: Kind::Heading,
        label: heading.words.trim().to_owned(),
        detail: Some(format!("#{}", heading.name)),
        new: format!("{sign}{}", heading.name),
    });
    offers.collect()
}

/// What may stand at the caret of a text in `file`; `None`: it is in no link.
pub fn offers(text: &str, caret: usize, file: &Path, root: &Path) -> Option<Offers> {
    let range = written_at(text, caret)?;
    let typed = &text[range.start..caret];
    if let Some((path, _)) = typed.split_once('#') {
        let offers = match path.is_empty() {
            true => headings(text, ""),
            false => {
                let Address::File { file, .. } = addresses::of(path, file, root)? else {
                    return None;
                };
                headings(&read(&file).filter(|_| is_markdown(&file))?, "")
            }
        };
        let replaced = range.start + path.len() + 1..range.end;
        return Some(Offers { replaced, offers });
    }
    // A name goes on after the last `/`; what is after the caret up to the next one is a part of it.
    let name = typed.rfind('/').map_or(0, |at| at + 1);
    let directory = match &typed[..name] {
        "" => "./",
        directory => directory,
    };
    let Address::File { file: folder, .. } = addresses::of(directory, file, root)? else {
        return None;
    };
    let is_hidden_wanted = typed[name..].starts_with('.');
    let entries = fs::read_dir(folder).ok()?.flatten().take(MOST);
    let entries = entries.filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let is_shown = is_hidden_wanted || !name.starts_with('.');
        let is_a_directory = fs::metadata(entry.path()).is_ok_and(|it| it.is_dir());
        is_shown.then(|| Offer {
            kind: if is_a_directory {
                Kind::Directory
            } else {
                Kind::File
            },
            new: encoded(&name) + if is_a_directory { "/" } else { "" },
            label: name,
            detail: None,
        })
    });
    let mut offers: Vec<Offer> = entries.collect();
    offers.sort_by_key(|offer| (offer.kind == Kind::File, offer.label.to_lowercase()));
    if typed.is_empty() {
        offers.extend(headings(text, "#"));
    }
    let rest = &text[caret..range.end];
    let end = caret + rest.find(['/', '#']).unwrap_or(rest.len());
    let replaced = range.start + name..end;
    Some(Offers { replaced, offers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(text: &str) -> Vec<&str> {
        all(text).into_iter().map(|range| &text[range]).collect()
    }

    /// L27, LG-080: the addresses of the links, of the pictures and of the references; not the ones in a code, in a
    /// comment or after `\`.
    #[test]
    fn l27_lg080_the_links_of_a_text() {
        for (text, expected) in [
            ("a [b](c.md) ![d](e.png \"t\")", vec!["c.md", "e.png"]),
            ("[a](<b c.md>) [d](e_(f).md)", vec!["b c.md", "e_(f).md"]),
            ("[![a](b.svg)](c.md)", vec!["b.svg", "c.md"]),
            ("[a]: b.md \"t\"\n  [c]: <d e>", vec!["b.md", "d e"]),
            ("[^1]: b.md\n[a](b c.md)\n[a](\n[a]()", vec![]),
            ("`[a](b)` ``c ` [a](b)`` \\[a\\](b) ` [a](c)", vec!["c"]),
            (
                "```\n[a](b)\n```\n<!-- [a](b)\n[a](b) --> [a](c)",
                vec!["c"],
            ),
            ("---\na: [b](c)\n---\n[a](d)", vec!["d"]),
        ] {
            assert_eq!(targets(text), expected, "{text}");
        }
    }

    fn project() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("docs/a b")).unwrap();
        for (path, text) in [
            ("README.md", "# Read me\n"),
            (
                "docs/guide.md",
                "# One\n\n## Two words\n\n<a name=\"Own\"></a>\n",
            ),
            ("docs/.hidden", ""),
            ("docs/x-y.png", ""),
        ] {
            fs::write(root.path().join(path), text).unwrap();
        }
        root
    }

    /// L27, LG-080: a link without its file or its heading is wrong; pages and what is out of the project are not looked at.
    #[test]
    fn l27_lg080_the_links_that_lead_nowhere() {
        let root = project();
        let file = root.path().join("docs/page.md");
        let wrong = |target: &str| {
            let text = format!("# Here\n\n[a]({target})\n");
            let mut found = wrong(&text, &file, root.path()).into_iter();
            found.next().map(|(range, wrong)| {
                assert_eq!(&text[range], target);
                wrong
            })
        };
        for target in [
            "guide.md",
            "./guide.md#two-words",
            "guide.md#Two-Words",
            "guide.md#own",
            // A line of it, not a heading.
            "guide.md#L4",
            "../README.md",
            "/README.md#read-me",
            "x-y.png",
            "a%20b/",
            "x-y.png#L10",
            "#here",
            "#top",
            "https://example.com/no",
            "mailto:a@b.c",
            "../../out.md",
        ] {
            assert_eq!(wrong(target), None, "{target}");
        }
        for (target, expected) in [
            ("no.md", Wrong::File),
            ("/guide.md", Wrong::File),
            ("no.md#here", Wrong::File),
            ("guide.md#three", Wrong::Heading),
            ("#there", Wrong::Heading),
        ] {
            assert_eq!(wrong(target), Some(expected), "{target}");
        }
    }

    /// L27, LG-080: a link leads to a line: of its heading, of `#L10`, or the first one.
    #[test]
    fn l27_lg080_where_a_link_leads() {
        let root = project();
        let file = root.path().join("docs/page.md");
        let leads = |target: &str| {
            let text = format!("---\nx: y\n---\n\n[a]({target})\n\n# Here\n");
            leads(&text, text.find(target).unwrap() + 1, &file, root.path())
        };
        let guide = root.path().join("docs/guide.md");
        assert_eq!(leads("guide.md"), Some((guide.clone(), 0)));
        assert_eq!(leads("guide.md#two-words"), Some((guide.clone(), 2)));
        assert_eq!(leads("guide.md#L4"), Some((guide, 3)));
        assert_eq!(leads("#here"), Some((file.clone(), 6)));
        assert_eq!(leads("no.md"), None);
        assert_eq!(leads("https://a.b"), None);
    }

    /// L27, LG-080: in a link the files of a directory and the headings are offered, the hidden ones after a dot.
    #[test]
    fn l27_lg080_what_may_stand_in_a_link() {
        let root = project();
        let file = root.path().join("docs/page.md");
        let offered = |marked: &str| {
            let caret = marked.find('‸').unwrap();
            let text = marked.replace('‸', "");
            offers(&text, caret, &file, root.path()).map(|found| {
                let new = found.offers.into_iter().map(|offer| offer.new);
                (text[found.replaced].to_owned(), new.collect::<Vec<_>>())
            })
        };
        let of = |replaced: &str, new: &[&str]| {
            let new = new.iter().map(|it| (*it).to_owned()).collect();
            Some((replaced.to_owned(), new))
        };
        assert_eq!(
            offered("# Here\n[a](‸)"),
            of("", &["a%20b/", "guide.md", "x-y.png", "#here"])
        );
        assert_eq!(
            offered("[a](gu‸x.md)"),
            of("gux.md", &["a%20b/", "guide.md", "x-y.png"])
        );
        assert_eq!(
            offered("[a](../‸docs/b)"),
            of("docs", &["docs/", "README.md"])
        );
        assert_eq!(offered("[a](.h‸").unwrap().1.len(), 4);
        assert_eq!(offered("[a](guide.md#t‸)"), of("t", &["one", "two-words"]));
        assert_eq!(offered("# Here\n\n[a]: #‸"), of("", &["here"]));
        for nowhere in [
            "a‸",
            "[a](b c‸)",
            "[a](b)‸",
            "`[a](‸)`",
            "```\n[a](‸)\n```",
            "[a](x-y.png#‸)",
        ] {
            assert_eq!(offered(nowhere), None, "{nowhere}");
        }
    }

    /// L27, ED-147: a file is named from the directory of the text.
    #[test]
    fn l27_ed147_the_name_of_a_file() {
        let named = |to: &str| relative(Path::new("/p/docs/a.md"), Path::new(to));
        assert_eq!(
            named("/p/docs/b (1).png").as_deref(),
            Some("b%20%281%29.png")
        );
        assert_eq!(named("/p/x/b.md").as_deref(), Some("../x/b.md"));
        assert_eq!(named("/p/docs/x/b.md").as_deref(), Some("x/b.md"));
    }
}
