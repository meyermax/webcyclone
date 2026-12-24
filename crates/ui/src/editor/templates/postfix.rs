//! Postfix completion (E47, docs/decisions/0181): `value.if` becomes `if (value) {…}`. The template takes the
//! expression before the dot; one that makes a statement takes the whole expression of the statement and is offered
//! only where there is one.

use std::ops::Range;

use super::{
    scan,
    template::{Expansion, Layout, Value, expand},
};

/// What a template takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// The expression before the dot, with its calls and members.
    Expression,
    /// All of the statement, which is an expression: the template makes another statement of it.
    Statement,
}

/// A template of postfix completion.
#[derive(Clone, Copy, Debug)]
pub struct Postfix<'a> {
    /// What is typed after the dot.
    pub name: &'a str,
    pub takes: Takes,
    /// `$EXPR$` is the expression, `$NOT$` its opposite; the other variables are stops.
    pub template: &'a str,
}

const fn value(name: &'static str, template: &'static str) -> Postfix<'static> {
    Postfix {
        name,
        takes: Takes::Expression,
        template,
    }
}

const fn statement(name: &'static str, template: &'static str) -> Postfix<'static> {
    Postfix {
        name,
        takes: Takes::Statement,
        template,
    }
}

/// The templates of JavaScript and TypeScript.
pub const POSTFIX: [Postfix<'static>; 24] = [
    value("await", "await $EXPR$"),
    statement("const", "const $NAME$ = $EXPR$;$END$"),
    statement("else", "if ($NOT$) {\n\t$END$\n}"),
    statement("for", "for (const $ITEM$ of $EXPR$) {\n\t$END$\n}"),
    statement(
        "fori",
        "for (let $INDEX$ = 0; $INDEX$ < $EXPR$.length; $INDEX$++) {\n\t$END$\n}",
    ),
    statement("forin", "for (const $KEY$ in $EXPR$) {\n\t$END$\n}"),
    statement("forof", "for (const $ITEM$ of $EXPR$) {\n\t$END$\n}"),
    statement("if", "if ($EXPR$) {\n\t$END$\n}"),
    value("instanceof", "$EXPR$ instanceof $TYPE$$END$"),
    statement("let", "let $NAME$ = $EXPR$;$END$"),
    statement("log", "console.log($EXPR$);$END$"),
    value("new", "new $EXPR$($ARGUMENTS$)$END$"),
    value("not", "$NOT$"),
    statement("notnull", "if ($EXPR$ !== null) {\n\t$END$\n}"),
    statement("notundefined", "if ($EXPR$ !== undefined) {\n\t$END$\n}"),
    statement("null", "if ($EXPR$ === null) {\n\t$END$\n}"),
    value("par", "($EXPR$)"),
    statement("return", "return $EXPR$;"),
    statement("switch", "switch ($EXPR$) {\n\tcase $VALUE$:\n\t\t$END$\n}"),
    statement("throw", "throw $EXPR$;"),
    value("typeof", "typeof $EXPR$"),
    statement("undefined", "if ($EXPR$ === undefined) {\n\t$END$\n}"),
    statement("var", "var $NAME$ = $EXPR$;$END$"),
    statement("while", "while ($EXPR$) {\n\t$END$\n}"),
];

/// The expressions before a dot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
    expression: Range<usize>,
    statement: Option<Range<usize>>,
}

/// What stands before the dot at `dot`; `None`: nothing a template takes.
pub fn before(text: &str, dot: usize) -> Option<Before> {
    if scan::is_in_words(text, dot) {
        return None;
    }
    let expression = scan::chain(text, dot)?;
    let is_number = |range: &Range<usize>| {
        let mut digits = text[range.clone()].bytes();
        digits.all(|byte| byte.is_ascii_digit() || byte == b'_')
    };
    if is_number(&expression) {
        return None; // the dot of `1.5`
    }
    let statement = statement_of(text, &expression);
    Some(Before {
        expression,
        statement,
    })
}

