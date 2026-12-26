//! The set of windows as the person opens and closes projects (UI-8, UI-9).

use super::*;
use crate::editor::visits::{Visit, Watch};

/// UI-8, RU-2: without a project there is one window that says so, with Open Project… and Recent Projects; the project
/// the person chooses opens in a window of its own, in front, and the window without a project goes. The project is the
/// first of the recent ones.
#[test]
fn rs3_ui8_the_window_without_a_project_opens_the_first_one() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.windows.len(), 1);
    assert_eq!(desk.front().kind, WindowKind::Welcome);
    assert_eq!(desk.front_title(), "WebCyclone");
    let says = element_text(&desk.front().rt, WELCOME_ID).expect("the window without a project");
    for text in [
        "No project is open",
        "Open Project…",
        "No project was opened yet",
    ] {
        assert!(says.contains(text), "{text}: {says}");
    }
    // The person changes their mind.
    click(&mut desk.front().rt, WELCOME_OPEN_ID);
    desk.choose(None);
    desk.settle(10);
    assert_eq!(desk.windows.len(), 1);

    click(&mut desk.front().rt, WELCOME_OPEN_ID);
    desk.choose(Some(a.root()));
    desk.wait("the project is open", |desk| {
        desk.windows.len() == 1 && desk.roots().len() == 1
    });
    assert!(!desk.has_welcome());
    assert_eq!(desk.front_title(), "a");
    let project = desk.front().rt.state.project.as_ref();
    assert_eq!(project.expect("the project").root, a.root());
    desk.wait("the recent ones", |_| person.recent() == [a.root()]);
}

/// UI-8: a dialog that cannot be shown says so in the window, with another way to open a project, and the button asks
/// again. Before, the button did nothing at all.
#[test]
fn rs3_ui8_a_dialog_that_cannot_be_shown_says_so() {
    let person = Person::new();
    let mut desk = Desk::start(&person, None);
    click(&mut desk.front().rt, WELCOME_OPEN_ID);
    assert!(desk.front().rt.file_dialog().is_some(), "it is asked for");
    desk.front().rt.refuse_file_dialog("no dialogs here");
    desk.wait("the message", |desk| !messages(&desk.front().rt).is_empty());
    let said = messages(&desk.front().rt).join("\n");
    for text in ["no dialogs here", "open -a WebCyclone"] {
        assert!(said.contains(text), "{text}: {said}");
    }
    click(&mut desk.front().rt, WELCOME_OPEN_ID);
    assert!(desk.front().rt.file_dialog().is_some(), "it asks again");
}

/// UI-8: one dialog of the system at a time, also when another window asks for a second one.
#[test]
fn rs3_ui8_open_project_asks_for_one_directory_at_a_time() {
    let person = Person::new();
    let [a, b, c] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.run(OPEN_PROJECT);
    assert!(desk.front().rt.file_dialog().is_some());
    let first = desk.key_of(a.root());
    desk.focus(&first);
    desk.run(OPEN_PROJECT);
    assert!(desk.front().rt.file_dialog().is_none(), "one is open");
    let second = desk.key_of(b.root());
    desk.focus(&second);
    desk.choose(Some(c.root()));
    desk.wait("the third project", |desk| desk.roots().len() == 3);
    desk.run(OPEN_PROJECT);
    assert!(desk.front().rt.file_dialog().is_some(), "and the next one");
}

/// UI-8: a directory is one project whatever it is called: opened again by its path, by a symbolic link or by the
/// system, its window comes to the front and nothing opens twice.
#[test]
fn rs3_ui8_the_same_directory_brings_its_project_to_the_front_by_every_way() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    assert_eq!(desk.windows.len(), 2);
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("link");
    std::os::unix::fs::symlink(a.root(), &link).unwrap();
    let in_b = desk.key_of(b.root());
    let dotted = a.root().join("../a/.");
    for path in [a.root().to_owned(), link, dotted] {
        desk.focus(&in_b);
        desk.open(&path);
        assert_eq!(desk.front_title(), "a", "{}", path.display());
        assert_eq!(desk.windows.len(), 2);
    }
    desk.focus(&in_b);
    let sent = [a.root().to_owned()];
    desk.front()
        .rt
        .update(move |s, _| opened_by_the_system(s, &sent));
    desk.wait("the project in front", |desk| desk.front_title() == "a");
    assert_eq!(desk.windows.len(), 2);
}

