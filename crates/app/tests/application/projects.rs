//! UI-8: several projects in one process (docs/decisions/0038). Each one has all of its parts in a window of
//! its own; what is done in one changes nothing in another; closing one ends what is its own; the same
//! directory is opened once; the files of the user are every project's.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, test::TestWindowExt as _};
use webcyclone_app::{
    Opened, QUIT, Startup, TRUST_PROJECT, project_of, projects, register_builtin_plugins,
};
use webcyclone_core::{
    Fetch, Paths, Registry, SettingsLayer, TrustLevel, WATCH_INTERVAL,
    api::{
        Host,
        diagnostics::Severity,
        downloads::{Download, DownloadContent},
        errors::ApiError,
        notifications::{Notification, Notifications as _},
        processes::{ProcessCommand, Processes as _},
        values::Value,
    },
    testing::{plugin, process, wait},
};
use webcyclone_editor::{KEEP_WORKING_ID, QUIT_WITHOUT_SAVING_ID, SAVE_AND_QUIT_ID};
use webcyclone_ui::{FIND_ACTION, OPEN_SETTINGS, navigation, search};

use crate::support::{
    FILE, HAS_THEMES, HAS_TREE, OTHER_FILE, Profile, Running, TOGGLE_TREE, TREE, binding, command,
    take,
};

/// The program of the plugin `programs`.
const PROCESS: &str = "programs.server";

/// The built-in plugins and `programs`, which may run a program.
fn with_a_process(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = register_builtin_plugins(registry, host);
    let programs = plugin("programs", vec![process(PROCESS).into()]);
    errors.extend(registry.register(programs, TrustLevel::BuiltIn).err());
    errors
}

/// The user trusts these projects: one file for all of them.
fn trust(profiles: &[&Profile]) {
    let file = trusted_projects(profiles[0]);
    let roots = profiles.iter().map(|profile| {
        let root = profile.project().canonicalize().unwrap();
        format!("{:?}", root.to_str().unwrap())
    });
    let roots: Vec<_> = roots.collect();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, format!("projects = [{}]\n", roots.join(", "))).unwrap();
}

fn trusted_projects(profile: &Profile) -> PathBuf {
    let paths: Paths = profile.startup().paths.unwrap();
    paths.trusted_projects()
}

/// A program of the project itself, which runs only in a trusted project (SEC-2).
#[cfg(unix)]
fn program_of(profile: &Profile) -> ProcessCommand {
    use std::os::unix::fs::PermissionsExt as _;
    let file = profile.project().join("tools/server");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "#!/bin/sh\n[ -z \"$WARM_UP\" ] || exit 0\nexec sleep 30\n",
    )
    .unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    // The system may take seconds to let a new program run the first time while many others start, after
    // that it is quick (docs/plans/stage-2a/report-step-1-flaky-tests.md); not what the test is about.
    let warm_up = std::process::Command::new(&file)
        .env("WARM_UP", "1")
        .status();
    assert!(warm_up.unwrap().success());
    ProcessCommand {
        program: "tools/server".into(),
        arguments: Vec::new(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    }
}

/// A program that ignores the end of its input and lives for a while.
#[cfg(unix)]
fn sleeper() -> ProcessCommand {
    ProcessCommand {
        program: "/bin/sh".into(),
        arguments: vec!["-c".into(), "cat; exec sleep 30".into()],
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    }
}

/// The processes the test process started, but `ps` that lists them.
#[cfg(unix)]
fn children() -> Vec<u32> {
    // By its path, not by its name: a name is looked for in every directory of `PATH`, and each directory
    // without the program is a start that fails — for a moment a child of the test with the name of the test,
    // which the list would count (docs/decisions/0123).
    let ps = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let ps_id = ps.id();
    let listed = ps.wait_with_output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let me = std::process::id();
    let children = listed.lines().filter_map(|line| {
        let mut numbers = line.split_whitespace().map(|number| number.parse::<u32>());
        let (Some(Ok(pid)), Some(Ok(parent))) = (numbers.next(), numbers.next()) else {
            return None;
        };
        (parent == me && pid != ps_id).then_some(pid)
    });
    children.collect()
}

impl Running {
    fn press_button(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    /// Presses the close button of the window; `true` when the window let itself be closed at once.
    fn close_window(&self) -> bool {
        let cx = self.cx.borrow();
        let mut window = VisualTestContext::from_window(self.app.window, &cx);
        let closed = window.simulate_close();
        drop(window);
        cx.run_until_parked();
        closed
    }

    fn is_open(&self) -> bool {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.app.window, |_, _, _| ()).is_ok()
    }

    fn windows(&self) -> usize {
        self.cx.borrow().read(|cx| cx.windows().len())
    }

