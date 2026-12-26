//! The plugin `docker` knows what the program has as long as somebody looks (R30): it reads the lists once and again after
//! each event of `docker events`. Without the program, or without trust, it says why there is nothing.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    Runtime,
    api::{
        Host,
        processes::{ProcessCommand, ProcessOutput},
        tool_windows::TreeNode,
    },
    docker::{containers, images, named},
};

use super::{
    cli,
    things::{NOTE, Things},
};
use crate::{bell::Bell, editor::services::plugin as services};

/// What changes the lists. A check of the health of a container is an event too, every few seconds, and changes nothing.
const EVENTS: [&str; 14] = [
    "create",
    "start",
    "die",
    "stop",
    "destroy",
    "pause",
    "unpause",
    "rename",
    "pull",
    "delete",
    "tag",
    "untag",
    "connect",
    "disconnect",
];
/// Several events come together: the lists are read after the last of them.
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Known {
    pub things: Things,
    /// Why there is nothing, for the person.
    pub error: Option<String>,
    /// The lists were read once.
    pub is_read: bool,
    /// Grows when they were read again.
    pub version: u32,
    is_followed: bool,
    /// Wakes the window: the marks of a file of Compose show the state of its services.
    bell: Bell,
}

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub host: Host,
    pub runtime: Arc<dyn Runtime>,
    known: Arc<Mutex<Known>>,
}

impl Parts {
    pub fn new(host: Host, runtime: Arc<dyn Runtime>) -> Self {
        Self {
            host,
            runtime,
            known: Arc::default(),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rows under one of them, or the first ones: a person looks from then on.
    pub fn nodes(&self, parent: Option<&str>) -> Vec<TreeNode> {
        if parent.is_none() {
            self.look();
        }
        let known = self.lock();
        match (&known.error, known.is_read) {
            (Some(reason), _) => vec![TreeNode::new(NOTE, reason.as_str())],
            (None, false) => vec![TreeNode::new(NOTE, t!("editor.docker.asking").into_owned())],
            (None, true) => known.things.nodes(parent),
        }
    }

    pub fn refresh(&self) {
        // The window Services has them too (R20). One that is not there has nothing to refresh.
        for window in [super::plugin::WINDOW, services::WINDOW] {
            let _ = self.host.tool_windows.refresh(window.into(), None);
        }
        self.lock().bell.ring();
    }

    /// The window looks: it hears of every change from now on.
    pub fn look_for(&self, bell: &Bell) {
        self.lock().bell = bell.clone();
        self.look();
    }

    /// Somebody looks: a task follows the program from now on, if none does.
    pub fn look(&self) {
        if !self.host.project.is_trusted() {
            self.lock().error = Some(t!("editor.docker.not_trusted").into_owned());
            return;
        }
        if !std::mem::replace(&mut self.lock().is_followed, true) {
            self.runtime.spawn(Box::pin(follow(self.clone())));
        }
    }

    /// Reads the lists again.
    pub async fn read(&self) {
        let read = self.all().await;
        let mut known = self.lock();
        known.is_read = true;
        known.version += 1;
        match read {
            Ok(things) => (known.things, known.error) = (things, None),
            Err(reason) => (known.things, known.error) = (Things::default(), Some(reason)),
        }
        drop(known);
        self.refresh();
    }

    async fn all(&self) -> Result<Things, String> {
        let list = async |what: &[&str]| {
            let arguments: Vec<&str> = what
                .iter()
                .copied()
                .chain(["--format", "{{json .}}"])
                .collect();
            cli::ask(&self.host, &self.runtime, &arguments).await
        };
        Ok(Things {
            containers: containers(&list(&["ps", "--all", "--no-trunc"]).await?),
            images: images(&list(&["image", "ls"]).await?),
            volumes: named(&list(&["volume", "ls"]).await?),
            networks: named(&list(&["network", "ls"]).await?),
        })
    }
}

/// Reads the lists and follows the events until the program ends.
async fn follow(parts: Parts) {
    // First the events, so that nothing is missed between the two.
    let filters = EVENTS.map(|event| format!("event={event}"));
    let filters = filters
        .iter()
        .flat_map(|filter| ["--filter", filter.as_str()]);
    let arguments = ["events", "--format", "{{.Action}}"]
        .into_iter()
        .chain(filters);
    let command = ProcessCommand::new(cli::program(&parts.host), arguments);
    let processes = parts.host.processes.clone();
    let started = processes.start(cli::PROCESS.into(), command).await;
    parts.read().await;
    if let Ok(number) = started {
        let _ = processes.close_input(number);
        let mut has_news = false;
        loop {
            let next = async { Some(processes.read(number).await) };
            let pause = async {
                match has_news {
                    true => parts.runtime.timer(PAUSE).await,
                    false => std::future::pending().await,
                }
                None
            };
            match futures_lite::future::or(next, pause).await {
                Some(Ok(ProcessOutput::Standard(_))) => has_news = true,
                Some(Ok(ProcessOutput::Error(_))) => {}
                // The program ended, or the project closes.
                Some(Ok(ProcessOutput::Exited(_)) | Err(_)) => break,
                None => {
                    has_news = false;
                    parts.read().await;
                }
            }
        }
    }
    // Docker may have gone: the lists say it. The next look begins again.
    parts.read().await;
    parts.lock().is_followed = false;
}
