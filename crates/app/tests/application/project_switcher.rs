//! UI-9: the button of the project in the title bar and its list (docs/decisions/0048) — the badge and the
//! name, the open and the recent projects with their paths and branches, the search, the choice, and a disk
//! that does not answer.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{
    App, AppContext as _, Rgba, TestAppContext, component::ActiveTheme as _,
    test::TestWindowExt as _,
};
use webcyclone_app::{
    BADGE_COLORS, BADGE_LETTERS, CLOSE_PROJECT, Look, PROJECT_BUTTON_ID, RECENT_PROJECTS, Startup,
    look_at_the_disk_with, project_button, project_list, read_the_disk,
};

use crate::support::{HAS_THEMES, Profile, Running};

/// A directory of projects of the test, with the projects in it by their names.
struct Work {
    dir: tempfile::TempDir,
}

impl Work {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// A project at this path under the directory, with one file.
    fn project(&self, path: &str) -> PathBuf {
        let root = self.dir.path().join(path);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.ts"), "let a;\n").unwrap();
        root.canonicalize().unwrap()
    }
}

/// The first project of a test, in `root`.
fn start_in(profile: &Rc<Profile>, root: &Path, cx: &TestAppContext) -> Running {
    let startup = Startup {
        project: root.to_owned(),
        ..profile.startup()
    };
    profile.start_with(startup, cx)
}

/// One more project of the user, in `root`.
fn open_in(profile: &Rc<Profile>, root: &Path, running: &Running) -> Running {
    let startup = Startup {
        project: root.to_owned(),
        ..profile.startup()
    };
    profile.of_the_same_user().open_with_in(startup, running)
}

impl Running {
    fn switch(&self, command: &str) {
        self.app.runner.run(command, &self.context());
        self.settle();
    }

    /// The entries of the list over this window, with the directory of the test as `…`.
    fn list(&self, work: &Work) -> Option<Vec<String>> {
        let here = self.app.window.window_id();
        let rows = self
            .cx
            .borrow()
            .read(|cx| Some(project_list(here, cx)?.read(cx).rows()))?;
        let dir = work.dir.path().canonicalize().unwrap();
        let dir = dir.to_string_lossy().into_owned();
        Some(rows.into_iter().map(|row| row.replace(&dir, "…")).collect())
    }

    /// The entry Enter chooses.
    fn chosen(&self, work: &Work) -> Option<String> {
        let here = self.app.window.window_id();
        let dir = work.dir.path().canonicalize().unwrap();
        let dir = dir.to_string_lossy().into_owned();
        let chosen = self
            .cx
            .borrow()
            .read(|cx| project_list(here, cx)?.read(cx).highlighted(cx))?;
        Some(chosen.replace(&dir, "…"))
    }

    fn button_label(&self) -> String {
        self.update(|window, _| {
            let button = window.find(PROJECT_BUTTON_ID);
            button.label().unwrap_or_default().to_owned()
        })
    }

    fn in_front(&self) -> Option<gpui_kit::AnyWindowHandle> {
        self.cx.borrow().update(|cx| {
            let front = webcyclone_app::active_project(cx);
            front.map(|app| app.window)
        })
    }
}

/// UI-9: the button has the badge and the name of the project, the name a namesake has in its tab, and the
/// whole path where the pointer rests.
#[gpui_kit::test]
fn ui9_the_button_has_the_name_of_the_project_and_of_its_namesakes(cx: &mut TestAppContext) {
    let work = Work::new();
    let (one, two) = (work.project("work/app"), work.project("home/app"));
    let profile = Profile::new();
    let in_one = start_in(&profile, &one, cx);
    assert_eq!(
        in_one.button_label(),
        "Project app: open projects and recent ones"
    );
    let in_two = open_in(&profile, &two, &in_one);
    in_one.settle();
    assert_eq!(
        in_one.button_label(),
        "Project app — work: open projects and recent ones"
    );
    assert_eq!(
        in_two.button_label(),
        "Project app — home: open projects and recent ones"
    );
    let root = in_two.cx.borrow().read(|cx| {
        let here = in_two.app.window.window_id();
        project_button(here, cx).map(|button| button.read(cx).root().to_owned())
    });
    assert_eq!(
        root.as_deref(),
        Some(two.as_path()),
        "the path of the tooltip"
    );
}

