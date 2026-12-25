//! What the start reads before it opens its windows (AR-4, REL-3, docs/decisions/0044): the file of the set, the settings
//! of the person, the named directories and the directories of the projects of the last run. Each is read on a thread of
//! its own, so one that does not answer — a network volume that hangs, a disk that is asleep — holds neither the others
//! nor the threads of the core; the start waits for [`LOOK_LIMIT`] at most. What is not read by then is said, and nothing
//! of the set is lost: a project that was not looked at waits in its window, a set that was not read is not written over.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_core::api::errors::ApiError;

use super::{
    file::{self, Read},
    said,
};
use crate::projects::{
    directory::{self, Directory},
    plugin::REOPEN_PROJECTS,
};

/// How long the start waits for what it reads. On a disk that answers all of it takes a few milliseconds; a second is
/// far beyond that and still a start the person sees as one.
pub const LOOK_LIMIT: Duration = Duration::from_secs(1);

/// What one part of the look found.
enum Looked {
    /// The file of the set, and whether this process keeps it.
    Set(Read, file::Owner),
    /// What `app.reopen-projects` of the person says.
    Reopens(bool),
    /// The named directory: where it really is.
    Named(Directory),
    /// The command line names a file (U23).
    NamedFile,
    /// A project of the last run: its directory, or `None` when it is not there any more.
    Root(usize, Option<Directory>),
}

/// Reads each part, the directories of the set once the set is read, and ends when all are read or when `limit` is over.
/// `file` is the file of the set; `None` for a run that keeps none.
pub(crate) fn look(
    file: Option<PathBuf>,
    settings: Option<PathBuf>,
    named: Option<PathBuf>,
    limit: Duration,
) -> Found {
    let until = Instant::now() + limit;
    let (sent, events) = std::sync::mpsc::channel::<Looked>();
    let aside = |work: Box<dyn FnOnce() -> Looked + Send>| {
        let sent = sent.clone();
        crate::projects::aside(move || {
            // The look may be over: then nobody listens.
            let _ = sent.send(work());
        });
    };
    if let Some(file) = file.clone() {
        aside(Box::new(move || {
            let owner = file::own(&file);
            let read = match owner {
                file::Owner::Other(_) => Read::Nothing,
                file::Owner::Mine(_) => file::read(&file),
            };
            Looked::Set(read, owner)
        }));
    }
    if let Some(settings) = settings.clone() {
        aside(Box::new(move || Looked::Reopens(reopens(&settings))));
    }
    if let Some(path) = named.clone() {
        aside(Box::new(move || match path.is_file() {
            true => Looked::NamedFile,
            false => Looked::Named(Directory::of(&path)),
        }));
    }
    let mut looking = Looking::new(file, settings.is_some(), named);
    while !looking.is_done() {
        let left = until.saturating_duration_since(Instant::now());
        let Ok(looked) = events.recv_timeout(left) else {
            break;
        };
        for (at, root) in looking.take(looked) {
            aside(Box::new(move || {
                let found = directory::look(&root).ok();
                Looked::Root(at, found)
            }));
        }
    }
    looking.found()
}

/// What the look has so far.
struct Looking {
    file: Option<PathBuf>,
    set: Option<(Read, file::Owner)>,
    has_settings: bool,
    reopens: Option<bool>,
    /// The directory of the command line as it was given, and where it really is.
    given: Option<PathBuf>,
    named: Option<Directory>,
    /// It is a file.
    file_to_open: Option<PathBuf>,
    /// The projects of the last run, once the set is read, each with what was found of it.
    roots: Vec<(PathBuf, Option<Option<Directory>>)>,
}

impl Looking {
    fn new(file: Option<PathBuf>, has_settings: bool, given: Option<PathBuf>) -> Self {
        Self {
            file,
            set: None,
            has_settings,
            reopens: None,
            given,
            named: None,
            file_to_open: None,
            roots: Vec::new(),
        }
    }

    /// Takes what a part found; the directories of the set to look at, once it is read.
    fn take(&mut self, looked: Looked) -> Vec<(usize, PathBuf)> {
        match looked {
            Looked::Set(read, owner) => {
                if let Read::Saved(saved) = &read {
                    self.roots = saved.open.iter().map(|root| (root.clone(), None)).collect();
                }
                self.set = Some((read, owner));
                let roots = self.roots.iter().enumerate();
                return roots.map(|(at, (root, _))| (at, root.clone())).collect();
            }
            Looked::Reopens(reopens) => self.reopens = Some(reopens),
            Looked::Named(directory) => self.named = Some(directory),
            Looked::NamedFile => self.file_to_open = self.given.take(),
            Looked::Root(at, found) => {
                if let Some((_, root)) = self.roots.get_mut(at) {
                    *root = Some(found);
                }
            }
        }
        Vec::new()
    }

