//! Files that a person writes for the window — the live templates (E47), the scopes (U50): read on a thread of the core
//! as soon as the window has a project, and again whenever one of them changes, as the settings are.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Weak},
    time::SystemTime,
};

use webcyclone_core::{Runtime, WATCH_INTERVAL, api::BoxFuture};

use crate::bell::{Bell, Inbox, forward};

/// What the files say, whenever it is news.
pub struct OwnFiles<T> {
    read: Option<Inbox<T>>,
    /// The task that looks at the files ends with it.
    alive: Arc<()>,
}

impl<T> Default for OwnFiles<T> {
    fn default() -> Self {
        Self {
            read: None,
            alive: Arc::default(),
        }
    }
}

impl<T: Send + 'static> OwnFiles<T> {
    pub fn is_watched(&self) -> bool {
        self.read.is_some()
    }

    /// Reads the files with `read` and then again whenever one changes, for as long as the window has the project.
    pub fn watch(
        &mut self,
        paths: Vec<PathBuf>,
        read: fn(&[PathBuf]) -> T,
        runtime: &Arc<dyn Runtime>,
        bell: &Bell,
    ) {
        let source = Watched {
            seen: vec![None; paths.len()],
            paths,
            read,
            timers: runtime.clone(),
            window: Arc::downgrade(&self.alive),
        };
        self.read = Some(forward(&**runtime, bell, source, Watched::soon));
    }

    /// What was read since the last call.
    pub fn news(&self) -> Option<T> {
        self.read.as_ref()?.drain().pop()
    }
}

/// What a file was when it was read last: how long and when it changed. `None`: it was not there.
type Seen = Option<(u64, Option<SystemTime>)>;

struct Watched<T> {
    paths: Vec<PathBuf>,
    read: fn(&[PathBuf]) -> T,
    /// A window begins without the files: nothing to say of ones that are not there.
    seen: Vec<Seen>,
    timers: Arc<dyn Runtime>,
    window: Weak<()>,
}

impl<T: Send + 'static> Watched<T> {
    fn soon(&mut self) -> BoxFuture<'_, Option<T>> {
        Box::pin(self.next())
    }

    async fn next(&mut self) -> Option<T> {
        loop {
            let now = self.paths.iter().map(|path| {
                let metadata = fs::metadata(path).ok()?;
                Some((metadata.len(), metadata.modified().ok()))
            });
            let now: Vec<Seen> = now.collect();
            if self.seen != now {
                self.seen = now;
                return Some((self.read)(&self.paths));
            }
            self.timers.timer(WATCH_INTERVAL).await;
            // The window is gone.
            self.window.upgrade()?;
        }
    }
}
