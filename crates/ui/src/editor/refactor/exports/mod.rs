//! A default export becomes one with a name, and back (N48, NV-153, docs/decisions/0187): the text with the export here,
//! the files that import it in [`importers`]. All of it is one step of undo.

use std::{collections::HashSet, ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Parameter},
    documents::Documents as _,
    errors::ApiError,
    positions::Lines,
    text::{Position, Range as TextRange},
    values::{Value, ValueKind},
};

use super::{
    asked,
    code::{Code, Refused},
    conflicts::Conflict,
    file_names::name_in,
    introduce::{code_in_front, refuse},
    moving::{Services, Wanted},
    plan::{Change, Plan},
    preview::Pending,
    specifiers::reads_as,
    symbol::{CHARACTER, LINE, Rename},
};
use crate::{
    editor::{
        plugin::PATH,
        syntax::{Id, Kind, Role},
        text,
    },
    window::State,
};

pub mod importers;
#[cfg(test)]
mod tests;

/// The command at the caret; it runs [`CHANGE_EXPORT`].
pub const CONVERT_EXPORT: &str = "editor.convert-export";
/// The same for a place of a document: `path`, `line`, `character`.
pub const CHANGE_EXPORT: &str = "editor.change-export";

/// The parameters of a command about a place of a document.
pub fn parameters_of_a_place() -> Vec<Parameter> {
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: true,
    };
    vec![
        parameter(PATH, ValueKind::Text),
        parameter(LINE, ValueKind::Integer),
        parameter(CHARACTER, ValueKind::Integer),
    ]
}

