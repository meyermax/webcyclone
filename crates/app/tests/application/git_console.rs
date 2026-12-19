//! UI-25 (docs/decisions/0150): the tabs of the content in the title of a tool window — with the window Git, whose
//! tabs are the log and the console of the commands of git — and the console itself, with the real plugin git and the
//! system `git` of the test in a repository of the test. The plugin runs git on threads of its own: these tests allow
//! the executor of GPUI to wait for them and wait in real time.

use std::{
    path::Path,
    process::Command,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    Bounds, Entity, Pixels, Role, ScrollDelta, TestAppContext, point, px, size,
    test::{ElementSnapshot, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{PluginWithViews, RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::{
    Git,
    console::{CLEAR, COPY, LineKind, SCROLL_TO_END, SHOW_CONSOLE, SOFT_WRAP},
    log::commands::{REFRESH, TOGGLE, WINDOW},
    views::{
        ConsoleView, GitWindow, LogView,
        console::{CLEAR_ID, EMPTY_ID, END_ID, LINES_ID, WRAP_ID, line_id},
        log::branches,
        window::Tab,
    },
};
use webcyclone_core::{
    Condition, ContextKeys, Registry,
    api::{Host, Plugin, commands::Argument},
};
use webcyclone_ui::{
    NEXT_TOOL_WINDOW_TAB, PREVIOUS_TOOL_WINDOW_TAB, content_tab_id, content_tabs_id,
    minimize_button_id, tool_window_action_id, tool_window_name_id, tool_window_title_id,
};
use webcyclone_view_api::NativeViews;

use webcyclone_editor::TOGGLE_ANNOTATIONS;

use crate::support::{FILE, Profile, Running};

/// The configuration of the `git` of the test, for the runs of the plugin too.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// The plugin of the test: its console is written into directly where a test needs many lines.
static GIT: OnceLock<Arc<Git>> = OnceLock::new();

fn git_with_views(host: Host) -> (Plugin, NativeViews) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    let _ = GIT.set(git);
    (plugin, views)
}

fn with_git(registry: &Registry, host: &Host) -> RegisteredViews {
    let git: PluginWithViews = ("git", git_with_views);
    register_views(registry, host, [git])
}

fn git(root: &Path, arguments: &[&str]) {
    let mut command = Command::new("git");
    command.args(arguments).current_dir(root).env("LC_ALL", "C");
    for (name, value) in ENVIRONMENT.get().unwrap() {
        command.env(name, value);
    }
    let output = command.output().expect("git is installed");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A trusted project in a repository whose branch `other` has another text of [`FILE`]; `main` is checked out.
fn start(cx: &mut TestAppContext) -> (Rc<Profile>, Running, TempDir) {
    // The processes of git and the threads of the plugin wake the tasks of the test.
    cx.executor().allow_parking();
    let profile = Profile::new();
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("gitconfig");
    std::fs::write(
        &config,
        "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    let home_path = home.path().to_str().unwrap().to_owned();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home_path.clone()),
        ("XDG_CONFIG_HOME".into(), home_path),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), config.to_str().unwrap().into()),
    ]);
    let root = profile.project().to_owned();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    git(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(root.join(FILE), "let other;\n").unwrap();
    git(&root, &["commit", "-q", "-a", "-m", "other"]);
    git(&root, &["switch", "-q", "main"]);
    let startup = Startup {
        register_plugins_with_views: with_git,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    wait(&running, "the repository is read", |_| {
        plugin().snapshot().is_some()
    });
    (profile, running, home)
}

fn plugin() -> &'static Arc<Git> {
    GIT.get().expect("the plugin is made")
}

/// Waits for what the plugin does on its threads.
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
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn window_view(running: &Running) -> Option<Entity<GitWindow>> {
    running.cx.borrow().read(|cx| {
        let panel = running.app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        view.downcast().ok()
    })
}

fn shown_tab(running: &Running) -> Tab {
    let view = window_view(running).expect("the window Git has its view");
    running.cx.borrow().read(|cx| view.read(cx).shown())
}

fn console_view(running: &Running) -> Entity<ConsoleView> {
    let view = window_view(running).expect("the window Git has its view");
    running
        .cx
        .borrow()
        .read(|cx| view.read(cx).console().clone())
}

fn console<R>(running: &Running, read: impl FnOnce(&ConsoleView) -> R) -> R {
    let view = console_view(running);
    running.cx.borrow().read(|cx| read(view.read(cx)))
}

fn find(running: &Running, id: impl Into<gpui_kit::ElementId>) -> ElementSnapshot {
    let id = id.into();
    running.update(|window, _| window.find(id))
}

fn bounds(running: &Running, id: impl Into<gpui_kit::ElementId>) -> Bounds<Pixels> {
    find(running, id).bounds()
}

fn holds(context: &ContextKeys, condition: &str) -> bool {
    Condition::parse(condition).unwrap().holds(context)
}

/// The tabs of the title of the window Git as a reader of the screen hears them: the label, and whether it is
/// selected.
fn tabs_read(running: &Running) -> Vec<(String, bool)> {
    let tabs = running.update(|window, _| {
        window
            .within(content_tabs_id(WINDOW))
            .find_all_by_role(Role::Tab)
    });
    let tabs = tabs.iter().map(|tab| {
        let label = tab.label().unwrap_or_default().to_owned();
        (label, tab.selected() == Some(true))
    });
    tabs.collect()
}

fn focus_in_console(running: &Running) -> bool {
    let view = console_view(running);
    running.update(|window, cx| {
        let focus = gpui_kit::Focusable::focus_handle(view.read(cx), cx);
        focus.is_focused(window)
    })
}

fn focus_in_log(running: &Running) -> bool {
    let view = window_view(running).unwrap();
    running.update(|window, cx| {
        let log: Entity<LogView> = view.read(cx).log().clone();
        let focus = gpui_kit::Focusable::focus_handle(log.read(cx), cx);
        focus.is_focused(window)
    })
}

fn show_window(running: &Running) {
    running.execute(TOGGLE, Vec::new());
    assert!(window_view(running).is_some(), "the window Git is shown");
}

/// UI-25: the window Git has the tabs of its content in its title after its name — Log and Console —, then the
/// button Refresh and Hide, as before; a reader of the screen hears a list of tabs with the one shown selected, and the
/// conditions of commands see the tab shown.
#[gpui_kit::test]
fn ui25_the_title_of_the_window_git_has_its_tabs_after_its_name(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    let title = bounds(&running, tool_window_title_id(WINDOW));
    let name = bounds(&running, tool_window_name_id(WINDOW));
    let tabs = bounds(&running, content_tabs_id(WINDOW));
    let log = bounds(&running, content_tab_id(WINDOW, "log"));
    let console = bounds(&running, content_tab_id(WINDOW, "console"));
    let refresh = bounds(&running, tool_window_action_id(REFRESH));
    let hide = bounds(&running, minimize_button_id(WINDOW));
    assert!(
        name.left() >= title.left() && name.right() <= tabs.left(),
        "{name:?} {tabs:?}"
    );
    assert!(
        log.left() >= tabs.left() && log.right() <= console.left(),
        "{log:?} {console:?}"
    );
    assert!(
        console.right() <= tabs.right() + px(0.5),
        "{console:?} {tabs:?}"
    );
    assert!(
        tabs.right() <= refresh.left() && refresh.right() <= hide.left(),
        "{tabs:?} {refresh:?} {hide:?}"
    );
    for part in [log, console] {
        assert!(
            part.top() >= title.top() && part.bottom() <= title.bottom(),
            "{part:?} {title:?}"
        );
    }

    let list = find(&running, content_tabs_id(WINDOW));
    assert_eq!(list.role(), Some(Role::TabList));
    assert_eq!(list.label(), Some("Git"));
    assert_eq!(
        tabs_read(&running),
        [("Log".to_owned(), true), ("Console".to_owned(), false)]
    );
    let context = running.context();
    assert!(
        holds(&context, "tool-window == git.log && tool-window-tab == log"),
        "{context:?}"
    );
}

/// UI-25: a click on a tab shows it and gives the window the focus, in the tab: the console, then the log again; also
/// from the editor.
#[gpui_kit::test]
fn ui25_a_click_on_a_tab_shows_it_with_the_focus_in_it(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    running.update(|window, cx| window.click(content_tab_id(WINDOW, "console"), cx));
    running.settle();
    assert_eq!(shown_tab(&running), Tab::Console);
    assert!(focus_in_console(&running));
    assert!(holds(&running.context(), "tool-window-tab == console"));
    assert_eq!(
        tabs_read(&running),
        [("Log".to_owned(), false), ("Console".to_owned(), true)]
    );
    assert!(
        running.update(|window, _| window.try_find(EMPTY_ID).is_some()),
        "the console is drawn"
    );

    running.update(|window, cx| window.click(content_tab_id(WINDOW, "log"), cx));
    running.settle();
    assert_eq!(shown_tab(&running), Tab::Log);
    assert!(focus_in_log(&running));
    assert!(
        running.update(|window, _| window.try_find(EMPTY_ID).is_none()),
        "the console is not drawn"
    );

    running.open_file(FILE);
    assert!(holds(&running.context(), "editor"));
    running.update(|window, cx| window.click(content_tab_id(WINDOW, "console"), cx));
    running.settle();
    assert_eq!(shown_tab(&running), Tab::Console);
    assert!(focus_in_console(&running), "the window gets the focus");
}

/// UI-25 with UI-24: the tree of the branches is in the tab Log; with the focus in it, the keys of the tabs show the
/// console and the log again, and the focus comes back into the tree, not into the list of the log.
#[gpui_kit::test]
fn ui25_the_focus_comes_back_where_it_was_in_the_tab(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    let view = window_view(&running).unwrap();
    let tree = running.cx.borrow().read(|cx| {
        let log: Entity<LogView> = view.read(cx).log().clone();
        log.read(cx).branches().clone()
    });
    wait(&running, "the branches", |running| {
        running.update(|window, _| {
            window
                .try_find(branches::row_id("refs/heads/other"))
                .is_some()
        })
    });
    running.update(|window, cx| window.click(branches::row_id("refs/heads/other"), cx));
    running.settle();
    let in_tree = |running: &Running| {
        running.update(|window, cx| {
            let focus = gpui_kit::Focusable::focus_handle(tree.read(cx), cx);
            focus.contains_focused(window, cx)
        })
    };
    assert!(in_tree(&running), "the click gives the tree the focus");
    running.press_shortcut(NEXT_TOOL_WINDOW_TAB);
    assert_eq!(shown_tab(&running), Tab::Console);
    assert!(focus_in_console(&running));
    running.press_shortcut(PREVIOUS_TOOL_WINDOW_TAB);
    assert_eq!(shown_tab(&running), Tab::Log);
    assert!(in_tree(&running), "back in the tree");
    assert!(!focus_in_log(&running), "not in the list of the log");
}

/// UI-25: Next Tab of Tool Window and Previous Tab of Tool Window, by their keys and from Find Action, go round the tabs
/// of the window with the focus and keep the focus in the window; in the editor they are not there, and the same keys
/// are the editor's.
#[gpui_kit::test]
fn ui25_the_next_and_the_previous_tab_by_keys_and_from_find_action(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    assert_eq!(shown_tab(&running), Tab::Log);
    let next = running.shortcut(NEXT_TOOL_WINDOW_TAB);
    let previous = running.shortcut(PREVIOUS_TOOL_WINDOW_TAB);
    // The keys of Select Next Tab and Select Previous Tab of the tabs of a tool window in the data of the reference
    // (`db.nextResultTab`, `db.previousResultTab`).
    if cfg!(target_os = "macos") {
        let keys = |command: &str| {
            let keymap = running.app.keymap.keymap();
            let keys = keymap.shortcuts(command).iter();
            keys.map(ToString::to_string).collect::<Vec<_>>()
        };
        assert_eq!(keys(NEXT_TOOL_WINDOW_TAB), ["cmd-}", "ctrl-right"]);
        assert_eq!(keys(PREVIOUS_TOOL_WINDOW_TAB), ["cmd-{", "ctrl-left"]);
    }
    running.press_keys(&next);
    assert_eq!(shown_tab(&running), Tab::Console);
    assert!(focus_in_console(&running));
    // Round from the last to the first.
    running.press_keys(&next);
    assert_eq!(shown_tab(&running), Tab::Log);
    assert!(focus_in_log(&running));
    running.press_keys(&previous);
    assert_eq!(shown_tab(&running), Tab::Console);
    running.press_keys(&previous);
    assert_eq!(shown_tab(&running), Tab::Log);
    // Every default key of the platform.
    let keymap = running.app.keymap.keymap();
    for (command, then) in [
        (NEXT_TOOL_WINDOW_TAB, Tab::Console),
        (PREVIOUS_TOOL_WINDOW_TAB, Tab::Log),
    ] {
        for keys in keymap.shortcuts(command) {
            running.focus_tool_window(WINDOW);
            let before = shown_tab(&running);
            running.press_keys(keys);
            assert_ne!(shown_tab(&running), before, "{keys} of {command}");
        }
        let _ = then;
    }
    running.focus_tool_window(WINDOW);
    let before = shown_tab(&running);
    running.run_from_palette("Next Tab of Tool Window");
    assert_ne!(shown_tab(&running), before, "from Find Action");
    assert!(
        holds(&running.context(), "tool-window == git.log"),
        "the focus stays in the window"
    );
    let before = shown_tab(&running);
    running.run_from_palette("Previous Tab of Tool Window");
    assert_ne!(shown_tab(&running), before, "from Find Action");

    // In the editor the commands are not there, and the keys are the editor's.
    running.open_file(FILE);
    let before = shown_tab(&running);
    assert!(!holds(&running.context(), "tool-window-tab"));
    running.press_keys(&next);
    assert_eq!(shown_tab(&running), before);
}

/// UI-25: in a narrow place the name of the window is cut first, then the tabs; the buttons Refresh and Hide stay
/// whole in the title, however narrow it is.
#[gpui_kit::test]
fn ui25_in_a_narrow_place_the_name_is_cut_first_and_hide_stays(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    let measure = |running: &Running| {
        let title = bounds(running, tool_window_title_id(WINDOW));
        let name = bounds(running, tool_window_name_id(WINDOW));
        let tabs = bounds(running, content_tabs_id(WINDOW));
        let refresh = bounds(running, tool_window_action_id(REFRESH));
        let hide = bounds(running, minimize_button_id(WINDOW));
        (title, name, tabs, refresh, hide)
    };
    let (_, wide_name, wide_tabs, _, _) = measure(&running);
    assert!(wide_name.size.width > px(10.) && wide_tabs.size.width > px(40.));
    let (mut name_cut_first, mut tabs_cut) = (false, false);
    for width in (240..=1400).rev().step_by(8) {
        let window = running.app.window;
        running
            .cx
            .borrow()
            .simulate_window_resize(window, size(px(width as f32), px(800.)));
        running.settle();
        let (title, name, tabs, refresh, hide) = measure(&running);
        for button in [refresh, hide] {
            assert!(
                button.left() >= title.left()
                    && button.right() <= title.right() + px(0.5)
                    && button.size.width > px(10.),
                "{width}: whole: {button:?} in {title:?}"
            );
        }
        assert!(
            name.right() <= tabs.left() + px(0.5) && tabs.right() <= refresh.left() + px(0.5),
            "{width}"
        );
        let tabs_shrunk = tabs.size.width < wide_tabs.size.width - px(0.5);
        let name_shrunk = name.size.width < wide_name.size.width - px(0.5);
        assert!(
            !tabs_shrunk || name.size.width <= px(1.),
            "{width}: the tabs are cut while the name has {:?}",
            name.size.width
        );
        name_cut_first |= name_shrunk && !tabs_shrunk;
        tabs_cut |= tabs_shrunk;
    }
    assert!(name_cut_first, "the name was never cut alone");
    assert!(
        tabs_cut,
        "the place was never narrow enough to cut the tabs"
    );
}

/// UI-25: the tab shown stays while the project is open: hidden and shown again, the window has the console in front.
#[gpui_kit::test]
fn ui25_the_tab_shown_stays_while_the_project_is_open(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_window(&running);
    running.update(|window, cx| window.click(content_tab_id(WINDOW, "console"), cx));
    running.settle();
    running.execute(TOGGLE, Vec::new());
    assert!(running.update(|window, _| {
        window
            .try_find(content_tabs_id(WINDOW))
            .is_none_or(|tabs| !tabs.visible())
    }));
    running.execute(TOGGLE, Vec::new());
    assert_eq!(shown_tab(&running), Tab::Console);
    assert!(holds(&running.context(), "tool-window-tab == console"));
    let kept = running
        .cx
        .borrow()
        .read(|cx| running.app.main_window.read(cx).content_tab_states(cx));
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        (kept[0].window.as_str(), kept[0].tab.as_str()),
        (WINDOW, "console")
    );
}