/// UI-8: what is not there opens nothing, nor does what is neither a file nor a directory: the window in front says so
/// and what to do.
#[test]
fn rs3_ui8_what_is_no_directory_is_told_and_opens_nothing() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    let sent = [a.root().join("nothing")];
    let file = a.root().join("f.ts");
    desk.front().rt.update(move |s, _| {
        let program = s.projects.program.clone().expect("the program");
        program.open_directory(file);
        opened_by_the_system(s, &sent);
    });
    desk.wait("both are told", |desk| {
        messages(&desk.front().rt).len() == 2
    });
    let said = messages(&desk.front().rt).join("\n");
    for text in [
        "it is not a directory",
        "there is no such file or directory",
        "a project opens by its directory",
    ] {
        assert!(said.contains(text), "{text}: {said}");
    }
    assert_eq!(desk.windows.len(), 1);
}

/// G26: the command that a plugin gives a directory: it opens as a project, once.
#[test]
fn g26_a_directory_opens_by_its_path() {
    let person = Person::new();
    let (a, b) = (Directory::new("a"), Directory::new("b"));
    let mut desk = Desk::start(&person, Some(a.root()));
    let path = b.root().to_str().expect("the path is a text").to_owned();
    for back in [false, true] {
        if back {
            let in_a = desk.key_of(a.root());
            desk.focus(&in_a);
        }
        let path = vec![webcyclone_core::api::commands::Argument::new(
            "path",
            path.as_str(),
        )];
        desk.run_with(OPEN_DIRECTORY, path);
        desk.wait("the other project", |desk| desk.front_title() == "b");
    }
    assert_eq!(desk.windows.len(), 2);
}

/// Opens a path from outside the windows, as the command of a terminal does.
fn from_outside(desk: &mut Desk, path: PathBuf, place: Option<Position>) {
    let front = &mut desk.front().rt;
    let outside = Outside {
        place,
        ..Outside::new(path)
    };
    front.update(move |s, _| open_from_outside(s, vec![outside]));
}

/// The tab in front of the window in front, with its caret.
fn in_front(desk: &mut Desk) -> (String, Option<(String, Position)>) {
    let title = desk.front_title();
    let (tabs, front) = tabs(&desk.front().rt);
    let tab = tabs.into_iter().find(|tab| Some(&tab.0) == front.as_ref());
    (title, tab)
}

fn wait_for(desk: &mut Desk, title: &str, file: &str, (line, character): (u32, u32)) {
    let tab = (file.to_owned(), Position::new(line, character));
    let expected = (title.to_owned(), Some(tab));
    desk.wait(&format!("{expected:?}"), |desk| in_front(desk) == expected);
}