    fn file_on_disk(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.project().join(path)).ok()
    }

    fn is_project_of_its_window(&self) -> bool {
        let window = self.app.window.window_id();
        let found = self.cx.borrow().read(|cx| project_of(window, cx));
        found.is_some_and(|app| app.window == self.app.window)
    }
}

/// UI-8, SEC-2: three projects of one user in one process: each in a window of its own, with its own
/// registry, documents, programs and trust; one is trusted, the others are not.
#[cfg(unix)]
#[gpui_kit::test]
fn ui8_three_projects_live_in_one_process_each_with_all_of_its_parts(cx: &mut TestAppContext) {
    let a = Profile::new();
    let (b, c) = (a.of_the_same_user(), a.of_the_same_user());
    trust(&[&a]);
    let startup = |profile: &Rc<Profile>| Startup {
        register_plugins: with_a_process,
        ..profile.startup()
    };
    let in_a = a.start_with(startup(&a), cx);
    let in_b = b.open_with_in(startup(&b), &in_a);
    let in_c = c.open_with_in(startup(&c), &in_a);
    in_a.cx.borrow().executor().allow_parking();

    assert_eq!(in_a.windows(), 3);
    let open = in_a.cx.borrow().update(projects);
    let roots: Vec<_> = open.iter().map(|app| app.paths.root().to_owned()).collect();
    let expected: Vec<PathBuf> = [&a, &b, &c]
        .map(|profile| profile.project().to_owned())
        .into();
    assert_eq!(roots, expected, "in the order they were opened");
    for running in [&in_a, &in_b, &in_c] {
        assert!(running.is_project_of_its_window(), "found by its window");
    }

    // Trusted one by one, by the real path of its root.
    let trusted = [&in_a, &in_b, &in_c].map(|running| running.app.trust.is_trusted());
    assert_eq!(trusted, [true, false, false]);
    let started = [(&in_a, &a), (&in_b, &b), (&in_c, &c)].map(|(running, profile)| {
        let processes = running.app.processes.clone();
        wait(processes.start(PROCESS.into(), program_of(profile))).map(drop)
    });
    assert!(started[0].is_ok(), "{:?}", started[0]);
    for refused in &started[1..] {
        let refused = refused.as_ref().expect_err("not trusted");
        assert_eq!(refused.code, "processes.untrusted", "{refused:?}");
    }
    assert_eq!(in_a.app.processes.running_count(), 1);

    // A registry, documents and a window of its own.
    let log = in_b.register(vec![command("test.one", None)]);
    let has_test = |running: &Running| running.app.registry.plugin("test").is_some();
    assert_eq!([&in_a, &in_b, &in_c].map(has_test), [false, true, false]);
    in_b.open_file(FILE);
    let documents = [&in_a, &in_b, &in_c].map(|running| running.documents().len());
    assert_eq!(documents, [0, 1, 0]);
    in_b.execute("test.one", Vec::new());
    assert_eq!(take(&log), ["test.one"]);
}

