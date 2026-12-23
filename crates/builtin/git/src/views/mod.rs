//! The views the plugin draws itself, on Rune (`webcyclone_view_api::NativeView`, docs/decisions/0155, 0157, 0163): the
//! tool window Git with its log and the console of the commands of `git` as the tabs of its title (GIT-6, UI-25), and
//! the tab of a difference (GIT-3, UI-28, [`diff`]).
//!
//! A view reads through its source — [`LogSource`], `DiffSource` — on threads of its own and rings the window when a part
//! came (`NativeView::connect`); it never waits on the main thread (AR-4).

use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

use webcyclone_view_api::{NativeView, NativeViews};

use crate::{
    Git,
    console::Console,
    log::{LogSource, commands::WINDOW},
};

pub mod commit;
mod console;
pub mod diff;
mod log;
mod parts;
mod shared;
#[cfg(test)]
mod testing;
mod window;

pub use commit::{CommitWindow, add_commit_with};
pub use console::{LINES, line_key};
pub use diff::{DiffView, add_diff_with};
pub use log::{
    LIST, PANEL, STATUS, arrow_key, author_key, branch_key, commit_key, labels_key, subject_key,
};
pub use window::{GitWindow, Tab};

/// The factories of the views of the plugin.
pub(crate) fn add(views: &mut NativeViews, git: Arc<Git>) {
    let console = git.queue().console().clone();
    add_window_with(views, crate::log::source(&git), console);
    add_diff_with(views, crate::diff::source(&git));
    add_commit_with(views, git.commit().clone(), crate::shelf::source(&git));
}

/// The factory of the window Git: the log of `source` and the console of `console` as the tabs of its title (UI-25). For
/// the plugin and for the tests, which give a source of their own.
pub fn add_window_with(views: &mut NativeViews, source: Arc<dyn LogSource>, console: Arc<Console>) {
    NativeViews::add(views, WINDOW, move |_key: &str| {
        Box::new(GitWindow::new(source.clone(), console.clone())) as Box<dyn NativeView>
    });
}

/// Runs a future to its end on the thread that calls it: the threads of the view wait for the log so, never the main
/// thread.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    struct Unpark(Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        thread::park();
    }
}

/// A text of the resources with its arguments: `%{name}` replaced.
pub(crate) fn with(text: String, arguments: &[(&str, String)]) -> String {
    arguments.iter().fold(text, |text, (name, value)| {
        text.replace(&format!("%{{{name}}}"), value)
    })
}
