//! The files that import what moved to another file (N19, NV-150, docs/decisions/0187): the name of the module changes, or
//! the moved names get an import of their own beside the old one.

use std::{collections::BTreeSet, ops::Range};

use super::taken::out_of_the_list;
use crate::editor::{
    refactor::{code::Code, removal::whole},
    syntax::{Id, Kind, Role},
};

/// What changes in a file, and the places that take the module as a whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    pub edits: Vec<(Range<usize>, String)>,
    pub unsure: Vec<Range<usize>>,
}

/// What moved, for the files that import it.
pub struct Went<'a> {
    pub names: &'a BTreeSet<String>,
    /// The ones that are types only.
    pub types: &'a BTreeSet<String>,
}

/// `named`: the places of a text that name the module, without their quotes, with the name of the other one. `None` for
/// that: the file is the other one itself, and imports nothing from itself.
pub fn followed(code: &Code, named: &[(Range<usize>, Option<String>)], went: &Went) -> Followed {
    let mut followed = Followed::default();
    for (range, new) in named {
        let importer = Importer {
            code,
            went,
            named: range,
            new: new.as_deref(),
        };
        importer.follow(&mut followed);
    }
    followed
}

struct Importer<'a> {
    code: &'a Code,
    went: &'a Went<'a>,
    named: &'a Range<usize>,
    new: Option<&'a str>,
}

