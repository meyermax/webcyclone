//! The folding in the window (E35): the commands and their keys, the arrows, the placeholders, the rows of the lines.

use rune::{Mods, PhysicalInput, Runtime};
use webcyclone_core::api::{
    commands::Argument,
    documents::{DocumentEdits, Documents as _},
    text::{Position, Range, TextEdit},
    values::Value,
};

use super::{ran, searched};
use crate::{
    editor::{
        code_view::folding::{
            self, Command,
            view::{PEEK, arrow_key, bottom_arrow_key, placeholder_key},
        },
        edits, find,
        menu::view::{item_key, submenu_key},
        plugin, sight,
        tests::{answer_of, documents, front_text, id_of, open, window},
        view::{PAD_Y, scroll_key, text_key},
    },
    seen::Seen,
    testing::{TestProject, click, press_keys, rect, select, settle, type_text, wait_until},
    window::State,
};

const TEXT: &str = "\
import a from 'a';
import b from 'b';

function c() {
  if (d) {
    e();
  }
}
f();
";

fn started(settings: &str) -> (TestProject, Runtime<State>) {
    let project = TestProject::new().file("a.ts", TEXT).settings(settings);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    (project, rt)
}

/// The first lines of what is seen folded.
fn folded(rt: &Runtime<State>) -> Vec<usize> {
    let tab = rt.state.editor.front().unwrap();
    let folding = rt.state.editor.front_folding();
    assert_eq!(folding.folds().placeholders(), tab.edit.replacements());
    let seen = folding.folds().seen().iter();
    seen.map(|fold| fold.region.first).collect()
}

/// The row an element stands in.
fn row_of(rt: &Runtime<State>, key: &str) -> f32 {
    let line = rt.state.code_font.style().line_px();
    let id = rt.state.editor.front().unwrap().id;
    let [_, top, _, _] = rect(rt, &text_key(id));
    let [_, y, _, height] = rect(rt, key);
    ((y + height / 2. - top - PAD_Y) / line).floor()
}

fn put_caret(rt: &mut Runtime<State>, place: &str) {
    let at = front_text(rt).find(place).unwrap();
    select(rt, at..at);
}

const UNFOLDED: &str = "[editor]\nfold-imports = false\n";

/// E35, ED-81: the imports are folded when a file opens, without a frame that shows them, and the setting turns it off.
#[test]
fn e35_ed81_the_imports_of_an_opened_file_are_folded() {
    let (_project, rt) = started("");
    assert_eq!(folded(&rt), [0]);
    let (_project, rt) = started(UNFOLDED);
    assert_eq!(folded(&rt), [0; 0]);
}

/// E35, ED-79: the commands fold and unfold by their keys, the caret stays in sight.
#[test]
fn e35_ed79_the_keys_fold_and_unfold() {
    let (_project, mut rt) = started(UNFOLDED);
    put_caret(&mut rt, "e();");
    press_keys(&mut rt, "cmd--");
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [4]);
    let caret = rt.state.editor.front().unwrap().edit.focus;
    assert_eq!(caret, TEXT.find("{\n    e").unwrap());
    press_keys(&mut rt, "cmd-=");
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0; 0]);
    ran(&mut rt, "editor.fold-all", Vec::new());
    assert_eq!(folded(&rt), [0, 3]);
    ran(&mut rt, "editor.unfold-all", Vec::new());
    assert_eq!(folded(&rt), [0; 0]);
    put_caret(&mut rt, "function c");
    ran(&mut rt, "editor.toggle-fold", Vec::new());
    assert_eq!(folded(&rt), [3]);
    assert_eq!(front_text(&rt), TEXT, "the text is the same");
}

