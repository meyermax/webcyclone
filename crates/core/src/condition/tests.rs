use super::*;

/// `"editor mode=full"`
fn keys(text: &str) -> ContextKeys {
    let mut keys = ContextKeys::new();
    for word in text.split_whitespace() {
        match word.split_once('=') {
            Some((key, value)) => keys.set(key, value),
            None => keys.add(word),
        }
    }
    keys
}

fn parsed(text: &str) -> Condition {
    Condition::parse(text).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

#[test]
fn ui1_a_condition_is_evaluated_over_the_context_keys() {
    for (condition, context, holds) in [
        ("editor", "editor", true),
        ("editor", "", false),
        ("editor", "editor-2", false),
        ("mode", "mode=full", true),
        ("mode == full", "mode=full", true),
        ("mode == full", "mode=other", false),
        ("mode == full", "mode", false),
        ("mode == full", "", false),
        ("mode != full", "mode=other", true),
        ("mode != full", "mode=full", false),
        ("mode != full", "mode", true),
        ("mode != full", "", true),
        ("!editor", "", true),
        ("!editor", "editor", false),
        ("!!editor", "editor", true),
        ("a && b", "a b", true),
        ("a && b", "a", false),
        ("a || b", "b", true),
        ("a || b", "", false),
        ("a || b && c", "a", true),
        ("a || b && c", "b", false),
        ("(a || b) && c", "a", false),
        ("(a || b) && c", "b c", true),
        ("!(a && b)", "a", true),
        ("!(a && b)", "a b", false),
        ("a && !b && c", "a c", true),
        ("a && !b && c", "a b c", false),
        (
            "window == project-tree.project",
            "window=project-tree.project",
            true,
        ),
        (" a\t&&\nb ", "a b", true),
        ("a&&b||!c", "c", false),
    ] {
        assert_eq!(
            parsed(condition).holds(&keys(context)),
            holds,
            "`{condition}` with `{context}`"
        );
    }
}

/// Elements inside each other may set the same key.
#[test]
fn ui1_a_key_with_several_values_has_each_of_them() {
    let context = keys("panel=left panel=right");
    for condition in ["panel", "panel == left", "panel == right"] {
        assert!(parsed(condition).holds(&context), "{condition}");
    }
    for condition in ["panel != left", "panel == bottom", "!panel"] {
        assert!(!parsed(condition).holds(&context), "{condition}");
    }
}

#[test]
fn ag6_a_syntax_error_says_where_and_what_was_expected() {
    for (condition, column, message, expected, fix) in [
        (
            "",
            1,
            "the condition ends too early",
            "a key, `!` or `(`",
            "correct",
        ),
        (
            "  ",
            3,
            "the condition ends too early",
            "a key, `!` or `(`",
            "correct",
        ),
        (
            "a &&",
            5,
            "the condition ends too early",
            "a key, `!` or `(`",
            "correct",
        ),
        (
            "a & b",
            3,
            "unexpected `&`",
            "`&&`, `||` or the end",
            "write `&&`",
        ),
        (
            "a | b",
            3,
            "unexpected `|`",
            "`&&`, `||` or the end",
            "write `||`",
        ),
        (
            "a = b",
            3,
            "unexpected `=`",
            "`&&`, `||` or the end",
            "write `key == value`",
        ),
        (
            "a b",
            3,
            "unexpected `b`",
            "`&&`, `||` or the end",
            "correct",
        ),
        (
            "a == ",
            6,
            "the condition ends too early",
            "a value",
            "correct",
        ),
        ("a == (b)", 6, "unexpected `(`", "a value", "correct"),
        (
            "a == b == c",
            8,
            "unexpected `==`",
            "`&&`, `||` or the end",
            "write",
        ),
        ("== a", 1, "unexpected `==`", "a key, `!` or `(`", "write"),
        ("!= a", 1, "unexpected `!=`", "a key, `!` or `(`", "correct"),
        (
            "(a",
            3,
            "the condition ends too early",
            "`&&`, `||` or `)`",
            "correct",
        ),
        (
            "a)",
            2,
            "unexpected `)`",
            "`&&`, `||` or the end",
            "correct",
        ),
        (
            "(a) == b",
            1,
            "the left side",
            "`key == value`",
            "parentheses",
        ),
        (
            "x && !a == b",
            6,
            "the left side",
            "`key == value`",
            "parentheses",
        ),
        (
            "a == \"b\"",
            6,
            "unexpected `\"`",
            "a value",
            "without quotes",
        ),
        ("a && é", 6, "unexpected `é`", "a key, `!` or `(`", "ASCII"),
        ("é", 1, "unexpected `é`", "a key, `!` or `(`", "ASCII"),
        (
            "a > b",
            3,
            "unexpected `>`",
            "`&&`, `||` or the end",
            "correct",
        ),
    ] {
        let error = Condition::parse(condition).expect_err(condition);
        assert_eq!(error.column, column, "`{condition}`: {error:?}");
        assert!(
            error.message.starts_with(message),
            "`{condition}`: {error:?}"
        );
        assert!(
            error.expected.starts_with(expected),
            "`{condition}`: {error:?}"
        );
        assert!(error.fix.contains(fix), "`{condition}`: {error:?}");
    }

    let error = Condition::parse("a &&")
        .unwrap_err()
        .at("command a.b, condition");
    assert_eq!(error.code, "conditions.syntax");
    assert_eq!(error.place, "command a.b, condition, column 5");
}

/// The column counts characters, the text is not ASCII only.
#[test]
fn ag6_the_column_counts_characters() {
    let error = Condition::parse("a\u{3000}&&\u{3000}é").unwrap_err();
    assert_eq!(error.column, 6);
}

/// REL-1: a condition of a plugin cannot exhaust the stack.
#[test]
fn rel1_a_condition_is_limited_in_length_and_depth() {
    let deep = |depth: usize| format!("{}a{}", "(".repeat(depth), ")".repeat(depth));
    parsed(&deep(Condition::MAX_DEPTH));
    let error = Condition::parse(&deep(Condition::MAX_DEPTH + 1)).unwrap_err();
    assert_eq!(error.column, Condition::MAX_DEPTH + 1);
    assert_eq!(error.message, "the condition is nested too deep");
    let error = Condition::parse(&format!("{}a", "!".repeat(40))).unwrap_err();
    assert_eq!(error.message, "the condition is nested too deep");
    // Parentheses next to each other are not nested.
    parsed(&["(a)"; Condition::MAX_DEPTH + 1].join(" && "));

    parsed(&"a".repeat(Condition::MAX_LENGTH));
    for long in [
        "a".repeat(Condition::MAX_LENGTH + 1),
        "(".repeat(1_000_000),
        "é".repeat(Condition::MAX_LENGTH),
    ] {
        let error = Condition::parse(&long).unwrap_err();
        assert_eq!(error.expected, "at most 1000 bytes");
    }
}

#[test]
fn ui1_a_condition_is_printed_as_a_text_with_the_same_meaning() {
    for (text, printed) in [
        ("a", "a"),
        ("a==b", "a == b"),
        ("a!=b", "a != b"),
        ("!(a == b)", "a != b"),
        ("!!a", "!(!a)"),
        ("!( a&&b )", "!(a && b)"),
        ("a&&b||c", "(a && b) || c"),
        ("a&&(b||c)", "a && (b || c)"),
    ] {
        let condition = parsed(text);
        assert_eq!(condition.to_string(), printed, "{text}");
        assert_eq!(parsed(printed), condition, "{printed}");
    }
}

#[test]
fn ui1_conditions_that_can_hold_are_told_from_contradictions() {
    for (condition, possible) in [
        ("a", true),
        ("!a", true),
        ("a && !a", false),
        ("a && b", true),
        ("a || !a", true),
        ("(a || b) && !a && !b", false),
        ("a == x && a == y", false),
        ("a == x && a != y", true),
        ("a == x && !a", false),
        ("a != x && !a", true),
        ("a != x && a", true),
        ("(a == x || a == y) && a != x && a != y", false),
        ("(a == x || a == y) && a != x", true),
        ("!(a || b) && (c || a)", true),
        ("!(a && b) && a && b", false),
    ] {
        assert_eq!(can_hold(&parsed(condition)), possible, "{condition}");
    }
    assert!(can_hold(&Condition::All(Vec::new())));
    assert!(!can_hold(&Condition::Any(Vec::new())));
}

/// REL-1: the search gives up instead of trying 3^40 combinations.
#[test]
fn rel1_a_condition_that_is_hard_to_check_is_taken_as_possible() {
    let pairs = (0..40).map(|n| format!("(k{n} || !k{n})"));
    let hard = format!("{} && z && !z", pairs.collect::<Vec<_>>().join("&&"));
    assert!(hard.len() <= Condition::MAX_LENGTH);
    assert!(can_hold(&parsed(&hard)));
}

#[test]
fn ui1_the_condition_of_several_is_that_all_hold() {
    assert_eq!(Condition::all([None, None]), None);
    assert_eq!(Condition::all([None, Some(parsed("a"))]), Some(parsed("a")));
    let both = Condition::all([Some(parsed("a || b")), Some(parsed("c"))]);
    assert_eq!(both, Some(parsed("(a || b) && c")));
}
