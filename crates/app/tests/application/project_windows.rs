//! UI-8, step 2 of stage 2a: the windows of the projects (docs/decisions/0040). Open Project…, Recent
//! Projects, Close Project, Next and Previous Project; the same directory a second time; the window without a
//! project; the directories the system sends, at the start and while the application runs.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, TestAppContext, VisualTestContext,
    component::Theme as KitTheme, test::TestWindowExt as _,
};
use webcyclone_app::{
    CLOSE_PROJECT, Launching, NEXT_PROJECT, OPEN_PROJECT, PREVIOUS_PROJECT, PROJECT_LIST_ID,
    PROJECT_LIST_NOTE_ID, QUIT, RECENT_PROJECTS, Reports, Startup, WELCOME_ID, WELCOME_OPEN_ID,
    WELCOME_RECENT_ID, active_project, launch_any, open_from_system, project_list, projects,
    welcome_window,
};
use webcyclone_core::ErrorCode;
use webcyclone_editor::{KEEP_WORKING_ID, QUIT_WITHOUT_SAVING_ID, SAVE_AND_QUIT_ID};

use crate::support::{FILE, HAS_THEMES, Profile, Running};

const CLOSE_TITLE: &str = "Save the changes before closing the project?";

impl Running {
    /// The system answers the question for a directory: one directory, or the user cancels.
    fn answers(&self, directory: Option<&Path>) {
        let cx = self.cx.borrow();
        cx.simulate_path_prompt_response(|options| {
            assert!(
                options.directories && !options.files && !options.multiple,
                "one directory"
            );
            directory.map(|directory| vec![directory.to_owned()])
        });
        cx.run_until_parked();
    }

    fn open_projects(&self) -> Vec<webcyclone_app::Application> {
        self.cx.borrow().update(projects)
    }

    /// The window of the project in front.
    fn active(&self) -> Option<AnyWindowHandle> {
        self.cx
            .borrow()
            .update(|cx| active_project(cx).map(|app| app.window))
    }

    fn run_command(&self, command: &str) {
        self.app.runner.run(command, &self.context());
        self.settle();
    }

    fn title(&self) -> String {
        let cx = self.cx.borrow();
        let mut window = VisualTestContext::from_window(self.app.window, &cx);
        window.window_title().unwrap_or_default()
    }

    /// The rows of the list of projects over this window (UI-9), the paths of the projects of the test by
    /// their names.
    fn recent_rows(&self, names: &[(&Rc<Profile>, &str)]) -> Option<Vec<String>> {
        let rows = {
            let cx = self.cx.borrow();
            let here = self.app.window.window_id();
            cx.read(|cx| Some(project_list(here, cx)?.read(cx).rows()))?
        };
        Some(rows.into_iter().map(|row| named(row, names)).collect())
    }

    fn recent_note(&self) -> Option<String> {
        self.update(|window, _| {
            let note = window.try_find(PROJECT_LIST_NOTE_ID)?;
            Some(note.label().unwrap_or_default().to_owned())
        })
    }

    fn click_on(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }
}

/// A query for one project in Recent Projects by a part of its path: its directory and the one it is in,
/// as one word. The directories of the tests have random names: a word that is only the name, or the name
/// and the parent as two words, has its letters in order in the path of another project about once in a
/// hundred runs (docs/plans/stage-2a/report-step-4-acceptance.md); `T/.tmpAbC123` does not.
fn path_query(project: &Path) -> String {
    let root = project.canonicalize().unwrap();
    let parent = root
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy();
    format!("{parent}/{}", root.file_name().unwrap().to_string_lossy())
}

/// A row with the real paths of the projects of the test replaced by names.
fn named(row: String, names: &[(&Rc<Profile>, &str)]) -> String {
    let mut row = row;
    for (profile, name) in names {
        let real = real_root(profile);
        let text = format!(
            "{} — {}",
            real.file_name().unwrap().to_string_lossy(),
            real.display()
        );
        row = row.replace(&text, name);
    }
    row
}

