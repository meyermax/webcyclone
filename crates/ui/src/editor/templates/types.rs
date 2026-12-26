//! Which type a place of the code expects, and whether the type of a name fits it (E44, ED-125, docs/decisions/0181). The
//! names of types are compared as they are written: a provider of a language says types only in words.

use super::{member, scan};

/// Where the type that a place expects is known from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// It is written there.
    Type(String),
    /// It is the one of the name at the byte: the other side of `=` or of a comparison.
    OfName(usize),
    /// The signature of the call says it: an argument.
    Argument,
}

/// How many blocks around a `return` are looked at for its function.
const BLOCKS: usize = 8;

/// What is expected where the word starts at `start`.
pub fn expected(text: &str, start: usize) -> Option<Expected> {
    let start = chain_start(text, start);
    let before = text.get(..start)?.trim_end();
    let word = &before[scan::name_start(before, before.len())..];
    if word == "return" {
        return result_around(text, start).map(Expected::Type);
    }
    if before.ends_with(['(', ',']) {
        let (bracket, open) = scan::opened(text, start)?;
        let callee = text[..open].trim_end();
        let name = &callee[scan::name_start(callee, callee.len())..];
        return match name {
            _ if bracket != b'(' => None,
            "if" | "while" => Some(Expected::Type("boolean".into())),
            "for" | "switch" | "catch" | "function" => None,
            "" if !callee.ends_with(['>', ')', ']']) => None,
            _ => Some(Expected::Argument),
        };
    }
    let signs = before.len() - before.trim_end_matches(['=', '!', '<', '>']).len();
    let (left, sign) = before.split_at(before.len() - signs);
    let left = left.trim_end();
    match sign {
        "=" => {
            let line = left.rfind(['\n', ';', '{', '(']).map_or(0, |at| at + 1);
            if let Some(annotation) = annotation(&left[line..]) {
                return Some(Expected::Type(annotation.to_owned()));
            }
            last_name(left).map(Expected::OfName)
        }
        "==" | "===" | "!=" | "!==" | "<" | ">" | "<=" | ">=" => {
            last_name(left).map(Expected::OfName)
        }
        _ => None,
    }
}

/// Where the value starts whose member the word is: `user.pet?.` before it. Without a dot it is the word itself.
fn chain_start(text: &str, start: usize) -> usize {
    let before = text.get(..start).unwrap_or_default().trim_end();
    let value = before.strip_suffix('.').filter(|it| !it.ends_with('.'));
    let value = value.map(|value| value.strip_suffix('?').unwrap_or(value).trim_end());
    let chain = value.and_then(|value| scan::chain(text, value.len()));
    chain.map_or(start, |chain| chain.start)
}

/// The start of the name that ends `code`.
fn last_name(code: &str) -> Option<usize> {
    let start = scan::name_start(code, code.len());
    (start < code.len()).then_some(start)
}

/// The type after the colon of a declaration, such as of `const a: string`.
fn annotation(code: &str) -> Option<&str> {
    let (_, at) = scan::find(code, 0, b":")?;
    // The branch of `a ? b : c` is no type.
    let name = code[..at].trim_end().trim_end_matches(['?', '!']);
    let is_a_name = !name.contains('?') && name.ends_with(scan::is_part_of_a_name);
    let found = code[at + 1..].trim();
    (is_a_name && !found.is_empty()).then_some(found)
}

/// The type of the result of the function around, when it is written.
fn result_around(text: &str, start: usize) -> Option<String> {
    let mut at = start;
    for _ in 0..BLOCKS {
        let (bracket, open) = scan::opened(text, at)?;
        at = open;
        if bracket != b'{' {
            continue;
        }
        let header = text[..open].trim_end();
        let header = header.strip_suffix("=>").map_or(header, str::trim_end);
        if header.ends_with(')') {
            let bracket = scan::opened(text, header.len() - 1)?.1;
            let word = text[..bracket].trim_end();
            let word = &word[scan::name_start(word, word.len())..];
            if matches!(word, "if" | "for" | "while" | "switch" | "catch" | "with") {
                continue;
            }
            return None; // a function that does not say its result
        }
        let from = header.rfind(['\n', ';']).map_or(0, |at| at + 1);
        if let Some(colon) = header[from..].rfind("):") {
            let result = header[from + colon + 2..].trim();
            let promised = result.strip_prefix("Promise<");
            let promised = promised.and_then(|result| result.strip_suffix('>'));
            let is_async = scan::find(&header[from..], 0, b"(").is_some_and(|(_, paren)| {
                let mut words = header[from..from + paren].split_whitespace();
                words.any(|word| word == "async")
            });
            let result = promised.filter(|_| is_async).unwrap_or(result);
            return Some(result.to_owned());
        }
    }
    None
}

