//! Complete Current Statement (E45, docs/decisions/0178): what the line of the caret lacks to be a statement — the ends of its
//! strings and brackets, a body, a semicolon — comes, and the caret goes where the typing goes on.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{Change, Edit, indentation_at, line_end, line_start},
    grammar::{self, Holder},
    lines,
    scan::{self, Code, Family, Kind, Place},
};

/// What a line lacks at its end.
#[derive(Debug, PartialEq, Eq)]
enum Lacks {
    /// Nothing, or what we do not know.
    Nothing,
    /// The parentheses after the word, with the caret in them, and a body.
    Condition,
    /// A body in braces.
    Body,
    /// This sign.
    Sign(char),
}

/// Completes the statement on the line of the caret; without anything to complete the caret goes to a new line.
pub fn statement(text: &str, caret: &Caret, language: &str, unit: &str) -> Change {
    let at = caret.focus;
    let line = line_start(text, at)..line_end(text, at);
    let new_line = || lines::new_line_after(text, &[Caret::caret(at)], unit);
    let Some(code) = Place::of(text, language, at).code(text, line.clone(), scan::NEAR) else {
        return new_line();
    };
    let Some(last) = last_of(&code, &line) else {
        return new_line();
    };
    let Some(open) = left_open(&code, last, &line) else {
        // The brackets of the line end on another one.
        return new_line();
    };
    let end = code.tokens[last].end;
    let deep = indentation_at(text, at).to_owned();
    let body = format!("\n{deep}{unit}\n{deep}}}");
    let in_the_body = 1 + deep.len() + unit.len();
    let mut closers = String::new();
    if code.tokens[last].kind == Kind::String && !code.tokens[last].is_closed() {
        closers.push(
            text[code.tokens[last].start..]
                .chars()
                .next()
                .unwrap_or('"'),
        );
    }
    let ends_with_a_brace = code.tokens[last].kind == Kind::Open(b'{');
    let is_an_arrow = code.is(last, "=>");
    if ends_with_a_brace || is_an_arrow {
        // The body first, then what is around the function.
        let opening = if is_an_arrow { " {" } else { "" };
        let around = &open[usize::from(ends_with_a_brace)..];
        around
            .iter()
            .for_each(|&open| closers.push_str(closer(&code, open)));
        let outermost = around.last().copied();
        let sign = match is_an_arrow || outermost.is_some() {
            true => sign_after(&code, outermost.unwrap_or(last), &line),
            false => sign_after_a_body(&code, last),
        };
        closers.extend(sign);
        let new = format!("{opening}{body}{closers}");
        return Change::one(end..end, new, end + opening.len() + in_the_body);
    }
    open.iter()
        .for_each(|&open| closers.push_str(closer(&code, open)));
    let outermost = opening(&code, open.last().copied().unwrap_or(last));
    // An empty body on the line: `if (a) {}`.
    if let Some(inside) = empty_body(&code, last) {
        return Change::one(
            inside.clone(),
            body.strip_suffix('}').unwrap_or(&body),
            inside.start + in_the_body,
        );
    }
    match lacking(&code, outermost, &line) {
        Lacks::Condition => {
            let new = format!("{closers} () {{{body}");
            Change::one(end..end, new, end + closers.len() + 2)
        }
        Lacks::Body => {
            let caret = match empty_condition(&code, outermost) {
                Some(inside) => inside,
                None => end + closers.len() + 2 + in_the_body,
            };
            Change::one(end..end, format!("{closers} {{{body}"), caret)
        }
        lacks => {
            if let Lacks::Sign(sign) = lacks {
                closers.push(sign);
            }
            // A statement on several lines is as deep as its first one.
            let list = list_of(&code, outermost);
            let first = grammar::statement_start(&code, outermost, list);
            let deep = indentation_at(text, code.tokens[first].start);
            let mut edits: Vec<Edit> = Vec::new();
            let caret = line.end + closers.len() + 1 + deep.len();
            // What is after the statement on its line, a comment, stays there.
            match end == line.end {
                true => edits.push((end..end, format!("{closers}\n{deep}"))),
                false => {
                    edits.push((end..end, closers));
                    edits.push((line.end..line.end, format!("\n{deep}")));
                }
            }
            edits.retain(|(_, new)| !new.is_empty());
            Change::new(edits, Some(vec![Caret::caret(caret)]))
        }
    }
}

