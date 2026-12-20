//! REL-3 with UI-25 (docs/decisions/0150): the tab of its content that a tool window showed comes back in the next run,
//! as the places and the trees of the windows do — the console of the window Git, in front of its place or hidden.

use webcyclone_app::Application;

use crate::support::{Project, Run, User};

const GIT: &str = "git.log";

fn project() -> Project {
    Project::new(&[("src/a.ts", "let a;\n")])
}

/// The tab the window Git shows, once it has its view.
fn shown_tab(run: &Run, app: &Application) -> Option<String> {
    run.cx.read(|cx| {
        let panel = app.main_window.read(cx).tool_window(GIT, cx)?;
        let tabs = panel.read(cx).content_tabs(cx)?;
        Some(tabs.selected.to_string())
    })
}

/// The first run: the window Git shows its console, in front of its place or hidden.
fn first_run(user: &User, a: &Project, hide: bool, cx: &gpui_kit::TestAppContext) {
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.execute(&in_a, "git.show-console", Vec::new());
    assert_eq!(shown_tab(&first, &in_a).as_deref(), Some("console"));
    if hide {
        first.execute(&in_a, "git.toggle-log", Vec::new());
    }
    first.quit(&in_a);
}

/// REL-3, UI-25: the window Git showed its console when the application quit: after a restart it shows it again.
#[gpui_kit::test]
fn ui25_rel3_after_a_restart_the_window_shows_the_tab_it_showed(cx: &mut gpui_kit::TestAppContext) {
    let user = User::new();
    let a = project();
    first_run(&user, &a, false, cx);

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(shown_tab(&second, &in_a).as_deref(), Some("console"));
    assert_eq!(second.messages(second.window_of(&a.root)), [""; 0]);
}

/// REL-3, UI-25: a window that was hidden has its view made only when it is shown: then it shows the tab it showed.
#[gpui_kit::test]
fn ui25_rel3_a_hidden_window_shows_the_tab_it_showed_when_it_is_shown(
    cx: &mut gpui_kit::TestAppContext,
) {
    let user = User::new();
    let a = project();
    first_run(&user, &a, true, cx);

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(
        shown_tab(&second, &in_a),
        None,
        "the window is not shown: no view yet"
    );
    second.execute(&in_a, "git.toggle-log", Vec::new());
    assert_eq!(shown_tab(&second, &in_a).as_deref(), Some("console"));
}