/// The type of a parameter as a signature shows it: of `name: string`.
pub fn of_parameter(parameter: &str) -> Option<String> {
    let (_, at) = scan::find(parameter, 0, b":")?;
    let found = parameter[at + 1..].trim();
    let is_rest = parameter.trim_start().starts_with("...");
    let one = found.strip_suffix("[]").filter(|_| is_rest);
    Some(one.unwrap_or(found).to_owned())
}

/// The type of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub is: String,
    /// What a call of it gives.
    pub gives: Option<String>,
}

/// The type in what the provider says of a name: `const a: string`, `(method) A.b(c: number): string`.
pub fn said(words: &str) -> Option<Known> {
    let code = code_of(words)?;
    // Its kind in parentheses, such as `(property)`; the signature `(a: b): c` alone has a colon in them.
    let mut code = code.trim();
    while let Some(rest) = code.strip_prefix('(') {
        let (kind, after) = rest.split_once(')')?;
        if !kind.chars().all(|it| it.is_alphabetic() || it == ' ') || !after.starts_with(' ') {
            break;
        }
        code = after.trim_start();
    }
    let (sign, at) = scan::find(code, 0, b":(")?;
    if sign == b':' {
        let is = code[at + 1..].trim();
        return Some(Known {
            is: is.to_owned(),
            gives: result_of(is).map(str::to_owned),
        });
    }
    let (_, close) = scan::find(code, at + 1, b")")?;
    let gives = code[close + 1..].trim_start().strip_prefix(':')?;
    // `(+2 overloads)` is not of the type.
    let gives = gives.split("(+").next()?.trim();
    Some(Known {
        is: format!("{} => {gives}", &code[at..=close]),
        gives: Some(gives.to_owned()),
    })
}

/// The code in what the provider says: the first block of the Markdown, or all of it.
fn code_of(words: &str) -> Option<&str> {
    match words.split_once("```") {
        Some((_, code)) => code.split_once('\n')?.1.split("```").next(),
        None => Some(words),
    }
}

/// What the name of a type stands for, in what the provider says of it: `type Id = string | number`. `None`: it is a class
/// or an interface, or it has parameters.
pub fn meaning(words: &str, name: &str) -> Option<String> {
    let (before, meaning) = code_of(words)?.split_once(&format!("type {name} ="))?;
    let is_said_of_it = before.is_empty() || before.ends_with([' ', '\n']);
    // A name that is imported has its import under it.
    let meaning = meaning.split("\nimport ").next()?.trim();
    (is_said_of_it && !meaning.is_empty()).then(|| meaning.to_owned())
}

/// The types that the language has itself: nobody declares them.
const OF_THE_LANGUAGE: [&str; 15] = [
    "any",
    "bigint",
    "boolean",
    "false",
    "never",
    "null",
    "number",
    "object",
    "string",
    "symbol",
    "this",
    "true",
    "undefined",
    "unknown",
    "void",
];

/// The name and the arguments of a type that is declared somewhere: of `Map<string, User>`.
pub fn named(one: &str) -> Option<(&str, Vec<String>)> {
    let (name, rest) = one.split_at(scan::name_end(one, 0));
    let is_a_name = !name.is_empty()
        && !name.starts_with(|first: char| first.is_ascii_digit())
        && !OF_THE_LANGUAGE.contains(&name);
    let arguments = match rest {
        "" => Vec::new(),
        _ => {
            let arguments = member::parts(rest.strip_prefix('<')?.strip_suffix('>')?);
            let arguments = arguments.into_iter().map(|it| it.trim().to_owned());
            arguments.collect()
        }
    };
    is_a_name.then_some((name, arguments))
}

