//! A path from outside the windows (U20, UI-175, docs/decisions/0190): the command of a terminal gives one, with the
//! line, and so does the system (`open -a WebCyclone f.ts`, a drop on the icon in the Dock). A directory is a project
//! (UI-8). A file opens in the open project it is in, the innermost one; one that is in none opens in the project in
//! front; without a project its repository opens, or its directory, and else the file by itself ([`super::single`]).

use std::path::{Component, Path, PathBuf};

use webcyclone_core::api::{errors::ApiError, text::Position};

use super::directory::{self, Directory};
use crate::editor::visits::Visit;

/// The path of a file that is not there, as git gives it to the programs that compare.
const NOTHING: &str = "/dev/null";

/// Something to open that came from outside the windows.
#[derive(Clone, Debug, Default)]
pub struct Outside {
    pub path: PathBuf,
    /// Where the caret goes.
    pub place: Option<Position>,
    /// The old file of a comparison, whose new one is [`Self::path`] (U49).
    pub against: Option<PathBuf>,
    /// The text between both, in a comparison of three.
    pub middle: Option<PathBuf>,
    /// git keeps a conflict of it: it opens in the window of a merge (G21).
    pub is_in_conflict: bool,
    /// The directory the terminal is in: a file of no open project opens in the project that has this one.
    pub near: Option<PathBuf>,
    /// Who waits until the person is done with it (U49).
    pub visit: Option<Visit>,
    /// The person chose this file and not its project: without an open one it has a window of its own (U23, `single`).
    pub is_single: bool,
}

impl Outside {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    /// What the person chose in a dialog of the system or in the Finder.
    pub(super) fn single(path: PathBuf) -> Self {
        Self {
            is_single: true,
            ..Self::new(path)
        }
    }

    /// The file that says which project it is about: of a comparison with nothing, the other one.
    pub(super) fn looked_at(&self) -> &Path {
        match &self.against {
            Some(old) if self.is_nothing() => old,
            _ => &self.path,
        }
    }

    /// The new file of a comparison is not there.
    pub(super) fn is_nothing(&self) -> bool {
        self.path == Path::new(NOTHING)
    }

    /// It does not open: whoever waits hears why.
    pub(super) fn failed(&self, error: &ApiError) {
        if let Some(visit) = &self.visit {
            visit.failed(error);
        }
    }
}

/// What a path is.
#[derive(Debug)]
pub(super) enum Found {
    Directory(Directory),
    File(File),
}

#[derive(Debug)]
pub(super) struct File {
    /// As it was given: a project opened by a symbolic link has its files under that name.
    given: PathBuf,
    pub real: PathBuf,
    /// The directory that opens as a project when none is open; `None`: only the home directory or the root of the
    /// disk would do, and those are no projects.
    pub project: Option<PathBuf>,
}

/// Looks at a path. Reads the disk: not for the main thread (AR-4).
pub(super) fn look(path: &Path, home: Option<&Path>) -> Result<Found, ApiError> {
    let not_opened = |error| directory::not_opened(path, Some(error));
    if std::fs::metadata(path).map_err(not_opened)?.is_dir() {
        return Ok(Found::Directory(Directory::of(path)));
    }
    let real = path.canonicalize().map_err(not_opened)?;
    let project = project_for(&real, home, |directory| directory.join(".git").exists());
    Ok(Found::File(File {
        given: path.to_owned(),
        real,
        project,
    }))
}

/// The directory of a terminal, as a file in it: the project it is in is found as the one of a file.
pub(super) fn near(directory: &Path, home: Option<&Path>) -> Option<File> {
    let real = directory.canonicalize().ok()?.join("*");
    let project = project_for(&real, home, |directory| directory.join(".git").exists());
    Some(File {
        given: directory.join("*"),
        real,
        project,
    })
}

/// The directory to open for a file that no open project has: its repository, else the directory it is in.
fn project_for(
    file: &Path,
    home: Option<&Path>,
    is_repository: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let fits = |directory: &&Path| directory.parent().is_some() && Some(*directory) != home;
    let mut above = file.ancestors().skip(1).filter(fits);
    let repository = above.clone().find(|directory| is_repository(directory));
    let own = above.next().filter(|own| Some(*own) == file.parent());
    repository.or(own).map(Path::to_owned)
}

