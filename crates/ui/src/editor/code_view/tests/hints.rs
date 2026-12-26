//! Inlay hints in the window (N30), against a provider that the test plays.

use std::sync::Arc;

use rune::{Mods, Runtime};
use webcyclone_core::api::{
    code_insight::{InlayHint, InlayHintKind},
    languages::{Location, Target},
    text::{Position, Range},
};

use super::ran;
use crate::{
    editor::{
        clicks,
        code_view::{
            folding::view::arrow_key,
            hints::{TOGGLE, hint_key},
            menu::item_key,
        },
        language::sample::{Answers, SampleLanguage},
        tests::{open, window},
        view::{PAD_X, PAD_Y, text_key},
    },
    testing::{TestProject, click, element, rect, select, settle, type_text, wait_until},
    window::State,
};

const FILE: &str = "src/a.ts";
const TEXT: &str = "\
const shop = open(\"a.ts\", 4);
function size() {
  return shop.area(12);
}
let last
";

fn hint(line: u32, character: u32, kind: InlayHintKind, label: &str) -> InlayHint {
    InlayHint {
        position: Position::new(line, character),
        label: label.into(),
        kind,
        padding_left: false,
        padding_right: false,
    }
}

fn hints() -> Vec<InlayHint> {
    use InlayHintKind::{EnumValue, Parameter, ParameterOfExpression, Type};
    vec![
        hint(0, 10, Type, ": Shop"),
        hint(0, 18, Parameter, "path:"),
        hint(0, 26, Parameter, "mode:"),
        hint(2, 19, Parameter, "width:"),
        hint(4, 8, Type, ": any"),
        hint(2, 9, ParameterOfExpression, "of:"),
        hint(4, 4, EnumValue, "= 0"),
    ]
}

fn started(text: &str, config: &str) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new().file(FILE, text).settings(config);
    let mut rt = window(&project);
    let language = SampleLanguage::new(Answers {
        hints: hints(),
        places: vec![(
            Target::TypeDefinition,
            vec![Location {
                path: FILE.into(),
                range: Range::at(Position::new(1, 9)),
            }],
        )],
        ..Answers::default()
    });
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open(&mut rt, FILE);
    (project, rt, language)
}

/// The hints that are seen: the byte each stands before and its words.
fn shown(s: &State) -> Vec<(usize, String)> {
    let hints = &s.editor.front().unwrap().parts.code_view.hints;
    let shown = hints.shown().iter();
    shown
        .map(|hint| (hint.offset, hint.label.clone()))
        .collect()
}

fn answered(rt: &mut Runtime<State>) {
    wait_until(rt, "the hints", |s| !shown(s).is_empty());
    settle(rt, 2);
}

fn at(text: &str) -> usize {
    TEXT.find(text).unwrap()
}

fn owned(shown: &[(usize, &str)]) -> Vec<(usize, String)> {
    let shown = shown.iter();
    shown
        .map(|(at, label)| (*at, (*label).to_owned()))
        .collect()
}

/// Where a letter of the text in front is drawn, as the program counts it: its left side and the middle of its row.
fn letter(rt: &Runtime<State>, offset: usize) -> (f32, f32) {
    let tab = rt.state.editor.front().unwrap();
    let style = rt.state.code_font.style();
    let line = tab.edit.text[..offset].matches('\n').count();
    let rows = tab.rows();
    let of = rows.shown(line);
    let (part, from_left) = tab.in_its_row(of, offset, style);
    let [left, top, ..] = rect(rt, &text_key(tab.id));
    let row = (rows.of(of) + part) as f32;
    (
        left + PAD_X + from_left,
        top + PAD_Y + (row + 0.5) * style.line_px(),
    )
}

/// A press at a letter puts the caret before it: the field draws it where the program counts.
fn assert_drawn_there(rt: &mut Runtime<State>, offset: usize) {
    let (x, y) = letter(rt, offset);
    rt.pointer_down(x + 1., y);
    rt.pointer_up(x + 1., y);
    settle(rt, 2);
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, offset);
}

