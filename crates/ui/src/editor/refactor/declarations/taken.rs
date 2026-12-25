//! What a file declares moves to another file (N19, NV-150, docs/decisions/0187): the two texts after it, each with the
//! imports that it needs then. Each step makes a text, and the next one reads it.

use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
};

use crate::editor::{
    refactor::{
        code::{Code, Draft},
        paths::{directory, from_directory},
        removal::{is_exported, out_of_a_list, parts_of, whole},
    },
    source::imports::carried::{File, imports_of},
    syntax::{
        Id, Kind, Role,
        names::{Declares, is_written},
    },
};

/// A declaration at the top of a file with the names that it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movable {
    /// The statement; a function with several signatures has one for each.
    pub statements: Vec<Id>,
    pub names: Vec<String>,
    /// `function`, `class`, `const`.
    pub word: String,
    pub is_type: bool,
}

/// The statement that has the name as its own, or the names of its variables.
fn declared_in(code: &Code, statement: Id) -> Vec<usize> {
    let (syntax, names) = (&code.syntax, &code.names);
    let all = names.declarations().filter(|(_, declaration)| {
        declaration.scope == syntax.root() && syntax.is_in(declaration.node, statement)
    });
    all.map(|(of, _)| of).collect()
}

/// What can move out of a file, in the order of the text. A default export has no name of its own in other files.
pub fn movables(code: &Code) -> Vec<Movable> {
    let syntax = &code.syntax;
    let mut found: Vec<Movable> = Vec::new();
    for statement in syntax.children(syntax.root()).iter().copied() {
        let word = match syntax.kind(statement) {
            Kind::Function => "function",
            Kind::Class => "class",
            Kind::Interface => "interface",
            Kind::TypeAlias => "type",
            Kind::Enum => "enum",
            Kind::Variables => ["const", "let", "var"]
                .into_iter()
                .find(|word| syntax.has_word(&code.text, statement, word))
                .unwrap_or("const"),
            _ => continue,
        };
        let is_default = syntax.has_word(&code.text, statement, "default");
        let declared = declared_in(code, statement).into_iter();
        let names = declared.map(|of| code.of(code.names.declaration(of).name).to_owned());
        let names: Vec<String> = names.collect();
        if is_default || names.is_empty() || !syntax.is_whole(statement) {
            continue;
        }
        match found.last_mut() {
            Some(last) if word == "function" && last.word == word && last.names == names => {
                last.statements.push(statement);
            }
            _ => found.push(Movable {
                statements: vec![statement],
                names,
                word: word.to_owned(),
                is_type: matches!(word, "interface" | "type"),
            }),
        }
    }
    found
}

/// The declaration whose head a place is in: in the body of a function the caret is about something else.
pub fn movable_at(code: &Code, caret: usize) -> Option<Movable> {
    let syntax = &code.syntax;
    movables(code).into_iter().find(|movable| {
        movable.statements.iter().any(|id| {
            let variable = syntax.child(*id, Role::Item);
            let variable = variable.filter(|_| syntax.kind(*id) == Kind::Variables);
            let of = variable.unwrap_or(*id);
            let body = syntax.child(of, Role::Body);
            let body = body.or_else(|| syntax.child(of, Role::Value));
            let own = syntax.range(*id);
            let end = body.map_or(own.end, |body| syntax.range(body).start);
            own.start <= caret && caret <= end
        })
    })
}

/// Why something does not move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stays {
    /// `export { a as b }`: the others know it by another name.
    HasAnotherName(String),
    /// The file it goes to is not understood, or this one.
    NotUnderstood,
    /// `module.exports`: there are no imports to correct.
    IsNoModule,
}

/// What is in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Met {
    /// The file it goes to declares this name already.
    Declared(String),
    /// The name says something else in the file it goes to.
    SaysAnother(String),
    /// A variable would get a value from the other file, which an import does not allow: the place in the first file.
    IsWritten(String, Range<usize>),
}

/// The two files afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    pub met: Vec<Met>,
}

/// A text after edits that are apart.
pub fn applied(text: &str, edits: Vec<(Range<usize>, String)>) -> String {
    let mut draft = Draft::default();
    for (range, new) in edits {
        draft.put(range, new);
    }
    let mut text = text.to_owned();
    for (range, new) in draft.named("").edits.iter().rev() {
        text.replace_range(range.clone(), new);
    }
    text
}

