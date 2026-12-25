//! The tests of Quick Definition (N4, NV-21, NV-22, docs/decisions/0186).

use webcyclone_core::api::languages::{Location, Target};

use super::{
    tools::{finds, place, point_after, press_at},
    *,
};
use crate::{
    editor::code_view::{
        definition::{
            Definition, EDIT_SOURCE, IN_FIND, NEXT, PLACES, POPUP, PREVIOUS, QUICK_TYPE_DEFINITION,
        },
        menu::{MENU, item_key},
    },
    testing::{click, press_keys},
};

mod of_row;

const TEXT: &str = "\n\nrun(name);\n";

/// A file whose fortieth line declares the function `run` in five lines.
fn declaring() -> String {
    let before = "// before\n".repeat(39);
    let after = "// after\n".repeat(60);
    format!("{before}export function run(\n  name: string,\n) {{\n  return name;\n}}\n{after}")
}

fn started() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file("src/b.ts", &declaring())
        .file("src/c.ts", "class C {\n  run() {}\n}\n");
    let (project, mut rt, language) = window_of(project, TEXT, Answers::default());
    finds(&language, Target::Declaration, vec![declared()]);
    finds(&language, Target::Implementation, Vec::new());
    put_caret(&mut rt, TEXT.find("un(").unwrap());
    language.forget_the_questions();
    (project, rt, language)
}

fn declared() -> Location {
    place("src/b.ts", (39, 16), (39, 19))
}

fn implemented() -> Location {
    place("src/c.ts", (1, 2), (1, 5))
}

fn popup(rt: &Runtime<State>) -> Option<&Definition> {
    rt.state.editor.parts.code_view.definition.as_ref()
}

/// Opens the popup and waits for the code of its place.
fn opened(rt: &mut Runtime<State>, keys: &str) {
    press_keys(rt, keys);
    answered(rt);
    shows(rt, "src/b.ts");
}

fn shows(rt: &mut Runtime<State>, path: &str) {
    wait_until(rt, &format!("the code of {path}"), |s| {
        let open = s.editor.parts.code_view.definition.as_ref();
        let place = open.and_then(|open| open.preview().place());
        place.is_some_and(|(shown, _)| shown == path)
    });
    settle(rt, 4);
}

/// N4, NV-21: the keys show the code of the declaration at the name, from its first line, in a popup as high as it is; the
/// document stays in front and Escape closes the popup.
#[test]
fn n4_nv21_the_code_of_the_declaration_is_shown_at_the_name() {
    let (_project, mut rt, _language) = started();
    for keys in ["alt-space", "cmd-y"] {
        opened(&mut rt, keys);
        assert_eq!(rt.state.editor.front().unwrap().name, FILE);
        let open = popup(&rt).unwrap();
        assert_eq!(open.preview().marked(), ["run"]);
        let (scroll, text) = (open.preview().scroll_key(), open.preview().text_key());
        let line = rt.state.code_font.style().line_px();
        let [_, top, _, height] = rect(&rt, &scroll);
        let first = rect(&rt, &text)[1] + crate::editor::view::PAD_Y + 39. * line;
        assert!(
            (first - top).abs() < 2.,
            "the line is at {first}, the top at {top}"
        );
        assert!(height >= 5. * line && height < 8. * line, "{height}");
        let card = rect(&rt, POPUP);
        let field = rect(&rt, &text_key(rt.state.editor.front.unwrap()));
        let name = field[1] + crate::editor::view::PAD_Y + 3. * line;
        assert!(
            (card[1] - name - view::GAP).abs() < 2.,
            "{card:?} under {name}"
        );
        assert!(rt.presented(PLACES).is_none(), "one place has no arrows");
        press_keys(&mut rt, "escape");
        settle(&mut rt, 2);
        assert!(popup(&rt).is_none());
    }
    assert_eq!(text(&rt), TEXT, "the keys type nothing");
}

