//! What Structure and File Structure show of Markdown, of styles and of markup (L23, LG-066, docs/decisions/0207): the
//! headings, the rules, the elements. No server is asked: the editor reads such a text for its folds and breadcrumbs.

use std::ops::Range;

use webcyclone_core::api::{
    languages::{DocumentSymbol, SymbolKind},
    positions::Lines,
};

use crate::editor::{
    code_view::breadcrumbs::title,
    structure::{ScopeKind, Structure},
};

pub const LANGUAGES: [&str; 10] = [
    "markdown", "css", "scss", "less", "postcss", "html", "vue", "svelte", "astro", "xml",
];

/// More of them nobody reads.
const MOST: usize = 5_000;

pub fn symbols(language: &str, text: &str) -> Vec<DocumentSymbol> {
    match language {
        "markdown" => headings(text),
        _ => scopes(language, text),
    }
}

fn scopes(language: &str, text: &str) -> Vec<DocumentSymbol> {
    let structure = Structure::of(language, text);
    let lines = Lines::new(text);
    // Where the parts end that the next one may be in.
    let mut around: Vec<usize> = Vec::new();
    let found = structure.scopes_in(text, 0..text.len() + 1);
    let found = found.filter(|scope| scope.is_named && !matches!(scope.kind, ScopeKind::Object));
    let symbols = found.take(MOST).map(|scope| {
        around.retain(|end| *end >= scope.range.end);
        let depth = around.len() as u32;
        around.push(scope.range.end);
        let range = scope.range.start.min(scope.name.start)..scope.range.end.max(scope.name.end);
        DocumentSymbol {
            name: title(&structure, text, &scope),
            detail: None,
            kind: match scope.kind {
                ScopeKind::Function => SymbolKind::Function,
                ScopeKind::Interface => SymbolKind::Interface,
                ScopeKind::Enum => SymbolKind::Enum,
                ScopeKind::Element | ScopeKind::Object => SymbolKind::Property,
                ScopeKind::Class | ScopeKind::Rule | ScopeKind::Namespace => SymbolKind::Class,
            },
            depth,
            range: lines.range(text, range),
            selection: lines.range(text, scope.name.clone()),
        }
    });
    symbols.collect()
}

/// A heading: its level from one, its words, its line.
struct Heading {
    level: usize,
    name: String,
    range: Range<usize>,
}

fn headings(text: &str) -> Vec<DocumentSymbol> {
    let mut found: Vec<Heading> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut before: Range<usize> = 0..0;
    let mut at = 0;
    // The settings before a text, between lines of `---`.
    if let Some(rest) = text.strip_prefix("---\n") {
        at = rest.find("\n---").map_or(0, |end| end + 8);
    }
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |feed| at + feed);
        let line = at..end;
        at = end + 1;
        let content = text[line.clone()].trim_end();
        let words = content.trim_start();
        let mut marks = ["```", "~~~"].into_iter();
        if let Some(mark) = fence {
            if words.starts_with(mark) {
                fence = None;
            }
            continue;
        }
        if let Some(mark) = marks.find(|mark| words.starts_with(mark)) {
            fence = Some(mark);
            before = 0..0;
            continue;
        }
        let level = content.bytes().take_while(|byte| *byte == b'#').count();
        let is_one = (1..=6).contains(&level) && content[level..].starts_with([' ', '\t']);
        let underlined = [('=', 1), ('-', 2)].into_iter().find(|(sign, _)| {
            !words.is_empty() && words.chars().all(|own| own == *sign) && !before.is_empty()
        });
        if is_one {
            let name = plain(content[level..].trim().trim_end_matches('#').trim_end());
            found.push(Heading {
                level,
                name,
                range: line.start..line.start + content.len(),
            });
            before = 0..0;
        } else if let Some((_, level)) = underlined {
            found.push(Heading {
                level,
                name: plain(text[before.clone()].trim()),
                range: before.clone(),
            });
            before = 0..0;
        } else {
            // A list, a quote and a table are no words of a heading.
            let is_text = !words.is_empty() && !words.starts_with(['-', '*', '>', '|', '+', '#']);
            before = if is_text {
                line.start..line.start + content.len()
            } else {
                0..0
            };
        }
    }
    let lines = Lines::new(text);
    let mut around: Vec<usize> = Vec::new();
    let ends: Vec<usize> = found
        .iter()
        .enumerate()
        .map(|(number, heading)| {
            let mut next = found[number + 1..].iter();
            let next = next.find(|next| next.level <= heading.level);
            next.map_or(text.len(), |next| next.range.start)
        })
        .collect();
    let symbols = found
        .into_iter()
        .zip(ends)
        .take(MOST)
        .map(|(heading, end)| {
            around.retain(|level| *level < heading.level);
            let depth = around.len() as u32;
            around.push(heading.level);
            DocumentSymbol {
                name: heading.name,
                detail: None,
                kind: SymbolKind::Text,
                depth,
                range: lines.range(text, heading.range.start..end),
                selection: lines.range(text, heading.range),
            }
        });
    symbols.collect()
}

