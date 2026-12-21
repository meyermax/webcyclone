//! The bar of the filters of the log and the panel of its commit with the real plugin git (UI-26, step 6b,
//! docs/decisions/0151): the field "Text or hash" with `.*` and `Cc`, the filters Branch, User, Date and Paths with
//! their lists and their "×", the bar and the menu of the files of a commit — each a command of the registry, from its
//! button, from Find Action and by its keys of the keymap data. What each filter takes on a repository is in
//! `tests/builtin/git/log.rs`. The plugin reads git on threads of its own: these tests allow the executor of GPUI to
//! wait for them and wait in real time.

use std::{
    cell::Cell,
    path::Path,
    process::Command,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

use gpui_kit::{Entity, Focusable as _, Role, TestAppContext, test::TestWindowExt as _};
use tempfile::TempDir;
use webcyclone_app::{PluginWithViews, RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::{
    log::{
        DateFilter,
        commands::{
            COLLAPSE_ALL, COPY_PATH, COPY_REVISION, EXPAND_ALL, FILTER_BRANCH, FILTER_PATH,
            FOCUS_SEARCH, JUMP_TO_SOURCE, SHOW_DIFF, TOGGLE, WINDOW,
        },
    },
    views::{
        DiffView, GitWindow, LogView,
        log::{
            BRANCH_ID, DATE_ID, MATCH_CASE_ID, PATHS_ID, REGEX_ID, SEARCH_ID, USER_ID, file_row_id,
            log_row_id, panel_button_id, reset_id,
        },
    },
};
use webcyclone_core::{
    Registry,
    api::{Host, Plugin, commands::Argument},
};
use webcyclone_view_api::{NativeViews, elements::MenuLine};

use crate::support::{Profile, Running};

/// `git` with a configuration of the test, each commit a minute after the one before.
struct Git {
    home: TempDir,
    clock: Cell<i64>,
}

impl Git {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("gitconfig"),
            "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
             [core]\n\tautocrlf = false\n",
        )
        .unwrap();
        Self {
            home,
            clock: Cell::new(1_700_000_000),
        }
    }

    fn run(&self, directory: &Path, arguments: &[&str]) -> String {
        let home = self.home.path();
        self.clock.set(self.clock.get() + 60);
        let date = format!("@{} +0000", self.clock.get());
        let output = Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git is installed");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn commit(&self, root: &Path, file: &str, text: &str, message: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self.run(root, &["add", file]);
        self.run(root, &["commit", "-q", "-m", message]);
    }
}

/// The configuration of the `git` of the test, for the runs of the plugin too.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();

fn git_with_views(host: Host) -> (Plugin, NativeViews) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    (plugin, views)
}

fn views_with_real_git(registry: &Registry, host: &Host) -> RegisteredViews {
    let git: PluginWithViews = ("git", git_with_views);
    register_views(registry, host, [git])
}

/// A project in a repository: `main` with a login fixed in two commits, one of them in its body only, a commit of the
/// files of `src/components` and `src/views`, a branch `side` merged back, and the tag `v1.0` on it.
fn repository(git: &Git) -> Rc<Profile> {
    let profile = Profile::new();
    let root = profile.project();
    git.run(root, &["init", "-q", "-b", "main"]);
    git.run(root, &["add", "."]);
    git.run(root, &["commit", "-q", "-m", "first"]);
    git.commit(root, "src/login.ts", "let login;\n", "Fix the login");
    git.run(root, &["switch", "-q", "-c", "side"]);
    git.commit(root, "src/side.ts", "let side;\n", "side work");
    git.run(root, &["switch", "-q", "main"]);
    let root_path = root.to_owned();
    for file in [
        "src/components/a.ts",
        "src/components/b.ts",
        "src/views/c.ts",
    ] {
        let path = root_path.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "let x;\n").unwrap();
        git.run(root, &["add", file]);
    }
    git.run(
        root,
        &[
            "commit",
            "-q",
            "-m",
            "Three files\n\nThe body tells of a LOGIN screen",
        ],
    );
    git.run(root, &["merge", "-q", "--no-ff", "--no-edit", "side"]);
    git.run(root, &["tag", "v1.0"]);
    profile
}

