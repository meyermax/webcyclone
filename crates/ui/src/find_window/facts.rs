//! What the code says of a place (N32): whether the name is read there or written, called, imported; the class and the
//! method it is in; whether a tool made the file. The language servers do not say it, so the structure of the code does
//! ([`crate::editor::structure`]), out of the text alone: a type that is named counts as read.

use std::{collections::HashMap, ops::Range};

use rust_i18n::t;
use webcyclone_core::api::{icons::Icon, languages::SymbolKind, positions::Lines};

use super::{found::Place, tree::Key};
use crate::editor::{
    data::language_of,
    structure::{Context, Kind, ScopeKind, Structure},
};

/// How a name or a text is used at a place, in the order of the groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Use {
    Import,
    New,
    Call,
    /// The name of an element of JSX.
    Element,
    Write,
    Read,
    /// A text that was looked for, in the code: nobody says of what it is a part.
    Code,
    String,
    Comment,
    /// Neither code nor a string: the text of a document, of an element.
    Text,
}

impl Use {
    pub fn title(self) -> String {
        match self {
            Self::Import => t!("find_window.imports"),
            Self::New => t!("find_window.instances"),
            Self::Call => t!("find_window.calls"),
            Self::Element => t!("find_window.elements"),
            Self::Write => t!("find_window.writes"),
            Self::Read => t!("find_window.reads"),
            Self::Code => t!("find_window.in_code"),
            Self::String => t!("find_window.in_strings"),
            Self::Comment => t!("find_window.in_comments"),
            Self::Text => t!("find_window.in_texts"),
        }
        .into_owned()
    }
}

/// What is known of a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub used: Use,
    /// The classes and the functions around it, the outermost first.
    pub scopes: Vec<Key>,
}

/// What the text of a file says of the places in it, by their numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfFile {
    pub is_generated: bool,
    pub places: HashMap<usize, Fact>,
}

/// Reads the text of a file once for all of its places. `is_a_name`: a language server found the ones without a line of
/// their own.
pub fn of_file<'a>(
    path: &str,
    text: &str,
    places: impl Iterator<Item = (usize, &'a Place)>,
    is_a_name: bool,
) -> OfFile {
    let structure = Structure::of(&language_of(path), text);
    let lines = Lines::new(text);
    let imports = imports(text, &structure);
    let places = places.map(|(number, place)| {
        let at = lines.offsets(text, place.location.range);
        let is_a_name = is_a_name && place.line.is_none();
        let fact = Fact {
            used: used(text, &structure, &imports, &at, is_a_name),
            scopes: scopes(text, &structure, at.start),
        };
        (number, fact)
    });
    OfFile {
        is_generated: is_generated(path, text),
        places: places.collect(),
    }
}

/// The statements that import something, `export … from` too.
fn imports(text: &str, structure: &Structure) -> Vec<Range<usize>> {
    let statements = structure.parts(text, None).into_iter();
    let ranges = statements.map(|statement| statement.range);
    ranges
        .filter(|range| {
            let statement = &text[range.clone()];
            if let Some(rest) = statement.strip_prefix("import") {
                // `import('…')` and `import.meta` are expressions.
                let begins = rest.trim_start().chars().next();
                let is_apart = !rest.starts_with(is_of_a_name);
                return is_apart && !matches!(begins, Some('(' | '.') | None);
            }
            let Some(rest) = statement.strip_prefix("export") else {
                return false;
            };
            let rest = rest.trim_start();
            let rest = rest.strip_prefix("type").unwrap_or(rest).trim_start();
            rest.starts_with(['{', '*']) && rest.contains("from")
        })
        .collect()
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$')
}

