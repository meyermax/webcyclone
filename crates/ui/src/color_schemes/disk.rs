//! The files of the color schemes (U44, docs/decisions/0192), read and written on threads of the core (AR-4): the
//! directory is looked at as the settings are, and what the window changes is written in the order of the changes.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use webcyclone_core::{
    ErrorCode, Runtime, WATCH_INTERVAL,
    api::{BoxFuture, errors::ApiError},
    write_whole, writes,
};

use super::{
    Scheme,
    file::{self, is_a_name},
};
use crate::{
    bell::{Bell, Inbox, forward},
    window::State,
};

/// The directory next to the settings of the person.
pub const DIRECTORY: &str = "color-schemes";
/// A file that is longer is no scheme.
const LONGEST: u64 = 256 * 1024;

/// What the files say.
pub struct Read {
    pub schemes: Vec<Scheme>,
    pub errors: Vec<ApiError>,
    /// How many writes had ended when the reading began.
    after: u64,
}

/// What is to be written, and how far it is.
#[derive(Default)]
pub struct Desk {
    /// The text of each file by the name of its scheme; `None`: the file is to go.
    wanted: Mutex<BTreeMap<String, Option<String>>>,
    /// One write at a time: the last text of a file is the one that stays.
    turn: Mutex<()>,
    started: AtomicU64,
    ended: AtomicU64,
}

impl Desk {
    /// Whether the files were read after everything the window has written.
    pub fn is_after_all(&self, read: &Read) -> bool {
        read.after == self.started.load(Ordering::SeqCst)
    }

    fn wanted(&self) -> MutexGuard<'_, BTreeMap<String, Option<String>>> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What was read from now on until [`Desk::ends`] is not what the window shows.
    pub fn begins(&self) {
        self.started.fetch_add(1, Ordering::SeqCst);
    }

    /// The files are read once more.
    pub fn ends(&self) {
        self.ended.fetch_add(1, Ordering::SeqCst);
    }

    /// Writes everything that waits. A change that came meanwhile may have been written by the one before it.
    fn write(&self, directory: &Path) -> io::Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        // The window can go on changing colors while this writes.
        let wanted = std::mem::take(&mut *self.wanted());
        let path = |name: &str| directory.join(format!("{name}.toml"));
        let remove = |name: &str| match fs::remove_file(path(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        let gone = wanted.iter().filter(|(_, text)| text.is_none());
        // On most disks a name that differs in capitals only is the same file: it goes before the new one comes.
        let is_a_twin = |name: &String| {
            let mut written = wanted.iter().filter(|(_, text)| text.is_some());
            written.any(|(other, _)| other.to_lowercase() == name.to_lowercase())
        };
        let (twins, gone): (Vec<_>, Vec<_>) =
            gone.map(|(name, _)| name).partition(|name| is_a_twin(name));
        for name in twins {
            remove(name)?;
        }
        for (name, text) in &wanted {
            if let Some(text) = text {
                let partial = directory.join(format!(".{name}.toml.partial"));
                write_whole(&path(name), &partial, text.as_bytes())?;
            }
        }
        for name in gone {
            remove(name)?;
        }
        Ok(())
    }
}

/// Writes the files of schemes, or takes them away, after the ones before them.
pub fn write(s: &State, changes: Vec<(String, Option<String>)>) {
    let Some(project) = &s.project else {
        return;
    };
    let Some(paths) = &project.user else {
        project.messages.command_failed(no_place());
        return;
    };
    let directory = paths.config_dir().join(DIRECTORY);
    let desk = s.color_schemes.desk.clone();
    let messages = project.messages.clone();
    desk.wanted().extend(changes);
    desk.begins();
    project.runtime.spawn(Box::pin(async move {
        let (writer, place) = (desk.clone(), directory.clone());
        let written = writes::write(
            &directory,
            writes::Place::Data,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || writer.write(&place),
        );
        let written = written.await;
        desk.ends();
        if let Err(error) = written {
            messages.command_failed(not_written(&directory, &error));
        }
    }));
}

fn no_place() -> ApiError {
    ErrorCode::SettingsNoFile.error(
        "the files of the user",
        "there is no place for the files of the user",
        "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
        "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
    )
}

fn not_written(directory: &Path, error: &io::Error) -> ApiError {
    let fix = match writes::Failure::found_in(error) {
        Some(writes::Failure::RefusedToProcess) => writes::refused_once_fix(
            "change the color scheme again in a minute",
            "quit WebCyclone, start it again and change the color scheme again",
        ),
        _ => {
            "allow to write the directory and its files, then change the color scheme again".into()
        }
    };
    ErrorCode::SettingsUnwritableFile.error(
        format!("directory {}", directory.display()),
        format!("cannot write the color scheme: {error}"),
        "a directory that can be written",
        fix,
    )
}

/// Reads the schemes now and whenever their files change, for as long as the window is there.
pub fn watch(
    directory: PathBuf,
    desk: &Arc<Desk>,
    runtime: &Arc<dyn Runtime>,
    bell: &Bell,
) -> Inbox<Read> {
    let source = Watched {
        directory,
        seen: None,
        timers: runtime.clone(),
        desk: Arc::downgrade(desk),
    };
    forward(&**runtime, bell, source, Watched::soon)
}

/// The files of the schemes as they were: the name, the length and the time of each one.
type Files = Vec<(PathBuf, u64, Option<SystemTime>)>;

struct Watched {
    directory: PathBuf,
    seen: Option<(Files, u64)>,
    timers: Arc<dyn Runtime>,
    desk: Weak<Desk>,
}

impl Watched {
    fn soon(&mut self) -> BoxFuture<'_, Option<Read>> {
        Box::pin(self.next())
    }