/// N4, NV-21: what implements the name comes after the declaration; Left and Right and the arrows go through the places,
/// round, and the list goes to one of them. A place on the line of the declaration is there once.
#[test]
fn n4_nv21_more_places_are_gone_through() {
    let (_project, mut rt, language) = started();
    let again = place("src/b.ts", (39, 0), (43, 1));
    finds(
        &language,
        Target::Implementation,
        vec![again, implemented()],
    );
    opened(&mut rt, "alt-space");
    let open = popup(&rt).unwrap();
    assert_eq!(open.places(), [declared(), implemented()]);
    assert_eq!(open.chosen(), 0);
    let which = |rt: &Runtime<State>| element_text(rt, PLACES).unwrap_or_default();
    assert!(which(&rt).contains("1 of 2"), "{}", which(&rt));
    let at = caret(&rt);
    press_keys(&mut rt, "right");
    shows(&mut rt, "src/c.ts");
    assert!(which(&rt).contains("2 of 2"), "{}", which(&rt));
    press_keys(&mut rt, "right");
    shows(&mut rt, "src/b.ts");
    press_keys(&mut rt, "left");
    shows(&mut rt, "src/c.ts");
    assert_eq!(caret(&rt), at, "the caret stays");
    click(&mut rt, NEXT);
    shows(&mut rt, "src/b.ts");
    click(&mut rt, PREVIOUS);
    shows(&mut rt, "src/c.ts");
    click(&mut rt, PLACES);
    settle(&mut rt, 2);
    assert!(element_text(&rt, MENU).unwrap().contains("src/b.ts:40"));
    click(&mut rt, &item_key(0));
    shows(&mut rt, "src/b.ts");
    // It fades out.
    settle(&mut rt, 40);
    assert!(rt.presented(MENU).is_none());
}

/// N4, NV-21: F4 and Edit Source open the place that is shown; Open in Find Window puts all the places there.
#[test]
fn n4_nv21_the_places_open_in_the_editor_and_in_find() {
    let (_project, mut rt, language) = started();
    finds(&language, Target::Implementation, vec![implemented()]);
    let is_front = |rt: &mut Runtime<State>, path: &str| {
        wait_until(rt, &format!("{path} is in front"), |s| {
            s.editor.front().is_some_and(|tab| tab.name == path)
        });
        settle(rt, 2);
        assert!(popup(rt).is_none());
        open_file(rt, FILE);
        put_caret(rt, TEXT.find("un(").unwrap());
    };
    opened(&mut rt, "alt-space");
    press_keys(&mut rt, "f4");
    is_front(&mut rt, "src/b.ts");
    opened(&mut rt, "alt-space");
    press_keys(&mut rt, "right");
    shows(&mut rt, "src/c.ts");
    click(&mut rt, EDIT_SOURCE);
    is_front(&mut rt, "src/c.ts");
    opened(&mut rt, "alt-space");
    click(&mut rt, IN_FIND);
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none());
    let link = rt.state.editor.link.as_ref().unwrap();
    let shared = link.windows.shared().unwrap();
    let searches = shared.find.searches();
    let found = searches.front().expect("the window Find").found();
    let places: Vec<&Location> = found.places.iter().map(|place| &place.location).collect();
    assert_eq!(places, [&declared(), &implemented()]);
}