/// N30, NV-32: the name of a parameter stands in a room before its argument, and the letters after it are moved; the text
/// has nothing new. The types are not shown until they are wanted.
#[test]
fn n30_nv32_the_names_stand_before_the_arguments() {
    let (_project, mut rt, language) = started(TEXT, "");
    answered(&mut rt);
    let (path, mode, width) = (at("\"a.ts\""), at("4)"), at("12"));
    let expected = owned(&[(path, "path:"), (mode, "mode:"), (width, "width:")]);
    assert_eq!(shown(&rt.state), expected);
    assert!(language.asked_for_hints().len() == 1, "one question");
    assert_eq!(*rt.state.editor.front().unwrap().edit.text, *TEXT);

    let style = rt.state.code_font.style();
    let digit = rune::text::advance("0", style);
    let (bracket, _) = letter(&rt, path - 1);
    let [x, y, wide, height] = rect(&rt, &hint_key(path));
    let (after, middle) = letter(&rt, path + 1);
    assert!(x > bracket + digit, "after the bracket");
    assert!(x + wide < after - digit, "before the quote");
    assert!((y + height / 2. - middle).abs() < 1.);
    let named = element(&rt, &hint_key(path));
    assert_eq!(named.label.as_deref(), Some("path:"));
    assert_drawn_there(&mut rt, path + 2);
    assert_drawn_there(&mut rt, at(");\nfunction"));
}

/// N30, NV-33: a type stands after the name; at the end of a line it needs no room.
#[test]
fn n30_nv33_the_types_stand_after_the_names() {
    let config = "[editor]\ninlay-hints-types = true\ninlay-hints-parameters = false\n";
    let (_project, mut rt, _language) = started(TEXT, config);
    answered(&mut rt);
    let (name, end) = (at(" = open"), TEXT.len() - 1);
    assert_eq!(shown(&rt.state), owned(&[(name, ": Shop"), (end, ": any")]));
    let (x, _) = letter(&rt, end);
    let [left, ..] = rect(&rt, &hint_key(end));
    assert!(left >= x && left < x + 12., "{left} after {x}");
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.replacements().len(), 1, "one room");
    assert_drawn_there(&mut rt, at("open"));
}

/// N30, NV-32, NV-33: the names before the other arguments and the values of an enumeration have switches of their own; the
/// names before every argument need the ones before a number.
#[test]
fn n30_nv32_the_other_kinds_have_their_switches() {
    let (shop, member) = (at("shop.area"), at("last"));
    let config = "[editor]\ninlay-hints-parameters = false\ninlay-hints-values = true\n";
    let (_project, mut rt, _language) = started(TEXT, config);
    answered(&mut rt);
    assert_eq!(shown(&rt.state), owned(&[(member, "= 0")]));

    let config = "[editor]\ninlay-hints-every-parameter = true\n";
    let (_project, mut rt, _language) = started(TEXT, config);
    answered(&mut rt);
    let names = shown(&rt.state);
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names.contains(&(shop, "of:".to_owned())));

    let config = "[editor]\ninlay-hints-every-parameter = true\ninlay-hints-parameters = false\n\
                  inlay-hints-types = true\n";
    let (_project, mut rt, _language) = started(TEXT, config);
    answered(&mut rt);
    let names = shown(&rt.state);
    assert!(
        names.iter().all(|(_, label)| label.starts_with(':')),
        "{names:?}"
    );
}

