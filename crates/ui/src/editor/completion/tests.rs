//! The tests of the completion list of stage E and of what goes into the text after a choice (docs/decisions/0181): on
//! `rune::Runtime` without a window, with the provider of `language::sample`.

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::{
    code_insight::TabStop,
    languages::{CompletionDetails, CompletionItem, Signature, SignatureHelp, SymbolKind},
    settings::Settings as _,
    text::{Position, Range, Span, TextEdit},
    values::Value,
};

use crate::{
    editor::language::{
        SHOW_DOCUMENTATION, SORT_BY_NAME,
        sample::{Answers, item},
        tests::{answered, caret, labels, press, put_caret, shown, text, typed, window, window_of},
        view,
    },
    testing::{TestProject, click, press_keys, settle, wait_until},
    window::State,
};

pub(super) fn of(label: &str, kind: SymbolKind) -> CompletionItem {
    CompletionItem {
        kind,
        ..item(label)
    }
}

pub(super) fn items(items: &[(&str, SymbolKind)]) -> Answers {
    Answers {
        completion: items.iter().map(|(label, kind)| of(label, *kind)).collect(),
        ..Answers::default()
    }
}

pub(super) fn shift(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(1. / 60.);
}

/// Types the start of a name and takes the first item of the list.
fn chosen(rt: &mut Runtime<State>, start: &str) {
    typed(rt, start);
    answered(rt);
    press(rt, Key::Enter);
    answered(rt);
}

/// The text of the document in front with `|` at the caret.
pub(super) fn with_caret(rt: &Runtime<State>) -> String {
    let mut text = text(rt);
    text.insert(caret(rt), '|');
    text
}

pub(super) fn undo(rt: &mut Runtime<State>) {
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.undo();
        s.editor.touched();
    });
    settle(rt, 2);
}

/// E20: every row has the icon of what it is; the line under the rows says the keys.
#[test]
fn e20_a_row_has_the_icon_of_its_kind_and_the_keys_are_under_the_rows() {
    let kinds = [
        ("s1", SymbolKind::Method),
        ("s2", SymbolKind::Property),
        ("s3", SymbolKind::Class),
    ];
    let (_project, mut rt, _language) = window("", items(&kinds));
    typed(&mut rt, "s");
    answered(&mut rt);
    for (row, (label, kind)) in kinds.into_iter().enumerate() {
        let key = view::kind_key(row, kind);
        let [x, _, width, _] = crate::testing::rect(&rt, &key);
        assert_eq!(width, 16., "{label}");
        let row = crate::testing::rect(&rt, &view::item_key(row));
        assert!(x < row[0] + 16., "{label}: the icon is first");
    }
    let hint = shown(&rt, view::HINT);
    assert!(hint.contains('↩') && hint.contains('⇥'), "{hint}");
}

