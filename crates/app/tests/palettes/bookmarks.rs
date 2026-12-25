//! The bookmarks through the real program: the keys, the tool window with the lists, the popup, Select In (N39, NV-92,
//! NV-93, NV-94, docs/decisions/0185).

use std::{cell::Cell, rc::Rc};

use super::{
    recent_places::{go_to, places},
    *,
};
use webcyclone_ui::{
    code_preview::beside,
    editor::bookmarks::plugin::WINDOW,
    shell::Focus,
    testing::{click, focused, press_keys, type_text},
};

fn focus_editors(rt: &mut Runtime<State>) {
    rt.update(webcyclone_ui::shell::focus_editors);
    settle(rt, 2);
}

/// Marks a line of a file, from 0, with these keys.
fn mark(rt: &mut Runtime<State>, path: &str, line: u32, keys: &str) {
    go_to(rt, path, line);
    focus_editors(rt);
    press_keys(rt, keys);
    settle(rt, 2);
}

fn tree(s: &State) -> Vec<String> {
    let rows = s.tool_windows.rows(WINDOW).into_iter();
    rows.map(|row| row.trim().to_owned()).collect()
}

/// Waits for the rows of the tool window under the first list, which has the name of the project.
fn until_rows(rt: &mut Runtime<State>, expected: &[&str]) {
    until_rows_are(rt, |s| tree(s).into_iter().skip(1).collect(), expected);
}

/// Whether a plugin asks for something.
fn asks(s: &State, kind: Kind) -> bool {
    let open = s.palettes.open.as_ref();
    open.is_some_and(|open| open.kind == kind)
}

/// The field of a name or of a description: types the text in place of what it has.
fn answer(rt: &mut Runtime<State>, text: &str) {
    wait_until(rt, "the field", |s| asks(s, Kind::Prompt));
    settle(rt, 2);
    press_keys(rt, "cmd-a");
    type_text(rt, text);
    press_keys(rt, "enter");
    settle(rt, 2);
}

/// Goes over the rows to the one with this text.
fn select(rt: &mut Runtime<State>, row: &str) {
    let rows = tree(&rt.state);
    let at = rows.iter().position(|it| it == row);
    let at = at.unwrap_or_else(|| panic!("{row}: {rows:?}"));
    press(rt, Key::Home);
    for _ in 0..at {
        press_keys(rt, "down");
    }
    settle(rt, 2);
}

/// Runs a command of the core, as Find Action does.
pub(super) fn run(rt: &mut Runtime<State>, command: &str) {
    let project = rt.state.project.as_ref().unwrap();
    let runner = &project.runner;
    runner
        .execute_by_person(command.into(), Vec::new())
        .unwrap();
    settle(rt, 3);
}

/// Waits until the code beside the list of a tool window shows this line of a file, from 0, as the place of the row.
pub(super) fn until_code(rt: &mut Runtime<State>, window: &str, path: &str, line: u32) {
    let place = |s: &mut State| {
        let wanted = s.beside.preview(window)?.wanted()?;
        Some((wanted.path.clone(), wanted.range.start.line))
    };
    let is_shown = |s: &mut State| {
        let shown = s.beside.preview(window).and_then(|preview| preview.place());
        shown == Some((path, line as usize))
    };
    for _ in 0..600 {
        settle(rt, 1);
        if place(&mut rt.state) == Some((path.to_owned(), line)) && is_shown(&mut rt.state) {
            return settle(rt, 3);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let tabs: Vec<&str> = rt.state.editor.tabs.iter().map(|tab| &*tab.name).collect();
    let says = format!("the tabs {tabs:?}");
    panic!("{path}:{line}: {:?}, {says}", place(&mut rt.state));
}

/// NV-92, NV-94: F3 marks the line of the caret and a digit with its keys another one; the window has them by what stands
/// in the lines, Enter goes there, a description takes the place of the text, Backspace takes a bookmark away.
#[test]
fn n39_nv94_the_window_has_the_bookmarks() {
    let project = places();
    let mut rt = window(&project);
    mark(&mut rt, "src/one.ts", 10, "f3");
    mark(&mut rt, "src/two.ts", 5, "ctrl-shift-4");
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["const line11 = 11;", "4  const line6 = 6;"]);
    assert_eq!(
        *rt.state.shell.places.focus(),
        Focus::ToolWindow(WINDOW.into())
    );
    select(&mut rt, "const line11 = 11;");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the bookmark", |s| {
        super::place(s) == Some(("src/one.ts".into(), 10))
    });
    press_keys(&mut rt, "ctrl-4");
    wait_until(&mut rt, "the bookmark of the digit", |s| {
        super::place(s) == Some(("src/two.ts".into(), 5))
    });

    press_keys(&mut rt, "cmd-2");
    settle(&mut rt, 2);
    select(&mut rt, "4  const line6 = 6;");
    press_keys(&mut rt, "shift-f6");
    answer(&mut rt, "the sixth");
    until_rows(&mut rt, &["const line11 = 11;", "4  the sixth"]);
    press_keys(&mut rt, "alt-up");
    until_rows(&mut rt, &["4  the sixth", "const line11 = 11;"]);
    select(&mut rt, "4  the sixth");
    press_keys(&mut rt, "backspace");
    until_rows(&mut rt, &["const line11 = 11;"]);
}

