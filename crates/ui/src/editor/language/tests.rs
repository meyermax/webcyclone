//! The tests of what is shown at the caret (RS-1, NAV-2, docs/decisions/0025, 0162): on `rune::Runtime` without a
//! window, with the provider of [`sample`](super::sample) in a temporary project. The names keep the requirement of
//! `main` they carry over and add `rs1_`.

use std::sync::Arc;

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::{
    languages::{
        CompletionDetails, CompletionEdit, HoverText, Signature, SignatureHelp, SignatureParameter,
    },
    text::{Position, Range, Span, TextEdit},
};

use super::{
    sample::{Answers, SampleLanguage, item},
    view,
};
use crate::{
    editor::view::text_key,
    testing::{
        TestProject, element_text, headless, open_file, rect, settle, until_open, wait_until,
    },
    window::State,
};

mod definition;
mod documentation;
mod link;
mod parameters;
mod tools;

const FILE: &str = "src/a.ts";

/// A project with `text` in the file in front, the caret at its end, and the provider that says `answers`.
pub(in crate::editor) fn window(
    text: &str,
    answers: Answers,
) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    window_of(TestProject::new(), text, answers)
}

pub(in crate::editor) fn window_of(
    project: TestProject,
    text: &str,
    answers: Answers,
) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = project.file(FILE, text);
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let language = SampleLanguage::new(answers);
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open_file(&mut rt, FILE);
    put_caret(&mut rt, text.len());
    (project, rt, language)
}

pub(in crate::editor) fn put_caret(rt: &mut Runtime<State>, at: usize) {
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

pub(in crate::editor) fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1. / 60.);
}

pub(in crate::editor) fn typed(rt: &mut Runtime<State>, text: &str) {
    for character in text.chars() {
        press(rt, Key::Text(character.to_string()));
    }
}

/// Frames until nothing is asked any more.
pub(in crate::editor) fn answered(rt: &mut Runtime<State>) {
    settle(rt, 1);
    wait_until(rt, "the provider answered", |s| {
        !s.editor.language.is_asking() && !crate::editor::source::tidy::is_busy(&s.editor)
    });
    settle(rt, 2);
}

pub(in crate::editor) fn labels(rt: &Runtime<State>) -> Vec<String> {
    rt.state.editor.language.completion_labels()
}

pub(in crate::editor) fn text(rt: &Runtime<State>) -> String {
    rt.state.editor.front().unwrap().edit.text.clone()
}

/// What a screen reader is given of an element that must be there, with its quotes as they are.
pub(in crate::editor) fn shown(rt: &Runtime<State>, key: &str) -> String {
    let text = element_text(rt, key).unwrap_or_else(|| panic!("no {key}"));
    text.replace("\\\"", "\"")
}

pub(in crate::editor) fn caret(rt: &Runtime<State>) -> usize {
    rt.state.editor.front().unwrap().edit.focus
}

pub(in crate::editor) fn words(labels: &[&str]) -> Answers {
    Answers {
        completion: labels.iter().map(|label| item(label)).collect(),
        ..Answers::default()
    }
}

/// NAV-2: the list opens by itself while a name is typed, is refined without the provider, and closes when nothing
/// fits. The rows are shown in the window, the first one chosen.
#[test]
fn rs1_nav2_the_list_opens_while_a_name_is_typed_and_is_refined_here() {
    let (_project, mut rt, language) = window("", words(&["greet", "grow", "apply"]));
    typed(&mut rt, "g");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["greet", "grow"]);
    assert!(rt.find(view::LIST).is_some(), "the list is in the window");
    let first = shown(&rt, &view::item_key(0));
    assert!(first.contains("\"greet\""), "{first}");
    let questions = language.asked().len();
    typed(&mut rt, "ro");
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), ["grow"]);
    let asked = language.asked();
    let again = asked[questions..]
        .iter()
        .filter(|question| question.starts_with("complete"));
    assert_eq!(again.count(), 0, "{asked:?}");
    typed(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), [""; 0]);
    assert!(rt.find(view::LIST).is_none(), "the list is closed");
}