/// E35, ED-80: an arrow beside the first line folds its region and unfolds it; Alt with what is inside; the ones below go
/// up with their lines.
#[test]
fn e35_ed80_an_arrow_folds_its_region() {
    let (_project, mut rt) = started(UNFOLDED);
    let arrows = |rt: &Runtime<State>| {
        let lines = (0..9).filter(|line| rt.find(&arrow_key(*line)).is_some());
        lines.collect::<Vec<_>>()
    };
    assert_eq!(arrows(&rt), [0, 3, 4]);
    assert_eq!(row_of(&rt, &arrow_key(3)), 3.);
    click(&mut rt, &arrow_key(0));
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0]);
    assert_eq!(row_of(&rt, &arrow_key(0)), 0.);
    assert_eq!(row_of(&rt, &arrow_key(3)), 2.);
    click(&mut rt, &arrow_key(3));
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0, 3]);
    assert_eq!(arrows(&rt), [0, 3], "what is hidden has none");
    click(&mut rt, &arrow_key(0));
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [3]);
    // With Alt the block inside of it is folded too.
    click(&mut rt, &arrow_key(3));
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    rt.physical_input(PhysicalInput::Modifiers(alt));
    click(&mut rt, &arrow_key(3));
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    settle(&mut rt, 2);
    click(&mut rt, &arrow_key(3));
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [4]);
}

/// E35, ED-80: with the setting the last line of a block has an arrow too, and it folds the block.
#[test]
fn e35_ed80_an_arrow_at_the_end_of_a_block() {
    let (_project, rt) = started(UNFOLDED);
    assert!(rt.find(&bottom_arrow_key(7)).is_none());
    let settings = "[editor]\nfold-imports = false\nfolding-bottom-arrows = true\n";
    let (_project, mut rt) = started(settings);
    assert_eq!(row_of(&rt, &bottom_arrow_key(6)), 6.);
    click(&mut rt, &bottom_arrow_key(7));
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [3]);
    assert!(rt.find(&bottom_arrow_key(7)).is_none());
}

/// E35, ED-79: a placeholder has a ground over its letters, shows what it hides while the pointer rests on it, and a press
/// unfolds it.
#[test]
fn e35_ed79_a_placeholder_shows_its_text_and_unfolds() {
    let (_project, mut rt) = started(UNFOLDED);
    put_caret(&mut rt, "function c");
    ran(&mut rt, "editor.toggle-fold", Vec::new());
    let hidden = TEXT.find("{\n  if").unwrap();
    let key = placeholder_key(hidden);
    let [x, y, width, height] = rect(&rt, &key);
    assert_eq!(row_of(&rt, &key), 3.);
    let style = rt.state.code_font.style();
    assert!(
        (width - rune::text::advance("{...}", style)).abs() < 0.5,
        "{width}"
    );
    rt.pointer_move(x + width / 2., y + height / 2.);
    settle(&mut rt, 60);
    assert!(rt.find(PEEK).is_some(), "the hidden text");
    // The person reads it; an agent has the text by the methods of the documents, and its picture is whole.
    let seen = Seen::of(&rt.elements(), true);
    assert!(format!("{:?}", rt.elements()).contains("if (d)"));
    assert!(!format!("{:?}", seen.elements).contains("if (d)"));
    assert!(seen.withheld.is_empty(), "{:?}", seen.withheld);
    rt.pointer_move(x + width / 2., y + 6. * height);
    settle(&mut rt, 5);
    assert!(rt.find(PEEK).is_none(), "the pointer went away");
    click(&mut rt, &key);
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0; 0]);
    assert!(rt.find(&key).is_none());
}

/// E35: a place a program puts the caret at is unfolded: Go to Line, a file opened at a place.
#[test]
fn e35_a_jump_into_a_fold_shows_its_place() {
    let (_project, mut rt) = started(UNFOLDED);
    ran(&mut rt, "editor.fold-all", Vec::new());
    let arguments = vec![
        Argument::new(plugin::PATH, "a.ts"),
        Argument {
            name: plugin::LINE.into(),
            value: Value::Integer(5),
        },
    ];
    ran(&mut rt, plugin::OPEN_FILE, arguments);
    assert_eq!(folded(&rt), [0]);
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(
        (tab.caret_line, tab.edit.focus),
        (5, TEXT.find("    e();").unwrap())
    );
}

