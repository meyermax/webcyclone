//! The files that import what is exported another way now (N48, NV-153): the lines of `import` and `export … from`, the
//! members of `import * as`, `import()` and `require`. The name that a file has for it stays, so nothing in it clashes.

use std::ops::Range;

use super::{Becomes, Export};
use crate::editor::{
    refactor::{code::Code, removal::out_of_a_list},
    syntax::{Id, Kind, Role},
};

/// What changes in a file, and the places where the code does not say what it takes from the module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    pub edits: Vec<(Range<usize>, String)>,
    pub unsure: Vec<Range<usize>>,
}

/// `named`: the places of the text that name the module, without their quotes.
pub fn followed(code: &Code, named: &[Range<usize>], export: &Export) -> Followed {
    let (from, to) = match export.becomes {
        Becomes::Named => ("default", export.name.as_str()),
        Becomes::Default => (export.name.as_str(), "default"),
    };
    let mut importer = Importer {
        code,
        from,
        to,
        becomes: export.becomes,
        followed: Followed::default(),
    };
    for range in named {
        importer.follow(range);
    }
    importer.followed
}

struct Importer<'a> {
    code: &'a Code,
    /// The word that the module says it by, and the new one.
    from: &'a str,
    to: &'a str,
    becomes: Becomes,
    followed: Followed,
}

