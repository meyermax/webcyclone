//! The module of the plugin `git` with GPUI: its native views (variant A). It sees `view_api`, gpui-kit and
//! the state of its own plugin, nothing of `webcyclone-ui`.

pub mod commit;
pub mod diff;
pub mod log;

use std::sync::Arc;

use gpui_kit::{AppContext as _, Focusable as _};
use rust_i18n::t;

use super::{COMMIT, COMMIT_AND_PUSH, DIFF, DO_COMMIT, GitState, LOG, NEXT_CHANGE, SHOW_DIFF};
use crate::view_api::{NativeView, NativeViews, ViewCommand};

/// The factories of the three views. Each captures the state of the plugin: that is how a view gets the
/// data of its plugin. The services of the core it would get the same way, from the `Host` the plugin got.
pub fn views(state: Arc<GitState>) -> NativeViews {
    let mut views = NativeViews::default();
    let log_state = state.clone();
    views.add(LOG, move |_, host, _, cx| {
        let view = cx.new(|cx| log::LogView::new(log_state.log_shape, host.clone(), cx));
        let weak = view.downgrade();
        let show_diff: ViewCommand = std::rc::Rc::new(move |_, window, cx| {
            let _ = weak.update(cx, |view, cx| view.show_diff(window, cx));
            Ok(())
        });
        NativeView {
            focus: view.focus_handle(cx),
            view: view.into(),
            title: t!("log.title").into(),
            commands: vec![(SHOW_DIFF.into(), show_diff)],
        }
    });
    let commit_state = state.clone();
    views.add(COMMIT, move |_, host, window, cx| {
        let changes = commit_state.changes.clone();
        let state = commit_state.clone();
        let view = cx.new(|cx| commit::CommitView::new(&changes, state, host.clone(), window, cx));
        let command = |act: fn(
            &mut commit::CommitView,
            &mut gpui_kit::Window,
            &mut gpui_kit::Context<commit::CommitView>,
        )|
         -> ViewCommand {
            let weak = view.downgrade();
            std::rc::Rc::new(move |_, window, cx| {
                let _ = weak.update(cx, |view, cx| act(view, window, cx));
                Ok(())
            })
        };
        NativeView {
            focus: view.focus_handle(cx),
            title: t!("commit.title").into(),
            commands: vec![
                (
                    DO_COMMIT.into(),
                    command(|view, window, cx| view.commit(false, window, cx)),
                ),
                (
                    COMMIT_AND_PUSH.into(),
                    command(|view, window, cx| view.commit(true, window, cx)),
                ),
                (SHOW_DIFF.into(), command(commit::CommitView::show_diff)),
            ],
            view: view.into(),
        }
    });
    views.add(DIFF, move |key, _, _, cx| {
        let view = cx.new(|cx| diff::DiffTab::new(key, cx));
        let weak = view.downgrade();
        let next: ViewCommand = std::rc::Rc::new(move |_, _, cx| {
            let _ = weak.update(cx, |view, cx| view.next_change(cx));
            Ok(())
        });
        let file = key.rsplit_once(':').map_or(key, |(_, path)| path);
        let file = file.rsplit('/').next().unwrap_or(file);
        NativeView {
            focus: view.focus_handle(cx),
            view: view.into(),
            title: t!("diff.title", file = file).into(),
            commands: vec![(NEXT_CHANGE.into(), next)],
        }
    });
    views
}
