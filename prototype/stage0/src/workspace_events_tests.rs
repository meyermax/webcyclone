//! Headless UI tests of what stage 0 step 2 added to the workspace: opening a
//! file from the project tree, the events the bench mode times, and closing
//! a tab.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::test::{TestAppContextExt, TestWindowExt};
// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Point, Subscription, TestAppContext,
    WindowBounds, WindowOptions, point, px, size,
};

use crate::workspace::{Workspace, WorkspaceEvent};

/// What the workspace announced, in order: `"scanned"` or `"opened <text>"`.
type Seen = Rc<RefCell<Vec<String>>>;

fn open_workspace(
    cx: &mut TestAppContext,
    root: PathBuf,
) -> (AnyWindowHandle, Entity<Workspace>, Seen, Subscription) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(1200.), px(800.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (handle, workspace) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Workspace::new(root, window, cx))
        })
        .expect("open test window");

        let seen = Seen::default();
        let subscription = cx.subscribe(&workspace, {
            let seen = seen.clone();
            move |_, event: &WorkspaceEvent, cx| {
                seen.borrow_mut().push(match event {
                    WorkspaceEvent::ProjectScanned => "scanned".to_string(),
                    WorkspaceEvent::EditorOpened { panel } => {
                        let text = panel.read(cx).editor().read(cx).text().to_string();
                        format!("opened {text}")
                    }
                });
            }
        });
        (handle, workspace, seen, subscription)
    })
}

async fn wait_for_events(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    seen: &Seen,
    count: usize,
) {
    let seen = seen.clone();
    cx.wait_for(handle, Duration::from_secs(5), move |_, _| {
        seen.borrow().len() >= count
    })
    .await;
}

/// Stage 0, result 2: the file is opened from the project tree by a click.
#[gpui_kit::test]
async fn stage0_step2_a_click_in_the_project_tree_opens_the_file(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("big.ts"), "export const answer = 42;\n").unwrap();
    let (handle, _workspace, seen, _subscription) = open_workspace(cx, dir.path().to_path_buf());
    wait_for_events(cx, handle, &seen, 1).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("editor-panel").is_none());
        // The only row of the tree sits right under the panel's root name.
        window.click_at("project-panel", point(px(60.), px(44.)), cx);
    })
    .unwrap();
    wait_for_events(cx, handle, &seen, 2).await;

    assert_eq!(
        *seen.borrow(),
        ["scanned", "opened export const answer = 42;\n"]
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find_all("editor-panel").len(), 1);
    })
    .unwrap();
}

/// The bench mode opens and closes one file many times: closing must remove
/// the tab, and the next open must read the file again.
#[gpui_kit::test]
async fn stage0_step4_closing_a_tab_lets_the_file_open_from_scratch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.ts");
    std::fs::write(&file, "let first = 1;\n").unwrap();
    let (handle, workspace, seen, _subscription) = open_workspace(cx, dir.path().to_path_buf());
    wait_for_events(cx, handle, &seen, 1).await;

    for (round, text) in ["let first = 1;\n", "let second = 2;\n"]
        .into_iter()
        .enumerate()
    {
        std::fs::write(&file, text).unwrap();
        cx.update_window(handle, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.open_file(file.clone(), window, cx);
            });
        })
        .unwrap();
        wait_for_events(cx, handle, &seen, round + 2).await;
        assert_eq!(seen.borrow().last().unwrap(), &format!("opened {text}"));

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_all("editor-panel").len(), 1);
            workspace.update(cx, |workspace, cx| {
                workspace.close_file(&file, window, cx);
                // Closing a file that has no tab is not an error.
                workspace.close_file(&file, window, cx);
            });
            window.render_frame(cx);
            assert!(window.try_find("editor-panel").is_none());
        })
        .unwrap();
    }
}
