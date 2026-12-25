//! What a person points at in the code, as the program works it out (R10, R11, docs/decisions/0203): the whole way to a name,
//! `order.items` at `items`, without what only TypeScript understands. The program runs JavaScript.

use std::ops::Range;

use crate::editor::syntax::{Id, Kind, Role, Syntax};

/// An expression of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expression {
    /// Where it stands, in bytes.
    pub range: Range<usize>,
    /// What the program is asked for.
    pub code: String,
}

/// What is selected, or for a caret the name there with all that is before its dots; `None`: there is nothing to work out,
/// as in a comment, a type or a text that is no script.
pub fn at(language: &str, text: &str, place: Range<usize>) -> Option<Expression> {
    if !place.is_empty() {
        let chosen = text.get(place.clone())?;
        let trimmed = chosen.trim();
        let start = place.start + (chosen.len() - chosen.trim_start().len());
        return (!trimmed.is_empty()).then(|| Expression {
            range: start..start + trimmed.len(),
            code: without_types(trimmed),
        });
    }
    let syntax = Syntax::of(language, text)?;
    let touching = syntax.touching(place.start).into_iter();
    let found = touching
        .filter_map(|id| of_a_name(&syntax, id))
        // At the border of two names the one that begins there.
        .max_by_key(|(name, _)| syntax.range(*name).start)?;
    let (_, whole) = found;
    Some(Expression {
        range: syntax.range(whole),
        code: cut(
            syntax.text(text, whole),
            syntax.range(whole).start,
            types(&syntax, text, whole),
        ),
    })
}

/// The value whose code ends at a place of what is being typed: what a dot after it is of. The rest may be no code yet.
pub fn ends_at(code: &str, end: usize) -> Option<String> {
    let code = &code[..end];
    // The longest one that ends there: from each place where one may begin.
    let mut starts = code.char_indices().map(|(at, _)| at);
    starts.find_map(|start| {
        let part = &code[start..];
        let begins = |sign: char| {
            sign.is_alphanumeric() || matches!(sign, '_' | '$' | '(' | '[' | '"' | '\'' | '`')
        };
        let is_inside = code[..start].ends_with(|sign: char| {
            sign.is_alphanumeric() || matches!(sign, '_' | '$' | '.' | ')' | ']' | '"' | '\'' | '`')
        });
        if !part.starts_with(begins) || is_inside {
            return None;
        }
        let syntax = Syntax::of("typescript", part)?;
        let whole = syntax.children(syntax.root());
        let [statement] = whole else {
            return None;
        };
        let value = syntax.child(*statement, Role::Value)?;
        let is_a_value = matches!(
            syntax.kind(value),
            Kind::Name
                | Kind::This
                | Kind::Member
                | Kind::Index
                | Kind::Call
                | Kind::NonNull
                | Kind::Parenthesized
                | Kind::String
                | Kind::Template
                | Kind::Array
        );
        let is_whole = syntax.is_whole(syntax.root()) && syntax.range(value) == (0..part.len());
        (is_a_value && is_whole).then(|| without_types(part))
    })
}

/// A name of a value, and the expression that it is the end of.
fn of_a_name(syntax: &Syntax, id: Id) -> Option<(Id, Id)> {
    let around = syntax.parent(id);
    let kind_around = around.map(|id| syntax.kind(id));
    match syntax.kind(id) {
        Kind::This | Kind::Name => Some((id, id)),
        Kind::Binding => {
            let is_a_type = matches!(
                kind_around,
                Some(
                    Kind::Interface | Kind::TypeAlias | Kind::TypeParameter | Kind::IndexSignature
                )
            );
            (!is_a_type).then_some((id, id))
        }
        Kind::Word if syntax.role(id) == Role::Name && kind_around == Some(Kind::Member) => {
            around.map(|whole| (id, whole))
        }
        _ => None,
    }
}

/// Code that a person typed or selected without what only TypeScript understands; as it is, when it cannot be read: the
/// program says what is wrong with it.
pub fn without_types(code: &str) -> String {
    let Some(syntax) = Syntax::of("typescript", code) else {
        return code.to_owned();
    };
    match syntax.is_whole(syntax.root()) {
        true => cut(code, 0, types(&syntax, code, syntax.root())),
        false => code.to_owned(),
    }
}

/// The parts of a node that only TypeScript understands.
fn types(syntax: &Syntax, text: &str, of: Id) -> Vec<Range<usize>> {
    syntax
        .inside(of)
        .flat_map(|id| types_of(syntax, text, id))
        .collect()
}

