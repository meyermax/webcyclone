//! The views the plugin draws itself, on Rune (`webcyclone_view_api::NativeView`, docs/decisions/0155, 0157, 0163): the
//! tool window Git with its log and the console of the commands of `git` as the tabs of its title (GIT-6, UI-25), and
//! the tab of a difference (GIT-3, UI-28, [`diff`]).
//!
//! A view reads through its source — [`LogSource`], `DiffSource` — and rings the window when a part came
//! (`NativeView::connect`); it never waits on the main thread (AR-4). The difference and the shelf are read on threads of
//! the view ([`shared`]); the window Git asks the threads of the plugin and is rung by its futures ([`alarm`],
//! docs/decisions/0167).

use std::sync::Arc;

use webcyclone_view_api::{NativeView, NativeViews};

use crate::{
    Git,
    console::Console,
    log::{LogSource, commands::WINDOW},
};

mod alarm;
pub mod commit;
pub mod conflicts;
mod console;
pub mod diff;
mod history;
pub mod jira;
pub mod lines;
mod log;
pub mod merge;
mod parts;
pub mod push;
mod repository;
pub mod review;
mod rewrite;
mod rows;
mod shared;
pub mod sonar;
pub mod task;
#[cfg(test)]
mod testing;
pub mod three;
mod window;

pub use commit::{CommitWindow, add_commit_with};
pub use conflicts::add_conflicts_with;
pub use console::{CONSOLE, LINES, NO_LINES, console_button_key, line_key};
pub use diff::{DiffView, add_diff_with, all::add_all_with};
pub use history::{HISTORY_BAR, HISTORY_PATH};
pub use lines::add_lines_with;
pub use log::{
    BRANCH_SEARCH, BRANCHES, BRANCHES_EDGE, COPY_ID, FILES, LIST, LOG, OPTIONS_BUTTON,
    OTHER_SIDE_BUTTON, PANEL, PANEL_EDGE, REFRESH_BUTTON, SEARCH, STATUS, STRIP, arrow_key,
    author_key, branch_key, commit_key, date_key, file_key, filter_key, hash_key, labels_key,
    panel_button_key, reset_key, strip_key, subject_key,
};
pub use merge::add_merge_with;
pub use push::{PushWindow, add_push_with};
pub use repository::{REPOSITORY, repository_key};
pub use review::{
    NewReviewPage, ReviewPage, ReviewsWindow, add_new_review_with, add_review_with,
    add_reviews_with,
};
pub use rewrite::{PLAN, PLAN_COMMANDS, PLAN_MESSAGE, PLAN_PUSHED, plan_key};
pub use window::{GitWindow, Tab};

/// The factories of the views of the plugin.
pub(crate) fn add(views: &mut NativeViews, git: Arc<Git>) {
    let console = git.queue().console().clone();
    add_window_with(views, crate::log::source(&git), console);
    add_diff_with(views, crate::diff::source(&git));
    add_all_with(views, crate::diff::source(&git));
    add_conflicts_with(views, crate::merge::source(&git));
    add_merge_with(views, crate::merge::source(&git));
    add_lines_with(views, crate::lines_history::source(&git));
    three::add_three_with(views, crate::diff::three::source(&git));
    add_commit_with(views, git.commit().clone(), crate::shelf::source(&git));
    add_push_with(views, crate::push::source(&git));
    add_reviews_with(views, crate::review::source(&git));
    add_review_with(views, crate::review::source(&git));
    add_new_review_with(views, crate::review::source(&git));
    jira::add_jira_with(views, crate::jira::source(&git));
    sonar::add_sonar_with(views, crate::sonar::source(&git));
    task::add_task_with(views, crate::tasks::source(&git));
}

/// The factory of the window Git: the log of `source` and the console of `console` as the tabs of its title (UI-25). For
/// the plugin and for the tests, which give a source of their own.
pub fn add_window_with(views: &mut NativeViews, source: Arc<dyn LogSource>, console: Arc<Console>) {
    NativeViews::add(views, WINDOW, move |_key: &str| {
        Box::new(GitWindow::new(source.clone(), console.clone())) as Box<dyn NativeView>
    });
}

/// A text of the resources with its arguments: `%{name}` replaced.
pub(crate) fn with(text: String, arguments: &[(&str, String)]) -> String {
    arguments.iter().fold(text, |text, (name, value)| {
        text.replace(&format!("%{{{name}}}"), value)
    })
}