/// The real path of the project, also after it was moved away by the test.
fn real_root(profile: &Profile) -> PathBuf {
    let project = profile.project();
    let parent = project.parent().unwrap().canonicalize().unwrap();
    parent.join(project.file_name().unwrap())
}

/// The URL `file://` the system sends for a path, with the characters it escapes.
fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => {
                url.push(byte as char)
            }
            other => url.push_str(&format!("%{other:02X}")),
        }
    }
    url.push('/');
    url
}

/// UI-8: Open Project… asks the system for one directory; cancelling changes nothing; the directory opens as
/// a project in front of the other one, and the list of projects has it among the open ones (UI-9).
#[gpui_kit::test]
fn ui8_open_project_asks_for_one_directory_and_opens_it_in_front(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let before = in_a.state();

    in_a.press_shortcut(OPEN_PROJECT);
    assert!(in_a.picks_a_directory(), "the system is asked");
    in_a.answers(None);
    assert!(!in_a.picks_a_directory());
    assert_eq!(in_a.state(), before, "cancelled: nothing changed");
    assert_eq!(in_a.open_projects().len(), 1);

    in_a.press_shortcut(OPEN_PROJECT);
    in_a.answers(Some(b.project()));
    let open = in_a.open_projects();
    let roots: Vec<_> = open.iter().map(|app| app.paths.root().to_owned()).collect();
    assert_eq!(roots, [a.project(), b.project()]);
    let in_b = b.opened_by_the_application(open[1].clone(), &in_a);
    assert_eq!(
        in_a.active(),
        Some(in_b.app.window),
        "the new one is in front"
    );
    assert_eq!(in_a.cx.borrow().windows().len(), 2, "no other window");

    in_b.run_command(RECENT_PROJECTS);
    let names = [(&a, "A"), (&b, "B")];
    assert_eq!(
        in_b.recent_rows(&names).expect("the list is open"),
        ["Open…", "# Open Projects", "A", "B (this window)"],
        "in the order of the windows"
    );
}

/// UI-8: the same directory a second time — by Open Project…, from Recent Projects, from the system, through
/// a symbolic link — brings its project to the front; nothing opens twice.
#[gpui_kit::test]
fn ui8_the_same_directory_brings_its_project_to_the_front_by_every_way(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    let a_in_front = |way: &str| {
        assert_eq!(in_a.active(), Some(in_a.app.window), "{way}");
        assert_eq!(in_a.open_projects().len(), 2, "{way}: nothing opened twice");
        assert_eq!(in_a.cx.borrow().windows().len(), 2, "{way}");
    };
    let b_to_front = || {
        in_b.update(|window, _| window.activate_window());
        in_b.settle();
        assert_eq!(in_a.active(), Some(in_b.app.window));
    };

    b_to_front();
    in_b.press_shortcut(OPEN_PROJECT);
    in_b.answers(Some(a.project()));
    a_in_front("Open Project…");

    b_to_front();
    in_b.run_command(RECENT_PROJECTS);
    in_b.input_at_once(&path_query(a.project()));
    in_b.press("enter");
    a_in_front("Recent Projects");
    assert_eq!(in_b.recent_rows(&[]), None, "the palette closed");

    b_to_front();
    in_a.cx
        .borrow()
        .update(|cx| open_from_system(vec![file_url(a.project())], cx));
    in_a.settle();
    a_in_front("the system");

    #[cfg(unix)]
    {
        b_to_front();
        let link = tempfile::tempdir().unwrap();
        let link = link.path().join("link");
        std::os::unix::fs::symlink(a.project(), &link).unwrap();
        in_a.cx
            .borrow()
            .update(|cx| open_from_system(vec![file_url(&link)], cx));
        in_a.settle();
        a_in_front("a symbolic link");
    }
}