/// UI-25: Show Git Console shows the window Git with the console in front and the focus in it — from the editor before
/// the window was ever shown, from Find Action, and when the window shows the log.
#[gpui_kit::test]
fn ui25_show_git_console_shows_the_tab_of_the_console(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    running.open_file(FILE);
    assert!(
        window_view(&running).is_none(),
        "the window was never shown"
    );
    running.execute(SHOW_CONSOLE, Vec::new());
    wait(&running, "the console", |running| {
        window_view(running).is_some() && shown_tab(running) == Tab::Console
    });
    assert!(focus_in_console(&running));

    running.update(|window, cx| window.click(content_tab_id(WINDOW, "log"), cx));
    running.open_file(FILE);
    running.run_from_palette("Show Git Console");
    wait(&running, "the console from Find Action", |running| {
        shown_tab(running) == Tab::Console && focus_in_console(running)
    });
}

/// UI-25: the console writes every command of git that the plugin runs: the time, the folder of the repository, `git`
/// with its options as one `-c …` and the command, the whole command as the tooltip of the line; then what it wrote;
/// an error of git and the end of a run that failed in the color of an error of the theme. Reading the log with the
/// library runs no program and writes nothing.
#[gpui_kit::test]
fn ui25_the_console_has_the_commands_of_git_their_output_and_their_errors(cx: &mut TestAppContext) {
    let (profile, running, _home) = start(cx);
    running.execute(SHOW_CONSOLE, Vec::new());
    wait(&running, "the console", |running| {
        window_view(running).is_some() && shown_tab(running) == Tab::Console
    });
    let empty = find(&running, EMPTY_ID);
    let said = empty.label().unwrap_or_default().to_owned();
    assert!(
        said.contains("commands of git") && said.contains("without running git"),
        "{said}"
    );
    // The log is read with the library.
    running.update(|window, cx| window.click(content_tab_id(WINDOW, "log"), cx));
    let window = window_view(&running).unwrap();
    let log = running.cx.borrow().read(|cx| window.read(cx).log().clone());
    wait(&running, "the log", |running| {
        running.cx.borrow().read(|cx| log.read(cx).is_done())
    });
    assert_eq!(console(&running, ConsoleView::texts), Vec::<String>::new());
    running.update(|window, cx| window.click(content_tab_id(WINDOW, "console"), cx));

    // A checkout that git does.
    running.execute(
        "git.checkout",
        vec![Argument::new("branch", "refs/heads/other")],
    );
    wait(&running, "the line of the checkout", |running| {
        console(running, ConsoleView::texts)
            .iter()
            .any(|line| line.contains("Switched to branch"))
    });
    let folder = profile
        .project()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let texts = console(&running, ConsoleView::texts);
    let kinds = console(&running, ConsoleView::kinds);
    let command = texts
        .iter()
        .position(|line| line.contains(" git -c … "))
        .expect("a command");
    let line = &texts[command];
    let (time, rest) = line.split_at(12);
    assert!(
        time.chars().filter(char::is_ascii_digit).count() == 9 && &time[8..9] == ".",
        "{line}"
    );
    assert!(
        rest.starts_with(&format!(": [{folder}] git -c … ")),
        "{line}"
    );
    assert!(rest.contains("other"), "{line}");
    assert_eq!(kinds[command], LineKind::Command);
    let switched = texts
        .iter()
        .position(|line| line.contains("Switched to branch 'other'"))
        .unwrap();
    assert!(switched > command);
    assert_eq!(kinds[switched], LineKind::Output);
    // The tooltip of the line, as a reader of the screen hears it too, has every option.
    let lines =
        running.update(|window, _| window.within(LINES_ID).find_all_by_role(Role::ListItem));
    let shown = lines
        .iter()
        .find(|row| row.label() == Some(line.as_str()))
        .expect("the line is drawn");
    let whole = shown.description().unwrap_or_default();
    assert!(
        whole.starts_with("git -c color.ui=false -c core.quotepath=false "),
        "{whole}"
    );

    // A read with the program, blame: its line and no line of what it read.
    running.open_file(FILE);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    wait(&running, "the line of blame", |running| {
        console(running, ConsoleView::texts)
            .iter()
            .any(|line| line.contains(" git -c … blame"))
    });
    let texts = console(&running, ConsoleView::texts);
    assert!(
        !texts
            .iter()
            .any(|line| line.starts_with("author ") || line.starts_with("filename ")),
        "the output of a read: {texts:?}"
    );

    // A checkout that git refuses: the file has a change of its own.
    std::fs::write(profile.project().join(FILE), "let mine;\n").unwrap();
    running.execute(
        "git.checkout",
        vec![Argument::new("branch", "refs/heads/main")],
    );
    wait(&running, "the end of the refused checkout", |running| {
        console(running, ConsoleView::texts)
            .iter()
            .any(|line| line.starts_with("Exit code "))
    });
    let texts = console(&running, ConsoleView::texts);
    let kinds = console(&running, ConsoleView::kinds);
    let error = texts
        .iter()
        .position(|line| line.starts_with("error: "))
        .expect("the error of git");
    assert_eq!(kinds[error], LineKind::Error, "{texts:?}");
    let end = texts
        .iter()
        .position(|line| line.starts_with("Exit code "))
        .unwrap();
    assert_eq!(kinds[end], LineKind::Error);
    assert!(end > error);

    // The color of an error of the theme, in both themes; the other lines are not in it.
    for theme in ["themes.light", "themes.dark"] {
        running.execute("ui.select-theme", vec![Argument::new("theme", theme)]);
        let (error, plain, danger) = running.update(|_, cx| {
            let theme = gpui_kit::component::ActiveTheme::theme(cx);
            (
                ConsoleView::color_of(LineKind::Error, cx),
                ConsoleView::color_of(LineKind::Output, cx),
                theme.danger,
            )
        });
        assert_eq!(error, danger, "{theme}");
        assert_ne!(plain, danger, "{theme}");
    }
}

