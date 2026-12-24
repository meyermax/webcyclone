//! The parentheses after a function chosen in the completion list (E21, docs/decisions/0181): WebStorm writes `()` after
//! a function and puts the caret inside. Where a function is only named — an import, a type, a tag, a key of an object,
//! an argument that is a function itself — it writes the name alone.

use std::ops::Range;

use super::scan;

/// The template of a call; the name goes before it.
pub const PARENTHESES: &str = "($ARGUMENTS$)$END$";

/// What the chosen item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callee {
    /// A function or a method.
    Function,
    /// A class: it is called after `new`.
    Class,
}

/// Whether the languages of the document call functions as TypeScript does.
pub fn has_calls(language: &str) -> bool {
    matches!(
        language,
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact"
    )
}

/// Whether `new_text`, which goes in the place of `range`, is called there.
pub fn is_called(text: &str, range: &Range<usize>, new_text: &str, callee: Callee) -> bool {
    let name = new_text.trim_start_matches(['?', '.']);
    if name.is_empty() || !name.chars().all(scan::is_part_of_a_name) {
        return false; // the provider wrote more than the name
    }
    // What follows: the parentheses are there, or a template, type arguments, the colon of a key.
    if text[range.end..].starts_with(['(', '`', '<', ':']) {
        return false;
    }
    let before = &text[..range.start];
    let trimmed = before.trim_end();
    let word = &trimmed[scan::name_start(trimmed, trimmed.len())..];
    if callee == Callee::Class {
        return word == "new" && trimmed.len() < before.len();
    }
    let is_apart = trimmed.len() < before.len();
    if is_apart
        && matches!(
            word,
            "typeof" | "function" | "class" | "extends" | "import" | "async"
        )
    {
        return false;
    }
    // A tag of JSX: `<Name`, `</Name`.
    if before.ends_with('<') || before.ends_with("</") {
        return false;
    }
    match scan::opened(text, range.start) {
        // A key of an object, a name between the braces of an import.
        Some((b'{', open)) if !scan::is_a_block(text, open) => !trimmed.ends_with(['{', ',']),
        _ => true,
    }
}

/// Whether a parameter, as the signature writes it, takes a function: `callback: (item: T) => void`. One is given to it
/// by its name.
pub fn takes_a_function(parameter: &str) -> bool {
    let kind = parameter.split_once(':').map_or("", |(_, kind)| kind);
    let kind = kind.trim_start().trim_start_matches('(');
    // The arrow is of the parameter itself, not of a function inside of an object or of type arguments.
    !kind.starts_with('{') && parameter.contains("=>") && !kind.contains("<(")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn called(code: &str, callee: Callee) -> bool {
        let start = code.find('|').expect("a caret");
        is_called(&code.replace('|', ""), &(start..start), "greet", callee)
    }

    /// E21: a function is called where an expression is, and only named where a name is.
    #[test]
    fn e21_a_function_is_called_only_where_it_is_an_expression() {
        for code in [
            "|",
            "const a = |;",
            "user.|",
            "f(|)",
            "f(a, |)",
            "if (a) { | }",
            "return { a: | }",
            "const f = () => |",
            "[1, |]",
            "a ? | : b",
        ] {
            assert!(called(code, Callee::Function), "{code}");
        }
        for code in [
            "|()",
            "|`a`",
            "|<string>()",
            "{ |: 1 }",
            "import { | } from './a'",
            "import { a, | } from './a'",
            "export { | }",
            "const { | } = a",
            "f({ a, | })",
            "type A = typeof |",
            "function |",
            "<|",
            "</|",
        ] {
            assert!(!called(code, Callee::Function), "{code}");
        }
    }

    /// E21: a class is called after `new` only.
    #[test]
    fn e21_a_class_is_called_after_new() {
        assert!(called("a = new |", Callee::Class));
        assert!(!called("a = |", Callee::Class));
        assert!(!called("renew|", Callee::Class));
        assert!(!called("class A extends |", Callee::Class));
    }

    /// E21: a text of the provider that is more than a name goes in as it is.
    #[test]
    fn e21_more_than_a_name_goes_in_as_it_is() {
        let is_called = |new_text| super::is_called("a.", &(2..2), new_text, Callee::Function);
        assert!(is_called("?.greet"));
        assert!(!is_called("greet()"));
        assert!(!is_called("[\"a b\"]"));
        assert!(!is_called(""));
    }

    /// E21: a parameter that takes a function is given its name.
    #[test]
    fn e21_a_parameter_that_takes_a_function_is_known_by_its_type() {
        assert!(takes_a_function("callback: (item: T) => void"));
        assert!(takes_a_function(
            "done?: ((error: Error) => void) | undefined"
        ));
        assert!(!takes_a_function("name: string"));
        assert!(!takes_a_function("options: { done: () => void }"));
        assert!(!takes_a_function("all: Array<() => void>"));
    }
}