    fn is_done(&self) -> bool {
        let set = self.file.is_none() || self.set.is_some();
        let settings = !self.has_settings || self.reopens.is_some();
        let named = self.given.is_none() || self.named.is_some();
        // The directories of the set count only if they are opened.
        let roots =
            self.reopens == Some(false) || self.roots.iter().all(|(_, root)| root.is_some());
        set && settings && named && roots
    }

    /// What was found, and what is said about what was not, by [`LOOK_LIMIT`] if it is over.
    fn found(self) -> Found {
        let seconds = LOOK_LIMIT.as_secs().to_string();
        let mut found = Found {
            file: self.file.clone(),
            reopens: true,
            ..Found::default()
        };
        match (self.file, self.set) {
            (None, _) => {}
            (Some(file), None) => {
                found.set_late = true;
                found.untold.push(said::late_file(&file, &seconds));
            }
            (Some(_), Some((read, owner))) => {
                found.read = read;
                match owner {
                    file::Owner::Mine(handle) => found.owner = handle,
                    file::Owner::Other(lock) => {
                        found.file = None;
                        found.untold.push(said::kept_by_another(&lock));
                    }
                }
            }
        }
        match self.reopens {
            Some(reopens) => found.reopens = reopens,
            None if self.has_settings => found.untold.push(said::late_settings(&seconds)),
            None => {}
        }
        found.opens = self.file_to_open;
        if let Some(given) = self.given {
            // The command line opens its directory whatever is there.
            let directory = self.named.unwrap_or_else(|| Directory::unseen(&given));
            found.named = Some((given, directory));
        }
        if found.reopens && matches!(found.read, Read::Saved(_)) {
            for (root, looked) in self.roots {
                match looked {
                    Some(Some(directory)) => {
                        let identity = directory.identity;
                        let known = found.there.iter().any(|(_, other)| {
                            other
                                .as_ref()
                                .is_some_and(|other| other.is(&directory.real, identity))
                        });
                        if !known {
                            found.there.push((directory.real.clone(), Some(directory)));
                        }
                    }
                    Some(None) => found.gone.push(root),
                    None => {
                        found.untold.push(said::late_project(&root, &seconds));
                        found.there.push((root, None));
                    }
                }
            }
        }
        found
    }
}

/// What [`look`] finds on the disk.
#[derive(Default)]
pub(crate) struct Found {
    /// The file of the set, when this run keeps it.
    pub file: Option<PathBuf>,
    pub read: Read,
    /// The lock that says this process keeps the set, while it runs.
    pub owner: Option<std::fs::File>,
    /// The file was not read in time: this run does not write over it.
    pub set_late: bool,
    /// What `app.reopen-projects` of the person says.
    pub reopens: bool,
    /// The directory of the command line as given, with where it really is.
    pub named: Option<(PathBuf, Directory)>,
    /// The file of the command line, which opens once the windows are there.
    pub opens: Option<PathBuf>,
    /// The projects of the last run that are there, by their real roots, in their order, with their directories; `None`
    /// for one that was not looked at in time. The ones that are not there.
    pub there: Vec<(PathBuf, Option<Directory>)>,
    pub gone: Vec<PathBuf>,
    /// What the person is told: what was not read in time.
    pub untold: Vec<ApiError>,
}

