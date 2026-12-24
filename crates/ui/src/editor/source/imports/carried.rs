//! Code that is pasted into another file brings its imports (N24, LG-031, docs/decisions/0183). The program knows where
//! the last copy came from, so nobody is asked: the names of the piece that the file it came from imports, or exports
//! itself, are imported in the file it goes to, in the same step of undo as the paste.
//!
//! What a name is comes from the structure of the text (`structure`), not from its types: a name the file knows already,
//! by an import or a declaration, is left alone.

use std::{ops::Range, sync::Arc};

use crate::editor::{
    Editor,
    code_view::settings::is_on,
    structure::{Kind, Structure, TokenKind},
    templates::scan::is_part_of_a_name,
    typing::change::{self, Change, Edit},
};

/// The setting: whether pasted code brings its imports.
pub const ON_PASTE: &str = "editor.imports-on-paste";

/// The last copy, and the file it is from as it was then.
pub struct Copied {
    piece: String,
    path: String,
    language: String,
    text: Arc<str>,
}

/// A text is copied or cut out of a tab.
pub(in crate::editor) fn copied(editor: &mut Editor, id: u64, piece: &str) {
    let Some(tab) = editor.tab(id).filter(|tab| is_script(&tab.language)) else {
        editor.parts.source.copied = None;
        return;
    };
    editor.parts.source.copied = Some(Copied {
        piece: piece.to_owned(),
        path: tab.name.clone(),
        language: tab.language.clone(),
        text: Arc::from(tab.edit.text.as_str()),
    });
}

/// A paste of `piece` into a tab with the imports it needs there.
pub(in crate::editor) fn with_imports(
    editor: &Editor,
    id: u64,
    piece: &str,
    change: Change,
) -> Change {
    let copied = editor.parts.source.copied.as_ref();
    let (Some(copied), Some(tab), Some(link)) = (copied, editor.tab(id), &editor.link) else {
        return change;
    };
    let is_from_another_file = copied.piece == piece && copied.path != tab.name;
    if !is_from_another_file || !is_script(&tab.language) || !is_on(&link.settings, ON_PASTE) {
        return change;
    }
    let (after, pasted) = made(&tab.edit.text, &change.edits);
    let from = File {
        path: &copied.path,
        language: &copied.language,
        text: &copied.text,
    };
    let to = File {
        path: &tab.name,
        language: &tab.language,
        text: &after,
    };
    let imports = imports_of(&from, &to, &pasted);
    match composed(&change.edits, &imports) {
        Some(edits) if !imports.is_empty() => {
            let carets = change.carets.map(|carets| {
                let at = |offset| change::moved(&imports, offset, true);
                let carets = carets.iter();
                carets
                    .map(|caret| rune::Caret::selection(at(caret.anchor), at(caret.focus)))
                    .collect()
            });
            Change { edits, carets }
        }
        _ => change,
    }
}

fn is_script(language: &str) -> bool {
    matches!(
        language,
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact"
    )
}

/// The text after the edits, and where the new pieces are in it.
fn made(text: &str, edits: &[Edit]) -> (String, Vec<Range<usize>>) {
    let mut after = String::with_capacity(text.len());
    let mut pieces = Vec::with_capacity(edits.len());
    let mut at = 0;
    for (range, new) in edits {
        after.push_str(&text[at..range.start]);
        pieces.push(after.len()..after.len() + new.len());
        after.push_str(new);
        at = range.end;
    }
    after.push_str(&text[at..]);
    (after, pieces)
}

/// The edits of the text before that do both: the first ones and the ones of the text after them. `None`: one of the
/// second is across the edge of a new piece.
fn composed(first: &[Edit], second: &[Edit]) -> Option<Vec<Edit>> {
    let mut within = first.to_vec();
    let mut outside = Vec::new();
    // From the end: an edit in a piece does not move the ones before it.
    for (range, new) in second.iter().rev() {
        let mut shift = 0_isize;
        let mut piece = None;
        for (index, (of, text)) in first.iter().enumerate() {
            let start = of.start.saturating_add_signed(shift);
            let end = start + text.len();
            if range.end <= start {
                break;
            }
            if start < range.start && range.end <= end {
                piece = Some((index, range.start - start..range.end - start));
                break;
            }
            if range.start < end {
                return None;
            }
            shift += text.len() as isize - of.len() as isize;
        }
        match piece {
            Some((index, range)) => within[index].1.replace_range(range, new),
            None => {
                let at = |offset: usize| offset.saturating_add_signed(-shift);
                outside.push((at(range.start)..at(range.end), new.clone()));
            }
        }
    }
    // An import at the place of the paste stands over it.
    outside.reverse();
    outside.extend(within);
    outside.sort_by_key(|(range, _)| (range.start, range.end));
    Some(outside)
}