/// NAV-2: Enter inserts the chosen item with the import it adds, as one step of undo; the caret is after the item.
#[test]
fn rs1_nav2_enter_inserts_the_item_and_its_import_in_one_step() {
    let mut answers = words(&["greet", "grow"]);
    answers.details.insert(
        "greet".into(),
        CompletionDetails {
            detail: Some("Add import from \"./b\"".into()),
            documentation: Some("Says **hello**.".into()),
            additional_edits: vec![TextEdit {
                range: Range::at(Position::new(0, 0)),
                new_text: "import { greet } from \"./b\";\n".into(),
            }],
        },
    );
    let (_project, mut rt, _language) = window("run();\n", answers);
    typed(&mut rt, "gr");
    answered(&mut rt);
    let beside = shown(&rt, view::DOCUMENTATION);
    assert!(beside.contains("Add import from \"./b\""), "{beside}");
    assert!(beside.contains("Says hello."), "{beside}");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    let done = "import { greet } from \"./b\";\nrun();\ngreet";
    assert_eq!(text(&rt), done);
    assert_eq!(caret(&rt), done.len());
    assert!(rt.find(view::LIST).is_none());
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.undo();
        s.editor.touched();
    });
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "run();\ngr", "one step");
}

/// NAV-2: the details are of the text they were asked about: after another key they are asked for again, and an item
/// accepted before they come goes in without its import.
#[test]
fn rs1_nav2_the_details_of_an_older_text_do_not_go_in() {
    let mut answers = words(&["greet"]);
    answers.details.insert(
        "greet".into(),
        CompletionDetails {
            detail: Some("Add import from \"./b\"".into()),
            documentation: None,
            additional_edits: vec![TextEdit {
                range: Range::at(Position::new(0, 0)),
                new_text: "import { greet } from \"./b\";\n".into(),
            }],
        },
    );
    let (_project, mut rt, language) = window("", answers);
    typed(&mut rt, "g");
    answered(&mut rt);
    language.forget_the_questions();
    language.hold();
    typed(&mut rt, "r");
    wait_until(&mut rt, "the details are asked for again", |_| {
        language.asked() == ["resolve greet"]
    });
    // What is known of the text before stays beside the list.
    let beside = shown(&rt, view::DOCUMENTATION);
    assert!(beside.contains("Add import from"), "{beside}");
    press(&mut rt, Key::Enter);
    language.release();
    answered(&mut rt);
    assert_eq!(text(&rt), "greet");
}

/// NAV-2: the item that is chosen is asked about, each one once; a character that is no part of a name closes the list.
#[test]
fn rs1_nav2_moving_through_the_list_asks_about_the_item_that_is_chosen() {
    let (_project, mut rt, language) = window("", words(&["a1", "a2", "a3"]));
    typed(&mut rt, "a");
    answered(&mut rt);
    language.forget_the_questions();
    for (key, chosen) in [
        (Key::Down, "a2"),
        (Key::Down, "a3"),
        (Key::Down, "a1"),
        (Key::Up, "a3"),
    ] {
        press(&mut rt, key);
        answered(&mut rt);
        assert_eq!(
            rt.state.editor.language.chosen_label().as_deref(),
            Some(chosen)
        );
    }
    let asked = language.asked();
    assert_eq!(asked, ["resolve a2", "resolve a3"], "a1 is known already");
    assert_eq!(text(&rt), "a", "the arrows are the ones of the list");
    typed(&mut rt, "(");
    answered(&mut rt);
    assert!(labels(&rt).is_empty(), "the name ended");
}

/// NAV-2: Tab puts the item in the place of the whole word, Enter before what is after the caret; the arrows choose,
/// around the ends.
#[test]
fn rs1_nav2_the_arrows_choose_and_tab_replaces_the_word() {
    let (_project, mut rt, _language) = window("name", words(&["nail", "name", "nap"]));
    put_caret(&mut rt, 1);
    typed(&mut rt, "a");
    answered(&mut rt);
    assert_eq!(text(&rt), "naame");
    assert_eq!(labels(&rt), ["nail", "name", "nap"]);
    let chosen = |rt: &Runtime<State>| rt.state.editor.language.chosen_label();
    press(&mut rt, Key::Down);
    assert_eq!(chosen(&rt).as_deref(), Some("name"));
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(chosen(&rt).as_deref(), Some("nap"), "around the start");
    assert_eq!(caret(&rt), 2, "the arrows are the list's");
    press(&mut rt, Key::Tab);
    settle(&mut rt, 1);
    assert_eq!(text(&rt), "nap");
    // Without the list the keys are the field's.
    press(&mut rt, Key::Enter);
    assert_eq!(text(&rt), "nap\n");
}