/// N30, NV-35: the switch takes them away and brings them back; while they are shown by the keys only, Control and Option
/// do it.
#[test]
fn n30_nv35_they_are_shown_when_they_are_wanted() {
    let (_project, mut rt, _language) = started(TEXT, "");
    answered(&mut rt);
    ran(&mut rt, TOGGLE, Vec::new());
    wait_until(&mut rt, "no hints", |s| shown(s).is_empty());
    settle(&mut rt, 2);
    let has_rooms = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        tab.edit.has_replacements()
    };
    assert!(!has_rooms(&rt));
    ran(&mut rt, TOGGLE, Vec::new());
    answered(&mut rt);
    assert!(has_rooms(&rt));

    let config = "[editor]\ninlay-hints = \"while-held\"\n";
    let (_project, mut rt, _language) = started(TEXT, config);
    let is_there = |s: &State| {
        let hints = &s.editor.front().unwrap().parts.code_view.hints;
        hints.is_answered()
    };
    wait_until(&mut rt, "the answer", is_there);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt.state), []);
    let hold = |rt: &mut Runtime<State>, mods: Mods| {
        rt.update(|s, _| clicks::modifiers(s, mods));
        settle(rt, 2);
    };
    let both = Mods {
        ctrl: true,
        alt: true,
        ..Mods::default()
    };
    hold(&mut rt, both);
    assert_eq!(shown(&rt.state).len(), 3);
    assert!(has_rooms(&rt));
    let with_shift = Mods {
        shift: true,
        ..both
    };
    hold(&mut rt, with_shift);
    assert_eq!(shown(&rt.state), []);
    hold(&mut rt, both);
    hold(&mut rt, Mods::default());
    assert!(!has_rooms(&rt));
}

/// N30, NV-32, LG-021: the right button over a name leaves its function out, and over any hint turns its kind off.
#[test]
fn n30_lg021_the_menu_of_a_hint() {
    let (_project, mut rt, _language) = started(TEXT, "");
    answered(&mut rt);
    let press_the_right_button = |rt: &mut Runtime<State>, key: &str| {
        let [x, y, width, height] = rect(rt, key);
        let (x, y) = (x + width / 2., y + height / 2.);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt, 2);
    };
    press_the_right_button(&mut rt, &hint_key(at("4)")));
    let titles = |rt: &Runtime<State>| -> Vec<String> {
        let menu = rt.state.editor.parts.code_view.menu.as_ref().unwrap();
        menu.items().map(|item| item.title.clone()).collect()
    };
    let expected = [
        "Do Not Show Hints for `open`",
        "Parameter Names",
        "Parameter Names Before Every Argument",
        "Types",
        "Values of Enum Members",
        "Show Inlay Hints",
        "Configure Inlay Hints…",
    ];
    assert_eq!(titles(&rt), expected);
    click(&mut rt, &item_key(0));
    let width = owned(&[(at("12"), "width:")]);
    wait_until(&mut rt, "one function less", |s| shown(s) == width);

    press_the_right_button(&mut rt, &hint_key(at("12")));
    assert_eq!(titles(&rt)[0], "Do Not Show Hints for `area`");
    click(&mut rt, &item_key(1));
    wait_until(&mut rt, "no names", |s| shown(s).is_empty());
}

/// N30, NV-33: a press puts the caret where the hint is; with Cmd a type leads to its declaration.
#[test]
fn n30_nv33_a_type_leads_to_its_declaration() {
    let config = "[editor]\ninlay-hints-types = true\n";
    let (_project, mut rt, language) = started(TEXT, config);
    answered(&mut rt);
    let name = at(" = open");
    click(&mut rt, &hint_key(name));
    settle(&mut rt, 2);
    let focus = |rt: &Runtime<State>| rt.state.editor.front().unwrap().edit.focus;
    assert_eq!(focus(&rt), name);
    let went = |language: &SampleLanguage| {
        let asked = language.asked();
        asked.iter().any(|it| it.ends_with("TypeDefinition"))
    };
    assert!(!went(&language));
    let cmd = Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    };
    rt.update(|s, _| clicks::modifiers(s, cmd));
    click(&mut rt, &hint_key(name));
    let there = at("size()");
    wait_until(&mut rt, "the declaration", |s| {
        s.editor.front().unwrap().edit.focus == there
    });
    assert!(went(&language));
}