/// Writes lines into the console as a run of git does.
fn write_lines(running: &Running, count: usize, from: usize) {
    let console = plugin().queue().console().clone();
    let run = console.begin(Path::new("/work/shop"), &["log".to_owned()], true);
    let text: String = (from..from + count)
        .map(|n| format!("line {n}\n"))
        .collect();
    run.stdout(text.as_bytes());
    run.end(None);
    running.settle();
}

fn show_console(running: &Running) {
    running.execute(SHOW_CONSOLE, Vec::new());
    wait(running, "the console", |running| {
        window_view(running).is_some() && shown_tab(running) == Tab::Console
    });
}

/// UI-25: the console is at its end while the lines come, until the person scrolls up; then the lines that come do
/// not move it, and Scroll Git Console to the End — its button and Find Action — brings it to the end again.
#[gpui_kit::test]
fn ui25_the_console_follows_its_end_until_the_person_scrolls(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_console(&running);
    write_lines(&running, 300, 0);
    assert!(console(&running, ConsoleView::follows_the_end));
    let at_end = console(&running, ConsoleView::first_in_sight);
    assert!(at_end > 100, "{at_end}");

    running.update(|window, cx| {
        window.scroll(LINES_ID, ScrollDelta::Pixels(point(px(0.), px(400.))), cx);
    });
    running.settle();
    assert!(!console(&running, ConsoleView::follows_the_end));
    let scrolled = console(&running, ConsoleView::first_in_sight);
    assert!(scrolled < at_end, "{scrolled} {at_end}");
    write_lines(&running, 100, 300);
    assert_eq!(
        console(&running, ConsoleView::first_in_sight),
        scrolled,
        "the person's place"
    );

    running.update(|window, cx| window.click(END_ID, cx));
    running.settle();
    assert!(console(&running, ConsoleView::follows_the_end));
    let end = console(&running, ConsoleView::first_in_sight);
    assert!(end > at_end, "{end} {at_end}");

    running.update(|window, cx| {
        window.scroll(LINES_ID, ScrollDelta::Pixels(point(px(0.), px(400.))), cx);
    });
    running.settle();
    assert!(!console(&running, ConsoleView::follows_the_end));
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Scroll Git Console to the End");
    assert!(console(&running, ConsoleView::follows_the_end));
}

