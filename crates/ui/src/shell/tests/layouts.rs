//! The layouts of the tool windows (U26, docs/decisions/0188), in the window; what the file has is tested beside it.

use rune::Runtime;
use webcyclone_core::api::{commands::Argument, tool_windows::Dock};

use super::{command, near, opened, with_t};
use crate::{
    editor::code_view::menu::{self, Line},
    shell::{
        frame,
        layouts::{
            DELETE, RENAME, RESTORE, SAVE, SAVE_AS, SHOW,
            file::{Layouts, LayoutsFile},
        },
        moving::MAXIMIZE,
        places::Slot,
        stripes,
    },
    testing::{TestProject, click, press_keys, rect, settle, type_text, wait_until},
    window::{self, State},
};

const LEFT: Slot = Slot::first(Dock::Left);
const LEFT_BELOW: Slot = Slot::second(Dock::Left);

fn kept(project: &TestProject) -> Layouts {
    let file = LayoutsFile::of(&project.paths());
    file.read().expect("a file that can be read")
}

/// Runs a command of the layouts and waits until the file has what it says.
fn until(
    rt: &mut Runtime<State>,
    project: &TestProject,
    ran: &str,
    has: impl Fn(&Layouts) -> bool,
) {
    command(rt, ran);
    wait_until(rt, ran, |_| has(&kept(project)));
    settle(rt, 40);
}

fn save_as(rt: &mut Runtime<State>, project: &TestProject, name: &str) {
    rt.update(|s, tx| {
        let args = vec![Argument::new("text", name)];
        assert_eq!(window::run_command(s, SAVE_AS, args, tx), Ok(()));
    });
    wait_until(rt, "the layout", |_| kept(project).current == name);
    settle(rt, 2);
}

/// The menu of the layouts: a check as `*`.
fn menu_of(rt: &mut Runtime<State>) -> Vec<String> {
    command(rt, SHOW);
    wait_until(rt, "the menu", |s| menu::opened(s).is_some());
    settle(rt, 2);
    let menu = menu::opened(&rt.state).expect("the menu");
    let lines = menu.lines.iter().map(|line| match line {
        Line::Separator => "—".to_owned(),
        Line::Title(title) => format!("[{title}]"),
        Line::Item(item) if item.is_checked => format!("*{}", item.title),
        Line::Item(item) => item.title.clone(),
    });
    lines.collect()
}

fn chooses(rt: &mut Runtime<State>, title: &str) {
    let menu = menu::opened(&rt.state).expect("the menu");
    let at = menu.items().position(|item| item.title == title);
    click(rt, &menu::item_key(at.expect(title)));
}

fn slot_of(s: &State, window: &str) -> Option<Slot> {
    s.shell.places.slot_of(window)
}

/// U26, UI-30: the windows stand, are shown and are as big as the layout has them; Default has them where their plugins
/// want them; Restore brings the one in use back. Another project has the same layouts.
#[test]
fn u26_the_windows_go_from_one_layout_to_another() {
    let project = with_t();
    let mut rt = opened(&project);
    let usual = rect(&rt, frame::place_key(Dock::Left))[2];
    rt.update(|s, _| {
        let room = s.shell.room.get();
        s.shell.places.move_to("t.left2", LEFT_BELOW, None);
        s.shell.places.show("t.left2", false);
        s.shell.places.hide("t.right");
        assert!(s.shell.places.drag_to(Dock::Left, 400., room));
        s.shell.sync_shown();
    });
    settle(&mut rt, 40);
    assert_eq!(rt.state.shell.shown, ["t.left", "t.left2"]);
    save_as(&mut rt, &project, "Review");
    let lines = menu_of(&mut rt);
    let expected = [
        "[Layouts]",
        "Default",
        "*Review",
        "—",
        "Restore Current Layout",
        "Save Changes in Current Layout",
        "Save Current Layout as New…",
        "—",
        "Rename Current Layout…",
        "Delete Current Layout…",
    ];
    assert_eq!(lines, expected);

    chooses(&mut rt, "Default");
    wait_until(&mut rt, "Default", |s| slot_of(s, "t.left2") == Some(LEFT));
    settle(&mut rt, 40);
    assert_eq!(rt.state.shell.shown, ["t.left", "t.right"]);
    assert!(near(rect(&rt, frame::place_key(Dock::Left))[2], usual));
    let lines = menu_of(&mut rt);
    assert_eq!(lines[1..3], ["*Default", "Review"]);
    assert!(!lines.contains(&"Delete Current Layout…".to_owned()));

    chooses(&mut rt, "Review");
    let is_review = |s: &State| {
        slot_of(s, "t.left2") == Some(LEFT_BELOW) && s.shell.shown == ["t.left", "t.left2"]
    };
    wait_until(&mut rt, "Review", is_review);
    settle(&mut rt, 40);
    let place = rect(&rt, frame::place_key(Dock::Left));
    assert!(near(place[2], usual + 400. - crate::look::SIDE_PLACE_WIDTH));

    // The person changes something, and takes it back; a window that has all the room gives it back too.
    for window in ["t.left2", "t.right"] {
        click(&mut rt, &stripes::button_key(window));
        wait_until(&mut rt, window, |s| s.shell.places.has_focus(window));
        settle(&mut rt, 40);
    }
    command(&mut rt, MAXIMIZE);
    assert_eq!(rt.state.shell.places.maximized(), Some("t.right"));
    command(&mut rt, RESTORE);
    wait_until(&mut rt, "restored", is_review);
    assert_eq!(rt.state.shell.places.maximized(), None);
    assert!(
        !rt.state.shell.places.has_focus("t.right"),
        "a hidden window has no focus"
    );

    // What is saved is what it is from then on.
    rt.update(|s, _| {
        s.shell.places.hide("t.left");
        s.shell.sync_shown();
    });
    until(&mut rt, &project, SAVE, |layouts| {
        let review = layouts.get("Review").expect("the layout");
        !review.places.iter().any(|place| place.is_open)
    });
    click(&mut rt, &stripes::button_key("t.left"));
    wait_until(&mut rt, "t.left", |s| s.shell.places.is_shown("t.left"));
    command(&mut rt, RESTORE);
    wait_until(&mut rt, "as saved", |s| s.shell.shown == ["t.left2"]);

    // Another window of the program: the same layouts.
    drop(rt);
    let mut other = opened(&project);
    assert_eq!(menu_of(&mut other)[1..3], ["Default", "*Review"]);
}