fn used(
    text: &str,
    structure: &Structure,
    imports: &[Range<usize>],
    at: &Range<usize>,
    is_a_name: bool,
) -> Use {
    // A text that was found may begin with a quote.
    let inside = text.floor_char_boundary(at.start.midpoint(at.end));
    let context = structure.context_at(inside);
    if matches!(context, Context::LineComment | Context::BlockComment) {
        return Use::Comment;
    }
    let after = imports.partition_point(|import| import.end <= at.start);
    if imports.get(after).is_some_and(|it| it.start <= at.start) {
        return Use::Import;
    }
    match context {
        Context::String | Context::RegularExpression => Use::String,
        Context::Text => Use::Text,
        _ if !is_a_name => Use::Code,
        _ => of_a_name(text, structure, at),
    }
}

fn of_a_name(text: &str, structure: &Structure, at: &Range<usize>) -> Use {
    let before = text[..at.start].trim_end();
    let after = &text[at.end..];
    let is_a_tag = before.ends_with('<') || before.ends_with("</");
    let around = structure
        .around(at)
        .map(|node| structure.nodes()[node].kind);
    if is_a_tag && matches!(around, Some(Kind::Tag | Kind::Element)) {
        return Use::Element;
    }
    if structure.is_written(text, at) {
        return Use::Write;
    }
    // `new names.Name(…)`: the last part is made.
    let head = match before.ends_with('.') {
        true => before.trim_end_matches(|letter| letter == '.' || is_of_a_name(letter)),
        false => before,
    };
    let is_made = head
        .trim_end()
        .strip_suffix("new")
        .is_some_and(|head| !head.ends_with(is_of_a_name));
    let next = after.trim_start();
    if is_made && !next.starts_with('.') {
        return Use::New;
    }
    // `name<Type>(…)`; a comparison has a blank there.
    let line = after.lines().next().unwrap_or_default();
    let is_generic = line.starts_with('<') && line.contains(">(");
    let is_called = next.starts_with(['(', '`']) || next.starts_with("?.(") || is_generic;
    match is_called {
        true => Use::Call,
        false => Use::Read,
    }
}

/// The classes and the functions with names around a place.
fn scopes(text: &str, structure: &Structure, at: usize) -> Vec<Key> {
    let scopes = structure.scopes_around(text, at).into_iter();
    let named = scopes.filter(|scope| scope.is_named);
    let keys = named.filter_map(|scope| {
        let name = &text[scope.name.clone()];
        let (kind, label) = match scope.kind {
            ScopeKind::Function => (SymbolKind::Function, format!("{name}()")),
            ScopeKind::Class => (SymbolKind::Class, name.to_owned()),
            ScopeKind::Interface => (SymbolKind::Interface, name.to_owned()),
            ScopeKind::Enum => (SymbolKind::Enum, name.to_owned()),
            ScopeKind::Namespace => (SymbolKind::Module, name.to_owned()),
            ScopeKind::Object | ScopeKind::Rule | ScopeKind::Element => return None,
        };
        Some(Key {
            // In the order of the text.
            id: format!("scope:{:010}", scope.name.start),
            label,
            icon: Some(Icon::Symbol(kind)),
        })
    });
    keys.collect()
}

/// What the tools write at the top of what they make, in small letters.
const MADE_BY_A_TOOL: [&str; 6] = [
    "@generated",
    "auto-generated",
    "autogenerated",
    "automatically generated",
    "code generated",
    "do not edit",
];
/// So much of the beginning of a file is the top.
const TOP: usize = 1024;

