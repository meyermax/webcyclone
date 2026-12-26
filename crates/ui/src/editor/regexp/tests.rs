//! The tests of the regular expressions (L29): the reading and the check are compared with Node.js ([`super::cases`]), the card
//! and the waves are looked at in a window without a screen.

use rune::Runtime;
use rune_kit::syntax::Syntax;
use webcyclone_view_api::SELECTED;

use super::{
    Colored, Here, around, card,
    card::{ANSWER, CARD, EXPRESSION, SAMPLE, USE_IT},
    cases::{FOUND, RIGHT, WRONG},
    decorations,
    explain::explain,
    read::{Flags, Literal, Pattern, Wrong, read},
    run::run,
};
use crate::{
    editor::{
        language::{
            sample::Answers,
            tests::{put_caret, window},
        },
        structure::Structure,
    },
    testing::{element, press_keys, settle, type_text, wait_until},
    window::State,
};

fn pattern(text: &str, flags: &str) -> Pattern {
    let flags = Flags::read(flags).expect("the flags");
    let pattern = read(text, flags).pattern;
    pattern.unwrap_or_else(|flaw| panic!("{text}: {flaw:?}"))
}

/// LG-089: an expression finds what it does in Node.js: the greedy and the lazy ways, the groups of the last turn, what
/// stands around a match, the units of UTF-16, the letters of any case, the sets of the flag `v`.
#[test]
fn l29_lg089_an_expression_finds_what_it_does_in_node() {
    let mut wrong = Vec::new();
    for (text, flags, sample, expected) in FOUND {
        let answer = run(&pattern(text, flags), sample);
        assert!(!answer.is_endless, "{text}");
        let matches = answer.matches.iter().map(|found| {
            let groups = found.0.iter().map(|group| match group {
                Some(range) => format!("{}:{}", range.start, &sample[range.clone()]),
                None => "-".to_owned(),
            });
            groups.collect::<Vec<_>>().join("|")
        });
        let found = matches.collect::<Vec<_>>().join(" / ");
        if found != *expected {
            wrong.push(format!(
                "/{text}/{flags} on {sample:?}: {found:?}, not {expected:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// LG-088: what is a mistake for Node.js is one here, and nothing else is.
#[test]
fn l29_lg088_the_mistakes_are_the_ones_of_node() {
    let reads = |(text, flags): &&(&str, &str)| {
        read(text, Flags::read(flags).expect("the flags"))
            .pattern
            .is_ok()
    };
    let not_read: Vec<_> = RIGHT.iter().filter(|case| !reads(case)).collect();
    let read: Vec<_> = WRONG.iter().filter(reads).collect();
    assert_eq!((not_read, read), (Vec::new(), Vec::new()));
}

/// LG-088: the place of a mistake, which gets the wave.
#[test]
fn l29_lg088_a_mistake_has_its_place() {
    for (text, flags, wrong, place) in [
        ("a(b", "", Wrong::OpenGroup, "("),
        ("ab)c", "", Wrong::ClosedTwice, ")"),
        ("a[b", "", Wrong::OpenSet, "["),
        ("a|*b", "", Wrong::NothingToRepeat, "*"),
        ("a{3,2}b", "", Wrong::TimesOutOfOrder, "{3,2}"),
        ("[az-b]", "", Wrong::RangeOutOfOrder, "z-b"),
        ("a\\qb", "u", Wrong::Escape, "\\q"),
        ("(?<a>b)(?<a>c)", "", Wrong::SameName, "<a>"),
        ("(?<a>b)\\k<cd>", "", Wrong::NoSuchGroup, "<cd>"),
        ("(a)\\3", "u", Wrong::NoSuchGroup, "\\3"),
        ("a\\p{Nope}b", "u", Wrong::NoSuchProperty, "\\p{Nope}"),
        ("[\\d-z]", "u", Wrong::RangeOfSets, "\\d-z"),
        ("\\p{RGI_Emoji}", "v", Wrong::Unknown, "\\p{RGI_Emoji}"),
    ] {
        let flags = Flags::read(flags).expect("the flags");
        let flaw = read(text, flags).pattern.expect_err(text);
        assert_eq!((flaw.wrong, &text[flaw.range]), (wrong, place), "{text}");
    }
    // A place is on the borders of the letters: the wave is drawn there.
    let text = "(?<a>b)\\kя";
    let flaw = read(text, Flags::default()).pattern.expect_err(text);
    assert_eq!((flaw.wrong, &text[flaw.range]), (Wrong::GroupName, "я"));
    let deep = "(".repeat(5_000) + &")".repeat(5_000);
    let flaw = read(&deep, Flags::default()).pattern.expect_err("too deep");
    assert_eq!(flaw.wrong, Wrong::TooDeep);
    for (flags, is_right) in [("", true), ("dgimsuy", true), ("v", true), ("gg", false)] {
        assert_eq!(Flags::read(flags).is_some(), is_right, "{flags}");
    }
    assert!(Flags::read("uv").is_none() && Flags::read("x").is_none());
}

/// LG-089: an expression that would hang a program is told, and it does not hang this one; a long text ends no stack.
#[test]
fn l29_lg089_an_endless_expression_is_stopped() {
    let answer = run(&pattern("^(a+)+$", ""), &("a".repeat(40) + "b"));
    assert!(answer.is_endless && answer.matches.is_empty());
    let long = "a".repeat(100_000);
    let answer = run(&pattern("(?:a|b)*", ""), &long);
    assert!(!answer.is_endless);
    assert_eq!(answer.matches[0].whole(), 0..long.len());
}

/// LG-089: the parts in words, each one before the ones in it.
#[test]
fn l29_lg089_the_parts_in_words() {
    let said = |text: &str, flags: &str| {
        let lines = explain(&pattern(text, flags)).into_iter();
        let lines = lines.map(|line| {
            let depth = "  ".repeat(line.depth);
            format!("{depth}{} = {}", &text[line.range], line.words)
        });
        lines.collect::<Vec<_>>()
    };
    assert_eq!(
        said("^(?<year>\\d{4})-0?x\\b", ""),
        [
            "^ = The start of the text",
            "(?<year>\\d{4}) = Group 1, ‘year’",
            "  \\d{4} = A digit, 4 times",
            "- = ‘-’",
            "0? = ‘0’, once or not at all",
            "x = ‘x’",
            "\\b = The border of a word",
        ]
    );
    assert_eq!(
        said("(?:http|)s*?$", "m"),
        [
            "(?:http|) = Group without a number",
            "  http = Variant 1",
            "    http = ‘http’",
            "   = Variant 2: nothing",
            "s*? = ‘s’, any number of times, as few as possible",
            "$ = The end of a line",
        ]
    );
    assert_eq!(
        said("[^a-z\\d ]+(?!(.))\\1{2,3}[]", "s"),
        [
            "[^a-z\\d ]+ = Any character but ‘a’–‘z’, a digit, a space, once or more",
            "(?!(.)) = Not followed by",
            "  (.) = Group 1",
            "    . = Any character",
            "\\1{2,3} = The same text as in Group 1, from 2 to 3 times",
            "[] = One of: nothing",
        ]
    );
    assert_eq!(
        said("(?i-s:.)\\p{L}{2,}[\\p{L}--[a-c]]", "v"),
        [
            "(?i-s:.) = Group without a number (i on, s off)",
            "  . = Any character but a line break",
            "\\p{L}{2,} = A character that is L in Unicode, 2 times or more",
            "[\\p{L}--[a-c]] = One of: a character that is L in Unicode without ‘a’–‘c’",
        ]
    );
}

/// LG-088: the kinds of the parts, wherever the tokens of Rune are cut.
#[test]
fn l29_lg088_the_parts_have_kinds() {
    let code = "x = /^(?<a>[^\\d-]|b+)\\/$/gi;";
    let start = code.find('/').unwrap();
    let colored = Colored::at(code, start).expect("a literal");
    assert_eq!(&code[colored.range.clone()], "/^(?<a>[^\\d-]|b+)\\/$/gi");
    let pieces = |from: usize, to: usize| {
        let mut pieces = Vec::new();
        colored.pieces(&(from..to), |range, kind| {
            pieces.push((code[range].to_owned(), kind));
        });
        pieces
    };
    let expected = [
        ("/", Syntax::Regex),
        ("^", Syntax::Function),
        ("(?", Syntax::Punctuation),
        ("<a>", Syntax::Property),
        ("[^", Syntax::Keyword),
        ("\\d", Syntax::Keyword),
        ("-", Syntax::Regex),
        ("]", Syntax::Keyword),
        ("|", Syntax::Punctuation),
        ("b", Syntax::Regex),
        ("+", Syntax::Function),
        (")", Syntax::Punctuation),
        ("\\/", Syntax::Regex),
        ("$", Syntax::Function),
        ("/gi", Syntax::Regex),
    ];
    let expected = expected.map(|(text, kind)| (text.to_owned(), kind));
    assert_eq!(pieces(colored.range.start, colored.range.end), expected);
    // A token of Rune may begin and end anywhere.
    let middle = start + 4;
    assert_eq!(
        pieces(middle, middle + 1),
        [("<".to_owned(), Syntax::Property)]
    );
    for (text, literal) in [
        ("/[/]/g + 1", Some("/[/]/g")),
        ("/a\\/b/", Some("/a\\/b/")),
        ("// a/", None),
        ("/a\nb/", None),
        ("/a", None),
    ] {
        let found = Literal::at(text, 0).map(|found| &text[found.range()]);
        assert_eq!(found, literal, "{text}");
    }
}

/// LG-088: the parts have their colors in the editor and in the views of plugins; what stands around the literal keeps
/// its own.
#[test]
fn l29_lg088_the_colors_in_the_code() {
    let code = "const a = /(\\d+)x/g;\nconst b = 4 / 2 / 1;\nconst c = /\\w/;\n";
    let in_the_editor = crate::editor::code::other_kinds("typescript", code);
    let of = |word: &str| {
        let at = code.find(word).unwrap();
        let found = in_the_editor.iter().find(|word| word.at.contains(&at));
        found.map(|word| (word.of_rune, word.kind))
    };
    assert_eq!(of("(\\"), Some((Syntax::Regex, Syntax::Punctuation)));
    assert_eq!(of("\\d"), Some((Syntax::Regex, Syntax::Keyword)));
    assert_eq!(of("+)"), Some((Syntax::Regex, Syntax::Function)));
    assert_eq!(of("x/g"), None, "as Rune has it");
    assert_eq!(of("4 /"), None);
    assert_eq!(of("\\w"), Some((Syntax::Regex, Syntax::Keyword)));
    let kinds = crate::editor::code::kinds_of("typescript", code);
    let number = |word: &str| {
        let at = code.find(word).unwrap();
        let found = kinds.iter().find(|(range, _)| range.contains(&at));
        found.map(|(_, number)| *number)
    };
    assert_ne!(number("\\d"), number("x/g"));
    assert_eq!(number("/(\\d"), number("x/g"));
    assert_eq!(number("const a"), number("const b"));
}

/// LG-089: the expression at the caret: a literal, or the string that `RegExp` gets.
#[test]
fn l29_lg089_the_expression_at_the_caret() {
    let at = |marked: &str| {
        let caret = marked.find('‸').expect("a caret");
        let text = marked.replace('‸', "");
        let structure = Structure::of("typescript", &text);
        around(&structure, &text, caret)
    };
    let place = |start: usize, literal: &str| Here {
        literal: literal.to_owned(),
        place: Some(start..start + literal.len()),
    };
    assert_eq!(at("a = /b‸+/g;"), Some(place(4, "/b+/g")));
    assert_eq!(at("a = ‸/b+/g;"), Some(place(4, "/b+/g")));
    assert_eq!(at("a ‸= /b+/g;"), None);
    let of_a_string = |literal: &str| {
        Some(Here {
            literal: literal.to_owned(),
            place: None,
        })
    };
    assert_eq!(
        at("new RegExp('\\\\d+‸/[/]\\n', 'gi')"),
        of_a_string("/\\d+\\/[/]\\n/gi")
    );
    assert_eq!(at("RegExp(\"‸\\u0041\")"), of_a_string("/A/"));
    assert_eq!(at("RegExp('‸')"), of_a_string("/(?:)/"));
    assert_eq!(at("text('a‸b')"), None);
}

fn titles(s: &State) -> Vec<String> {
    let pick = s.editor.language.tools.pick();
    let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.clone()));
    rows.map(Iterator::collect).unwrap_or_default()
}

fn choose(rt: &mut Runtime<State>, title: &str) {
    press_keys(rt, "alt-enter");
    wait_until(rt, "the list", |s| !titles(s).is_empty());
    settle(rt, 1);
    let all = titles(&rt.state);
    let at = all.iter().position(|row| row == title);
    for _ in 0..at.unwrap_or_else(|| panic!("{title}: {all:?}")) {
        press_keys(rt, "down");
    }
    press_keys(rt, "enter");
    wait_until(rt, "the card", |s| s.editor.parts.regexp.card.is_some());
    settle(rt, 2);
}

fn answered(rt: &mut Runtime<State>) {
    wait_until(rt, "the answer", |s| {
        let card = s.editor.parts.regexp.card.as_ref();
        card.is_some_and(|card| card.answer.is_some())
    });
    settle(rt, 2);
}

/// LG-089: ⌥⏎ on an expression, a sample that fits and one that does not, the groups, another expression that goes into the
/// code in one step; the sample is there the next time.
#[test]
fn l29_lg089_an_expression_is_tried_in_the_card() {
    let text = "const date = /(\\d+)-(\\d+)/;\n";
    let (_project, mut rt, _language) = window(text, Answers::default());
    put_caret(&mut rt, text.find("\\d").unwrap());
    choose(&mut rt, "Check RegExp");
    let says = |rt: &Runtime<State>| element(rt, ANSWER).text.unwrap_or_default();
    assert_eq!(says(&rt), "Type a sample to see whether it matches");
    type_text(&mut rt, "2026-12");
    answered(&mut rt);
    assert_eq!(says(&rt), "The whole sample matches");
    let groups = |rt: &Runtime<State>| {
        let elements = rt.elements();
        let items = elements.iter().filter(|it| it.role == "listitem");
        let labels = items.filter_map(|it| it.label.clone());
        labels
            .filter(|it| it.starts_with("Group"))
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(&rt), ["Group 1: 2026", "Group 2: 12"]);
    type_text(&mut rt, " or so");
    answered(&mut rt);
    assert_eq!(says(&rt), "Found in the sample: 1");

    let set = |rt: &mut Runtime<State>, literal: &'static str| {
        rt.click(EXPRESSION);
        settle(rt, 1);
        rt.update(|s, _| {
            let card = s.editor.parts.regexp.card.as_mut().unwrap();
            let end = card.expression.text.len();
            card.expression.set_selection(0, end);
        });
        type_text(rt, literal);
        settle(rt, 2);
    };
    set(&mut rt, "/(x/");
    assert_eq!(says(&rt), "The group has no closing bracket");
    assert!(rt.find(USE_IT).is_none(), "it is wrong");
    set(&mut rt, "/^x/g");
    answered(&mut rt);
    assert_eq!(says(&rt), "No match");
    press_keys(&mut rt, "cmd-enter");
    settle(&mut rt, 2);
    let written = |s: &State| s.editor.front().unwrap().edit.text.as_str().to_owned();
    assert_eq!(written(&rt.state), "const date = /^x/g;\n");
    assert!(rt.find(CARD).is_none());
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 2);
    assert_eq!(written(&rt.state), text);

    put_caret(&mut rt, text.find("\\d").unwrap());
    choose(&mut rt, "Check RegExp");
    let card = rt.state.editor.parts.regexp.card.as_ref().unwrap();
    assert_eq!(card.sample.text.as_str(), "2026-12 or so");
    assert!(rt.find(SAMPLE).is_some());
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(rt.find(CARD).is_none());
    assert!(rt.state.editor.front().unwrap().edit.focused);
}

/// LG-089: Explain Regular Expression has the parts in a list, and the arrows go through them.
#[test]
fn l29_lg089_the_parts_in_the_card() {
    let text = "const a = /^b+(c)$/;\n";
    let (_project, mut rt, _language) = window(text, Answers::default());
    put_caret(&mut rt, text.find("b+").unwrap());
    choose(&mut rt, "Explain Regular Expression");
    let chosen = |rt: &Runtime<State>| {
        let elements = rt.elements();
        let mut options = elements.iter().filter(|it| it.role == "option");
        let chosen = options.find(|it| it.test_id.as_deref() == Some(SELECTED));
        chosen.and_then(|it| it.label.clone())
    };
    assert_eq!(chosen(&rt).as_deref(), Some("^: The start of the text"));
    press_keys(&mut rt, "down");
    settle(&mut rt, 1);
    assert_eq!(chosen(&rt).as_deref(), Some("b+: ‘b’, once or more"));
    press_keys(&mut rt, "up");
    press_keys(&mut rt, "up");
    settle(&mut rt, 1);
    assert_eq!(chosen(&rt).as_deref(), Some("$: The end of the text"));
    assert!(rt.find(&card::part_key(4)).is_some() && rt.find(&card::part_key(5)).is_none());
    press_keys(&mut rt, "escape");
    settle(&mut rt, 1);
    assert!(rt.find(CARD).is_none());
}

/// LG-088: a wave under what is wrong, without the language server; it goes with the edits and with the mistake.
#[test]
fn l29_lg088_a_mistake_has_a_wave() {
    let text = "const a = /b[c/;\nconst d = /(e/;\n";
    let (_project, mut rt, _language) = window(text, Answers::default());
    let waves = |s: &State| {
        let tab = s.editor.front().unwrap();
        decorations(s, tab).len()
    };
    // `/b[c/;` has no second slash outside of its set: it is no expression at all.
    wait_until(&mut rt, "the wave", move |s| waves(s) == 1);
    let place = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        let (_, flaw) = &tab.parts.regexp.flaws[0];
        flaw.range.clone()
    };
    assert_eq!(
        place(&rt),
        text.find("(e").unwrap()..text.find("e/").unwrap()
    );
    // An edit behind it leaves it where it is.
    rt.update(|s, _| {
        let tab = s.editor.front_mut().unwrap();
        let end = text.len();
        let change = super::Change {
            replaced: end..end,
            inserted: 1,
            lines: 0,
        };
        super::edited(tab, &change);
    });
    assert_eq!(
        place(&rt),
        text.find("(e").unwrap()..text.find("e/").unwrap()
    );
    put_caret(&mut rt, 0);
    rt.update(|s, _| {
        crate::editor::take_focus(&mut s.editor);
    });
    settle(&mut rt, 1);
    type_text(&mut rt, "  ");
    settle(&mut rt, 1);
    assert_eq!(place(&rt).start, text.find("(e").unwrap() + 2);
    let after = text.find("e/").unwrap() + 3;
    put_caret(&mut rt, after);
    type_text(&mut rt, ")");
    wait_until(&mut rt, "no wave", move |s| waves(s) == 0);
}
