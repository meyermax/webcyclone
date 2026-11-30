//! The native views of the built-in plugins (docs/decisions/0052) with the sample `pad`
//! (`crates/app/tests/plugin_api/pad`): a tool window that the plugin draws and that takes the keys, the tabs
//! of its pages, the commands of the views, the windows of two projects, a build without the views.

use std::{rc::Rc, sync::atomic::Ordering};

use gpui_kit::{
    AnyView, Context, Entity, Focusable as _, IntoElement, Keystroke, Render, TestAppContext,
    Window, test::TestWindowExt as _,
};
use webcyclone_app::{PluginWithViews, RegisteredViews, Startup, register_views};
use webcyclone_core::{
    Condition, ContextKeys, Registry,
    api::{Host, commands::Argument},
    testing::{ManualRuntime, TestHost},
};
use webcyclone_ui::{
    FIND_ACTION,
    editor_area::close_tab_id,
    native_views::{self, NativeTab, native_tab_id},
};
use webcyclone_view_api::{NativeViews, ViewHost, testing::TestViewHost};

use crate::{
    pad::{
        self, BACKGROUND, BOARD, CLEAR, CLOSE_PAGE, KEYS, NAME, NEXT_LINE, OPEN_PAGE, PAGE,
        TOGGLE_BOARD,
        views::{Board, Page},
    },
    support::{FILE, Profile, Running},
};

const WITH_PAD: [PluginWithViews; 1] = [("pad", pad::plugin)];

fn with_pad(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, WITH_PAD)
}

/// The plugin without its views: a build whose plugin has the contributions and no factory (AR-1).
fn without_views(registry: &Registry, host: &Host) -> RegisteredViews {
    let plugin = |host| (pad::plugin(host).0, NativeViews::new());
    let plugins: [PluginWithViews; 1] = [("pad", plugin)];
    register_views(registry, host, plugins)
}

fn startup(profile: &Rc<Profile>) -> Startup {
    Startup {
        register_plugins_with_views: with_pad,
        ..profile.startup()
    }
}

fn start(cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    profile.start_with(startup(&profile), cx)
}

fn holds(context: &ContextKeys, condition: &str) -> bool {
    Condition::parse(condition).unwrap().holds(context)
}

impl Running {
    fn board(&self) -> Option<Entity<Board>> {
        let cx = self.cx.borrow();
        cx.read(|cx| {
            let panel = self.app.main_window.read(cx).tool_window(BOARD, cx)?;
            let view = panel.read(cx).native_view()?.view().clone();
            view.downcast::<Board>().ok()
        })
    }

    fn read_board<R>(&self, read: impl FnOnce(&Board) -> R) -> R {
        let board = self.board().expect("the board is made");
        self.cx.borrow().read(|cx| read(board.read(cx)))
    }

    /// The tabs of the views, by their names.
    fn view_tabs(&self) -> Vec<(String, Entity<NativeTab>)> {
        self.update(|window, cx| {
            let tabs = native_views::tabs(window, cx).into_iter();
            tabs.map(|tab| (tab.read(cx).name().to_owned(), tab))
                .collect()
        })
    }

    fn page(&self, name: &str) -> Entity<Page> {
        let name = format!("{PAGE}:{name}");
        let pages = self.view_tabs();
        let (_, tab) = pages.iter().find(|(tab, _)| *tab == name).expect(&name);
        let cx = self.cx.borrow();
        cx.read(|cx| tab.read(cx).view().view().clone().downcast().unwrap())
    }

    fn line(&self, name: &str) -> usize {
        let page = self.page(name);
        self.cx.borrow().read(|cx| page.read(cx).line)
    }

    fn open_page(&self, name: &str, background: bool) {
        let args = vec![
            Argument::new(NAME, name),
            Argument::new(BACKGROUND, background),
        ];
        self.execute(OPEN_PAGE, args);
    }

    fn counted(&self) -> usize {
        self.read_board(|board| board.pad.counted.load(Ordering::SeqCst))
    }

    fn made(&self) -> usize {
        self.read_board(|board| board.pad.made.load(Ordering::SeqCst))
    }

    /// What a test sees of a tab of a view: its title, as the tab says it.
    fn page_title(&self, name: &str) -> String {
        let id = native_tab_id(&format!("{PAGE}:{name}"));
        self.update(|window, _| window.find(id).label().unwrap().to_owned())
    }
}