/// UI-8: keys, the palette, Find Action, the palettes of search, Go to Declaration, File Structure, the
/// settings window, a notification and a question of one project change nothing that a user could see of
/// another one: neither its documents, nor its focus, tool windows, palettes or questions.
#[gpui_kit::test]
fn ui8_what_the_user_does_in_one_project_changes_nothing_in_another(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_b.open_file(FILE);
    let speaking = notification_plugin();
    in_a.app
        .registry
        .register(speaking, TrustLevel::BuiltIn)
        .unwrap();
    in_a.settle();
    in_b.settle();
    let before = in_b.state();
    type Step = (&'static str, Box<dyn Fn(&Running)>);
    let notifications = in_a.app.services.notifications.clone();
    let mut steps: Vec<Step> = vec![
        ("typing", Box::new(|in_a| in_a.type_text("typed "))),
        (
            "Find Action",
            Box::new(|in_a| in_a.press_shortcut(FIND_ACTION)),
        ),
        (
            "a command from the palette",
            Box::new(|in_a| {
                in_a.open_palette();
                in_a.run_from_palette("Close Tab");
            }),
        ),
        (
            "Search Everywhere",
            Box::new(|in_a| in_a.press_shortcut(search::SEARCH_EVERYWHERE)),
        ),
        (
            "Find in Files",
            Box::new(|in_a| in_a.press_shortcut(search::FIND_IN_FILES)),
        ),
        (
            "File Structure",
            Box::new(|in_a| {
                in_a.open_file(FILE);
                in_a.press_shortcut(navigation::FILE_STRUCTURE);
            }),
        ),
        (
            "Go to Declaration",
            Box::new(|in_a| in_a.press_shortcut(webcyclone_editor::GO_TO_DECLARATION)),
        ),
        (
            "the settings window",
            Box::new(|in_a| in_a.press_shortcut(OPEN_SETTINGS)),
        ),
        (
            "a notification",
            Box::new(move |in_a| {
                notifications
                    .show("speaking.notice".into(), Vec::new())
                    .unwrap();
                in_a.settle();
            }),
        ),
        (
            "a question",
            Box::new(|in_a| in_a.execute(TRUST_PROJECT, Vec::new())),
        ),
    ];
    if HAS_TREE {
        steps.push((
            "a tool window",
            Box::new(|in_a| in_a.press_shortcut(TOGGLE_TREE)),
        ));
        // An action that no key brings: the window it is dispatched in is the project.
        steps.push((
            "a button",
            Box::new(|in_a| {
                let button = webcyclone_ui::stripes::tool_window_button_id(TREE);
                in_a.update(|window, cx| window.click(button, cx));
                in_a.settle();
            }),
        ));
    }
    for (step, action) in &steps {
        let in_a_before = in_a.state();
        action(&in_a);
        assert_ne!(
            in_a.state(),
            in_a_before,
            "{step}: nothing happened in the first project"
        );
        assert_eq!(in_b.state(), before, "{step} in the first project");
        // Back where it was, in the first project only.
        in_a.press("escape");
    }
    // And the other way round: the second project does the same where it is.
    in_b.press_shortcut(FIND_ACTION);
    assert!(in_b.is_palette_open());
    assert!(!in_a.is_palette_open());
}

/// A plugin with a notification.
fn notification_plugin() -> webcyclone_core::api::Plugin {
    let notice = Notification {
        id: "speaking.notice".into(),
        severity: Severity::Information,
        text_key: "notice".into(),
        actions: Vec::new(),
    };
    let mut speaking = plugin("speaking", vec![notice.into()]);
    speaking.manifest.strings[0]
        .toml
        .push_str("\nnotice = \"Something\"\n");
    speaking
}

/// UI-8, REL-1: closing a project ends its programs, by their processes, and lets go of its window, tabs and
/// plugins; the other project goes on working and the application does not quit.
#[cfg(unix)]
#[gpui_kit::test]
fn ui8_closing_a_project_ends_what_is_its_own_and_the_other_one_works(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    trust(&[&a, &b]);
    let startup = |profile: &Rc<Profile>| Startup {
        register_plugins: with_a_process,
        ..profile.startup()
    };
    // The first project of the test quits the application when it is dropped: the closed one is the second.
    let in_b = b.start_with(startup(&b), cx);
    let in_a = a.open_with_in(startup(&a), &in_b);
    in_a.cx.borrow().executor().allow_parking();
    let before = children();
    for running in [&in_a, &in_b] {
        let processes = running.app.processes.clone();
        wait(processes.start(PROCESS.into(), sleeper())).unwrap();
    }
    let started: Vec<_> = children()
        .into_iter()
        .filter(|pid| !before.contains(pid))
        .collect();
    assert_eq!(started.len(), 2, "a program of each project: {started:?}");
    assert_eq!(in_a.app.processes.running_count(), 1);

    let processes = in_a.app.processes.clone();
    let (main_window, tabs) = (in_a.app.main_window.downgrade(), in_a.app.tabs.downgrade());
    in_a.open_file(FILE);
    // Nothing to save: the window goes at once, as GPUI lets it after the answer.
    assert!(!in_a.close_window(), "the project closes the window itself");
    in_b.settle();
    assert!(!in_a.is_open());
    assert_eq!(in_b.windows(), 1);
    assert_eq!(in_a.quits.get(), 0, "the other project stays");
    let deadline = Instant::now() + Duration::from_secs(10);
    while processes.running_count() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        in_b.settle();
    }
    assert_eq!(
        processes.running_count(),
        0,
        "the program of the closed project ended"
    );
    let alive: Vec<_> = started
        .iter()
        .filter(|pid| children().contains(pid))
        .collect();
    assert_eq!(
        alive.len(),
        1,
        "the other program lives: {alive:?} of {started:?}"
    );
    assert_eq!(in_b.app.processes.running_count(), 1);
    assert!(
        in_a.app.registry.plugins().is_empty(),
        "the plugins are gone"
    );
    let open = in_b.cx.borrow().update(projects);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].window, in_b.app.window);

    // The other project answers.
    in_b.open_file(FILE);
    in_b.type_text("still here ");
    let texts: Vec<_> = in_b
        .documents()
        .into_iter()
        .map(|document| document.1)
        .collect();
    assert!(texts[0].starts_with("still here "), "{texts:?}");
    // The project is let go of by the application; the test keeps only its handles.
    drop(in_a);
    in_b.settle();
    let released = (main_window.upgrade().is_none(), tabs.upgrade().is_none());
    assert_eq!(
        released,
        (true, true),
        "the window and the tabs are released"
    );
}