/// E20: the button under the rows opens the options: the order of the names changes at once and stays for the next list,
/// the documentation beside goes. Escape closes the menu first, then the list.
#[test]
fn e20_the_options_change_the_list_at_once_and_are_kept() {
    let mut answers = items(&[
        ("sum", SymbolKind::Variable),
        ("size", SymbolKind::Variable),
    ]);
    answers.completion[0].sort_text = Some("1".into());
    answers.completion[1].sort_text = Some("2".into());
    for name in ["sum", "size"] {
        let details = CompletionDetails {
            detail: Some("number".into()),
            documentation: None,
            additional_edits: Vec::new(),
        };
        answers.details.insert(name.into(), details);
    }
    let (_project, mut rt, _language) = window("", answers);
    typed(&mut rt, "s");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["sum", "size"]);
    assert!(rt.find(view::DOCUMENTATION).is_some());

    click(&mut rt, view::OPTIONS);
    settle(&mut rt, 2);
    assert!(rt.find(view::OPTIONS_MENU).is_some(), "the menu is open");
    press(&mut rt, Key::Escape);
    settle(&mut rt, 1);
    assert!(rt.find(view::OPTIONS_MENU).is_none());
    assert_eq!(labels(&rt).len(), 2, "the list stays");

    let is = |rt: &Runtime<State>, setting: &str, on: bool| {
        let settings = &rt.state.project.as_ref().unwrap().settings;
        settings.get(setting.into()) == Ok(Value::Boolean(on))
    };
    for (setting, on) in [(SORT_BY_NAME, true), (SHOW_DOCUMENTATION, false)] {
        assert!(is(&rt, setting, !on), "{setting}");
        click(&mut rt, view::OPTIONS);
        settle(&mut rt, 2);
        click(&mut rt, &view::option_key(setting));
        wait_until(&mut rt, "the setting is written", |s| {
            let settings = &s.project.as_ref().unwrap().settings;
            settings.get(setting.into()) == Ok(Value::Boolean(on))
        });
        settle(&mut rt, 2);
        assert!(rt.find(view::OPTIONS_MENU).is_none(), "a choice closes it");
    }
    assert_eq!(labels(&rt), ["size", "sum"]);
    assert!(rt.find(view::DOCUMENTATION).is_none());

    press(&mut rt, Key::Escape);
    assert_eq!(labels(&rt), [""; 0]);
    typed(&mut rt, "u");
    press(&mut rt, Key::Backspace);
    typed(&mut rt, "i");
    answered(&mut rt);
    press(&mut rt, Key::Backspace);
    answered(&mut rt);
    assert_eq!(labels(&rt), ["size", "sum"], "the next list too");
}

fn takes(parameters: &[&str]) -> SignatureHelp {
    let label = format!("({})", parameters.join(", "));
    let span = |part: &&str| {
        let start = label.find(*part).unwrap() as u32;
        webcyclone_core::api::languages::SignatureParameter {
            label: webcyclone_core::api::text::Span {
                start,
                end: start + part.len() as u32,
            },
            documentation: None,
        }
    };
    SignatureHelp {
        signatures: vec![Signature {
            parameters: parameters.iter().map(span).collect(),
            label: label.clone(),
            documentation: None,
        }],
        active_signature: 0,
        active_parameter: Some(0),
    }
}

/// E20: the item that fits what is typed best is chosen, until the arrows choose another one: that one stays.
#[test]
fn e20_the_best_item_is_chosen_until_the_arrows_choose() {
    for (keys, chosen) in [
        (vec![], "console"),
        (vec![Key::Down, Key::Up], "acorn"),
        (vec![Key::Down], "console"),
    ] {
        let names = [
            ("acorn", SymbolKind::Property),
            ("console", SymbolKind::Property),
        ];
        let (_project, mut rt, _language) = window("user", items(&names));
        typed(&mut rt, ".");
        answered(&mut rt);
        for key in &keys {
            press(&mut rt, key.clone());
        }
        typed(&mut rt, "co");
        answered(&mut rt);
        assert_eq!(labels(&rt), ["console", "const", "acorn"]);
        let found = rt.state.editor.language.chosen_label();
        assert_eq!(found.as_deref(), Some(chosen), "after {keys:?}");
    }
}

/// E21: a function goes in with its parentheses, the caret inside and the parameters shown; Tab goes out of them; all of
/// it is one step of undo.
#[test]
fn e21_a_function_goes_in_with_parentheses_and_its_parameters() {
    let mut answers = items(&[("greet", SymbolKind::Function)]);
    answers.signatures = Some(takes(&["name: string"]));
    let (_project, mut rt, language) = window("run(); ", answers);
    chosen(&mut rt, "gr");
    assert_eq!(with_caret(&rt), "run(); greet(|)");
    let asked = language.asked();
    assert!(
        asked
            .iter()
            .any(|question| question.starts_with("signature")),
        "{asked:?}"
    );
    assert!(
        rt.find(view::SIGNATURE).is_some(),
        "the parameters are shown"
    );
    assert_eq!(labels(&rt), [""; 0], "the program typed it, not the person");
    typed(&mut rt, "1");
    answered(&mut rt);
    let before = language.asked().len();
    press(&mut rt, Key::Tab);
    answered(&mut rt);
    assert_eq!(with_caret(&rt), "run(); greet(1)|");
    let asked = &language.asked()[before..];
    assert!(
        asked.iter().any(|question| question.ends_with("moved")),
        "the call is left, so are its parameters: {asked:?}"
    );
    undo(&mut rt);
    undo(&mut rt);
    assert_eq!(text(&rt), "run(); gr", "one step for the choice");
}

