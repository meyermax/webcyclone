//! What the tokens of a script make together, as far as the typing needs it (docs/decisions/0178): where a statement starts, what
//! a pair of braces is, the parameters of a function. The code around the caret is seldom whole while it is typed: this reads
//! what is there. The commands over finished code ask the structure of the station E5.

use std::ops::Range;

use super::scan::{Code, Kind};

/// What the braces hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Statements.
    Block,
    /// Methods and fields of a class.
    Class,
    /// Members of an interface or of a type.
    Type,
    /// Values of an enum.
    Enum,
    /// Properties of an object, names of an import.
    Object,
}

/// The words a declaration may start with before its own.
pub const MODIFIERS: [&str; 14] = [
    "export",
    "default",
    "async",
    "declare",
    "abstract",
    "public",
    "private",
    "protected",
    "static",
    "override",
    "readonly",
    "get",
    "set",
    "accessor",
];

/// The words after which braces are an object.
const BEFORE_AN_OBJECT: [&str; 15] = [
    "return", "typeof", "case", "in", "of", "delete", "void", "throw", "new", "yield", "await",
    "default", "import", "export", "type",
];

/// Whether the words before a token go on in it over a line break.
fn goes_on(code: &Code<'_>, before: usize, token: usize) -> bool {
    let text = code.text_of(token);
    let next_goes_on = match code.tokens[token].kind {
        Kind::Sign => !matches!(text, "@" | "!" | "~" | "++" | "--" | ";"),
        Kind::Word => matches!(
            text,
            "else" | "catch" | "finally" | "instanceof" | "in" | "of" | "as" | "satisfies"
        ),
        _ => false,
    };
    let text = code.text_of(before);
    let goes_on_after = match code.tokens[before].kind {
        // `Promise<void>` and `a!` may be the end of a line.
        Kind::Sign => !matches!(text, ";" | "++" | "--" | ">" | "!"),
        Kind::Word => matches!(
            text,
            "else" | "extends" | "implements" | "new" | "typeof" | "await" | "in" | "of"
        ),
        _ => false,
    };
    next_goes_on || goes_on_after || is_a_decorator(code, before)
}

/// Whether a token ends a decorator: `@Name`, `@Name.other`, `@Name(…)`.
fn is_a_decorator(code: &Code<'_>, last: usize) -> bool {
    let mut at = Some(last);
    if code.tokens[last].kind == Kind::Open(b'(') {
        at = code.before(last);
    }
    while let Some(word) = at {
        let Some(sign) = code.before(word) else {
            return false;
        };
        match code.text_of(sign) {
            "@" => return true,
            "." => at = code.before(sign),
            _ => return false,
        }
    }
    false
}

/// Whether braces look like a block by what is right before them. [`holder`] reads the whole declaration: too much for
/// each token of a long line.
fn looks_like_a_block(code: &Code<'_>, open: usize) -> bool {
    let Some(before) = code.before(open) else {
        return true;
    };
    match code.tokens[before].kind {
        Kind::Sign => matches!(code.text_of(before), ">" | ";"),
        Kind::Word => !BEFORE_AN_OBJECT.contains(&code.text_of(before)),
        _ => true,
    }
}

/// Whether a statement ends before a token: at a semicolon, after a block, at a line break nothing goes on over; at a
/// comma too when the bracket has a list (`by_comma`).
fn starts(code: &Code<'_>, token: usize, by_comma: bool) -> bool {
    let Some(before) = code.before(token) else {
        return true;
    };
    if code.is(before, ";") || by_comma && code.is(before, ",") {
        return true;
    }
    if goes_on(code, before, token) {
        return false;
    }
    // `do { … } while (…)`.
    let is_do = |open: usize| code.before(open).is_some_and(|word| code.is(word, "do"));
    if code.is(token, "while") && is_do(before) {
        return false;
    }
    let is_after_a_block = || {
        code.tokens[before].kind == Kind::Open(b'{')
            && matches!(code.tokens[token].kind, Kind::Word)
            && looks_like_a_block(code, before)
    };
    code.text[code.end_of(before)..code.tokens[token].start].contains('\n') || is_after_a_block()
}

/// The first token of the statement a token is in, in the same bracket.
pub fn statement_start(code: &Code<'_>, token: usize, by_comma: bool) -> usize {
    let mut at = token;
    while !starts(code, at, by_comma) {
        match code.before(at) {
            Some(before) => at = before,
            None => break,
        }
    }
    at
}