/// UI-8: the same directory a second time is the project that is open, also by another path; another
/// directory is another project.
#[gpui_kit::test]
fn ui8_the_same_directory_is_opened_once(cx: &mut TestAppContext) {
    let a = Profile::new();
    let in_a = a.start(cx);
    let spellings = {
        let root = a.project().to_owned();
        let link = a.project().parent().unwrap().join(format!(
            "{}-link",
            root.file_name().unwrap().to_string_lossy()
        ));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let mut spellings = vec![root.clone(), root.join("src/.."), root.join(".")];
        if cfg!(unix) {
            spellings.push(link);
        }
        spellings
    };
    for spelling in &spellings {
        let startup = Startup {
            project: spelling.clone(),
            ..a.startup()
        };
        match crate::support::open(startup, &in_a) {
            Opened::AlreadyOpen(app) => assert_eq!(app.window, in_a.app.window, "{spelling:?}"),
            Opened::New(_) => panic!("{spelling:?} was opened a second time"),
        }
        assert_eq!(in_a.windows(), 1, "{spelling:?}");
    }
    let b = a.of_the_same_user();
    let in_b = b.open_in(&in_a);
    assert_ne!(in_b.app.window, in_a.app.window);
    assert_eq!(in_a.windows(), 2);
    #[cfg(unix)]
    std::fs::remove_file(spellings.last().unwrap()).unwrap();
}

/// UI-8, UI-6: a setting of the user is the setting of every project, also when it is set in one of them;
/// a setting of a project is its own. The theme is the application's: the one of the user.
#[gpui_kit::test]
fn ui8_a_setting_of_the_user_is_every_project_s_and_one_of_a_project_is_its_own(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    let autosave = |running: &Running| running.setting("editor.autosave");
    let watch = |in_a: &Running| {
        for _ in 0..3 {
            in_a.cx.borrow().executor().advance_clock(WATCH_INTERVAL);
            in_a.settle();
        }
    };
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    watch(&in_a);
    assert_eq!(
        [autosave(&in_a), autosave(&in_b)],
        [Value::Boolean(false), Value::Boolean(false)],
        "the file of the user"
    );

    let settings_of_a = Paths::project_settings(a.project());
    std::fs::create_dir_all(settings_of_a.parent().unwrap()).unwrap();
    std::fs::write(&settings_of_a, "[editor]\nautosave = true\n").unwrap();
    watch(&in_a);
    assert_eq!(
        [autosave(&in_a), autosave(&in_b)],
        [Value::Boolean(true), Value::Boolean(false)],
        "the file of the first project"
    );

    // Set in the second project, in the layer of the user: written once, read by the other one.
    let set = in_b
        .app
        .settings
        .set(SettingsLayer::User, "editor.autosave", true);
    set.unwrap().detach();
    watch(&in_a);
    let text = std::fs::read_to_string(a.settings()).unwrap();
    assert!(text.contains("autosave = true"), "{text}");
    std::fs::remove_file(&settings_of_a).unwrap();
    watch(&in_a);
    assert_eq!(
        [autosave(&in_a), autosave(&in_b)],
        [Value::Boolean(true), Value::Boolean(true)]
    );

    if HAS_THEMES {
        let light = in_a.theme().background;
        // The first project sets a theme of its own: the application keeps the one of the user.
        std::fs::write(&settings_of_a, "[ui]\ntheme = \"themes.dark\"\n").unwrap();
        watch(&in_a);
        assert_eq!(
            in_a.theme().background,
            light,
            "a project does not set the theme of the others"
        );
        std::fs::remove_file(&settings_of_a).unwrap();
        std::fs::write(a.settings(), "[ui]\ntheme = \"themes.dark\"\n").unwrap();
        watch(&in_a);
        assert_ne!(in_a.theme().background, light, "the user does");
    }
}

