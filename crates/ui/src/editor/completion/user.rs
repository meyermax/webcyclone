//! The templates of the person in the window (E47, E48, docs/decisions/0181): `live-templates.toml` next to the
//! settings is read on a thread of the core, again whenever it changes, as the settings are; what is wrong in it is
//! said in a card.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

use webcyclone_core::{
    ErrorCode, Runtime, WATCH_INTERVAL,
    api::{BoxFuture, errors::ApiError},
};

use crate::{
    bell::{Bell, Inbox, forward},
    editor::templates::{
        file::{self, FILE, Templates},
        live::{Live, Now, built_in},
    },
    messages::Messages,
};

/// The live templates of the program, made once.
static BUILT_IN: LazyLock<Vec<Arc<Live>>> =
    LazyLock::new(|| built_in().into_iter().map(Arc::new).collect());

/// The templates of the person as the window knows them.
pub struct User {
    pub templates: Templates,
    /// The ones of the person and then the ones of the program.
    live: Vec<Arc<Live>>,
    read: Option<Inbox<Templates>>,
    /// The task that looks at the file ends with it.
    alive: Arc<()>,
}

impl Default for User {
    fn default() -> Self {
        Self {
            templates: Templates::default(),
            live: BUILT_IN.clone(),
            read: None,
            alive: Arc::default(),
        }
    }
}

/// Where the file is.
pub fn path(directory: &Path) -> PathBuf {
    directory.join(FILE)
}

impl User {
    pub fn live(&self) -> &[Arc<Live>] {
        &self.live
    }

    pub fn is_watched(&self) -> bool {
        self.read.is_some()
    }

    /// Reads the file and then again whenever it changes, for as long as the window has the project.
    pub fn watch(&mut self, path: PathBuf, runtime: &Arc<dyn Runtime>, bell: &Bell) {
        let source = Watched {
            path,
            seen: None,
            timers: runtime.clone(),
            window: Arc::downgrade(&self.alive),
        };
        self.read = Some(forward(&**runtime, bell, source, Watched::soon));
    }

    /// Takes what was read. Whether something was.
    pub fn poll(&mut self, messages: &Messages) -> bool {
        let read = self.read.as_ref().map(Inbox::drain);
        let Some(templates) = read.and_then(|mut read| read.pop()) else {
            return false;
        };
        messages.withdraw(std::mem::take(&mut self.templates.errors));
        messages.not_used(templates.errors.clone());
        let own = templates.live.iter().cloned().map(Arc::new);
        self.live = own.chain(BUILT_IN.iter().cloned()).collect();
        self.templates = templates;
        true
    }
}

/// The file and what it was when it was read last.
struct Watched {
    path: PathBuf,
    seen: Option<Option<(u64, Option<SystemTime>)>>,
    timers: Arc<dyn Runtime>,
    window: Weak<()>,
}

impl Watched {
    fn soon(&mut self) -> BoxFuture<'_, Option<Templates>> {
        Box::pin(self.next())
    }

    async fn next(&mut self) -> Option<Templates> {
        loop {
            let metadata = fs::metadata(&self.path).ok();
            let now = metadata.map(|it| (it.len(), it.modified().ok()));
            if self.seen.as_ref() != Some(&now) {
                // A window begins without the file of the person: nothing to say of one that is not there.
                let is_news = self.seen.is_some() || now.is_some();
                self.seen = Some(now);
                if is_news {
                    return Some(read(&self.path));
                }
            }
            self.timers.timer(WATCH_INTERVAL).await;
            // The window is gone.
            self.window.upgrade()?;
        }
    }
}

fn read(path: &Path) -> Templates {
    match fs::read_to_string(path) {
        Ok(text) => file::parse(&text, &path.display().to_string()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Templates::default(),
        Err(error) => Templates {
            errors: vec![unreadable(path, &error)],
            ..Templates::default()
        },
    }
}

fn unreadable(path: &Path, error: &io::Error) -> ApiError {
    ErrorCode::SettingsUnreadableFile.error(
        format!("file {}", path.display()),
        format!("cannot read the file: {error}"),
        "a file of text in UTF-8",
        "allow to read the file, or correct it",
    )
}

/// The time by the clock of the person.
pub fn now() -> Now {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let milliseconds = since.map_or(0, |since| since.as_millis() as i64);
    let local = rune::LocalTime::at(milliseconds);
    Now {
        year: local.year,
        month: local.month,
        day: local.day,
        hour: local.hour,
        minute: local.minute,
        second: local.second,
    }
}

/// The name of the person as the system knows it.
pub fn name() -> String {
    let name = ["USER", "USERNAME"].into_iter().find_map(std::env::var_os);
    name.map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
