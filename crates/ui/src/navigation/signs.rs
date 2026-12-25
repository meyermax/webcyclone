//! What a row of a symbol says besides its name (NV-86, N37, docs/decisions/0186): the color of version control when the
//! lines of the symbol are others than in its base, a lock when it is private or protected, and the whole declaration for
//! a pointer over the row. The contract has none of it: the program reads it from the text and from the marks of the
//! editor, so every language has it.

use std::ops::Range;

use rune::El;
use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        languages::{DocumentSymbol, SymbolKind},
        positions::Lines,
        vcs::FileState,
    },
    line_changes::{Group, Kind},
};
use webcyclone_view_api::Look;

use super::{
    STRUCTURE,
    symbols::{SymbolTree, Visibility},
};
use crate::{icons, tool_windows::status_color, window::State};

/// How many bytes of a declaration are shown at most.
const LONGEST: usize = 400;
/// The size of a lock.
const LOCK: f32 = 12.;

/// What a row of a symbol says besides its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signs {
    /// What its lines are against the base of version control; `None`: the same.
    pub change: Option<FileState>,
    pub visibility: Visibility,
    /// The declaration without its body; empty: there is nothing to say.
    pub declaration: String,
}

impl Signs {
    pub fn of(tree: &SymbolTree, index: usize, groups: &[Group]) -> Self {
        let range = tree.symbol(index).range;
        let lines = range.start.line as usize..range.end.line as usize + 1;
        // The lines of a member from above are of another document.
        let is_own = index < tree.own();
        Self {
            change: is_own.then(|| change_of(groups, lines)).flatten(),
            visibility: tree.visibility(index),
            declaration: tree.declaration(index).to_owned(),
        }
    }

    /// The color of the name.
    pub fn color(&self, look: &Look) -> Option<rune::Color> {
        self.change.map(|change| status_color(change, look))
    }

    /// The lock of what not everybody sees, with its key.
    pub fn lock(&self, look: &Look, key: String) -> Option<El> {
        let (name, color) = match self.visibility {
            Visibility::Public => return None,
            Visibility::Protected => (t!("structure.protected"), Some(look.muted())),
            Visibility::Private => (t!("structure.private"), None),
        };
        let lock = icons::picture(&Icon::Action(ActionIcon::Locked));
        let lock = lock.element(look.dark, LOCK, color);
        Some(lock.key(key).role("img").label(name.into_owned()))
    }

    /// A row that says the whole declaration to a pointer over it.
    pub fn told(&self, row: El) -> El {
        match self.declaration.is_empty() {
            true => row,
            false => row.help(self.declaration.clone()),
        }
    }
}

/// The signs of a row of a tool window: only the window Structure has some.
pub(crate) fn of_row(s: &State, window: &str, id: &str) -> Option<Signs> {
    if window != STRUCTURE {
        return None;
    }
    let (path, tree) = s.navigation.structure.as_ref()?.shown_symbols()?;
    Some(Signs::of(&tree, tree.find(id)?, groups_of(s, &path)))
}

/// The changed lines of an open document.
pub(super) fn groups_of<'a>(s: &'a State, path: &str) -> &'a [Group] {
    let tab = s.editor.tabs.iter().find(|tab| tab.name == path);
    tab.map_or(&[], |tab| tab.changes.groups())
}

/// What the lines of a symbol are: all of them are new, or some of them changed.
fn change_of(groups: &[Group], lines: Range<usize>) -> Option<FileState> {
    let first = groups.partition_point(|group| group.new.end <= lines.start);
    let there = groups[first..].iter();
    let mut there = there.take_while(|group| group.new.start < lines.end);
    let group = there.next()?;
    let is_new =
        group.kind() == Kind::Added && group.new.start <= lines.start && lines.end <= group.new.end;
    Some(match is_new {
        true => FileState::Added,
        false => FileState::Modified,
    })
}

/// The declarations of the symbols of a text, without their bodies.
pub(super) fn declarations(symbols: &[DocumentSymbol], text: &str) -> Vec<String> {
    let lines = Lines::new(text);
    let of = |symbol: &DocumentSymbol| match symbol.kind {
        // A heading of a document and what is unknown have no declaration.
        SymbolKind::Text | SymbolKind::File | SymbolKind::Directory | SymbolKind::Keyword => {
            String::new()
        }
        _ => declaration(&text[lines.offsets(text, symbol.range)]),
    };
    symbols.iter().map(of).collect()
}

/// What a declaration says before its body, in one line. It reads the brackets, not the language: what has other ones is
/// shown to its end or to [`LONGEST`].
fn declaration(text: &str) -> String {
    let text = past_the_decorators(text);
    let is_a_type = ["type ", "export type ", "declare type "]
        .iter()
        .any(|word| text.starts_with(word));
    let mut end = text.len();
    let mut depth = 0_usize;
    let mut quote = None;
    let mut is_given = false;
    // What stands before the character: a space is nothing.
    let mut before = ' ';
    let mut left = text.char_indices().peekable();
    while let Some((at, char)) = left.next() {
        if at >= LONGEST {
            end = at;
            break;
        }
        if quote.is_some() {
            let is_over = quote == Some(char) && before != '\\';
            quote = quote.filter(|_| !is_over);
            before = char;
            continue;
        }
        let is_an_arrow = char == '=' && left.peek().is_some_and(|(_, next)| *next == '>');
        let ends = depth == 0
            && match char {
                ';' => true,
                '{' => !matches!(before, ':' | '|' | '&' | '='),
                '=' if is_an_arrow => is_given,
                '=' => !is_a_type && !is_a_function(&text[at + 1..]),
                _ => false,
            };
        if ends {
            end = at;
            break;
        }
        match char {
            '"' | '\'' | '`' => quote = Some(char),
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            '=' if is_an_arrow => {
                left.next();
            }
            '=' if depth == 0 => is_given = !is_a_type,
            _ => {}
        }
        if !char.is_whitespace() {
            before = char;
        }
    }
    let words: Vec<&str> = text[..end].split_whitespace().collect();
    let said = words.join(" ");
    // What stood on lines of its own.
    let said = said.replace("( ", "(").replace(", )", ")");
    let mut said = said.replace(" )", ")");
    if end >= LONGEST && end < text.len() {
        said.push('…');
    }
    said
}