/// UI-25: Soft-Wrap Git Console — its button and Find Action — wraps a long line into several and back.
#[gpui_kit::test]
fn ui25_soft_wrap_wraps_a_long_line(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_console(&running);
    let console_store = plugin().queue().console().clone();
    let run = console_store.begin(Path::new("/work/shop"), &["log".to_owned()], true);
    run.stdout(format!("{}\nshort\n", "long ".repeat(200)).as_bytes());
    run.end(None);
    running.settle();
    let height = |running: &Running, text: &str| {
        let lines =
            running.update(|window, _| window.within(LINES_ID).find_all_by_role(Role::ListItem));
        let line = lines
            .iter()
            .find(|line| line.label().is_some_and(|label| label.starts_with(text)));
        line.expect(text).bounds().size.height
    };
    assert!(!console(&running, ConsoleView::is_wrapped));
    let (one, short) = (height(&running, "long"), height(&running, "short"));
    assert_eq!(one, short, "one line");
    running.update(|window, cx| window.click(WRAP_ID, cx));
    running.settle();
    assert!(console(&running, ConsoleView::is_wrapped));
    assert!(height(&running, "long") > short * 2., "wrapped");
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Soft-Wrap Git Console");
    assert!(!console(&running, ConsoleView::is_wrapped));
    assert_eq!(height(&running, "long"), short);
}