/// U20, UI-175: a file from outside opens in the window of its project, which comes to the front, with the caret at the
/// place that was named; an open file only moves its caret. A file of no open project opens in the project in front.
#[test]
fn u20_ui175_a_file_from_outside_opens_in_its_project() {
    let person = Person::new();
    let [a, b, _] = three();
    let other = Directory::new("other").file("notes.md", "one\ntwo\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    assert_eq!(desk.front_title(), "b");

    from_outside(&mut desk, a.root().join("f.ts"), Some(Position::new(1, 4)));
    wait_for(&mut desk, "a", "f.ts", (1, 4));
    from_outside(&mut desk, a.root().join("f.ts"), Some(Position::new(2, 0)));
    wait_for(&mut desk, "a", "f.ts", (2, 0));
    // Without a place the caret stays.
    from_outside(&mut desk, b.root().join("f.ts"), None);
    wait_for(&mut desk, "b", "f.ts", (0, 0));
    from_outside(&mut desk, a.root().join("f.ts"), None);
    wait_for(&mut desk, "a", "f.ts", (2, 0));

    let notes = other.root().join("notes.md").canonicalize().unwrap();
    from_outside(&mut desk, notes.clone(), Some(Position::new(1, 1)));
    wait_for(&mut desk, "a", &notes.to_string_lossy(), (1, 1));
    assert_eq!(desk.windows.len(), 2, "no project opened");

    from_outside(&mut desk, b.root().to_owned(), None);
    desk.wait("a directory is a project", |desk| desk.front_title() == "b");
    assert_eq!(desk.windows.len(), 2);
}

/// U20: without a project the repository of the file opens with the file.
#[test]
fn u20_a_file_without_a_project_opens_with_its_directory() {
    let person = Person::new();
    let shop = Directory::new("shop")
        .file(".git/HEAD", "ref: refs/heads/main\n")
        .file("src/deep/f.ts", "let a;\nlet b;\n");
    let mut desk = Desk::start(&person, None);
    let file = shop.root().join("src/deep/f.ts");
    from_outside(&mut desk, file, Some(Position::new(1, 2)));
    wait_for(&mut desk, "shop", "src/deep/f.ts", (1, 2));
    assert_eq!(desk.windows.len(), 1);
}

/// U20, REL-3: a file of a project that waits puts the project together and opens after its tabs, in front of them.
#[test]
fn u20_rel3_a_file_opens_after_the_tabs_of_a_project_that_waits() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let b = Directory::new("b")
        .file("f.ts", "let a;\nlet b;\n")
        .file("g.ts", "let c;\nlet d;\n");
    let mut desk = Desk::start(&person, Some(b.root()));
    desk.open_file("f.ts");
    desk.open(a.root());
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the project in front", |desk| desk.front_title() == "a");
    assert_eq!(desk.built().iter().filter(|built| **built).count(), 1);
    from_outside(&mut desk, b.root().join("g.ts"), Some(Position::new(1, 3)));
    wait_for(&mut desk, "b", "g.ts", (1, 3));
    let (tabs, _) = tabs(&desk.front().rt);
    let names: Vec<&str> = tabs.iter().map(|tab| tab.0.as_str()).collect();
    assert_eq!(names, ["f.ts", "g.ts"]);
}

/// Opens a path from a terminal in the directory `near`, for a command that waits.
fn visit(desk: &mut Desk, path: PathBuf, near: &Path) -> Watch {
    let (visit, watch) = Visit::new();
    let outside = Outside {
        near: Some(near.to_owned()),
        visit: Some(visit),
        ..Outside::new(path)
    };
    let front = &mut desk.front().rt;
    front.update(move |s, _| open_from_outside(s, vec![outside]));
    watch
}

fn close_the_tab(desk: &mut Desk) {
    desk.front().rt.update(|s, _| {
        let front = s.editor.front().expect("a tab").id;
        editor::ask_to_close(&mut s.editor, front);
    });
}