/// Whether a value is a function, whose parameters belong to the declaration.
fn is_a_function(value: &str) -> bool {
    let value = value.trim_start();
    ["(", "<", "async", "function"]
        .iter()
        .any(|start| value.starts_with(start))
}

/// A declaration without what stands before it: `@Input()`, `@Component({ … })`.
fn past_the_decorators(text: &str) -> &str {
    let mut text = text.trim_start();
    while let Some(after) = text.strip_prefix('@') {
        let is_of_a_name = |char: char| char.is_alphanumeric() || matches!(char, '_' | '$' | '.');
        let after = after.trim_start_matches(is_of_a_name);
        text = match after.starts_with('(') {
            true => past_the_brackets(after),
            false => after,
        }
        .trim_start();
    }
    text
}

/// What stands after the bracket that closes the first one.
fn past_the_brackets(text: &str) -> &str {
    let mut depth = 0_usize;
    let mut quote = None;
    let mut before = ' ';
    for (at, char) in text.char_indices() {
        match quote {
            Some(open) if char == open && before != '\\' => quote = None,
            Some(_) => {}
            None => match char {
                '"' | '\'' | '`' => quote = Some(char),
                '(' => depth += 1,
                ')' if depth == 1 => return &text[at + 1..],
                ')' => depth -= 1,
                _ => {}
            },
        }
        before = char;
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N37, NV-86: what everybody sees has no lock.
    #[test]
    fn n37_nv86_what_not_everybody_sees_has_a_lock() {
        for (visibility, has_one) in [
            (Visibility::Public, false),
            (Visibility::Protected, true),
            (Visibility::Private, true),
        ] {
            let signs = Signs {
                visibility,
                ..Signs::default()
            };
            let lock = signs.lock(&Look::default(), String::new());
            assert_eq!(lock.is_some(), has_one, "{visibility:?}");
        }
    }

    /// N37, NV-86: a declaration is what stands before the body: the parameters and the types are in it, a value, the body
    /// and the decorators are not.
    #[test]
    fn n37_nv86_a_declaration_has_no_body() {
        for (text, expected) in [
            (
                "open(a: string, b = 1): void {\n  return;\n}",
                "open(a: string, b = 1): void",
            ),
            (
                "private async load(\n    id: number,\n  ): Promise<{ a: string }> {\n}",
                "private async load(id: number): Promise<{ a: string }>",
            ),
            ("find(): { a: string } {\n}", "find(): { a: string }"),
            (
                "class A<T = {}> extends B<T> {\n}",
                "class A<T = {}> extends B<T>",
            ),
            ("const width: number = 2;", "const width: number"),
            ("const shape = { a: 1 }", "const shape"),
            (
                "const add = (a: number): number => {\n}",
                "const add = (a: number): number",
            ),
            (
                "onOpen: (event: Event) => void;",
                "onOpen: (event: Event) => void",
            ),
            (
                "type Shape = { a: string } | null;",
                "type Shape = { a: string } | null",
            ),
            (
                "@Component({ template: \"a)\" })\n@Other\nexport class C {\n}",
                "export class C",
            ),
            ("label = \"a;b{\"", "label"),
            ("say(word = \"{;\") {}", "say(word = \"{;\")"),
        ] {
            assert_eq!(declaration(text), expected, "{text}");
        }
        let long = format!("union: {};", "\"буква\" | ".repeat(200));
        let said = declaration(&long);
        assert!(said.ends_with('…') && said.len() <= LONGEST + 4, "{said}");
    }

    /// N37, NV-86: a symbol whose lines are all new is an added one; one with a changed, a new or a deleted line in it is
    /// a modified one; what changed beside it is not about it.
    #[test]
    fn n37_nv86_a_symbol_has_the_state_of_its_lines() {
        let group = |old: Range<usize>, new: Range<usize>| Group { old, new };
        let added = [group(3..3, 3..6)];
        let state = |groups: &[Group], lines| change_of(groups, lines);
        assert_eq!(state(&added, 3..6), Some(FileState::Added));
        assert_eq!(state(&added, 4..5), Some(FileState::Added));
        assert_eq!(state(&added, 2..6), Some(FileState::Modified));
        assert_eq!(state(&added, 5..8), Some(FileState::Modified));
        assert_eq!(state(&added, 0..3), None);
        assert_eq!(state(&added, 6..8), None);
        let modified = [group(1..2, 1..2), group(8..9, 8..9)];
        assert_eq!(state(&modified, 1..2), Some(FileState::Modified));
        assert_eq!(state(&modified, 7..10), Some(FileState::Modified));
        assert_eq!(state(&modified, 2..8), None);
        // A deletion is between two lines: the ones of the symbol, or before and after it.
        let deleted = [group(4..6, 4..4)];
        assert_eq!(state(&deleted, 3..5), Some(FileState::Modified));
        assert_eq!(state(&deleted, 4..5), None);
        assert_eq!(state(&deleted, 2..4), None);
    }
}