impl Importer<'_> {
    fn edit(&mut self, range: Range<usize>, new: impl Into<String>) {
        self.followed.edits.push((range, new.into()));
    }

    fn follow(&mut self, named: &Range<usize>) {
        let syntax = &self.code.syntax;
        let string = syntax.at(named);
        let around = syntax.parent(string);
        let around = around.filter(|_| syntax.kind(string) == Kind::String);
        let Some(around) = around else {
            self.followed.unsure.push(named.clone());
            return;
        };
        match (syntax.kind(around), syntax.role(string)) {
            (Kind::Import, Role::Source) => self.of_an_import(around),
            (Kind::Export, Role::Source) => self.of_an_export(around),
            // `import('./a').default` as a type.
            (Kind::Type, Role::Source) => match syntax.child(around, Role::Key) {
                Some(key) => self.of_a_key(key),
                None => self.followed.unsure.push(syntax.range(around)),
            },
            (Kind::Call, Role::Argument) => self.of_a_call(around),
            _ => self.followed.unsure.push(named.clone()),
        }
    }

    fn of_a_key(&mut self, key: Id) {
        if self.code.of(key) == self.from {
            self.edit(self.code.syntax.range(key), self.to);
        }
    }

    /// `a`, or `a as b` when the file has another name for it.
    fn entry(&self, local: &str) -> String {
        match self.to == local {
            true => local.to_owned(),
            false => format!("{} as {local}", self.to),
        }
    }

    fn of_an_import(&mut self, import: Id) {
        let code = self.code;
        let syntax = &code.syntax;
        let items: Vec<Id> = syntax.all(import, Role::Item).collect();
        let of_a_kind = |kind| {
            let items = items.iter().copied();
            items.filter(move |id| syntax.kind(*id) == kind)
        };
        let default = of_a_kind(Kind::ImportedDefault).next();
        let all = of_a_kind(Kind::ImportedAll).next();
        let named: Vec<Id> = of_a_kind(Kind::Imported).collect();
        if let Some(name) = all.and_then(|all| syntax.child(all, Role::Name)) {
            self.of_a_whole(name);
        }
        let word_of = |item: Id| {
            let key = syntax.child(item, Role::Key);
            key.or_else(|| syntax.child(item, Role::Name))
        };
        let from = self.from;
        let such = named.iter().copied().filter(|item| {
            let word = word_of(*item);
            word.is_some_and(|word| code.of(word) == from)
        });
        let such: Vec<Id> = such.collect();
        let local = |item: Id| {
            syntax
                .child(item, Role::Name)
                .map_or("", |name| code.of(name))
        };
        let is_a_type = syntax.has_word(&code.text, import, "type");
        for (at, item) in such.iter().copied().enumerate() {
            let is_a_default = self.becomes == Becomes::Default
                && at == 0
                && default.is_none()
                && !syntax.has_word(&code.text, item, "type")
                // `import type a, { b }` is not allowed.
                && (named.len() == 1 || !is_a_type);
            if !is_a_default {
                let start = word_of(item).map_or(0, |word| syntax.range(word).start);
                let entry = self.entry(local(item));
                self.edit(start..syntax.range(item).end, entry);
                continue;
            }
            let own = syntax.range(item);
            let open = code.text[..syntax.range(named[0]).start].rfind('{');
            let Some(open) = open else {
                continue;
            };
            if named.len() > 1 {
                self.edit(open..open, format!("{}, ", local(item)));
                self.edit(out_of_a_list(code, item), "");
            } else if let Some(close) = code.text[own.end..].find('}') {
                self.edit(open..own.end + close + 1, local(item));
            }
        }
        if let Some(default) = default.filter(|_| self.becomes == Becomes::Named) {
            self.of_a_default(import, default, all, named.first().copied());
        }
    }

    /// `import a from './a'`, where the module has no default export any more.
    fn of_a_default(&mut self, import: Id, default: Id, all: Option<Id>, first: Option<Id>) {
        let code = self.code;
        let syntax = &code.syntax;
        let own = syntax.range(default);
        let entry = self.entry(code.of(default));
        let source = syntax.child(import, Role::Source);
        let source = source.map_or("", |source| code.of(source));
        if let Some(all) = all {
            // `import a, * as b`: the names have a line of their own.
            let start = syntax.range(import).start;
            let word = match syntax.has_word(&code.text, import, "type") {
                true => "import type",
                false => "import",
            };
            let end = if code.of(import).ends_with(';') {
                ";"
            } else {
                ""
            };
            let line = format!("{word} {{ {entry} }} from {source}{end}\n");
            self.edit(start..start, line);
            self.edit(own.start..syntax.range(all).start, "");
            return;
        }
        let Some(first) = first else {
            let rest = &code.text[own.end..syntax.range(import).end];
            match rest.trim_start().starts_with(',') {
                // `import a, {} from`: nobody writes it.
                true => self.followed.unsure.push(own),
                false => self.edit(own, format!("{{ {entry} }}")),
            }
            return;
        };
        let first = syntax.range(first).start;
        let gap = &code.text[own.end..first];
        let brace = gap.find('{').unwrap_or_default();
        let blanks = match gap[brace..].contains('\n') {
            true => gap[brace + 1..].to_owned(),
            false => " ".to_owned(),
        };
        self.edit(own.start..own.end + brace, "");
        self.edit(first..first, format!("{entry},{blanks}"));
    }

    fn of_an_export(&mut self, export: Id) {
        let code = self.code;
        let syntax = &code.syntax;
        let items: Vec<Id> = syntax.all(export, Role::Item).collect();
        if syntax.has_word(&code.text, export, "*") {
            if syntax.child(export, Role::Key).is_some() {
                self.followed.unsure.push(syntax.range(export));
            } else if self.becomes == Becomes::Default {
                // `export *` leaves the default one out.
                let source = syntax.child(export, Role::Source);
                let source = source.map_or("", |source| code.of(source));
                let word = match syntax.has_word(&code.text, export, "type") {
                    true => "export type",
                    false => "export",
                };
                let end = if code.of(export).ends_with(';') {
                    ";"
                } else {
                    ""
                };
                let line = format!("\n{word} {{ default as {} }} from {source}{end}", self.from);
                let at = code.behind(export);
                self.edit(at..at, line);
            }
            return;
        }
        for item in items {
            let value = syntax.child(item, Role::Value);
            let Some(value) = value.filter(|value| code.of(*value) == self.from) else {
                continue;
            };
            let given = syntax.child(item, Role::Name);
            let entry = self.entry(given.map_or(self.from, |given| code.of(given)));
            self.edit(syntax.range(value).start..syntax.range(item).end, entry);
        }
    }

    /// The usages of a name that has all of the module.
    fn of_a_whole(&mut self, name: Id) {
        let (syntax, names) = (&self.code.syntax, &self.code.names);
        let usages = names.declared(name).map(|of| names.usages(of));
        for usage in usages.unwrap_or_default().iter().copied() {
            match self.code.key_behind(usage) {
                Some(key) => self.of_a_key(key),
                None => self.followed.unsure.push(syntax.range(usage)),
            }
        }
    }

    /// `import('./a')`, `require('./a')` and the calls of a test that put something in place of the module.
    fn of_a_call(&mut self, call: Id) {
        let code = self.code;
        let syntax = &code.syntax;
        let callee = syntax
            .child(call, Role::Callee)
            .map_or("", |callee| code.of(callee));
        if !matches!(callee, "import" | "require") {
            // `jest.mock('./a', () => ({ default: … }))`.
            if syntax.all(call, Role::Argument).count() > 1 {
                self.followed.unsure.push(syntax.range(call));
            }
            return;
        }
        let mut value = call;
        let mut is_there = callee == "require";
        while let Some(around) = syntax.parent(value)
            && matches!(
                syntax.kind(around),
                Kind::Await | Kind::Parenthesized | Kind::NonNull
            )
        {
            is_there |= syntax.kind(around) == Kind::Await;
            value = around;
        }
        let around = syntax.parent(value).unwrap_or(syntax.root());
        let name = syntax.child(around, Role::Name);
        match (syntax.kind(around), syntax.role(value), name) {
            (Kind::ExpressionStatement, ..) => {}
            (Kind::Member, Role::Object, Some(name)) if is_there => self.of_a_key(name),
            (Kind::Member, Role::Object, Some(name)) if code.of(name) == "then" => {
                match self.parameter_of_then(around) {
                    Some(parameter) => self.of_a_binding(parameter),
                    None => self.followed.unsure.push(syntax.range(call)),
                }
            }
            (Kind::Declarator | Kind::ImportEquals, Role::Value, Some(name)) if is_there => {
                self.of_a_binding(name);
            }
            _ => self.followed.unsure.push(syntax.range(call)),
        }
    }

    /// `m` of `import('./a').then((m) => …)`.
    fn parameter_of_then(&self, member: Id) -> Option<Id> {
        let syntax = &self.code.syntax;
        let call = syntax.parent(member)?;
        let is_called = syntax.kind(call) == Kind::Call && syntax.role(member) == Role::Callee;
        let function = syntax
            .child(call, Role::Argument)
            .filter(|_| is_called)
            .map(|function| syntax.bare(function))?;
        let parameters = syntax.child(function, Role::Parameters)?;
        syntax.child(syntax.child(parameters, Role::Item)?, Role::Name)
    }

    /// What gets the module: a name, or a pattern that takes it apart.
    fn of_a_binding(&mut self, binding: Id) {
        let code = self.code;
        let syntax = &code.syntax;
        match syntax.kind(binding) {
            Kind::Binding => self.of_a_whole(binding),
            Kind::ObjectPattern => {
                let parts: Vec<Id> = syntax.all(binding, Role::Item).collect();
                let takes_the_rest =
                    |part: &Id| code.of(*part).starts_with("...") || is_computed(code, *part);
                if parts.iter().any(takes_the_rest) {
                    self.followed.unsure.push(syntax.range(binding));
                    return;
                }
                for part in parts {
                    let Some(name) = syntax.child(part, Role::Name) else {
                        continue;
                    };
                    let key = syntax.child(part, Role::Key).unwrap_or(name);
                    if code.of(key) != self.from {
                        continue;
                    }
                    let new = match code.of(name) == self.to {
                        true => self.to.to_owned(),
                        false => format!("{}: {}", self.to, code.of(name)),
                    };
                    self.edit(syntax.range(key).start..syntax.range(name).end, new);
                }
            }
            _ => self.followed.unsure.push(syntax.range(binding)),
        }
    }
}

fn is_computed(code: &Code, part: Id) -> bool {
    let key = code.syntax.child(part, Role::Key);
    key.is_some_and(|key| code.syntax.kind(key) == Kind::Computed)
}