/// NAV-2: the ranges of the item are what is replaced, not the word that the editor sees: here the provider replaces two
/// characters of the four after the point, and inserts instead of one.
#[test]
fn rs1_nav2_the_item_replaces_the_range_of_the_provider() {
    let mut name = item("name");
    let range = |end| Range::new(Position::new(0, 5), Position::new(0, end));
    name.edit = Some(CompletionEdit {
        new_text: "name()".into(),
        insert: range(6),
        replace: range(7),
    });
    for (key, done) in [(Key::Enter, "user.name()xme"), (Key::Tab, "user.name()me")] {
        let answers = Answers {
            completion: vec![name.clone()],
            ..Answers::default()
        };
        let (_project, mut rt, _language) = window("user.xme", answers);
        put_caret(&mut rt, 5);
        typed(&mut rt, "n");
        answered(&mut rt);
        press(&mut rt, key);
        assert_eq!(text(&rt), done);
        assert_eq!(caret(&rt), "user.name()".len());
    }
}

/// NAV-2: a trigger character of the provider opens the list with nothing typed after it; a character that is no
/// trigger does not; with the setting off nothing comes by itself.
#[test]
fn rs1_nav2_a_trigger_character_asks_and_the_setting_turns_it_off() {
    let (_project, mut rt, language) = window("user", words(&["name"]));
    typed(&mut rt, ".");
    answered(&mut rt);
    // The postfix templates come after it (E47).
    assert_eq!(labels(&rt)[..1], ["name"]);
    assert!(
        language
            .asked()
            .contains(&format!("complete {FILE} 0:5 .").to_owned()),
        "{:?}",
        language.asked()
    );
    typed(&mut rt, ";");
    answered(&mut rt);
    assert_eq!(labels(&rt), [""; 0]);

    let project = TestProject::new().settings("[editor]\ncomplete-while-typing = false\n");
    let (_project, mut rt, language) = window_of(project, "user", words(&["name"]));
    typed(&mut rt, ".n");
    answered(&mut rt);
    assert_eq!(labels(&rt), [""; 0]);
    assert_eq!(language.asked(), [""; 0]);
}

/// AR-4: the next keystroke cancels the question about the text before; the answer that comes is about the text as it
/// is now.
#[test]
fn rs1_ar4_the_next_keystroke_cancels_the_question_before() {
    let (_project, mut rt, language) = window("", words(&["greet"]));
    language.hold();
    typed(&mut rt, "g");
    wait_until(&mut rt, "the first question is asked", |_| {
        !language.asked().is_empty()
    });
    typed(&mut rt, "r");
    assert_eq!(text(&rt), "gr", "no key waits");
    wait_until(&mut rt, "the question before is cancelled", |_| {
        let cancelled = format!("cancelled complete {FILE} 0:1");
        language.asked().contains(&cancelled)
    });
    language.release();
    answered(&mut rt);
    assert_eq!(labels(&rt), ["greet"]);

    // A space asks for nothing, and nobody needs the answer about the name any more.
    press(&mut rt, Key::Escape);
    language.forget_the_questions();
    language.hold();
    typed(&mut rt, "e");
    wait_until(&mut rt, "the name is asked about", |_| {
        !language.asked().is_empty()
    });
    typed(&mut rt, " ");
    settle(&mut rt, 2);
    // At once, not by the limit of the core.
    assert!(!rt.state.editor.language.is_asking());
    wait_until(&mut rt, "the question about the name is cancelled", |_| {
        let cancelled = format!("cancelled complete {FILE} 0:3");
        language.asked().contains(&cancelled)
    });
    language.release();
    answered(&mut rt);
    assert!(rt.find(view::LIST).is_none());
}

/// NAV-2: a list that is not whole is asked for again with every letter, and the items of before stay until the answer.
#[test]
fn rs1_nav2_an_incomplete_list_is_asked_for_again() {
    let mut answers = words(&["greet", "grow"]);
    answers.incomplete = true;
    let (_project, mut rt, language) = window("", answers);
    typed(&mut rt, "g");
    answered(&mut rt);
    language.forget_the_questions();
    language.says(|answers| answers.completion.push(item("grid")));
    language.hold();
    typed(&mut rt, "r");
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), ["greet", "grow"], "no flicker");
    language.release();
    answered(&mut rt);
    assert_eq!(labels(&rt), ["greet", "grid", "grow"]);
    let asked = language.asked();
    assert!(asked.contains(&format!("complete {FILE} 0:2")), "{asked:?}");
}

