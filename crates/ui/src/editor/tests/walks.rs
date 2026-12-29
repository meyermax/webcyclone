//! How often a frame goes over a whole text (NFR-1, webcyclone-d2x.2): a file of 100 000 lines is megabytes, and each walk is a part
//! of a millisecond. The walks are counted, not timed: a machine with other work changes nothing.

use std::sync::Arc;

use rune::Runtime;

use super::{front_text, open, window};
use crate::{
    editor::{sample::typescript, tab::Tab, text::COMPARED},
    testing::{TestProject, press_keys, settle, type_text},
    window::State,
};

fn front(rt: &mut Runtime<State>) -> &mut Tab {
    rt.state.editor.front_mut().expect("the text")
}

/// The walks of what `act` does and of the frames after it, in which what was read aside comes and is asked about too.
fn walks(rt: &mut Runtime<State>, act: impl FnOnce(&mut Runtime<State>)) -> usize {
    COMPARED.set(0);
    act(rt);
    settle(rt, 5);
    COMPARED.get()
}

/// Many parts of the editor ask whether what they know is about the text on the screen. The field is compared with its version
/// once when the caret or the text changed, and not at all by a frame of a scroll or one in which nothing happens; a file
/// that nobody changed is not compared with the disk.
#[test]
fn nfr1_a_frame_goes_over_the_text_once_at_most() {
    let project = TestProject::new().file("a.ts", &typescript(400));
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    settle(&mut rt, 60);
    assert_eq!(walks(&mut rt, |_| {}), 0, "nothing happens");
    // So far that other words are in sight.
    let scrolled = walks(&mut rt, |rt| {
        rt.wheel(600., 300., -3000.);
    });
    let top = front(&mut rt).scroll.get()[1];
    assert!(top > 2000., "{top}");
    assert_eq!(scrolled, 0, "a scroll");
    let moved = walks(&mut rt, |rt| press_keys(rt, "down"));
    assert!(moved <= 1, "a caret that moves: {moved}");
    let typed = walks(&mut rt, |rt| type_text(rt, "x"));
    assert!(typed <= 1, "a letter: {typed}");
    settle(&mut rt, 5);
    let moved = walks(&mut rt, |rt| press_keys(rt, "down"));
    assert!(moved <= 1, "a caret in a changed text: {moved}");
}

/// What is remembered is about the two texts there are: an edit of the field is seen before it is a version, also one of the same
/// length and one that puts another text there as a whole.
#[test]
fn nfr1_what_is_remembered_of_the_texts_is_about_these_texts() {
    let project = TestProject::new().file("a.ts", "let a = 1;\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    settle(&mut rt, 5);
    let tab = front(&mut rt);
    assert!(tab.is_of_the_version() && !tab.is_modified());
    tab.edit.set_selection(4, 5);
    tab.edit.insert("b");
    assert!(!tab.is_of_the_version(), "one letter for another");
    COMPARED.set(0);
    assert!(!tab.is_of_the_version());
    assert_eq!(COMPARED.get(), 0, "it is known already");
    rt.state.editor.touched();
    settle(&mut rt, 2);
    let tab = front(&mut rt);
    assert!(tab.is_of_the_version() && tab.is_modified());
    tab.edit = rune::TextEdit::new("let c = 1;\n".to_owned());
    assert!(!tab.is_of_the_version(), "another text");
    rt.state.editor.touched();
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "let c = 1;\n");
    let tab = front(&mut rt);
    assert!(tab.is_of_the_version());

    // Typed back, it is the file again, and nobody has to compare them.
    tab.edit.set_selection(4, 5);
    tab.edit.insert("a");
    rt.state.editor.touched();
    settle(&mut rt, 2);
    let tab = front(&mut rt);
    assert!(!tab.is_modified());
    assert!(Arc::ptr_eq(&tab.snapshot, &tab.saved));
}
