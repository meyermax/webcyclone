//! The module `views` of the plugin git: the only one with GPUI (docs/decisions/0052,
//! `crates/app/tests/policy/views.rs`). It sees `webcyclone-view-api`, gpui-kit and the rest of its plugin,
//! nothing of the crates of the core.
//!
//! - [`diff`]: the tab of a difference (GIT-3, step 5), the editor view `git.diff`;
//! - [`commit`]: the window Commit (GIT-2, step 6), the tool window `git.commit-window`, with [`commit_window`] and
//!   [`shelf`]: its tabs Commit and Shelf (UI-27, docs/decisions/0153);
//! - [`log`]: the tool window Git with the log and the panel of a commit (GIT-6, step 8), `git.log`;
//! - [`window`] and [`console`]: the window Git with the log and the console of the commands of `git` as the tabs of
//!   its title (UI-25, docs/decisions/0150).

use std::sync::Arc;

use gpui_kit::AppContext as _;
use webcyclone_view_api::{NativeView, NativeViews};

use crate::{
    Git,
    console::Console,
    diff::{
        DiffKey, DiffSource,
        commands::{
            COLLAPSE_UNCHANGED, DIFF, JUMP_TO_SOURCE, NEXT_DIFFERENCE, NEXT_FILE,
            PREVIOUS_DIFFERENCE, PREVIOUS_FILE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT,
        },
        sides::GitSource,
    },
};

pub mod diff;
// The window Commit (step 6 of stage 3, docs/decisions/0058).
pub mod commit;
// Its tabs and its shelf (UI-27, docs/decisions/0153).
pub mod commit_window;
pub mod shelf;
// The window Git (step 8 of stage 3, docs/decisions/0059).
pub mod log;
// Its tabs and its console (UI-25, docs/decisions/0150).
pub mod console;
pub mod window;

pub use commit::CommitView;
pub use commit_window::CommitWindow;
pub use console::ConsoleView;
pub use diff::DiffView;
pub use log::LogView;
pub use shelf::ShelfView;
pub use window::GitWindow;

/// The factories of the views of the plugin, which read git and the documents through the plugin.
pub(crate) fn add(views: &mut NativeViews, git: Arc<Git>) {
    // The window Commit (step 6 of stage 3) with its tab Shelf (UI-27).
    let shelf = Arc::new(crate::shelf::GitShelf(git.clone()));
    commit::add_with_shelf(views, git.commit().clone(), shelf);
    add_with(views, Arc::new(GitSource(git.clone())));
    // The window Git (step 8 of stage 3, docs/decisions/0059) with its console (UI-25, docs/decisions/0150).
    let console = git.queue().console().clone();
    add_window_with(views, Arc::new(crate::log::source::GitLog(git)), console);
}

/// The factory of the window Git with a source of the log of its own — the plugin's one, or the one of a test — and an
/// empty console.
pub fn add_log_with(views: &mut NativeViews, source: Arc<dyn crate::log::LogSource>) {
    add_window_with(views, source, Console::new());
}

/// The factory of the window Git: the log of `source` and the console of `console` as the tabs of its title (UI-25).
pub fn add_window_with(
    views: &mut NativeViews,
    source: Arc<dyn crate::log::LogSource>,
    console: Arc<Console>,
) {
    NativeViews::add(
        views,
        crate::log::commands::WINDOW,
        move |_, view_host, window, cx| {
            let source = source.clone();
            let log = cx.new(|cx| LogView::new(source, view_host.clone(), window, cx));
            window::made(log, console.clone(), view_host, window, cx)
        },
    );
}

/// The factory of the tab of a difference with a source of its own: the plugin's one, or the one of a test.
/// The key is the text of a [`DiffKey`]; any other text is taken as the path of a working file.
pub fn add_with(views: &mut NativeViews, source: Arc<dyn DiffSource>) {
    // Not `views.add(…)`: the policy of the disk reads that spelling as `GitignoreBuilder::add`, which reads a
    // file (crates/app/tests/policy/disk.rs).
    NativeViews::add(views, DIFF, move |tab, view_host, window, cx| {
        let key = DiffKey::decode(tab).unwrap_or_else(|| DiffKey::working(tab));
        let source = source.clone();
        let tab = tab.to_owned();
        let view = cx.new(|cx| DiffView::new(tab, key, source, view_host.clone(), window, cx));
        NativeView::new(&view, cx)
            .title_with(&view, DiffView::title)
            .command(NEXT_DIFFERENCE, &view, |view, _, _, cx| {
                view.step(true, cx);
                Ok(())
            })
            .command(PREVIOUS_DIFFERENCE, &view, |view, _, _, cx| {
                view.step(false, cx);
                Ok(())
            })
            .command(TOGGLE_DIFF_LAYOUT, &view, |view, _, _, cx| {
                view.toggle_layout(cx);
                Ok(())
            })
            .command(REVERT_DIFFERENCE, &view, |view, _, _, cx| {
                view.revert_current(cx);
                Ok(())
            })
            // The bar of the reference (UI-28).
            .command(JUMP_TO_SOURCE, &view, |view, _, _, cx| {
                view.jump_to_source(cx);
                Ok(())
            })
            .command(PREVIOUS_FILE, &view, |view, _, _, cx| {
                view.go_to_file(false, cx);
                Ok(())
            })
            .command(NEXT_FILE, &view, |view, _, _, cx| {
                view.go_to_file(true, cx);
                Ok(())
            })
            .command(COLLAPSE_UNCHANGED, &view, |view, _, _, cx| {
                view.toggle_unchanged(cx);
                Ok(())
            })
    });
}