/// The type with what the name stands for in the place of it.
pub fn opened(code: &str, name: &str, meaning: &str) -> String {
    let variants = variants(code);
    // A function in a union would take the rest of it.
    if variants.len() > 1 && meaning.contains("=>") {
        return code.to_owned();
    }
    let variants = variants.iter().map(|it| match it == name {
        true => meaning,
        false => it.as_str(),
    });
    variants.collect::<Vec<_>>().join(" | ")
}

/// What a function of the type gives: of `(a: string) => number`.
fn result_of(function: &str) -> Option<&str> {
    let (_, close) = scan::find(function.strip_prefix('(')?, 0, b")")?;
    let after = function[close + 2..].trim_start();
    after.strip_prefix("=>").map(str::trim)
}

/// Whether a name of the type `found` fits where `expected` is: each type it may have is one of the expected ones.
pub fn fits(expected: &str, found: &str) -> bool {
    let (expected, found) = (variants(expected), variants(found));
    let is_any = |types: &[String]| types.iter().any(|it| it == "any" || it == "unknown");
    if is_any(&expected) || found.iter().any(|it| it == "any") {
        return true;
    }
    !found.is_empty()
        && found.iter().all(|one| {
            let wide = widened(one);
            expected
                .iter()
                .any(|it| it == one || Some(it.as_str()) == wide)
        })
}

/// Whether everything fits the type, or nobody knows what does: `any`, the parameter `T` of a function.
pub fn says_nothing(expected: &str) -> bool {
    let of_a_function = |it: &String| {
        let mut letters = it.chars();
        letters.next().is_some_and(char::is_uppercase)
            && letters.all(|letter| letter.is_ascii_digit())
    };
    let variants = variants(expected);
    let mut types = variants.iter();
    variants.is_empty() || types.any(|it| it == "any" || it == "unknown" || of_a_function(it))
}

/// The types of a union, each written in one way.
pub fn variants(code: &str) -> Vec<String> {
    let (mut all, mut depth, mut from) = (Vec::new(), 0_usize, 0);
    let mut at = 0;
    let bytes = code.as_bytes();
    while at < bytes.len() {
        match bytes[at] {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b'=' if bytes.get(at + 1) == Some(&b'>') => {
                // A function gives the rest of the union.
                at = bytes.len();
                continue;
            }
            b')' | b']' | b'}' | b'>' => depth = depth.saturating_sub(1),
            b'|' if depth == 0 => {
                all.push(one_way(&code[from..at]));
                from = at + 1;
            }
            _ => {}
        }
        at = scan::after(code, at);
    }
    all.push(one_way(&code[from..]));
    all.retain(|it| !it.is_empty());
    if let Some(at) = all.iter().position(|it| it == "boolean") {
        all.splice(at..=at, ["true".to_owned(), "false".to_owned()]);
    }
    all
}

/// A type without its spaces, `Array<A>` as `A[]`, a string in double quotes.
fn one_way(code: &str) -> String {
    let mut code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(rest) = code.strip_prefix("readonly ") {
        code = rest.to_owned();
    }
    let of_array = code
        .strip_prefix("Array<")
        .or(code.strip_prefix("ReadonlyArray<"));
    if let Some(item) = of_array.and_then(|rest| rest.strip_suffix('>')) {
        let is_a_union = item.contains(['|', '&', ' ']);
        code = if is_a_union {
            format!("({item})[]")
        } else {
            format!("{item}[]")
        };
    }
    let quoted = code
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''));
    if let Some(quoted) = quoted {
        code = format!("\"{quoted}\"");
    }
    code
}

/// The type of a value that is one value: `"a"` is a string, `1` a number.
fn widened(one: &str) -> Option<&'static str> {
    let number = one.strip_prefix('-').unwrap_or(one);
    match one {
        _ if one.starts_with(['"', '`']) => Some("string"),
        _ if number.starts_with(|first: char| first.is_ascii_digit()) => {
            Some(if one.ends_with('n') {
                "bigint"
            } else {
                "number"
            })
        }
        _ => None,
    }
}

