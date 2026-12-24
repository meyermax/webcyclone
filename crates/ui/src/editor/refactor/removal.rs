//! What goes out of a text with something that it declares (N50, NV-152, docs/decisions/0187): the whole of the
//! declaration with its comments, and the names of it in the lists of `import` and `export`.

use std::ops::Range;

use super::code::Code;
use crate::editor::syntax::{Id, Kind, Role, names::Declares};

/// Something that is declared, which can be taken out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: Id,
    /// The number of the declaration among the names; a member of a class or of a type has none.
    pub of: Option<usize>,
    /// What goes: the overloads of a function, `get` and `set` go together. In the order of the text.
    pub parts: Vec<Range<usize>>,
}

/// What is declared at a place, or what the name at a place says.
pub fn declared_at(code: &Code, caret: usize) -> Option<Declared> {
    let syntax = &code.syntax;
    syntax.touching(caret).into_iter().find_map(|id| {
        // An operator beside the caret is a word too.
        if syntax.kind(id) == Kind::Word
            && let Some(member) = a_member(code, id)
        {
            return Some(member);
        }
        let of = code.names.declared(id)?;
        let declaration = code.names.declaration(of);
        let (name, node) = (declaration.name, declaration.node);
        // `const { a } = b`: a part of a pattern is not the declaration.
        let is_whole = syntax.parent(name) == Some(node);
        let is_taken_out = matches!(
            declaration.declares,
            Declares::Parameter | Declares::TypeParameter | Declares::Caught
        );
        (is_whole && !is_taken_out).then(|| Declared {
            name,
            of: Some(of),
            parts: parts_of(code, node),
        })
    })
}

pub fn a_member(code: &Code, key: Id) -> Option<Declared> {
    let syntax = &code.syntax;
    let member = syntax
        .parent(key)
        .filter(|_| syntax.role(key) == Role::Key)?;
    let list = syntax.parent(member)?;
    let is_one = matches!(syntax.kind(member), Kind::Field | Kind::Method)
        && matches!(syntax.kind(list), Kind::Members | Kind::ObjectType);
    let name = code.of(key);
    let is_static = |id: Id| syntax.has_word(&code.text, id, "static");
    let all = syntax.all(list, Role::Item).filter(|other| {
        let own = syntax.child(*other, Role::Key);
        own.is_some_and(|own| code.of(own) == name) && is_static(*other) == is_static(member)
    });
    let is_deleted = is_one && name != "constructor";
    is_deleted.then(|| Declared {
        name: key,
        of: None,
        parts: all.map(|member| whole(code, member)).collect(),
    })
}

pub fn parts_of(code: &Code, node: Id) -> Vec<Range<usize>> {
    let syntax = &code.syntax;
    match syntax.kind(node) {
        Kind::Declarator | Kind::Imported | Kind::ImportedDefault | Kind::ImportedAll => {
            vec![out_of_a_list(code, node)]
        }
        Kind::Function => {
            let list = syntax.parent(node);
            let name = |id: Id| syntax.child(id, Role::Name).map(|name| code.of(name));
            let all = list
                .into_iter()
                .flat_map(|list| syntax.all(list, Role::Item));
            let all =
                all.filter(|id| syntax.kind(*id) == Kind::Function && name(*id) == name(node));
            let mut all: Vec<_> = all.map(|id| whole(code, id)).collect();
            if all.is_empty() {
                all.push(whole(code, statement_of(code, node)));
            }
            all
        }
        _ => vec![whole(code, statement_of(code, node))],
    }
}

/// `export default class A {}` is one statement with its class.
fn statement_of(code: &Code, node: Id) -> Id {
    let syntax = &code.syntax;
    let around = syntax.parent(node);
    let is_exported = around.filter(|around| syntax.kind(*around) == Kind::ExportValue);
    is_exported.unwrap_or(node)
}

/// A statement or a member with the comments above it and its lines; one of two empty lines around it goes too.
pub fn whole(code: &Code, id: Id) -> Range<usize> {
    let text = &code.text;
    let (start, mut end) = (code.start_with_comments(id), code.behind(id));
    // The members of a type may have commas between them.
    let is_a_member = matches!(code.syntax.kind(id), Kind::Field | Kind::Method);
    if is_a_member && text[end..].starts_with(',') {
        end += 1;
    }
    let line = text[end..].split('\n').next().unwrap_or_default();
    if !code.begins_its_line(start) || !line.trim().is_empty() {
        let blanks = line.len() - line.trim_start().len();
        return start..end + blanks;
    }
    let start = text[..start].rfind('\n').map_or(0, |feed| feed + 1);
    let end = (end + line.len() + 1).min(text.len());
    let (before, behind) = (&text[..start], &text[end..]);
    let next = behind.split_inclusive('\n').next().unwrap_or_default();
    let opens = before.trim_end().ends_with('{') || before.trim().is_empty();
    let is_apart = before.ends_with("\n\n") || opens;
    if is_apart && !next.is_empty() && next.trim().is_empty() {
        return start..end + next.len();
    }
    let closes = behind.trim().is_empty() || behind.trim_start().starts_with('}');
    match before.ends_with("\n\n") && closes {
        true => start - 1..end,
        false => start..end,
    }
}

