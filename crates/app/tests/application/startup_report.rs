//! What `--report-startup` says (QA-1): the benchmark measures to the moment the project is shown, so
//! that moment must not come too early. The test has no display: it draws the frames itself.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{TestAppContext, WindowVisibility, test::TestWindowExt as _};
use webcyclone_app::{Milestone, Startup, WindowState, report_startup};
use webcyclone_core::{
    ErrorCode, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
    },
};

use crate::support::{Profile, Running, TOGGLE_TREE, TREE};

const CONTENT: &str = "content";
const FIRST_FRAME: &str = "first-frame";
const FAILED: &str = "failed";
const HIDDEN: &str = "hidden";

/// The milestones so far.
#[derive(Clone, Default)]
struct Report(Rc<RefCell<Vec<Milestone>>>);

impl Report {
    fn of(running: &Running) -> Self {
        let report = Self::default();
        let milestones = report.0.clone();
        let cx = running.cx.borrow();
        cx.update(|cx| {
            let add = move |milestone| milestones.borrow_mut().push(milestone);
            report_startup(&running.app, add, cx);
        });
        cx.run_until_parked();
        report
    }

    fn names(&self) -> Vec<&'static str> {
        let milestones = self.0.borrow();
        let names = milestones.iter().map(|milestone| match milestone {
            Milestone::Main => "main",
            Milestone::FirstFrame => FIRST_FRAME,
            Milestone::Content(_) => CONTENT,
            Milestone::Failed(_) => FAILED,
            Milestone::Hidden => HIDDEN,
            Milestone::Wasm(part) => part,
        });
        names.collect()
    }
}

impl Running {
    /// What the display does: the callbacks of the frame, the frame, then the tasks of the main thread.
    fn frame(&self) {
        self.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        });
        self.cx.borrow().run_until_parked();
    }
}

/// A window of the test and the one behind it. The text of the first one is what the test sends; the
/// other one never has any.
const WINDOWS: [&str; 2] = ["test.window", "test.behind"];

type Answer = Result<String, ApiError>;

fn plugin(answers: async_channel::Receiver<Answer>) -> Plugin {
    struct Handler(async_channel::Receiver<Answer>);

    impl ToolWindowHandler for Handler {
        fn tree_children(
            &self,
            _: String,
            _: Option<String>,
        ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
            unreachable!("the windows have texts")
        }

        fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
            unreachable!("the windows have texts")
        }

        fn text(&self, window: String) -> BoxFuture<'_, Answer> {
            assert_eq!(window, WINDOWS[0], "nobody looks at the other one");
            Box::pin(async move { self.0.recv().await.expect("the test answers") })
        }

        fn table_rows(
            &self,
            window: String,
            _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
            _first: u32,
            _count: u32,
        ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>>
        {
            Box::pin(async move {
                Err(ApiError::new(
                    "tool-windows.wrong-content",
                    format!("tool window {window}"),
                    "the window is not a table or a form",
                    "a request of its kind of content",
                    "ask for what the window has",
                ))
            })
        }

        fn form(
            &self,
            window: String,
        ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>>
        {
            Box::pin(async move {
                Err(ApiError::new(
                    "tool-windows.wrong-content",
                    format!("tool window {window}"),
                    "the window is not a table or a form",
                    "a request of its kind of content",
                    "ask for what the window has",
                ))
            })
        }

        fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
            unreachable!("the user does nothing")
        }
    }

    struct Nothing;

    impl CommandHandler for Nothing {
        fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            unreachable!("the user does nothing")
        }
    }

    const TOGGLE: &str = "test.toggle";
    let contributions = WINDOWS.map(|id| {
        ToolWindow {
            id: id.into(),
            title_key: "title".into(),
            // On the left the window Structure of the core is the first one: its place keeps being hidden,
            // because that window is not open at the start.
            location: Dock::Right,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Text,
            open_at_start: true,
            actions: Vec::new(),
        }
        .into()
    });
    let toggle = Command {
        id: TOGGLE.into(),
        title_key: "title".into(),
        condition: None,
        parameters: Vec::new(),
    };
    let contributions = contributions.into_iter().chain([toggle.into()]);
    Plugin {
        manifest: Manifest {
            id: "test".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Window\"\n".into(),
            }],
            contributions: contributions.collect(),
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Nothing)),
            tool_window_handler: Some(Arc::new(Handler(answers))),
            ..Handlers::default()
        },
    }
}

