//! Introduce Variable (N18, NV-142, docs/decisions/0187): where the declaration goes and what the text is after it. A
//! field that a method gives its value has a statement at the same place (N47).

use super::{
    code::{Code, DECLARED, Draft, Refused},
    expressions::{put_the_name, text_at, without_parentheses},
};
use crate::editor::syntax::{Id, Kind, Role};

/// Where the declaration goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    /// Before a statement of a block.
    Before(Id),
    /// Before a statement that stands in the place of a block, which it gets: `if (a) b();`.
    Alone(Id),
    /// Into an arrow function that has only a value, which it returns then.
    Arrow(Id),
}

/// The innermost place that all of `places` can see; they are in the order of the text.
fn spot(code: &Code, places: &[Id]) -> Option<Spot> {
    let syntax = &code.syntax;
    let last = syntax.range(*places.last()?).end;
    let mut at = *places.first()?;
    loop {
        let around = syntax.parent(at)?;
        let kind = syntax.kind(around);
        let is_a_list = matches!(kind, Kind::Program | Kind::Block | Kind::Case);
        if is_a_list && syntax.role(at) == Role::Item && last <= syntax.range(around).end {
            return Some(Spot::Before(at));
        }
        let has_all = last <= syntax.range(at).end && syntax.kind(at) != Kind::Block;
        if has_all && kind == Kind::Arrow && syntax.role(at) == Role::Body {
            return Some(Spot::Arrow(at));
        }
        if has_all && kind != Kind::Labeled && syntax.is_a_statement(at) {
            return Some(Spot::Alone(at));
        }
        at = around;
    }
}

/// The edits that give `value` a name in all of `places`, one of which it is. `word` declares it, `unit` is one step of
/// the indentation.
pub fn introduced(
    code: &Code,
    value: Id,
    places: &[Id],
    word: &str,
    unit: &str,
) -> Result<Draft, Refused> {
    let mut draft = Draft::default();
    let end = if code.has_semicolons() { ";" } else { "" };
    let said = |value: &str| format!("{word} {DECLARED} = {value}{end}");
    put_before(code, &mut draft, value, places, "", unit, said)?;
    Ok(draft)
}

/// Puts a statement with the value, which `said` writes, before the first of the places, and the name with `before` in
/// all of them.
pub fn put_before(
    code: &Code,
    draft: &mut Draft,
    value: Id,
    places: &[Id],
    before: &str,
    unit: &str,
    said: impl Fn(&str) -> String,
) -> Result<(), Refused> {
    let syntax = &code.syntax;
    let here = value;
    let spot = spot(code, places).ok_or(Refused::NothingHere)?;
    let (Spot::Before(first) | Spot::Alone(first) | Spot::Arrow(first)) = spot;
    code.can_stand_before(value, first)?;
    let value = without_parentheses(code, value);
    let end = if code.has_semicolons() { ";" } else { "" };
    let declared = |indent: &str| said(&text_at(code, value, indent));
    let mut places = places.to_vec();
    match spot {
        Spot::Before(statement) => {
            before_a_statement(code, draft, statement, &mut places, false, declared);
        }
        Spot::Alone(statement) => in_a_block(code, draft, statement, &places, unit, |inner| {
            (declared(inner) + "\n" + inner, String::new())
        }),
        Spot::Arrow(body) => {
            // `() => ({ a })` needs its parentheses no more.
            let bare = without_parentheses(code, body);
            let is_an_object = bare != body && syntax.kind(bare) == Kind::Object;
            let (own, whole) = (syntax.range(bare), syntax.range(body));
            if is_an_object {
                draft.put(whole.start..own.start, "");
                draft.put(own.end..whole.end, "");
            }
            in_a_block(code, draft, body, &places, unit, |inner| {
                let before = declared(inner) + "\n" + inner + "return ";
                (before, end.to_owned())
            });
        }
    }
    for place in places {
        put_the_name(draft, code, place, before, place == here);
    }
    Ok(())
}

