//! Before a project closes and before the application quits by its command (UI-8, ED-5): the processes that a
//! plugin asked to let finish (`processes.finish-before-leaving`, such as a `git checkout`) and the tasks that
//! said they change the files (`background.finish-before-leaving`, such as a commit of several processes and its
//! index, review C of stage 3, finding 1) are waited for, [`LIMIT`] at most, with a dialog that says what runs and a button that does not wait. Cut in the
//! middle they would leave the files of the user half-changed (review A, findings 3, 4 and 13;
//! `docs/decisions/0062-review-a-fixes.md`). Escape keeps the project open: the work goes on.
//!
//! The system can end the application without asking it (the Dock, the end of a session): then nothing waits,
//! and the processes get `SIGTERM`, so that `git` removes its locks.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyWindowHandle, App, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{WindowExt as _, button::Button, dialog::DialogFooter},
    div,
};
use rust_i18n::t;
use webcyclone_editor::{Leaving, Quit};

use crate::application::Application;

/// How long a project that closes, or the application that quits, waits for what changes the files.
pub(crate) const LIMIT: Duration = Duration::from_secs(30);

/// The id of the text of the dialog, for the tests and the readers of the screen.
pub const WAITING_ID: &str = "finishing-waiting";
/// The id of the button that does not wait.
pub const NOW_ID: &str = "finishing-now";

/// `then`, once what the projects `apps` run to its end has ended, or after [`LIMIT`], or when the user does
/// not wait. The dialog is in `window`.
pub(crate) fn first(
    apps: Vec<Application>,
    leaving: Leaving,
    window: AnyWindowHandle,
    then: Quit,
) -> Quit {
    Rc::new(move |cx: &mut App| {
        let locale = rust_i18n::locale().to_string();
        let mut doing = Vec::new();
        let mut ends = Vec::new();
        for app in &apps {
            // A work of several processes, which the task of a plugin marks whole (review C of stage 3, finding 1),
            // and the processes marked one by one.
            let (tasks, tasks_end) = app.services.background.finishing();
            let (processes, processes_end) = app.processes.finishing();
            if tasks.is_empty() && processes.is_empty() {
                continue;
            }
            for marked in tasks.into_iter().chain(processes) {
                // One line as it reads: the dialog is the core's, the words are the plugin's (docs/decisions/0087).
                let text = app.registry.message(&marked.plugin, &marked.doing, &locale);
                let text = webcyclone_core::shown_line(&text, webcyclone_core::SHOWN_DOING);
                if !doing.contains(&text) {
                    doing.push(text);
                }
            }
            ends.push(Box::pin(async move {
                tasks_end.await;
                processes_end.await;
            })
                as std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>);
        }
        if doing.is_empty() {
            return then(cx);
        }
        // The question before leaving may answer in this window while it is being updated: the dialog opens
        // after that.
        let then = then.clone();
        cx.defer(move |cx| wait(doing, ends, leaving, window, then, cx));
    })
}

fn wait(
    doing: Vec<String>,
    ends: Vec<impl std::future::Future<Output = ()> + Send + 'static>,
    leaving: Leaving,
    window: AnyWindowHandle,
    then: Quit,
    cx: &mut App,
) {
    // Once: by the end of the work, by the limit, by the button; Escape keeps the project open. The dialog
    // closes because of an answer too, which is not Escape.
    let over = Rc::new(Cell::new(false));
    let answered = Rc::new(Cell::new(false));
    let go: Rc<dyn Fn(&mut App)> = {
        let over = over.clone();
        Rc::new(move |cx: &mut App| {
            if !over.replace(true) {
                then(cx);
            }
        })
    };
    let (title, now) = match leaving {
        Leaving::Quit => (t!("finishing.quit_title"), t!("finishing.quit_now")),
        Leaving::CloseProject => (t!("finishing.close_title"), t!("finishing.close_now")),
    };
    let title = SharedString::from(title.into_owned());
    let now = SharedString::from(now.into_owned());
    let text = SharedString::from(
        t!(
            "finishing.waiting",
            doing = doing.join("\n"),
            seconds = LIMIT.as_secs()
        )
        .into_owned(),
    );
    let shown = window.update(cx, |_, window, cx| {
        let (button_go, closed) = (go.clone(), over.clone());
        let answered = answered.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let button_go = button_go.clone();
            let (closed, answered_close, answered_button) =
                (closed.clone(), answered.clone(), answered.clone());
            dialog
                .title(div().child(title.clone()))
                .child(
                    div()
                        .id(WAITING_ID)
                        .aria_label(text.clone())
                        .test_support()
                        .text_sm()
                        .whitespace_normal()
                        .child(text.clone()),
                )
                .footer(
                    DialogFooter::new().child(
                        Button::new(NOW_ID)
                            .label(now.clone())
                            .outline()
                            .tab_stop(false)
                            .on_click(move |_, window, cx| {
                                answered_button.set(true);
                                window.close_dialog(cx);
                                button_go(cx);
                            }),
                    ),
                )
                // Escape or a click outside: the user keeps working, the work goes on.
                .on_close(move |_, _, _| {
                    if !answered_close.get() {
                        closed.set(true);
                    }
                })
        });
    });
    if shown.is_err() {
        return go(cx);
    }
    let all = async move {
        for ended in ends {
            ended.await;
        }
    };
    let limit = cx.background_executor().timer(LIMIT);
    cx.spawn(async move |cx| {
        first_of(all, limit).await;
        cx.update(|cx| {
            if over.get() {
                return;
            }
            answered.set(true);
            let _ = window.update(cx, |_, window, cx| window.close_dialog(cx));
            go(cx);
        });
    })
    .detach();
}

/// Waits for the first of two futures; the other one is dropped.
async fn first_of(
    one: impl std::future::Future<Output = ()>,
    other: impl std::future::Future<Output = ()>,
) {
    let mut one = std::pin::pin!(one);
    let mut other = std::pin::pin!(other);
    std::future::poll_fn(|cx| {
        if one.as_mut().poll(cx).is_ready() || other.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(());
        }
        std::task::Poll::Pending
    })
    .await
}