/// An application whose only plugin waits for the test.
fn waiting(cx: &TestAppContext) -> (Running, async_channel::Sender<Answer>) {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: |_, _| Vec::new(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let (answer, answers) = async_channel::bounded(1);
    let registered = running
        .app
        .registry
        .register(plugin(answers), TrustLevel::BuiltIn);
    registered.unwrap();
    running.settle();
    (running, answer)
}

#[gpui_kit::test]
fn qa1_the_project_is_reported_once_when_its_windows_have_their_content(cx: &mut TestAppContext) {
    let (running, answer) = waiting(cx);
    let report = Report::of(&running);
    assert_eq!(report.names(), [""; 0], "there was no frame");
    for _ in 0..3 {
        running.frame();
        assert_eq!(report.names(), [FIRST_FRAME], "the window says `Loading…`");
    }

    answer.try_send(Ok("text".into())).unwrap();
    running.cx.borrow().run_until_parked();
    assert_eq!(
        report.names(),
        [FIRST_FRAME],
        "the content is there, the frame is not"
    );
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
    running.frame();
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
}

/// The time to an error is not the time to the project.
#[gpui_kit::test]
fn qa1_a_window_that_failed_is_not_reported_as_the_project(cx: &mut TestAppContext) {
    let (running, answer) = waiting(cx);
    let report = Report::of(&running);
    let error = ErrorCode::ProjectNotFound.error("", "broken", "", "");
    answer.try_send(Err(error)).unwrap();
    for _ in 0..5 {
        running.frame();
    }
    assert_eq!(report.names(), [FIRST_FRAME]);
}

/// Nobody sees it, so nobody waits for it.
#[cfg_attr(
    not(feature = "builtin-project-tree"),
    ignore = "needs the project tree"
)]
#[gpui_kit::test]
fn qa1_a_window_that_is_hidden_is_not_waited_for(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        project: profile.project().join("missing"),
        ..profile.startup()
    };
    let mut running = profile.start_with(startup, cx);
    // The project was there a moment ago.
    let (check, checked) = async_channel::bounded(1);
    check.try_send(Ok(())).unwrap();
    running.app.project_checked = checked;
    let report = Report::of(&running);
    running.frame();
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME], "the tree has an error");
    running.press_shortcut(TOGGLE_TREE);
    running.press_shortcut(TOGGLE_TREE);
    assert_eq!(running.rows(TREE), None);
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
}