impl File {
    /// Which of the open projects has the file, and its path there. `projects`: the directory of each as it was opened,
    /// and where it really is.
    pub(super) fn place_in<'a>(
        &self,
        projects: impl Iterator<Item = (&'a Path, &'a Path)>,
    ) -> Option<(usize, PathBuf)> {
        let climbs = |part| matches!(part, Component::ParentDir);
        let given = Some(&self.given).filter(|given| !given.components().any(climbs));
        let has = projects.enumerate().filter_map(|(at, (root, real))| {
            let path = match given.filter(|given| given.starts_with(root)) {
                Some(given) => given,
                None => Some(&self.real).filter(|file| file.starts_with(real))?,
            };
            Some((real.components().count(), (at, path.clone())))
        });
        has.max_by_key(|(depth, _)| *depth).map(|(_, found)| found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(given: &str, real: &str) -> File {
        File {
            given: given.into(),
            real: real.into(),
            project: None,
        }
    }

    /// U20: a file is of the innermost open project that has it, by the name it was given or by where it really is; the
    /// path is the one the project knows it by.
    #[test]
    fn u20_ui175_a_file_is_of_the_innermost_project() {
        let projects = [
            ("/work/shop", "/work/shop"),
            ("/link/api", "/work/shop/api"),
            ("/work/other", "/work/other"),
        ];
        let place = |file: File| {
            let projects = projects.iter();
            let found = file.place_in(projects.map(|it| (Path::new(it.0), Path::new(it.1))));
            found.map(|(at, path)| (at, path.display().to_string()))
        };
        let at = |at: usize, path: &str| Some((at, path.to_owned()));
        let same = |path| place(file(path, path));
        assert_eq!(same("/work/shop/a.ts"), at(0, "/work/shop/a.ts"));
        assert_eq!(same("/work/shop/api/a.ts"), at(1, "/work/shop/api/a.ts"));
        // Whatever the order in which they were opened.
        let inner = file("/work/shop/api/a.ts", "/work/shop/api/a.ts");
        let reversed = projects.iter().rev();
        let found = inner.place_in(reversed.map(|it| (Path::new(it.0), Path::new(it.1))));
        assert_eq!(found.map(|(at, _)| at), Some(1));
        let by_link = file("/link/api/a.ts", "/work/shop/api/a.ts");
        assert_eq!(place(by_link), at(1, "/link/api/a.ts"));
        let up = file("/work/other/../shop/a.ts", "/work/shop/a.ts");
        assert_eq!(place(up), at(0, "/work/shop/a.ts"), "not of `other`");
        assert_eq!(same("/work/shopping/a.ts"), None);
    }

    /// U20: without a project the repository of the file opens, else its directory; never the home directory, nor the
    /// whole disk.
    #[test]
    fn u20_a_file_without_a_project_opens_its_repository() {
        let home = Path::new("/home/me");
        let opens = |file: &str| {
            let is_repository = |it: &Path| [home, Path::new("/home/me/shop")].contains(&it);
            let project = project_for(Path::new(file), Some(home), is_repository);
            project.map(|it| it.display().to_string())
        };
        let some = |path: &str| Some(path.to_owned());
        assert_eq!(opens("/home/me/shop/src/a.ts"), some("/home/me/shop"));
        assert_eq!(opens("/home/me/notes/old/a.md"), some("/home/me/notes/old"));
        assert_eq!(opens("/home/me/.zshrc"), None);
        assert_eq!(opens("/a.txt"), None);
    }

    /// U49: a comparison is about its new file, and about the old one when the new one is not there.
    #[test]
    fn u49_a_comparison_is_about_a_file_that_is_there() {
        let compared = |new: &str, old: Option<&str>| {
            let outside = Outside {
                against: old.map(PathBuf::from),
                ..Outside::new(new.into())
            };
            outside.looked_at().display().to_string()
        };
        assert_eq!(compared("/a", None), "/a");
        assert_eq!(compared("/a", Some("/b")), "/a");
        assert_eq!(compared("/dev/null", Some("/b")), "/b");
        assert_eq!(compared("/a", Some("/dev/null")), "/a");
    }
}