fn start(git: &Git, profile: &Rc<Profile>, cx: &mut TestAppContext) -> Running {
    let home = git.home.path();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home.to_str().unwrap().into()),
        ("XDG_CONFIG_HOME".into(), home.to_str().unwrap().into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        (
            "GIT_CONFIG_GLOBAL".into(),
            home.join("gitconfig").to_str().unwrap().into(),
        ),
    ]);
    // The plugin reads git on threads of its own.
    cx.executor().allow_parking();
    let startup = Startup {
        register_plugins_with_views: views_with_real_git,
        ..profile.startup()
    };
    profile.start_with(startup, cx)
}

fn view(running: &Running) -> Entity<LogView> {
    running.cx.borrow().read(|cx| {
        let panel = running.app.main_window.read(cx).tool_window(WINDOW, cx);
        let view = panel.and_then(|panel| Some(panel.read(cx).native_view()?.view().clone()));
        let window: Entity<GitWindow> = view.expect("the window Git").downcast().unwrap();
        window.read(cx).log().clone()
    })
}

fn log<R>(running: &Running, read: impl FnOnce(&LogView) -> R) -> R {
    let view = view(running);
    running.cx.borrow().read(|cx| read(view.read(cx)))
}

fn wait(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        running.settle();
        if done(running) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} did not happen; the messages: {:?}",
            running.messages()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Shows the window Git, taller, and waits for the log.
fn show(running: &Running) {
    running.execute(TOGGLE, Vec::new());
    for _ in 0..12 {
        running.execute("ui.stretch-tool-window", Vec::new());
    }
    wait(running, "the log", |running| {
        log(running, |view| view.is_done() && !view.is_reading())
    });
}

/// The subjects of the rows in their order.
fn subjects(running: &Running) -> Vec<String> {
    log(running, |view| {
        (0..view.len())
            .map(|row| {
                let text = view.row_text(row);
                let text = text.trim_start_matches(['*', '|', '/', ' ']);
                let end = text
                    .find(" [")
                    .or_else(|| text.find(" — "))
                    .unwrap_or(text.len());
                text[..end].to_owned()
            })
            .collect()
    })
}

/// The title of the list of the core that is open.
fn list_title(running: &Running) -> Option<String> {
    running.update(|_, cx| {
        let list = running.app.main_window.read(cx).pick_list()?;
        let list = list.read(cx);
        list.is_open().then(|| list.title().to_string())
    })
}

fn search_is_focused(running: &Running) -> bool {
    let view = view(running);
    running.update(|window, cx| {
        let field = view.read(cx).search_field().clone();
        field.read(cx).focus_handle(cx).is_focused(window)
    })
}

/// The label of the element with an id, as a reader of the screen hears it.
fn label(running: &Running, id: impl Into<gpui_kit::SharedString>) -> Option<String> {
    let id = id.into();
    running.update(|window, _| {
        let found = window.try_find(id)?;
        found.label().map(str::to_owned)
    })
}

fn focus_files(running: &Running) {
    let view = view(running);
    let focus = running.update(|_, cx| view.read(cx).files_focus().clone());
    running.update(|window, cx| window.focus(&focus, cx));
    running.settle();
}

/// Whether Find Action offers an action by its title where the focus is: it lists one that cannot run in gray.
fn available(running: &Running, title: &str) -> bool {
    let catalog = running.app.runner.catalog();
    let actions = catalog.actions(&running.context(), "en").into_iter();
    actions
        .filter(|action| action.title == title)
        .any(|action| action.is_available)
}

/// The focus into the list of the log, as a click in it puts it.
fn focus_log(running: &Running) {
    let view = view(running);
    let focus = running.update(|_, cx| view.read(cx).focus_handle(cx));
    running.update(|window, cx| window.focus(&focus, cx));
    running.settle();
}