/// U49, UI-176: a command of a terminal waits until the tab of its file closes, also for a file that was open already;
/// a file that is in no open project opens in the one the terminal is in, not in the one in front.
#[test]
fn u49_ui176_a_command_waits_until_the_tab_closes() {
    let person = Person::new();
    let [a, b, _] = three();
    let other = Directory::new("other").file("message", "one\ntwo\n");
    let message = other.root().join("message").canonicalize().unwrap();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let watch = visit(&mut desk, message.clone(), a.root());
    wait_for(&mut desk, "a", &message.to_string_lossy(), (0, 0));
    desk.settle(30);
    assert!(watch.lasts());
    let again = visit(&mut desk, message.clone(), b.root());
    wait_for(&mut desk, "b", &message.to_string_lossy(), (0, 0));
    close_the_tab(&mut desk);
    desk.wait("the end of the second one", |_| !again.lasts());
    assert!(watch.lasts(), "its tab is in the other window");

    let open = visit(&mut desk, a.root().join("f.ts"), b.root());
    wait_for(&mut desk, "a", "f.ts", (0, 0));
    let twice = visit(&mut desk, a.root().join("f.ts"), b.root());
    desk.settle(30);
    assert!(open.lasts() && twice.lasts());
    close_the_tab(&mut desk);
    desk.wait("the end of both", |_| !open.lasts() && !twice.lasts());
    assert!(watch.lasts());
    let key = desk.key_of(a.root());
    desk.closed(&key);
    desk.wait("the window is closed", |_| !watch.lasts());
    for watch in [watch, again, open, twice] {
        assert_eq!(watch.failed(), None);
    }
}

/// U49: a command that waits for a directory waits for its project; what does not open is over at once, with the reason.
#[test]
fn u49_a_command_waits_for_a_project_and_not_for_what_is_not_there() {
    let person = Person::new();
    let [a, b, _] = three();
    let binary = Directory::new("binary");
    std::fs::write(binary.root().join("f.bin"), [0, 159, 146, 150]).unwrap();
    let mut desk = Desk::start(&person, Some(a.root()));
    let watch = visit(&mut desk, b.root().to_owned(), a.root());
    desk.wait("the project", |desk| desk.front_title() == "b");
    desk.settle(30);
    assert!(watch.lasts());
    let key = desk.key_of(b.root());
    desk.closed(&key);
    desk.wait("the project is closed", |_| !watch.lasts());
    assert_eq!(watch.failed(), None);

    for path in [a.root().join("gone.ts"), binary.root().join("f.bin")] {
        let watch = visit(&mut desk, path, a.root());
        desk.wait("it does not open", |_| !watch.lasts());
        assert!(watch.failed().is_some());
    }
}

/// UI-8: namesakes have the name of the directory above in their titles, while both are open.
#[test]
fn rs3_ui8_namesakes_are_told_apart_by_the_directory_above() {
    let person = Person::new();
    let place = Directory::new("place")
        .file("x/app/f.ts", "\n")
        .file("y/app/f.ts", "\n");
    let (x, y) = (place.root().join("x/app"), place.root().join("y/app"));
    let mut desk = Desk::start(&person, Some(&x));
    assert_eq!(desk.titles(), ["app"]);
    desk.open(&y);
    assert_eq!(desk.titles(), ["app — x", "app — y"]);
    // The windows say it, and the button of the project.
    let in_x = desk.key_of(&x);
    assert_eq!(desk.window(&in_x).rt.window_title(), Some("app — x"));
    let button = element_text(&desk.window(&in_x).rt, crate::switcher::BUTTON_ID).unwrap();
    assert!(button.contains("app — x"), "{button}");
    desk.run(CLOSE_PROJECT);
    assert_eq!(desk.titles(), ["app"]);
    assert_eq!(desk.window(&in_x).rt.window_title(), Some("app"));
}

/// UI-8: Next and Previous Project go round the projects in the order they were opened; with one project they do
/// nothing.
#[test]
fn rs3_ui8_next_and_previous_project_go_round() {
    let person = Person::new();
    let projects = three();
    let mut desk = Desk::start(&person, Some(projects[0].root()));
    desk.run(NEXT_PROJECT);
    assert_eq!(desk.front_title(), "a");
    desk.open(projects[1].root());
    desk.open(projects[2].root());
    let mut seen = Vec::new();
    for command in [NEXT_PROJECT, NEXT_PROJECT, NEXT_PROJECT, PREVIOUS_PROJECT] {
        desk.run(command);
        seen.push(desk.front_title());
    }
    assert_eq!(seen, ["a", "b", "c", "b"]);
}