/// The words of a heading without the marks of Markdown: `**bold**`, `` `code` ``, `[words](address)`.
fn plain(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find(['*', '`', '[', ']']) {
        out.push_str(&rest[..at]);
        let behind = &rest[at + 1..];
        // The address of a link.
        let address = behind
            .strip_prefix('(')
            .filter(|_| rest[at..].starts_with(']'));
        rest = match address.and_then(|address| address.split_once(')')) {
            Some((_, rest)) => rest,
            None => behind,
        };
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(language: &str, text: &str) -> Vec<(u32, String, u32, u32)> {
        let symbols = symbols(language, text).into_iter();
        symbols
            .map(|one| {
                (
                    one.depth,
                    one.name,
                    one.range.start.line,
                    one.range.end.line,
                )
            })
            .collect()
    }

    /// LG-066: the headings of Markdown, one in another by their levels.
    #[test]
    fn l23_lg066_the_headings_of_markdown() {
        let text = "---\nname: x\n---\n# One **two** `three`\n```\n# no\n```\n### [Deep](a#b) ##\n## Side\nUnder\n===\n- item\n---\n#none\n";
        let of = |depth, name: &str, start, end| (depth, name.to_owned(), start, end);
        assert_eq!(
            shown("markdown", text),
            [
                of(0, "One two three", 3, 9),
                of(1, "Deep", 7, 8),
                of(1, "Side", 8, 9),
                of(0, "Under", 9, 14),
            ]
        );
        assert!(shown("markdown", "").is_empty());
    }

    /// LG-066: the rules of a style, also in each other, and the elements of a page with its functions.
    #[test]
    fn l23_lg066_the_parts_of_styles_and_of_markup() {
        let names = |language: &str, text: &str| -> Vec<(u32, String)> {
            let shown = shown(language, text).into_iter();
            shown.map(|(depth, name, ..)| (depth, name)).collect()
        };
        let of = |depth, name: &str| (depth, name.to_owned());
        assert_eq!(
            names(
                "scss",
                ".a {\n  color: red;\n  &:hover { color: blue; }\n}\n.b, .c {}\n"
            ),
            [of(0, ".a"), of(1, "&:hover"), of(0, ".b, .c")]
        );
        let page = "<body>\n  <div id=\"main\" class=\"wide\"><p>a</p></div>\n</body>\n";
        assert_eq!(
            names("html", page),
            [of(0, "body"), of(1, "div#main.wide"), of(2, "p")]
        );
        let component =
            "<template>\n  <Card />\n</template>\n<script>\nfunction go() {}\n</script>\n";
        assert_eq!(
            names("vue", component),
            [
                of(0, "template"),
                of(1, "Card"),
                of(0, "script"),
                of(1, "go()")
            ]
        );
    }
}