/// A file of the project, by its path from the root.
#[derive(Clone, Copy)]
pub struct File<'a> {
    pub path: &'a str,
    pub language: &'a str,
    pub text: &'a str,
}

/// How a name comes out of a module.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Way {
    Default,
    /// `* as name`.
    All,
    /// By the name it has there.
    Named(String),
}

/// A name that an import gives to a file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Name {
    way: Way,
    local: String,
    is_type: bool,
}

/// An import of a text.
#[derive(Clone, Debug)]
struct Import {
    range: Range<usize>,
    names: Vec<Name>,
    /// `import type …`.
    is_type: bool,
    /// Between the braces.
    braces: Option<Range<usize>>,
    module: String,
    quote: char,
    /// What stands after the module, such as `with { type: "json" }`.
    tail: String,
    has_a_semicolon: bool,
}

/// A name the piece may need, and the module as the new file writes it.
struct Offer {
    name: Name,
    module: String,
    tail: String,
}

/// The edits that import what the pieces need of what the file they are from has.
pub fn imports_of(from: &File<'_>, to: &File<'_>, pieces: &[Range<usize>]) -> Vec<Edit> {
    let of_the_source = Structure::of(from.language, from.text);
    let known_there = imports_in(from.text, &of_the_source);
    let structure = Structure::of(to.language, to.text);
    let known = imports_in(to.text, &structure);
    let mut offers: Vec<Offer> = Vec::new();
    for import in &known_there {
        let Some(module) = as_seen_from(&import.module, from.path, to.path) else {
            continue;
        };
        offers.extend(import.names.iter().map(|name| Offer {
            name: name.clone(),
            module: module.clone(),
            tail: import.tail.clone(),
        }));
    }
    let all = || known.iter().chain(&known_there);
    let has_types = all().any(|import| import.names.iter().any(|name| name.is_type));
    if let Some(module) = module_of(from.path, to.path, all()) {
        let exported = exported_by(from.text, &of_the_source).into_iter();
        offers.extend(exported.map(|name| Offer {
            name: Name {
                is_type: name.is_type && has_types,
                ..name
            },
            module: module.clone(),
            tail: String::new(),
        }));
    }
    offers.retain(|offer| {
        let is_imported = known.iter().any(|import| {
            let mut names = import.names.iter();
            names.any(|name| name.local == offer.name.local)
        });
        !is_imported && is_needed(to.text, &structure, &known, &offer.name.local, pieces)
    });
    // A name that the file imports and exports is offered twice.
    let mut names = std::collections::BTreeSet::new();
    offers.retain(|offer| names.insert(offer.name.local.clone()));
    written(to, &structure, &known, &known_there, pieces, offers)
}

/// Whether a name is used in the pieces and nothing in the text says what it is.
fn is_needed(
    text: &str,
    structure: &Structure,
    known: &[Import],
    name: &str,
    pieces: &[Range<usize>],
) -> bool {
    let is_whole = |range: &Range<usize>| {
        !text[..range.start].ends_with(is_part_of_a_name)
            && !text[range.end..].starts_with(is_part_of_a_name)
    };
    let is_used = |range: &Range<usize>| {
        // The name of an element is no code to the structure.
        text[..range.start].ends_with('<')
            || structure.is_code(range.start) && !structure.is_member(text, range)
    };
    // `value as Name` names a type; only in an import `as` gives a name.
    let is_declared = |range: &Range<usize>| {
        let before = text[..range.start].trim_end();
        let is_behind_as = before
            .strip_suffix("as")
            .is_some_and(|before| !before.ends_with(is_part_of_a_name));
        let mut imports = known.iter().map(|import| &import.range);
        !is_behind_as || imports.any(|import| import.contains(&range.start))
    };
    pieces.iter().any(|piece| {
        let found = text[piece.clone()].match_indices(name);
        let mut places = found.map(|(at, _)| piece.start + at..piece.start + at + name.len());
        places.any(|range| {
            is_whole(&range) && is_used(&range) && {
                let mut usages = structure.usages_at(text, range.start).into_iter();
                !usages.any(|usage| usage.is_written && is_declared(&usage.range))
            }
        })
    })
}