/// UI-8, UI-9: Close Project closes the window of its project; the last one leaves the window without a project, which
/// has the closed ones among the recent, and the program goes on.
#[test]
fn rs3_ui8_the_last_project_closed_leaves_the_window_without_a_project() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.run(CLOSE_PROJECT);
    assert_eq!(desk.titles(), ["a"]);
    assert!(!desk.has_welcome(), "a project is open");
    let last = desk.key_of(a.root());
    assert!(desk.press_close(&last), "the button of the window");
    assert_eq!(desk.titles(), Vec::<String>::new());
    assert_eq!(desk.windows.len(), 1);
    assert!(desk.has_welcome());
    // The person closes that window too: the program goes on, and the Dock brings it back.
    assert!(desk.press_close(WELCOME));
    assert!(!desk.program.has_windows());
    desk.program.reopen();
    desk.frame();
    assert_eq!(desk.windows.len(), 1);
    assert!(desk.has_welcome());
    desk.run(RECENT_PROJECTS);
    let rows = desk.front().rt.state.switcher.labels();
    // Open… is a button of the window.
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[0], "# Recent Projects", "{rows:?}");
    // The last one opened first.
    assert!(rows[1].starts_with("b "), "{rows:?}");
    assert!(rows[2].starts_with("a "), "{rows:?}");
}

/// U41, UI-8: Close Other Projects leaves the window it was asked from, Close All Projects none; the program goes on with
/// the window without a project.
#[test]
fn u41_ui8_all_projects_close_or_all_the_others() {
    let person = Person::new();
    let [a, b, c] = ["a", "b", "c"].map(Directory::new);
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open(c.root());
    desk.choose_in_the_menu(CLOSE_OTHERS);
    desk.settle(20);
    assert_eq!(desk.roots(), [c.root()]);
    desk.open(a.root());
    desk.choose_in_the_menu(CLOSE_ALL);
    desk.settle(20);
    assert!(desk.roots().is_empty() && desk.has_welcome());
    desk.quit();
}

/// UI-8: while no window is in front the menu brings the project nearest to the front there and runs the command in it;
/// without any project Recent Projects opens the window without one.
#[test]
fn rs3_ui8_the_menu_without_a_window_goes_to_the_project_nearest_to_the_front() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let first = desk.key_of(a.root());
    desk.focus(&first);
    desk.go_behind();
    desk.program.run_without_window(RECENT_PROJECTS);
    desk.settle(3);
    assert_eq!(desk.front_title(), "a", "the one that was there last");
    assert!(desk.front().rt.state.switcher.is_open());
    let second = desk.key_of(b.root());
    desk.press_close(&second);
    desk.press_close(&first);
    desk.press_close(WELCOME);
    desk.program.run_without_window(RECENT_PROJECTS);
    desk.settle(3);
    assert!(desk.front().rt.state.switcher.is_open());
    assert_eq!(desk.front().kind, WindowKind::Welcome);
}

/// UI-8, AR-7: what the person does in one project changes nothing in another: its tabs, its settings of the project; a
/// setting of the person is every project's.
#[test]
fn rs3_ui8_a_setting_of_the_person_is_every_projects_and_one_of_a_project_its_own() {
    use webcyclone_core::{SettingsLayer, api::settings::Settings as _};
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    let size = |desk: &mut Desk, root: &Path| {
        let window = desk.project(root);
        let settings = &window.rt.state.project.as_ref().unwrap().settings;
        let value = settings.get("editor.font-size".into());
        format!("{value:?}")
    };
    let set = |desk: &mut Desk, layer, value: f64| {
        let window = desk.front();
        let settings = &window.rt.state.project.as_ref().unwrap().settings;
        drop(settings.set(layer, "editor.font-size", value).unwrap());
    };
    set(&mut desk, SettingsLayer::User, 17.);
    desk.wait("the other project hears it", |desk| {
        size(desk, a.root()).contains("17") && size(desk, b.root()).contains("17")
    });
    set(&mut desk, SettingsLayer::Project, 21.);
    desk.wait("the project has its own", |desk| {
        size(desk, b.root()).contains("21")
    });
    desk.settle(20);
    assert!(size(&mut desk, a.root()).contains("17"));
    assert_eq!(tabs(&desk.project(b.root()).rt).0.len(), 1);
    assert_eq!(tabs(&desk.project(a.root()).rt).0.len(), 0);
}