/// UI-25: the text is selected with the mouse, over lines, and Copy from Git Console — its keys and Find Action — puts it
/// on the clipboard as it is shown.
#[gpui_kit::test]
fn ui25_the_text_is_selected_and_copied(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_console(&running);
    write_lines(&running, 5, 0);
    let numbers: Vec<u64> = plugin()
        .queue()
        .console()
        .lines()
        .iter()
        .map(|line| line.number)
        .collect();
    // The command line, then "line 0" to "line 4".
    let (second, third) = (
        bounds(&running, line_id(numbers[2])),
        bounds(&running, line_id(numbers[3])),
    );
    let from = point(second.left() + px(1.), second.center().y);
    let to = point(third.right() + px(200.), third.center().y);
    running.update(|window, cx| window.drag(from, to, cx));
    running.settle();
    assert_eq!(
        console(&running, ConsoleView::selected_text).as_deref(),
        Some("line 1\nline 2")
    );
    running.press_shortcut(COPY);
    assert_eq!(running.clipboard().as_deref(), Some("line 1\nline 2"));

    // A part of one line, from Find Action.
    let fourth = bounds(&running, line_id(numbers[4]));
    let from = point(fourth.left() + px(1.), fourth.center().y);
    let to = point(fourth.right() + px(200.), fourth.center().y);
    running.update(|window, cx| window.drag(from, to, cx));
    running.settle();
    running.run_from_palette("Copy from Git Console");
    assert_eq!(running.clipboard().as_deref(), Some("line 3"));
}