/// The last token of the line that is not a comment; `None` when it has none or its last one goes on below.
fn last_of(code: &Code<'_>, line: &Range<usize>) -> Option<usize> {
    let after = code.first_from(line.end);
    let mut on_the_line = (0..after)
        .rev()
        .take_while(|&token| code.tokens[token].end > line.start)
        .filter(|&token| !code.tokens[token].is_comment());
    let last = on_the_line.next()?;
    let token = &code.tokens[last];
    let is_among_words = code.tokens[..after]
        .last()
        .is_some_and(|token| token.kind == Kind::BlockComment && token.end > line.end);
    (token.start >= line.start && token.end <= line.end && !is_among_words).then_some(last)
}

/// The brackets the line opens and nothing closes, the innermost first; `None` when some of them ends on another line.
fn left_open(code: &Code<'_>, last: usize, line: &Range<usize>) -> Option<Vec<usize>> {
    let mut open = Vec::new();
    let mut around = match code.tokens[last].kind {
        Kind::Open(_) => Some(last),
        _ => code.tokens[last].parent(),
    };
    while let Some(bracket) = around {
        let token = &code.tokens[bracket];
        if token.start < line.start {
            break;
        }
        match token.mate() {
            None => open.push(bracket),
            Some(mate) if code.tokens[mate].end <= line.end => {}
            // `f(a` before a line that starts with the bracket of an outer call: it is not the end of this one, which
            // would have been the last on its line.
            Some(mate) if bracket != last && is_of_an_outer_one(code, mate, line) => {
                open.push(bracket)
            }
            Some(_) => return None,
        }
        if token.kind == Kind::Open(b'<') {
            return None;
        }
        around = token.parent();
    }
    Some(open)
}

fn is_of_an_outer_one(code: &Code<'_>, mate: usize, line: &Range<usize>) -> bool {
    let start = code.tokens[mate].start;
    let deep = indentation_at(code.text, start);
    let is_first = line_start(code.text, start) + deep.len() == start;
    is_first && deep.len() < indentation_at(code.text, line.start).len()
}