/// UI-8, REL-1: a project whose window closed is gone from the memory of the process — its registry, its documents —, and
/// the projects that stay work.
#[test]
fn rs3_ui8_rel1_a_closed_project_leaves_nothing() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    let project = desk.front().rt.state.project.as_ref().unwrap();
    let (services, paths) = (Arc::downgrade(&project.own), Arc::downgrade(&project.paths));
    let window = desk.key_of(b.root());
    assert!(!desk.menu(&window).is_empty());
    desk.run(CLOSE_PROJECT);
    desk.wait("nothing holds the project", |_| {
        services.strong_count() == 0 && paths.strong_count() == 0
    });
    assert!(
        desk.menu(&window).is_empty(),
        "nor the windows of the system"
    );
    desk.open_file("f.ts");
    assert_eq!(desk.front_title(), "a");
}

/// UI-8: the row of the tabs of the system is there while two projects are tabs of one window, and only then: a window
/// the person took out of the tabs has none.
#[test]
fn rs3_ui8_the_window_has_room_for_the_tabs_of_the_system() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root())).with_tabs();
    let height = |window: &Window| {
        let rows = window.rt.elements().into_iter();
        let mut rows = rows.filter(|element| element.key.as_deref() == Some("system-tabs"));
        rows.next().map(|row| row.rect[3])
    };
    desk.settle(2);
    assert_eq!(height(desk.front()), None, "one project has no tabs");
    desk.open(b.root());
    desk.settle(60);
    for root in [a.root(), b.root()] {
        assert_eq!(height(desk.project(root)), Some(TAB_BAR));
    }
    let (first, second) = (desk.key_of(a.root()), desk.key_of(b.root()));
    desk.place(&first, [0., 0., 1000., 700.]);
    desk.place(&second, [0., 0., 1000., 700.]);
    desk.settle(60);
    assert_eq!(height(desk.window(&first)), Some(TAB_BAR));
    // The person drags a tab out.
    desk.place(&second, [300., 200., 1000., 700.]);
    desk.settle(60);
    for key in [&first, &second] {
        assert_eq!(height(desk.window(key)), None);
    }
}

/// UI-8: every window has the menu of what can be done in it, with the keys of the keymap of the person.
#[test]
fn rs3_ui8_the_menu_follows_the_window_and_the_keymap() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start(&person, None);
    desk.settle(2);
    let find = |desk: &Desk, key: &str, wanted: &str| {
        let item = menu::find(&desk.menu(key), wanted)?;
        Some((item.is_enabled, item.keys.is_some()))
    };
    assert_eq!(find(&desk, WELCOME, OPEN_PROJECT), Some((true, true)));
    let closes = find(&desk, WELCOME, CLOSE_PROJECT);
    assert!(closes.is_none_or(|(is_enabled, _)| !is_enabled));
    desk.open(a.root());
    let key = desk.key_of(a.root());
    assert_eq!(find(&desk, &key, CLOSE_PROJECT), Some((true, false)));
    let bound = format!("[[bindings]]\ncommand = \"{CLOSE_PROJECT}\"\nkeys = \"ctrl-alt-w\"\n");
    std::fs::write(person.paths().keymap(), bound).unwrap();
    desk.wait("the menu shows the new keys", |desk| {
        find(desk, &key, CLOSE_PROJECT) == Some((true, true))
    });
    // The system knows no keys of two strokes.
    let bound = format!("[[bindings]]\ncommand = \"{CLOSE_PROJECT}\"\nkeys = \"ctrl-k ctrl-w\"\n");
    std::fs::write(person.paths().keymap(), bound).unwrap();
    desk.wait("the menu shows no chord", |desk| {
        find(desk, &key, CLOSE_PROJECT) == Some((true, false))
    });
}