impl Importer<'_> {
    fn follow(&self, followed: &mut Followed) {
        let syntax = &self.code.syntax;
        let string = syntax.at(self.named);
        let around = syntax.parent(string);
        let around = around.filter(|_| syntax.kind(string) == Kind::String);
        let Some(around) = around else {
            followed.unsure.push(self.named.clone());
            return;
        };
        match (syntax.kind(around), syntax.role(string)) {
            (Kind::Import, Role::Source) => self.of_a_list(around, string, "import", followed),
            (Kind::Export, Role::Source) => match syntax.has_word(&self.code.text, around, "*") {
                true => self.of_all(around, string, followed),
                false => self.of_a_list(around, string, "export", followed),
            },
            // `import('./a').A` as a type.
            (Kind::Type, Role::Source) => {
                let key = syntax.child(around, Role::Key);
                match (
                    key.is_some_and(|key| self.goes(self.code.of(key))),
                    self.new,
                ) {
                    (true, Some(new)) => followed.edits.push((self.named.clone(), new.to_owned())),
                    (true, None) => followed.unsure.push(syntax.range(around)),
                    (false, _) => {}
                }
            }
            (Kind::Call, Role::Argument) => followed.unsure.push(syntax.range(around)),
            _ => followed.unsure.push(self.named.clone()),
        }
    }

    fn goes(&self, name: &str) -> bool {
        self.went.names.contains(name)
    }

    /// `import { … } from` and `export { … } from`.
    fn of_a_list(&self, statement: Id, string: Id, word: &str, followed: &mut Followed) {
        let code = self.code;
        let syntax = &code.syntax;
        let all: Vec<Id> = syntax.all(statement, Role::Item).collect();
        if let Some(whole) = all.iter().find(|id| syntax.kind(**id) == Kind::ImportedAll) {
            self.of_a_whole(*whole, followed);
        }
        let is_named = |id: &Id| matches!(syntax.kind(*id), Kind::Imported | Kind::Exported);
        let named: Vec<Id> = all.iter().copied().filter(is_named).collect();
        let such = named.iter().copied().filter(|item| {
            let own = [Role::Key, Role::Value, Role::Name];
            let own = own.into_iter().find_map(|role| syntax.child(*item, role));
            own.is_some_and(|own| self.goes(code.of(own)))
        });
        let such: Vec<Id> = such.collect();
        if such.is_empty() {
            return;
        }
        let Some(new) = self.new else {
            // The file has the declaration itself now; another name for it is not one it declares.
            let has_another = such.iter().filter(|item| code.of(**item).contains(" as "));
            let has_another: Vec<_> = has_another.map(|item| syntax.range(*item)).collect();
            if word == "export" || !has_another.is_empty() {
                followed
                    .unsure
                    .extend(such.iter().map(|item| syntax.range(*item)));
                return;
            }
            followed
                .edits
                .extend(self.without(statement, &all, &named, &such));
            return;
        };
        let is_a_type = syntax.has_word(&code.text, statement, "type");
        let entries: Vec<&str> = such.iter().map(|item| code.of(*item)).collect();
        let entries = entries.join(", ");
        // One of the other file is there: the names go into it.
        let beside = syntax
            .children(syntax.root())
            .iter()
            .copied()
            .find(|other| {
                let source = syntax.child(*other, Role::Source);
                let is_of_it =
                    source.is_some_and(|source| code.of(source).trim_matches(['\'', '"']) == new);
                is_of_it
                    && syntax.kind(*other) == syntax.kind(statement)
                    && syntax.has_word(&code.text, *other, "type") == is_a_type
            });
        let last = beside.and_then(|other| syntax.all(other, Role::Item).filter(is_named).last());
        if let Some(last) = last {
            let end = syntax.range(last).end;
            followed.edits.push((end..end, format!(", {entries}")));
            followed
                .edits
                .extend(self.without(statement, &all, &named, &such));
            return;
        }
        if such.len() == all.len() {
            followed.edits.push((self.named.clone(), new.to_owned()));
            return;
        }
        let quote = &code.of(string)[..1];
        let end = if code.of(statement).ends_with(';') {
            ";"
        } else {
            ""
        };
        let of_types = if is_a_type { " type" } else { "" };
        let at = syntax.range(statement).end;
        let line = format!("\n{word}{of_types} {{ {entries} }} from {quote}{new}{quote}{end}");
        followed
            .edits
            .extend(self.without(statement, &all, &named, &such));
        followed.edits.push((at..at, line));
    }

    /// The statement without some of its names, or none of it.
    fn without(
        &self,
        statement: Id,
        all: &[Id],
        named: &[Id],
        such: &[Id],
    ) -> Vec<(Range<usize>, String)> {
        let code = self.code;
        let syntax = &code.syntax;
        let gone = if such.len() == all.len() {
            vec![whole(code, statement)]
        } else if such.len() == named.len() {
            // `import a, { b }`: the braces go too.
            let before = all.iter().rfind(|id| !named.contains(id));
            let last = named.last().map_or(0, |last| syntax.range(*last).end);
            let close = code.text[last..].find('}').map_or(last, |at| last + at + 1);
            before
                .map(|id| syntax.range(*id).end..close)
                .into_iter()
                .collect()
        } else {
            out_of_the_list(code, named, such)
        };
        gone.into_iter()
            .map(|range| (range, String::new()))
            .collect()
    }

    /// `import * as a`: the usages say which of the names they take.
    fn of_a_whole(&self, item: Id, followed: &mut Followed) {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let name = syntax.child(item, Role::Name);
        let usages = name.and_then(|name| names.declared(name));
        let usages = usages.map_or(&[][..], |of| names.usages(of)).iter();
        for usage in usages {
            match self.code.key_behind(*usage) {
                Some(key) if !self.goes(self.code.of(key)) => {}
                Some(key) => {
                    followed
                        .unsure
                        .push(syntax.range(*usage).start..syntax.range(key).end);
                }
                None => followed.unsure.push(syntax.range(*usage)),
            }
        }
    }

    /// `export * from './a'` gave the names to others, who still want them.
    fn of_all(&self, statement: Id, string: Id, followed: &mut Followed) {
        let code = self.code;
        let syntax = &code.syntax;
        // `export * as a` gives the names as the parts of one.
        let is_one = syntax.child(statement, Role::Key).is_some();
        let Some(new) = self.new.filter(|_| !is_one) else {
            followed.unsure.push(syntax.range(statement));
            return;
        };
        let gives_all = |other: &Id| {
            let source = syntax.child(*other, Role::Source);
            source.is_some_and(|source| code.of(source).trim_matches(['\'', '"']) == new)
                && syntax.kind(*other) == Kind::Export
                && syntax.has_word(&code.text, *other, "*")
        };
        if syntax.children(syntax.root()).iter().any(gives_all) {
            return;
        }
        let quote = &code.of(string)[..1];
        let end = if code.of(statement).ends_with(';') {
            ";"
        } else {
            ""
        };
        let is_a_type = syntax.has_word(&code.text, statement, "type");
        let (types, values): (Vec<&String>, Vec<&String>) = self
            .went
            .names
            .iter()
            .partition(|name| is_a_type || self.went.types.contains(*name));
        let mut lines = String::new();
        for (word, names) in [("export type", types), ("export", values)] {
            if !names.is_empty() {
                let names: Vec<&str> = names.into_iter().map(String::as_str).collect();
                let names = names.join(", ");
                lines += &format!("\n{word} {{ {names} }} from {quote}{new}{quote}{end}");
            }
        }
        let at = syntax.range(statement).end;
        followed.edits.push((at..at, lines));
    }
}