/// UI-9: a click on the button opens the list with the focus in it, a second click closes it, Escape too;
/// the focus goes back where it was.
#[gpui_kit::test]
fn ui9_a_click_on_the_button_opens_the_list_and_escape_closes_it(cx: &mut TestAppContext) {
    let work = Work::new();
    let profile = Profile::new();
    let running = start_in(&profile, &work.project("alpha"), cx);
    running.open_file("a.ts");
    let focused = |running: &Running| running.update(|window, cx| window.focused(cx));
    let before = focused(&running);
    assert!(before.is_some());

    running.update(|window, cx| window.click(PROJECT_BUTTON_ID, cx));
    running.settle();
    let list = running.list(&work).expect("a click opens the list");
    assert_eq!(
        list,
        ["Open…", "# Open Projects", "alpha — …/alpha (this window)"]
    );
    assert_ne!(focused(&running), before, "the list has the focus");
    // What is typed goes to the list.
    running.input_at_once("zzz");
    assert_eq!(running.list(&work).unwrap(), [""; 0]);

    running.update(|window, cx| window.click(PROJECT_BUTTON_ID, cx));
    running.settle();
    assert_eq!(running.list(&work), None, "a second click closes it");
    assert_eq!(focused(&running), before, "the focus is back");

    running.update(|window, cx| window.click(PROJECT_BUTTON_ID, cx));
    running.settle();
    assert!(running.list(&work).is_some());
    // Escape closes it at once, also with a query.
    running.input_at_once("al");
    running.press("escape");
    assert_eq!(running.list(&work), None, "Escape closes it");
    assert_eq!(focused(&running), before);
    // The editor has the keys again.
    running.press("x");
    let documents = running.documents();
    assert_eq!(documents[0].1, "xlet a;\n", "{documents:?}");
}

/// UI-9: with one, two and three projects — the open ones in the order of the windows, the one of the window
/// marked; a closed one is among the recent ones; the list opened to go to another project highlights the
/// first other open one.
#[gpui_kit::test]
fn ui9_the_list_has_the_open_projects_in_order_then_the_recent_ones(cx: &mut TestAppContext) {
    let work = Work::new();
    let [a, b, c] = ["alpha", "beta", "gamma"].map(|name| work.project(name));
    let profile = Profile::new();
    let in_a = start_in(&profile, &a, cx);
    in_a.switch(RECENT_PROJECTS);
    assert_eq!(
        in_a.list(&work).unwrap(),
        ["Open…", "# Open Projects", "alpha — …/alpha (this window)"]
    );
    assert_eq!(in_a.chosen(&work).as_deref(), Some("Open…"), "nothing else");
    in_a.press("escape");

    let in_b = open_in(&profile, &b, &in_a);
    in_b.switch(RECENT_PROJECTS);
    assert_eq!(
        in_b.list(&work).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "alpha — …/alpha",
            "beta — …/beta (this window)"
        ]
    );
    assert_eq!(in_b.chosen(&work).as_deref(), Some("alpha — …/alpha"));
    in_b.press("escape");

    let in_c = open_in(&profile, &c, &in_a);
    in_c.switch(RECENT_PROJECTS);
    assert_eq!(
        in_c.list(&work).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "alpha — …/alpha",
            "beta — …/beta",
            "gamma — …/gamma (this window)"
        ]
    );
    in_c.press("escape");

    in_b.switch(CLOSE_PROJECT);
    in_c.switch(RECENT_PROJECTS);
    assert_eq!(
        in_c.list(&work).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "alpha — …/alpha",
            "gamma — …/gamma (this window)",
            "# Recent Projects",
            "beta — …/beta"
        ]
    );
    // Down from the first other open project: past the current one, to the recent one; Enter opens it.
    assert_eq!(in_c.chosen(&work).as_deref(), Some("alpha — …/alpha"));
    in_c.press("down");
    in_c.press("down");
    assert_eq!(in_c.chosen(&work).as_deref(), Some("beta — …/beta"));
    in_c.press("enter");
    assert_eq!(in_c.list(&work), None);
    let open = in_c.cx.borrow().update(webcyclone_app::projects);
    let roots: Vec<_> = open.iter().map(|app| app.paths.root().to_owned()).collect();
    assert_eq!(
        roots,
        [a.clone(), c.clone(), b.clone()],
        "beta opened again"
    );

    // Enter on an open one brings it to the front.
    in_c.switch(RECENT_PROJECTS);
    in_c.press("enter");
    assert_eq!(in_c.in_front(), Some(in_a.app.window), "alpha in front");
}