/// UI-2, AR-4: the plugin draws the tool window; the core calls the factory in the main thread when the window
/// is shown the first time, not before, and once; the focus goes into the view; the window has the key
/// contexts of a tool window, of its content and its own key.
#[gpui_kit::test]
fn ui2_ar4_a_native_window_makes_its_view_when_it_is_shown(cx: &mut TestAppContext) {
    let running = start(cx);
    assert!(running.board().is_none(), "made before it was shown");
    running.press_shortcut(TOGGLE_BOARD);
    assert_eq!(running.made(), 1);
    let context = running.context();
    for condition in [
        "main-window",
        "tool-window == pad.board",
        "tool-window-content == native",
        KEYS,
        "!editor",
        "!view",
    ] {
        assert!(holds(&context, condition), "{condition}: {context:?}");
    }
    let board = running.board().unwrap();
    let focused = running.update(|window, cx| board.read(cx).focus_handle(cx).is_focused(window));
    assert!(focused, "the focus is in the view");

    // Hidden and shown again: the same view.
    running.press_shortcut(TOGGLE_BOARD);
    assert!(holds(&running.context(), "!tool-window"));
    running.press_shortcut(TOGGLE_BOARD);
    assert!(holds(&running.context(), KEYS));
    assert_eq!(running.made(), 1);
}

/// UI-3, PL-4: `native-views.open` from the thread of a plugin opens one tab for a view and a key, the view
/// says its title, a second call brings the tab to the front; without `focus` the focus stays; `close`, the
/// close button and Close Tab close it. The tab is `view == pad.page` and not `editor`.
#[gpui_kit::test]
fn ui3_a_tab_of_a_view_is_one_for_its_key(cx: &mut TestAppContext) {
    let running = start(cx);
    running.open_file(FILE);
    running.open_page("a", false);
    assert_eq!(running.layout(), "[src/main.ts pad.page:a*!]");
    assert_eq!(running.page_title("a"), "Page a");
    let context = running.context();
    assert!(holds(
        &context,
        "view == pad.page && !editor && main-window"
    ));
    // Its lines are made in the background.
    let page = running.page("a");
    let lines = running.cx.borrow().read(|cx| page.read(cx).lines.clone());
    assert_eq!(lines.map(|lines| lines.len()), Some(40));
    // A shadowed binding would live to the end of the test.
    let page = {
        let weak = page.downgrade();
        drop(page);
        weak
    };
    // The next run opens the files of the tabs, not the views (`native-views.wit`).
    let places = running
        .cx
        .borrow()
        .read(|cx| running.app.tabs.read(cx).places(cx));
    let paths: Vec<_> = places
        .tabs
        .iter()
        .map(|place| place.path.as_str())
        .collect();
    assert_eq!(paths, [FILE]);

    running.open_file(FILE);
    assert!(holds(&running.context(), "editor"));
    running.open_page("a", false);
    assert_eq!(running.layout(), "[src/main.ts pad.page:a*!]");
    assert_eq!(running.view_tabs().len(), 1);

    // Without the focus: it stays in the tool window that has it. The new tab is the current one of the
    // editors (`!`): the focus goes there when it leaves the window.
    running.press_shortcut(TOGGLE_BOARD);
    running.open_page("b", true);
    assert_eq!(running.layout(), "[src/main.ts pad.page:a pad.page:b*!]");
    assert!(holds(&running.context(), "tool-window == pad.board"));

    // Close Tab where the focus is; the close button; the plugin.
    running.open_page("b", false);
    running.press_shortcut("editor.close-tab");
    assert_eq!(running.layout(), "[src/main.ts pad.page:a*!]");
    let name = format!("{PAGE}:a");
    running.update(|window, cx| window.click(close_tab_id(&name), cx));
    running.settle();
    assert_eq!(running.layout(), "[src/main.ts*!]");
    running.open_page("c", false);
    running.execute(CLOSE_PAGE, vec![Argument::new(NAME, "c")]);
    assert_eq!(running.layout(), "[src/main.ts*!]");
    assert!(running.view_tabs().is_empty());
    assert!(holds(&running.context(), "editor"), "the focus went back");
    let gone = running.cx.borrow().read(|_| page.upgrade().is_none());
    assert!(gone, "the view of a closed tab is let go");
}

/// UI-1, docs/decisions/0022: a command of a view is a command of the registry: its keys and its condition
/// in the manifest, what it does in the view with the focus; the core counts it; another plugin runs it in
/// the window from its thread; without a view it says so.
#[gpui_kit::test]
fn ui1_the_commands_of_a_view_are_commands_of_the_registry(cx: &mut TestAppContext) {
    let running = start(cx);
    running.open_file(FILE);
    running.open_page("a", false);
    running.open_page("b", false);
    let calls = || running.app.registry.stats("pad").unwrap().calls;
    let before = calls();
    running.press("f7");
    assert_eq!((running.line("a"), running.line("b")), (0, 1));
    assert_eq!(calls(), before + 1, "counted");

    // Its condition does not hold in the editor: F7 does nothing there.
    running.open_file(FILE);
    running.press("f7");
    assert_eq!((running.line("a"), running.line("b")), (0, 1));

    // From another thread: the view made last, as no view has the focus.
    running.execute(NEXT_LINE, Vec::new());
    assert_eq!((running.line("a"), running.line("b")), (0, 2));

    // Without a view the command is an error of its own.
    running.execute(CLOSE_PAGE, vec![Argument::new(NAME, "a")]);
    running.execute(CLOSE_PAGE, vec![Argument::new(NAME, "b")]);
    assert!(running.messages().is_empty(), "{:?}", running.messages());
    running.execute(NEXT_LINE, Vec::new());
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
}

