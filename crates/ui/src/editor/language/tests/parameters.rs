//! The tests of Parameter Info beyond the answer of the language (N29, NV-29, docs/decisions/0186).

use super::*;
use crate::testing::press_keys;

fn started(settings: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let answers = Answers {
        signatures: Some(help(0)),
        ..Answers::default()
    };
    window_of(TestProject::new().settings(settings), "\n\n\nadd", answers)
}

fn shown(rt: &Runtime<State>) -> String {
    element_text(rt, view::SIGNATURE).unwrap_or_default()
}

/// N29, NV-29: Alt+Down and Alt+Up go through the overloads, round, and the choice stays while the arguments are typed; the
/// signatures of another function begin with their own. Without the popup the keys are the ones of the editor.
#[test]
fn n29_nv29_the_overloads_are_gone_through() {
    let (_project, mut rt, language) = started("");
    typed(&mut rt, "(");
    answered(&mut rt);
    assert!(shown(&rt).contains("1 of 2"), "{}", shown(&rt));
    press_keys(&mut rt, "alt-down");
    settle(&mut rt, 2);
    assert!(shown(&rt).contains("2 of 2"), "{}", shown(&rt));
    assert!(shown(&rt).contains("<no parameters>"), "{}", shown(&rt));
    typed(&mut rt, "1");
    answered(&mut rt);
    assert!(shown(&rt).contains("2 of 2"), "{}", shown(&rt));
    press_keys(&mut rt, "alt-down");
    settle(&mut rt, 2);
    assert!(shown(&rt).contains("1 of 2"), "round: {}", shown(&rt));
    press_keys(&mut rt, "alt-up");
    settle(&mut rt, 2);
    assert!(shown(&rt).contains("2 of 2"), "{}", shown(&rt));
    let range = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.range();
    let (start, end) = range(&rt);
    assert_eq!(start, end, "nothing is selected");
    language.says(|answers| {
        let mut other = help(0);
        other.signatures[0].label.push_str(" | null");
        answers.signatures = Some(other);
    });
    typed(&mut rt, "2");
    answered(&mut rt);
    assert!(shown(&rt).contains("1 of 2"), "{}", shown(&rt));
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    press_keys(&mut rt, "alt-up");
    settle(&mut rt, 2);
    let (start, end) = range(&rt);
    assert!(start < end, "Extend Selection");
}

/// N29, NV-29: the setting shows the whole signature.
#[test]
fn n29_nv29_the_whole_signature_by_the_setting() {
    let (_project, mut rt, _language) = started("[editor]\nparameter-info-full = true\n");
    typed(&mut rt, "(");
    answered(&mut rt);
    let whole = "add(left: number, right: number): number";
    assert!(shown(&rt).contains(whole), "{}", shown(&rt));
}

/// N29, NV-29: with the setting off a call that is typed shows nothing by itself, the keys do.
#[test]
fn n29_nv29_the_parameters_only_when_they_are_asked_for() {
    let settings = "[editor]\nparameter-info-while-typing = false\n";
    let (_project, mut rt, language) = started(settings);
    language.forget_the_questions();
    typed(&mut rt, "(");
    answered(&mut rt);
    assert_eq!(shown(&rt), "");
    let asked = language.asked().into_iter();
    assert_eq!(asked.filter(|it| it.starts_with("signatures")).count(), 0);
    press_keys(&mut rt, "cmd-p");
    answered(&mut rt);
    assert!(shown(&rt).contains("left: number"), "{}", shown(&rt));
}

/// N29, NV-29: with a delay the parameters of a typed call wait, also when more is typed meanwhile; the keys do not wait.
#[test]
fn n29_nv29_the_parameters_wait_for_the_delay() {
    let (_project, mut rt, language) = started("[editor]\nparameter-info-delay = 5000\n");
    language.forget_the_questions();
    typed(&mut rt, "(");
    typed(&mut rt, "1");
    wait_until(&mut rt, "the language is asked", |_| {
        language.asked().iter().any(|it| it.ends_with("moved"))
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    settle(&mut rt, 3);
    assert_eq!(shown(&rt), "", "it waits");
    press_keys(&mut rt, "cmd-p");
    answered(&mut rt);
    assert!(shown(&rt).contains("left: number"), "{}", shown(&rt));
}