/// N4: another text, a move of the caret and a press elsewhere close the popup; a press in its code does not. An answer
/// that comes after it was closed does not open it again.
#[test]
fn n4_the_popup_goes_when_the_place_is_another_one() {
    let (_project, mut rt, language) = started();
    opened(&mut rt, "alt-space");
    let [x, y, width, height] = rect(&rt, POPUP);
    press_at(&mut rt, x + width / 2., y + height - 20.);
    assert!(popup(&rt).is_some(), "a press in the code");
    let at = TEXT.find("un(").unwrap();
    press_keys(&mut rt, "escape");
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none());
    press_keys(&mut rt, "right");
    settle(&mut rt, 2);
    assert_eq!(caret(&rt), at + 1, "the text has the keys again");
    put_caret(&mut rt, at);
    opened(&mut rt, "alt-space");
    let (x, y) = point_after(&rt, "\n\nrun(name");
    press_at(&mut rt, x, y);
    assert!(popup(&rt).is_none(), "a press elsewhere");
    put_caret(&mut rt, at);
    opened(&mut rt, "alt-space");
    press_keys(&mut rt, "down");
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none(), "a move of the caret");
    put_caret(&mut rt, at);
    opened(&mut rt, "alt-space");
    let open = popup(&rt).unwrap();
    let version = rt.state.editor.front().unwrap().version;
    let late = super::super::tools::definition::Definitions {
        version,
        range: 2..5,
        name: "run".into(),
        places: open.places().to_vec(),
        row: None,
        is_first: false,
        is_last: true,
    };
    typed(&mut rt, "x");
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none(), "another text");
    let late = super::super::tools::definition::Definitions {
        version: rt.state.editor.front().unwrap().version,
        ..late
    };
    crate::editor::code_view::definition::heard(&mut rt.state.editor, late);
    assert!(popup(&rt).is_none(), "a late answer");
    language.says(|answers| answers.places.clear());
    press_keys(&mut rt, "alt-space");
    answered(&mut rt);
    assert!(popup(&rt).is_none(), "nothing is declared");
    assert!(rt.state.editor.language.tools.note().is_some());
}

/// N4, NV-22: Quick Type Definition shows the declaration of the type, and asks for nothing else.
#[test]
fn n4_nv22_the_declaration_of_the_type() {
    let (_project, mut rt, language) = started();
    finds(&language, Target::TypeDefinition, vec![implemented()]);
    rt.update(|s, tx| {
        let _ = crate::editor::run(s, QUICK_TYPE_DEFINITION, Vec::new(), tx);
    });
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");
    assert_eq!(popup(&rt).unwrap().places(), [implemented()]);
    assert_eq!(
        language.asked(),
        [format!("locate {FILE} 2:1 TypeDefinition")]
    );
}

/// N54, NV-04: Go to Related Symbol opens the only file with the same name; none is said.
#[test]
fn n54_nv04_the_related_files() {
    let project = TestProject::new()
        .file("src/cart.html", "<p></p>\n")
        .file("src/cart.css", "p {}\n")
        .file("src/other.ts", "\n")
        .file("lib/one.css", "\n");
    let (_project, mut rt, _language) = window_of(project, TEXT, Answers::default());
    let go = |rt: &mut Runtime<State>| {
        press_keys(rt, "ctrl-cmd-up");
        answered(rt);
    };
    open_file(&mut rt, "src/cart.html");
    go(&mut rt);
    wait_until(&mut rt, "the styles are in front", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/cart.css")
    });
    open_file(&mut rt, "src/other.ts");
    go(&mut rt);
    let note = rt.state.editor.language.tools.note().map(str::to_owned);
    assert_eq!(
        note.as_deref(),
        Some("No file belongs together with other.ts")
    );
}

/// N26, NV-05: F4 leads to the code a package was built from, a name without such code to its declaration; a place that is
/// the caret's own is none.
#[test]
fn n26_nv05_the_source_of_a_name() {
    let (_project, mut rt, language) = started();
    let is_at = |rt: &mut Runtime<State>, path: &'static str| {
        press_keys(rt, "f4");
        answered(rt);
        wait_until(rt, path, |s| {
            s.editor.front().is_some_and(|tab| tab.name == path)
        });
    };
    language.says(|answers| answers.sources = vec![implemented()]);
    is_at(&mut rt, "src/c.ts");
    open_file(&mut rt, FILE);
    put_caret(&mut rt, TEXT.find("un(").unwrap());
    language.says(|answers| answers.sources.clear());
    is_at(&mut rt, "src/b.ts");

    open_file(&mut rt, FILE);
    put_caret(&mut rt, TEXT.find("un(").unwrap());
    let own = place(FILE, (2, 0), (2, 3));
    finds(&language, Target::Declaration, vec![own.clone()]);
    language.says(|answers| answers.sources = vec![own]);
    press_keys(&mut rt, "f4");
    answered(&mut rt);
    let note = rt.state.editor.language.tools.note().map(str::to_owned);
    assert_eq!(note.as_deref(), Some("No source definition of run found"));
}