/// NV-94: a new list, which becomes the default one, a bookmark that goes to it, and the question before it goes with
/// its bookmarks.
#[test]
fn n39_nv94_the_lists_of_the_person() {
    let project = places();
    let mut rt = window(&project);
    mark(&mut rt, "src/one.ts", 10, "f3");
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["const line11 = 11;"]);
    let run = |rt: &mut Runtime<State>, command: &str| {
        let id = rt.state.tool_windows.selected_element(WINDOW);
        let id = id.map(|id| webcyclone_core::api::commands::Argument::new("element", id));
        let project = rt.state.project.as_ref().unwrap();
        let args = id.into_iter().collect();
        project
            .runner
            .execute_by_person(command.into(), args)
            .unwrap();
        settle(rt, 3);
    };
    run(&mut rt, "bookmarks.new-list");
    answer(&mut rt, "");
    let note = |rt: &mut Runtime<State>, expected: &str| {
        wait_until(rt, expected, |s| {
            let open = s.palettes.open.as_ref();
            open.and_then(|open| open.note.as_deref()) == Some(expected)
        });
    };
    note(&mut rt, "Type a name");
    // The first list has the name of the project.
    let taken = tree(&rt.state)[0].clone();
    answer(&mut rt, &taken);
    note(&mut rt, "There is a list with this name");
    answer(&mut rt, "Later");
    until_rows(&mut rt, &["const line11 = 11;", "Later"]);
    select(&mut rt, "const line11 = 11;");
    run(&mut rt, "bookmarks.move-to");
    wait_until(&mut rt, "the lists", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.kind == Kind::PickList && open.rows.len() == 1)
    });
    assert_eq!(rows(&rt), ["Later"]);
    press_keys(&mut rt, "enter");
    until_rows(&mut rt, &["Later", "const line11 = 11;"]);
    select(&mut rt, "Later");
    run(&mut rt, "bookmarks.make-default");
    mark(&mut rt, "src/two.ts", 0, "f3");
    until_rows(
        &mut rt,
        &["Later", "const line11 = 11;", "const line1 = 1;"],
    );
    press_keys(&mut rt, "cmd-2");
    settle(&mut rt, 2);
    select(&mut rt, "Later");
    press_keys(&mut rt, "backspace");
    wait_until(&mut rt, "the question", |s| asks(s, Kind::Confirm));
    let project = rt.state.project.as_ref().unwrap();
    assert_eq!(project.bookmarks.bookmarks.lock().all().count(), 2);
    // Cancel is first.
    assert_eq!(rows(&rt), ["Cancel", "Delete"]);
    press_keys(&mut rt, "down enter");
    wait_until(&mut rt, "the list is gone", |s| tree(s).len() == 1);
}

/// NV-93: the popup has every bookmark with its place, a digit finds its own, Enter goes there; Select In shows the file
/// among the bookmarks, when it has one.
#[test]
fn n39_nv93_the_popup_and_select_in() {
    let project = places();
    let mut rt = window(&project);
    mark(&mut rt, "src/one.ts", 10, "f3");
    mark(&mut rt, "src/two.ts", 5, "ctrl-shift-4");
    go_to(&mut rt, "src/three.ts", 0);
    focus_editors(&mut rt);
    press_keys(&mut rt, "cmd-f3");
    wait_until(&mut rt, "the popup", |s| {
        let open = s.palettes.open.as_ref();
        open.is_some_and(|open| open.kind == Kind::PickList && open.rows.len() == 2)
    });
    assert_eq!(rows(&rt), ["const line11 = 11;", "4  const line6 = 6;"]);
    let details = rt.state.palettes.open.iter().flat_map(|open| &open.rows);
    let details: Vec<_> = details.map(|row| row.detail.clone().unwrap()).collect();
    assert_eq!(details, ["src/one.ts:11", "src/two.ts:6"]);
    press_keys(&mut rt, "down enter");
    wait_until(&mut rt, "the bookmark", |s| {
        super::place(s) == Some(("src/two.ts".into(), 5))
    });

    focus_editors(&mut rt);
    press_keys(&mut rt, "alt-f1");
    settle(&mut rt, 2);
    type_text(&mut rt, "bookmarks");
    assert_eq!(rows(&rt), ["Bookmarks"]);
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the bookmark is selected", |s| {
        let project = s.project.as_ref().unwrap();
        let bookmarks = project.bookmarks.bookmarks.lock();
        let own = bookmarks
            .signed('4')
            .map(|it| format!("bookmark-{}", it.id));
        s.tool_windows.selected_element(WINDOW) == own
    });
}