/// UI-8, UI-9: the list of projects — the open ones, then the recent ones, the last one first; a directory
/// that is gone marked and not opened; one that is closed opens; the open one comes to the front; looked for
/// by name and by path.
#[gpui_kit::test]
fn ui8_recent_projects_marks_what_is_open_and_what_is_gone(cx: &mut TestAppContext) {
    let a = Profile::new();
    let (b, c) = (a.of_the_same_user(), a.of_the_same_user());
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    let in_c = c.open_in(&in_a);
    let names = [(&a, "A"), (&b, "B"), (&c, "C")];
    // C is gone from the disk, B is closed.
    in_c.run_command(CLOSE_PROJECT);
    in_b.run_command(CLOSE_PROJECT);
    let c_root = real_root(&c);
    let c_away = c_root.with_extension("away");
    std::fs::rename(&c_root, &c_away).unwrap();

    in_a.run_command(RECENT_PROJECTS);
    assert_eq!(
        in_a.recent_rows(&names).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "A (this window)",
            "# Recent Projects",
            "C (not on the disk)",
            "B"
        ]
    );
    // Enter goes to the first project that can be opened: B, not C.
    in_a.press("enter");
    let open = in_a.open_projects();
    assert_eq!(open.len(), 2, "B opened, C did not");
    assert_eq!(open[1].paths.root(), real_root(&b));
    let in_b = b.opened_by_the_application(open[1].clone(), &in_a);
    assert_eq!(in_a.active(), Some(in_b.app.window));

    // By a part of its path, and the open one comes to the front.
    in_b.run_command(RECENT_PROJECTS);
    in_b.input_at_once(&path_query(a.project()));
    assert_eq!(in_b.recent_rows(&names).unwrap(), ["A (open)"]);
    in_b.press("enter");
    assert_eq!(in_a.active(), Some(in_a.app.window));
    assert_eq!(in_a.open_projects().len(), 2);

    // Nothing matches: no letter of the query can be in the paths of the test.
    in_a.run_command(RECENT_PROJECTS);
    in_a.input_at_once("нет такого");
    assert_eq!(in_a.recent_rows(&names).unwrap(), [""; 0]);
    assert_eq!(in_a.recent_note().as_deref(), Some("No project matches"));
    in_a.press("escape");
    assert_eq!(in_a.recent_rows(&names), None, "Escape closes it");
    std::fs::rename(&c_away, &c_root).unwrap();
}

/// UI-8: without a directory of data the list of recent projects is the one of this run, the last one first.
#[gpui_kit::test]
fn ui8_without_a_directory_of_data_the_recent_projects_are_of_this_run(cx: &mut TestAppContext) {
    let a = Profile::new();
    let (b, c) = (a.of_the_same_user(), a.of_the_same_user());
    let no_paths = |profile: &Rc<Profile>| Startup {
        paths: Err(ErrorCode::PathsNoConfigDirectory.error("test", "no home", "a home", "none")),
        ..profile.startup()
    };
    let in_a = a.start_with(no_paths(&a), cx);
    b.open_with_in(no_paths(&b), &in_a);
    let in_c = c.open_with_in(no_paths(&c), &in_a);
    in_a.run_command(CLOSE_PROJECT);
    in_c.run_command(RECENT_PROJECTS);
    let names = [(&a, "A"), (&b, "B"), (&c, "C")];
    assert_eq!(
        in_c.recent_rows(&names).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "B",
            "C (this window)",
            "# Recent Projects",
            "A"
        ]
    );
    assert!(!a.recent_file().exists(), "nothing is written");
}

