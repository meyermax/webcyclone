//! A file of the disk opens by itself (U23, docs/decisions/0193): File | Open…, "Open With" of the Finder, the command
//! line. A file of an open project is one of its documents. Another one comes into the window in front, as a document
//! that the plugins hear nothing of: nobody trusted its directory, and a language server would read the configuration that
//! is there. Without a project there is a window for such files: its directory is an empty one of the program, never
//! trusted, and nothing of it is kept for the next run.

use std::path::{Component, Path, PathBuf};

use rune::{FileDialogOptions, Tx};
use webcyclone_core::Calls;

use super::{Directory, Mail, News, Program, Set, looked};
use crate::{
    editor::{self, plugin::OPEN_FILE},
    window::State,
};

/// The directory of the window of the files, among the data of the program.
const DIRECTORY: &str = "single-files";

/// A file that was looked at.
pub(super) struct Found {
    path: PathBuf,
    real: PathBuf,
    /// The directory of the window of the files, when no window was open that the file could come into.
    of_files: Option<Directory>,
}

impl Program {
    /// The directory of the window of the files.
    pub(super) fn directory_of_files(&self) -> PathBuf {
        let paths = self.0.setup.paths.as_ref();
        let data = paths.map(|paths| paths.data_dir().to_owned());
        data.unwrap_or_else(std::env::temp_dir).join(DIRECTORY)
    }

    /// Opens what the person chose or the system sent: a directory as a project, a file in the window it belongs to.
    pub fn open_path(&self, path: PathBuf) {
        let roots = self.built_roots();
        let of_files = self.directory_of_files();
        let has_window = self.front().is_some();
        self.find_out(move || {
            if !std::fs::metadata(&path).is_ok_and(|found| found.is_file()) {
                return looked(path, roots);
            }
            let of_files = (!has_window).then(|| {
                // Without it the window says that its directory is not there.
                let _ = std::fs::create_dir_all(&of_files);
                Directory::of(&of_files)
            });
            let real = super::directory::real_path(&path);
            // The documents have no `..` in their names (`ProjectPaths::name`).
            let climbs = path.components().any(|part| part == Component::ParentDir);
            let path = match climbs {
                true => real.clone(),
                false => std::path::absolute(&path).unwrap_or(path),
            };
            News::File(Found {
                path,
                real,
                of_files,
            })
        });
    }

    /// A file that is there: its window comes to the front and opens it.
    pub(super) fn open_file(&self, file: Found) {
        let Found {
            path,
            real,
            of_files,
        } = file;
        let known = {
            let set = self.0.set.borrow();
            if set.is_quitting {
                return;
            }
            let inside = project_of(&set, &path, &real);
            let front = || Some((set.front()?.key.clone(), path.to_string_lossy().into()));
            inside.or_else(front)
        };
        if let Some((key, name)) = known {
            self.go_to(&key);
            self.post(&key, Mail::File(name));
            return;
        }
        let Some(directory) = of_files else {
            // The window closed meanwhile: looked at again, with a directory for the files.
            return self.open_path(path);
        };
        let Some(window) = self.add(self.directory_of_files(), directory, true) else {
            return self.tell_untold();
        };
        let key = window.key.clone();
        self.0.set.borrow_mut().front = Some(key.clone());
        self.tell_behind();
        self.0.windows.open(window);
        self.close_welcome();
        self.post(&key, Mail::File(path.to_string_lossy().into()));
        self.0.rings.ring_all();
    }
}

/// The open project a file is in and its name there; the innermost one when one project is inside of another.
fn project_of(set: &Set, path: &Path, real: &Path) -> Option<(String, String)> {
    let projects = set.open.iter().filter(|open| !open.is_of_files);
    let inside = projects.filter_map(|open| {
        let real_root = &open.directory.real;
        let ways = [(path, &open.root), (path, real_root), (real, real_root)];
        let name = ways
            .into_iter()
            .find_map(|(file, root)| file.strip_prefix(root).ok())?;
        let parts: Vec<_> = name.iter().map(|part| part.to_string_lossy()).collect();
        Some((parts.len(), open.key.clone(), parts.join("/")))
    });
    let (_, key, name) = inside.min_by_key(|(depth, ..)| *depth)?;
    Some((key, name))
}

/// The command `app.open`: asks the system for a file or a directory. Only macOS has one dialog for both; elsewhere this
/// one asks for a file, and Open Project… for a directory.
pub(super) fn ask(program: Option<Program>, tx: &mut Tx) {
    let Some(program) = program else {
        return;
    };
    if program.begins_choosing() {
        let options = FileDialogOptions::default().allow_directories(true);
        tx.open_file_erased(options, move |_, result, _tx| program.chosen(result));
    }
}

/// The window of the files as it opens: no tool window has anything to show, and there is no directory to trust.
pub(super) fn prepare(s: &mut State) {
    let _ = s.shell.places.hide_all();
    s.shell.sync_shown();
    s.projects.trust.never_asks();
}

/// Opens the files that the program left the window, once its project is there.
pub(super) fn open_waiting(s: &mut State) {
    let Some(project) = s.project.clone() else {
        return;
    };
    for name in std::mem::take(&mut s.projects.files) {
        let Ok(name) = project.paths.name(&name) else {
            continue; // a name of the system is absolute and one of the project was made here
        };
        if Path::new(&name).is_absolute() {
            stands_alone(s, &project.calls, &name);
        }
        let (calls, messages) = (project.calls.clone(), project.messages.clone());
        let configuration = project.configuration_read.clone();
        project.runtime.spawn(Box::pin(async move {
            // A plugin that hears of a document asks the settings what it may do (docs/decisions/0120).
            let _ = configuration.recv().await;
            let opened = match calls.run_command(OPEN_FILE, editor::history::arguments(&name, None))
            {
                Ok(call) => call.await,
                Err(error) => Err(error),
            };
            if let Err(error) = opened {
                messages.command_failed(error);
            }
        }));
    }
}

/// A file outside of the project of the window. One that is open already, such as a declaration in a library, stays the
/// document the plugins know. The person asked for this file, so its first edit does not ask whether it is meant, as in
/// WebStorm (E22).
fn stands_alone(s: &mut State, calls: &Calls, name: &str) {
    if s.editor.named(name).is_none() {
        calls.keep_alone(name);
    }
    editor::kinds::protection::is_meant(&mut s.editor, name);
}