/// Ranges that go, without two over each other.
fn joined(mut ranges: Vec<Range<usize>>) -> Vec<(Range<usize>, String)> {
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
        .into_iter()
        .map(|range| (range, String::new()))
        .collect()
}

/// The text with the imports that `pieces` of it need of what `source` has.
fn with_imports(source: &File, to: &File, pieces: &[Range<usize>]) -> String {
    applied(to.text, imports_of(source, to, pieces))
}

/// Lines that export names as the imports read them: they do not see an export behind a decorator, and `export default a`
/// has no name for them. What they see themselves comes first and stays.
fn exports_of(code: &Code, all: impl IntoIterator<Item = usize>) -> String {
    let (syntax, names) = (&code.syntax, &code.names);
    let mut lines = String::new();
    for of in all {
        let declaration = names.declaration(of);
        let name = code.of(declaration.name);
        let mut above = syntax.from(declaration.node);
        let statement = above.find(|id| syntax.parent(*id) == Some(syntax.root()));
        let has_the_word =
            statement.is_some_and(|statement| syntax.has_word(&code.text, statement, "default"));
        let is_given = names.usages(of).iter().any(|usage| {
            let around = syntax.parent(*usage);
            around.is_some_and(|around| syntax.kind(around) == Kind::ExportValue)
        });
        lines += &match declaration.declares {
            _ if has_the_word || is_given => format!("\nexport default class {name} {{}}"),
            Declares::Interface | Declares::TypeAlias => format!("\nexport type {name} = 0;"),
            _ => format!("\nexport const {name} = 0;"),
        };
    }
    lines
}

/// Where a name that a file imports comes from: the path in the project, without what ends it, or the package.
fn origin(code: &Code, path: &str, of: usize) -> Option<(String, String)> {
    let syntax = &code.syntax;
    let declaration = code.names.declaration(of);
    if declaration.declares != Declares::Import {
        return Some((stem(path).to_owned(), code.of(declaration.name).to_owned()));
    }
    let import = syntax.parent(declaration.node)?;
    let source = code.of(syntax.child(import, Role::Source)?);
    let source = source.trim_matches(['\'', '"']);
    let source = match source.starts_with('.') {
        true => stem(&from_directory(directory(path), source)?).to_owned(),
        false => source.to_owned(),
    };
    let key = syntax.child(declaration.node, Role::Key);
    let name = match syntax.kind(declaration.node) {
        Kind::ImportedDefault => "default",
        Kind::ImportedAll => "*",
        _ => code.of(key.unwrap_or(declaration.name)),
    };
    Some((source, name.to_owned()))
}

/// A path without the end that a module leaves out.
fn stem(path: &str) -> &str {
    let ends = [
        ".d.ts", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
    ];
    let stem = ends.into_iter().find_map(|end| path.strip_suffix(end));
    let stem = stem.unwrap_or(path);
    stem.strip_suffix("/index").unwrap_or(stem)
}

/// The declaration of a name at the top of a text.
pub fn at_the_top(code: &Code, name: &str) -> Option<usize> {
    let mut all = code.names.declarations();
    let root = code.syntax.root();
    let found =
        all.find(|(_, declaration)| declaration.scope == root && code.of(declaration.name) == name);
    found.map(|(of, _)| of)
}

/// Whether the file speaks with others in the old way.
pub fn is_no_module(code: &Code) -> bool {
    let mut all = code.syntax.inside(code.syntax.root());
    all.any(|id| {
        let of = code.of(id);
        code.syntax.kind(id) == Kind::Member
            && (of == "module.exports" || of.starts_with("exports."))
    })
}

/// Why the declarations with these names stay in their file, by what it says itself.
pub fn stays(code: &Code, chosen: &BTreeSet<String>) -> Option<Stays> {
    if is_no_module(code) {
        return Some(Stays::IsNoModule);
    }
    let (syntax, names) = (&code.syntax, &code.names);
    let root = syntax.root();
    let mut own = names.declarations().filter(|(_, declaration)| {
        declaration.scope == root && chosen.contains(code.of(declaration.name))
    });
    own.find_map(|(of, declaration)| {
        let name = code.of(declaration.name);
        let mut usages = names
            .usages(of)
            .iter()
            .filter_map(|usage| syntax.parent(*usage));
        let has_another = usages.any(|around| match syntax.kind(around) {
            Kind::ExportValue => true,
            Kind::Exported => {
                let given = syntax.child(around, Role::Name);
                given.is_some_and(|given| code.of(given) != name)
            }
            _ => false,
        });
        has_another.then(|| Stays::HasAnotherName(name.to_owned()))
    })
}