/// UI-8: a list of recent projects that cannot be read does not stop the start; Recent Projects says why,
/// and the next project writes it anew.
#[gpui_kit::test]
fn ui8_a_broken_list_of_recent_projects_stops_nothing(cx: &mut TestAppContext) {
    let a = Profile::new();
    let file = a.recent_file();
    std::fs::write(&file, "projects = [1, 2\n").unwrap();
    let launched = launch(&a, None, Vec::new(), cx);
    let welcome = launched.welcome().expect("the window without a project");
    launched.click(welcome, WELCOME_RECENT_ID);
    let note = launched.in_window(welcome, |window, _| {
        let note = window.try_find(PROJECT_LIST_NOTE_ID)?;
        Some(note.label().unwrap_or_default().to_owned())
    });
    let note = note.expect("the palette says why it is empty");
    assert!(
        note.starts_with("The list of recent projects cannot be read"),
        "{note}"
    );

    launched.press(welcome, "escape");
    launched.press(welcome, "alt-cmd-shift-o");
    launched.answer(Some(a.project()));
    let text = std::fs::read_to_string(&file).unwrap();
    let real = a.project().canonicalize().unwrap();
    assert!(text.contains(&*real.to_string_lossy()), "{text}");
}

/// UI-8: Next Project and Previous Project go round the projects, in the order of the windows, with one, two
/// and three of them.
#[gpui_kit::test]
fn ui8_next_and_previous_project_go_round(cx: &mut TestAppContext) {
    let a = Profile::new();
    let (b, c) = (a.of_the_same_user(), a.of_the_same_user());
    let in_a = a.start(cx);
    in_a.update(|window, _| window.activate_window());
    in_a.settle();
    let by_keys = |running: &Running, command: &str| {
        running.press_shortcut(command);
        running.active().expect("a project is in front")
    };
    assert_eq!(by_keys(&in_a, NEXT_PROJECT), in_a.app.window, "one: itself");
    assert_eq!(by_keys(&in_a, PREVIOUS_PROJECT), in_a.app.window);

    let in_b = b.open_in(&in_a);
    assert_eq!(by_keys(&in_a, NEXT_PROJECT), in_b.app.window, "two");
    assert_eq!(by_keys(&in_b, NEXT_PROJECT), in_a.app.window, "round");
    assert_eq!(by_keys(&in_a, PREVIOUS_PROJECT), in_b.app.window);

    let in_c = c.open_in(&in_a);
    let windows = [&in_a, &in_b, &in_c].map(|running| running.app.window);
    let by_window = |window| {
        let all = [&in_a, &in_b, &in_c];
        *all.iter()
            .find(|running| running.app.window == window)
            .unwrap()
    };
    let mut here = &in_a;
    let mut went = Vec::new();
    for _ in 0..3 {
        here = by_window(by_keys(here, NEXT_PROJECT));
        went.push(here.app.window);
    }
    assert_eq!(went, [windows[1], windows[2], windows[0]], "three, round");
    went.clear();
    for _ in 0..3 {
        here = by_window(by_keys(here, PREVIOUS_PROJECT));
        went.push(here.app.window);
    }
    assert_eq!(went, [windows[2], windows[1], windows[0]], "back round");
}

/// UI-8, ED-5: Close Project asks about the documents of that project only: Cancel keeps it, Do Not Save
/// closes it without them, Save All writes them and closes it; the other project stays.
#[gpui_kit::test]
fn ui8_close_project_asks_about_its_documents(cx: &mut TestAppContext) {
    let a = Profile::new();
    let (b, c) = (a.of_the_same_user(), a.of_the_same_user());
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    let with_change = |profile: &Rc<Profile>| {
        let running = profile.open_in(&in_a);
        running.open_file(FILE);
        running.type_text("// mine\n");
        running
    };

    let in_b = with_change(&b);
    in_b.run_command(CLOSE_PROJECT);
    assert_eq!(in_b.quit_title().as_deref(), Some(CLOSE_TITLE));
    assert_eq!(
        in_b.quit_question().as_deref(),
        Some(FILE),
        "its documents only"
    );
    in_b.click_on(KEEP_WORKING_ID);
    assert!(in_b.window_is_open(), "Cancel keeps it");
    in_b.run_command(CLOSE_PROJECT);
    in_b.update(|window, cx| window.click(QUIT_WITHOUT_SAVING_ID, cx));
    in_a.settle();
    assert!(!in_b.window_is_open());
    let on_disk = |profile: &Rc<Profile>| std::fs::read_to_string(profile.project().join(FILE));
    assert_eq!(on_disk(&b).unwrap(), "let a;\n", "not saved");

    let in_c = with_change(&c);
    in_c.run_command(CLOSE_PROJECT);
    in_c.update(|window, cx| window.click(SAVE_AND_QUIT_ID, cx));
    in_a.settle();
    assert!(!in_c.window_is_open());
    assert_eq!(on_disk(&c).unwrap(), "// mine\nlet a;\n", "saved");

    assert_eq!(in_a.open_projects().len(), 1);
    assert!(in_a.window_is_open());
    assert_eq!(in_a.quits.get(), 0);
    assert_eq!(
        on_disk(&a).unwrap(),
        "let a;\n",
        "the other project kept its change"
    );
    assert!(in_a.documents()[0].2, "and its document has it");
}

