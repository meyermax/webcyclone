//! The projects the user opened, the last one first (UI-8): a file in the directory of the data of the user,
//! outside of every project. The process reads it once at the start and writes it when a project opens,
//! both in the background (AR-4); the list it shows is the one in memory.
//!
//! Two processes may write it at once: each one locks the file `recent-projects.lock` beside it, reads the
//! list, puts its project first and writes a new file that takes the place of the old one, so neither a
//! project of the other process is lost nor a reader sees half of a file. A file that cannot be read does
//! not stop anything: the list starts again with the next project, and Recent Projects says why it was
//! empty.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use gpui_kit::{App, AppContext as _, Global};
use webcyclone_core::{
    Paths,
    writes::{self, Kind, Patience, Place},
};
use webcyclone_ui::alive::Alive;

const FILE: &str = "recent-projects.toml";
const LOCK: &str = "recent-projects.lock";
const KEY: &str = "projects";
const HEADER: &str =
    "# The projects WebCyclone opened, the last one first (UI-8): the real paths of their roots.\n";

/// How many projects the list keeps.
pub(crate) const LIMIT: usize = 50;

/// The file of the list; without a directory of data nothing is kept between the runs.
#[derive(Clone, Debug)]
pub(crate) struct RecentFile {
    file: Option<PathBuf>,
}

impl RecentFile {
    pub(crate) fn of(paths: Option<&Paths>) -> Self {
        Self {
            file: paths.map(|paths| paths.data_dir().join(FILE)),
        }
    }

    /// The list on the disk; a file that is not there is an empty list. The error says what is wrong with
    /// the file.
    pub(crate) fn read(&self) -> Result<Vec<PathBuf>, String> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| error.message().to_owned())?;
        let list = match table.get(KEY) {
            None => return Ok(Vec::new()),
            Some(toml::Value::Array(list)) => list,
            Some(_) => return Err(format!("`{KEY}` is not a list")),
        };
        let roots = list.iter().map(|root| match root {
            toml::Value::String(root) => Ok(PathBuf::from(root)),
            _ => Err(format!("a project in `{KEY}` is not a path")),
        });
        roots.collect()
    }

    /// Puts the project first, under the lock that the other processes take too, and returns the list as
    /// it is written. A file that cannot be read is written anew. One try: the lock, the read and the write are done
    /// again together when the system refused them (docs/decisions/0114).
    pub(crate) fn add(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        let Some(file) = &self.file else {
            return Ok(vec![root.to_owned()]);
        };
        let directory = file.parent().unwrap_or(Path::new("."));
        let lock = webcyclone_core::lock_for_writing(&directory.join(LOCK))?;
        let mut list = self.read().unwrap_or_default();
        list.retain(|known| known != root);
        list.insert(0, root.to_owned());
        list.truncate(LIMIT);
        let written = write(file, &list);
        // The lock goes with the file handle too.
        let _ = lock.unlock();
        written.map(|()| list)
    }
}

/// A file with another name, then renamed: a reader sees the old list or the new one.
fn write(file: &Path, list: &[PathBuf]) -> io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let mut table = toml::Table::new();
    let roots = list
        .iter()
        .map(|root| toml::Value::String(root.to_string_lossy().into_owned()));
    table.insert(KEY.into(), toml::Value::Array(roots.collect()));
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    let number = WRITES.fetch_add(1, Ordering::Relaxed);
    let partial = file.with_extension(format!("toml.{}.{number}", std::process::id()));
    // Written through to the disk before it takes the name (docs/decisions/0044).
    webcyclone_core::write_whole(file, &partial, format!("{HEADER}{text}").as_bytes())
}

/// The list of the process.
pub(crate) struct Recent {
    file: RecentFile,
    list: Vec<PathBuf>,
    /// What was wrong with the file when it was read, until a project is written into it.
    problem: Option<String>,
}

impl Global for Recent {}

/// Reads the list in the background, once for the process.
pub(crate) fn start(paths: Option<&Paths>, cx: &mut App) {
    if cx.has_global::<Recent>() {
        return;
    }
    let file = RecentFile::of(paths);
    cx.set_global(Recent {
        file: file.clone(),
        list: Vec::new(),
        problem: None,
    });
    let reading = cx.background_spawn(async move { file.read() });
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let read = reading.await;
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| {
            let recent = cx.global_mut::<Recent>();
            match read {
                Ok(list) => {
                    // What opened meanwhile stays first.
                    let opened = std::mem::take(&mut recent.list);
                    let older: Vec<_> = list
                        .into_iter()
                        .filter(|root| !opened.contains(root))
                        .collect();
                    recent.list = opened.into_iter().chain(older).take(LIMIT).collect();
                }
                Err(problem) => recent.problem = Some(problem),
            }
        });
    })
    .detach();
}

