//! The question about the compiler of Rust that the ports of plugins are built with (AG-13, AG-5, docs/decisions/0127).
//!
//! The toolchain is not a part of the application: WebCyclone downloads it once a person allows it
//! (`core::rust_toolchain`). The question never jumps up by itself: while something needs the compiler and the person
//! has not allowed it, each window of a project shows a notification with a button, and the button — or the command
//! `app.download-rust-compiler` of Find Action — shows the question: what is downloaded, from where, how much, how
//! much of the disk it takes and where it lies.
//!
//! Drawn as the question of trust is (`trust.rs`): "Don't Download" first, so the first Tab reaches it; Return, Escape
//! and a click outside close the question without an answer, and the notification stays; "Don't Download" is the
//! answer that takes it away until something needs the compiler again; only a click on "Download" allows. No call of the control API answers it: the command is one only a person runs
//! (`core::PERSON_ONLY_COMMANDS`), and the answer is a button of this dialog. The answer is written to the data
//! directory in the background and the download begins, shown with the operations of the process.

use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    sync::{Arc, OnceLock},
};

use gpui_kit::{
    App, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowId,
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{
    Fetch, NotificationStore, Runtime,
    api::notifications::Notifications as _,
    rust_toolchain::{RustToolchain, ToolchainState},
};
use webcyclone_ui::{Messages, commands};

/// The command that shows the question.
pub const DOWNLOAD_RUST_COMPILER: &str = "app.download-rust-compiler";

/// The notification of the windows while something needs the compiler; its button is [`DOWNLOAD_RUST_COMPILER`].
pub const RUST_COMPILER_NEEDED: &str = "app.rust-compiler-needed";

/// The question, for the tests and the screen reader: its label is the question.
pub const RUST_COMPILER_QUESTION_ID: &str = "rust-compiler-question";
/// The text of what is downloaded and where.
pub const RUST_COMPILER_DETAIL_ID: &str = "rust-compiler-detail";
/// The button that allows the download.
pub const RUST_COMPILER_DOWNLOAD_ID: &str = "rust-compiler-download";
/// The button that does not.
pub const RUST_COMPILER_DONT_DOWNLOAD_ID: &str = "rust-compiler-dont-download";

/// How the toolchain of the process gets its files: the fetcher of the first project, which is known only when that
/// project starts — the process reads the answers of the person before (docs/decisions/0108).
#[derive(Default)]
pub(crate) struct LateFetch(OnceLock<Arc<dyn Fetch>>);

impl LateFetch {
    /// The first one stays.
    pub(crate) fn set(&self, fetch: Arc<dyn Fetch>) {
        let _ = self.0.set(fetch);
    }
}

impl Fetch for LateFetch {
    fn fetch(&self, url: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        match self.0.get() {
            Some(fetch) => fetch.fetch(url, file, cancelled),
            None => Err("no project of the application downloads yet".into()),
        }
    }

    fn refuses(&self, url: &str) -> Option<String> {
        match self.0.get() {
            Some(fetch) => fetch.refuses(url),
            None => Some("no project of the application downloads yet".into()),
        }
    }
}

/// What the question of a project needs. The toolchain is the process's.
#[derive(Clone)]
pub(crate) struct RustCompiler {
    pub toolchain: RustToolchain,
    pub messages: Messages,
    pub runtime: Arc<dyn Runtime>,
    pub notifications: NotificationStore,
}

impl RustCompiler {
    /// Shows the notification of the window while the person is asked, hides it when they answered.
    pub(crate) fn follow(&self) {
        let this = self.clone();
        let mut changes = self.toolchain.subscribe();
        self.runtime.spawn(Box::pin(async move {
            loop {
                let told = match this.toolchain.is_asking() {
                    true => this
                        .notifications
                        .show(RUST_COMPILER_NEEDED.into(), Vec::new()),
                    false => this.notifications.hide(RUST_COMPILER_NEEDED.into()),
                };
                if let Err(error) = told {
                    this.messages.not_used(vec![error]);
                }
                if changes.next().await.is_none() {
                    return;
                }
            }
        }));
    }

    /// The person answered "Download": remembered and downloaded in the background, not on the thread that draws;
    /// what fails is told here.
    fn download(&self) {
        let this = self.clone();
        // The answer is remembered and written in the background: its first try waits for the disk (AR-4).
        self.runtime.spawn(Box::pin(async move {
            let written = this.toolchain.allowed_by_person();
            if let Err(error) = written.await {
                this.messages.command_failed(error);
            }
            if let Err(error) = this.toolchain.installed().await {
                this.messages.command_failed(error);
            }
        }));
    }

    /// The command of the window of the project. It only shows the question; one at a time. Nothing when the
    /// compiler is installed or being downloaded.
    pub(crate) fn add_command(self, here: WindowId, cx: &mut App) {
        let asking = Rc::new(Cell::new(false));
        let command = move |_, window: &mut Window, cx: &mut App| {
            if asking.get() {
                return Ok(());
            }
            // What the process saw last: the thread that draws does not look at the disk (AR-4).
            if self.toolchain.known_state() != ToolchainState::Missing {
                return Ok(());
            }
            asking.set(true);
            let asked = self.toolchain.question();
            let megabytes = |bytes: u64| (bytes + 500_000) / 1_000_000;
            let place = asked
                .place
                .as_ref()
                .map(|place| place.display().to_string())
                .unwrap_or_default();
            let question = SharedString::from(
                t!("rust_compiler.question", version = asked.version).into_owned(),
            );
            let detail = SharedString::from(
                t!(
                    "rust_compiler.detail",
                    version = asked.version,
                    download = megabytes(asked.download_bytes),
                    server = asked.server,
                    files = asked.files.join(", "),
                    installed = megabytes(asked.installed_bytes),
                    place = place
                )
                .into_owned(),
            );
            let (this, asking) = (self.clone(), asking.clone());
            window.open_dialog(cx, move |dialog, _, _| {
                let (downloading, kept, closed) = (asking.clone(), asking.clone(), asking.clone());
                let (this, declining) = (this.clone(), this.clone());
                // "Don't Download" first: the first Tab reaches it, not "Download".
                let keep = Button::new(RUST_COMPILER_DONT_DOWNLOAD_ID)
                    .label(t!("rust_compiler.dont_download").into_owned())
                    .primary()
                    .on_click(move |_, window, cx| {
                        kept.set(false);
                        declining.toolchain.declined_by_person();
                        window.close_dialog(cx);
                    });
                let download = Button::new(RUST_COMPILER_DOWNLOAD_ID)
                    .label(t!("rust_compiler.download").into_owned())
                    .outline()
                    .on_click(move |_, window, cx| {
                        downloading.set(false);
                        window.close_dialog(cx);
                        this.download();
                    });
                dialog
                    .title(
                        div()
                            .id(RUST_COMPILER_QUESTION_ID)
                            .aria_label(question.clone())
                            .test_support()
                            .child(question.clone()),
                    )
                    .child(
                        div()
                            .id(RUST_COMPILER_DETAIL_ID)
                            .aria_label(detail.clone())
                            .test_support()
                            .text_sm()
                            .whitespace_normal()
                            .child(detail.clone()),
                    )
                    .footer(DialogFooter::new().child(keep).child(download))
                    // Return, Escape or a click outside: nothing is downloaded.
                    .on_close(move |_, _, _| closed.set(false))
            });
            Ok(())
        };
        commands::add_window_command(here, DOWNLOAD_RUST_COMPILER, command, cx);
    }
}