/// UI-9: Open… is the first entry and asks the system for a directory.
#[gpui_kit::test]
fn ui9_open_asks_for_a_directory(cx: &mut TestAppContext) {
    let work = Work::new();
    let profile = Profile::new();
    let running = start_in(&profile, &work.project("alpha"), cx);
    running.switch(RECENT_PROJECTS);
    assert_eq!(running.chosen(&work).as_deref(), Some("Open…"));
    running.press("enter");
    assert_eq!(running.list(&work), None);
    assert!(running.picks_a_directory(), "the system is asked");
    running.cx.borrow().simulate_path_prompt_response(|_| None);
    running.settle();
}

/// UI-9: typing finds the projects whose name matches before the ones whose path only matches; among equal
/// ones the last opened first. Recent Projects before this list put the last opened first whatever matched
/// (docs/plans/stage-2a/report-step-4-acceptance.md).
#[gpui_kit::test]
fn ui9_typing_finds_names_before_paths_the_last_opened_first(cx: &mut TestAppContext) {
    let work = Work::new();
    let old = work.project("alpha-old");
    let service = work.project("alpha-service");
    let beside = work.project("alpha-group/gamma");
    let profile = Profile::new();
    let in_old = start_in(&profile, &old, cx);
    let in_service = open_in(&profile, &service, &in_old);
    let in_beside = open_in(&profile, &beside, &in_old);
    in_old.switch(CLOSE_PROJECT);
    drop(in_service);

    in_beside.switch(RECENT_PROJECTS);
    in_beside.input_at_once("alpha");
    let rows = in_beside.list(&work).unwrap();
    assert_eq!(
        rows[..2],
        [
            "alpha-service — …/alpha-service (open)",
            "alpha-old — …/alpha-old"
        ],
        "the names first, the last opened first: {rows:?}"
    );
    assert_eq!(
        rows[2], "gamma — …/alpha-group/gamma (this window)",
        "the path after: {rows:?}"
    );
    assert_eq!(
        in_beside.chosen(&work).as_deref(),
        Some("alpha-service — …/alpha-service (open)")
    );
    // By a part of the path only.
    in_beside.press("escape");
    in_beside.switch(RECENT_PROJECTS);
    in_beside.input_at_once("group/gam");
    assert_eq!(
        in_beside.list(&work).unwrap(),
        ["gamma — …/alpha-group/gamma (this window)"]
    );
    // Nothing.
    in_beside.press("escape");
    in_beside.switch(RECENT_PROJECTS);
    in_beside.input_at_once("нет такого");
    assert_eq!(in_beside.list(&work).unwrap(), [""; 0]);
    in_beside.press("enter");
    assert!(in_beside.list(&work).is_some(), "nothing to choose");
}