/// E21: Tab inside of the parentheses, not before the closing one, is the field's; so is Tab when the caret went away.
#[test]
fn e21_tab_goes_out_only_from_before_the_closing_parenthesis() {
    let mut answers = items(&[("greet", SymbolKind::Function)]);
    answers.signatures = Some(takes(&["name: string"]));
    // With the setting the caret goes out of any brackets (E8).
    let off = TestProject::new().settings("[editor]\ntab-leaves-brackets = false\n");
    let (_project, mut rt, _language) = window_of(off, "", answers);
    chosen(&mut rt, "gr");
    typed(&mut rt, "12");
    press(&mut rt, Key::Left);
    press(&mut rt, Key::Tab);
    assert!(!text(&rt).ends_with("(12)"), "{}", text(&rt));
    undo(&mut rt);
    put_caret(&mut rt, 0);
    put_caret(&mut rt, "greet(12".len());
    press(&mut rt, Key::Tab);
    assert_ne!(caret(&rt), "greet(12)".len(), "the way is over");
}

/// E21: a function without parameters has the caret after its parentheses; one that is typed in already keeps it.
#[test]
fn e21_a_function_without_parameters_is_left_at_once() {
    let mut answers = items(&[("stop", SymbolKind::Method)]);
    answers.signatures = Some(takes(&[]));
    let (_project, mut rt, language) = window("", answers);
    chosen(&mut rt, "st");
    assert_eq!(with_caret(&rt), "stop()|");
    assert!(rt.find(view::SIGNATURE).is_none(), "nothing to show");

    typed(&mut rt, ";st");
    answered(&mut rt);
    language.hold();
    press(&mut rt, Key::Enter);
    typed(&mut rt, "1");
    language.release();
    answered(&mut rt);
    assert_eq!(with_caret(&rt), "stop();stop(1|)", "the person is inside");
}

/// E21: a name that is not called there goes in alone: a value, a class but after `new`, an import, a name with its
/// parentheses, an argument that is a function itself.
#[test]
fn e21_a_name_that_is_not_called_goes_in_alone() {
    let kinds = [
        ("greet", SymbolKind::Function),
        ("Shape", SymbolKind::Class),
        ("value", SymbolKind::Variable),
    ];
    let mut answers = items(&kinds);
    answers.signatures = Some(takes(&["callback: (item: T) => void"]));
    for (before, start, after, done) in [
        ("", "va", "", "value|"),
        ("", "Sh", "", "Shape|"),
        ("new ", "Sh", "", "new Shape(|)"),
        (
            "import { ",
            "gr",
            " } from \"a\"",
            "import { greet| } from \"a\"",
        ),
        ("", "gr", "(1)", "greet|(1)"),
    ] {
        let (_project, mut rt, _language) = window(&format!("{before}{after}"), answers.clone());
        put_caret(&mut rt, before.len());
        chosen(&mut rt, start);
        assert_eq!(with_caret(&rt), done);
    }
    let (_project, mut rt, _language) = window("each", answers);
    typed(&mut rt, "(");
    answered(&mut rt);
    let before = text(&rt).len();
    chosen(&mut rt, "gr");
    assert!(
        text(&rt)[..caret(&rt)].ends_with("greet"),
        "{before}: {}",
        with_caret(&rt)
    );
}