/// UI-8: when the last project closes the window without a project stays and the application runs; from it
/// a project opens again, by Recent Projects and by Open Project…, in its place.
#[gpui_kit::test]
fn ui8_the_last_project_closed_leaves_the_window_without_a_project(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    in_a.run_command(CLOSE_PROJECT);
    assert!(!in_a.window_is_open());
    assert_eq!(in_a.quits.get(), 0, "the application runs");
    let welcome = in_a
        .cx
        .borrow()
        .update(welcome_window)
        .expect("the window without a project");
    assert_eq!(in_a.cx.borrow().windows(), [welcome]);

    let in_welcome = |update: &dyn Fn(&mut gpui_kit::Window, &mut App)| {
        let mut cx = in_a.cx.borrow_mut();
        cx.update_window(welcome, |_, window, cx| update(window, cx))
            .unwrap();
        drop(cx);
        in_a.cx.borrow().run_until_parked();
    };
    in_welcome(&|window, cx| window.click(WELCOME_RECENT_ID, cx));
    in_welcome(&|window, cx| {
        assert!(
            window.try_find(PROJECT_LIST_ID).is_some(),
            "Recent Projects"
        );
        window.press("enter", cx);
    });
    let open = in_a.open_projects();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].paths.root(), a.project().canonicalize().unwrap());
    let windows = in_a.cx.borrow().windows();
    assert_eq!(
        windows,
        [open[0].window],
        "in the place of the window without a project"
    );

    let again = a.opened_by_the_application(open[0].clone(), &in_a);
    again.run_command(CLOSE_PROJECT);
    let welcome = again.cx.borrow().update(welcome_window).unwrap();
    let mut cx = again.cx.borrow_mut();
    cx.update_window(welcome, |_, window, cx| window.click(WELCOME_OPEN_ID, cx))
        .unwrap();
    drop(cx);
    again.settle();
    again.answers(Some(b.project()));
    let open = again.open_projects();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].paths.root(), b.project());
    assert_eq!(again.cx.borrow().windows(), [open[0].window]);
}