fn types_of(syntax: &Syntax, text: &str, id: Id) -> Vec<Range<usize>> {
    let own = syntax.range(id);
    let end_of = |role: Role| syntax.child(id, role).map(|child| syntax.range(child).end);
    match syntax.kind(id) {
        Kind::Interface | Kind::TypeAlias => vec![own],
        // `a!`, `a as T`, `<T>a`.
        Kind::NonNull | Kind::Cast => {
            let Some(value) = syntax.child(id, Role::Value) else {
                return Vec::new();
            };
            let value = syntax.range(value);
            vec![own.start..value.start, value.end..own.end]
        }
        // `f<T>(a)`.
        Kind::Call | Kind::New | Kind::TaggedTemplate => {
            let types = syntax
                .all(id, Role::TypeArgument)
                .map(|id| syntax.range(id));
            let types: Vec<Range<usize>> = types.collect();
            let (Some(callee), Some(first), Some(last)) =
                (end_of(Role::Callee), types.first(), types.last())
            else {
                return Vec::new();
            };
            let open = text[callee..first.start].rfind('<').map(|at| callee + at);
            let close = text[last.end..].find('>').map(|at| last.end + at + 1);
            open.zip(close)
                .map(|(from, to)| from..to)
                .into_iter()
                .collect()
        }
        // `a?: T`, `let a!: T`.
        Kind::Declarator | Kind::Parameter => {
            let to = end_of(Role::Type).or_else(|| end_of(Role::Operator));
            let from = end_of(Role::Name);
            from.zip(to)
                .map(|(from, to)| from..to)
                .into_iter()
                .collect()
        }
        // `(a): T =>`.
        kind if kind.is_a_function() => {
            let (from, to) = (end_of(Role::Parameters), end_of(Role::Returns));
            from.zip(to)
                .map(|(from, to)| from..to)
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `text`, which begins at `start` of the whole one, without some ranges of the whole one; they may be in each other.
fn cut(text: &str, start: usize, mut ranges: Vec<Range<usize>>) -> String {
    ranges.sort_by_key(|range| range.start);
    let mut left = String::with_capacity(text.len());
    let mut at = start;
    for range in ranges {
        if range.start > at {
            left.push_str(&text[at - start..range.start - start]);
        }
        at = at.max(range.end);
    }
    left.push_str(text.get(at - start..).unwrap_or_default());
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R10: at a caret the whole way to the name under it; the caret stands at `|`.
    #[test]
    fn r10_the_expression_at_a_caret() {
        let at = |code: &str| {
            let caret = code.find('|').expect("a caret");
            let text = code.replacen('|', "", 1);
            let found = super::at("typescript", &text, caret..caret)?;
            let written = text[found.range.clone()].to_owned();
            Some((written, found.code))
        };
        let same = |code: &str| Some((code.to_owned(), code.to_owned()));
        assert_eq!(at("f(order.it|ems[0].name);"), same("order.items"));
        assert_eq!(at("f(ord|er.items);"), same("order"));
        assert_eq!(at("f(order.items[0].na|me);"), same("order.items[0].name"));
        assert_eq!(at("f(order.items[in|dex].name);"), same("index"));
        assert_eq!(at("a?.b.|c;"), same("a?.b.c"));
        assert_eq!(
            at("class A { m() { return this.o|rder; } }"),
            same("this.order")
        );
        assert_eq!(at("class A { m() { return th|is.order; } }"), same("this"));
        assert_eq!(at("const to|tal = 1;"), same("total"));
        assert_eq!(at("const { a: { b| } } = c;"), same("b"));
        assert_eq!(at("const o = { count| };"), same("count"));
        assert_eq!(at("a+|b"), same("b"), "the name that begins there");
        // What only TypeScript understands is not asked for.
        let cut = |written: &str, code: &str| Some((written.to_owned(), code.to_owned()));
        assert_eq!(at("a!.b.c|;"), cut("a!.b.c", "a.b.c"));
        assert_eq!(at("(a as Order).i|d;"), cut("(a as Order).id", "(a).id"));
        for nothing in [
            "// or|der",
            "'or|der'",
            "let a: Or|der;",
            "return| 1;",
            "interface A| {}",
        ] {
            assert_eq!(at(nothing), None, "{nothing}");
        }
        assert_eq!(super::at("plaintext", "order", 0..0), None);
    }

    /// R21: the value before a dot, in code that is not at its end yet.
    #[test]
    fn r21_the_value_before_a_dot() {
        let of = |code: &str| ends_at(code, code.len());
        let some = |code: &str| Some(code.to_owned());
        assert_eq!(of("f(order.items[0]"), some("order.items[0]"));
        assert_eq!(of("1 + (a as B).c()"), some("(a).c()"));
        assert_eq!(of("if (this"), some("this"));
        assert_eq!(of("x = [1, 2]"), some("[1, 2]"));
        for nothing in ["", "1 +", "f(", "a, "] {
            assert_eq!(of(nothing), None, "{nothing}");
        }
    }

    /// R10: what is selected is taken as it is, without the blanks around it.
    #[test]
    fn r10_the_selected_expression() {
        let text = "x = a + b! ;";
        let found = at("typescript", text, 3..11).unwrap();
        assert_eq!((found.range, found.code.as_str()), (4..10, "a + b"));
        assert_eq!(at("typescript", text, 3..4), None);
        assert_eq!(at("plaintext", "one two", 0..3).unwrap().code, "one");
    }

    /// R10: code with types is JavaScript for the program; code that cannot be read stays for the program to say so.
    #[test]
    fn r10_code_without_types() {
        for (code, expected) in [
            ("a as B", "a"),
            ("<B>a", "a"),
            ("new Map<string, number[]>()", "new Map()"),
            (
                "list.map<string>((a: Item): string => a.name!)",
                "list.map((a) => a.name)",
            ),
            ("const a: number = 1;\na", "const a = 1;\na"),
            ("let a!: string;", "let a;"),
            (
                "function f(a?: string) { return a; }",
                "function f(a) { return a; }",
            ),
            ("type A = string;\n1", "\n1"),
            ("a < b", "a < b"),
            ("{ a: 1 }", "{ a: 1 }"),
            ("a +", "a +"),
        ] {
            assert_eq!(without_types(code), expected, "{code}");
        }
    }
}