/// UI-8, ED-5: quitting asks one question about the documents of every project, in the window where it
/// was asked for; closing one project of two asks about its own documents only.
#[gpui_kit::test]
fn ui8_quitting_asks_once_about_the_documents_of_every_project(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_b.open_file(OTHER_FILE);
    in_b.type_text("// b\n");
    let name = |profile: &Profile| {
        profile
            .project()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };

    in_b.app.runner.run(QUIT, &in_b.context());
    in_b.settle();
    let listed = in_b.quit_question().expect("one question");
    assert_eq!(
        listed,
        format!("{}: {FILE}\n{}: {OTHER_FILE}", name(&a), name(&b))
    );
    assert_eq!(
        in_a.quit_question(),
        None,
        "asked in the window where it was asked for"
    );
    in_b.press_button(KEEP_WORKING_ID);
    assert_eq!(in_a.quits.get(), 0);

    // Closing the first project asks about its document alone; not saving it closes it.
    assert!(!in_a.close_window(), "asks first");
    in_a.settle();
    assert_eq!(in_a.quit_question().as_deref(), Some(FILE));
    assert_eq!(in_b.quit_question(), None);
    // The window goes: the other project settles.
    in_a.update(|window, cx| window.click(QUIT_WITHOUT_SAVING_ID, cx));
    in_b.settle();
    assert!(!in_a.is_open());
    assert_eq!(
        in_a.file_on_disk(FILE).as_deref(),
        Some("let a;\n"),
        "not saved"
    );
    assert_eq!(in_a.quits.get(), 0, "the other project stays");

    // The last one quits with its question.
    in_b.app.runner.run(QUIT, &in_b.context());
    in_b.settle();
    assert_eq!(in_b.quit_question().as_deref(), Some(OTHER_FILE));
    in_b.press_button(SAVE_AND_QUIT_ID);
    assert_eq!(in_b.quits.get(), 1);
    assert_eq!(
        in_b.file_on_disk(OTHER_FILE).as_deref(),
        Some("// b\nlet o;\n")
    );
}

/// UI-8: the close button of a project that is not in front — with the projects as tabs of macOS, the close
/// button of a tab that is not shown — asks about its documents in its window, and that window comes to the
/// front with the question: it is not left in a tab nobody sees. Quitting asks where it is asked for.
#[gpui_kit::test]
fn ui8_the_question_of_a_project_behind_comes_to_the_front_with_its_window(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    let front = || in_a.cx.borrow().update(|cx| cx.active_window());
    in_b.update(|window, _| window.activate_window());
    in_b.settle();
    assert_eq!(front(), Some(in_b.app.window), "b in front");

    assert!(!in_a.close_window(), "asks first");
    in_a.settle();
    assert_eq!(in_a.quit_question().as_deref(), Some(FILE));
    assert_eq!(
        front(),
        Some(in_a.app.window),
        "the window of the question in front"
    );
    in_a.press_button(KEEP_WORKING_ID);
    assert!(in_a.is_open());

    // Quitting from b asks in b, which is in front already.
    in_b.update(|window, _| window.activate_window());
    in_b.settle();
    in_b.app.runner.run(QUIT, &in_b.context());
    in_b.settle();
    assert!(in_b.quit_question().is_some());
    assert_eq!(front(), Some(in_b.app.window));
}

/// UI-1, UI-8: the second project binds no key twice, and a plugin gone from one project keeps its keys in
/// the other one.
#[gpui_kit::test]
fn ui8_a_plugin_gone_from_one_project_keeps_its_keys_in_another(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let in_a = a.start(cx);
    let ours = |running: &Running| {
        running.cx.borrow().update(|cx| {
            let bindings = cx.key_bindings();
            let bindings = bindings.borrow();
            let is_ours = |binding: &&gpui_kit::KeyBinding| {
                binding
                    .action()
                    .as_any()
                    .is::<webcyclone_ui::commands::RunCommand>()
            };
            (
                bindings.bindings().filter(is_ours).count(),
                bindings.bindings().count(),
            )
        })
    };
    in_a.press("escape");
    let alone = ours(&in_a);
    let in_b = b.open_in(&in_a);
    in_b.press("escape");
    assert_eq!(
        ours(&in_b),
        alone,
        "the keys of the second project are the same keys"
    );
    in_a.press("escape");
    assert_eq!(ours(&in_a), alone);

    let contributions = || vec![command("test.one", None), binding("f5", "test.one", None)];
    let log_a = in_a.register(contributions());
    let log_b = in_b.register(contributions());
    in_a.press("f5");
    in_b.press("f5");
    assert_eq!(
        (take(&log_a), take(&log_b)),
        (vec!["test.one".to_owned()], vec!["test.one".to_owned()])
    );

    in_a.app.registry.unregister("test").unwrap();
    in_a.settle();
    for _ in 0..2 {
        in_a.press("f5");
        assert_eq!(take(&log_a), [""; 0], "gone from the first project");
        in_b.press("f5");
        assert_eq!(take(&log_b), ["test.one"], "the second one keeps the key");
    }
}

/// A file that is downloaded slowly, and how many times it was.
struct Slow {
    fetched: AtomicUsize,
}

const CONTENT: &str = "the same file for both projects\n";
const CONTENT_SHA512: &str =
    "KTZu427JnN4PyQEJDo0plBqM91Fjw9tIGGBlztxnVnAoya3JBX73VNOOhz/n50LLPPHgrkoJqsXCz0eLv7TCGw==";