/// NAV-2: Escape closes the list, a move of the caret before the word too; several carets have no list.
#[test]
fn rs1_nav2_escape_and_the_caret_close_the_list() {
    let (_project, mut rt, language) = window("let ", words(&["greet"]));
    typed(&mut rt, "g");
    answered(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.find(view::LIST).is_none());
    typed(&mut rt, "r");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["greet"]);
    put_caret(&mut rt, 2);
    assert_eq!(labels(&rt), [""; 0]);

    language.forget_the_questions();
    rt.update(|s, _| {
        let id = s.editor.front.unwrap();
        let edit = &mut s.editor.tab_mut(id).unwrap().edit;
        edit.set_caret(6);
        edit.add_caret(0);
    });
    typed(&mut rt, "e");
    answered(&mut rt);
    assert_eq!(text(&rt), "elet gre");
    assert_eq!(language.asked(), [""; 0]);
}

fn help(active: u32) -> SignatureHelp {
    let label = "add(left: number, right: number): number";
    let parameter = |part: &str| {
        let start = label.find(part).unwrap() as u32;
        SignatureParameter {
            label: Span {
                start,
                end: start + part.len() as u32,
            },
            documentation: None,
        }
    };
    SignatureHelp {
        signatures: vec![
            Signature {
                label: label.into(),
                documentation: Some("Adds.".into()),
                parameters: vec![parameter("left: number"), parameter("right: number")],
            },
            Signature {
                label: "add(): number".into(),
                documentation: None,
                parameters: Vec::new(),
            },
        ],
        active_signature: 0,
        active_parameter: Some(active),
    }
}

/// NAV-2: a trigger of signatures shows the signature of the call over the line, with the active parameter; the bracket
/// that the editor closed itself is a trigger too; it follows the caret and goes when the provider has none.
#[test]
fn rs1_nav2_the_signature_follows_the_call() {
    let answers = Answers {
        signatures: Some(help(0)),
        ..Answers::default()
    };
    let (_project, mut rt, language) = window("\n\n\nadd", answers);
    typed(&mut rt, "(");
    answered(&mut rt);
    let active = |rt: &Runtime<State>| {
        let (label, active) = rt.state.editor.language.signature()?;
        Some(label[active?].to_owned())
    };
    assert_eq!(active(&rt).as_deref(), Some("left: number"));
    let typed_first = language
        .asked()
        .iter()
        .any(|question| question.ends_with("typed ("));
    assert!(typed_first, "{:?}", language.asked());
    let card = element_text(&rt, view::SIGNATURE).expect("the signature");
    assert!(card.contains("left: number, right: number"), "{card}");
    assert!(!card.contains("add("), "{card}"); // N29: the whole of it is a setting
    assert!(card.contains("1 of 2"), "{card}");
    assert!(card.contains("Adds."), "{card}");
    // Over the line of the caret: it leaves the list its place.
    let id = rt.state.editor.front.unwrap();
    let field = rect(&rt, &text_key(id));
    let card = rect(&rt, view::SIGNATURE);
    let line = rt.state.code_font.style().line_px();
    let caret_line = field[1] + crate::editor::view::PAD_Y + 3. * line;
    assert!(card[1] + card[3] <= caret_line, "{card:?} {caret_line}");

    language.says(|answers| answers.signatures = Some(help(1)));
    typed(&mut rt, "1,");
    answered(&mut rt);
    assert_eq!(active(&rt).as_deref(), Some("right: number"));
    // Shown, it follows what is typed, also what starts nothing.
    typed(&mut rt, "2");
    answered(&mut rt);
    let moved = format!("signatures {FILE} 3:7 moved");
    assert!(language.asked().contains(&moved), "{:?}", language.asked());
    language.says(|answers| answers.signatures = None);
    put_caret(&mut rt, 0);
    answered(&mut rt);
    assert!(rt.find(view::SIGNATURE).is_none());
    let last = language.asked().pop().unwrap();
    assert_eq!(last, format!("signatures {FILE} 0:0 moved"));
}

