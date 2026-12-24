//! What a new name meets in a text (N46, NV-141, docs/decisions/0187): the server gives the edits and does not look
//! whether the name is there already. The scopes of one text are enough for the names of variables, functions and types;
//! the members of a class are looked at among the ones beside them.

use std::{collections::HashSet, ops::Range};

use rust_i18n::t;
use webcyclone_core::api::{positions::Lines, text::Range as TextRange};

use super::code::Code;
use crate::editor::syntax::{Id, Kind, Role, names::Declares};

/// Why the new name is no good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clash {
    /// The name is declared at the place already, beside the renamed one.
    Declared,
    /// The renamed name at the place would say another declaration, which is nearer.
    SaysAnother,
    /// The name at the place says another declaration now and would say the renamed one.
    IsTaken,
}

/// Something in the way of a refactoring, as the person reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub path: String,
    pub range: TextRange,
    pub what: String,
}

impl Conflict {
    /// What a new name meets at a place of a text.
    pub fn of_a_name(path: &str, text: &str, at: Range<usize>, clash: Clash, name: &str) -> Self {
        let what = match clash {
            Clash::Declared => t!("editor.refactor.conflicts.declared", name = name),
            Clash::SaysAnother => t!("editor.refactor.conflicts.says_another", name = name),
            Clash::IsTaken => t!("editor.refactor.conflicts.is_taken", name = name),
        };
        Self {
            path: path.to_owned(),
            range: Lines::new(text).range(text, at),
            what: what.into_owned(),
        }
    }

    /// Where it is: `src/a.ts:12`.
    pub fn place(&self) -> String {
        format!("{}:{}", self.path, self.range.start.line + 1)
    }
}

/// The places of a text where `new` clashes when the names at `renamed` become it, in the order of the text.
pub fn clashes(code: &Code, renamed: &[Range<usize>], new: &str) -> Vec<(Range<usize>, Clash)> {
    let (syntax, names) = (&code.syntax, &code.names);
    let nodes = renamed.iter().map(|range| syntax.at(range));
    let nodes: Vec<Id> = nodes
        .filter(|id| {
            matches!(
                syntax.kind(*id),
                Kind::Name | Kind::Binding | Kind::TypeReference | Kind::Word
            )
        })
        .collect();
    let own: HashSet<usize> = nodes.iter().filter_map(|id| names.declared(*id)).collect();
    let mut found: Vec<(Range<usize>, Clash)> = Vec::new();
    let mut says = |id: Id, clash: Clash| {
        let it = (syntax.range(id), clash);
        if !found.contains(&it) {
            found.push(it);
        }
    };
    for node in &nodes {
        if syntax.kind(*node) == Kind::Word {
            if let Some(beside) = same_member(code, *node, new) {
                says(beside, Clash::Declared);
            }
            continue;
        }
        let declared = names.declared(*node).map(|of| names.declaration(of));
        let is_a_type = syntax.kind(*node) == Kind::TypeReference
            || declared.is_some_and(|declared| {
                matches!(
                    declared.declares,
                    Declares::Interface | Declares::TypeAlias | Declares::TypeParameter
                )
            });
        let known = match is_a_type {
            true => names.known_type_at(syntax, *node, new),
            false => names.known_at(syntax, *node, new),
        };
        let Some(other) = known.filter(|other| !own.contains(other)) else {
            continue;
        };
        let other = names.declaration(other);
        match declared {
            Some(declared) if declared.scope == other.scope => says(other.name, Clash::Declared),
            // The renamed one is nearer: it hides the other, which the names below tell.
            Some(declared) if !syntax.is_in(other.scope, declared.scope) => {}
            _ => says(*node, Clash::SaysAnother),
        }
    }
    for of in own {
        let scope = names.declaration(of).scope;
        for name in syntax.inside(scope) {
            let is_one = matches!(syntax.kind(name), Kind::Name | Kind::TypeReference)
                && code.of(name) == new
                && !nodes.contains(&name);
            if !is_one {
                continue;
            }
            // One that is declared inside goes on saying it.
            let is_outside = names.declared(name).is_none_or(|other| {
                let other = names.declaration(other).scope;
                other != scope && syntax.is_in(scope, other)
            });
            if is_outside {
                says(name, Clash::IsTaken);
            }
        }
    }
    found.sort_by_key(|(range, _)| range.start);
    found
}