/// E35, ED-5: an edit of a command in a folded text changes its own range only, and Undo takes only it back.
#[test]
fn e35_ed5_a_command_edits_what_a_fold_hides() {
    let (_project, mut rt) = started("");
    ran(&mut rt, "editor.fold-all", Vec::new());
    let id = id_of(&rt, "a.ts");
    let at = TEXT.find("e();").unwrap();
    rt.update(move |s, _| {
        assert!(edits::make(
            &mut s.editor,
            id,
            &[(at..at + 1, "renamed".into())],
            None
        ));
    });
    settle(&mut rt, 10);
    assert_eq!(front_text(&rt), TEXT.replace("e();", "renamed();"));
    assert_eq!(folded(&rt), [0], "the imports are folded still");
    press_keys(&mut rt, "cmd-z");
    settle(&mut rt, 10);
    assert_eq!(front_text(&rt), TEXT);
}

/// E35: what is typed above a fold moves it, also in a tab that is not in front and that a plugin edits.
#[test]
fn e35_a_fold_moves_with_the_text_in_every_tab() {
    let project = TestProject::new()
        .file("a.ts", TEXT)
        .file("b.ts", "b\n")
        .settings(UNFOLDED);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    put_caret(&mut rt, "function c");
    ran(&mut rt, "editor.toggle-fold", Vec::new());
    select(&mut rt, 0..0);
    press_keys(&mut rt, "enter");
    type_text(&mut rt, "x");
    settle(&mut rt, 10);
    assert_eq!(folded(&rt), [4]);
    let version = rt.state.editor.front().unwrap().version;
    open(&mut rt, "b.ts");
    let line = Range::new(Position::new(0, 0), Position::new(0, 0));
    let edits = DocumentEdits {
        path: "a.ts".into(),
        version: Some(version),
        edits: vec![TextEdit {
            range: line,
            new_text: "// one\n// two\n".into(),
        }],
    };
    let documents = documents(&rt);
    answer_of(&mut rt, documents.apply(vec![edits])).unwrap();
    open(&mut rt, "a.ts");
    assert_eq!(folded(&rt), [6]);
    settle(&mut rt, 10);
    assert_eq!(folded(&rt), [6], "and after it was read again");
}

/// E35: Backspace beside a placeholder takes one character, not the hidden text.
#[test]
fn e35_backspace_after_a_placeholder_takes_a_character() {
    let (_project, mut rt) = started(UNFOLDED);
    put_caret(&mut rt, "function c");
    ran(&mut rt, "editor.toggle-fold", Vec::new());
    let end = TEXT.find("}\nf();").unwrap() + 1;
    select(&mut rt, end..end);
    press_keys(&mut rt, "backspace");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), TEXT.replace("}\nf();", "\nf();"));
}

/// E35: the regions of a long text are read on a thread, and a person may be far below when they come: the lines in
/// sight stay where they are when the ones above fold or unfold.
#[test]
fn e35_the_lines_in_sight_stay_when_the_ones_above_fold() {
    let text = format!("{TEXT}{}", "g();\n".repeat(300));
    let project = TestProject::new().file("a.ts", &text).settings(UNFOLDED);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    let [x, y, ..] = rect(&rt, &scroll_key(id));
    rt.wheel(x + 200., y + 100., -2000.);
    settle(&mut rt, 3);
    let top = |rt: &Runtime<State>| {
        let tab = rt.state.editor.front().unwrap();
        let row = (tab.scroll.get()[1] - PAD_Y) / rt.state.code_font.style().line_px();
        (tab.rows().line_at(row as usize).0, row.fract())
    };
    let before = top(&rt);
    assert!(before.0 > 50, "{before:?}");
    for (command, folds) in [(Command::FoldAll, 2), (Command::UnfoldAll, 0)] {
        rt.update(move |s, _| {
            let editor = &mut s.editor;
            let tab = editor.tabs.iter_mut().find(|tab| tab.id == id).unwrap();
            let above = editor.height.top_of(tab);
            let (folding, field, now) = folding::of(tab);
            assert!(folding.run(command, 0, now, field));
            assert!(sight::keep(tab, &editor.height, above));
            editor.seen = None;
            editor.touched();
        });
        settle(&mut rt, 3);
        assert_eq!(folded(&rt).len(), folds);
        let after = top(&rt);
        assert_eq!(after.0, before.0, "{command:?}");
        assert!((after.1 - before.1).abs() < 0.05, "{command:?}");
    }
}

