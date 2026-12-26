//! Files that a person writes for the window — the live templates (E47), the scopes (U50): read on a thread of the core
//! as soon as the window has a project, and again whenever one of them changes, as the settings are.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::SystemTime,
};

use webcyclone_core::{
    ErrorCode, Paths, Runtime, WATCH_INTERVAL,
    api::{BoxFuture, errors::ApiError},
    write_whole, writes,
};

use crate::{
    bell::{Bell, Inbox, answer_of, forward},
    window::State,
};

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

/// A file of the person cannot be read, though it is there.
pub fn unreadable(name: &str, error: &io::Error) -> ApiError {
    ErrorCode::SettingsUnreadableFile.error(
        format!("file {name}"),
        format!("cannot read the file: {error}"),
        "a file of text in UTF-8",
        "allow to read the file, or correct it",
    )
}

/// Opens a file among the settings of the person; made with `text` when there is none.
pub fn open_of_the_person(s: &mut State, name: &str, text: &'static str) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let path = project.user.as_ref().map(Paths::config_dir);
    let Some(path) = path.map(|directory| directory.join(name)) else {
        return Err(ErrorCode::SettingsNoFile.error(
            "the files of the user",
            "there is no place for the files of the user",
            "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
            "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
        ));
    };
    open(s, path, writes::Place::Data, text);
    Ok(())
}

/// Opens a file in this window, as any other one (docs/decisions/0193); made with `text` when there is none.
pub fn open(s: &mut State, path: PathBuf, place: writes::Place, text: &'static str) {
    let Some(project) = &s.project else {
        return;
    };
    let messages = project.messages.clone();
    let made = answer_of(project, &s.bell, async move {
        let file = path.clone();
        let written = writes::write(
            &path,
            place,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || begin(&file, text),
        );
        match written.await {
            Ok(()) => Some(path),
            Err(error) => {
                messages.command_failed(ErrorCode::SettingsUnwritableFile.error(
                    format!("file {}", path.display()),
                    format!("cannot write the file: {error}"),
                    "a file that can be written",
                    "allow to write the file and its directory, or make the file yourself",
                ));
                None
            }
        }
    });
    s.projects.made.push(made);
}

/// The file with an example, when there is none.
fn begin(path: &Path, text: &str) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        writes::create_dir_all(parent, None)?;
    }
    write_whole(path, &path.with_extension("toml.partial"), text.as_bytes())
}