/// The key `new` of another member beside the one with the key `key`.
fn same_member(code: &Code, key: Id, new: &str) -> Option<Id> {
    let syntax = &code.syntax;
    let member = syntax
        .parent(key)
        .filter(|_| syntax.role(key) == Role::Key)?;
    let is_a_member = matches!(
        syntax.kind(member),
        Kind::Field | Kind::Method | Kind::Property | Kind::EnumMember
    );
    let all = syntax.parent(member).filter(|_| is_a_member)?;
    // A static member and one of the object have nothing to do with each other.
    let is_static = |member: Id| syntax.has_word(&code.text, member, "static");
    let others = syntax.children(all).iter().copied();
    let mut others =
        others.filter(|other| *other != member && is_static(*other) == is_static(member));
    others.find_map(|other| {
        let key = syntax.child(other, Role::Key)?;
        (code.of(key) == new).then_some(key)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clashes when every whole word `old` between the `|` becomes `new`: the lines from 1.
    fn found(text: &str, old: &str, new: &str) -> Vec<(usize, Clash)> {
        let code = Code::read("typescript", text.into()).unwrap();
        let first = code.names.declarations();
        let mut first = first.filter(|(_, it)| code.of(it.name) == old);
        let (of, declaration) = first.next().expect("it is declared");
        let mut renamed = vec![code.syntax.range(declaration.name)];
        let usages = code.names.usages(of).iter();
        renamed.extend(usages.map(|id| code.syntax.range(*id)));
        let clashes = clashes(&code, &renamed, new).into_iter();
        let line = |at: usize| code.text[..at].matches('\n').count() + 1;
        clashes.map(|(range, it)| (line(range.start), it)).collect()
    }

    #[test]
    fn n46_nv141_a_name_that_is_declared_already() {
        let text =
            "const a = 1;\nconst b = 2;\nfunction f(c) {\n  const d = a;\n  return b + c;\n}\n";
        assert_eq!(found(text, "a", "b"), [(2, Clash::Declared)]);
        assert_eq!(found(text, "a", "d"), [(4, Clash::SaysAnother)]);
        assert_eq!(found(text, "c", "b"), [(5, Clash::IsTaken)]);
        assert_eq!(found(text, "a", "c"), [(4, Clash::SaysAnother)]);
        assert_eq!(found(text, "d", "e"), []);
        // Nobody says the outer one in there.
        assert_eq!(found("const a = 1;\n{ const b = 2; b; }\n", "b", "a"), []);
        // A name of the browser would say the new variable.
        assert_eq!(
            found("const a = 1;\nwindow;\n", "a", "window"),
            [(2, Clash::IsTaken)]
        );
    }

    #[test]
    fn n46_nv141_types_do_not_meet_values() {
        let text = "interface A {}\nconst B = 1;\ntype C = A;\n";
        assert_eq!(found(text, "A", "C"), [(3, Clash::Declared)]);
        assert_eq!(found(text, "A", "D"), []);
    }

    #[test]
    fn n46_nv141_a_member_with_the_name_is_there() {
        let text = "class A {\n  a = 1;\n  b() {}\n  static c = 2;\n}\n";
        let code = Code::read("typescript", text.into()).unwrap();
        let at = text.find("a =").unwrap();
        let of = |new: &str| clashes(&code, std::slice::from_ref(&(at..at + 1)), new);
        let b = text.find("b()").unwrap();
        assert_eq!(of("b"), [(b..b + 1, Clash::Declared)]);
        assert_eq!(of("c"), [], "the static one is of the class");
    }
}