/// UI-26, UI-4, UI-1: every action of the bar of the filters and of the panel of the commit runs from its button, from
/// Find Action and by its keys of the keymap data (Cmd+F, Cmd+D, F4, ⌥⇧⌘C): the focus into the field, typing filters at
/// once, `.*` and `Cc`, the lists of the four filters, their "×" only while they are chosen, Expand and Collapse All,
/// Show Diff, Jump to Source, Copy Path and Copy Revision Number.
#[gpui_kit::test]
fn ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&git, &profile, cx);
    show(&running);
    let all = subjects(&running);
    assert_eq!(all.len(), 5, "{all:?}");

    // Cmd+F: the field; typing is the filter at once, the body of a message too.
    assert_eq!(running.shortcut(FOCUS_SEARCH).to_string(), "cmd-f");
    running.press_shortcut(FOCUS_SEARCH);
    assert!(search_is_focused(&running));
    running.type_text("login");
    wait(&running, "the commits of the text", |running| {
        log(running, |view| {
            view.is_done() && view.filter().text.is_some()
        })
    });
    assert_eq!(subjects(&running), ["Three files", "Fix the login"]);
    // `Cc`: the case of the body no longer matches.
    running.update(|window, cx| window.click(MATCH_CASE_ID, cx));
    wait(&running, "the commits of the case", |running| {
        log(running, |view| {
            view.is_done()
                && view
                    .filter()
                    .text
                    .as_ref()
                    .is_some_and(|text| text.match_case)
        })
    });
    assert_eq!(subjects(&running), ["Fix the login"]);
    assert!(
        search_is_focused(&running),
        "the button leaves the focus in the field"
    );
    running.run_from_palette("Match Case in Git Log Search");
    wait(&running, "the case is off", |running| {
        log(running, |view| {
            view.is_done()
                && view
                    .filter()
                    .text
                    .as_ref()
                    .is_some_and(|text| !text.match_case)
        })
    });
    // `.*`: a dot is any character.
    running.update(|window, cx| window.click(REGEX_ID, cx));
    running.settle();
    // Cmd+F again selects what the field has: typing replaces it.
    running.press_shortcut(FOCUS_SEARCH);
    running.type_text("l.g.n");
    wait(&running, "the commits of the expression", |running| {
        log(running, |view| {
            view.is_done() && view.filter().text.as_ref().is_some_and(|text| text.regex)
        })
    });
    assert_eq!(subjects(&running), ["Three files", "Fix the login"]);
    running.run_from_palette("Regex in Git Log Search");
    wait(&running, "the dot is a dot", |running| {
        log(running, |view| view.is_done() && view.is_empty())
    });
    running.press_shortcut(FOCUS_SEARCH);
    running.press("backspace");
    wait(&running, "every commit", |running| {
        log(running, |view| view.is_done() && view.len() == 5)
    });

    // The lists of the filters: from their buttons and from Find Action.
    for (button, title) in [
        (BRANCH_ID, "Show the Commits of a Branch"),
        (USER_ID, "Show the Commits of an Author"),
        (DATE_ID, "Show the Commits of a Time"),
        (PATHS_ID, "Show the Commits of a Folder or a File"),
    ] {
        running.update(|window, cx| window.click(button, cx));
        wait(&running, title, |running| {
            list_title(running).as_deref() == Some(title)
        });
        running.press("escape");
    }
    for (action, title) in [
        ("Filter Git Log by Branch…", "Show the Commits of a Branch"),
        ("Filter Git Log by User…", "Show the Commits of an Author"),
        ("Filter Git Log by Date…", "Show the Commits of a Time"),
        (
            "Filter Git Log by Paths…",
            "Show the Commits of a Folder or a File",
        ),
    ] {
        running.run_from_palette(action);
        wait(&running, title, |running| {
            list_title(running).as_deref() == Some(title)
        });
        running.press("escape");
    }

    // A date from its list: the button says it and has its "×"; "×" is offered only then.
    assert!(!available(&running, "Reset Date Filter of Git Log"));
    running.update(|window, cx| window.click(DATE_ID, cx));
    wait(&running, "the list of the dates", |running| {
        list_title(running).is_some()
    });
    running.input_at_once("Last 7");
    running.press("enter");
    wait(&running, "the date", |running| {
        log(running, |view| {
            view.filter().date == Some(DateFilter::Last7Days)
        })
    });
    running.settle();
    assert_eq!(
        label(&running, DATE_ID).as_deref(),
        Some("Date: Last 7 Days")
    );
    let reset_place = format!("{DATE_ID}-reset-place");
    assert_eq!(
        label(&running, reset_place.clone()).as_deref(),
        Some("Reset Date")
    );
    assert!(available(&running, "Reset Date Filter of Git Log"));
    running.update(|window, cx| window.click(reset_id(DATE_ID), cx));
    wait(&running, "the date is reset", |running| {
        log(running, |view| view.filter().date.is_none())
    });
    assert!(
        running.update(|window, _| window.try_find(reset_place.clone()).is_none()),
        "no reset while no date is chosen"
    );
    // A branch and a path, reset from Find Action.
    running.execute(
        FILTER_BRANCH,
        vec![Argument::new("branch", "refs/heads/side")],
    );
    running.execute(FILTER_PATH, vec![Argument::new("path", "src")]);
    wait(&running, "the branch and the path", |running| {
        log(running, |view| {
            view.is_done() && view.filter().path.is_some() && view.filter().branch.is_some()
        })
    });
    // `first` has the files of the project in `src`.
    assert_eq!(subjects(&running), ["side work", "Fix the login", "first"]);
    assert_eq!(label(&running, BRANCH_ID).as_deref(), Some("Branch: side"));
    assert_eq!(label(&running, PATHS_ID).as_deref(), Some("Paths: src"));
    running.run_from_palette("Reset Paths Filter of Git Log");
    running.run_from_palette("Reset Branch Filter of Git Log");
    wait(&running, "every commit again", |running| {
        log(running, |view| {
            view.is_done() && view.len() == 5 && view.filter().is_empty()
        })
    });

    // The panel of the commit of the three files: the root, the folders with their counts.
    let three = all
        .iter()
        .position(|subject| subject == "Three files")
        .unwrap();
    focus_log(&running);
    running.press("home");
    for _ in 0..three {
        running.press("down");
    }
    wait(&running, "the files of the commit", |running| {
        log(running, |view| view.panel_text().contains("c.ts"))
    });
    let files = |running: &Running| {
        log(running, |view| {
            let text = view.panel_text();
            text.lines()
                .skip_while(|line| !line.starts_with('v') && !line.starts_with('>'))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
    };
    let root = profile
        .project()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        files(&running),
        [
            format!("v {root} 3 files"),
            "  v src 3 files".into(),
            "    v components 2 files".into(),
            "      A a.ts".into(),
            "      A b.ts".into(),
            "    v views 1 file".into(),
            "      A c.ts".into(),
        ]
    );
    // Collapse All from the bar, Expand All from Find Action.
    running.update(|window, cx| window.click(panel_button_id(COLLAPSE_ALL), cx));
    running.settle();
    assert_eq!(
        files(&running),
        [format!("v {root} 3 files"), "  > src 3 files".into()]
    );
    focus_files(&running);
    running.run_from_palette("Expand All Commit Files");
    assert_eq!(files(&running).len(), 7);
    running.update(|window, cx| window.click(panel_button_id(COLLAPSE_ALL), cx));
    running.update(|window, cx| window.click(panel_button_id(EXPAND_ALL), cx));
    running.settle();
    assert_eq!(files(&running).len(), 7);

    // A file: Show Diff by Cmd+D, Copy Path from Find Action, Jump to Source from the menu.
    running.update(|window, cx| window.click(file_row_id(3), cx));
    running.settle();
    assert_eq!(running.shortcut(SHOW_DIFF).to_string(), "cmd-d");
    running.press_shortcut(SHOW_DIFF);
    wait(&running, "the difference", |running| {
        running.update(|window, cx| {
            let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
            let mut views = tabs.filter_map(|tab| {
                tab.read(cx)
                    .view()
                    .view()
                    .clone()
                    .downcast::<DiffView>()
                    .ok()
            });
            views.any(|view| !view.read(cx).is_loading())
        })
    });
    focus_files(&running);
    running.run_from_palette("Copy Path of Commit File");
    let absolute = profile.project().join("src/components/a.ts");
    let absolute = absolute.canonicalize().unwrap_or(absolute);
    let copied = running.clipboard().unwrap_or_default();
    assert_eq!(
        Path::new(&copied).canonicalize().ok().as_deref(),
        Some(absolute.as_path()),
        "{copied}"
    );
    // F4: Jump to Source of the selected file, the keys of the tree of the data.
    running.update(|window, cx| window.click(file_row_id(4), cx));
    running.settle();
    assert_eq!(running.shortcut(JUMP_TO_SOURCE).to_string(), "f4");
    running.press_shortcut(JUMP_TO_SOURCE);
    wait(&running, "b.ts in the editor", |running| {
        running.tab("src/components/b.ts").is_some()
    });
    focus_files(&running);
    running.update(|window, cx| window.right_click(file_row_id(3), cx));
    running.settle();
    let lines = log(&running, |view| view.menu_lines().map(<[MenuLine]>::to_vec)).unwrap();
    let titles: Vec<String> = lines
        .iter()
        .map(|line| match line {
            MenuLine::Separator => "—".to_owned(),
            MenuLine::Item { title, .. } => title.to_string(),
        })
        .collect();
    assert_eq!(titles, ["Show Diff", "Jump to Source", "—", "Copy Path"]);
    let commands: Vec<String> = lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Item { command, .. } => Some(command.to_string()),
            MenuLine::Separator => None,
        })
        .collect();
    assert_eq!(commands, [SHOW_DIFF, JUMP_TO_SOURCE, COPY_PATH]);
    running.update(|window, cx| {
        window.click(webcyclone_ui::tool_window_menu_item_id(JUMP_TO_SOURCE), cx)
    });
    wait(&running, "the file in the editor", |running| {
        running.tab("src/components/a.ts").is_some()
    });

    // Copy Revision Number: the button Copy and its keys.
    focus_log(&running);
    let id = log(&running, |view| view.selected_commit()).unwrap();
    running
        .update(|_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new())));
    running.update(|window, cx| window.click("copy-id", cx));
    running.settle();
    assert_eq!(running.clipboard(), Some(id.to_string()));
    running
        .update(|_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new())));
    assert_eq!(
        running.shortcut(COPY_REVISION).to_string(),
        "alt-cmd-shift-c"
    );
    running.press_shortcut(COPY_REVISION);
    running.settle();
    assert_eq!(running.clipboard(), Some(id.to_string()));
}