/// U41: the last projects in the menu of a window are the other ones, not its own.
#[test]
fn u41_the_menu_of_a_window_has_the_other_projects() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    let key = desk.key_of(b.root());
    desk.wait("the other project", |desk| {
        let paths = menu::paths(&desk.menu(&key));
        let recent = paths
            .iter()
            .filter_map(|path| path.strip_prefix("File > Recent Projects > "));
        recent.take_while(|title| *title != "-").eq(["a"])
    });
}

/// U42: a change that no item shows does not set the menu again: the system would close the one the person has open.
#[test]
fn u42_the_menu_is_set_when_it_changes() {
    let (person, a) = (Person::new(), Directory::new("a").file("f.ts", "let a;\n"));
    let mut desk = Desk::start(&person, Some(a.root()));
    let key = desk.key_of(a.root());
    desk.wait("the menu is there", |desk| !desk.menu(&key).is_empty());
    desk.settle(20);
    desk.forget_the_menu(&key);
    desk.front()
        .rt
        .update(|s, _| crate::abbreviations::give(s, "editor.save-all", "zz"));
    desk.settle(20);
    assert!(desk.menu(&key).is_empty(), "nothing of it changed");
    desk.fill_the_screen(true);
    desk.wait("the menu is another one", |desk| {
        !desk.menu(&key).is_empty()
    });
}

/// RS-12, UI-8: the menu of a window that fills the screen has the item that leaves it, and the other one after that.
#[test]
fn rs12_ui8_the_menu_says_what_the_full_screen_does() {
    let (person, a) = (Person::new(), Directory::new("a").file("f.ts", "let a;\n"));
    let mut desk = Desk::start(&person, Some(a.root()));
    let key = desk.key_of(a.root());
    let says = |desk: &Desk, wanted: &str| {
        let paths = menu::paths(&desk.menu(&key));
        paths.contains(&format!("View > Appearance > {wanted}"))
    };
    let (enter, exit) = ("Enter Full Screen", "Exit Full Screen");
    desk.wait("the menu is there", |desk| says(desk, enter));
    assert!(!says(&desk, exit));
    for (is_full, shown, hidden) in [(true, exit, enter), (false, enter, exit)] {
        desk.fill_the_screen(is_full);
        desk.wait("the menu follows the window", |desk| says(desk, shown));
        assert!(!says(&desk, hidden));
    }
}

/// UI-8, RU-6: windows at rest ask for no frame: neither the look at how the project is nor the news of the other windows
/// go on for ever.
#[test]
fn rs3_ru6_windows_at_rest_stay_at_rest() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    // The caret goes to the title: a caret in a text blinks.
    desk.go_behind();
    desk.wait("the set is written", |_| person.set().exists());
    let rests = |desk: &mut Desk| {
        let windows = desk.windows.iter_mut();
        windows.filter_map(|window| window.rt.next_wake()).count() == 0
    };
    // The news of the last write come from a thread.
    desk.wait("every window is at rest", rests);
    std::thread::sleep(Duration::from_millis(100));
    desk.wait("and again after the news", rests);
    // Something happens later, such as a pointer over the window: one look and no more. On the screen a window has a
    // frame only when it asked for one.
    let looks = |desk: &mut Desk| !rests(desk);
    assert!((0..60).any(|_| {
        desk.frame();
        looks(&mut desk)
    }));
    let mut frames = 0;
    while let Some((window, wake)) = desk
        .windows
        .iter_mut()
        .find_map(|window| window.rt.next_wake().map(|wake| (window, wake)))
    {
        window.rt.frame(wake.as_secs_f64());
        frames += 1;
        assert!(frames < 10, "the frames go on");
    }
}
