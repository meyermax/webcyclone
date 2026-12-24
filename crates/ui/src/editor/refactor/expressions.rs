//! Which expressions of a text may become a name, where else the same one is, and what stands there after it (N18,
//! docs/decisions/0187).

use std::ops::Range;

use super::code::{Code, Draft, HERE, NAME, Refused};
use crate::editor::syntax::{Id, Kind, Role, names::is_written};

/// A part of a word: two of them side by side are one.
fn is_of_a_word(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$' | '#')
}

/// Whether a value is a link of a chain that a `?.` in it ends: `a?.b` of `a?.b.c`. By itself it gives `undefined`, and
/// the rest of the chain would fail.
fn is_cut_out_of_a_chain(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    if !matches!(syntax.role(id), Role::Object | Role::Callee) {
        return false;
    }
    let mut link = Some(id);
    while let Some(at) = link {
        if !matches!(
            syntax.kind(at),
            Kind::Member | Kind::Index | Kind::Call | Kind::NonNull
        ) {
            return false;
        }
        if syntax.operator(&code.text, at) == "?." {
            return true;
        }
        let object = syntax.child(at, Role::Object);
        let object = object.or_else(|| syntax.child(at, Role::Callee));
        link = object.or_else(|| syntax.child(at, Role::Value));
    }
    false
}

/// Whether a name can stand in the place of a node.
pub fn can_be_a_name(code: &Code, id: Id) -> bool {
    let syntax = &code.syntax;
    let kind = syntax.kind(id);
    let is_a_value = match kind {
        Kind::Function | Kind::Class => !syntax.is_a_statement(id),
        kind => kind.is_an_expression(),
    };
    let Some(around) = syntax.parent(id).filter(|_| is_a_value) else {
        return false;
    };
    let is_elsewhere = match syntax.role(id) {
        Role::Key | Role::Name | Role::Source | Role::Tag | Role::ClosingTag | Role::Label => true,
        // The method of an object loses its `this`; a function that is made here has none to lose.
        Role::Callee => matches!(
            kind,
            Kind::Name | Kind::Member | Kind::Index | Kind::NonNull | Kind::This
        ),
        _ => match syntax.kind(around) {
            Kind::Decorator | Kind::Import | Kind::ImportEquals | Kind::Export | Kind::Exported => {
                true
            }
            Kind::TaggedTemplate => syntax.role(id) == Role::Value,
            Kind::Unary => syntax.operator(&code.text, around) == "delete",
            // A directive, `'use strict'`, and what is done for its effect.
            Kind::ExpressionStatement => matches!(
                kind,
                Kind::String | Kind::Assignment | Kind::Update | Kind::Yield | Kind::Sequence
            ),
            kind => kind.is_a_type(),
        },
    };
    !is_elsewhere
        && !is_written(syntax, id)
        && !is_cut_out_of_a_chain(code, id)
        && syntax.is_whole(id)
}

/// The expressions a refactoring may be about, the innermost first: the selected one, or the ones around the caret up to
/// their statement.
pub fn candidates(code: &Code, selection: Range<usize>) -> Result<Vec<Id>, Refused> {
    let syntax = &code.syntax;
    if selection.is_empty() {
        let mut found = syntax.touching(selection.start);
        found.retain(|id| syntax.kind(*id) != Kind::Parenthesized && can_be_a_name(code, *id));
        let statement = found.first().and_then(|first| syntax.statement_of(*first));
        found.retain(|id| statement.is_none_or(|statement| syntax.is_in(*id, statement)));
        return match found.is_empty() {
            true => Err(Refused::NothingHere),
            false => Ok(found),
        };
    }
    let selected = &code.text[selection.clone()];
    let start = selection.start + selected.len() - selected.trim_start().len();
    let selected =
        selected.trim_end_matches(|letter: char| letter == ';' || letter.is_whitespace());
    let end = (selection.start + selected.len()).max(start);
    let innermost = syntax.at(&(start..end));
    let same = syntax.from(innermost);
    let mut same = same.take_while(|id| syntax.range(*id).start == start);
    // A statement without its `;` ends behind the expression.
    match same.find(|id| syntax.range(*id).end == end && can_be_a_name(code, *id)) {
        Some(id) => Ok(vec![id]),
        None if !syntax.is_whole(innermost) => Err(Refused::NotUnderstood),
        None => Err(Refused::NotOneExpression),
    }
}