/// UI-26, QA-4: a reader of the screen hears the bar — the field "Text or hash", the buttons of the filters with what
/// they show, Refresh, the count — and the rows of the log with their labels after the subject.
#[gpui_kit::test]
fn ui26_the_bar_and_the_rows_for_a_reader_of_the_screen(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&git, &profile, cx);
    show(&running);
    let roles = running.update(|window, _| {
        let bar = window.find("log-bar");
        (bar.role(), bar.label().map(str::to_owned))
    });
    assert_eq!(
        roles,
        (Some(Role::Toolbar), Some("Filters of the log".into()))
    );
    let field = running.update(|window, _| {
        let field = window.within(SEARCH_ID);
        field
            .find_all_by_role(Role::TextInput)
            .first()
            .and_then(|input| input.label().map(str::to_owned))
    });
    assert_eq!(field.as_deref(), Some("Text or hash"));
    assert_eq!(label(&running, BRANCH_ID).as_deref(), Some("Branch"));
    assert_eq!(label(&running, USER_ID).as_deref(), Some("User"));
    assert_eq!(label(&running, DATE_ID).as_deref(), Some("Date"));
    assert_eq!(label(&running, PATHS_ID).as_deref(), Some("Paths"));
    assert_eq!(
        label(&running, "log-refresh-place").as_deref(),
        Some("Refresh")
    );
    assert_eq!(label(&running, "log-status").as_deref(), Some("5 commits"));
    // The merge has the labels of `main` and of the tag after its subject.
    let row = label(&running, log_row_id(0));
    let row = row.expect("a row");
    assert!(
        row.starts_with("Merge branch 'side', main, v1.0, Tester, "),
        "{row}"
    );
    running.execute(
        FILTER_BRANCH,
        vec![Argument::new("branch", "refs/heads/side")],
    );
    wait(&running, "the branch", |running| {
        log(running, |view| {
            view.is_done() && view.filter().branch.is_some()
        })
    });
    assert_eq!(label(&running, BRANCH_ID).as_deref(), Some("Branch: side"));
    assert_eq!(
        label(&running, format!("{BRANCH_ID}-reset-place")).as_deref(),
        Some("Reset Branch")
    );
}