/// The project with this root was opened: first in the list, and in the file in the background.
pub(crate) fn remember(root: PathBuf, cx: &mut App) {
    let Some(recent) = cx.try_global::<Recent>() else {
        return;
    };
    let file = recent.file.clone();
    let recent = cx.global_mut::<Recent>();
    recent.list.retain(|known| *known != root);
    recent.list.insert(0, root.clone());
    recent.list.truncate(LIMIT);
    // Without a directory of data the list is the one of this run.
    if file.file.is_none() {
        return;
    }
    // Why it failed is found where the disk is at hand (docs/decisions/0047); a write the system refused is done
    // again, after the earlier ones of the list (docs/decisions/0114).
    let target = file.file.clone().unwrap_or_default();
    let adding = file.clone();
    let writing = cx.background_spawn(async move {
        let written = writes::write(
            &target,
            Place::Data,
            Kind::Change,
            Patience::Again,
            None,
            move || adding.add(&root),
        );
        let written = written.await;
        written.map_err(|error| crate::unwritten::why(file.file.as_deref(), error))
    });
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let written = writing.await;
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| {
            let recent = cx.global_mut::<Recent>();
            match written {
                // What the other processes opened is there too.
                Ok(list) => {
                    recent.list = list;
                    recent.problem = None;
                }
                // Not a problem of reading the list: the user is told what is not written and why
                // (docs/decisions/0047).
                Err(error) => {
                    let file = recent.file.file.clone();
                    crate::unwritten::recent(file.as_deref(), &error, cx);
                }
            }
        });
    })
    .detach();
}

/// The recent projects, the last one first, and what is wrong with the file, if something is.
pub(crate) fn list(cx: &App) -> (Vec<PathBuf>, Option<String>) {
    match cx.try_global::<Recent>() {
        Some(recent) => (recent.list.clone(), recent.problem.clone()),
        None => (Vec::new(), None),
    }
}

#[cfg(test)]
mod tests {
    /// docs/decisions/0073: the list moves from the directory of the settings by this name.
    #[test]
    fn sec2_the_list_is_among_the_files_that_move() {
        assert!(webcyclone_core::MOVED_DATA.contains(&super::FILE));
    }

    use super::*;

    fn in_dir(dir: &Path) -> RecentFile {
        RecentFile {
            file: Some(dir.join(FILE)),
        }
    }

    /// UI-8: the last one first, once each, at most `LIMIT`.
    #[test]
    fn ui8_the_list_puts_the_last_project_first_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = in_dir(dir.path());
        assert_eq!(file.read(), Ok(Vec::new()), "no file, no projects");
        let [a, b] = ["/work/a", "/work/b b"].map(PathBuf::from);
        file.add(&a).unwrap();
        file.add(&b).unwrap();
        assert_eq!(file.add(&a).unwrap(), [a.clone(), b.clone()]);
        assert_eq!(file.read(), Ok(vec![a.clone(), b]));
        for n in 0..LIMIT + 5 {
            file.add(Path::new(&format!("/work/{n}"))).unwrap();
        }
        let list = file.read().unwrap();
        assert_eq!(list.len(), LIMIT);
        assert_eq!(list[0], PathBuf::from(format!("/work/{}", LIMIT + 4)));
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(left.len(), 2, "the list and its lock, no partial file");
    }

    /// UI-8: a file that is not a list says why and is written anew with the next project.
    #[test]
    fn ui8_a_broken_file_is_written_anew() {
        let dir = tempfile::tempdir().unwrap();
        let file = in_dir(dir.path());
        fs::write(dir.path().join(FILE), "projects = [1, 2\n").unwrap();
        assert!(file.read().is_err());
        fs::write(dir.path().join(FILE), "projects = \"/a\"\n").unwrap();
        assert_eq!(file.read(), Err("`projects` is not a list".into()));
        fs::write(dir.path().join(FILE), "projects = [1]\n").unwrap();
        assert_eq!(
            file.read(),
            Err("a project in `projects` is not a path".into())
        );
        let a = PathBuf::from("/work/a");
        assert_eq!(file.add(&a).unwrap(), std::slice::from_ref(&a));
        assert_eq!(file.read(), Ok(vec![a]));
    }

    /// UI-8: two writers at once — two processes, or two threads of one — lose nothing and leave a whole
    /// file.
    #[test]
    fn ui8_writers_at_once_lose_no_project() {
        let dir = tempfile::tempdir().unwrap();
        let writers: Vec<_> = (0..8)
            .map(|writer| {
                let file = in_dir(dir.path());
                std::thread::spawn(move || {
                    for n in 0..5 {
                        file.add(Path::new(&format!("/work/{writer}-{n}"))).unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let list = in_dir(dir.path()).read().unwrap();
        assert_eq!(list.len(), 40, "{list:?}");
    }
}
