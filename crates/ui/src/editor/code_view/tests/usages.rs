//! The usages of the name at the caret in the window (E16).

use std::{ops::Range, sync::Arc};

use rune::{Color, Runtime};
use webcyclone_core::api::{
    code_insight::{Highlight, HighlightKind},
    text::{Position, Range as Places},
};

use super::ran;
use crate::{
    editor::{
        code_view::usages::{HIGHLIGHT, NEXT, PREVIOUS, READ, WRITTEN, highlights},
        language::sample::{Answers, SampleLanguage},
        tests::{front_text, open, window},
    },
    seen::Seen,
    testing::{TestProject, press_keys, select, settle, type_text, wait_until},
    window::State,
};

const TEXT: &str = "\
let name = 1;
name += name;
other(name);
function f() {
  return other;
}
";

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", TEXT).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    (project, rt)
}

/// The places on a ground of their own in the text, all of them in sight, and how many grounds there are.
fn shown(rt: &Runtime<State>) -> (Vec<Range<usize>>, usize) {
    let tab = rt.state.editor.front().unwrap();
    let whole = 0..tab.snapshot.len();
    let highlights = highlights(tab, &rt.state.look, std::slice::from_ref(&whole));
    let mut grounds: Vec<_> = highlights
        .iter()
        .map(|highlight| format!("{:?}", highlight.bg))
        .collect();
    grounds.sort();
    grounds.dedup();
    let places = highlights
        .iter()
        .map(|highlight| highlight.start as usize..highlight.end as usize);
    (places.collect(), grounds.len())
}

fn put_caret(rt: &mut Runtime<State>, place: &str) {
    let at = front_text(rt).find(place).unwrap();
    select(rt, at..at);
}

/// Waits until the places are the ones of `word`, all of them but `without`.
fn wait_for(rt: &mut Runtime<State>, word: &str, without: Option<usize>) {
    let expected: Vec<_> = front_text(rt)
        .match_indices(word)
        .map(|(at, _)| at..at + word.len())
        .filter(|range| Some(range.start) != without)
        .collect();
    wait_until(rt, &format!("the usages of {word}"), move |s| {
        let tab = s.editor.front().unwrap();
        let usages = tab.parts.code_view.usages.shown(tab.version);
        usages.iter().map(|usage| &usage.range).eq(&expected)
    });
    settle(rt, 1);
}

/// E16, ED-97: the usages of the name at the caret have a ground, the ones that write it another one; they go with the
/// caret, and an edit takes them away until they are found again.
#[test]
fn e16_ed97_the_usages_of_the_name_at_the_caret() {
    let (_project, mut rt) = started("");
    put_caret(&mut rt, "name +=");
    wait_for(&mut rt, "name", None);
    assert_eq!(shown(&rt), (shown(&rt).0, 2), "read and written");
    assert_eq!(shown(&rt).0.len(), 4);
    let look = rt.state.look.clone();
    let tab = rt.state.editor.front().unwrap();
    let all = 0..TEXT.len();
    for place in highlights(tab, &look, std::slice::from_ref(&all)) {
        let after = &TEXT[place.end as usize..];
        let grounds = match after.starts_with(" =") || after.starts_with(" +=") {
            true => WRITTEN,
            false => READ,
        };
        let expected = Color::srgb(grounds[usize::from(!look.dark)]);
        assert_eq!(place.bg, expected, "before {after:?}");
    }
    put_caret(&mut rt, "other(");
    wait_for(&mut rt, "other", None);
    assert_eq!(shown(&rt).1, 1, "only read");
    put_caret(&mut rt, "= 1");
    wait_for(&mut rt, "nothing", None);
    put_caret(&mut rt, "name = 1");
    wait_for(&mut rt, "name", None);
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    wait_for(&mut rt, "xname", None);
}

/// What a provider says about the first `name` of [`TEXT`]: `name(` is another one.
fn of_the_first_name() -> Vec<Highlight> {
    let place = |line: u32, start: u32, kind| Highlight {
        range: Places::new(Position::new(line, start), Position::new(line, start + 4)),
        kind,
    };
    vec![
        place(1, 8, HighlightKind::Read),
        place(0, 4, HighlightKind::Write),
    ]
}