/// Puts what `declared` gives for an indentation before a statement of a block, or in place of it when it is only the
/// first of the places, which goes then. `is_apart`: an empty line is between the two.
pub fn before_a_statement(
    code: &Code,
    draft: &mut Draft,
    statement: Id,
    places: &mut Vec<Id>,
    is_apart: bool,
    declared: impl Fn(&str) -> String,
) {
    let syntax = &code.syntax;
    let range = syntax.range(statement);
    let whole = syntax.child(statement, Role::Value);
    let whole = whole.filter(|_| syntax.kind(statement) == Kind::ExpressionStatement);
    if whole.is_some_and(|whole| Some(&syntax.bare(whole)) == places.first()) {
        // `f();` is the declaration itself then: a name alone in a line does nothing.
        places.remove(0);
        draft.put(range.clone(), declared(code.indentation_at(range.start)));
        return;
    }
    let start = code.start_with_comments(statement);
    let indent = code.indentation_at(start);
    let behind = match code.begins_its_line(start) {
        true if is_apart => format!("\n\n{indent}"),
        true => format!("\n{indent}"),
        false => " ".to_owned(),
    };
    draft.put(start..start, declared(indent) + &behind);
}

/// Puts braces around a node, with what `within` gives for the indentation in them before it and behind it.
fn in_a_block(
    code: &Code,
    draft: &mut Draft,
    node: Id,
    places: &[Id],
    unit: &str,
    within: impl FnOnce(&str) -> (String, String),
) {
    let syntax = &code.syntax;
    let range = syntax.range(node);
    let owner = syntax.parent(node).unwrap_or(node);
    let outer = code.indentation_at(syntax.range(owner).start).to_owned();
    let inner = format!("{outer}{unit}");
    let (before, behind) = within(&inner);
    // The blanks before the node go, unless a comment is there.
    let gap = code.text[..range.start].trim_end().len()..range.start;
    let above = code.text[..gap.start]
        .rsplit('\n')
        .next()
        .unwrap_or_default();
    let has_a_comment = above.contains("//") || above.ends_with("*/");
    let was_on_its_own_line = code.text[gap.clone()].contains('\n');
    match has_a_comment {
        true => draft.put(range.start..range.start, format!("{{\n{inner}{before}")),
        false => draft.put(gap, format!(" {{\n{inner}{before}")),
    }
    draft.put(range.end..range.end, format!("{behind}\n{outer}}}"));
    if was_on_its_own_line {
        return;
    }
    // The lines of the node go one step in, but the ones of a template and of what becomes the name.
    let as_they_are: Vec<_> = syntax
        .inside(node)
        .filter(|id| syntax.kind(*id) == Kind::Template || places.contains(id))
        .map(|id| syntax.range(id))
        .collect();
    for (at, _) in code.text[range.clone()].match_indices('\n') {
        let start = range.start + at + 1;
        let is_kept = as_they_are
            .iter()
            .any(|own| own.start < start && start < own.end);
        let is_empty = code.text[start..].starts_with(['\n', '\r']);
        if !is_kept && !is_empty {
            draft.put(start..start, unit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::refactor::expressions::{candidates, occurrences, scope_of};

    /// The text after the refactoring of what is between the `|`, in all places when `all`; the new name is `x`.
    fn after(marked: &str, all: bool) -> Result<String, Refused> {
        let start = marked.find('|').expect("a selection");
        let end = marked.rfind('|').expect("a selection") - 1;
        let code = Code::read("typescriptreact", marked.replace('|', "").into()).unwrap();
        let value = candidates(&code, start..end)?[0];
        let places = match all {
            true => occurrences(&code, value, scope_of(&code, value)),
            false => vec![value],
        };
        let named = introduced(&code, value, &places, "const", "  ")?.named("x");
        let mut text = code.text.to_string();
        for (range, new) in named.edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        for name in &named.names {
            assert_eq!(&text[name.clone()], "x", "{marked}");
        }
        assert!(named.names.len() > usize::from(all), "{marked}");
        let read = Code::read("typescriptreact", text.as_str().into()).unwrap();
        assert!(read.syntax.is_whole(read.syntax.root()), "{text}");
        Ok(text)
    }

    #[test]
    fn n18_nv142_the_declaration_goes_before_the_statement() {
        for (marked, expected) in [
            ("f(|a.b|);\n", "const x = a.b;\nf(x);\n"),
            ("f(|a.b|)\n", "const x = a.b\nf(x)\n"),
            (
                "function f() {\n  // why\n  return |a.b| + 1;\n}\n",
                "function f() {\n  const x = a.b;\n  // why\n  return x + 1;\n}\n",
            ),
            ("{ f(|a.b|); }\n", "{ const x = a.b; f(x); }\n"),
            ("|f(a)|;\ng();\n", "const x = f(a);\ng();\n"),
            (
                "export const a = f(|b.c|);\n",
                "const x = b.c;\nexport const a = f(x);\n",
            ),
            (
                "class A {\n  b = |c.d|;\n}\n",
                "const x = c.d;\nclass A {\n  b = x;\n}\n",
            ),
            (
                "switch (a) {\n  case 1:\n    f(|a.b|);\n}\n",
                "switch (a) {\n  case 1:\n    const x = a.b;\n    f(x);\n}\n",
            ),
            (
                "{\n  f(\n    |g({\n      a: 1,\n    })|,\n  );\n}\n",
                "{\n  const x = g({\n    a: 1,\n  });\n  f(\n    x,\n  );\n}\n",
            ),
        ] {
            assert_eq!(after(marked, false).as_deref(), Ok(expected), "{marked}");
        }
    }

    #[test]
    fn n18_a_statement_alone_gets_braces() {
        for (marked, expected) in [
            (
                "if (a) f(|a.b|);\nelse g();\n",
                "if (a) {\n  const x = a.b;\n  f(x);\n}\nelse g();\n",
            ),
            (
                "for (const a of b)\n  f(|a.b|);\n",
                "for (const a of b) {\n  const x = a.b;\n  f(x);\n}\n",
            ),
            (
                "if (a) // why\n  f(|a.b|);\n",
                "if (a) // why\n  {\n  const x = a.b;\n  f(x);\n}\n",
            ),
            (
                "if (a) f({\n  b: |a.b|,\n});\n",
                "if (a) {\n  const x = a.b;\n  f({\n    b: x,\n  });\n}\n",
            ),
        ] {
            assert_eq!(after(marked, false).as_deref(), Ok(expected), "{marked}");
        }
    }

    #[test]
    fn n18_an_arrow_function_with_only_a_value_gets_a_block() {
        for (marked, expected) in [
            (
                "list.map((a) => f(|a.b|));\n",
                "list.map((a) => {\n  const x = a.b;\n  return f(x);\n});\n",
            ),
            (
                "const f = (a) => ({ c: |a.b| });\n",
                "const f = (a) => {\n  const x = a.b;\n  return { c: x };\n};\n",
            ),
            (
                "const f = (a) =>\n  a.c + |a.b|;\n",
                "const f = (a) => {\n  const x = a.b;\n  return a.c + x;\n};\n",
            ),
        ] {
            assert_eq!(after(marked, false).as_deref(), Ok(expected), "{marked}");
        }
    }

    #[test]
    fn n18_nv142_all_occurrences_have_one_declaration_that_they_see() {
        assert_eq!(
            after("if (a) {\n  f(|b.c|);\n} else {\n  g(b.c);\n}\n", true).as_deref(),
            Ok("const x = b.c;\nif (a) {\n  f(x);\n} else {\n  g(x);\n}\n")
        );
        assert_eq!(
            after("f(b);\n|f(b)|;\ng(f(b));\n", true).as_deref(),
            Ok("const x = f(b);\nx;\ng(x);\n")
        );
    }

    #[test]
    fn n18_what_is_declared_inside_does_not_come_out() {
        let refused = |name: &str| Err(Refused::UsesWhatIsInside(name.to_owned()));
        assert_eq!(
            after("for (let i = 0; |i < a|; i++) {}\n", false),
            refused("i")
        );
        assert_eq!(
            after("class A {\n  b = |this.c|;\n}\n", false),
            refused("this")
        );
        // Its own parameter goes with it.
        assert_eq!(
            after("f(|(a) => a|);\n", false).as_deref(),
            Ok("const x = (a) => a;\nf(x);\n")
        );
    }
}