/// What the settings of the person say about [`REOPEN_PROJECTS`]: on, unless they say off. The setting of a
/// project does not count: which projects open is not for one of them to say, and no project is known yet.
fn reopens(settings: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(settings) else {
        return true;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return true; // the store says what is wrong with it
    };
    let (group, key) = REOPEN_PROJECTS.split_once('.').unwrap_or_default();
    let value = table.get(group).and_then(|group| group.get(key));
    value.and_then(toml::Value::as_bool).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::super::file::Saved;
    use super::*;

    fn codes(found: &Found) -> Vec<&str> {
        found
            .untold
            .iter()
            .map(|error| error.code.as_str())
            .collect()
    }

    /// AR-4, REL-3: when [`LOOK_LIMIT`] is over, the start opens what was read and says what was not;
    /// nothing of the set is lost: a project that was not looked at waits in its window (docs/decisions/0044).
    #[test]
    fn rs3_ar4_rel3_what_is_not_read_in_time_is_said_and_nothing_of_the_set_is_lost() {
        let file = PathBuf::from("/data/session.toml");
        let given = Some("/work/named".into());
        let mut looking = Looking::new(Some(file), true, given);
        let saved = Saved {
            open: vec!["/work/a".into(), "/work/b".into()],
            active: Some("/work/b".into()),
            projects: Vec::new(),
            ..Saved::default()
        };
        let roots = looking.take(Looked::Set(Read::Saved(saved), file::Owner::Mine(None)));
        assert_eq!(roots, [(0, "/work/a".into()), (1, "/work/b".into())]);
        let a = Directory {
            real: "/work/a".into(),
            identity: Some((1, 2)),
        };
        looking.take(Looked::Root(0, Some(a)));
        assert!(
            !looking.is_done(),
            "the settings, the named directory and B are not read"
        );
        let found = looking.found();
        assert!(!found.set_late);
        assert!(found.reopens, "as by default");
        let named = Directory::unseen(Path::new("/work/named"));
        assert_eq!(
            found.named,
            Some(("/work/named".into(), named)),
            "the command line opens its directory"
        );
        let there: Vec<_> = found
            .there
            .iter()
            .map(|(root, looked)| (root.clone(), looked.is_some()))
            .collect();
        assert_eq!(
            there,
            [("/work/a".into(), true), ("/work/b".into(), false)],
            "B waits, not looked at"
        );
        assert_eq!(codes(&found), ["app.settings-late", "app.project-late"]);

        // The file of the set itself is not read in time: nothing of it opens, and it is not written over.
        let looking = Looking::new(Some("/data/session.toml".into()), false, None);
        assert!(!looking.is_done());
        let found = looking.found();
        assert!(found.set_late);
        assert_eq!(codes(&found), ["app.session-late"]);

        // Everything read: done, nothing to say.
        let mut looking = Looking::new(Some("/data/session.toml".into()), true, None);
        looking.take(Looked::Set(Read::Nothing, file::Owner::Mine(None)));
        looking.take(Looked::Reopens(false));
        assert!(looking.is_done());
        assert!(looking.found().untold.is_empty());
    }

    /// UI-8: a set kept by another WebCyclone that runs is neither read nor written by this one, which says so
    /// (docs/decisions/0044).
    #[test]
    fn rs3_ui8_a_set_kept_by_another_process_is_not_this_one_s() {
        let mut looking = Looking::new(Some("/data/session.toml".into()), false, None);
        let lock = PathBuf::from("/data/session.lock");
        looking.take(Looked::Set(Read::Nothing, file::Owner::Other(lock)));
        assert!(looking.is_done());
        let found = looking.found();
        assert!(found.file.is_none(), "not written");
        assert!(found.there.is_empty());
        assert_eq!(codes(&found), ["app.session-kept"]);
    }

    /// REL-3, AR-4: the look reads the real files — the set with a project that is there and one that is gone, the setting
    /// of the person, the named directory —, and a run that does not keep the set reads none of it.
    #[test]
    fn rs3_rel3_the_look_reads_the_set_the_settings_and_the_directories() {
        let work = tempfile::tempdir().unwrap();
        let there = work.path().join("there");
        std::fs::create_dir(&there).unwrap();
        let there = there.canonicalize().unwrap();
        let gone = work.path().join("gone");
        let set = work.path().join(file::FILE);
        let saved = Saved {
            open: vec![there.clone(), gone.clone()],
            ..Saved::default()
        };
        std::fs::write(&set, file::text(&saved)).unwrap();
        let settings = work.path().join("settings.toml");
        let look = |file: Option<PathBuf>, named: Option<PathBuf>| {
            look(file, Some(settings.clone()), named, Duration::from_secs(20))
        };
        let found = look(Some(set.clone()), Some(there.clone()));
        assert!(found.reopens, "without a file of settings");
        let real = Directory::of(&there);
        assert_eq!(found.there, [(there.clone(), Some(real.clone()))]);
        assert_eq!(found.gone, [gone]);
        assert_eq!(found.named, Some((there.clone(), real)));
        assert!(found.owner.is_some(), "this process keeps the set");
        // A second one that looks while the first keeps it.
        let second = look(Some(set.clone()), None);
        assert!(second.file.is_none());
        assert_eq!(codes(&second), ["app.session-kept"]);
        drop(found);
        std::fs::write(&settings, "[app]\nreopen-projects = false\n").unwrap();
        let found = look(Some(set), None);
        assert!(!found.reopens);
        assert!(found.there.is_empty(), "nothing of the last run opens");
        assert!(
            matches!(found.read, Read::Saved(_)),
            "how it was left is known"
        );
        let found = look(None, None);
        assert!(found.file.is_none() && matches!(found.read, Read::Nothing));
    }
}
