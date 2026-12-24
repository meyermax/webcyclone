//! The type of a value as the text itself says it (N47, docs/decisions/0187). The server knows the rest and is asked by
//! the refactorings that need it.

use std::collections::BTreeSet;

use super::code::Code;
use crate::editor::syntax::{
    Id, Kind, Role, Syntax,
    names::{Declaration, Declares},
};

/// `None`: the text does not say it.
pub fn type_of(code: &Code, value: Id) -> Option<String> {
    let syntax = &code.syntax;
    let value = syntax.bare(value);
    let known = match syntax.kind(value) {
        Kind::Number if code.of(value).ends_with('n') && !code.of(value).starts_with("0x") => {
            "bigint"
        }
        Kind::Number => "number",
        Kind::String | Kind::Template => "string",
        Kind::RegularExpression => "RegExp",
        Kind::Constant if code.of(value) != "null" => "boolean",
        Kind::Unary => match syntax.operator(&code.text, value) {
            "!" | "delete" => "boolean",
            "typeof" => "string",
            "void" => "undefined",
            // `-1n` is no number.
            _ => {
                let of = type_of(code, syntax.child(value, Role::Value)?);
                return of.filter(|of| of == "number");
            }
        },
        Kind::Binary => match syntax.operator(&code.text, value) {
            "==" | "===" | "!=" | "!==" | "<" | ">" | "<=" | ">=" | "in" | "instanceof" => {
                "boolean"
            }
            _ => return None,
        },
        Kind::Cast => {
            let of = code.of(syntax.child(value, Role::Type)?);
            return (of != "const" && !code.of(value).contains("satisfies")).then(|| of.to_owned());
        }
        Kind::New => {
            let class = syntax.child(value, Role::Callee)?;
            let of = matches!(syntax.kind(class), Kind::Name | Kind::Member);
            let mut of = of.then(|| code.of(class).to_owned())?;
            let arguments: Vec<&str> = syntax
                .all(value, Role::TypeArgument)
                .map(|id| code.of(id))
                .collect();
            match arguments[..] {
                // The class may have parameters of its own that are worked out.
                [] if matches!(
                    &*of,
                    "Map" | "Set" | "WeakMap" | "WeakSet" | "Promise" | "Array"
                ) =>
                {
                    return None;
                }
                [] => {}
                _ => of = format!("{of}<{}>", arguments.join(", ")),
            }
            return Some(of);
        }
        Kind::Name => {
            let declared = code.names.declared(value)?;
            return type_of_what(code, code.names.declaration(declared));
        }
        _ => return None,
    };
    Some(known.to_owned())
}

/// The type of what a declaration gives a name.
pub fn type_of_what(code: &Code, declaration: Declaration) -> Option<String> {
    let syntax = &code.syntax;
    let node = declaration.node;
    // `const { a }: T` says the type of the whole.
    let is_whole = syntax.child(node, Role::Name) == Some(declaration.name);
    if !is_whole || !matches!(syntax.kind(node), Kind::Declarator | Kind::Parameter) {
        return None;
    }
    if let Some(of) = syntax.child(node, Role::Type) {
        let of = code.of(of);
        let is_rest = syntax.has_word(&code.text, node, "...");
        let may_be_left_out = syntax.has_word(&code.text, node, "?");
        return match may_be_left_out && !is_rest {
            true => Some(format!("{of} | undefined")),
            false => Some(of.to_owned()),
        };
    }
    if matches!(declaration.declares, Declares::Caught) {
        return Some("unknown".to_owned());
    }
    type_of(code, syntax.child(node, Role::Value)?)
}

/// The type parameters that code says and that are not known where it goes, in the order they are declared in: the ones
/// of `uses`, the ones in the nodes of `types`, and the ones in the bounds of these.
pub fn type_parameters(
    code: &Code,
    uses: impl Iterator<Item = usize>,
    types: Vec<Id>,
    is_known: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let (syntax, names) = (&code.syntax, &code.names);
    let is_one =
        |of: &usize| names.declaration(*of).declares == Declares::TypeParameter && !is_known(*of);
    let mut needed: BTreeSet<usize> = uses.filter(is_one).collect();
    let mut waiting = types;
    waiting.extend(needed.iter().map(|of| names.declaration(*of).node));
    while let Some(node) = waiting.pop() {
        for id in syntax.inside(node) {
            if let Some(declared) = names.declared(id).filter(is_one)
                && needed.insert(declared)
            {
                waiting.push(names.declaration(declared).node);
            }
        }
    }
    let mut needed: Vec<usize> = needed.into_iter().collect();
    needed.sort_by_key(|of| syntax.range(names.declaration(*of).name).start);
    needed
}