/// UI-8: the titles of the windows are the names of the directories; two projects of directories with the
/// same name show the directory above too, and lose it when the other one closes.
#[gpui_kit::test]
fn ui8_namesakes_are_told_apart_by_the_directory_above(cx: &mut TestAppContext) {
    let a = Profile::new();
    let in_a = a.start(cx);
    let name = a
        .project()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(in_a.title(), name);
    let other = tempfile::tempdir().unwrap();
    let namesake = other.path().join(&name);
    std::fs::create_dir(&namesake).unwrap();
    let startup = a.startup().like(namesake.clone());
    let b = a.of_the_same_user();
    let in_b = b.open_with_in(startup, &in_a);
    let parent = |path: &Path| {
        path.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(in_a.title(), format!("{name} — {}", parent(a.project())));
    assert_eq!(in_b.title(), format!("{name} — {}", parent(&namesake)));
    in_b.run_command(CLOSE_PROJECT);
    assert_eq!(in_a.title(), name);
}

/// UI-8: the directories the system sends to the application that runs: each opens in front, a file is not
/// opened and the user is told that projects are directories, the same one comes to the front.
#[gpui_kit::test]
fn ui8_the_system_sends_directories_to_the_running_application(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let send = |path: &Path| {
        in_a.cx
            .borrow()
            .update(|cx| open_from_system(vec![file_url(path)], cx));
        in_a.settle();
    };
    send(b.project());
    let open = in_a.open_projects();
    assert_eq!(open.len(), 2);
    let in_b = b.opened_by_the_application(open[1].clone(), &in_a);
    assert_eq!(in_a.active(), Some(in_b.app.window));

    send(&b.project().join(FILE));
    in_b.settle();
    assert_eq!(in_a.open_projects().len(), 2, "a file is not opened");
    let message = in_b.the_message();
    assert!(
        message.contains("it is a file: WebCyclone opens a directory as a project"),
        "{message}"
    );
    assert!(message.contains("main.ts"), "{message}");

    in_a.cx.borrow().update(|cx| {
        open_from_system(vec!["https://example.com/".into()], cx);
    });
    in_b.settle();
    assert_eq!(in_a.open_projects().len(), 2);
}

/// The application of a test started the way `run` starts it.
struct Launched {
    cx: RefCell<TestAppContext>,
    quits: Rc<Cell<usize>>,
    profile: Rc<Profile>,
    /// The windows that closed since the start.
    closed: Rc<RefCell<Vec<gpui_kit::WindowId>>>,
}

impl Drop for Launched {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.cx.borrow().quit();
        }
    }
}

fn launch(
    profile: &Rc<Profile>,
    project: Option<PathBuf>,
    from_the_system: Vec<String>,
    cx: &TestAppContext,
) -> Launched {
    let cx = cx.new_app();
    let quits = Rc::new(Cell::new(0));
    let counted = quits.clone();
    let first = profile.startup();
    let launching = Launching {
        project,
        from_the_system,
        paths: first.paths.clone(),
        opening: Rc::new(move |project| first.like(project)),
    };
    let closed: Rc<RefCell<Vec<gpui_kit::WindowId>>> = Rc::default();
    let seen = closed.clone();
    cx.update(|cx| {
        cx.on_window_closed(move |_, window| seen.borrow_mut().push(window))
            .detach();
        let quit = move |_: &App| counted.set(counted.get() + 1);
        launch_any(launching, Reports::default(), quit, cx);
    });
    cx.run_until_parked();
    Launched {
        cx: RefCell::new(cx),
        quits,
        profile: profile.clone(),
        closed,
    }
}

impl Launched {
    fn welcome(&self) -> Option<AnyWindowHandle> {
        self.cx.borrow().update(welcome_window)
    }

    fn in_window<R>(
        &self,
        window: AnyWindowHandle,
        update: impl FnOnce(&mut gpui_kit::Window, &mut App) -> R,
    ) -> R {
        let mut cx = self.cx.borrow_mut();
        let done = cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            update(window, cx)
        });
        drop(cx);
        self.cx.borrow().run_until_parked();
        done.expect("the window is open")
    }

    fn click(&self, window: AnyWindowHandle, id: &'static str) {
        self.in_window(window, |window, cx| window.click(id, cx));
        self.in_window(window, |window, cx| window.render_frame(cx));
    }

    fn press(&self, window: AnyWindowHandle, keys: &str) {
        self.in_window(window, |window, cx| window.press(keys, cx));
        self.in_window(window, |window, cx| window.render_frame(cx));
    }

    fn answer(&self, directory: Option<&Path>) {
        let cx = self.cx.borrow();
        cx.simulate_path_prompt_response(|_| directory.map(|directory| vec![directory.to_owned()]));
        cx.run_until_parked();
    }

    fn projects(&self) -> Vec<PathBuf> {
        let open = self.cx.borrow().update(projects);
        open.iter().map(|app| app.paths.root().to_owned()).collect()
    }
}

