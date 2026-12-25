//! The projects the person opened, the last one first (UI-8, UI-9, docs/decisions/0048): the file
//! `recent-projects.toml` in the directory of the data of the person, the same file the build on GPUI of `main` reads and
//! writes (`crates/app/src/recent.rs` there), so both builds share the list. It is read and written off the main thread
//! (AR-4), under the lock `recent-projects.lock` the other processes take too.

use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use webcyclone_core::Paths;

const FILE: &str = "recent-projects.toml";
const LOCK: &str = "recent-projects.lock";
const KEY: &str = "projects";
const HEADER: &str =
    "# The projects WebCyclone opened, the last one first (UI-8): the real paths of their roots.\n";

/// How many projects the list keeps.
pub const LIMIT: usize = 50;

/// The file of the list; without a directory of data nothing is kept between the runs.
#[derive(Clone, Debug)]
pub struct RecentFile {
    file: Option<PathBuf>,
}

impl RecentFile {
    pub fn of(paths: Option<&Paths>) -> Self {
        Self {
            file: paths.map(|paths| paths.data_dir().join(FILE)),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The list on the disk; a file that is not there is an empty list. The error says what is wrong with the file.
    pub fn read(&self) -> Result<Vec<PathBuf>, String> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        let text = match std::fs::read_to_string(file) {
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

    /// Puts the project first, and returns the list as it is written.
    pub fn add(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        self.change(|list| {
            list.retain(|known| known != root);
            list.insert(0, root.to_owned());
            list.truncate(LIMIT);
        })
    }

    /// Takes the project out (U21), and returns the list as it is written.
    pub fn remove(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        self.change(|list| list.retain(|known| known != root))
    }

    /// Changes the list under the lock the other processes take too. A file that cannot be read is written anew.
    fn change(&self, change: impl FnOnce(&mut Vec<PathBuf>)) -> io::Result<Vec<PathBuf>> {
        let Some(file) = &self.file else {
            let mut list = Vec::new();
            change(&mut list);
            return Ok(list);
        };
        let directory = file.parent().unwrap_or(Path::new("."));
        let lock = webcyclone_core::lock_for_writing(&directory.join(LOCK))?;
        let mut list = self.read().unwrap_or_default();
        change(&mut list);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// docs/decisions/0073: the list moves from the directory of the settings by this name.
    #[test]
    fn rs3_sec2_the_list_is_among_the_files_that_move() {
        assert!(webcyclone_core::MOVED_DATA.contains(&FILE));
    }

    /// UI-8: writers at once — two processes, or two threads of one — lose nothing and leave a whole file.
    #[test]
    fn rs3_ui8_writers_at_once_lose_no_project() {
        let data = tempfile::tempdir().unwrap();
        let file = RecentFile::of(Some(&Paths::new(data.path())));
        std::thread::scope(|scope| {
            for writer in 0..8 {
                let file = &file;
                scope.spawn(move || {
                    for at in 0..5 {
                        file.add(&PathBuf::from(format!("/work/{writer}-{at}")))
                            .unwrap();
                    }
                });
            }
        });
        let list = file.read().unwrap();
        assert_eq!(list.len(), 40, "{list:?}");
    }

    /// RU-3, UI-8: the list puts the project opened last first, keeps each project once, at most LIMIT of them, in the
    /// file `main` reads; a file that is not there is an empty list, one that cannot be read says why.
    #[test]
    fn ru3_ui8_the_recent_projects_are_the_last_opened_first_in_the_file_of_main() {
        let data = tempfile::tempdir().unwrap();
        let paths = Paths::new(data.path());
        let file = RecentFile::of(Some(&paths));
        assert_eq!(file.read(), Ok(Vec::new()));
        file.add(Path::new("/a")).unwrap();
        file.add(Path::new("/b")).unwrap();
        let list = file.add(Path::new("/a")).unwrap();
        assert_eq!(list, [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(file.read().unwrap(), list);
        let text = std::fs::read_to_string(paths.data_dir().join(FILE)).unwrap();
        assert!(text.starts_with(HEADER), "{text}");
        assert!(text.contains("projects = [\"/a\", \"/b\"]"), "{text}");
        assert_eq!(file.remove(Path::new("/a")).unwrap(), [PathBuf::from("/b")]);
        assert_eq!(
            file.remove(Path::new("/gone")).unwrap(),
            [PathBuf::from("/b")]
        );
        assert_eq!(file.read().unwrap(), [PathBuf::from("/b")]);
        for at in 0..LIMIT + 3 {
            file.add(&PathBuf::from(format!("/p{at}"))).unwrap();
        }
        assert_eq!(file.read().unwrap().len(), LIMIT);
        std::fs::write(paths.data_dir().join(FILE), "projects = 3").unwrap();
        assert_eq!(file.read(), Err("`projects` is not a list".into()));
        assert_eq!(RecentFile::of(None).read(), Ok(Vec::new()));
    }
}