/// The project gets a provider of its language.
fn provider(rt: &Runtime<State>, highlights: Vec<Highlight>) -> Arc<SampleLanguage> {
    let language = SampleLanguage::new(Answers {
        highlights,
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    language
}

/// Waits until the provider is asked about the name at a place.
fn wait_for_a_question(rt: &mut Runtime<State>, language: &Arc<SampleLanguage>, place: &str) {
    let (language, place) = (language.clone(), place.to_owned());
    wait_until(rt, &format!("a question about {place}"), move |_| {
        let asked = language.asked_for_highlights();
        asked.iter().any(|asked| asked.ends_with(&place))
    });
}

/// The contract (docs/decisions/0194), E16: the usages of the text are shown at once, and what the provider of the language
/// says takes their place. It is asked once for a name, and not about the names a caret runs over.
#[test]
fn api_e16_the_provider_says_which_names_are_the_same() {
    let (_project, mut rt) = started("");
    let language = provider(&rt, of_the_first_name());
    language.hold();
    put_caret(&mut rt, "name = 1");
    wait_for(&mut rt, "name", None);
    assert_eq!(shown(&rt).0.len(), 4, "the ones of the text");
    wait_for_a_question(&mut rt, &language, "0:4");
    language.release();
    let first = TEXT.find("name").unwrap();
    let second = TEXT.find("name;").unwrap();
    let expected = [first..first + 4, second..second + 4];
    wait_until(&mut rt, "what the provider says", move |s| {
        let tab = s.editor.front().unwrap();
        let usages = tab.parts.code_view.usages.shown(tab.version);
        let written: Vec<_> = usages.iter().map(|usage| usage.is_written).collect();
        usages.iter().map(|usage| &usage.range).eq(&expected) && written == [true, false]
    });
    // Through the name and to its other use: nothing is asked again.
    select(&mut rt, first + 2..first + 2);
    settle(&mut rt, 20);
    select(&mut rt, second..second);
    settle(&mut rt, 20);
    assert_eq!(shown(&rt).0.len(), 2);
    let asked = language.asked_for_highlights();
    let about = |place: &str| asked.iter().filter(|asked| asked.ends_with(place)).count();
    assert_eq!([about("0:4"), about("0:6"), about("1:8")], [1, 0, 0]);
}

/// The same: a provider that says nothing leaves the usages of the text, and one is not asked without the setting.
#[test]
fn api_e16_a_silent_provider_leaves_the_usages_of_the_text() {
    let (_project, mut rt) = started("");
    let language = provider(&rt, Vec::new());
    put_caret(&mut rt, "name = 1");
    wait_for_a_question(&mut rt, &language, "0:4");
    settle(&mut rt, 20);
    wait_for(&mut rt, "name", None);
    // It says something about another place than the one of the caret.
    language.says(|answers| answers.highlights = of_the_first_name());
    put_caret(&mut rt, "other;");
    wait_for_a_question(&mut rt, &language, "4:9");
    settle(&mut rt, 20);
    wait_for(&mut rt, "other", None);

    let (_project, mut rt) = started("[editor]\nhighlight-usages = false\n");
    let language = provider(&rt, Vec::new());
    put_caret(&mut rt, "name = 1");
    settle(&mut rt, 60);
    assert!(language.asked_for_highlights().is_empty());
}

/// E16, ED-98: the other places of a selected text have a ground; the selected one has the one of the selection.
#[test]
fn e16_ed98_the_places_of_the_selected_text() {
    let (_project, mut rt) = started("");
    let at = TEXT.find("ame").unwrap();
    select(&mut rt, at..at + 3);
    wait_for(&mut rt, "ame", Some(at));
    assert_eq!(shown(&rt).0.len(), 3);
}

/// E16: each of the two has a setting.
#[test]
fn e16_the_settings_turn_the_usages_off() {
    let settings = "[editor]\nhighlight-usages = false\nhighlight-selected-text = false\n";
    let (_project, mut rt) = started(settings);
    for range in [4..4, 4..8] {
        select(&mut rt, range);
        settle(&mut rt, 20);
        assert_eq!(shown(&rt).0, [0..0; 0]);
    }
}

/// E16, NV-12: the keys go to the next usage and to the previous one, round.
#[test]
fn e16_nv12_the_keys_go_from_usage_to_usage() {
    let (_project, mut rt) = started("");
    let places: Vec<_> = TEXT.match_indices("name").map(|(at, _)| at).collect();
    put_caret(&mut rt, "ame = 1");
    let caret = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.focus;
    for expected in [places[1], places[2], places[3], places[0]] {
        press_keys(&mut rt, "ctrl-alt-down");
        assert_eq!(caret(&rt), expected);
    }
    press_keys(&mut rt, "ctrl-alt-up");
    assert_eq!(caret(&rt), places[3], "round the start");
    ran(&mut rt, PREVIOUS, Vec::new());
    assert_eq!(caret(&rt), places[2]);
    ran(&mut rt, NEXT, Vec::new());
    assert_eq!(caret(&rt), places[3]);
}

/// E16, NV-12: Highlight Usages in File keeps the usages while the caret goes on and the text is edited, until Escape or
/// the command once more.
#[test]
fn e16_nv12_the_usages_stay_until_escape() {
    let (_project, mut rt) = started("");
    put_caret(&mut rt, "name");
    press_keys(&mut rt, "cmd-shift-f7");
    put_caret(&mut rt, "return");
    settle(&mut rt, 20);
    assert_eq!(shown(&rt).0.len(), 4);
    select(&mut rt, 0..0);
    press_keys(&mut rt, "enter");
    settle(&mut rt, 2);
    let moved: Vec<_> = front_text(&rt)
        .match_indices("name")
        .map(|(at, _)| at..at + 4)
        .collect();
    assert_eq!(shown(&rt).0, moved);
    // From elsewhere the keys go through the kept ones.
    press_keys(&mut rt, "ctrl-alt-down");
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, moved[0].start);
    put_caret(&mut rt, "return");
    press_keys(&mut rt, "escape");
    wait_for(&mut rt, "return", None);
    put_caret(&mut rt, "name");
    ran(&mut rt, HIGHLIGHT, Vec::new());
    ran(&mut rt, HIGHLIGHT, Vec::new());
    assert!(!rt.state.editor.front_usages().are_kept());
}

/// E16, SEC-1: an agent that reads the window is not told the places of a name in a text, as it is not told the text.
#[test]
fn e16_sec1_the_usages_are_not_among_the_elements_an_agent_reads() {
    let (_project, mut rt) = started("");
    put_caret(&mut rt, "name");
    wait_for(&mut rt, "name", None);
    let elements = rt.elements();
    let marks = elements.iter().filter(|element| element.role == "mark");
    assert_eq!(marks.count(), 4, "for a reader of the screen");
    let seen = Seen::of(&elements, true);
    assert!(
        seen.elements
            .iter()
            .any(|element| element.role == "textbox")
    );
    assert!(seen.elements.iter().all(|element| element.role != "mark"));
}
