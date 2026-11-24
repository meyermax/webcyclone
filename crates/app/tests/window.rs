//! Headless UI tests of the application startup and shutdown.

use std::{cell::Cell, path::Path, path::PathBuf, rc::Rc};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size, test::TestWindowExt as _,
};
use webcyclone_app::{cli::Options, start};
use webcyclone_ui::{MAIN_WINDOW_ID, MainWindow, open_main_window};

struct Started {
    window: AnyWindowHandle,
    root: Entity<MainWindow>,
    /// How many times the application was asked to quit.
    quits: Rc<Cell<usize>>,
}

fn start_app(project: &str, cx: &mut TestAppContext) -> Started {
    let options = Options {
        project: PathBuf::from(project),
    };
    let quits = Rc::new(Cell::new(0));
    let (window, root) = cx
        .update(|cx| {
            let quits = quits.clone();
            start(options, move |_| quits.set(quits.get() + 1), cx)
        })
        .expect("the application starts");
    Started {
        window,
        root,
        quits,
    }
}

fn close(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, _| window.remove_window())
        .expect("the window is open");
    cx.run_until_parked();
}

/// Stage 1, step 1: the application opens one window with the root view over its whole area.
#[gpui_kit::test]
fn app_opens_a_window_with_the_root_view(cx: &mut TestAppContext) {
    let app = start_app("/work/app", cx);

    assert_eq!(cx.windows(), [app.window]);
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let root = window.find(MAIN_WINDOW_ID);
        assert!(root.visible());
        assert_eq!(root.bounds().size, window.viewport_size());
        assert_eq!(window.viewport_size(), size(px(1440.), px(900.)));
        assert_eq!(app.root.read(cx).project(), Path::new("/work/app"));
    })
    .unwrap();
    assert_eq!(app.quits.get(), 0);
}

/// QA-4: the name comes from the string resources.
#[gpui_kit::test]
fn app_tells_the_system_its_identifier_and_name(cx: &mut TestAppContext) {
    start_app(".", cx);

    let (id, name) = cx.app_identity().expect("the identity is set");
    assert_eq!(id, "dev.webcyclone.app");
    assert_eq!(name, "WebCyclone");
}

#[gpui_kit::test]
fn app_quits_on_cmd_q(cx: &mut TestAppContext) {
    let app = start_app(".", cx);

    cx.update_window(app.window, |_, window, cx| window.press("q", cx))
        .unwrap();
    assert_eq!(app.quits.get(), 0, "a plain Q does nothing");

    cx.update_window(app.window, |_, window, cx| window.press("cmd-q", cx))
        .unwrap();
    assert_eq!(app.quits.get(), 1);
}

#[gpui_kit::test]
fn app_quits_when_the_last_window_closes_and_not_earlier(cx: &mut TestAppContext) {
    let app = start_app(".", cx);
    let (second, _) = cx
        .update(|cx| open_main_window(PathBuf::from("/work/other"), cx))
        .expect("the second window opens");

    close(app.window, cx);
    assert_eq!(app.quits.get(), 0, "one window is still open");

    close(second, cx);
    assert_eq!(app.quits.get(), 1);
}
