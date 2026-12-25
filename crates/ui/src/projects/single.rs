//! A file of the disk opens by itself (U23, docs/decisions/0193): File | Open…, "Open With" of the Finder, the command
//! line. It takes the way of every path from outside the windows ([`super::files`]). One that is in no open project is a
//! document that the plugins hear nothing of: nobody trusted its directory, and a language server would read the
//! configuration that is there. Without a project there is a window for such files: its directory is an empty one of the
//! program, never trusted, and nothing of it is kept for the next run.

use std::path::{Path, PathBuf};

use rune::{FileDialogOptions, Tx};

use super::{Directory, Outside, Program};
use crate::{
    editor::{Editor, kinds::protection},
    project::Project,
    window::State,
};

/// The directory of the window of the files, among the data of the program.
const DIRECTORY: &str = "single-files";

/// The directory of the window of the files, as it is on the disk: made when it is not there.
pub(super) fn directory(path: &Path) -> Directory {
    // Without it the window says that its directory is not there.
    let _ = webcyclone_core::writes::create_dir_all(path, None);
    Directory::of(path)
}

impl Program {
    /// The directory of the window of the files.
    pub(super) fn directory_of_files(&self) -> PathBuf {
        let paths = self.0.setup.paths.as_ref();
        let data = paths.map(|paths| paths.data_dir().to_owned());
        data.unwrap_or_else(std::env::temp_dir).join(DIRECTORY)
    }

    /// Opens what the person chose: a directory as a project, a file in the window it belongs to.
    pub fn open_single(&self, path: PathBuf) {
        self.open_from_outside(vec![Outside::single(path)]);
    }

    /// The window of the files, in front; its key.
    pub(super) fn open_window_of_files(&self, directory: Directory) -> Option<String> {
        let Some(window) = self.add(self.directory_of_files(), directory, true) else {
            self.tell_untold();
            return None;
        };
        let key = window.key.clone();
        self.0.set.borrow_mut().front = Some(key.clone());
        self.tell_behind();
        self.0.windows.open(window);
        self.close_welcome();
        self.0.rings.ring_all();
        Some(key)
    }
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

/// Before a file opens in a window: outside of its project the plugins hear nothing of it. One that is open already, such
/// as a declaration in a library, stays the document they know. The person asked for this file, so its first edit does not
/// ask whether it is meant, as in WebStorm (E22).
pub(super) fn stands_alone(editor: &mut Editor, project: &Project, file: &Path) {
    let Ok(name) = project.paths.name(&file.to_string_lossy()) else {
        return; // the command that opens it says why
    };
    if !Path::new(&name).is_absolute() {
        return;
    }
    if editor.named(&name).is_none() {
        project.calls.keep_alone(&name);
    }
    protection::is_meant(editor, &name);
}