/// RUN-1, the rule of the keys of the terminal probe: while the focus is in the board, which names a key
/// context, the board gets the keystrokes before the bindings — Ctrl+M of a global binding, Escape, the
/// arrows with and without modifiers, the F keys, Page Down, text in any layout. The IDE keeps Cmd, the
/// binding that names the key of the board and Shift Shift. A view that names no key takes none.
#[gpui_kit::test]
fn run1_the_board_takes_the_keys_before_the_bindings(cx: &mut TestAppContext) {
    let running = start(cx);
    running.open_file(FILE);
    running.press_shortcut(TOGGLE_BOARD);
    running.type_text("ls -la");
    running.type_text(" привет");
    assert_eq!(
        running.read_board(|board| board.typed.clone()),
        "ls -la привет"
    );

    // Each of these is bound for the editor or the tool windows and holds here without the board.
    let keys = [
        "ctrl-m",
        "escape",
        "up",
        "pagedown",
        "home",
        "ctrl-left",
        "alt-up",
        "ctrl-alt-left",
        "ctrl-alt-up",
        "ctrl-g",
        "f12",
        "f1",
        "shift-escape",
    ];
    for key in keys {
        running.press(key);
        let context = running.context();
        assert!(
            holds(&context, KEYS),
            "{key} took the focus away: {context:?}"
        );
    }
    assert_eq!(running.read_board(|board| board.keys.clone()), keys);
    assert_eq!(
        running.counted(),
        0,
        "the global binding of ctrl-m did not run"
    );

    // The binding with the key of the board, Cmd and Shift Shift stay with the IDE.
    running.press("ctrl-l");
    assert_eq!(running.read_board(|board| board.typed.clone()), "");
    assert!(running.read_board(|board| board.keys.is_empty()));
    running.tap_twice("shift");
    assert_eq!(
        running.search_palette().as_deref(),
        Some("Search Everywhere: All")
    );
    running.press("escape");
    running.press_shortcut(FIND_ACTION);
    assert!(running.is_palette_open());
    running.press("escape");
    assert!(running.read_board(|board| board.keys.is_empty()));

    // Enter opens the page of what was typed: the view calls a service of the core.
    running.focus_tool_window(BOARD);
    running.type_text("notes");
    running.press("enter");
    assert_eq!(running.layout(), "[src/main.ts pad.page:notes*!]");

    // The page names no key: the global binding of Ctrl+M takes it.
    running.press("ctrl-m");
    assert_eq!(running.counted(), 1);
}

/// UI-4: a button of a view runs its command as a key does: with the condition and counted.
#[gpui_kit::test]
fn ui4_a_button_of_a_view_runs_a_command_of_the_registry(cx: &mut TestAppContext) {
    let running = start(cx);
    running.press_shortcut(TOGGLE_BOARD);
    running.type_text("abc");
    let ran = Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = ran.clone();
    running.update(|_, cx| {
        webcyclone_ui::commands::on_run(move |id, _| seen.borrow_mut().push(id.to_owned()), cx);
    });
    running.update(|window, cx| window.within("board").click("clear", cx));
    running.settle();
    assert_eq!(running.read_board(|board| board.typed.clone()), "");
    assert_eq!(*ran.borrow(), [CLEAR]);
}

/// UI-8: each window of a project has the views of its own plugins: the keys, the commands and the tabs of
/// one do not reach the other; the views go with the window.
#[gpui_kit::test]
fn ui8_each_project_has_its_own_views(cx: &mut TestAppContext) {
    let first = start(cx);
    let profile = Profile::new();
    let second = profile.open_with_in(startup(&profile), &first);
    for (running, text) in [(&first, "one"), (&second, "two")] {
        running.press_shortcut(TOGGLE_BOARD);
        running.type_text(text);
    }
    assert_eq!(first.read_board(|board| board.typed.clone()), "one");
    assert_eq!(second.read_board(|board| board.typed.clone()), "two");

    // A plugin of the first project runs the command of the view: its window does it.
    first.execute(CLEAR, Vec::new());
    assert_eq!(first.read_board(|board| board.typed.clone()), "");
    assert_eq!(second.read_board(|board| board.typed.clone()), "two");
    second.open_page("x", false);
    assert!(first.view_tabs().is_empty());
    assert_eq!(second.view_tabs().len(), 1);

    let board = second.board().unwrap().downgrade();
    second.update(webcyclone_app::close_project);
    // The test holds the window of the project too.
    drop(second);
    first.settle();
    let gone = first.cx.borrow().read(|_| board.upgrade().is_none());
    assert!(gone, "the view of the closed window is let go");
}