/// The statement that `expression` ends, when all of it is one expression: `a > b` for `b`.
fn statement_of(text: &str, expression: &Range<usize>) -> Option<Range<usize>> {
    let line = text[..expression.start]
        .rfind('\n')
        .map_or(0, |feed| feed + 1);
    // Another statement of the same line, or the brace of a block, ends before it.
    let mut start = line;
    while let Some((byte, at)) = scan::find(&text[..expression.start], start, b";{}") {
        if byte == b'{' && !scan::is_a_block(text, at) {
            return None;
        }
        start = at + 1;
    }
    let start = scan::trimmed(&text[..expression.start], start);
    let in_a_block = match scan::opened(text, start) {
        Some((b'{', open)) => scan::is_a_block(text, open),
        Some(_) => false,
        None => true,
    };
    if !in_a_block {
        return None;
    }
    let left = &text[start..expression.start];
    let is_an_expression = left.is_empty()
        || !scan::begins_with_a_keyword(left)
            && !has_an_assignment(left)
            && left.trim_end().ends_with([
                '+', '-', '*', '/', '%', '<', '>', '=', '&', '|', '?', '!', '~', '^',
            ]);
    let is_a_part = {
        // `a` and, on the next line, `+ b`: the statement began above.
        let above = text[..start].trim_end();
        let is_above = text[above.len()..start].contains('\n');
        is_above && above.ends_with(['+', '-', '*', '%', '=', '&', '|', '?', ':', ',', '(', '['])
    };
    (is_an_expression && !is_a_part).then_some(start..expression.end)
}

/// Whether a `=` that is no comparison nor an arrow is in the code.
fn has_an_assignment(code: &str) -> bool {
    let bytes = code.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'=' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'=').count();
        let compares = at > 0 && matches!(bytes[at - 1], b'!' | b'<' | b'>');
        if run == 1 && !compares {
            return true;
        }
        at += run;
    }
    false
}

/// The template `name` with the expression before the dot, and what it replaces: up to `end`, the end of the name.
pub fn expanded(
    text: &str,
    dot: usize,
    end: usize,
    postfix: Postfix<'_>,
    unit: &str,
) -> Option<(Range<usize>, Expansion)> {
    let before = before(text, dot)?;
    let taken = taken(postfix, &before)?;
    let expression = &text[taken.clone()];
    let mut end = end;
    // The semicolon that is there already is the one of the template.
    if postfix.takes == Takes::Statement && text[end..].starts_with(';') {
        end += 1;
    }
    let layout = Layout {
        indent: scan::indent(text, taken.start),
        unit,
    };
    let out = expand(postfix.template, layout, |name| match name {
        "EXPR" => Value::Known(expression.to_owned()),
        "NOT" => Value::Known(opposite(expression)),
        "NAME" => Value::Asked(name_for(expression)),
        "ITEM" => Value::Asked(one_of(&name_for(expression))),
        "INDEX" => Value::Asked("i".into()),
        "KEY" => Value::Asked("key".into()),
        _ => Value::Asked(String::new()),
    });
    Some((taken.start..end, out))
}

fn taken(postfix: Postfix<'_>, before: &Before) -> Option<Range<usize>> {
    match postfix.takes {
        Takes::Expression => Some(before.expression.clone()),
        Takes::Statement => before.statement.clone(),
    }
}

/// Whether a template can take what is before the dot.
pub fn is_offered(postfix: Postfix<'_>, before: &Before) -> bool {
    taken(postfix, before).is_some()
}

/// `!a`, `a` for `!a`, `!(a > b)`.
fn opposite(expression: &str) -> String {
    let is_one = |code: &str| scan::chain(code, code.len()) == Some(0..code.len());
    match expression.strip_prefix('!') {
        Some(rest) if is_one(rest) => rest.to_owned(),
        _ if is_one(expression) => format!("!{expression}"),
        _ => format!("!({expression})"),
    }
}