/// An empty window is not a project: a build without a plugin that shows it has nothing in sight that
/// could fail.
#[gpui_kit::test]
fn qa1_a_project_that_is_not_there_is_a_failure(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let project = profile.project().join("missing");
    let startup = Startup {
        project: project.clone(),
        register_plugins: |_, _| Vec::new(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let report = Report::of(&running);
    for _ in 0..3 {
        running.frame();
        assert_eq!(report.names(), [FAILED, FIRST_FRAME]);
    }
    let reason = format!("project {}: there is no such directory", project.display());
    assert_eq!(report.0.borrow()[0], Milestone::Failed(reason));

    let startup = Startup {
        register_plugins: |_, _| Vec::new(),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    let report = Report::of(&running);
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT], "there is one");
}

#[gpui_kit::test]
fn qa1_the_project_is_not_reported_before_it_is_known_to_be_there(cx: &mut TestAppContext) {
    let mut running = Profile::new().start(cx);
    let (check, checked) = async_channel::bounded(1);
    running.app.project_checked = checked;
    let report = Report::of(&running);
    for _ in 0..3 {
        running.frame();
        assert_eq!(report.names(), [FIRST_FRAME]);
    }
    check.try_send(Ok(())).unwrap();
    running.cx.borrow().run_until_parked();
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
}

/// The theme of the user is a part of what is shown.
#[gpui_kit::test]
fn qa1_the_project_is_not_reported_before_the_files_of_the_user_are_read(cx: &mut TestAppContext) {
    let mut running = Profile::new().start(cx);
    let (reading, read) = async_channel::bounded(1);
    running.app.configuration_read = read;
    let report = Report::of(&running);
    for _ in 0..3 {
        running.frame();
        assert_eq!(report.names(), [FIRST_FRAME]);
    }
    drop(reading);
    running.cx.borrow().run_until_parked();
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
}

#[gpui_kit::test]
fn qa1_the_files_of_the_user_are_read_whatever_is_in_them(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start_and_look(profile.startup(), cx);
    assert!(
        !running.app.configuration_read.is_closed(),
        "no task has run yet"
    );
    running.settle();
    assert!(running.app.configuration_read.is_closed(), "no files");

    std::fs::write(profile.settings(), "[ui\n").unwrap();
    std::fs::write(profile.keymap(), "[[bindings\n").unwrap();
    let running = profile.start(cx);
    assert!(running.app.configuration_read.is_closed(), "broken files");

    let startup = Startup {
        paths: Err(ErrorCode::PathsNoConfigDirectory.error("", "", "", "")),
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    assert!(running.app.configuration_read.is_closed(), "no directory");
}

/// The whole product: a tree from the disk and a theme from a file.
#[gpui_kit::test]
fn qa1_the_project_of_the_product_is_reported(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[ui]\ntheme = \"themes.dark\"\n").unwrap();
    let running = profile.start_and_look(profile.startup(), cx);
    let report = Report::of(&running);
    running.frame();
    assert_eq!(report.names(), [FIRST_FRAME, CONTENT]);
    let Some(Milestone::Content(window)) = report.0.borrow().last().cloned() else {
        panic!("{:?}", report.0);
    };
    // A window that draws its title bar is higher by it (UI-9).
    let title = running
        .cx
        .borrow()
        .read(webcyclone_ui::title_bar::drawn_under_the_title_bar);
    assert_eq!(window.size, [1440., 900. + f32::from(title)]);
}

fn pass_time(running: &Running, seconds: u64) {
    let cx = running.cx.borrow();
    for _ in 0..seconds * 10 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
}

fn set_visibility(running: &Running, visibility: WindowVisibility) {
    let cx = running.cx.borrow();
    cx.simulate_window_visibility_change(running.app.window, visibility);
}

/// GPUI draws no frames for it: whoever waits for the project has to know why it does not come.
#[gpui_kit::test]
fn qa1_a_window_that_goes_out_of_sight_is_reported(cx: &mut TestAppContext) {
    let (running, answer) = waiting(cx);
    let report = Report::of(&running);
    // Less than the limit for the text of the window.
    pass_time(&running, 2);
    assert_eq!(report.names(), [""; 0], "it is in sight");

    set_visibility(&running, WindowVisibility::Hidden);
    pass_time(&running, 2);
    assert_eq!(report.names(), [HIDDEN], "once");
    // The user moved the other window away.
    set_visibility(&running, WindowVisibility::Visible);
    answer.try_send(Ok("text".into())).unwrap();
    running.settle();
    running.frame();
    running.frame();
    assert_eq!(report.names(), [HIDDEN, FIRST_FRAME, CONTENT]);
    // While the memory is measured.
    set_visibility(&running, WindowVisibility::Hidden);
    assert_eq!(report.names(), [HIDDEN, FIRST_FRAME, CONTENT, HIDDEN]);
}

/// Its application did not become active: the window opened behind the one of another application.
#[gpui_kit::test]
fn qa1_a_window_that_never_was_in_sight_is_reported(cx: &mut TestAppContext) {
    let (running, _answer) = waiting(cx);
    set_visibility(&running, WindowVisibility::Hidden);
    let report = Report::of(&running);
    assert_eq!(report.names(), [""; 0], "it may come into sight");
    pass_time(&running, 5);
    assert_eq!(report.names(), [HIDDEN]);
}

/// The benchmark parses these lines.
#[test]
fn qa1_a_milestone_is_one_line_of_words() {
    let window = |is_active| WindowState {
        is_active,
        size: [1440., 899.5],
        scale: 2.,
    };
    for (milestone, line) in [
        (Milestone::Main, "startup main"),
        (Milestone::FirstFrame, "startup first-frame"),
        (
            Milestone::Content(window(true)),
            "startup content active 1440x899.5@2",
        ),
        (
            Milestone::Content(window(false)),
            "startup content inactive 1440x899.5@2",
        ),
        (
            Milestone::Failed("project /a b\nc: it is gone".into()),
            "startup failed project /a b\\nc: it is gone",
        ),
        (Milestone::Hidden, "startup hidden"),
        (Milestone::Wasm("engine"), "startup wasm engine"),
    ] {
        assert_eq!(milestone.to_string(), line);
    }
}
