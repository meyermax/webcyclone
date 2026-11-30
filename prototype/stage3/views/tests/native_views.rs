//! Question 1 of the probe: a native tool window at the bottom and at the left, a native editor tab, the
//! focus and the keys inside the views, commands of the registry with the condition "the focus is in this
//! view" (AR-3, AR-5, UI-2, GIT-2, GIT-6). On the test platform of GPUI, with the real registry, keymap and
//! runner of the core.
//!
//!     cargo test --test native_views
//!
//! Each step says which path it checks.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, Focusable as _, TestAppContext, Window,
    WindowOptions, test::TestWindowExt as _,
};
use webcyclone_core::api::commands::Commands as _;
use webcyclone_stage3_views_probe::{
    git::{self, GitState, MadeCommit, changes},
    graph::history::Shape,
    host::{self, Core, Shell},
};

struct Probe {
    cx: RefCell<TestAppContext>,
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    core: Core,
    state: Arc<GitState>,
}

impl Probe {
    fn open(cx: &mut TestAppContext) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            host::init(cx);
        });
        Self::open_window(cx)
    }

    /// One more project: its own state, plugin, registry, keymap and window (UI-8).
    fn open_window(cx: &mut TestAppContext) -> Self {
        let changes = vec![
            changes::Change {
                path: "src/a.ts".into(),
                status: changes::Status::Modified,
            },
            changes::Change {
                path: "src/b.ts".into(),
                status: changes::Status::Untracked,
            },
            changes::Change {
                path: "README.md".into(),
                status: changes::Status::Added,
            },
        ];
        let shape = Shape {
            commits: 2_000,
            open_branches: 12,
            seed: 5,
        };
        let state = Arc::new(GitState::new(shape, changes));
        let opened = cx.update(|cx| host::open_shell(state.clone(), WindowOptions::default(), cx));
        let (window, shell, core) = opened.expect("the shell opens");
        let probe = Self {
            cx: RefCell::new(cx.clone()),
            window,
            shell,
            core,
            state,
        };
        // Focus events come to an active window only.
        probe.update(|window, _| window.activate_window());
        probe.settle();
        probe
    }

    fn update<R>(&self, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let mut cx = self.cx.borrow_mut();
        cx.update_window(self.window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    fn settle(&self) {
        for _ in 0..2 {
            self.cx.borrow().run_until_parked();
            self.update(|window, cx| window.render_frame(cx));
        }
    }

    fn press(&self, keys: &str) {
        for key in keys.split(' ') {
            self.update(|window, cx| window.press(key, cx));
            self.settle();
        }
    }

    fn type_text(&self, text: &str) {
        self.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    /// The context keys where the focus is, as the conditions see them.
    fn context(&self) -> String {
        let keys = self.update(|window, _| webcyclone_ui::commands::context_keys(window));
        format!("{keys:?}")
    }

    fn commit_view(&self) -> Entity<git::views::commit::CommitView> {
        let panel = self.read_shell(|shell, _| shell.panel(git::COMMIT).cloned().expect("panel"));
        let view = self
            .cx
            .borrow()
            .read(|cx| panel.read(cx).view().map(|view| view.view.clone()));
        view.expect("the view is made")
            .downcast()
            .expect("a commit view")
    }

    fn log_view(&self) -> Entity<git::views::log::LogView> {
        let panel = self.read_shell(|shell, _| shell.panel(git::LOG).cloned().expect("panel"));
        let view = self
            .cx
            .borrow()
            .read(|cx| panel.read(cx).view().map(|view| view.view.clone()));
        view.expect("the view is made")
            .downcast()
            .expect("a log view")
    }

    fn read_shell<R>(&self, read: impl FnOnce(&Shell, &App) -> R) -> R {
        self.cx.borrow().read(|cx| read(self.shell.read(cx), cx))
    }

    fn tab_keys(&self) -> Vec<String> {
        self.read_shell(|shell, cx| {
            shell
                .tabs()
                .iter()
                .map(|tab| tab.read(cx).key.to_string())
                .collect()
        })
    }
}

#[gpui_kit::test]
fn ui2_git2_git6_native_views_take_keys_and_commands_of_the_registry(cx: &mut TestAppContext) {
    let probe = Probe::open(cx);

    // A command without a condition, by its key from the manifest: the tool window Commit at the left gets
    // the focus. The key context of the panel is the one of any tool window.
    probe.press("cmd-0");
    let context = probe.context();
    assert!(
        context.contains("git.commit") && context.contains("native"),
        "{context}"
    );
    let view = probe.commit_view();
    let focused = probe.update(|window, cx| view.read(cx).focus_handle(cx).is_focused(window));
    assert!(focused, "the focus is in the list of the view");

    // Keys of the view: the core binds the arrows of a tool window, the view listens to Space itself.
    probe.press("space");
    let checked = probe
        .cx
        .borrow()
        .read(|cx| view.read(cx).tree().checked_count());
    assert_eq!(checked, 3, "Space on the root checks every file");
    probe.press("down down space");
    let (selected, checked) = probe.cx.borrow().read(|cx| {
        (
            view.read(cx).selected(),
            view.read(cx).tree().checked_count(),
        )
    });
    assert_eq!((selected, checked), (2, 2), "Space on src/a.ts");

    // A command of the registry with the condition `tool-window == git.commit`: Cmd+Enter. Without a
    // message it says so and moves the focus to the message.
    probe.press("cmd-enter");
    let note = probe.cx.borrow().read(|cx| view.read(cx).note().cloned());
    assert_eq!(note.as_deref(), Some("Write a commit message"));
    let in_message = probe.update(|window, cx| view.read(cx).message_focus(cx).is_focused(window));
    assert!(in_message, "the focus went to the message");
    probe.type_text("Fix the parser");
    // Cmd+Enter in the message field: the keymap is stronger than the field.
    probe.press("cmd-enter");
    assert_eq!(
        probe.state.made(),
        [MadeCommit {
            message: "Fix the parser".into(),
            files: vec!["src/b.ts".into(), "README.md".into()],
            push: false,
        }]
    );

    // Cmd+D on a file: a native editor tab, with the focus in it.
    probe.press("cmd-0 cmd-0");
    probe.press("down down cmd-d");
    assert_eq!(probe.tab_keys(), ["working:src/a.ts"]);
    let context = probe.context();
    assert!(
        context.contains("view") && context.contains("git.diff"),
        "{context}"
    );
    // F7: a command with the condition `view == git.diff`.
    probe.press("f7 f7");
    let tab = probe.read_shell(|shell, _| shell.tabs()[0].clone());
    let current = probe.cx.borrow().read(|cx| {
        let view = tab.read(cx).view().view.clone();
        view.downcast::<git::views::diff::DiffTab>()
            .expect("a diff")
            .read(cx)
            .current()
    });
    assert_eq!(current, 2);
    // Cmd+Enter in the tab: the condition of `git.commit` does not hold, nothing is committed.
    probe.press("cmd-enter");
    assert_eq!(probe.state.made().len(), 1);

    // The log at the bottom: Cmd+9, the history comes by parts from the background.
    probe.press("cmd-9");
    let log = probe.log_view();
    let count = probe.cx.borrow().read(|cx| log.read(cx).row_count());
    assert_eq!(count, 2_000);
    probe.press("down down down");
    assert_eq!(probe.cx.borrow().read(|cx| log.read(cx).selected()), 3);
    probe.press("end");
    assert_eq!(probe.cx.borrow().read(|cx| log.read(cx).selected()), 1_999);
    // Cmd+D in the log: the same command, another view where the focus is.
    probe.press("home cmd-d");
    assert_eq!(probe.tab_keys().len(), 2, "{:?}", probe.tab_keys());

    // A command that another plugin runs through the service `commands`: the handler of `git` passes it to
    // the window, the view with no focus does it. The message field is empty: nothing to commit.
    probe.press("cmd-0 tab");
    probe.type_text("Second");
    probe
        .core
        .runner
        .execute(git::COMMIT_AND_PUSH.into(), Vec::new())
        .expect("started");
    probe.settle();
    let note = probe.cx.borrow().read(|cx| view.read(cx).note().cloned());
    assert_eq!(
        note.as_deref(),
        Some("Nothing to commit: check the files to commit")
    );
}

/// AR-1: a build without the plugin has no factory; the panel shows that instead of the view and the rest
/// works.
#[gpui_kit::test]
fn ar1_a_panel_without_its_factory_says_so(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        host::init(cx);
    });
    let slot = Rc::new(RefCell::new(None));
    let put = slot.clone();
    let window = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
            let shell = cx.new(|cx| Shell::new(Default::default(), window, cx));
            *put.borrow_mut() = Some(shell.clone());
            shell
        })
    });
    let (window, _) = window.expect("a window");
    let shell: Entity<Shell> = slot.borrow_mut().take().expect("the shell");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.toggle(git::COMMIT, window, cx));
    })
    .expect("open");
    cx.run_until_parked();
    let panel = cx.read(|cx| shell.read(cx).panel(git::COMMIT).cloned().expect("panel"));
    assert!(cx.read(|cx| panel.read(cx).view().is_none()));
}

/// UI-8: two projects, two windows, two instances of the plugin. The keys, the view commands and a command
/// that the other plugin runs reach the views of their own window only.
#[gpui_kit::test]
fn ui8_each_window_has_its_own_views_and_their_commands(cx: &mut TestAppContext) {
    let first = Probe::open(cx);
    let second = Probe::open_window(cx);
    second.update(|window, _| window.activate_window());
    second.press("cmd-0 space");
    let checked = |probe: &Probe| {
        let view = probe.commit_view();
        probe
            .cx
            .borrow()
            .read(|cx| view.read(cx).tree().checked_count())
    };
    assert_eq!(checked(&second), 3);
    first.update(|window, _| window.activate_window());
    first.press("cmd-0");
    assert_eq!(
        checked(&first),
        2,
        "untouched: README.md and src/a.ts are checked at first"
    );

    // The command of the plugin of the first project goes to the first window.
    first.press("tab");
    first.type_text("First");
    first
        .core
        .runner
        .execute(git::DO_COMMIT.into(), Vec::new())
        .expect("started");
    first.settle();
    second.settle();
    assert_eq!(first.state.made().len(), 1);
    assert_eq!(second.state.made().len(), 0);
}