/// U26: a name that is taken is asked for again with the reason; the layout gets another name, and goes when the person
/// says so; the windows stay where they are.
#[test]
fn u26_a_layout_is_named_renamed_and_deleted() {
    let project = with_t();
    let mut rt = opened(&project);
    let note = |rt: &Runtime<State>| {
        let palette = rt.state.palettes.open.as_ref()?;
        palette.note.clone()
    };
    let field = |rt: &mut Runtime<State>, ran: &str| {
        command(rt, ran);
        wait_until(rt, "the field", |s| s.palettes.open.is_some());
        settle(rt, 2);
    };
    field(&mut rt, SAVE_AS);
    type_text(&mut rt, "Tests");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the layout", |_| kept(&project).current == "Tests");

    field(&mut rt, SAVE_AS);
    type_text(&mut rt, "tests");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "why not", |s| {
        let palette = s.palettes.open.as_ref();
        palette.is_some_and(|palette| palette.note.is_some())
    });
    let taken = "There is a layout with this name already";
    assert_eq!(note(&rt).as_deref(), Some(taken));
    press_keys(&mut rt, "escape");
    settle(&mut rt, 20);
    assert_eq!(kept(&project).names().count(), 1);

    field(&mut rt, RENAME);
    let palette = rt.state.palettes.open.as_ref().expect("the field");
    assert_eq!(palette.query.text, "Tests", "the name it has");
    press_keys(&mut rt, "cmd-a");
    type_text(&mut rt, "Review");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the new name", |_| {
        kept(&project).current == "Review"
    });

    let shown = rt.state.shell.shown.clone();
    field(&mut rt, DELETE);
    let question = "Delete the layout “Review”? The tool windows stay where they are.";
    assert_eq!(note(&rt).as_deref(), Some(question));
    press_keys(&mut rt, "enter");
    settle(&mut rt, 20);
    assert_eq!(kept(&project).current, "Review", "Enter is Cancel");
    field(&mut rt, DELETE);
    settle(&mut rt, 30);
    click(&mut rt, "palette-row-1");
    wait_until(&mut rt, "it is gone", |_| {
        kept(&project).names().count() == 0
    });
    assert_eq!(rt.state.shell.shown, shown);

    // Default has no other name: the person hears it.
    let said = rt.state.shell.messages.len();
    command(&mut rt, RENAME);
    wait_until(&mut rt, "why not", |s| s.shell.messages.len() > said);
    assert!(rt.state.palettes.open.is_none());
}

/// U26: a file that cannot be read is said and is not written over.
#[test]
fn u26_a_broken_file_is_said_and_stays() {
    let project = with_t();
    let mut rt = opened(&project);
    let file = LayoutsFile::of(&project.paths());
    std::fs::create_dir_all(file.path().parent().unwrap()).unwrap();
    std::fs::write(file.path(), "version = 7").unwrap();
    let said = rt.state.shell.messages.len();
    command(&mut rt, SAVE);
    wait_until(&mut rt, "it is said", |s| s.shell.messages.len() > said);
    assert_eq!(std::fs::read_to_string(file.path()).unwrap(), "version = 7");
}