/// An item of `import { a, b }`, of `export { a, b }` or of `const a = 1, b = 2`, with its comma; the only one takes the
/// statement with it.
pub fn out_of_a_list(code: &Code, item: Id) -> Range<usize> {
    let syntax = &code.syntax;
    let Some(statement) = syntax.parent(item) else {
        return syntax.range(item);
    };
    let items: Vec<Id> = syntax.all(statement, Role::Item).collect();
    let own = syntax.range(item);
    let at = items.iter().position(|other| *other == item).unwrap_or(0);
    let before = at.checked_sub(1).map(|at| items[at]);
    let next = items.get(at + 1).copied();
    let is_the_default = |id: Id| syntax.kind(id) == Kind::ImportedDefault;
    match (before, next) {
        (None, None) => whole(code, statement),
        // `import a, { b }` and `import a, * as b`: what is left has its own brackets.
        (None, Some(next)) if is_the_default(item) => {
            let gap = &code.text[own.end..syntax.range(next).start];
            let brace = gap.find('{').unwrap_or(gap.len());
            own.start..own.end + brace
        }
        (Some(before), None) if is_the_default(before) => {
            let rest = &code.text[own.end..syntax.range(statement).end];
            let is_named = syntax.kind(item) == Kind::Imported;
            let brace = rest.find('}').filter(|_| is_named).map_or(0, |at| at + 1);
            syntax.range(before).end..own.end + brace
        }
        (_, Some(next)) => own.start..syntax.range(next).start,
        (Some(before), None) => syntax.range(before).end..own.end,
    }
}

/// The item of `import { a }` or of `export { a }` that a name is, whose module says nothing else with it.
pub fn item_at(code: &Code, at: &Range<usize>) -> Option<Id> {
    let syntax = &code.syntax;
    let mut around = syntax.from(syntax.at(at)).take(3);
    around.find(|id| {
        let statement = || syntax.parent(*id);
        match syntax.kind(*id) {
            Kind::Imported | Kind::ImportedDefault => true,
            // `export { a } from './b'` gives it to others.
            Kind::Exported => {
                statement().is_some_and(|of| syntax.child(of, Role::Source).is_none())
            }
            _ => false,
        }
    })
}

/// Whether a declaration is one of the module: `export` stands before it, or an `export` names it.
pub fn is_exported(code: &Code, of: usize) -> bool {
    let (syntax, names) = (&code.syntax, &code.names);
    let declaration = names.declaration(of);
    if declaration.scope != syntax.root() {
        return false;
    }
    let mut around = syntax.from(declaration.node);
    let statement = around.find(|id| syntax.parent(*id) == Some(syntax.root()));
    let has_the_word =
        |id: Id| syntax.kind(id) == Kind::ExportValue || syntax.has_word(&code.text, id, "export");
    let is_named = |usage: &Id| {
        let around = syntax.parent(*usage).map(|around| syntax.kind(around));
        matches!(around, Some(Kind::Exported | Kind::ExportValue))
    };
    statement.is_some_and(has_the_word) || names.usages(of).iter().any(is_named)
}