// Reading.

/// The imports of a text that give names, in their order.
fn imports_in(text: &str, structure: &Structure) -> Vec<Import> {
    let statements = structure.parts(text, None).into_iter();
    statements
        .filter(|statement| text[statement.range.clone()].starts_with("import"))
        .filter_map(|statement| read(text, structure, statement.range))
        .collect()
}

fn read(text: &str, structure: &Structure, range: Range<usize>) -> Option<Import> {
    let tokens = structure.tokens(text, None, range.clone());
    let word = |at: usize| {
        tokens
            .get(at)
            .map_or("", |token| &text[token.range.clone()])
    };
    if word(0) != "import" {
        return None;
    }
    let mut at = 1;
    let is_type = word(1) == "type" && !matches!(word(2), "from" | "," | "=");
    at += usize::from(is_type);
    let mut names = Vec::new();
    let mut braces = None;
    let name = |way, local: &str| Name {
        way,
        local: local.to_owned(),
        is_type,
    };
    while at < tokens.len() && word(at) != "from" {
        match tokens[at].kind {
            TokenKind::Node(node) if structure.nodes()[node].kind == Kind::Braces => {
                braces = Some(structure.nodes()[node].inside());
                let parts = structure.parts(text, Some(node)).into_iter();
                names.extend(parts.filter_map(|part| {
                    let words: Vec<&str> = text[part.range].split_whitespace().collect();
                    let (is_type_here, words) = match words.as_slice() {
                        ["type", rest @ ..] if !rest.is_empty() && rest[0] != "as" => (true, rest),
                        all => (false, all),
                    };
                    let (original, local) = match words {
                        [one] => (one, one),
                        [original, "as", local] => (original, local),
                        _ => return None,
                    };
                    let way = match *original {
                        "default" => Way::Default,
                        original => Way::Named(original.to_owned()),
                    };
                    Some(Name {
                        way,
                        local: (*local).to_owned(),
                        is_type: is_type || is_type_here,
                    })
                }));
            }
            TokenKind::Word => names.push(name(Way::Default, word(at))),
            TokenKind::Operator if word(at) == "*" && word(at + 1) == "as" => {
                names.push(name(Way::All, word(at + 2)));
                at += 2;
            }
            TokenKind::Operator if word(at) == "," => {}
            // `import name = require("module")`.
            _ => return None,
        }
        at += 1;
    }
    let of = tokens.get(at + 1)?;
    let TokenKind::Node(node) = of.kind else {
        return None;
    };
    let module = &structure.nodes()[node];
    if module.kind != Kind::String {
        return None;
    }
    let tail = &text[of.range.end..range.end];
    let has_a_semicolon = tail.ends_with(';');
    Some(Import {
        names,
        is_type,
        braces,
        module: text[module.inside()].to_owned(),
        quote: text[of.range.clone()].chars().next()?,
        tail: tail.trim_end_matches(';').trim_end().to_owned(),
        has_a_semicolon,
        range,
    })
}

/// What a text exports by a name of its own.
fn exported_by(text: &str, structure: &Structure) -> Vec<Name> {
    let mut found = Vec::new();
    for statement in structure.parts(text, None) {
        let range = statement.range;
        if !text[range.clone()].starts_with("export") {
            continue;
        }
        let tokens = structure.tokens(text, None, range);
        let word = |at: usize| {
            tokens
                .get(at)
                .map_or("", |token| &text[token.range.clone()])
        };
        if word(0) != "export" {
            continue;
        }
        // `export { a, b as c }`, but not what comes from another module.
        if let Some(TokenKind::Node(node)) = tokens.get(1).map(|token| token.kind)
            && word(2) != "from"
        {
            for part in structure.parts(text, Some(node)) {
                let words: Vec<&str> = text[part.range].split_whitespace().collect();
                let (local, given) = match words.as_slice() {
                    [one] => (one, one),
                    [local, "as", given] => (local, given),
                    _ => continue,
                };
                let way = match *given {
                    "default" => Way::Default,
                    given => Way::Named(given.to_owned()),
                };
                found.push(Name {
                    way,
                    local: (*local).to_owned(),
                    is_type: false,
                });
            }
            continue;
        }
        let is_default = word(1) == "default";
        let mut at = 1 + usize::from(is_default);
        while matches!(word(at), "abstract" | "async" | "declare") {
            at += 1;
        }
        let kind = word(at);
        let declares = [
            "class",
            "const",
            "enum",
            "function",
            "interface",
            "let",
            "namespace",
            "type",
            "var",
        ];
        // `const enum Name`, `function* name`.
        at += 1 + usize::from(matches!(word(at + 1), "enum" | "*"));
        let local = word(at);
        if !declares.contains(&kind) || !local.starts_with(is_part_of_a_name) {
            continue;
        }
        found.push(Name {
            way: match is_default {
                true => Way::Default,
                false => Way::Named(local.to_owned()),
            },
            local: local.to_owned(),
            is_type: matches!(kind, "interface" | "type"),
        });
    }
    found
}