/// The tokens of a statement from its first one to `last`, in the same bracket.
pub fn statement_to(code: &Code<'_>, last: usize, by_comma: bool) -> Vec<usize> {
    let first = statement_start(code, last, by_comma);
    let mut found = vec![last];
    let mut at = last;
    while at != first {
        let Some(before) = code.before(at) else {
            break;
        };
        found.push(before);
        at = before;
    }
    found.reverse();
    found
}

/// The word that says what a statement declares, after its modifiers and decorators.
pub fn head(code: &Code<'_>, statement: &[usize]) -> Option<usize> {
    let mut at = 0;
    while let Some(&token) = statement.get(at) {
        if code.is(token, "@") {
            // `@Name`, `@Name.other(…)`.
            at += 2;
            while statement.get(at).is_some_and(|&next| code.is(next, ".")) {
                at += 2;
            }
            let is_a_call = statement
                .get(at)
                .is_some_and(|&next| code.tokens[next].kind == Kind::Open(b'('));
            at += usize::from(is_a_call);
            continue;
        }
        let next = statement.get(at + 1);
        // `get(…)`, `static = 1`: the name of a member, not a modifier.
        let is_a_name = next.is_none_or(|&next| {
            matches!(code.tokens[next].kind, Kind::Open(b'('))
                || matches!(code.text_of(next), "=" | ":" | ";" | "?")
        });
        let is_a_modifier = MODIFIERS.contains(&code.text_of(token)) && !is_a_name;
        // `const enum`.
        let is_const_enum =
            code.is(token, "const") && next.is_some_and(|&next| code.is(next, "enum"));
        if !is_a_modifier && !is_const_enum {
            return Some(token);
        }
        at += 1;
    }
    None
}

/// What the braces that `open` starts hold.
pub fn holder(code: &Code<'_>, open: usize) -> Holder {
    let Some(before) = code.before(open) else {
        // The first thing in a bracket: an argument, an element, a value.
        let around = code.tokens[open]
            .parent()
            .map(|around| code.tokens[around].kind);
        return match around {
            None | Some(Kind::Open(b'{')) => Holder::Block,
            _ => Holder::Object,
        };
    };
    let text = code.text_of(before);
    match code.tokens[before].kind {
        Kind::Sign if text == "=>" || text == ";" => Holder::Block,
        // The end of a type: `f(): Promise<void> {`, `f(): string[] {`.
        Kind::Sign if text == ">" => of_a_declaration(code, before),
        Kind::Sign => {
            let is_a_type = matches!(text, "=" | "|" | "&" | ":" | "<")
                && head(code, &statement_to(code, before, false))
                    .is_some_and(|word| code.is(word, "type"));
            if is_a_type {
                Holder::Type
            } else {
                Holder::Object
            }
        }
        Kind::Word if BEFORE_AN_OBJECT.contains(&text) => Holder::Object,
        _ => of_a_declaration(code, before),
    }
}

/// What the braces after a declaration that ends with `last` hold.
fn of_a_declaration(code: &Code<'_>, last: usize) -> Holder {
    let statement = statement_to(code, last, false);
    let word = head(code, &statement).map(|word| code.text_of(word));
    match word {
        Some("class") => Holder::Class,
        Some("interface") => Holder::Type,
        Some("enum") => Holder::Enum,
        // `const A = class B {`.
        _ if statement.iter().any(|&token| code.is(token, "class")) => Holder::Class,
        _ => Holder::Block,
    }
}

/// A function as its documentation needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// The names of its parameters, the ones of an object that is taken apart each.
    pub parameters: Vec<String>,
    /// A parameter is taken apart into some of the names: it has no name of its own.
    pub has_patterns: bool,
    /// Whether it gives a value back.
    pub returns: bool,
    /// Where its declaration starts and its body, or the declaration without one, ends.
    pub range: Range<usize>,
}