/// UI-9: every row has the branch of the repository of its directory: a branch, a branch with `/`, a detached
/// head, a working tree of `git worktree`; none without `.git`. The directory that is gone is marked and not
/// chosen.
///
/// The query `gone` finds a project by its path too. It found the other projects whenever the temporary
/// directory of the test had the letters o and n after the g of `…0000gp/T/` (`.tmpo3Xn2k/feature`): about one
/// run in seventy, and then `feature` was highlighted — rightly — where the test wanted nothing (the flaky
/// test of stage 3, docs/plans/stage-3/report-step-12-fixes-b.md). Now the other projects are always under
/// `gone-paths`: the query finds them every time, and the gone one is still never chosen.
#[gpui_kit::test]
fn ui9_the_rows_have_the_branches_of_their_repositories(cx: &mut TestAppContext) {
    let work = Work::new();
    let [main, feature, detached, tree, plain] = ["main", "feature", "detached", "tree", "plain"]
        .map(|name| work.project(&format!("gone-paths/{name}")));
    let gone = work.project("gone");
    let head = |root: &Path, text: &str| {
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), text).unwrap();
    };
    head(&main, "ref: refs/heads/main\n");
    head(&feature, "ref: refs/heads/feature/ui-9\n");
    head(&detached, "8ac4ff7d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b\n");
    let linked = main.join(".git/worktrees/tree");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("HEAD"), "ref: refs/heads/other\n").unwrap();
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", linked.display())).unwrap();
    head(&gone, "ref: refs/heads/gone\n");

    let profile = Profile::new();
    let running = start_in(&profile, &main, cx);
    for root in [&gone, &plain, &tree, &detached, &feature] {
        let other = open_in(&profile, root, &running);
        other.switch(CLOSE_PROJECT);
    }
    std::fs::rename(&gone, work.dir.path().join("away")).unwrap();
    running.switch(RECENT_PROJECTS);
    assert_eq!(
        running.list(&work).unwrap(),
        [
            "Open…",
            "# Open Projects",
            "main — …/gone-paths/main — main (this window)",
            "# Recent Projects",
            "feature — …/gone-paths/feature — feature/ui-9",
            "detached — …/gone-paths/detached — 8ac4ff7",
            "tree — …/gone-paths/tree — other",
            "plain — …/gone-paths/plain",
            "gone — …/gone (not on the disk)"
        ]
    );
    running.input_at_once("gone");
    let found = running.list(&work).unwrap();
    assert_eq!(
        found.first().map(String::as_str),
        Some("gone — …/gone (not on the disk)"),
        "the name first, then the paths: {found:?}"
    );
    assert_eq!(
        running.chosen(&work).as_deref(),
        Some("feature — …/gone-paths/feature — feature/ui-9"),
        "a directory that is gone is not chosen: the first project found by its path is"
    );
    running.press("enter");
    let open = running.cx.borrow().update(webcyclone_app::projects);
    let roots: Vec<PathBuf> = open
        .iter()
        .map(|project| project.paths.root().to_owned())
        .collect();
    assert!(
        !roots.contains(&gone),
        "the directory that is gone opened: {roots:?}"
    );
    assert_eq!(open.len(), 2, "feature opens");
}

/// UI-9 (the hypothesis of step 11 on the flaky test): the disk answers after the user typed a query and before
/// the list was drawn with it. The highlight the answer keeps is the one of the rows the user saw; a query that
/// changed the rows since highlights by its own rule — not the row that has the old place in the new rows.
#[gpui_kit::test]
fn ui9_an_answer_of_the_disk_between_a_query_and_its_frame_keeps_the_highlight_of_the_query(
    cx: &mut TestAppContext,
) {
    let work = Work::new();
    // `proj` finds the project of the window by its name, the other one by its path: the one of the window
    // comes first, and the rule highlights the other one.
    let (one, two) = (work.project("proj-one"), work.project("proj-dir/other"));
    let profile = Profile::new();
    let running = start_in(&profile, &one, cx);
    open_in(&profile, &two, &running).switch(CLOSE_PROJECT);
    // The disk of `proj-two` answers when the test says so.
    let (answer, answered) = async_channel::unbounded::<Look>();
    let late = two.clone();
    running.cx.borrow().update(|cx| {
        look_at_the_disk_with(
            Rc::new(move |root, cx: &App| {
                let answered = answered.clone();
                match root == late {
                    true => cx
                        .background_spawn(async move { answered.recv().await.unwrap_or_default() }),
                    false => cx.background_spawn(async move { read_the_disk(&root) }),
                }
            }),
            cx,
        );
    });
    running.switch(RECENT_PROJECTS);
    assert_eq!(
        running.chosen(&work).as_deref(),
        Some("other — …/proj-dir/other")
    );
    // The query and its rows, without a frame: the window draws them later.
    running.update(|window, cx| {
        window.render_frame(cx);
        let key = gpui_kit::Keystroke::parse_with_os("p", cx.platform_info().os).unwrap();
        let key = gpui_kit::Keystroke {
            key_char: Some("proj".into()),
            ..key
        };
        window.dispatch_keystroke(key, cx);
    });
    let look = Look {
        is_there: true,
        branch: None,
    };
    answer.try_send(look).unwrap();
    running.cx.borrow().run_until_parked();
    running.settle();
    assert_eq!(
        running.list(&work).unwrap(),
        [
            "proj-one — …/proj-one (this window)",
            "other — …/proj-dir/other"
        ]
    );
    assert_eq!(
        running.chosen(&work).as_deref(),
        Some("other — …/proj-dir/other"),
        "the answer of the disk put the highlight on the row that had the old place"
    );
}