/// E21: the import that comes with the function moves the place of the caret with the text.
#[test]
fn e21_the_import_of_the_function_moves_the_caret_inside() {
    let mut answers = items(&[("greet", SymbolKind::Function)]);
    let import = "import { greet } from \"./b\";\n";
    answers.details.insert(
        "greet".into(),
        CompletionDetails {
            detail: None,
            documentation: None,
            additional_edits: vec![TextEdit {
                range: Range::at(Position::new(0, 0)),
                new_text: import.into(),
            }],
        },
    );
    answers.signatures = Some(takes(&["name: string"]));
    let (_project, mut rt, _language) = window("run();\n", answers);
    chosen(&mut rt, "gr");
    assert_eq!(with_caret(&rt), format!("{import}run();\ngreet(|)"));
    press(&mut rt, Key::Tab);
    assert_eq!(with_caret(&rt), format!("{import}run();\ngreet()|"));
    shift(&mut rt, Key::Tab);
    assert!(
        with_caret(&rt).contains("greet()"),
        "no way back into a call"
    );
}

/// What a provider says of `let a = b;`: the places of its two names.
fn declaration() -> Answers {
    let mut answers = items(&[("let a = b;", SymbolKind::Text)]);
    let stop = |number: u32, start: u32| TabStop {
        number,
        place: Span {
            start,
            end: start + 1,
        },
    };
    let stops = vec![stop(2, 4), stop(1, 8)];
    answers.stops.insert("let a = b;".into(), stops);
    answers
}

/// The contract (docs/decisions/0194), E21: Tab goes through the places that the provider names, in the order of their
/// numbers, and then after the text; Shift+Tab goes back. One step of undo takes the item out.
#[test]
fn api_e21_tab_goes_through_the_places_of_the_provider() {
    let (_project, mut rt, _language) = window("run(); ", declaration());
    chosen(&mut rt, "le");
    let selected = |rt: &Runtime<State>| {
        let edit = &rt.state.editor.front().unwrap().edit;
        let (from, to) = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
        edit.text[from..to].to_owned()
    };
    assert_eq!(text(&rt), "run(); let a = b;");
    assert_eq!(selected(&rt), "b", "the first number");
    typed(&mut rt, "12");
    press(&mut rt, Key::Tab);
    assert_eq!(selected(&rt), "a");
    shift(&mut rt, Key::Tab);
    assert_eq!(selected(&rt), "12");
    press(&mut rt, Key::Tab);
    typed(&mut rt, "sum");
    press(&mut rt, Key::Tab);
    assert_eq!(with_caret(&rt), "run(); let sum = 12;|");
    press(&mut rt, Key::Tab);
    assert_ne!(text(&rt), "run(); let sum = 12;", "the way is over");

    let (_project, mut rt, _language) = window("run(); ", declaration());
    chosen(&mut rt, "le");
    undo(&mut rt);
    assert_eq!(text(&rt), "run(); le");
}

/// The same: an item that is taken by a character goes in as its text, and so does one whose places are not known yet.
#[test]
fn api_e21_without_the_places_the_text_goes_in() {
    let (_project, mut rt, _language) = window("", declaration());
    typed(&mut rt, "le");
    press_keys(&mut rt, "ctrl-space");
    answered(&mut rt);
    typed(&mut rt, ",");
    answered(&mut rt);
    assert_eq!(with_caret(&rt), "let a = b;,|");

    let (_project, mut rt, language) = window("", declaration());
    typed(&mut rt, "l");
    answered(&mut rt);
    language.says(|answers| answers.stops.clear());
    typed(&mut rt, "e");
    press(&mut rt, Key::Escape);
    typed(&mut rt, "t");
    answered(&mut rt);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(with_caret(&rt), "let a = b;|");
}

/// E41: in a list that was asked for the characters that end a name take the chosen item and go after it; `(` goes into
/// the parentheses.
#[test]
fn e41_a_character_takes_the_chosen_item_of_a_list_that_was_asked_for() {
    let kinds = [
        ("greet", SymbolKind::Function),
        ("value", SymbolKind::Variable),
    ];
    let mut answers = items(&kinds);
    answers.signatures = Some(takes(&["name: string"]));
    for (start, character, done) in [
        ("va", ".", "value.|"),
        ("va", ",", "value,|"),
        ("va", ";", "value;|"),
        ("va", " ", "value |"),
        // The closing one is of the pairs of brackets (E8).
        ("va", "(", "value(|)"),
        ("gr", ".", "greet().|"),
        ("gr", "(", "greet(|)"),
        ("greet", ".", "greet.|"),
        ("va", "+", "va+|"),
        ("va", ")", "va)|"),
    ] {
        let (_project, mut rt, _language) = window(start, answers.clone());
        press_keys(&mut rt, "ctrl-shift-space");
        answered(&mut rt);
        assert_eq!(labels(&rt).len(), 1, "{start}");
        typed(&mut rt, character);
        answered(&mut rt);
        assert_eq!(with_caret(&rt), done, "{start} and {character}");
    }
}