const DOWNLOAD: &str = "downloading.file";

impl Fetch for Slow {
    fn fetch(&self, _: &str, file: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
        self.fetched.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(file, CONTENT).map_err(|error| error.to_string())
    }
}

fn with_a_download(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = register_builtin_plugins(registry, host);
    let download = Download {
        id: DOWNLOAD.into(),
        url: "https://example.org/files/same.txt".into(),
        sha512: CONTENT_SHA512.into(),
        content: DownloadContent::File,
    };
    let downloading = plugin("downloading", vec![download.into()]);
    errors.extend(registry.register(downloading, TrustLevel::BuiltIn).err());
    errors
}

/// UI-8, SEC-3: the directory of downloads is the user's: two projects that ask for the same file at the
/// same time get it downloaded once.
#[gpui_kit::test]
fn ui8_two_projects_download_the_same_file_once(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let slow = Arc::new(Slow {
        fetched: AtomicUsize::new(0),
    });
    let startup = |profile: &Rc<Profile>| Startup {
        register_plugins: with_a_download,
        fetch: slow.clone(),
        ..profile.startup()
    };
    let in_a = a.start_with(startup(&a), cx);
    let in_b = b.open_with_in(startup(&b), &in_a);
    in_a.cx.borrow().executor().allow_parking();
    let got = Arc::new(Mutex::new(Vec::new()));
    for running in [&in_a, &in_b] {
        let (downloads, got) = (running.app.downloads.clone(), got.clone());
        std::thread::spawn(move || {
            let path = wait(downloads.fetch(DOWNLOAD.into()));
            got.lock().unwrap().push(path);
        });
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while got.lock().unwrap().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        in_a.settle();
    }
    let got = got.lock().unwrap().clone();
    assert_eq!(got.len(), 2, "both got an answer");
    let paths: Vec<_> = got.into_iter().map(|path| path.unwrap()).collect();
    assert_eq!(paths[0], paths[1]);
    assert_eq!(slow.fetched.load(Ordering::SeqCst), 1, "downloaded once");
    let file = Path::new(&paths[0]).join("same.txt");
    assert_eq!(std::fs::read_to_string(file).unwrap(), CONTENT);
}

// The question before quitting or closing while other windows stay usable (docs/decisions/0044).

/// The name of the directory of a project, as the lines of a question about several projects say it.
fn project_name(profile: &Profile) -> String {
    let name = profile.project().file_name().unwrap();
    name.to_string_lossy().into_owned()
}

/// ED-5, UI-8: the question before quitting is open in one window, and the user changes a document in
/// another window meanwhile; "Save All" writes that change too before the application quits.
#[gpui_kit::test]
fn ed5_ui8_save_all_writes_what_another_window_changed_while_the_question_was_open(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.settle();
    assert_eq!(
        in_a.quit_question(),
        Some(format!("{}: {FILE}", project_name(&a)))
    );
    // Meanwhile, in the other window.
    in_b.open_file(OTHER_FILE);
    in_b.type_text("// b\n");
    in_a.press_button(SAVE_AND_QUIT_ID);
    assert_eq!(in_a.quits.get(), 1);
    assert_eq!(in_a.file_on_disk(FILE).as_deref(), Some("// a\nlet a;\n"));
    assert_eq!(
        in_b.file_on_disk(OTHER_FILE).as_deref(),
        Some("// b\nlet o;\n"),
        "the change made while the question was open is written too"
    );
}

/// ED-5, UI-8: after "Do Not Save", a document that changed in another window since the question is asked
/// about in a new question; the one that was listed is not.
#[gpui_kit::test]
fn ed5_ui8_do_not_save_asks_about_what_another_window_changed_since_the_question(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.settle();
    in_b.open_file(OTHER_FILE);
    in_b.type_text("// b\n");
    in_a.press_button(QUIT_WITHOUT_SAVING_ID);
    assert_eq!(in_a.quits.get(), 0, "asks about the new change first");
    assert_eq!(
        in_a.quit_question(),
        Some(format!("{}: {OTHER_FILE}", project_name(&b))),
        "only the document that was not asked about"
    );
    in_a.press_button(QUIT_WITHOUT_SAVING_ID);
    assert_eq!(in_a.quits.get(), 1);
    assert_eq!(in_a.file_on_disk(FILE).as_deref(), Some("let a;\n"));
    assert_eq!(in_b.file_on_disk(OTHER_FILE).as_deref(), Some("let o;\n"));
}