/// The function that the statement or the member that starts with the token `first` declares: `function a()`, a method,
/// `const a = () => …`.
pub fn signature(code: &Code<'_>, first: usize) -> Option<Signature> {
    let around = code.tokens[first].parent();
    let holder = around
        .filter(|&open| code.tokens[open].kind == Kind::Open(b'{'))
        .map(|open| holder(code, open));
    let by_comma = matches!(holder, Some(Holder::Object | Holder::Enum));
    let level: Vec<usize> = code
        .children(around, first)
        .into_iter()
        .filter(|&token| token >= first && !code.tokens[token].is_comment())
        .collect();
    let end = (1..level.len())
        .find(|&at| starts(code, level[at], by_comma) || by_comma && code.is(level[at], ","))
        .unwrap_or(level.len());
    let is_the_end = |&token: &usize| code.is(token, ";");
    let end = end - usize::from(level[..end].last().is_some_and(is_the_end));
    let statement = &level[..end];
    let at_word = statement
        .iter()
        .position(|&token| Some(token) == head(code, statement))?;
    let word = code.text_of(statement[at_word]);
    let is_pair = |at: usize, bracket: u8| {
        let token = statement.get(at);
        token.is_some_and(|&token| code.tokens[token].kind == Kind::Open(bracket))
    };
    // The place of the parentheses with the parameters.
    let parentheses = |from: usize| (from..statement.len()).find(|&at| is_pair(at, b'('));
    let is_a_member = matches!(holder, Some(Holder::Class | Holder::Type | Holder::Object));
    // `f: (a) => b` is a function of an object; after the parentheses of a method the colon is of its type.
    let is_a_value = |at: usize| {
        let is_a_property = holder == Some(Holder::Object) && at == at_word + 1;
        code.is(statement[at], "=") || is_a_property && code.is(statement[at], ":")
    };
    let equals = (at_word..statement.len()).find(|&at| is_a_value(at));
    let is = |at: usize, word: &str| statement.get(at).is_some_and(|&token| code.is(token, word));
    let at = if word == "function" {
        parentheses(at_word)?
    } else if let Some(equals) = equals {
        let at = parentheses(equals);
        let has_an_arrow = statement[equals..]
            .iter()
            .any(|&token| code.is(token, "=>"));
        // `a => a + 1` has no parentheses.
        let one = equals + 1 + usize::from(is(equals + 1, "async"));
        let is_a_name = statement
            .get(one)
            .is_some_and(|&token| code.tokens[token].kind == Kind::Word);
        if is_a_name && is(one + 1, "=>") {
            let name = code.text_of(statement[one]).to_owned();
            return Some(Signature {
                parameters: vec![name],
                has_patterns: false,
                returns: gives_back(code, &statement[one + 1..]),
                range: code.tokens[first].start..code.end_of(*statement.last()?),
            });
        }
        let at = at?;
        let is_a_function = is(one, "function");
        let is_an_arrow = has_an_arrow && (at <= one || is(one, "<"));
        (is_a_function || is_an_arrow).then_some(at)?
    } else if is_a_member {
        let at = parentheses(at_word)?;
        // A name, or a name in brackets, and maybe the parameters of its type.
        let is_a_name = at == at_word + 1 || is(at_word + 1, "<") || is(at_word + 1, "?");
        is_a_name.then_some(at)?
    } else {
        return None;
    };
    let before = at_word.checked_sub(1).map(|at| statement[at]);
    let is_a_setter = before.is_some_and(|before| code.is(before, "set"));
    let is_a_constructor = word == "constructor" || is_a_setter;
    let (parameters, has_patterns) = parameters(code, statement[at]);
    Some(Signature {
        parameters,
        has_patterns,
        returns: !is_a_constructor && gives_back(code, &statement[at + 1..]),
        range: code.tokens[first].start..code.end_of(*statement.last()?),
    })
}

/// The names between the parentheses `open`, and whether some of them are parts of one parameter.
fn parameters(code: &Code<'_>, open: usize) -> (Vec<String>, bool) {
    // `private a: B`; a parameter may have the name `get`.
    let is_a_modifier = |token: usize| {
        let next = code.tokens.get(token + 1);
        MODIFIERS.contains(&code.text_of(token)) && next.is_some_and(|next| next.kind == Kind::Word)
    };
    let mut names = Vec::new();
    let mut has_patterns = false;
    let mut is_at_a_name = true;
    let mut depth = 0_i32;
    for token in code.children(Some(open), open) {
        let text = code.text_of(token);
        match code.tokens[token].kind {
            // `Map<string, number>` is one type.
            Kind::Sign if text == "<" => depth += 1,
            Kind::Sign if text == ">" => depth -= 1,
            Kind::Sign if text == "," && depth <= 0 => is_at_a_name = true,
            Kind::Open(b'{' | b'[') if is_at_a_name => {
                has_patterns = true;
                names.extend(names_of_a_pattern(code, token));
                is_at_a_name = false;
            }
            Kind::Word if is_at_a_name && !is_a_modifier(token) => {
                if text != "this" {
                    names.push(text.to_owned());
                }
                is_at_a_name = false;
            }
            _ => {}
        }
    }
    (names, has_patterns)
}