/// UI-9, AR-4: the list opens at once whatever the disk does, and works; what the disk says after the limit
/// is not shown.
#[gpui_kit::test]
fn ui9_ar4_the_list_does_not_wait_for_the_disk(cx: &mut TestAppContext) {
    let work = Work::new();
    let (fast, slow) = (work.project("fast"), work.project("slow"));
    for root in [&fast, &slow] {
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }
    let profile = Profile::new();
    let running = start_in(&profile, &fast, cx);
    open_in(&profile, &slow, &running).switch(CLOSE_PROJECT);
    // The disk of `slow` answers when the test says so, to every list that asked.
    let (answer, answered) = async_channel::unbounded::<Look>();
    let slow_root = slow.clone();
    running.cx.borrow().update(|cx| {
        look_at_the_disk_with(
            Rc::new(move |root, cx: &App| {
                let answered = answered.clone();
                match root == slow_root {
                    true => cx
                        .background_spawn(async move { answered.recv().await.unwrap_or_default() }),
                    false => cx.background_spawn(async move { read_the_disk(&root) }),
                }
            }),
            cx,
        );
    });

    running.switch(RECENT_PROJECTS);
    let open = [
        "Open…",
        "# Open Projects",
        "fast — …/fast — main (this window)",
        "# Recent Projects",
        "slow — …/slow",
    ];
    assert_eq!(
        running.list(&work).unwrap(),
        open,
        "at once, without the slow one"
    );
    running.press("escape");
    running.switch(RECENT_PROJECTS);
    assert_eq!(running.chosen(&work).as_deref(), Some("slow — …/slow"));

    let executor = running.cx.borrow().executor();
    executor.advance_clock(Duration::from_secs(2));
    let late = Look {
        is_there: false,
        branch: Some("late".into()),
    };
    // The list that was closed asked too.
    for _ in 0..2 {
        answer.try_send(late.clone()).unwrap();
    }
    running.settle();
    assert_eq!(running.list(&work).unwrap(), open, "too late: not shown");
    running.press("enter");
    let open = running.cx.borrow().update(webcyclone_app::projects);
    assert_eq!(open.len(), 2, "the slow one opens");
}

fn luminance(color: Rgba) -> f32 {
    let channel = |value: f32| match value <= 0.04045 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// UI-9, UI-5: in the light and the dark theme the letters of every badge have a contrast of 4.5:1, and the
/// badge stands out of the title bar and of the list (2:1).
#[gpui_kit::test]
fn ui9_ui5_the_badges_can_be_read_in_both_themes(cx: &mut TestAppContext) {
    if !HAS_THEMES {
        return;
    }
    for theme in ["themes.light", "themes.dark"] {
        let profile = Profile::new();
        std::fs::write(profile.settings(), format!("[ui]\ntheme = \"{theme}\"\n")).unwrap();
        let running = profile.start(cx);
        let backgrounds = running.cx.borrow().read(|cx| {
            let theme = cx.theme();
            [theme.title_bar, theme.popover, theme.background].map(Rgba::from)
        });
        for color in BADGE_COLORS {
            let badge = gpui_kit::rgb(color);
            let letters = contrast(gpui_kit::rgb(BADGE_LETTERS), badge);
            assert!(letters >= 4.5, "{theme}: #{color:06x}: {letters:.2}");
            for background in backgrounds {
                let found = contrast(badge, background);
                assert!(
                    found >= 2.,
                    "{theme}: #{color:06x} on {background:?}: {found:.2}"
                );
            }
        }
    }
}