/// A name for the value of an expression: the last name of it, without `get` and the like.
fn name_for(expression: &str) -> String {
    let bytes = expression.as_bytes();
    // The arguments of the last call and its indexes say nothing.
    let mut end = expression.len();
    while end > 0 && !scan::is_part_of_a_name(char::from(bytes[end - 1])) {
        let opened = match bytes[end - 1] {
            b')' | b']' => scan::opened(expression, end - 1),
            _ => None,
        };
        end = opened.map_or(end - 1, |(_, open)| open);
        end = expression.floor_char_boundary(end);
    }
    let last = &expression[scan::name_start(expression, end)..end];
    let bare = [
        "get", "find", "create", "load", "fetch", "read", "make", "to",
    ]
    .iter()
    .filter_map(|verb| last.strip_prefix(verb))
    .find(|rest| rest.starts_with(char::is_uppercase))
    .unwrap_or(last);
    let mut characters = bare.chars();
    let first = characters
        .next()
        .map(|first| first.to_lowercase().to_string());
    let name = first.unwrap_or_default() + characters.as_str();
    let is_free = !name.is_empty()
        && !name.starts_with(|first: char| first.is_ascii_digit())
        && !scan::begins_with_a_keyword(&name)
        && !matches!(
            name.as_str(),
            "new" | "default" | "this" | "null" | "true" | "false"
        );
    match is_free {
        true if name == expression => format!("{name}1"),
        true => name,
        false => "value".into(),
    }
}