/// NV-92: a run after this one has the bookmarks, and a file that got another name keeps its own.
#[test]
fn n39_nv92_the_bookmarks_survive_a_restart() {
    let project = places();
    {
        let mut rt = window(&project);
        mark(&mut rt, "src/one.ts", 10, "f3");
        mark(&mut rt, "src/two.ts", 5, "ctrl-shift-4");
        rt.update(|s, _| {
            let project = s.project.as_ref().unwrap();
            let args = [("path", "src/two.ts"), ("to", "src/four.ts")];
            let args = args
                .map(|(name, value)| webcyclone_core::api::commands::Argument::new(name, value));
            let run = project
                .runner
                .execute_by_person("editor.move-file".into(), args.into());
            run.unwrap();
        });
        wait_until(&mut rt, "the new name", |s| {
            let project = s.project.as_ref().unwrap();
            let bookmarks = project.bookmarks.bookmarks.lock();
            bookmarks
                .signed('4')
                .is_some_and(|it| it.path == "src/four.ts")
        });
        let host = rt.state.project.as_ref().unwrap().bookmarks.host.clone();
        settle(&mut rt, 3);
        let store = webcyclone_core::api::storage::Store::Project;
        let (sender, written) = async_channel::bounded(1);
        let runtime = rt.state.project.as_ref().unwrap().runtime.clone();
        runtime.spawn(Box::pin(async move {
            let _ = sender.try_send(host.storage.flush(store).await);
        }));
        wait_until(&mut rt, "the disk has them", |_| {
            matches!(written.try_recv(), Ok(Ok(())))
        });
    }
    let mut rt = window(&project);
    wait_until(&mut rt, "the bookmarks of the last run", |s| {
        let project = s.project.as_ref().unwrap();
        let bookmarks = project.bookmarks.bookmarks.lock();
        let all = bookmarks
            .all()
            .map(|it| (it.path.clone(), it.line, it.sign));
        all.collect::<Vec<_>>()
            == [
                ("src/one.ts".to_owned(), 10, None),
                ("src/four.ts".to_owned(), 5, Some('4')),
            ]
    });
    focus_editors(&mut rt);
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["const line11 = 11;", "4  const line6 = 6;"]);
}

/// NV-94: the code of the selected bookmark is beside the list, without a tab; the editors follow the list when the
/// person wants it. Next and Previous Occurrence go through the bookmarks from the editor.
#[test]
fn n39_nv94_the_code_is_beside_the_bookmarks() {
    let project = places();
    let mut rt = window(&project);
    mark(&mut rt, "src/one.ts", 10, "f3");
    mark(&mut rt, "src/two.ts", 5, "f3");
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["const line11 = 11;", "const line6 = 6;"]);
    let was = super::place(&rt.state);
    select(&mut rt, "const line11 = 11;");
    run(&mut rt, beside::SHOW);
    until_code(&mut rt, WINDOW, "src/one.ts", 10);
    select(&mut rt, "const line6 = 6;");
    until_code(&mut rt, WINDOW, "src/two.ts", 5);
    assert_eq!(super::place(&rt.state), was, "the editors stay");

    run(&mut rt, beside::AUTOSCROLL);
    select(&mut rt, "const line11 = 11;");
    wait_until(&mut rt, "the editors follow", |s| {
        super::place(s) == Some(("src/one.ts".into(), 10))
    });
    run(&mut rt, beside::AUTOSCROLL);

    focus_editors(&mut rt);
    press_keys(&mut rt, "alt-cmd-down");
    wait_until(&mut rt, "the next bookmark", |s| {
        super::place(s) == Some(("src/two.ts".into(), 5))
    });
    press_keys(&mut rt, "alt-cmd-up");
    wait_until(&mut rt, "the one before it", |s| {
        super::place(s) == Some(("src/one.ts".into(), 10))
    });
}