/// The nearest place before `start`, then after it, where the name stands in the code: the provider is asked about it
/// there.
pub fn place_of(text: &str, name: &str, start: usize) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    let is_it = |at: usize| {
        let end = at + name.len();
        !text[..at].ends_with(|it: char| scan::is_part_of_a_name(it) || it == '.')
            && !text[end..].starts_with(scan::is_part_of_a_name)
            && !scan::is_in_words(text, at)
    };
    let before = text[..start].rmatch_indices(name).map(|(at, _)| at);
    let after = text[start..].match_indices(name).map(|(at, _)| start + at);
    // A name that is everywhere in strings is not looked for without end.
    before.take(50).find(|at| is_it(*at)).or_else(|| {
        let mut after = after.take(50);
        after.find(|at| *at > start && is_it(*at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(code: &str) -> Option<Expected> {
        let start = code.find('|').expect("a caret");
        expected(&code.replace('|', ""), start)
    }

    fn of(name: &str) -> Option<Expected> {
        Some(Expected::Type(name.into()))
    }

    /// E44: what the place says: the type that is written, the name on the other side, the call.
    #[test]
    fn e44_a_place_says_what_it_expects() {
        for (code, found) in [
            ("const a: string = |", of("string")),
            (
                "let list: Map<string, number[]> = |",
                of("Map<string, number[]>"),
            ),
            ("f(a ? b : c = |", Some(Expected::OfName(10))),
            ("user.name = |", Some(Expected::OfName(5))),
            ("if (kind === |", Some(Expected::OfName(4))),
            ("if (count <= |", Some(Expected::OfName(4))),
            ("if (|", of("boolean")),
            ("go(1, |", Some(Expected::Argument)),
            ("new Shape(|", Some(Expected::Argument)),
            ("for (|", None),
            ("[1, |", None),
            ("(|", None),
            ("a => |", None),
            ("a + |", None),
        ] {
            assert_eq!(at(code), found, "{code}");
        }
    }

    /// E44: each comparison expects the type of its other side.
    #[test]
    fn e44_a_comparison_expects_the_other_side() {
        for sign in ["==", "===", "!=", "!==", "<", ">", "<=", ">="] {
            let code = format!("if (kind {sign} |");
            assert_eq!(at(&code), Some(Expected::OfName(4)), "{code}");
        }
        assert_eq!(at("if (1 + (a) === |"), None, "the other side is no name");
    }

    /// E44: `return` expects the result of its function, over the blocks between them; what an async one promises.
    #[test]
    fn e44_a_return_expects_the_result_of_its_function() {
        for (code, found) in [
            ("function f(a: number): string {\n  return |", of("string")),
            ("f(a): string {\n  if (a) {\n    return |", of("string")),
            ("async load(): Promise<User> {\n return |", of("User")),
            ("load(): Promise<User> {\n return |", of("Promise<User>")),
            ("const f = (a: A): B => {\n return |", of("B")),
            ("function f(): A {\n  go(() => {\n    return |", None),
            ("function f() {\n  return |", None),
        ] {
            assert_eq!(at(code), found, "{code}");
        }
    }

    /// E44: the words of the provider give the type of a name and what a call of it gives.
    #[test]
    fn e44_the_words_of_the_provider_give_the_type() {
        for (words, is, gives) in [
            ("```tsx\nconst a: string\n```\nIts name", "string", None),
            ("(property) Shape.area: number", "number", None),
            ("(local var) a: string", "string", None),
            ("(parameter) go: (a: A) => B", "(a: A) => B", Some("B")),
            (
                "(method) Map<string, A>.get(key: string): A | undefined",
                "(key: string) => A | undefined",
                Some("A | undefined"),
            ),
            (
                "(alias) function f(a: A): B (+2 overloads)",
                "(a: A) => B",
                Some("B"),
            ),
            ("(): void", "() => void", Some("void")),
        ] {
            let found = said(words).unwrap_or_else(|| panic!("{words}"));
            assert_eq!(found.is, is, "{words}");
            assert_eq!(found.gives.as_deref(), gives, "{words}");
        }
        assert_eq!(said("class Shape"), None);
        assert_eq!(of_parameter("name?: string"), Some("string".into()));
        assert_eq!(of_parameter("...names: string[]"), Some("string".into()));
        assert_eq!(of_parameter("list: string[]"), Some("string[]".into()));
        assert_eq!(of_parameter("name"), None);
    }

    /// E44: a type fits when each of its variants is expected; a value fits its type.
    #[test]
    fn e44_a_type_fits_when_each_variant_is_expected() {
        for (expected, found, does) in [
            ("string", "string", true),
            ("string", "number", false),
            ("string | undefined", "string", true),
            ("string", "string | undefined", false),
            ("string", "\"a\" | 'b'", true),
            ("\"a\" | \"b\"", "'a'", true),
            ("\"a\" | \"b\"", "string", false),
            ("number", "-1", true),
            ("number", "1n", false),
            ("boolean", "true", true),
            ("false | true", "boolean", true),
            ("true", "boolean", false),
            ("Array<User>", "User[]", true),
            ("readonly (A | B)[]", "Array<A | B>", true),
            ("Map<A | B, C>", "Map<A | B, C>", true),
            ("() => A | B", "B", false),
            ("any", "User", true),
            ("User", "any", true),
            ("User", "unknown", false),
        ] {
            assert_eq!(fits(expected, found), does, "{expected} <- {found}");
        }
        for (expected, nothing) in [
            ("T", true),
            ("any", true),
            ("T1 | null", true),
            ("Tag", false),
        ] {
            assert_eq!(says_nothing(expected), nothing, "{expected}");
        }
    }

    /// E44: what a name of a type stands for is in the words of the provider; a class, an interface and a type with
    /// parameters stand for themselves.
    #[test]
    fn e44_the_words_of_the_provider_open_an_alias() {
        for (words, name, found) in [
            (
                "```ts\ntype Id = string | number\n```",
                "Id",
                Some("string | number"),
            ),
            (
                "```tsx\n(alias) type Id = User[\"id\"]\nimport Id\n```\nIts words",
                "Id",
                Some("User[\"id\"]"),
            ),
            ("type Maybe<T> = T | undefined", "Maybe", None),
            ("type MyId = string", "Id", None),
            ("class Id", "Id", None),
        ] {
            assert_eq!(meaning(words, name).as_deref(), found, "{words}");
        }
        assert_eq!(opened("Id | null", "Id", "A | B"), "A | B | null");
        assert_eq!(opened("Id", "Id", "() => A"), "() => A");
        assert_eq!(opened("Id | null", "Id", "() => A"), "Id | null");
        assert!(fits(&opened("Id", "Id", "string | number"), "\"a\""));
    }

    /// E44: after a dot the place expects what it would expect of the whole chain.
    #[test]
    fn e44_a_member_is_expected_to_be_what_its_chain_is() {
        let string = Some(Expected::Type("string".into()));
        for code in [
            "const a: string = user.|",
            "const a: string = user?.pet.|",
            "const a: string = go(1, b).list[0].na|",
            "const a: string = user\n  .|",
        ] {
            let code = code.replace("na|", "|");
            assert_eq!(at(&code), string, "{code}");
        }
        assert_eq!(at("go(user.|"), Some(Expected::Argument));
        assert_eq!(at("if (a.b.|"), Some(Expected::Type("boolean".into())));
        assert_eq!(at("user.|"), None);
        assert_eq!(at("const a: string[] = [...|"), None);
    }

    /// E44: the types that somebody declares have a name.
    #[test]
    fn e44_a_type_with_a_name() {
        let of = |one: &str| named(one).map(|(name, arguments)| (name.to_owned(), arguments));
        assert_eq!(of("User"), Some(("User".into(), Vec::new())));
        let map = ("Map".into(), vec!["A | B".into(), "C<D, E>".into()]);
        assert_eq!(of("Map<A | B, C<D, E>>"), Some(map));
        for other in [
            "string",
            "true",
            "1n",
            "\"a\"",
            "User[]",
            "{ a: A; }",
            "() => A",
            "",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    /// E44: a name is asked about where it stands in the code, the nearest before the caret first.
    #[test]
    fn e44_a_name_is_found_in_the_code() {
        let code = "const user = 1; // user\nx.user; users; go(|); const late = user;";
        let start = code.find('|').unwrap();
        let text = code.replace('|', "");
        assert_eq!(place_of(&text, "user", start), Some(6));
        assert_eq!(place_of(&text, "late", start), text.find("late"));
        assert_eq!(place_of(&text, "x", start), text.find("x."));
        assert_eq!(place_of(&text, "nobody", start), None);
        assert_eq!(place_of("go(); 'a'", "a", 3), None, "only in a string");
    }
}
