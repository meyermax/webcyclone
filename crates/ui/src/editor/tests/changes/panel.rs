//! What the panel of a change has beside Revert and Show Diff, and the settings of the marks (G48, GT-134, GT-135, ED-89).

use super::*;
use crate::editor::{
    changes_view::{COPY, HIGHLIGHTED, NEXT, OF_SPACES, PREVIOUS},
    code_view::settings,
};

fn title(rt: &Runtime<State>) -> Option<String> {
    let mut elements = rt.elements().into_iter();
    let panel = elements.find(|element| element.key.as_deref() == Some(PANEL) && !element.exiting);
    panel?.label
}

/// ED-89, GT-134: the arrows go from change to change, round, with the caret and the panel; the focus stays in the text.
#[test]
fn g48_gt134_the_arrows_go_from_change_to_change() {
    let (_project, mut rt, _) = started();
    click(&mut rt, &bar_key(0));
    settle(&mut rt, 2);
    assert_eq!(title(&rt).as_deref(), Some("Added line 2"));
    assert!(!is_there(&rt, COPY), "there is nothing old");
    let steps = [
        (NEXT, "Changed line 4", 3),
        (NEXT, "Deleted before line 6", 5),
        (NEXT, "Added line 2", 1),
        (PREVIOUS, "Deleted before line 6", 5),
        (PREVIOUS, "Changed line 4", 3),
    ];
    for (arrow, shown, line) in steps {
        click(&mut rt, arrow);
        settle(&mut rt, 2);
        assert_eq!(title(&rt).as_deref(), Some(shown));
        assert_eq!(caret_line(&rt), line);
        assert!(text_has_focus(&rt));
    }
    click(&mut rt, REVERT);
    settle(&mut rt, 2);
    assert_eq!(text_of(&rt), TEXT.replace("30", "3"));
}

/// GT-134: Copy puts the old lines on the clipboard, and the panel stays.
#[test]
fn g48_gt134_the_old_lines_are_copied() {
    let (_project, mut rt, _) = started();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click(&mut rt, &bar_key(1));
    settle(&mut rt, 2);
    // All of the buttons are in the panel: a press beside it closes it.
    let (panel, button) = (rect(&rt, PANEL), rect(&rt, COPY));
    assert!(
        button[0] + button[2] <= panel[0] + panel[2],
        "{button:?} in {panel:?}"
    );
    click(&mut rt, COPY);
    settle(&mut rt, 2);
    let copied = clipboard.text().expect("the copied text").to_string();
    assert_eq!(copied, "let c = 3;\n");
    assert!(is_there(&rt, PANEL));
    assert_eq!(text_of(&rt), TEXT);
}

fn set(rt: &mut Runtime<State>, key: &str, is_on: bool) {
    rt.update(|s: &mut State, _| settings::set(s, key, Value::Boolean(is_on)));
    let key = key.to_owned();
    wait_until(rt, "the setting", move |s| {
        let link = s.editor.link.as_ref().unwrap();
        settings::is_on(&link.settings, &key) == is_on
    });
}

/// GT-135: without the setting there are no marks and no room for them; the commands go to the changes all the same.
#[test]
fn g48_gt135_the_marks_may_be_turned_off() {
    let (_project, mut rt, _) = started();
    let text = |rt: &Runtime<State>| {
        let id = rt.state.editor.front().unwrap().id;
        rect(rt, &view::text_key(id))[0]
    };
    let left = text(&rt);
    set(&mut rt, HIGHLIGHTED, false);
    assert!(!is_there(&rt, &bar_key(0)));
    assert!(!is_there(&rt, RULER));
    assert!(text(&rt) < left);
    command(&mut rt, NEXT_CHANGE);
    assert_eq!(caret_line(&rt), 1);
    set(&mut rt, HIGHLIGHTED, true);
    assert!(is_there(&rt, &bar_key(0)));
    assert_eq!(text(&rt), left);
}

/// GT-135, ED-89: a change of the spaces only has a color of its own when the person wants it.
#[test]
fn g48_gt135_the_changes_of_the_spaces_have_a_color() {
    let project = TestProject::new().file(NOTES, "one\n  two\nthree\nFOUR\n");
    let mut rt = window(&project);
    SampleVcs::with(NOTES, "one\ntwo\nthree\nfour\n").register(&rt, true);
    open(&mut rt, NOTES);
    let marks = [(1..2, Kind::Modified), (3..4, Kind::Modified)];
    wait_for(&mut rt, NOTES, &marks);
    let colors = |rt: &Runtime<State>| {
        [0, 1].map(|group| {
            let own = format!("{}/", element(rt, &bar_key(group)).path);
            let mut elements = rt.elements().into_iter();
            let is_painted = |fill| fill != rune::Color::TRANSPARENT;
            let bar = elements.find(|it| it.path.starts_with(&own) && is_painted(it.fill));
            bar.expect("a painted bar").fill
        })
    };
    let role = |rt: &Runtime<State>, role| rt.state.look.color(role);
    let (modified, ignored) = (
        role(&rt, ColorRole::VcsModified),
        role(&rt, ColorRole::VcsIgnored),
    );
    assert_ne!(modified, ignored);
    assert_eq!(colors(&rt), [modified, modified]);
    set(&mut rt, OF_SPACES, true);
    assert_eq!(colors(&rt), [ignored, modified]);
}