/// Whether other files can say a declaration of this text.
pub fn is_known_outside(code: &Code, declared: &Declared) -> bool {
    let (syntax, names) = (&code.syntax, &code.names);
    let Some(of) = declared.of else {
        return true; // a member of something
    };
    let declaration = names.declaration(of);
    let root = syntax.root();
    if declaration.scope != root || declaration.declares == Declares::Import {
        return false;
    }
    let is_of_a_module = |id: &Id| {
        matches!(
            syntax.kind(*id),
            Kind::Import | Kind::Export | Kind::ExportValue
        ) || syntax.has_word(&code.text, *id, "export")
    };
    let is_a_module = syntax.children(root).iter().any(is_of_a_module);
    !is_a_module || is_exported(code, of)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Code {
        Code::read("typescript", text.into()).unwrap()
    }

    /// The text without what is declared at the first `name`.
    fn without(text: &str, name: &str) -> Option<String> {
        let code = read(text);
        let declared = declared_at(&code, text.find(name).unwrap())?;
        assert_eq!(code.of(declared.name), name);
        let mut after = text.to_owned();
        for part in declared.parts.iter().rev() {
            after.replace_range(part.clone(), "");
        }
        Some(after)
    }

    #[test]
    fn n50_nv152_a_declaration_goes_with_its_comments_and_lines() {
        for (text, name, expected) in [
            (
                "a();\n\n// Why.\nfunction b() {\n}\n\nc();\n",
                "b",
                "a();\n\nc();\n",
            ),
            (
                "/** Why. */\nexport const b = 1; // it\na();\n",
                "b",
                "a();\n",
            ),
            ("a();\n\nexport default class B {}\n", "B", "a();\n"),
            ("const a = 1, b = 2, c = 3;\n", "b", "const a = 1, c = 3;\n"),
            ("const a = 1, b = 2;\n", "b", "const a = 1;\n"),
            ("{ let b; a(); }\n", "b", "{ a(); }\n"),
            (
                "class A {\n  b = 1;\n\n  /** Why. */\n  m() {}\n\n  d() {}\n}\n",
                "m",
                "class A {\n  b = 1;\n\n  d() {}\n}\n",
            ),
            (
                "class A {\n  b = 1;\n\n  m() {}\n}\n",
                "m",
                "class A {\n  b = 1;\n}\n",
            ),
            (
                "class A {\n  get b() { return 1; }\n  set b(c) {}\n  static b = 1;\n}\n",
                "b",
                "class A {\n  static b = 1;\n}\n",
            ),
            (
                "interface A {\n  b: string;\n  c(): void;\n}\n",
                "b",
                "interface A {\n  c(): void;\n}\n",
            ),
            (
                "function b(a: string): void;\nfunction b(a: any) {}\nc();\n",
                "b",
                "c();\n",
            ),
        ] {
            assert_eq!(without(text, name).as_deref(), Some(expected), "{text}");
        }
        for (text, name) in [
            ("function f(b) {}", "b"),
            ("const { b } = a;", "b"),
            ("class A { constructor() {} }", "constructor"),
            ("a.b;", "b"),
        ] {
            assert_eq!(without(text, name), None, "{text}");
        }
        // The caret on a usage says the same declaration, also behind an operator.
        for text in ["const a = 1;\nb(a);\n", "const a = 1;\nb(!a);\n"] {
            let caret = text.rfind('a').unwrap();
            let declared = declared_at(&read(text), caret).unwrap();
            let parts = (declared.parts.len(), declared.parts.first());
            assert_eq!(parts, (1, Some(&(0..13))), "{text}");
        }
    }

    #[test]
    fn n50_a_name_goes_out_of_its_list() {
        for (text, name, expected) in [
            (
                "import { a, b } from 'c';\n",
                "a",
                "import { b } from 'c';\n",
            ),
            (
                "import { a, b } from 'c';\n",
                "b",
                "import { a } from 'c';\n",
            ),
            ("import { b } from 'c';\nd();\n", "b", "d();\n"),
            (
                "import a, { b } from 'c';\n",
                "a",
                "import { b } from 'c';\n",
            ),
            ("import a, { b } from 'c';\n", "b", "import a from 'c';\n"),
            (
                "import a, { b, d } from 'c';\n",
                "d",
                "import a, { b } from 'c';\n",
            ),
            (
                "import a, * as b from 'c';\n",
                "a",
                "import * as b from 'c';\n",
            ),
            (
                "import { type a, b } from 'c';\n",
                "a",
                "import { b } from 'c';\n",
            ),
            ("export { a, b };\n", "a", "export { b };\n"),
        ] {
            let code = read(text);
            let at = text.find(&format!("{name} ")).or_else(|| text.find(name));
            let at = at.unwrap();
            let item = item_at(&code, &(at..at + name.len())).expect(text);
            let mut after = text.to_owned();
            after.replace_range(out_of_a_list(&code, item), "");
            assert_eq!(after, expected, "{text}");
        }
        for text in ["export { a } from 'c';", "b(a);", "export const a = 1;"] {
            let at = text.find('a').unwrap();
            assert_eq!(item_at(&read(text), &(at..at + 1)), None, "{text}");
        }
    }

    #[test]
    fn n50_what_other_files_can_say() {
        for (text, expected) in [
            ("export const a = 1;", true),
            ("const a = 1;\nexport { a };", true),
            ("const a = 1;\nexport default a;", true),
            ("const a = 1;\nexport const b = 1;", false),
            ("function f() { const a = 1; }", false),
            ("import { a } from 'b';", false),
            // A script without a module is known everywhere.
            ("const a = 1;", true),
            ("class B { a = 1 }", true),
        ] {
            let code = read(text);
            let at = text.find("a ").or_else(|| text.find("a;")).unwrap();
            let declared = declared_at(&code, at).expect(text);
            assert_eq!(is_known_outside(&code, &declared), expected, "{text}");
        }
    }
}