/// The names an object or an array is taken apart into: of `{a, b: c, ...d}` `a`, `c` and `d`.
fn names_of_a_pattern(code: &Code<'_>, open: usize) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut is_at_a_name = true;
    for token in code.children(Some(open), open) {
        let text = code.text_of(token);
        match code.tokens[token].kind {
            Kind::Sign if text == "," => is_at_a_name = true,
            Kind::Sign if text == ":" => {
                names.pop();
                is_at_a_name = true;
            }
            Kind::Open(b'{' | b'[') if is_at_a_name => {
                names.extend(names_of_a_pattern(code, token));
                is_at_a_name = false;
            }
            Kind::Word if is_at_a_name => {
                names.push(text.to_owned());
                is_at_a_name = false;
            }
            _ => {}
        }
    }
    names
}

/// Whether what is after the parameters gives a value: the type says it, or a `return` with one, or an arrow to an
/// expression.
fn gives_back(code: &Code<'_>, rest: &[usize]) -> bool {
    let arrow = rest.iter().position(|&token| code.is(token, "=>"));
    let is_body = |token: usize| code.tokens[token].kind == Kind::Open(b'{');
    let body = match arrow {
        Some(arrow) => match rest.get(arrow + 1) {
            Some(&body) if is_body(body) => Some(body),
            Some(_) => return says_a_type(code, &rest[..arrow]).unwrap_or(true),
            None => None,
        },
        None => rest.last().copied().filter(|&last| is_body(last)),
    };
    let type_ends = body.and_then(|body| rest.iter().position(|&token| token == body));
    let the_type = &rest[..arrow.or(type_ends).unwrap_or(rest.len())];
    says_a_type(code, the_type).unwrap_or_else(|| body.is_some_and(|body| returns(code, body)))
}

/// Whether the type after the parameters is of a value; `None` without a type.
fn says_a_type(code: &Code<'_>, tokens: &[usize]) -> Option<bool> {
    let (&colon, the_type) = tokens.split_first()?;
    if !code.is(colon, ":") || the_type.is_empty() {
        return None;
    }
    let words: Vec<&str> = the_type
        .iter()
        .map(|&token| code.text_of(token))
        .filter(|text| *text != ";")
        .collect();
    Some(!matches!(
        words.as_slice(),
        ["void" | "never" | "undefined"] | ["Promise", "<", "void", ">"]
    ))
}

/// Whether the body has a `return` with a value that is its own, not of a function in it.
fn returns(code: &Code<'_>, body: usize) -> bool {
    code.children(Some(body), body).into_iter().any(|token| {
        if code.is(token, "return") {
            let next = code.tokens.get(token + 1);
            return next.is_some_and(|next| {
                let is_an_end = matches!(next.kind, Kind::Close(_)) || code.is(token + 1, ";");
                !is_an_end && !code.text[code.tokens[token].end..next.start].contains('\n')
            });
        }
        let is_a_block = code.tokens[token].kind == Kind::Open(b'{')
            && holder(code, token) == Holder::Block
            && !is_a_body(code, token);
        is_a_block && returns(code, token)
    })
}