/// The type of a name in what the server says about it, as Markdown: `const a: string` in a block of code. `None`: it
/// says no type, or not all of it.
pub fn type_in_a_hover(markdown: &str, name: &str) -> Option<String> {
    let block = markdown.split("```").nth(1)?;
    let (_, block) = block.split_once('\n')?;
    let words = block.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = words.match_indices(name).find(|(at, _)| {
        let is_of_a_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
        let behind = &words[at + name.len()..];
        !words[..*at].ends_with(is_of_a_word) && behind.starts_with([':', '(', '<', '?'])
    });
    let behind = &words[at?.0 + name.len()..];
    let said = match behind.trim_start_matches('?').strip_prefix(':') {
        Some(said) => said.trim().to_owned(),
        // `f<T>(a: A): B` is the type `<T>(a: A) => B`.
        None => {
            let text = format!("type A = {{ f{behind} }};");
            let syntax = Syntax::of("typescript", &text)?;
            let mut inside = syntax.inside(syntax.root());
            let parameters = inside.find(|id| syntax.kind(*id) == Kind::Parameters)?;
            let end = syntax.range(parameters).end;
            let returns = text[end..].trim_start().strip_prefix(':')?;
            let returns = returns.strip_suffix("};")?.trim();
            format!("{} => {returns}", &text["type A = { f".len()..end])
        }
    };
    let said = said.trim_end_matches(';');
    // What the server cuts, `{ a: string; ...; }`, is no type.
    let text = format!("type A = {said};");
    let syntax = Syntax::of("typescript", &text)?;
    let is_one = matches!(syntax.children(syntax.root()), [only]
        if syntax.is_whole(*only) && syntax.range(*only).len() == text.len());
    let last = said.replace("; }", " }");
    (is_one && !said.is_empty()).then_some(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n47_the_type_that_the_server_says() {
        let of = |said: &str| {
            let markdown = format!("```tsx\n{said}\n```\nWhat `a: b` is.");
            type_in_a_hover(&markdown, "a")
        };
        for (said, expected) in [
            ("const a: string", Some("string")),
            ("(parameter) a?: B<C>", Some("B<C>")),
            ("(property) D.a: B | undefined", Some("B | undefined")),
            (
                "let a: {\n    b: string;\n    c?: D;\n}",
                Some("{ b: string; c?: D }"),
            ),
            (
                "function a(b: string): number",
                Some("(b: string) => number"),
            ),
            ("function a<T>(b: T): b is C", Some("<T>(b: T) => b is C")),
            ("const a: {\n    b: string;\n    ... 4 more ...;\n}", None),
            ("class a", None),
            ("const ba: string", None),
        ] {
            assert_eq!(of(said).as_deref(), expected, "{said}");
        }
        assert_eq!(type_in_a_hover("no code", "a"), None);
    }

    #[test]
    fn n47_the_type_that_the_text_says() {
        let of = |text: &str| {
            let code = Code::read("typescript", text.into()).unwrap();
            let last = code.syntax.children(code.syntax.root()).last().copied();
            let value = last.and_then(|last| code.syntax.child(last, Role::Value));
            type_of(&code, value.expect("an expression"))
        };
        for (text, expected) in [
            ("(1);", Some("number")),
            ("-1;", Some("number")),
            ("1n;", Some("bigint")),
            ("`a${b}`;", Some("string")),
            ("!a;", Some("boolean")),
            ("a === b;", Some("boolean")),
            ("a + b;", None),
            ("a as B[];", Some("B[]")),
            ("a as const;", None),
            ("new A.B<C>(1);", Some("A.B<C>")),
            ("new Map();", None),
            ("null;", None),
            ("function f(a?: B) {}\nf;", None),
            ("const a: B | C = d;\na;", Some("B | C")),
            ("const a = 'b';\na;", Some("string")),
            ("const { a } = b;\na;", None),
        ] {
            assert_eq!(of(text).as_deref(), expected, "{text}");
        }
        let text = "function f(a?: B, ...c: D[]) { a; }";
        let code = Code::read("typescript", text.into()).unwrap();
        let types = code.names.declarations().skip(1);
        let types: Vec<_> = types.map(|(_, it)| type_of_what(&code, it)).collect();
        assert_eq!(types, [Some("B | undefined".into()), Some("D[]".into())]);
    }
}