/// Every place of `scope` that says the same as `value`, `value` too, in the order of the text.
pub fn occurrences(code: &Code, value: Id, scope: Id) -> Vec<Id> {
    let syntax = &code.syntax;
    let value = syntax.bare(value);
    let kind = syntax.kind(value);
    let mut found: Vec<Id> = syntax
        .inside(scope)
        .filter(|id| {
            *id == value
                || syntax.kind(*id) == kind && code.is_same(value, *id) && can_be_a_name(code, *id)
        })
        .collect();
    found.sort_by_key(|id| syntax.range(*id).start);
    found
}

/// The part of the text around which occurrences are looked for: the function around a value, or the whole text.
pub fn scope_of(code: &Code, value: Id) -> Id {
    let function = code.syntax.function_of(value);
    function.unwrap_or(code.syntax.root())
}

/// An expression without the parentheses that only it needs, when there is no comment in them.
pub fn without_parentheses(code: &Code, id: Id) -> Id {
    let syntax = &code.syntax;
    let mut at = id;
    while syntax.kind(at) == Kind::Parenthesized
        && let Some(inside) = syntax.child(at, Role::Value)
        && syntax.kind(inside) != Kind::Sequence
    {
        let (whole, own) = (syntax.range(at), syntax.range(inside));
        let is_blank = |gap: Range<usize>| code.text[gap].trim().is_empty();
        if !is_blank(whole.start + 1..own.start) || !is_blank(own.end..whole.end - 1) {
            break;
        }
        at = inside;
    }
    at
}

/// The place of an expression with the parentheses around it: a name needs none.
fn with_parentheses(code: &Code, id: Id) -> Id {
    let syntax = &code.syntax;
    let mut at = id;
    while let Some(around) = syntax.parent(at)
        && syntax.kind(around) == Kind::Parenthesized
        && without_parentheses(code, around) != around
    {
        at = around;
    }
    at
}

/// Puts the name in the place of an expression, with `before` before it: `this.` of a field. `is_here`: the person is
/// at this place.
pub fn put_the_name(draft: &mut Draft, code: &Code, place: Id, before: &str, is_here: bool) {
    let syntax = &code.syntax;
    let name = format!("{before}{}", if is_here { HERE } else { NAME });
    let place = with_parentheses(code, place);
    let range = syntax.range(place);
    let around = syntax.parent(place).map(|around| syntax.kind(around));
    let text = match (around, syntax.role(place)) {
        (Some(Kind::Shorthand), Role::Value) => format!("{}: {name}", code.of(place)),
        (Some(Kind::Element), Role::Item) | (Some(Kind::Attribute), Role::Value) => {
            format!("{{{name}}}")
        }
        _ => {
            // `return(a)`, `(a)in b`.
            let before = code.text[..range.start].ends_with(is_of_a_word);
            let behind = code.text[range.end..].starts_with(is_of_a_word);
            let blank = |is_needed: bool| if is_needed { " " } else { "" };
            format!("{}{name}{}", blank(before), blank(behind))
        }
    };
    draft.put(range, text);
}

/// The code of a node where the lines are indented by `to`: the lines of it that begin in a template stay.
pub fn text_at(code: &Code, id: Id, to: &str) -> String {
    let syntax = &code.syntax;
    let range = syntax.range(id);
    let from = code.indentation_at(range.start);
    let as_they_are: Vec<Range<usize>> = syntax
        .inside(id)
        .filter(|id| matches!(syntax.kind(*id), Kind::Template | Kind::String))
        .map(|id| syntax.range(id))
        .collect();
    let mut text = String::new();
    let mut at = range.start;
    for line in code.text[range].split_inclusive('\n') {
        let is_text = |own: &Range<usize>| own.start < at && at < own.end;
        let rest = line.strip_prefix(from);
        let moves = !text.is_empty() && !line.trim().is_empty() && !as_they_are.iter().any(is_text);
        match rest.filter(|_| moves) {
            Some(rest) => {
                text.push_str(to);
                text.push_str(rest);
            }
            None => text.push_str(line),
        }
        at += line.len();
    }
    text
}