/// Whether the braces are the body of a function, not of `if`, `for` and the like.
pub fn is_a_body(code: &Code<'_>, open: usize) -> bool {
    let Some(before) = code.before(open) else {
        return false;
    };
    if code.is(before, "=>") {
        return true;
    }
    let statement = statement_to(code, before, false);
    if statement.iter().any(|&token| code.is(token, "function")) {
        return true;
    }
    code.tokens[before].kind == Kind::Open(b'(')
        && !code.before(before).is_some_and(|word| {
            matches!(
                code.text_of(word),
                "if" | "for" | "while" | "switch" | "catch" | "with" | "await"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::super::scan::{Family, scan};
    use super::*;

    fn read(text: &str) -> Code<'_> {
        scan(text, 0..text.len(), Family::Script { jsx: true })
    }

    /// 0178: a statement starts after a semicolon or on a line that does not go on from the one before.
    #[test]
    fn e45_where_a_statement_starts() {
        let start = |text: &'static str| {
            let code = read(text);
            let last = code.children(None, 0).into_iter().last().unwrap();
            &text[code.tokens[statement_start(&code, last, false)].start..]
        };
        assert_eq!(start("a();\nb(c)"), "b(c)");
        assert_eq!(start("a()\nb(c)"), "b(c)");
        assert_eq!(start("a; b\n  .c()\n  .d()"), "b\n  .c()\n  .d()");
        assert_eq!(start("x\nconst a =\n  b"), "const a =\n  b");
        assert_eq!(start("if (a) {\n}\nelse {\n}"), "if (a) {\n}\nelse {\n}");
        assert_eq!(start("if (a) {\n}\nb"), "b");
        assert_eq!(start("do {\n}\nwhile (a)"), "do {\n}\nwhile (a)");
        assert_eq!(start("a\n// b\nc"), "c");
        assert_eq!(start("if (a) {} b(c)"), "b(c)");
        assert_eq!(start("a = {} + b"), "a = {} + b");
        assert_eq!(start("x\n@A.b(c)\nclass D"), "@A.b(c)\nclass D");
        assert_eq!(start("f(): A<B>\ng"), "g");
    }

    /// 0178: what a pair of braces holds.
    #[test]
    fn e45_what_the_braces_hold() {
        let of = |text: &str| {
            let code = read(text);
            let open = (0..code.tokens.len())
                .rfind(|&token| code.tokens[token].kind == Kind::Open(b'{'))
                .unwrap();
            holder(&code, open)
        };
        for block in [
            "{",
            "if (a) {",
            "a => {",
            "function f() {",
            "f(): string {",
            "f(): Promise<void> {",
            "else {",
            "try {",
            "a;\n{",
            "namespace A {",
        ] {
            assert_eq!(of(block), Holder::Block, "{block}");
        }
        for object in [
            "a = {", "f({", "[{", "return {", "import {", "a ? {", "f(a, {",
        ] {
            assert_eq!(of(object), Holder::Object, "{object}");
        }
        assert_eq!(of("export default class A extends B {"), Holder::Class);
        assert_eq!(of("a = class {"), Holder::Class);
        assert_eq!(of("interface A {"), Holder::Type);
        assert_eq!(of("type A = {"), Holder::Type);
        assert_eq!(of("export const enum A {"), Holder::Enum);
    }

    fn function(text: &str) -> Option<(Vec<String>, bool)> {
        let code = read(text);
        signature(&code, 0).map(|found| (found.parameters, found.returns))
    }

    /// E29: the parameters of a function and whether it gives something back.
    #[test]
    fn e29_the_signature_of_a_function() {
        let is = |text: &str, names: &[&str], returns: bool| {
            let names = names.iter().map(|&name| name.to_owned()).collect();
            assert_eq!(function(text), Some((names, returns)), "{text}");
        };
        is("function f(a, b = 1) { return a; }", &["a", "b"], true);
        is(
            "export default async function (a) { return; }",
            &["a"],
            false,
        );
        is(
            "function f(a: Map<string, number>, ...b: T[]): void {}",
            &["a", "b"],
            false,
        );
        is(
            "function f({a, b: c, ...d}: P): Promise<string> {}",
            &["a", "c", "d"],
            true,
        );
        is(
            "function f(this: A) { g(() => { return 1; }); }",
            &[],
            false,
        );
        is(
            "function f({a: {b, c}, d = [e]}) {}",
            &["b", "c", "d"],
            false,
        );
        is("function f(get: A, readonly b: B) {}", &["get", "b"], false);
        is("function f() { if (a) { return 1; } }", &[], true);
        is("const f = (a, b) => a + b;", &["a", "b"], true);
        is("const f = async a => { await a; };", &["a"], false);
        is("const f = function (a) { return a; };", &["a"], true);
        is("const f = <T,>(a: T): T => a;", &["a"], true);
        assert_eq!(function("const a = f(b);"), None);
        assert_eq!(function("a(b);"), None);
        assert_eq!(function("class A {}"), None);
    }

    /// E29: a method of a class and of an object has a signature too; a constructor gives nothing back.
    #[test]
    fn e29_the_signature_of_a_method() {
        let method = |text: &str| {
            let code = read(text);
            let open = (0..code.tokens.len())
                .find(|&token| code.text_of(token) == "{")
                .unwrap();
            signature(&code, open + 1).map(|found| (found.parameters, found.returns))
        };
        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|&name| name.into()).collect() };
        assert_eq!(
            method("class A { @B() private async f(a: C) { return a; } g(b) {} }"),
            Some((names(&["a"]), true))
        );
        assert_eq!(
            method("class A { constructor(private readonly a: B) { return 1; } }"),
            Some((names(&["a"]), false))
        );
        assert_eq!(
            method("a = { f(b) { return b; }, c: 1 }"),
            Some((names(&["b"]), true))
        );
        assert_eq!(
            method("a = { f: (b) => b, c: 1 }"),
            Some((names(&["b"]), true))
        );
        assert_eq!(
            method("interface A { f(a: B): C; }"),
            Some((names(&["a"]), true))
        );
        assert_eq!(method("class A { a = 1; f(b) {} }"), None);
    }
}