/// Whether a tool made the file: the directory or the name says so, or the top of the text.
fn is_generated(path: &str, text: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default().to_lowercase();
    let by_name = name.contains(".generated.")
        || name.contains(".min.")
        || parts.any(|part| matches!(part, "generated" | "__generated__"));
    let top = &text[..text.floor_char_boundary(TOP)];
    let top = top.to_lowercase();
    by_name || MADE_BY_A_TOOL.iter().any(|says| top.contains(says))
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::languages::Location;

    use super::*;
    use crate::find_window::found::Line;

    const CODE: &str = "\
import { user } from './user';
export { user } from './user';
// user of the page
let user = 'user';
class Page {
  open(user: Name) {
    this.user = user;
    return new names.user(user.name);
  }
}
const each = () => user() + user<Name>(1) + (user < 2);
user++;
const lazy = import('./user');
";

    /// The places of `user` in a code.
    fn facts(path: &str, code: &str, is_a_name: bool) -> Vec<Fact> {
        facts_with(path, code, is_a_name, None)
    }

    /// The same places as a search for the text found them, with this line.
    fn facts_with(path: &str, code: &str, is_a_name: bool, line: Option<Line>) -> Vec<Fact> {
        let lines = Lines::new(code);
        let found = code.match_indices("user").map(|(at, _)| Place {
            location: Location {
                path: path.into(),
                range: lines.range(code, at..at + 4),
            },
            line: line.clone(),
        });
        let found: Vec<Place> = found.collect();
        let mut facts = of_file(path, code, found.iter().enumerate(), is_a_name);
        let facts = (0..found.len()).map(|number| facts.places.remove(&number).unwrap());
        facts.collect()
    }

    /// N32: the kinds of the usages of a name, and of a text that was looked for.
    #[test]
    fn n32_the_code_says_how_a_name_is_used() {
        let of = |path, is_a_name| {
            let facts = facts(path, CODE, is_a_name).into_iter();
            facts.map(|fact| fact.used).collect::<Vec<_>>()
        };
        let expected = [
            Use::Import,
            Use::Import,
            Use::Import,
            Use::Import,
            Use::Comment,
            Use::Write,
            Use::String,
            // The parameter, the member that is assigned, the value.
            Use::Write,
            Use::Write,
            Use::Read,
            Use::New,
            Use::Read,
            Use::Call,
            Use::Call,
            Use::Read,
            Use::Write,
            Use::String,
        ];
        assert_eq!(of("a.ts", true), expected);
        let texts = of("a.ts", false);
        let is_the_same = |used: &Use| matches!(used, Use::Import | Use::Comment | Use::String);
        for (text, name) in texts.iter().zip(&expected) {
            let expected = if is_the_same(name) { *name } else { Use::Code };
            assert_eq!(*text, expected);
        }
        assert!(of("a.txt", false).iter().all(|used| *used == Use::Text));
        // Beside the usages of the server the lines of a search are still texts.
        let beside = facts_with("a.ts", CODE, true, Some(Line::default())).into_iter();
        assert_eq!(beside.map(|fact| fact.used).collect::<Vec<_>>(), texts);

        let element = "const page = <user.Card user={1}>user</user.Card>;\n";
        let used: Vec<_> = facts("a.tsx", element, true).into_iter().collect();
        let used: Vec<_> = used.iter().map(|fact| fact.used).collect();
        assert_eq!(used[0], Use::Element);
        assert_eq!(used[2..], [Use::Text, Use::Element]);
    }

    /// N32: the class and the method around a place; what has no name is none.
    #[test]
    fn n32_the_parts_of_a_file_around_a_place() {
        let facts = facts("a.ts", CODE, true);
        let labels = |number: usize| {
            let scopes = facts[number].scopes.iter();
            scopes.map(|key| key.label.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(labels(9), ["Page", "open()"]);
        assert!(labels(4).is_empty() && labels(15).is_empty());
    }

    /// N32: a file that a tool made says so in its name, in its directory or at its top.
    #[test]
    fn n32_a_file_that_a_tool_made() {
        assert!(is_generated("src/api.generated.ts", ""));
        assert!(is_generated("src/__generated__/api.ts", ""));
        assert!(is_generated("a.js", "/* Auto-generated, DO NOT EDIT */\n"));
        assert!(!is_generated("src/generated.ts", "const a = 1;\n"));
        let far = format!("{}// do not edit\n", "a\n".repeat(TOP));
        assert!(!is_generated("a.ts", &far));
    }
}