/// How an expression is shown in a list: in one line.
pub fn shown(code: &Code, id: Id) -> String {
    const LONGEST: usize = 120;
    let words = code.of(id).split_whitespace();
    let line = words.collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with `|` at the caret, or around the selection, read as TypeScript with elements.
    fn read(marked: &str) -> (Code, Range<usize>) {
        let start = marked.find('|').expect("a caret");
        let end = marked.rfind('|').expect("a caret");
        let end = if end > start { end - 1 } else { start };
        let text = marked.replace('|', "");
        let code = Code::read("typescriptreact", text.into());
        (code.expect("a script"), start..end)
    }

    fn found(marked: &str) -> Result<Vec<String>, Refused> {
        let (code, selection) = read(marked);
        let found = candidates(&code, selection)?;
        Ok(found.into_iter().map(|id| shown(&code, id)).collect())
    }

    #[test]
    fn n18_nv142_the_expressions_around_the_caret() {
        let found = |marked: &str| found(marked).unwrap_or_default();
        assert_eq!(
            found("const a = f(b.c| + 1) * 2;"),
            ["b.c", "b.c + 1", "f(b.c + 1)", "f(b.c + 1) * 2"]
        );
        // The `b` is the object, the method alone would lose it.
        assert_eq!(found("b|.c(1);"), ["b", "b.c(1)"]);
        assert_eq!(
            found("list.map((a) => a.b|);"),
            ["a.b", "(a) => a.b", "list.map((a) => a.b)"]
        );
        // Not out of the statement in the function.
        assert_eq!(found("run(() => { a(b|); });"), ["b", "a(b)"]);
        assert_eq!(
            found("const a = <b c=\"d|\">e</b>;"),
            ["\"d\"", "<b c=\"d\">e</b>"]
        );
    }

    #[test]
    fn n18_what_cannot_be_a_name() {
        for marked in [
            "a| = 1;",
            "a|++;",
            "delete a.b|;",
            "import a from 'b|';",
            "'use| strict';",
            "let a: 'b|';",
            "for (a| of []) {}",
            "class A { b|() {} }",
        ] {
            let all = found(marked).unwrap_or_default();
            assert!(
                !all.iter()
                    .any(|it| ["a", "a.b", "'b'", "'use strict'", "b"].contains(&&**it)),
                "{marked}: {all:?}"
            );
        }
        assert_eq!(
            found("a?.b|.c;"),
            Ok(vec!["a?.b.c".to_owned()]),
            "`a?.b` ends the chain"
        );
        assert_eq!(found("|import a from 'b';"), Err(Refused::NothingHere));
    }

    #[test]
    fn n18_the_selected_expression() {
        assert_eq!(found("f(| a + b |);"), Ok(vec!["a + b".to_owned()]));
        assert_eq!(found("|f(a);|"), Ok(vec!["f(a)".to_owned()]));
        assert_eq!(found("f(|a|);"), Ok(vec!["a".to_owned()]));
        assert_eq!(found("a + |b + c|;"), Err(Refused::NotOneExpression));
        assert_eq!(found("|a(); b();|"), Err(Refused::NotOneExpression));
        assert_eq!(found("|let = = 1;|"), Err(Refused::NotUnderstood));
    }

    #[test]
    fn n18_the_same_expression_elsewhere() {
        let (code, caret) = read(
            "a.b;\nfunction f(a) {\n  a.b| + a . b;\n  a.b = 1;\n  a.b();\n  return { c: (a.b) };\n}\n",
        );
        let value = candidates(&code, caret).unwrap()[0];
        let all = occurrences(&code, value, scope_of(&code, value));
        let lines = all.iter().map(|id| {
            let start = code.syntax.range(*id).start;
            code.text[..start].matches('\n').count() + 1
        });
        assert_eq!(lines.collect::<Vec<_>>(), [3, 3, 6]);
    }

    #[test]
    fn n18_the_name_in_every_place() {
        for (marked, expected) in [
            ("f({ a| });", "f({ a: x });"),
            ("f((a| + b) * 2);", "f((x + b) * 2);"),
            ("f((|a + b|) * 2);", "f(x * 2);"),
            (
                "function f() { return(|a + b|); }",
                "function f() { return x; }",
            ),
            ("<a>|<b />|</a>;", "<a>{x}</a>;"),
            ("<a b=|\"c\"| />;", "<a b={x} />;"),
            ("<a b={|c.d|} />;", "<a b={x} />;"),
            ("`a ${|b|}`;", "`a ${x}`;"),
        ] {
            let (code, selection) = read(marked);
            let value = candidates(&code, selection).unwrap()[0];
            let mut draft = Draft::default();
            put_the_name(&mut draft, &code, value, "", false);
            let [(range, text)] = &draft.named("x").edits[..] else {
                panic!("one edit: {marked}");
            };
            let mut after = code.text.to_string();
            after.replace_range(range.clone(), text);
            assert_eq!(after, expected, "{marked}");
        }
    }

    #[test]
    fn n18_the_lines_of_a_value_move_but_not_the_ones_of_a_template() {
        let text = "{\n    |f({\n        a: `b\n        c`,\n    })|;\n}\n";
        let (code, selection) = read(text);
        let value = candidates(&code, selection).unwrap()[0];
        assert_eq!(text_at(&code, value, ""), "f({\n    a: `b\n        c`,\n})");
    }
}