/// ED-5, UI-8: with the autosave of the settings by default, the question is about a document whose file
/// changed on the disk; what the user typed in another window meanwhile is written before the application
/// quits, whatever the answer but "Cancel".
#[gpui_kit::test]
fn ed5_ui8_with_autosave_a_change_of_another_window_is_written_before_quitting(
    cx: &mut TestAppContext,
) {
    for answer in [SAVE_AND_QUIT_ID, QUIT_WITHOUT_SAVING_ID] {
        let a = Profile::new();
        let b = a.of_the_same_user();
        let in_a = a.start(cx);
        let in_b = b.open_in(&in_a);
        in_a.open_file(FILE);
        in_a.type_text("// a\n");
        in_a.write(FILE, "let theirs;\n");
        in_a.app.runner.run(QUIT, &in_a.context());
        in_a.settle();
        let asked = in_a.quit_question().expect("the conflict is asked about");
        assert!(asked.contains(FILE), "{asked}");
        in_b.open_file(OTHER_FILE);
        in_b.type_text("// b\n");
        in_a.press_button(answer);
        assert_eq!(in_a.quits.get(), 1, "{answer}");
        assert_eq!(
            in_b.file_on_disk(OTHER_FILE).as_deref(),
            Some("// b\nlet o;\n"),
            "{answer}: written before quitting"
        );
        drop((in_a, in_b));
    }
}

/// UI-8: Cmd+Q in one window while another one asks before its project closes is not dropped: the
/// question about one project gives way to the question about every project.
#[gpui_kit::test]
fn ui8_quitting_while_another_window_asks_before_closing_asks_about_everything(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_b.open_file(OTHER_FILE);
    in_b.type_text("// b\n");
    assert!(!in_a.close_window(), "asks first");
    in_a.settle();
    assert_eq!(in_a.quit_question().as_deref(), Some(FILE));
    in_b.app.runner.run(QUIT, &in_b.context());
    in_b.settle();
    assert_eq!(in_a.quit_question(), None, "the narrower question gave way");
    assert_eq!(
        in_b.quit_question(),
        Some(format!(
            "{}: {FILE}\n{}: {OTHER_FILE}",
            project_name(&a),
            project_name(&b)
        ))
    );
    in_b.press_button(SAVE_AND_QUIT_ID);
    assert_eq!(in_b.quits.get(), 1);
    assert_eq!(in_a.file_on_disk(FILE).as_deref(), Some("// a\nlet a;\n"));
    assert_eq!(
        in_b.file_on_disk(OTHER_FILE).as_deref(),
        Some("// b\nlet o;\n")
    );
}

/// UI-8: the close button of a window while the question before quitting is open in another one brings
/// that question to the front; nothing else happens.
#[gpui_kit::test]
fn ui8_closing_while_the_question_before_quitting_is_open_brings_it_to_the_front(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let in_a = a.start(cx);
    let in_b = b.open_in(&in_a);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.settle();
    assert!(in_a.quit_question().is_some());
    in_b.update(|window, _| window.activate_window());
    in_b.settle();
    assert!(!in_b.close_window(), "the window stays");
    in_b.settle();
    let active = in_b.cx.borrow().read(|cx| cx.active_window());
    assert_eq!(
        active,
        Some(in_a.app.window),
        "the question comes to the front"
    );
    assert_eq!(in_b.quit_question(), None, "no second question");
    assert!(in_b.is_open());
    assert_eq!(in_a.quits.get(), 0);
    assert!(in_a.quit_question().is_some(), "the question is still open");
}

/// ED-5: two quits in a row write first and quit once; a quit while a document is written waits for it.
#[gpui_kit::test]
fn ed5_two_quits_in_a_row_and_a_quit_while_writing_quit_once_after_the_writes(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let in_a = a.start(cx);
    in_a.open_file(FILE);
    in_a.type_text("// a\n");
    in_a.app
        .runner
        .run(webcyclone_editor::SAVE, &in_a.context());
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.settle();
    assert_eq!(in_a.quits.get(), 1, "quits once");
    assert_eq!(
        in_a.file_at_quit.borrow().as_deref(),
        Some("// a\nlet a;\n"),
        "written before quitting"
    );
}

/// The first download is never done: it waits until it is cancelled, having written a part of the file.
/// The next one writes the file.
struct StopsTheFirstTime {
    fetched: AtomicUsize,
}

