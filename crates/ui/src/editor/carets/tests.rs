//! Several carets in the window of a project (E10, E11, E12, E32, E33, E42; docs/decisions/0179): the commands, the keys
//! and the text. Where the carets go is tested next to the functions that say it.

use rune::{Caret, Runtime};

use crate::{
    editor::{
        edits,
        tests::{front_text, id_of, open, window},
    },
    testing::{TestProject, settle, type_text},
    window::State,
};

/// The anchor and the place of each caret of the tab in front, the main one first.
fn carets(rt: &Runtime<State>) -> Vec<(usize, usize)> {
    let tab = rt.state.editor.front().expect("a tab");
    let carets = tab.edit.carets().into_iter();
    carets.map(|caret| (caret.anchor, caret.focus)).collect()
}

/// E11, E42: the edits of a command leave as many carets as it says, or move the ones there are; what is typed then goes
/// to each of them, and the line of the window counts them.
#[test]
fn e11_the_edits_of_a_command_keep_every_caret() {
    let project = TestProject::new().file("a.ts", "one\ntwo\nsix\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    let count = |rt: &Runtime<State>| rt.state.editor.front().unwrap().status().carets;
    assert_eq!(count(&rt), 1);
    rt.update(move |s, _| {
        let edits = [(0..0, "- ".to_owned()), (4..4, "- ".to_owned())];
        let after = [Caret::caret(8), Caret::selection(2, 5)];
        assert!(edits::make_with_carets(&mut s.editor, id, &edits, &after));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "- one\n- two\nsix\n");
    assert_eq!(carets(&rt), [(8, 8), (2, 5)]);
    assert_eq!(count(&rt), 2);
    // Without a word about the carets each one stays with the text around it.
    rt.update(move |s, _| {
        let edits = [(6..8, String::new()), (0..0, "// ".to_owned())];
        assert!(edits::make(&mut s.editor, id, &edits, None));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - one\ntwo\nsix\n");
    assert_eq!(carets(&rt), [(9, 9), (5, 8)]);
    type_text(&mut rt, "x");
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// - x\nxtwo\nsix\n");
}