/// The name of one of `names`: `user` of `users`.
fn one_of(names: &str) -> String {
    let names = names.trim_end_matches('1');
    let one = if let Some(stem) = names.strip_suffix("ies") {
        format!("{stem}y")
    } else if ["ses", "xes", "ches", "shes"]
        .iter()
        .any(|end| names.ends_with(end))
    {
        names[..names.len() - 2].to_owned()
    } else if names.ends_with('s') && !names.ends_with("ss") {
        names[..names.len() - 1].to_owned()
    } else {
        String::new()
    };
    match one.len() < 2 || scan::begins_with_a_keyword(&one) {
        true => "item".into(),
        false => one,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Postfix<'static> {
        let mut all = POSTFIX.into_iter();
        all.find(|postfix| postfix.name == name).expect(name)
    }

    /// The text after `code`, which ends with `.name` before the caret `|`, was expanded, with the first stop in `«»`.
    fn expanded_in(code: &str) -> Option<String> {
        let caret = code.find('|').expect("a caret");
        let text = code.replace('|', "");
        let start = scan::name_start(&text, caret);
        let postfix = named(&text[start..caret]);
        let (range, out) = expanded(&text, start - 1, caret, postfix, "  ")?;
        let mut new = out.text.clone();
        match out.stops.first() {
            Some(places) => {
                new.insert(places[0].end, '»');
                new.insert(places[0].start, '«');
            }
            None => new.insert(out.end, '|'),
        }
        let mut text = text;
        text.replace_range(range, &new);
        Some(text)
    }

    /// E47: the templates of the task, with the caret or the first stop where the person goes on.
    #[test]
    fn e47_the_expression_becomes_the_code_of_the_template() {
        for (code, done) in [
            ("  a.if|", "  if (a) {\n    |\n  }"),
            ("user.name.const|", "const «name» = user.name;"),
            ("user.const|", "const «user1» = user;"),
            ("getUser(1).let|;", "let «user» = getUser(1);"),
            ("a.b.return|", "return a.b;|"),
            ("a.log|;\nb", "console.log(a);|\nb"),
            ("users.forof|", "for (const «user» of users) {\n  \n}"),
            (
                "list.fori|",
                "for (let «i» = 0; i < list.length; i++) {\n  \n}",
            ),
            ("a.null|", "if (a === null) {\n  |\n}"),
            ("a.notnull|", "if (a !== null) {\n  |\n}"),
            ("a.undefined|", "if (a === undefined) {\n  |\n}"),
            ("x = a.b.not|;", "x = !a.b|;"),
            ("x = f(load().await|)", "x = f(await load()|)"),
            ("Shape.new|", "new Shape(«»)"),
        ] {
            assert_eq!(expanded_in(code).as_deref(), Some(done), "{code}");
        }
    }

    /// E47: a template of a statement takes the whole expression of the statement, and its opposite is of the whole.
    #[test]
    fn e47_a_statement_is_taken_whole() {
        assert_eq!(
            expanded_in("a > b.if|").as_deref(),
            Some("if (a > b) {\n  |\n}")
        );
        assert_eq!(
            expanded_in("a > b.else|").as_deref(),
            Some("if (!(a > b)) {\n  |\n}")
        );
        assert_eq!(expanded_in("!a.else|").as_deref(), Some("if (a) {\n  |\n}"));
        assert_eq!(
            expanded_in("f(); a && b.if|").as_deref(),
            Some("f(); if (a && b) {\n  |\n}")
        );
        assert_eq!(
            expanded_in("if (x) { a.return|").as_deref(),
            Some("if (x) { return a;|")
        );
        assert_eq!(
            expanded_in("a > b.not|").as_deref(),
            Some("a > !b|"),
            "only the last one"
        );
    }

    /// E47: where there is no statement only the templates of an expression are offered; in a string, a comment and a
    /// number none.
    #[test]
    fn e47_only_what_fits_is_offered() {
        let names = |code: &str| {
            let before = before(code, code.len());
            let fits = |postfix: &Postfix<'_>| {
                let before = before.as_ref();
                before.is_some_and(|before| is_offered(*postfix, before))
            };
            let names = POSTFIX.into_iter().filter(fits);
            names.map(|postfix| postfix.name).collect::<Vec<_>>()
        };
        assert_eq!(names("user").len(), POSTFIX.len());
        let of_an_expression = ["await", "instanceof", "new", "not", "par", "typeof"];
        for code in [
            "x = user",
            "f(user",
            "return user",
            "f({ a: 1, b",
            "a +\n  b",
        ] {
            assert_eq!(names(code), of_an_expression, "{code}");
        }
        for code in ["'user", "// user", "12", "", "a = "] {
            assert_eq!(names(code), [""; 0], "{code}");
        }
    }

    /// E47: a name that is suggested is no word of the language and not the value itself.
    #[test]
    fn e47_a_name_is_suggested_by_the_last_one() {
        for (code, name) in [
            ("new Shape(a)", "shape"),
            ("user.findName()[0]", "name"),
            ("a.class", "value"),
            ("\"a b\"", "b"),
            ("[1]", "value"),
            ("list.total", "total"),
            ("getTrue()", "value"),
            ("getDefault()", "value"),
        ] {
            assert_eq!(name_for(code), name, "{code}");
        }
        for (names, one) in [
            ("users", "user"),
            ("entries", "entry"),
            ("boxes", "box"),
            ("classes", "item"),
            ("list", "item"),
        ] {
            assert_eq!(one_of(names), one, "{names}");
        }
    }

    /// E47: a comparison is a part of the statement, an assignment is not; the code of the line above is another
    /// statement unless it goes on.
    #[test]
    fn e47_the_statement_begins_after_an_assignment_and_on_its_line() {
        for (code, done) in [
            ("a == b.if|", Some("if (a == b) {\n  |\n}")),
            ("a !== b.if|", Some("if (a !== b) {\n  |\n}")),
            ("a >= b.if|", Some("if (a >= b) {\n  |\n}")),
            ("x = a + b.if|", None),
            ("go();\na < b.if|", Some("go();\nif (a < b) {\n  |\n}")),
            ("x = a +\nb.if|", None),
            ("a.notundefined|", Some("if (a !== undefined) {\n  |\n}")),
        ] {
            assert_eq!(expanded_in(code).as_deref(), done, "{code}");
        }
    }
}