/// UI-25: Clear Git Console — its button and Find Action — empties the console, which says again what comes into it;
/// the next command of git is written again.
#[gpui_kit::test]
fn ui25_clear_empties_the_console(cx: &mut TestAppContext) {
    let (_profile, running, _home) = start(cx);
    show_console(&running);
    write_lines(&running, 3, 0);
    assert_eq!(console(&running, ConsoleView::texts).len(), 4);
    running.update(|window, cx| window.click(CLEAR_ID, cx));
    running.settle();
    assert_eq!(console(&running, ConsoleView::texts), Vec::<String>::new());
    assert!(
        plugin().queue().console().lines().is_empty(),
        "the console of the plugin too"
    );
    assert!(running.update(|window, _| window.try_find(EMPTY_ID).is_some()));
    write_lines(&running, 2, 3);
    assert_eq!(console(&running, ConsoleView::texts).len(), 3);
    running.focus_tool_window(WINDOW);
    running.run_from_palette("Clear Git Console");
    assert_eq!(console(&running, ConsoleView::texts), Vec::<String>::new());
    // The buttons and the commands are one: what each runs is its command (UI-4).
    for (button, command) in [
        (WRAP_ID, SOFT_WRAP),
        (END_ID, SCROLL_TO_END),
        (CLEAR_ID, CLEAR),
    ] {
        let read = find(&running, button);
        let title = running.app.registry.text(
            "git",
            &format!("commands.{}", command.trim_start_matches("git.")),
            "en",
        );
        assert_eq!(read.label(), Some(title.as_str()), "{button}");
    }
}