/// E35, E26: each split of a document has folds of its own; they follow what is typed in the other one, and stay with their
/// split when the person goes over to it.
#[test]
fn e35_e26_each_split_of_a_document_has_its_folds() {
    // More lines than the least height of the field of rune-kit.
    let text = format!("{TEXT}{}", "g();\n".repeat(10));
    let project = TestProject::new().file("a.ts", &text).settings(UNFOLDED);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let hidden = text.find("{\n  if").unwrap();
    select(&mut rt, hidden..hidden);
    ran(&mut rt, "editor.split-right", Vec::new());
    let [right, left] = rt.state.editor.texts_in_sight()[..] else {
        panic!("two texts");
    };
    // Where the folds of the state are and the ones the field shows.
    let folds = |rt: &Runtime<State>, id: u64| -> Vec<usize> {
        let tab = rt.state.editor.tab(id).unwrap();
        let folds = tab.parts.code_view.folding.folds().seen().iter();
        let folds: Vec<_> = folds.map(|fold| fold.region.hidden.clone()).collect();
        let shown = tab.edit.replacements().iter();
        let shown: Vec<_> = shown.map(|(hidden, _)| hidden.clone()).collect();
        assert_eq!(folds, shown, "the field of {id}");
        folds.iter().map(|hidden| hidden.start).collect()
    };
    let rows = |rt: &Runtime<State>, id: u64| {
        let height = rect(rt, &text_key(id))[3] - 2. * PAD_Y;
        (height / rt.state.code_font.style().line_px()).round() as usize
    };
    let lines = text.split('\n').count();
    ran(&mut rt, "editor.toggle-fold", Vec::new());
    assert_eq!(folds(&rt, right), [hidden]);
    assert_eq!(folds(&rt, left), [0; 0]);
    assert_eq!((rows(&rt, left), rows(&rt, right)), (lines, lines - 4));
    // What is typed before the fold moves it.
    select(&mut rt, 0..0);
    type_text(&mut rt, "ab");
    settle(&mut rt, 2);
    assert_eq!(folds(&rt, right), [hidden + 2]);

    // The person goes over to the other split: the whole text is there, and the fold stays where it was.
    let inside = text.find("e();").unwrap() + 2;
    rt.update(move |s, _| {
        let tab = s.editor.tab_mut(left).unwrap();
        tab.edit.set_selection(inside, inside);
        crate::editor::splits::view::enter_tab(&mut s.editor, left);
    });
    settle(&mut rt, 3);
    assert_eq!(rt.state.editor.front().unwrap().id, left);
    assert_eq!(folds(&rt, left), [0; 0]);
    assert_eq!(folds(&rt, right), [hidden + 2]);
    assert_eq!((rows(&rt, left), rows(&rt, right)), (lines, lines - 4));
    assert_eq!(rt.state.editor.front().unwrap().edit.focus, inside);
    // And follows what is typed in the text beside it.
    select(&mut rt, 0..0);
    type_text(&mut rt, "c");
    settle(&mut rt, 3);
    assert_eq!(folds(&rt, right), [hidden + 3]);
    assert_eq!(front_text(&rt), format!("cab{text}"));
}

/// E17, E26: a press in the margin of another split is the way there, and what it opens is of its text.
#[test]
fn e17_e26_a_press_beside_the_other_text_goes_over_to_it() {
    let (_project, mut rt) = started(UNFOLDED);
    ran(&mut rt, "editor.split-right", Vec::new());
    let [right, left] = rt.state.editor.texts_in_sight()[..] else {
        panic!("two texts");
    };
    let [x, y, width, _] = rect(&rt, &format!("editor-gutter-{left}"));
    rt.secondary_down(x + width / 2., y + 40.);
    rt.secondary_up(x + width / 2., y + 40.);
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.front, Some(left));
    assert!(rt.state.editor.parts.code_view.menu.is_some());
    press_keys(&mut rt, "escape");
    // The size of the letters is the same in both, and each text stays where it was.
    let height = |rt: &Runtime<State>, id: u64| rect(rt, &text_key(id))[3];
    let before = height(&rt, right);
    ran(&mut rt, "editor.increase-font-size", Vec::new());
    settle(&mut rt, 3);
    assert_eq!(height(&rt, right), height(&rt, left));
    assert!(height(&rt, right) > before);
}