/// Its arguments.
pub fn arguments_of_a_place(path: &str, position: Position) -> Vec<Argument> {
    let number = |name: &str, value: u32| Argument::new(name, Value::Integer(value.into()));
    vec![
        Argument::new(PATH, path),
        number(LINE, position.line),
        number(CHARACTER, position.character),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Becomes {
    Named,
    Default,
}

/// An export that gets to be another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub becomes: Becomes,
    /// The name that the other files import, or did.
    pub name: String,
    /// What changes in its own text.
    pub edits: Vec<(Range<usize>, String)>,
}

/// The export at a place of the file `path`. In a function or a class only what stands before its body counts.
pub fn export_at(code: &Code, caret: usize, path: &str) -> Result<Export, Refused> {
    let syntax = &code.syntax;
    let touching = syntax.touching(caret);
    let is_a_statement = |id: &&Id| syntax.parent(**id) == Some(syntax.root());
    let statement = *touching
        .iter()
        .find(is_a_statement)
        .ok_or(Refused::NotAnExport)?;
    let has = |word: &str| syntax.has_word(&code.text, statement, word);
    let export = match syntax.kind(statement) {
        Kind::ExportValue if has("default") => of_a_value(code, statement, path),
        Kind::Export if syntax.child(statement, Role::Source).is_none() => {
            let mut items = touching.iter().copied();
            let item = items.find(|id| syntax.kind(*id) == Kind::Exported);
            item.and_then(|item| of_an_item(code, item))
        }
        // `export { a } from './b'` declares nothing here.
        Kind::Export => None,
        Kind::Function | Kind::Class | Kind::Interface if has("export") && has("default") => {
            before_the_body(code, statement, caret).then(|| of_a_default(code, statement, path))
        }
        _ if has("export") && before_the_body(code, statement, caret) => {
            Some(of_a_named(code, statement)?)
        }
        _ => None,
    };
    let export = export.ok_or(Refused::NotAnExport)?;
    let there = exported(code);
    match export.becomes {
        Becomes::Default if there.contains("default") => Err(Refused::HasADefaultExport),
        Becomes::Named if there.contains(&export.name) => Err(Refused::IsExported(export.name)),
        _ => Ok(export),
    }
}

fn before_the_body(code: &Code, statement: Id, caret: usize) -> bool {
    let syntax = &code.syntax;
    let declarator = syntax.child(statement, Role::Item);
    let of = declarator.unwrap_or(statement);
    let body = syntax.child(of, Role::Body);
    let body = body.or_else(|| syntax.child(of, Role::Value));
    body.is_none_or(|body| caret <= syntax.range(body).start)
}

/// The names that a text exports.
fn exported(code: &Code) -> HashSet<String> {
    let (syntax, names) = (&code.syntax, &code.names);
    let root = syntax.root();
    let mut found = HashSet::new();
    for statement in syntax.children(root).iter().copied() {
        let has = |word: &str| syntax.has_word(&code.text, statement, word);
        if has("default") {
            found.insert("default".to_owned());
        } else if syntax.kind(statement) == Kind::Export {
            for item in syntax.all(statement, Role::Item) {
                let name = syntax.child(item, Role::Name);
                let name = name.or_else(|| syntax.child(item, Role::Value));
                found.extend(name.map(|name| code.of(name).to_owned()));
            }
        } else if has("export") {
            let declared = names.declarations().map(|(_, declaration)| declaration);
            let declared = declared.filter(|declaration| {
                declaration.scope == root && syntax.is_in(declaration.node, statement)
            });
            found.extend(declared.map(|declaration| code.of(declaration.name).to_owned()));
        }
    }
    found
}

/// `export default a;` and `export default <a value>;`.
fn of_a_value(code: &Code, statement: Id, path: &str) -> Option<Export> {
    let (syntax, names) = (&code.syntax, &code.names);
    let value = syntax.child(statement, Role::Value)?;
    let bare = syntax.bare(value);
    let own = syntax.range(statement);
    let is_declared = syntax.kind(bare) == Kind::Name
        && (names.declared(bare).is_some()
            || names.known_type_at(syntax, bare, code.of(bare)).is_some());
    let (name, edit) = match is_declared {
        true => {
            let name = code.of(bare).to_owned();
            let end = if code.of(statement).ends_with(';') {
                ";"
            } else {
                ""
            };
            let list = format!("export {{ {name} }}{end}");
            (name, (own, list))
        }
        false => {
            let name = match has_tags(code, value) {
                true => as_a_class(&name_in(path)),
                false => name_in(path),
            };
            let name = code.free_name(&name, syntax.root());
            let head = format!("export const {name} = ");
            (name, (own.start..syntax.range(value).start, head))
        }
    };
    Some(Export {
        becomes: Becomes::Named,
        name,
        edits: vec![edit],
    })
}

/// `a`, `a as b` and `a as default` of an `export { … }`.
fn of_an_item(code: &Code, item: Id) -> Option<Export> {
    let syntax = &code.syntax;
    let value = syntax.child(item, Role::Value)?;
    let name = syntax.child(item, Role::Name).map(|name| code.of(name));
    let behind = syntax.range(value).end..syntax.range(item).end;
    let own = code.of(value);
    let (becomes, name, new) = match name {
        Some("default") => (Becomes::Named, own, ""),
        _ => (Becomes::Default, name.unwrap_or(own), " as default"),
    };
    Some(Export {
        becomes,
        name: name.to_owned(),
        edits: vec![(behind, new.to_owned())],
    })
}

/// The statement and, for a function with several signatures, the others of its name.
fn with_its_signatures(code: &Code, statement: Id) -> Vec<Id> {
    let syntax = &code.syntax;
    let name = |id: Id| syntax.child(id, Role::Name).map(|name| code.of(name));
    let own = name(statement);
    if syntax.kind(statement) != Kind::Function || own.is_none() {
        return vec![statement];
    }
    let all = syntax.children(syntax.root()).iter().copied();
    let such = all.filter(|id| {
        let is_exported = syntax.has_word(&code.text, *id, "export");
        syntax.kind(*id) == Kind::Function && name(*id) == own && is_exported
    });
    such.collect()
}

/// A word before a declaration with the blanks behind it.
fn word(code: &Code, statement: Id, word: &str) -> Option<Range<usize>> {
    let mut modifiers = code.syntax.all(statement, Role::Modifier);
    let own = code
        .syntax
        .range(modifiers.find(|id| code.of(*id) == word)?);
    let rest = &code.text[own.end..];
    Some(own.start..own.end + rest.len() - rest.trim_start().len())
}

/// `export default function …`.
fn of_a_default(code: &Code, statement: Id, path: &str) -> Export {
    let syntax = &code.syntax;
    let all = with_its_signatures(code, statement);
    let words = all.iter().filter_map(|id| word(code, *id, "default"));
    let mut edits: Vec<_> = words.map(|word| (word, String::new())).collect();
    let name = match syntax.child(statement, Role::Name) {
        Some(name) => code.of(name).to_owned(),
        None => {
            let is_a_class = syntax.kind(statement) == Kind::Class;
            let wanted = match is_a_class || has_tags(code, statement) {
                true => as_a_class(&name_in(path)),
                false => name_in(path),
            };
            let name = code.free_name(&wanted, syntax.root());
            let keyword = if is_a_class { "class" } else { "function" };
            // Only `async` and `abstract` stand between them.
            let from = edits.first().map_or(0, |(word, _)| word.end);
            if let Some(at) = code.text[from..].find(keyword) {
                let at = from + at + keyword.len();
                let rest = &code.text[at..];
                let star = rest.trim_start().starts_with('*') && !is_a_class;
                let behind = match star {
                    true => rest.find('*').map_or(0, |star| star + 1),
                    false => 0,
                };
                let blanks = match is_a_class {
                    true => 0,
                    false => {
                        let rest = &rest[behind..];
                        rest.len() - rest.trim_start().len()
                    }
                };
                let at = at + behind;
                edits.push((at..at + blanks, format!(" {name}")));
            }
            name
        }
    };
    Export {
        becomes: Becomes::Named,
        name,
        edits,
    }
}

/// A component begins with a capital.
fn has_tags(code: &Code, id: Id) -> bool {
    let mut inside = code.syntax.inside(id);
    inside.any(|id| code.syntax.kind(id) == Kind::Element)
}

fn as_a_class(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// `export function …`, `export const …`: what cannot have `default` before it gets a statement of its own.
fn of_a_named(code: &Code, statement: Id) -> Result<Export, Refused> {
    let syntax = &code.syntax;
    let mut declared = statement;
    if syntax.kind(statement) == Kind::Variables {
        let mut items = syntax.all(statement, Role::Item);
        let only = items.next().filter(|_| items.next().is_none());
        declared = only.ok_or(Refused::ExportsSeveral)?;
    }
    let name = syntax.child(declared, Role::Name);
    let is_one = |name: &Id| syntax.kind(*name) == Kind::Binding;
    let name = name.filter(is_one).ok_or(Refused::ExportsSeveral)?;
    let name = code.of(name).to_owned();
    let all = with_its_signatures(code, statement);
    let words = all.iter().filter_map(|id| word(code, *id, "export"));
    let takes_the_word = matches!(
        syntax.kind(statement),
        Kind::Function | Kind::Class | Kind::Interface
    ) && !syntax.has_word(&code.text, statement, "declare");
    let edits = match takes_the_word {
        true => words
            .map(|word| (word.end..word.end, "default ".to_owned()))
            .collect(),
        false => {
            let mut edits: Vec<_> = words.map(|word| (word, String::new())).collect();
            let at = code.behind(all.last().copied().unwrap_or(statement));
            let end = if code.has_semicolons() { ";" } else { "" };
            edits.push((at..at, format!("\n\nexport default {name}{end}")));
            edits
        }
    };
    Ok(Export {
        becomes: Becomes::Default,
        name,
        edits,
    })
}

/// The command at the caret.
pub fn convert(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let Some(tab) = editor.tab(id) else {
        return Ok(());
    };
    let (path, caret) = (tab.name.clone(), tab.edit.focus);
    if let Err(refused) = export_at(&code, caret, &path) {
        refuse(editor, &refused);
        return Ok(());
    }
    let position = text::position(&code.text, caret);
    asked::run(editor, CHANGE_EXPORT, arguments_of_a_place(&path, position));
    Ok(())
}

impl Services {
    /// The changes of [`CHANGE_EXPORT`] by its arguments; `None`: there is no such export any more.
    pub async fn changing_an_export(&self, args: &[Argument]) -> Result<Option<Pending>, ApiError> {
        // The place is said as the one of a rename is.
        let Rename { path, position, .. } = Rename::of(args);
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.clone()) else {
            return Ok(None);
        };
        let caret = Lines::new(&text).offset(&text, position);
        let Ok(export) = export_at(&code, caret, &path) else {
            return Ok(None);
        };
        let changes = |edits: Vec<(Range<usize>, String)>| {
            let changes = edits.into_iter();
            changes.map(|(range, new)| Change::code(range, new))
        };
        let mut plan = Plan::default();
        plan.add(
            path.clone(),
            text,
            changes(export.edits.clone()).collect::<Vec<_>>(),
        );
        let mut conflicts = Vec::new();
        let wanted = Wanted {
            references: true,
            mentions: false,
        };
        for document in self.naming(&path, false, wanted).await?.documents {
            let language = self.documents.language_of(document.name.clone());
            let named: Vec<Range<usize>> =
                document.changes.into_iter().map(|it| it.range).collect();
            let mut meets = |ranges: Vec<Range<usize>>, what: &str| {
                let lines = Lines::new(&document.text);
                conflicts.extend(ranges.into_iter().map(|range| Conflict {
                    path: document.name.clone(),
                    range: lines.range(&document.text, range),
                    what: what.to_owned(),
                }));
            };
            let Some(code) = Code::read(&language, document.text.clone()) else {
                // The script of a component is not read by the refactorings; a page or a style imports no names.
                if reads_as(&document.name, &language) != language {
                    meets(named, &t!("editor.refactor.conflicts.not_read"));
                }
                continue;
            };
            let followed = importers::followed(&code, &named, &export);
            let what = t!("editor.refactor.conflicts.as_a_whole", name = export.name);
            meets(followed.unsure, &what);
            let mut own = Plan::default();
            own.add(
                document.name,
                document.text,
                changes(followed.edits).collect(),
            );
            plan.join(own);
        }
        conflicts.sort_by_key(|conflict| {
            let TextRange { start, .. } = conflict.range;
            (conflict.path.clone(), start.line, start.character)
        });
        Ok(Some(Pending {
            from: export.name,
            to: String::new(),
            change: None,
            plan,
            conflicts,
        }))
    }
}