/// AR-1: a build whose plugin has no view for its window and its tab: they say so, and the start says what does
/// not fit.
#[gpui_kit::test]
fn ar1_a_window_and_a_tab_without_their_views_say_so(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins_with_views: without_views,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.press_shortcut(TOGGLE_BOARD);
    let text = running.update(|window, _| {
        let message = window
            .within(webcyclone_ui::tool_window_element_id(BOARD))
            .find("message");
        message.label().unwrap().to_owned()
    });
    assert_eq!(text, "This build has no view for the window");
    running.open_page("a", false);
    assert_eq!(running.layout(), "[pad.page:a*!]");
    running.press_shortcut("editor.close-tab");
    assert_eq!(running.layout(), "");
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
}

/// AR-3, AG-6: the views of a plugin that do not fit its manifest are errors of the start.
#[test]
fn ag6_views_that_do_not_fit_the_manifest_are_errors() {
    let core = TestHost::new(ManualRuntime::new());
    let misfit = |host| {
        let (plugin, views) = pad::plugin(host);
        let (factories, _) = views.into_parts();
        let mut views = NativeViews::new();
        for (id, factory) in factories.into_iter().filter(|(id, _)| id != PAGE) {
            views.add(id, move |key, host, window, cx| {
                factory(key, host, window, cx)
            });
        }
        views.add("pad.nothing", |_, _, _, _| unreachable!());
        (plugin, views)
    };
    let plugins: [PluginWithViews; 1] = [("pad", misfit)];
    let registered = register_views(&core.registry, &core.host(), plugins);
    let errors: Vec<_> = registered
        .errors
        .iter()
        .map(|error| (error.code.as_str(), error.place.as_str()))
        .collect();
    assert_eq!(
        errors,
        [
            (
                "native-views.unknown",
                "plugin pad, native view pad.nothing"
            ),
            ("native-views.unknown", "plugin pad, native view pad.page"),
        ]
    );
    assert_eq!(registered.views.len(), 1);
}

/// What a test window shows: the view a factory made.
struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// How a station tests its view without the application (docs/decisions/0052): the factory with a host of
/// views of the test, the view in a window of the test, the keys given to it as the core gives them, its
/// buttons clicked, its commands run.
#[gpui_kit::test]
fn run1_a_view_is_tested_without_the_application(cx: &mut TestAppContext) {
    // A view of gpui-kit needs its theme.
    cx.update(gpui_kit::init);
    let core = TestHost::new(ManualRuntime::new());
    let (_, views) = pad::plugin(core.host());
    let view_host = TestViewHost::new(&[("board.clear", "Clear")]);
    let factory = views.factory(BOARD).unwrap().clone();
    let made = Rc::new(std::cell::RefCell::new(None));
    let keep = made.clone();
    let (_, window) = cx.add_window_view(|window, cx| {
        let view_host: Rc<dyn ViewHost> = view_host.clone();
        let view = factory("", &view_host, window, cx);
        let shown = view.view().clone();
        *keep.borrow_mut() = Some(view);
        Holder(shown)
    });
    let view = made.borrow_mut().take().unwrap();
    let take = view.key_handler().unwrap().clone();
    window.update(|window, cx| {
        for key in ["h", "i", "ctrl-c"] {
            let mut keystroke = Keystroke::parse(key).unwrap();
            if key.len() == 1 {
                keystroke.key_char = Some(key.to_owned());
            }
            assert!(take(&keystroke, window, cx), "{key}");
        }
    });
    let board: Entity<Board> = view.view().clone().downcast().unwrap();
    let read = |window: &mut gpui_kit::VisualTestContext| {
        window.update(|_, cx| {
            let board = board.read(cx);
            (board.typed.clone(), board.keys.clone())
        })
    };
    assert_eq!(read(window), ("hi".to_owned(), vec!["ctrl-c".to_owned()]));

    // The button asks the host to run its command; the command itself is the view's.
    window.update(|window, cx| {
        window.render_frame(cx);
        window.within("board").click("clear", cx);
    });
    assert_eq!(view_host.take_ran(), [CLEAR]);
    let (_, clear) = &view.commands()[0];
    window
        .update(|window, cx| clear(Vec::new(), window, cx))
        .unwrap();
    assert_eq!(read(window), (String::new(), Vec::new()));
}