    async fn next(&mut self) -> Option<Read> {
        loop {
            // The window is gone.
            let after = self.desk.upgrade()?.ended.load(Ordering::SeqCst);
            let now = (files(&self.directory), after);
            if self.seen.as_ref() != Some(&now) {
                // A person without a scheme: nothing to say.
                let is_news = self.seen.is_some() || !now.0.is_empty();
                let read = is_news.then(|| read(&now.0, after));
                self.seen = Some(now);
                if read.is_some() {
                    return read;
                }
            }
            self.timers.timer(WATCH_INTERVAL).await;
        }
    }
}

/// The files of the directory that may be schemes, by their names.
fn files(directory: &Path) -> Files {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    let files = entries.filter_map(|entry| {
        let path = entry.path();
        let is_a_scheme = path.extension().is_some_and(|it| it == "toml")
            && path.file_stem()?.to_str().is_some_and(is_a_name);
        let metadata = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        is_a_scheme.then(|| (path, metadata.len(), metadata.modified().ok()))
    });
    let mut files: Files = files.collect();
    // Without the ending, as the window puts a new one in its place: `Mono` stands before `Mono 2`.
    files.sort_by_cached_key(|(path, ..)| {
        let name = path.file_stem().unwrap_or_default();
        name.to_string_lossy().to_lowercase()
    });
    files
}

fn read(files: &Files, after: u64) -> Read {
    let mut all = Read {
        schemes: Vec::new(),
        errors: Vec::new(),
        after,
    };
    for (path, length, _) in files {
        let place = path.display().to_string();
        let text = match length {
            ..=LONGEST => fs::read_to_string(path),
            _ => Err(io::Error::other("it is longer than a color scheme can be")),
        };
        match text {
            Ok(text) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let (scheme, errors) = file::parse(&text, &name, &place);
                all.schemes.push(scheme);
                all.errors.extend(errors);
            }
            // It went away since the directory was looked at.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => all.errors.push(ErrorCode::SettingsUnreadableFile.error(
                format!("file {place}"),
                format!("cannot read the color scheme: {error}"),
                "a file of text in UTF-8",
                "allow to read the file, correct it, or take it out of the directory",
            )),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U44, UI-110: the schemes are in the order of their names, whatever their files end with.
    #[test]
    fn u44_ui110_the_files_are_in_the_order_of_the_names() {
        let directory = tempfile::tempdir().unwrap();
        for name in [
            "Mono 2.toml",
            "zebra.toml",
            "Mono.toml",
            "Ночь.toml",
            "notes.txt",
        ] {
            fs::write(directory.path().join(name), "").unwrap();
        }
        let files = files(directory.path());
        let names = files.iter().map(|(path, ..)| path.file_stem().unwrap());
        let names: Vec<_> = names.map(|name| name.to_str().unwrap()).collect();
        assert_eq!(names, ["Mono", "Mono 2", "zebra", "Ночь"]);
    }
}