fn closer(code: &Code<'_>, open: usize) -> &'static str {
    match code.tokens[open].kind {
        Kind::Open(b'(') => ")",
        Kind::Open(b'[') => "]",
        // `{ a: 1` ends as it starts.
        _ if code.text[code.tokens[open].end..].starts_with(' ') => " }",
        _ => "}",
    }
}

/// Whether the bracket around a token has a list of things with commas between them.
fn list_of(code: &Code<'_>, token: usize) -> bool {
    let around = code.tokens[token].parent();
    around.is_some_and(|open| match code.tokens[open].kind {
        Kind::Open(b'{') => {
            !code.family.is_script()
                || matches!(grammar::holder(code, open), Holder::Object | Holder::Enum)
        }
        _ => true,
    })
}

/// The range between the braces of an empty block that ends with `last`.
fn empty_body(code: &Code<'_>, last: usize) -> Option<Range<usize>> {
    let token = &code.tokens[last];
    let open = token.mate().filter(|_| token.kind == Kind::Close(b'{'))?;
    let is_empty = open + 1 == last && code.family.is_script();
    (is_empty && grammar::holder(code, open) != Holder::Object)
        .then(|| code.tokens[open].end..token.start)
}

/// The place between the parentheses of a condition when nothing is there: `if ()`.
fn empty_condition(code: &Code<'_>, last: usize) -> Option<usize> {
    let open = opening(code, last);
    let token = &code.tokens[open];
    let has_a_condition = code
        .before(open)
        .is_some_and(|word| ["if", "while", "for", "switch"].contains(&code.text_of(word)));
    let is_empty = token.mate().is_none_or(|mate| mate == open + 1)
        && (token.mate().is_some()
            || open + 1 == code.tokens.len()
            || code.tokens[open + 1].parent() != Some(open));
    (has_a_condition && token.kind == Kind::Open(b'(') && is_empty).then_some(token.end)
}

/// The token itself, or the opening one of a pair.
fn opening(code: &Code<'_>, token: usize) -> usize {
    match code.tokens[token].kind {
        Kind::Close(_) => code.tokens[token].mate().unwrap_or(token),
        _ => token,
    }
}

/// What the statement that ends with `last` on the line lacks.
fn lacking(code: &Code<'_>, last: usize, line: &Range<usize>) -> Lacks {
    let sign = |sign: Option<char>| sign.map_or(Lacks::Nothing, Lacks::Sign);
    let last = opening(code, last);
    if !code.family.is_script() {
        return sign(sign_after(code, last, line));
    }
    let around = code.tokens[last].parent();
    if around.is_some_and(|open| code.tokens[open].kind != Kind::Open(b'{')) {
        return Lacks::Nothing;
    }
    let list = list_of(code, last);
    let statement = grammar::statement_to(code, last, list);
    let has_braces = statement
        .iter()
        .any(|&token| code.tokens[token].kind == Kind::Open(b'{'));
    let text = code.text_of(last);
    if code.tokens[last].kind == Kind::Word {
        match text {
            "else" | "try" | "finally" | "do" | "catch" => return Lacks::Body,
            "if" | "while" | "for" | "switch" => return Lacks::Condition,
            _ => {}
        }
    }
    let before = code.before(last);
    let is = |token: Option<usize>, words: &[&str]| {
        token.is_some_and(|token| words.contains(&code.text_of(token)))
    };
    if code.tokens[last].kind == Kind::Open(b'(') {
        let is_for_await =
            is(before, &["await"]) && is(before.and_then(|word| code.before(word)), &["for"]);
        if is(before, &["if", "for", "switch", "catch", "with"]) || is_for_await {
            return Lacks::Body;
        }
        if is(before, &["while"]) {
            let is_after_do = statement.first().is_some_and(|&first| code.is(first, "do"));
            return if is_after_do {
                Lacks::Sign(';')
            } else {
                Lacks::Body
            };
        }
    }
    let head = grammar::head(code, &statement);
    let is_abstract = statement.iter().any(|&token| code.is(token, "abstract"));
    let declares = head.map_or("", |head| code.text_of(head));
    let has_parentheses = || {
        let mut tokens = statement.iter();
        tokens.any(|&token| code.tokens[token].kind == Kind::Open(b'('))
    };
    match declares {
        "class" | "interface" | "enum" | "namespace" | "module" if !has_braces => {
            return Lacks::Body;
        }
        "function" if !has_braces => {
            return if has_parentheses() {
                Lacks::Body
            } else {
                Lacks::Condition
            };
        }
        _ => {}
    }
    let holder = around.map(|open| grammar::holder(code, open));
    let is_a_method = matches!(holder, Some(Holder::Class | Holder::Object))
        && !has_braces
        && !is_abstract
        && head.is_some_and(|head| {
            let next = statement
                .iter()
                .position(|&token| token == head)
                .map(|at| at + 1);
            let next = next.and_then(|at| statement.get(at));
            next.is_some_and(|&next| code.tokens[next].kind == Kind::Open(b'('))
        });
    if is_a_method {
        return Lacks::Body;
    }
    sign(sign_after(code, last, line))
}

/// The sign that ends what ends with `last`: a semicolon, a comma in a list, none where it has one or needs none.
fn sign_after(code: &Code<'_>, last: usize, line: &Range<usize>) -> Option<char> {
    let last = opening(code, last);
    let around = code.tokens[last].parent();
    let has_a_sign = matches!(code.text_of(last), ";" | "," | ":" | "." | "@");
    if has_a_sign {
        return None;
    }
    let next = code.tokens.get(code.first_from(line.end));
    match code.family {
        Family::Json => {
            let is_the_last = next.is_none_or(|next| matches!(next.kind, Kind::Close(_)));
            (around.is_some() && !is_the_last).then_some(',')
        }
        Family::Css { .. } => {
            let is_a_rule = code.tokens[last].kind == Kind::Open(b'{');
            let is_a_value = around.is_some() || code.text_of(code.first_from(line.start)) == "@";
            (is_a_value && !is_a_rule).then_some(';')
        }
        Family::Script { .. } => {
            let holder = match around {
                Some(open) if code.tokens[open].kind == Kind::Open(b'{') => {
                    grammar::holder(code, open)
                }
                Some(_) => return None,
                None => Holder::Block,
            };
            if matches!(holder, Holder::Object | Holder::Enum) {
                return Some(',');
            }
            if code.tokens[last].kind == Kind::Open(b'{') {
                return sign_after_a_body(code, last);
            }
            let statement = grammar::statement_to(code, last, false);
            // A decorator is before what it decorates.
            let is_a_decorator =
                code.is(statement[0], "@") && grammar::head(code, &statement).is_none();
            (!is_a_decorator).then_some(';')
        }
    }
}

/// The sign after the braces that `open` starts: `const a = { … };` has one, a function and a class have none.
fn sign_after_a_body(code: &Code<'_>, open: usize) -> Option<char> {
    if !code.family.is_script() {
        return None;
    }
    let around = code.tokens[open].parent();
    let holder = around
        .filter(|&open| code.tokens[open].kind == Kind::Open(b'{'))
        .map(|open| grammar::holder(code, open));
    if matches!(holder, Some(Holder::Object)) {
        return Some(',');
    }
    let statement = grammar::statement_to(code, open, false);
    let head = grammar::head(code, &statement)?;
    let is_a_value = matches!(
        code.text_of(head),
        "const" | "let" | "var" | "return" | "throw" | "type" | "import"
    ) || statement.iter().any(|&token| code.is(token, "="));
    is_a_value.then_some(';')
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn complete(marked: &str, language: &str) -> String {
        marked::run(marked, |text, carets| {
            statement(text, &carets[0], language, "  ")
        })
    }

    fn ts(marked: &str) -> String {
        complete(marked, "typescript")
    }

    /// E45: the ends of the brackets and of the string come with the semicolon, and the caret goes to a new line.
    #[test]
    fn e45_a_statement_gets_its_brackets_and_its_semicolon() {
        assert_eq!(ts("  foo(b‸ar"), "  foo(bar);\n  ‸");
        assert_eq!(ts("foo(a, [b, 'c‸\nd()"), "foo(a, [b, 'c']);\n‸\nd()");
        assert_eq!(ts("foo(‸)"), "foo();\n‸");
        assert_eq!(ts("const a = { b: 1‸"), "const a = { b: 1 };\n‸");
        assert_eq!(ts("a();‸"), "a();\n‸");
        assert_eq!(ts("a(b‸ // c"), "a(b); // c\n‸");
        assert_eq!(
            ts("function f() {\n  a(b‸\n}"),
            "function f() {\n  a(b);\n  ‸\n}"
        );
        assert_eq!(ts("f(\n  a(b‸\n);"), "f(\n  a(b)\n  ‸\n);");
        assert_eq!(ts("a\n  .b()\n  .c(‸)"), "a\n  .b()\n  .c();\n‸");
        assert_eq!(ts("@A()‸\nclass B {}"), "@A()\n‸\nclass B {}");
    }

    /// E45: a body comes where one is missing, and the caret goes into it, or into a condition that is empty.
    #[test]
    fn e45_a_body_comes_where_it_is_missing() {
        let body = "{\n  ‸\n}";
        for head in [
            "if (a)",
            "for (const a of b)",
            "while (a)",
            "function f(a)",
            "function f(): Promise<void>",
            "class A extends B",
            "interface A",
            "export enum A",
            "if (a) {\n} else",
            "if (a) {\n} else if (b)",
            "try",
            "do",
        ] {
            assert_eq!(ts(&format!("{head}‸")), format!("{head} {body}"));
        }
        assert_eq!(ts("if (a(b‸"), "if (a(b)) {\n  ‸\n}");
        assert_eq!(ts("if‸"), "if (‸) {\n  \n}");
        assert_eq!(ts("if (‸)"), "if (‸) {\n  \n}");
        assert_eq!(ts("if (‸"), "if (‸) {\n  \n}");
        assert_eq!(ts("do {\n} while (a)‸"), "do {\n} while (a);\n‸");
        assert_eq!(ts("if (a) return‸"), "if (a) return;\n‸");
        assert_eq!(
            ts("class A {\n  f()‸\n}"),
            "class A {\n  f() {\n    ‸\n  }\n}"
        );
        assert_eq!(
            ts("class A {\n  a = b()‸\n}"),
            "class A {\n  a = b();\n  ‸\n}"
        );
        assert_eq!(
            ts("class A {\n  abstract f()‸\n}"),
            "class A {\n  abstract f();\n  ‸\n}"
        );
    }

    /// E45: a body that is open is closed with what is around it; one that is there gets a new line.
    #[test]
    fn e45_an_open_body_is_closed() {
        // The bracket the line ends with is closed below: nothing goes in right after it.
        assert_eq!(ts("f(‸\n  a\n);"), "f(\n  ‸\n  a\n);");
        assert_eq!(ts("if (‸\n  a\n) {}"), "if (\n  ‸\n  a\n) {}");
        assert_eq!(ts("a = [‸\n  b\n];"), "a = [\n  ‸\n  b\n];");
        assert_eq!(ts("  f(‸\n)"), "  f(\n    ‸\n)");
        assert_eq!(ts("if (a) {‸"), "if (a) {\n  ‸\n}");
        assert_eq!(ts("if (a) {‸}"), "if (a) {\n  ‸\n}");
        assert_eq!(ts("if (a) {‸\n  b();\n}"), "if (a) {\n  ‸\n  b();\n}");
        assert_eq!(ts("a.map((b) =>‸"), "a.map((b) => {\n  ‸\n});");
        assert_eq!(ts("a.map((b) => {‸"), "a.map((b) => {\n  ‸\n});");
        assert_eq!(ts("const f = () =>‸"), "const f = () => {\n  ‸\n};");
        assert_eq!(ts("const a = {‸"), "const a = {\n  ‸\n};");
    }

    /// E45: a comma in an object, a semicolon in a type and in a style; nothing after the last value of JSON; a text without
    /// a grammar gets a new line.
    #[test]
    fn e45_the_sign_is_the_one_of_the_place() {
        assert_eq!(ts("a = {\n  b: 1‸\n};"), "a = {\n  b: 1,\n  ‸\n};");
        assert_eq!(
            ts("interface A {\n  b: C‸\n}"),
            "interface A {\n  b: C;\n  ‸\n}"
        );
        assert_eq!(ts("enum A {\n  B‸\n}"), "enum A {\n  B,\n  ‸\n}");
        assert_eq!(complete("a {\n  b: c‸\n}", "css"), "a {\n  b: c;\n  ‸\n}");
        assert_eq!(
            complete("{\n  \"a\": [1‸\n}", "json"),
            "{\n  \"a\": [1]\n  ‸\n}"
        );
        assert_eq!(
            complete("{\n  \"a\": 1‸\n  \"b\": 2\n}", "json"),
            "{\n  \"a\": 1,\n  ‸\n  \"b\": 2\n}"
        );
        assert_eq!(complete("  a (‸b", "plaintext"), "  a (b\n  ‸");
        assert_eq!(ts("  // a (‸"), "  // a (\n  ‸");
        assert_eq!(ts("  ‸"), "  \n  ‸");
    }
}