// The paths.

fn is_relative(module: &str) -> bool {
    matches!(module, "." | "..") || module.starts_with("./") || module.starts_with("../")
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// The path of a relative module from the root; `None` above the root.
fn resolved(module: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = directory(path)
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in module.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A path from the root as a file writes it after `from`.
fn relative(target: &str, path: &str) -> String {
    let split = |path: &str| -> Vec<String> {
        let parts = path.split('/').filter(|part| !part.is_empty());
        parts.map(str::to_owned).collect()
    };
    let (target, from) = (split(target), split(directory(path)));
    let same = target
        .iter()
        .zip(&from)
        .take_while(|(one, other)| one == other);
    let same = same.count();
    let up = from.len() - same;
    let mut written = match up {
        0 => vec![".".to_owned()],
        _ => vec!["..".to_owned(); up],
    };
    written.extend(target[same..].iter().cloned());
    written.join("/")
}

/// Whether two paths have a common root: both are in the project, or both are outside.
fn are_together(one: &str, other: &str) -> bool {
    one.starts_with('/') == other.starts_with('/')
}

/// A module of the file `from` as the file `to` writes it. `None`: it is that file itself, or there is no way.
fn as_seen_from(module: &str, from: &str, to: &str) -> Option<String> {
    if !is_relative(module) {
        return Some(module.to_owned());
    }
    let target = resolved(module, from).filter(|_| are_together(from, to))?;
    let stem = without_extension(to).trim_start_matches('/');
    let is_itself = [target.as_str(), without_extension(&target)]
        .iter()
        .any(|target| *target == stem || format!("{target}/index") == stem);
    (!is_itself).then(|| relative(&target, to))
}

const EXTENSIONS: [&str; 8] = [".tsx", ".mts", ".cts", ".ts", ".jsx", ".mjs", ".cjs", ".js"];

fn without_extension(path: &str) -> &str {
    let mut known = EXTENSIONS.iter();
    let stem = known.find_map(|extension| path.strip_suffix(extension));
    stem.unwrap_or(path)
}

/// A file as another one imports it: with an extension when the modules beside have one.
fn module_of<'a>(
    path: &str,
    to: &str,
    mut others: impl Iterator<Item = &'a Import>,
) -> Option<String> {
    if !are_together(path, to) {
        return None;
    }
    let stem = without_extension(path);
    let extension = others.find_map(|import| {
        let module = import.module.as_str();
        let extension = &module[without_extension(module).len()..];
        (is_relative(module) && !extension.is_empty()).then_some(extension)
    });
    let written = match extension {
        // The name of the file it is compiled to.
        Some(".js" | ".jsx" | ".mjs" | ".cjs") => {
            let compiled = match &path[stem.len()..] {
                ".mts" | ".mjs" => ".mjs",
                ".cts" | ".cjs" => ".cjs",
                _ => ".js",
            };
            format!("{stem}{compiled}")
        }
        Some(_) => path.to_owned(),
        None => stem.strip_suffix("/index").unwrap_or(stem).to_owned(),
    };
    Some(relative(&written, to))
}

// Writing.

/// The imports as edits of the text: names go into the braces of an import of the same module, the rest is new lines
/// after the last import, or over the first statement.
fn written(
    to: &File<'_>,
    structure: &Structure,
    known: &[Import],
    known_there: &[Import],
    pieces: &[Range<usize>],
    offers: Vec<Offer>,
) -> Vec<Edit> {
    if offers.is_empty() {
        return Vec::new();
    }
    let place = |module: &str| match is_relative(module) {
        true => resolved(module, to.path).unwrap_or_default(),
        false => module.to_owned(),
    };
    let mut edits: Vec<Edit> = Vec::new();
    let mut added: Vec<(usize, Vec<String>)> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    for Offer { name, module, tail } in offers {
        let same = known.iter().position(|import| {
            let is_open = import.braces.is_some() && (name.is_type || !import.is_type);
            is_open && place(&import.module) == place(&module)
        });
        if let (Way::Named(original), Some(at)) = (&name.way, same) {
            let word = specifier(original, &name.local, name.is_type && !known[at].is_type);
            match added.iter_mut().find(|(of, _)| *of == at) {
                Some((_, words)) => words.push(word),
                None => added.push((at, vec![word])),
            }
            continue;
        }
        let line = lines.iter_mut().find(|line| {
            let may_have = match name.way {
                Way::Named(_) => line.all.is_none() && !(line.is_type && line.default.is_some()),
                Way::Default => line.default.is_none() && line.all.is_none() && !line.is_type,
                Way::All => false,
            };
            may_have && line.module == module && line.is_type == name.is_type
        });
        let line = match line {
            Some(line) => line,
            None => {
                lines.push(Line {
                    module,
                    tail,
                    is_type: name.is_type,
                    ..Line::default()
                });
                let last = lines.len() - 1;
                &mut lines[last]
            }
        };
        match &name.way {
            Way::Default => line.default = Some(name.local),
            Way::All => line.all = Some(name.local),
            Way::Named(original) => line.named.push(specifier(original, &name.local, false)),
        }
    }
    for (at, words) in added {
        let braces = known[at].braces.clone().unwrap_or_default();
        edits.push(into_braces(to.text, braces, &words));
    }
    if !lines.is_empty() {
        let like = known.first().or(known_there.first());
        let quote = like.map_or('"', |import| import.quote);
        let end = match like.is_none_or(|import| import.has_a_semicolon) {
            true => ";",
            false => "",
        };
        let lines = lines.iter().map(|line| line.written(quote, end));
        let lines = lines.collect::<Vec<_>>().join("\n");
        let is_pasted = |import: &&Import| {
            let mut pieces = pieces.iter();
            pieces.any(|piece| piece.start <= import.range.start && import.range.end <= piece.end)
        };
        let last = known.iter().rfind(|import| !is_pasted(import));
        edits.push(match last.or(known.last()) {
            Some(last) => (last.range.end..last.range.end, format!("\n{lines}")),
            None => {
                let first = structure.parts(to.text, None).into_iter().find(|part| {
                    // `"use strict"` stays the first one.
                    !to.text[part.range.clone()].starts_with(['"', '\''])
                });
                let at = first.map_or(to.text.len(), |first| first.from);
                (at..at, format!("{lines}\n\n"))
            }
        });
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    edits
}

/// `name`, `original as name`, `type name`.
fn specifier(original: &str, local: &str, is_type: bool) -> String {
    let modifier = if is_type { "type " } else { "" };
    match original == local {
        true => format!("{modifier}{local}"),
        false => format!("{modifier}{original} as {local}"),
    }
}

/// Names after the last one between braces, each on a line of its own if the others are.
fn into_braces(text: &str, inside: Range<usize>, words: &[String]) -> Edit {
    let has = &text[inside.clone()];
    let names = has.trim_end();
    let end = inside.start + names.len();
    if names.is_empty() {
        return (inside, format!(" {} ", words.join(", ")));
    }
    let has_a_comma = names.ends_with(',');
    let line = names.rfind('\n').map(|feed| &names[feed + 1..]);
    let apart = match line {
        Some(line) => format!("\n{}", &line[..line.len() - line.trim_start().len()]),
        None => " ".to_owned(),
    };
    let mut new = String::new();
    if !has_a_comma {
        new.push(',');
    }
    for (index, word) in words.iter().enumerate() {
        new.push_str(&apart);
        new.push_str(word);
        if has_a_comma || index + 1 < words.len() {
            new.push(',');
        }
    }
    (end..end, new)
}

/// An import to write.
#[derive(Default)]
struct Line {
    module: String,
    tail: String,
    is_type: bool,
    default: Option<String>,
    all: Option<String>,
    named: Vec<String>,
}

impl Line {
    fn written(&self, quote: char, end: &str) -> String {
        let modifier = if self.is_type { "type " } else { "" };
        let mut names: Vec<String> = self.default.iter().cloned().collect();
        names.extend(self.all.iter().map(|all| format!("* as {all}")));
        if !self.named.is_empty() {
            names.push(format!("{{ {} }}", self.named.join(", ")));
        }
        let (names, module, tail) = (names.join(", "), &self.module, &self.tail);
        format!("import {modifier}{names} from {quote}{module}{quote}{tail}{end}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = "import fs, { type Stats, readFile as read } from 'node:fs';\n\
        import * as path from \"node:path\";\n\
        import type { User } from '../users/user';\n\
        import { near } from './near';\n\
        import { shared } from '@app/shared';\n\
        import data from './data.json' with { type: 'json' };\n\n\
        export const limit = 10;\n\
        export default class Store {}\n\
        export interface Options {}\n\
        const own = 1;\n\
        export { own as given };\n";

    /// Pastes a piece at `|` of a file and gives the text after it.
    fn pasted(piece: &str, path: &str, marked: &str) -> String {
        let at = marked.find('|').expect("a caret");
        let text = marked.replacen('|', "", 1);
        let paste = vec![(at..at, piece.to_owned())];
        let (after, pieces) = made(&text, &paste);
        let from = File {
            path: "src/store/store.ts",
            language: "typescript",
            text: LIBRARY,
        };
        let to = File {
            path,
            language: "typescriptreact",
            text: &after,
        };
        let imports = imports_of(&from, &to, &pieces);
        let both = composed(&paste, &imports).expect("apart");
        let (by_both, _) = made(&text, &both);
        let (one_by_one, _) = made(&after, &imports);
        assert_eq!(by_both, one_by_one, "one step does the same");
        by_both
    }

    /// N24: only the names the piece uses come with it, the way they were imported there, and the paths are the ones of the
    /// new place.
    #[test]
    fn n24_a_piece_brings_the_imports_of_its_names() {
        let to = "src/api/api.ts";
        let cases = [
            ("read(1)", "import { readFile as read } from 'node:fs';"),
            (
                "fs.a(read)",
                "import fs, { readFile as read } from 'node:fs';",
            ),
            ("path.join()", "import * as path from 'node:path';"),
            ("let a: User", "import type { User } from '../users/user';"),
            ("let a: Stats", "import type { Stats } from 'node:fs';"),
            ("near()", "import { near } from '../store/near';"),
            ("shared()", "import { shared } from '@app/shared';"),
            (
                "data",
                "import data from '../store/data.json' with { type: 'json' };",
            ),
            ("<Store />", "import Store from '../store/store';"),
            (
                "limit + own",
                "import { limit, given as own } from '../store/store';",
            ),
            (
                "let a: Options",
                "import type { Options } from '../store/store';",
            ),
        ];
        for (piece, import) in cases {
            let after = pasted(piece, to, "|");
            assert_eq!(after, format!("{import}\n\n{piece}"), "{piece}");
        }
    }

    /// N24: a member, a key, a word in a string or a comment, a name the piece or the file declares and one that is
    /// imported already need nothing.
    #[test]
    fn n24_a_name_that_is_known_is_not_imported() {
        let to = "src/api/api.ts";
        for piece in [
            "a.near()",
            "b = {near: 1}",
            "'near'",
            "// near",
            "nearest()",
            "const near = 1; near",
            "(near) => near",
            "unknown()",
        ] {
            assert_eq!(pasted(piece, to, "|"), piece);
        }
        let imported = "import { near } from './other';\nnear()";
        assert_eq!(
            pasted("near()", to, "import { near } from './other';\n|"),
            imported
        );
        let declared = "function near() {}\nnear()";
        assert_eq!(pasted("near()", to, "function near() {}\n|"), declared);
        let itself = pasted("near()", "src/store/near.ts", "|");
        assert_eq!(itself, "near()", "it is the file of the name");
        let with_its_import = "import { near } from './near';\nnear()";
        assert_eq!(pasted(with_its_import, to, "|"), with_its_import);
    }

    /// N24: a new import stands after the others and is written as they are; one of a module that is there already gets
    /// the name between its braces.
    #[test]
    fn n24_the_imports_are_written_as_the_ones_of_the_file() {
        let to = "src/api/api.ts";
        let after = pasted(
            "near()",
            to,
            "import a from \"a\"\nimport b from \"b\"\n\n|",
        );
        let expected = "import a from \"a\"\nimport b from \"b\"\nimport { near } from \"../store/near\"\n\nnear()";
        assert_eq!(after, expected);
        let after = pasted("near()", to, "import { far } from '../store/near';\n|");
        assert_eq!(after, "import { far, near } from '../store/near';\nnear()");
        let after = pasted("near()", to, "import {\n  far,\n} from '../store/near';\n|");
        assert_eq!(
            after,
            "import {\n  far,\n  near,\n} from '../store/near';\nnear()"
        );
        let after = pasted("near()", to, "import {\n  far\n} from '../store/near';\n|");
        assert_eq!(
            after,
            "import {\n  far,\n  near\n} from '../store/near';\nnear()"
        );
        let after = pasted("near()", to, "import {} from '../store/near';\n|");
        assert_eq!(after, "import { near } from '../store/near';\nnear()");
        let types = "import type { Far } from '../store/near';\n";
        let after = pasted("near()", to, &format!("{types}|"));
        assert_eq!(
            after,
            format!("{types}import {{ near }} from '../store/near';\nnear()")
        );
        let after = pasted("a as User", to, "import { a } from '../users/user';\n|");
        assert_eq!(
            after,
            "import { a, type User } from '../users/user';\na as User"
        );
        let after = pasted("limit", to, "import a from './a.js';\n|");
        assert_eq!(
            after,
            "import a from './a.js';\nimport { limit } from '../store/store.js';\nlimit"
        );
        let after = pasted("limit", to, "'use strict';\n// About.\nrun();\n|");
        let expected =
            "'use strict';\nimport { limit } from '../store/store';\n\n// About.\nrun();\nlimit";
        assert_eq!(after, expected);
    }

    /// N24: the paths of the modules from another directory, up, down and beside.
    #[test]
    fn n24_a_module_is_written_from_its_new_place() {
        let seen = |module: &str, to: &str| as_seen_from(module, "src/a/b.ts", to);
        let seen = |module: &str, to: &str| seen(module, to).unwrap_or_default();
        assert_eq!(seen("./c", "src/a/d.ts"), "./c");
        assert_eq!(seen("./c", "src/d.ts"), "./a/c");
        assert_eq!(seen("./c", "d.ts"), "./src/a/c");
        assert_eq!(seen("../c/d", "lib/x/y.ts"), "../../src/c/d");
        assert_eq!(seen(".", "src/d.ts"), "./a");
        assert_eq!(seen("react", "src/d.ts"), "react");
        assert_eq!(seen("../../../c", "src/d.ts"), "", "above the root");
        assert_eq!(seen("./c", "/tmp/d.ts"), "", "outside of the project");
        assert_eq!(seen("../d", "src/d/index.ts"), "", "itself");
        assert_eq!(seen("../d.js", "src/d.ts"), "", "itself");
    }

    /// N24: the two steps are one: an import in the piece, over it, below it; one across the edge of the piece is given up.
    #[test]
    fn n24_a_paste_and_its_imports_are_one_edit() {
        let paste = [(4..6, "[piece]".to_owned())];
        let both = |second: &[Edit]| {
            let edits = composed(&paste, second)?;
            Some(made("0123456789", &edits).0)
        };
        let new = |range: Range<usize>| (range, "+".to_owned());
        assert_eq!(both(&[]).as_deref(), Some("0123[piece]6789"));
        assert_eq!(both(&[new(1..2)]).as_deref(), Some("0+23[piece]6789"));
        assert_eq!(both(&[new(4..4)]).as_deref(), Some("0123+[piece]6789"));
        assert_eq!(both(&[new(5..6)]).as_deref(), Some("0123[+iece]6789"));
        assert_eq!(both(&[new(11..11)]).as_deref(), Some("0123[piece]+6789"));
        assert_eq!(both(&[new(13..14)]).as_deref(), Some("0123[piece]67+9"));
        assert_eq!(
            both(&[new(0..0), new(7..7), new(15..15)]).as_deref(),
            Some("+0123[pi+ece]6789+")
        );
        assert_eq!(both(&[new(3..5)]), None);
        assert_eq!(both(&[new(10..12)]), None);
    }
}