/// E35, E19: the menu of the right button over the text has the commands of the folding in a submenu.
#[test]
fn e35_e19_the_menu_of_the_text_folds() {
    let (_project, mut rt) = started(UNFOLDED);
    let id = rt.state.editor.front().unwrap().id;
    let [x, y, ..] = rect(&rt, &text_key(id));
    let line = rt.state.code_font.style().line_px();
    let line = TEXT[..TEXT.find("  if").unwrap()].matches('\n').count() as f32 * line + line / 2.;
    let (x, y) = (x + 40., y + PAD_Y + line);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt, 2);
    let (x, y) = rt.find(&submenu_key("folding")).expect("the submenu");
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    for (command, _, _) in folding::COMMANDS {
        assert!(rt.find(&item_key(command)).is_some(), "{command}");
    }
    click(&mut rt, &item_key("editor.fold"));
    crate::testing::wait_until(&mut rt, "the fold", |s| {
        !s.editor.front_folding().folds().seen().is_empty()
    });
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [4], "the block of the place that was pressed");
}

/// E35: a field that lost the folds of its tab gets them back in the next frame.
#[test]
fn e35_the_field_gets_the_folds_of_its_tab_again() {
    let (_project, mut rt) = started("");
    assert_eq!(folded(&rt), [0]);
    let tab = rt.state.editor.front_mut().unwrap();
    tab.edit
        .set_replacements(Vec::<(std::ops::Range<usize>, String)>::new());
    rt.state.editor.touched();
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0]);
}

/// E35, E13: the search in the file unfolds what hides the match it goes to.
#[test]
fn e35_e13_a_match_in_a_fold_is_unfolded() {
    let (_project, mut rt) = started(UNFOLDED);
    put_caret(&mut rt, "function");
    ran(&mut rt, "editor.fold", Vec::new());
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [3]);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "e()");
    searched(&mut rt);
    assert_eq!(folded(&rt), [0; 0]);
    let at = TEXT.find("e();").unwrap();
    let tab = rt.state.editor.front().unwrap();
    assert_eq!(tab.edit.range(), (at, at + "e()".len()));
}

/// E35, E11: the next occurrence of the selection is selected behind a fold too, which unfolds.
#[test]
fn e35_e11_an_occurrence_in_a_fold_is_unfolded() {
    let text = "e();\nfunction c() {\n  e();\n}\n";
    let project = TestProject::new().file("a.ts", text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    put_caret(&mut rt, "function");
    ran(&mut rt, "editor.fold", Vec::new());
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [1]);
    select(&mut rt, 0..3);
    ran(&mut rt, "editor.select-next-occurrence", Vec::new());
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0; 0]);
    let second = text.rfind("e()").unwrap();
    let carets = rt.state.editor.front().unwrap().edit.carets();
    let mut chosen: Vec<_> = carets.iter().map(|caret| caret.range()).collect();
    chosen.sort_unstable();
    assert_eq!(chosen, [(0, 3), (second, second + 3)]);
}

/// E35, E13: below a long fold the matches in sight are drawn, the ones it hides are not.
#[test]
fn e35_e13_the_matches_below_a_fold_are_drawn() {
    let text = format!("function c() {{\n{}}}\nab();\n", "  ab();\n".repeat(400));
    let project = TestProject::new().file("a.ts", &text);
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    put_caret(&mut rt, "function");
    ran(&mut rt, "editor.fold", Vec::new());
    settle(&mut rt, 2);
    assert_eq!(folded(&rt), [0]);
    let last = text.rfind("ab").unwrap();
    select(&mut rt, last..last);
    press_keys(&mut rt, "cmd-f");
    type_text(&mut rt, "ab");
    searched(&mut rt);
    assert_eq!(folded(&rt), [0], "the match after the caret is seen");
    let tab = rt.state.editor.front().unwrap();
    let drawn = find::view::matches(&rt.state, tab).into_iter();
    let drawn: Vec<_> = drawn.map(|drawn| drawn.start as usize).collect();
    assert_eq!(drawn, [last]);
}
