//! The question about the compiler of Rust that the ports of plugins are built with (AG-13, AG-5, docs/decisions/0127).
//!
//! The toolchain is not a part of the application: WebCyclone downloads it once a person allows it
//! (`core::rust_toolchain`). The question never jumps up by itself: while something needs the compiler and the person has
//! not allowed it, the window of a project shows a notification with a button, and the button — or the command
//! `app.download-rust-compiler` of Find Action — shows the question: what is downloaded, from where, how much, and how much
//! room there is (docs/decisions/0214). The download is an operation of the status bar with its progress and Stop; what is
//! downloaded is compared with the sum that the application carries. No call of the control API answers the question: the
//! command is one only a person runs (`core::PERSON_ONLY_COMMANDS`).

use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

use rust_i18n::t;
use webcyclone_core::{
    Fetch, NotificationStore, Runtime,
    api::{notifications::Notifications as _, texts::MessageArgument},
    rust_toolchain::{Question, RustToolchain, ToolchainState},
};
use webcyclone_ui::{
    bell::Bell,
    consents::{Answer, Consent, Consents},
    messages::Messages,
};

use crate::{permissions::folder_of_a_person, program::Program, projects::Application};

/// The command that shows the question.
pub const DOWNLOAD_RUST_COMPILER: &str = "app.download-rust-compiler";

/// The notification of the windows while something needs the compiler; its button is [`DOWNLOAD_RUST_COMPILER`].
pub const RUST_COMPILER_NEEDED: &str = "app.rust-compiler-needed";

/// What the person is told when there is nothing to ask: it is there, or on its way.
pub const RUST_COMPILER_INSTALLED: &str = "app.rust-compiler-installed";
pub const RUST_COMPILER_COMES: &str = "app.rust-compiler-comes";

/// What the questions of the window call this one.
const ABOUT: &str = "rust compiler";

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

    fn of(project: &Application) -> Self {
        Self {
            toolchain: project.rust_toolchain.clone(),
            messages: project.messages.clone(),
            runtime: project.runtime.clone(),
            notifications: project.services.notifications.clone(),
        }
    }

    /// Asks the person, unless it is there or being downloaded. Looks at the disk: not on the thread that draws.
    async fn ask(self, consents: Consents, bell: Bell) {
        let question = match self.toolchain.state() {
            ToolchainState::Missing => self.toolchain.question(),
            ToolchainState::Installed(root) => {
                let place = MessageArgument {
                    name: "place".into(),
                    value: folder_of_a_person(&root),
                };
                return self.tell(RUST_COMPILER_INSTALLED, vec![place]);
            }
            ToolchainState::Downloading => return self.tell(RUST_COMPILER_COMES, Vec::new()),
        };
        let waiting = consents.ask(consent(&question), bell);
        match waiting.answer().await {
            Some(Answer::Allowed(_)) => self.download().await,
            Some(Answer::Refused) => self.toolchain.declined_by_person(),
            // Closed: the notification of whoever needs it stays.
            None => {}
        }
    }

    fn tell(&self, notification: &str, arguments: Vec<MessageArgument>) {
        let told = self.notifications.show(notification.into(), arguments);
        if let Err(error) = told {
            self.messages.not_used(vec![error]);
        }
    }

    /// Remembered and downloaded; what fails is told here, also that the person stopped it.
    async fn download(&self) {
        let written = self.toolchain.allowed_by_person();
        if let Err(error) = written.await {
            self.messages.command_failed(error);
        }
        match self.toolchain.installed().await {
            Ok(root) => {
                let place = MessageArgument {
                    name: "place".into(),
                    value: folder_of_a_person(&root),
                };
                self.tell(RUST_COMPILER_INSTALLED, vec![place]);
            }
            Err(error) => self.messages.command_failed(error),
        }
    }
}

/// Bytes as a person reads them: `432 MB`, `86.8 GB`.
fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000_000 => format!("{} MB", (bytes + 500_000) / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// Shows the question ([`DOWNLOAD_RUST_COMPILER`]).
pub(crate) fn ask(project: &Application, program: &Program, bell: Bell) {
    let consents = project.consents.clone();
    if consents.raise(ABOUT) {
        return bell.ring();
    }
    program.spawn(RustCompiler::of(project).ask(consents, bell));
}

fn consent(asked: &Question) -> Consent {
    let place = asked.place.as_deref().map(folder_of_a_person);
    let mut lines = vec![
        t!(
            "rust_compiler.downloads",
            size = size(asked.download_bytes),
            server = asked.server
        )
        .into_owned(),
    ];
    lines.extend(asked.files.iter().map(|file| format!("– {file}")));
    lines.push(
        t!(
            "rust_compiler.takes",
            size = size(asked.installed_bytes),
            place = place.unwrap_or_default()
        )
        .into_owned(),
    );
    if let Some(free) = asked.free_bytes {
        lines.push(match asked.has_room() {
            true => t!("rust_compiler.free", size = size(free)).into_owned(),
            false => t!(
                "rust_compiler.no_room",
                size = size(free),
                needed = size(asked.download_bytes + asked.installed_bytes)
            )
            .into_owned(),
        });
    }
    Consent {
        about: ABOUT.into(),
        title: t!("rust_compiler.question", version = asked.version).into_owned(),
        who: vec![t!("rust_compiler.why").into_owned()],
        lines,
        note: t!("rust_compiler.note").into_owned(),
        allow: t!("rust_compiler.download").into_owned(),
        refuse: t!("rust_compiler.dont_download").into_owned(),
        is_impossible: !asked.has_room(),
        ..Consent::default()
    }
}