/// E41: a list that opened by itself is taken by these characters only with the setting, and never when nothing was
/// typed nor chosen.
#[test]
fn e41_a_list_that_opened_by_itself_is_taken_with_the_setting() {
    let answers = items(&[("value", SymbolKind::Variable)]);
    let on = "[editor]\ncomplete-by-characters = true\n";
    for (settings, done) in [("", "va.|"), (on, "value.|")] {
        let project = TestProject::new().settings(settings);
        let (_project, mut rt, _language) = window_of(project, "", answers.clone());
        typed(&mut rt, "va");
        answered(&mut rt);
        typed(&mut rt, ".");
        assert_eq!(with_caret(&rt), done, "{settings}");
    }
    // Nothing was typed: the character is the person's own, until the arrows choose.
    let (_project, mut rt, _language) = window("a ", answers);
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    typed(&mut rt, ";");
    assert_eq!(with_caret(&rt), "a ;|");
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    press(&mut rt, Key::Down);
    typed(&mut rt, ";");
    assert_eq!(with_caret(&rt), "a ;value;|");
}

/// E43: Alt+/ puts the word that begins with the letters, the nearest before the caret first, then after it, then of the
/// other open files; Alt+Shift+/ goes back. However many there were, one undo gives the letters back.
#[test]
fn e43_the_letters_become_a_word_of_the_open_files() {
    let project = TestProject::new().file("src/b.ts", "remote\nrest\n");
    let text_of = "result rename\nre\nreturn\n";
    let (_project, mut rt, _language) = window_of(project, text_of, Answers::default());
    crate::testing::open_file(&mut rt, "src/b.ts");
    crate::testing::open_file(&mut rt, "src/a.ts");
    put_caret(&mut rt, "result rename\nre".len());
    let word = |rt: &Runtime<State>| text(rt).lines().nth(1).unwrap().to_owned();
    for expected in [
        "rename", "result", "return", "remote", "rest", "re", "rename",
    ] {
        press_keys(&mut rt, "alt-/");
        settle(&mut rt, 1);
        assert_eq!(word(&rt), expected);
        assert_eq!(caret(&rt), "result rename\n".len() + expected.len());
    }
    press_keys(&mut rt, "alt-shift-/");
    settle(&mut rt, 1);
    assert_eq!(word(&rt), "re", "before the first are the letters");
    press_keys(&mut rt, "alt-shift-/");
    press_keys(&mut rt, "alt-shift-/");
    settle(&mut rt, 1);
    assert_eq!(word(&rt), "remote");
    undo(&mut rt);
    assert_eq!(text(&rt), text_of, "one step of undo");
}

/// E43: Alt+Shift+/ begins with the words after the caret; another caret or another text begins anew.
#[test]
fn e43_a_new_place_begins_anew() {
    let (_project, mut rt, _language) = window("reach re record", Answers::default());
    put_caret(&mut rt, "reach re".len());
    press_keys(&mut rt, "alt-shift-/");
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "reach record record");
    // The same text and place, but the person edited since: the word is not taken back to the letters.
    typed(&mut rt, "s");
    press(&mut rt, Key::Backspace);
    press_keys(&mut rt, "alt-/");
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "reach record record");
    put_caret(&mut rt, "rea".len());
    press_keys(&mut rt, "alt-/");
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "reach record record", "nothing else begins so");
    typed(&mut rt, " re");
    press_keys(&mut rt, "alt-/");
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "rea reach record record", "`rea` is a word now");
}