/// N30: what is typed at an argument has the name before it at once; a fold hides its hints and keeps the others, an edit
/// leaves both, and unfolding brings the hints back.
#[test]
fn n30_the_hints_go_with_the_edits_and_the_folds() {
    let (_project, mut rt, language) = started(TEXT, "");
    answered(&mut rt);
    let (path, mode, width) = (at("\"a.ts\""), at("4)"), at("12"));
    select(&mut rt, mode..mode);
    type_text(&mut rt, "1");
    settle(&mut rt, 2);
    let moved = owned(&[(path, "path:"), (mode, "mode:"), (width + 1, "width:")]);
    assert_eq!(shown(&rt.state), moved);
    let rooms_of = |s: &State| {
        let tab = s.editor.front().unwrap();
        let shown = tab.edit.replacements().iter();
        let shown = shown.map(|(hidden, shown)| (hidden.start, shown.trim_start().to_owned()));
        shown.collect::<Vec<_>>()
    };
    let rooms = |rt: &Runtime<State>| rooms_of(&rt.state);
    let expected = [(path, "\""), (mode, "1"), (width + 1, "1")];
    assert_eq!(rooms(&rt), owned(&expected));

    click(&mut rt, &arrow_key(1));
    settle(&mut rt, 2);
    let block = at("{\n") + 1;
    let folded = owned(&[(path, "\""), (mode, "1"), (block, "{...}")]);
    assert_eq!(rooms(&rt), folded);
    assert!(rt.find(&hint_key(width + 1)).is_none());
    assert!(rt.find(&hint_key(mode)).is_some());
    select(&mut rt, 0..0);
    // The language is asked again a moment after an edit: it knows the new text too.
    language.says(|answers| {
        for hint in &mut answers.hints {
            hint.position.line += 1;
        }
    });
    type_text(&mut rt, "\n");
    let folded = owned(&[(path + 1, "\""), (mode + 1, "1"), (block + 1, "{...}")]);
    // An answer to the question before this edit may come between: the next one puts it right.
    wait_until(&mut rt, "the hints a line below", |s| rooms_of(s) == folded);
    settle(&mut rt, 2);
    click(&mut rt, &arrow_key(2));
    settle(&mut rt, 2);
    assert_eq!(rooms(&rt).len(), 3);
    assert_eq!(rooms(&rt)[2], (width + 2, "1".to_owned()));
}

/// N30, E40: a line that wraps is as many rows high as the field draws it with its hints.
#[test]
fn n30_a_line_with_hints_wraps_where_the_field_breaks_it() {
    let config = "[editor]\nsoft-wrap-files = [\"*.ts\"]\n";
    let wide = (60..200).step_by(5);
    let mut with_more = 0;
    let (_project, mut rt, _language) = started(TEXT, config);
    answered(&mut rt);
    for letters in wide {
        // The arguments of the first line stay where the hints are.
        let line = format!("open(\"a.ts\", 4, {});", "x".repeat(letters));
        let end = rt
            .state
            .editor
            .front()
            .unwrap()
            .edit
            .text
            .find('\n')
            .unwrap();
        select(&mut rt, 13..end);
        rt.state.editor.front_mut().unwrap().edit.insert(&line);
        rt.state.editor.touched();
        wait_until(&mut rt, "the hints again", |s| {
            let hints = &s.editor.front().unwrap().parts.code_view.hints;
            hints.is_answered() && shown(s).len() == 3
        });
        settle(&mut rt, 2);
        let tab = rt.state.editor.front().unwrap();
        let height = rect(&rt, &text_key(tab.id))[3];
        let drawn = (height - 2. * PAD_Y) / rt.state.code_font.style().line_px();
        let counted = tab.rows().count();
        // The field of rune-kit is not lower than eight rows.
        assert!(
            (drawn - counted.max(8) as f32).abs() < 0.1,
            "{letters} letters: {drawn} drawn, {counted} counted"
        );
        let without = tab.parts.code_view.wraps.rows_without_hints(0);
        with_more += usize::from(tab.rows().height_of(0) > without);
    }
    assert!(with_more > 0, "a hint made a line longer by a row");
}