/// UI-8: started without a directory and with nothing from the system, the application shows the window
/// without a project, in the theme of the user, with its two actions by a click and by their keys; Quit works
/// there; closing it leaves the application without windows on macOS (the Dock brings it back).
#[gpui_kit::test]
fn ui8_the_window_without_a_project_at_the_start(cx: &mut TestAppContext) {
    let a = Profile::new();
    if HAS_THEMES {
        std::fs::write(a.settings(), "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    }
    let launched = launch(&a, None, Vec::new(), &cx.clone());
    let welcome = launched.welcome().expect("the window without a project");
    assert_eq!(launched.cx.borrow().windows(), [welcome]);
    assert!(launched.projects().is_empty(), "not the current directory");
    launched.in_window(welcome, |window, _| {
        assert!(window.find(WELCOME_ID).visible());
        for id in [WELCOME_OPEN_ID, WELCOME_RECENT_ID] {
            assert!(window.find(id).visible(), "{id}");
        }
    });
    let is_dark = launched
        .cx
        .borrow()
        .read(|cx| KitTheme::global(cx).is_dark());
    assert_eq!(is_dark, HAS_THEMES, "the theme of the user");

    // The keys of the process work in it.
    launched.press(welcome, "alt-cmd-shift-o");
    assert!(
        launched.cx.borrow().did_prompt_for_paths(),
        "Open Project… by its keys"
    );
    launched.answer(None);
    assert_eq!(launched.welcome(), Some(welcome), "cancelled: it stays");
    launched.click(welcome, WELCOME_OPEN_ID);
    assert!(
        launched.cx.borrow().did_prompt_for_paths(),
        "and by a click"
    );
    launched.answer(None);
    launched.press(welcome, "cmd-q");
    assert_eq!(launched.quits.get(), 1, "Quit");

    launched.in_window(welcome, |window, _| window.remove_window());
    let is_mac = launched.cx.borrow().read(|cx| cx.platform_info().is_mac());
    let expected = if is_mac { 1 } else { 2 };
    assert_eq!(
        launched.quits.get(),
        expected,
        "closing it quits only where the application is its windows"
    );
    let _ = &launched.profile;
}

/// UI-8: the application started by the system with a directory opens it and no window without a project;
/// with a directory of the command line too, both open; with a file, the window without a project says so.
#[gpui_kit::test]
fn ui8_the_system_starts_the_application_with_a_directory(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let launched = launch(&a, None, vec![file_url(a.project())], &cx.clone());
    assert_eq!(launched.projects(), [a.project()]);
    assert_eq!(launched.welcome(), None, "no window without a project");
    assert_eq!(launched.cx.borrow().windows().len(), 1);
    assert_eq!(*launched.closed.borrow(), [], "not even for a moment");
    drop(launched);

    let both = launch(
        &a,
        Some(a.project().to_owned()),
        vec![file_url(b.project())],
        &cx.clone(),
    );
    assert_eq!(both.projects(), [a.project(), b.project()]);
    drop(both);

    // A user without a set of the last run (REL-3): the runs above left A and B open for `a`'s user.
    let c = Profile::new();
    let file = launch(
        &c,
        None,
        vec![file_url(&c.project().join(FILE))],
        &cx.clone(),
    );
    assert!(file.projects().is_empty());
    let welcome = file.welcome().expect("the window without a project");
    let said = file.in_window(welcome, |window, _| {
        let messages = window.find_all(webcyclone_ui::MESSAGE_ID);
        let said = messages
            .iter()
            .map(|message| message.label().unwrap().to_owned());
        said.collect::<Vec<_>>()
    });
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("opens a directory as a project"),
        "{said:?}"
    );
    assert_eq!(QUIT, "app.quit");
}