/// Where `export` goes before a statement: behind its decorators, as every TypeScript takes it.
fn place_of_the_word(code: &Code, statement: Id) -> usize {
    let syntax = &code.syntax;
    let last = syntax.all(statement, Role::Decorator).last();
    last.map_or(syntax.range(statement).start, |last| {
        let end = syntax.range(last).end;
        let rest = &code.text[end..];
        end + rest.len() - rest.trim_start().len()
    })
}

/// The declarations of `chosen` go from one file to the end of the other. The imports of the moved names out of `from`
/// are gone from `to` already.
pub fn moved(from: &File, to: &File, chosen: &BTreeSet<String>) -> Result<Moved, Stays> {
    let read = |file: &File| Code::read(file.language, file.text.into());
    let (code, there) = read(from).zip(read(to)).ok_or(Stays::NotUnderstood)?;
    if is_no_module(&there) {
        return Err(Stays::IsNoModule);
    }
    if let Some(stays) = stays(&code, chosen) {
        return Err(stays);
    }
    let (syntax, names) = (&code.syntax, &code.names);
    let all = movables(&code).into_iter();
    let going: Vec<Movable> = all
        .filter(|movable| movable.names.iter().any(|name| chosen.contains(name)))
        .collect();
    let statements: Vec<Id> = going.iter().flat_map(|it| it.statements.clone()).collect();
    let goes = |id: Id| {
        statements
            .iter()
            .any(|statement| syntax.is_in(id, *statement))
    };
    let own: BTreeSet<usize> = statements
        .iter()
        .flat_map(|statement| declared_in(&code, *statement))
        .collect();
    let mut met = Vec::new();

    // What goes: the statements, and their names in `export { … }`.
    let mut gone: Vec<Range<usize>> = statements.iter().map(|id| whole(&code, *id)).collect();
    let mut exported = HashSet::new();
    let mut listed: Vec<Id> = Vec::new();
    for of in &own {
        let declaration = names.declaration(*of);
        let name = code.of(declaration.name);
        for usage in names.usages(*of) {
            let around = syntax.parent(*usage);
            let item = around.filter(|id| syntax.kind(*id) == Kind::Exported);
            if let Some(item) = item {
                listed.push(item);
                exported.insert(name);
            } else if !goes(*usage) {
                exported.insert(name);
                if is_written(syntax, *usage) {
                    met.push(Met::IsWritten(name.to_owned(), syntax.range(*usage)));
                }
            }
        }
        let declared = Met::Declared(name.to_owned());
        if at_the_top(&there, name).is_some() && !met.contains(&declared) {
            met.push(declared);
        }
    }
    for list in lists_of(&code, &listed) {
        gone.extend(list);
    }

    // What stays and is needed there gets an `export`.
    let mut edits = joined(gone);
    let (mut only_there, mut needed_there) = (Vec::new(), Vec::new());
    for (of, declaration) in names.declarations() {
        let usages = names.usages(of);
        let is_needed = usages.iter().any(|usage| goes(*usage));
        if declaration.scope != syntax.root() || own.contains(&of) || !is_needed {
            continue;
        }
        let name = code.of(declaration.name);
        if let Some(other) = at_the_top(&there, name)
            && origin(&there, to.path, other) != origin(&code, from.path, of)
        {
            met.push(Met::SaysAnother(name.to_owned()));
        }
        if declaration.declares == Declares::Import {
            if usages.iter().all(|usage| goes(*usage)) {
                only_there.push(name.to_owned());
            }
            continue;
        }
        needed_there.push(of);
        let written = usages.iter().filter(|usage| goes(**usage));
        let written = written.filter(|usage| is_written(syntax, **usage));
        met.extend(written.map(|usage| Met::IsWritten(name.to_owned(), syntax.range(*usage))));
        if !is_exported(&code, of) {
            let mut around = syntax.from(declaration.node);
            let statement = around.find(|id| syntax.parent(*id) == Some(syntax.root()));
            let start = statement.map(|statement| place_of_the_word(&code, statement));
            let is_new = |start: &usize| !edits.iter().any(|(own, _)| *own == (*start..*start));
            if let Some(start) = start.filter(is_new) {
                edits.push((start..start, "export ".to_owned()));
            }
        }
    }
    let left = applied(from.text, edits);

    // The texts of what goes, in their order.
    let pieces = statements.iter().map(|id| {
        let start = code.start_with_comments(*id);
        let is_named = declared_in(&code, *id)
            .iter()
            .any(|of| exported.contains(code.of(names.declaration(*of).name)));
        let has_the_word = syntax.has_word(&code.text, *id, "export");
        let word = if is_named && !has_the_word {
            "export "
        } else {
            ""
        };
        let (at, end) = (place_of_the_word(&code, *id), code.behind(*id));
        format!("{}{word}{}", &code.text[start..at], &code.text[at..end])
    });
    let mut piece = String::new();
    for (at, text) in pieces.enumerate() {
        // The signatures of a function stay together.
        let is_apart = !going.iter().any(|it| {
            let place = it.statements.iter().position(|id| *id == statements[at]);
            place.is_some_and(|place| place > 0)
        });
        if at > 0 {
            piece.push_str(if is_apart { "\n\n" } else { "\n" });
        }
        piece.push_str(&text);
    }
    piece.push('\n');
    let before = to.text.trim_end();
    let before = match before.is_empty() {
        true => String::new(),
        false => format!("{before}\n\n"),
    };
    let start = before.len();
    let whole_text = before + &piece;
    let source = left.clone() + &exports_of(&code, needed_there);
    let after = with_imports(
        &File {
            text: &source,
            ..*from
        },
        &File {
            text: &whole_text,
            ..*to
        },
        std::slice::from_ref(&(start..whole_text.len())),
    );

    // What stays may need what went, and does not need its imports any more.
    let rest = 0..left.len();
    let mut left = with_imports(
        &File {
            text: &exports_of(&code, own),
            ..*to
        },
        &File {
            text: &left,
            ..*from
        },
        &[rest],
    );
    for name in only_there {
        let Some(code) = Code::read(from.language, left.as_str().into()) else {
            continue;
        };
        let import = at_the_top(&code, &name);
        let import = import.filter(|of| code.names.usages(*of).is_empty());
        if let Some(of) = import {
            let parts = parts_of(&code, code.names.declaration(of).node);
            left = applied(&left, joined(parts));
        }
    }
    Ok(Moved {
        from: left.trim_start_matches('\n').to_owned(),
        to: after,
        met,
    })
}

