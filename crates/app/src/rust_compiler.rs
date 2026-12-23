//! The question about the compiler of Rust that the ports of plugins are built with (AG-13, AG-5, docs/decisions/0127).
//!
//! The toolchain is not a part of the application: WebCyclone downloads it once a person allows it
//! (`core::rust_toolchain`). The question never jumps up by itself: while something needs the compiler and the person has
//! not allowed it, the window of a project shows a notification with a button, and the button — or the command
//! `app.download-rust-compiler` of Find Action — shows the question. Its window on Rune comes with the window of
//! third-party plugins (stage S, station S7): until then the command says that this build has no window for it. No call
//! of the control API answers it: the command is one only a person runs (`core::PERSON_ONLY_COMMANDS`).

use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

use webcyclone_core::{
    Fetch, NotificationStore, Runtime, api::notifications::Notifications as _,
    rust_toolchain::RustToolchain,
};
use webcyclone_ui::messages::Messages;

/// The command that shows the question.
pub const DOWNLOAD_RUST_COMPILER: &str = "app.download-rust-compiler";

/// The notification of the windows while something needs the compiler; its button is [`DOWNLOAD_RUST_COMPILER`].
pub const RUST_COMPILER_NEEDED: &str = "app.rust-compiler-needed";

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
}