/// NAV-2: a signature that is not there yet when the next key comes is asked for again where the caret is, and the
/// question before is cancelled.
#[test]
fn rs1_nav2_a_signature_on_its_way_is_asked_again_after_the_next_key() {
    let answers = Answers {
        signatures: Some(help(0)),
        ..Answers::default()
    };
    let (_project, mut rt, language) = window("add", answers);
    language.hold();
    typed(&mut rt, "(");
    let first = format!("signatures {FILE} 0:4 typed (");
    wait_until(&mut rt, "the signature is asked for", |_| {
        language.asked().contains(&first)
    });
    typed(&mut rt, "a");
    wait_until(&mut rt, "it is asked for again", |_| {
        let asked = language.asked();
        asked.contains(&format!("signatures {FILE} 0:5 moved"))
            && asked.contains(&format!("cancelled {first}"))
    });
    language.release();
    answered(&mut rt);
    assert!(rt.state.editor.language.signature().is_some());
}

/// NAV-2: the pointer that rests on a name shows what the provider says about it, over the name; the way to the popup
/// keeps it, leaving both closes it, and so does typing.
#[test]
fn rs1_nav2_the_hover_comes_to_a_pointer_that_rests() {
    let answers = Answers {
        hover: Some(HoverText {
            contents: "```typescript\nconst name: string\n```".into(),
            range: Some(Range::new(Position::new(2, 6), Position::new(2, 10))),
        }),
        ..Answers::default()
    };
    let (_project, mut rt, language) = window("\n\nconst name = 1;\n", answers);
    let id = rt.state.editor.front.unwrap();
    let field = rect(&rt, &text_key(id));
    let style = rt.state.code_font.style();
    let place = |column: f32| {
        (
            field[0] + crate::editor::view::PAD_X + column * rune::text::advance("0", style),
            field[1] + crate::editor::view::PAD_Y + 2.5 * style.line_px(),
        )
    };
    let (x, y) = place(7.5);
    rt.pointer_move(x, y);
    settle(&mut rt, 20);
    assert_eq!(language.asked(), [""; 0], "the pointer has not rested yet");
    settle(&mut rt, 15);
    answered(&mut rt);
    assert_eq!(language.asked(), [format!("hover {FILE} 2:7")]);
    let card = element_text(&rt, view::HOVER).expect("the hover");
    assert!(card.contains("const name: string"), "{card}");
    let card = rect(&rt, view::HOVER);
    let name = place(6.);
    assert!((card[0] - name.0).abs() < 1.5, "{card:?} {name:?}");
    let line = field[1] + crate::editor::view::PAD_Y + 2. * style.line_px();
    let is_beside = card[1] + card[3] <= line || card[1] >= line + style.line_px();
    assert!(is_beside, "{card:?} covers the name at {line}");
    // To the popup, and there for a while.
    rt.pointer_move(card[0] + 5., card[1] + card[3] / 2.);
    settle(&mut rt, 60);
    assert!(rt.find(view::HOVER).is_some());
    rt.pointer_move(card[0] + 5., field[1] + 400.);
    settle(&mut rt, 30);
    assert!(rt.find(view::HOVER).is_none(), "the pointer left");
}

/// The list is under the line of the caret, and over it where the window has no room below; it never leaves the window.
#[test]
fn rs1_nav2_the_list_is_beside_the_line_of_the_caret() {
    let text_of = "\n".repeat(200);
    let (_project, mut rt, _language) =
        window(&text_of, words(&["greet", "grow", "grid", "green"]));
    let id = rt.state.editor.front.unwrap();
    let line = rt.state.code_font.style().line_px();
    let caret_top = |rt: &Runtime<State>| {
        let field = rect(rt, &text_key(id));
        let number = rt.state.editor.front().unwrap().caret_line as f32;
        field[1] + crate::editor::view::PAD_Y + number * line
    };
    // In the middle of the window: there is room over the line and under it.
    put_caret(&mut rt, 14);
    typed(&mut rt, "g");
    answered(&mut rt);
    let list = rect(&rt, view::LIST);
    let top = caret_top(&rt);
    assert!(
        (list[1] - (top + line + view::GAP)).abs() < 2.,
        "{list:?} under {top}"
    );

    // The last line: the text scrolls to it, and there is no room below.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    put_caret(&mut rt, text_of.len() + 1);
    typed(&mut rt, "g");
    answered(&mut rt);
    settle(&mut rt, 30);
    let list = rect(&rt, view::LIST);
    let top = caret_top(&rt);
    let island = rect(&rt, "editor-body");
    assert!(
        top + line <= island[1] + island[3] + 1.,
        "the line {top} is in sight in {island:?}"
    );
    assert!(
        (list[1] + list[3] + view::GAP - top).abs() < 2.,
        "{list:?} over {top}"
    );
}