impl Fetch for StopsTheFirstTime {
    fn fetch(&self, _: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        if self.fetched.fetch_add(1, Ordering::SeqCst) > 0 {
            return std::fs::write(file, CONTENT).map_err(|error| error.to_string());
        }
        std::fs::write(file, "a part of the").map_err(|error| error.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(20);
        while !cancelled() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("cancelled".into())
    }
}

/// UI-8, SEC-3: a project closes while it downloads the file of a plugin, and another project asks for the
/// same file: what the closed one wrote neither stops nor spoils it, and nothing of it is left behind
/// (docs/decisions/0044).
#[gpui_kit::test]
fn ui8_a_download_of_a_project_that_closes_spoils_nothing_of_another_one(cx: &mut TestAppContext) {
    let a = Profile::new();
    let b = a.of_the_same_user();
    let stops = Arc::new(StopsTheFirstTime {
        fetched: AtomicUsize::new(0),
    });
    let startup = |profile: &Rc<Profile>| Startup {
        register_plugins: with_a_download,
        fetch: stops.clone(),
        ..profile.startup()
    };
    let in_a = a.start_with(startup(&a), cx);
    let in_b = b.open_with_in(startup(&b), &in_a);
    in_a.cx.borrow().executor().allow_parking();
    let downloads = a.startup().paths.unwrap().downloads();
    let of_a = in_a.app.downloads.clone();
    let downloading = in_a
        .cx
        .borrow()
        .executor()
        .spawn(async move { of_a.fetch(DOWNLOAD.into()).await });
    let deadline = Instant::now() + Duration::from_secs(20);
    while stops.fetched.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        in_a.settle();
    }
    assert_eq!(stops.fetched.load(Ordering::SeqCst), 1, "A downloads");
    // A closes: what it runs is dropped, as its runtime drops it.
    drop(downloading);
    assert!(!in_a.close_window(), "asks first, or closes later");
    in_a.settle();

    let of_b = in_b.app.downloads.clone();
    let path = Arc::new(Mutex::new(None));
    let got = path.clone();
    std::thread::spawn(move || *got.lock().unwrap() = Some(wait(of_b.fetch(DOWNLOAD.into()))));
    let deadline = Instant::now() + Duration::from_secs(20);
    while path.lock().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        in_b.settle();
    }
    let path = path
        .lock()
        .unwrap()
        .take()
        .expect("B gets an answer")
        .unwrap();
    let file = Path::new(&path).join("same.txt");
    assert_eq!(std::fs::read_to_string(file).unwrap(), CONTENT);
    let deadline = Instant::now() + Duration::from_secs(5);
    let left = || {
        let entries = std::fs::read_dir(&downloads).unwrap().flatten();
        let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
        names
            .filter(|name| name.starts_with(".partial"))
            .collect::<Vec<_>>()
    };
    while !left().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(left(), [""; 0], "nothing of the download of A is left");
}

/// UI-8, ED-5: a project inside another one (B is a directory of A) has the same file open in both: what
/// one saves the other reads, and a change of the other is never written over without a word — it is a
/// conflict, and quitting asks about it (docs/decisions/0044).
#[gpui_kit::test]
fn ui8_ed5_a_file_of_a_project_inside_another_one_is_never_written_over_silently(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    std::fs::write(a.settings(), "[editor]\nautosave = false\n").unwrap();
    let inner = a.project().join("sub");
    std::fs::create_dir_all(&inner).unwrap();
    let file = inner.join("f.ts");
    std::fs::write(&file, "let f;\n").unwrap();
    let in_a = a.start(cx);
    let in_b = a.open_with_in(
        Startup {
            project: inner.clone(),
            ..a.startup()
        },
        &in_a,
    );
    in_a.open_file("sub/f.ts");
    in_b.open_file("f.ts");
    let text_in_b = || {
        let documents = in_b.documents();
        let (_, text, modified, conflict) = documents
            .into_iter()
            .find(|(name, ..)| name == "f.ts")
            .expect("open in B");
        (text, modified, conflict)
    };

    // A saves: B, without changes of its own, reads what A wrote.
    in_a.type_text("// a\n");
    in_a.app
        .runner
        .run(webcyclone_editor::SAVE, &in_a.context());
    in_a.settle();
    in_b.app.watcher.saw(&file, false);
    in_b.settle();
    assert_eq!(text_in_b(), ("// a\nlet f;\n".to_owned(), false, false));

    // B changes it, A saves again: B keeps its change and is told that the file changed.
    in_b.type_text("// b\n");
    in_a.type_text("// a2\n");
    in_a.app
        .runner
        .run(webcyclone_editor::SAVE, &in_a.context());
    in_a.settle();
    in_b.app.watcher.saw(&file, false);
    in_b.settle();
    let (text, modified, conflict) = text_in_b();
    assert!(text.starts_with("// b\n"), "{text:?}");
    assert!(modified && conflict, "a conflict, not a silent write over");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "// a\n// a2\nlet f;\n",
        "what A saved"
    );
    in_a.app.runner.run(QUIT, &in_a.context());
    in_a.settle();
    let asked = in_a.quit_question().expect("quitting asks");
    assert!(
        asked.contains("f.ts (the file changed on the disk)"),
        "{asked}"
    );
}