/// NV-92: what is typed in the code beside the list moves the bookmarks of a file without a tab, the list says what
/// stands in their lines now, and the caret stays where the person types.
#[test]
fn n39_nv92_the_bookmarks_go_with_the_code_beside_them() {
    let project = places();
    let mut rt = window(&project);
    mark(&mut rt, "src/one.ts", 10, "f3");
    press_keys(&mut rt, "cmd-w");
    wait_until(&mut rt, "no tab", |s| s.editor.tabs.is_empty());
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["const line11 = 11;"]);
    select(&mut rt, "const line11 = 11;");
    run(&mut rt, beside::SHOW);
    until_code(&mut rt, WINDOW, "src/one.ts", 10);
    // The text is higher than what is in sight of it: the middle of the text may be out of the window.
    click(&mut rt, "bookmarks-preview-scroll");
    settle(&mut rt, 2);
    let is_in_the_code = Rc::new(Cell::new(false));
    let seen = is_in_the_code.clone();
    rt.update(move |_, tx| seen.set(tx.focus_within("bookmarks-preview-text")));
    assert!(is_in_the_code.get(), "{:?}", focused(&mut rt));
    press_keys(&mut rt, "cmd-up");
    type_text(&mut rt, "// new");
    press_keys(&mut rt, "enter");
    until_code(&mut rt, WINDOW, "src/one.ts", 11);
    until_rows(&mut rt, &["const line11 = 11;"]);
    type_text(&mut rt, "// here ");
    let text = |rt: &mut Runtime<State>| {
        let preview = rt.state.beside.preview(WINDOW).unwrap();
        preview.text().unwrap().to_owned()
    };
    assert!(text(&mut rt).starts_with("// new\n// here const line1 = 1;"));

    for _ in 0..10 {
        press_keys(&mut rt, "down");
    }
    press_keys(&mut rt, "cmd-right");
    type_text(&mut rt, " // eleven");
    until_rows(&mut rt, &["const line11 = 11; // eleven"]);
    assert!(rt.state.editor.tabs.is_empty(), "no tab was opened");

    // Somebody else changed the file: what is typed is not written, and the bookmark stays where it was.
    press_keys(&mut rt, "cmd-up");
    type_text(&mut rt, "// lost");
    press_keys(&mut rt, "enter");
    let file = project.root().join("src/one.ts");
    let changed = std::fs::read_to_string(&file).unwrap() + "// of somebody\n";
    std::fs::write(&file, &changed).unwrap();
    wait_until(&mut rt, "what is said", |s| {
        webcyclone_ui::shell::cards::lines(&s.shell.messages).contains("src/one.ts")
    });
    until_code(&mut rt, WINDOW, "src/one.ts", 11);
    assert_eq!(text(&mut rt), changed);
}

/// N54, NV-95: F3 on a row of the window Project marks the file or the folder, F3 again takes the bookmark off; Enter in
/// the window Bookmarks opens the file and shows the folder in the project.
#[test]
fn n54_nv95_a_row_of_the_project_has_a_bookmark() {
    const PROJECT: &str = "project-tree.project";
    let project = places();
    let mut rt = window(&project);
    go_to(&mut rt, "src/two.ts", 7);
    let show = |rt: &mut Runtime<State>, path: &str| {
        let args = vec![webcyclone_core::api::commands::Argument::new("path", path)];
        let project = rt.state.project.as_ref().unwrap();
        let runner = &project.runner;
        runner
            .execute_by_person("project-tree.select-path".into(), args)
            .unwrap();
        wait_until(rt, path, |s| {
            s.tool_windows.selected_element(PROJECT).as_deref() == Some(path)
        });
        settle(rt, 3);
    };
    for path in ["src/one.ts", "src", "src/two.ts", "src/one.ts"] {
        show(&mut rt, path);
        press_keys(&mut rt, "f3");
        settle(&mut rt, 2);
    }
    let marked = |s: &State| -> Vec<String> {
        let project = s.project.as_ref().unwrap();
        let bookmarks = project.bookmarks.bookmarks.lock();
        bookmarks.all().map(|it| it.path.clone()).collect()
    };
    wait_until(&mut rt, "the bookmarks", |s| {
        marked(s) == ["src", "src/two.ts"]
    });
    press_keys(&mut rt, "cmd-2");
    until_rows(&mut rt, &["src", "two.ts"]);
    select(&mut rt, "two.ts");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the file, where its caret was", |s| {
        super::place(s) == Some(("src/two.ts".into(), 7))
    });
    show(&mut rt, "src/three.ts");
    press_keys(&mut rt, "cmd-2");
    settle(&mut rt, 2);
    select(&mut rt, "src");
    press_keys(&mut rt, "enter");
    wait_until(&mut rt, "the folder", |s| {
        s.tool_windows.selected_element(PROJECT).as_deref() == Some("src")
    });
}