/// What goes out of the lists with their items.
fn lists_of(code: &Code, items: &[Id]) -> Vec<Vec<Range<usize>>> {
    let syntax = &code.syntax;
    let mut lists: Vec<Id> = items
        .iter()
        .filter_map(|item| syntax.parent(*item))
        .collect();
    lists.sort_unstable_by_key(|list| syntax.range(*list).start);
    lists.dedup();
    lists
        .into_iter()
        .map(|list| {
            let all: Vec<Id> = syntax.all(list, Role::Item).collect();
            match all.iter().all(|item| items.contains(item)) {
                true => vec![whole(code, list)],
                false => out_of_the_list(code, &all, items),
            }
        })
        .collect()
}

/// Several items out of one list: a comma goes with each, and the last one left has none behind it.
pub fn out_of_the_list(code: &Code, all: &[Id], items: &[Id]) -> Vec<Range<usize>> {
    let syntax = &code.syntax;
    let last = all.iter().rposition(|item| !items.contains(item));
    let Some(last) = last else {
        return items
            .iter()
            .map(|item| out_of_a_list(code, *item))
            .collect();
    };
    let mut gone = Vec::new();
    for (at, item) in all.iter().enumerate() {
        if at < last && items.contains(item) {
            gone.push(syntax.range(*item).start..syntax.range(all[at + 1]).start);
        }
    }
    if let Some(end) = all.last().filter(|_| last + 1 < all.len()) {
        gone.push(syntax.range(all[last]).end..syntax.range(*end).end);
    }
    gone
}
