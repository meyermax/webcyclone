//! The read-only attribute of a file (E57, ED-139, docs/decisions/0177): a file the disk says may not be written is
//! locked — the status bar says so, and an edit asks whether the attribute goes, as an edit of a library asks
//! ([`super::protection`]). A save puts a new file in the place of the old one, so without the question the attribute
//! would not hold.

use std::{collections::HashSet, fs, io, path::Path};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::editor::{Editor, Link, News};

pub const TOGGLE_READ_ONLY: &str = "editor.toggle-read-only";

/// The documents whose files may not be written, by their names.
#[derive(Debug, Default)]
pub struct Locked(HashSet<String>);

impl Locked {
    pub fn has(&self, name: &str) -> bool {
        self.0.contains(name)
    }
}

/// A thread of the core looks whether the file of a document may be written.
pub(in crate::editor) fn look(link: &Link, name: String) {
    let Ok(file) = link.paths.absolute(&name) else {
        return;
    };
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        // A file that is not there is not locked: the tab says that it is gone.
        let is_locked = is_read_only(&file).unwrap_or(false);
        let _ = send.send(News::Locked { name, is_locked }).await;
    }));
}

/// What [`look`] or [`set`] found. Whether the window looks another way.
pub(in crate::editor) fn heard(editor: &mut Editor, name: String, is_locked: bool) -> bool {
    let locked = &mut editor.parts.kinds.locked.0;
    let changed = match is_locked {
        true => locked.insert(name),
        false => locked.remove(&name),
    };
    editor.dirty |= changed;
    changed
}

/// Toggle Read-Only Attribute of the file in front; `false`: there is no text in front.
pub(super) fn toggle(editor: &mut Editor) -> bool {
    let Some(name) = editor.front().map(|tab| tab.name.clone()) else {
        return false;
    };
    let is_locked = editor.parts.kinds.locked.has(&name);
    set(editor, name, !is_locked);
    true
}

/// The file may not be written from now on, or may be again.
pub(super) fn set(editor: &mut Editor, name: String, is_locked: bool) {
    let Some(link) = &editor.link else {
        return;
    };
    let Ok(file) = link.paths.absolute(&name) else {
        return;
    };
    let (send, messages) = (link.send.clone(), link.messages.clone());
    let document = name.clone();
    link.runtime.spawn(Box::pin(async move {
        if let Err(error) = make_read_only(&file, is_locked) {
            messages.command_failed(not_set(&name, &error));
        }
        let is_locked = is_read_only(&file).unwrap_or(false);
        let _ = send.send(News::Locked { name, is_locked }).await;
    }));
    if !is_locked {
        // The edit that asked goes in now, not after the disk.
        heard(editor, document, false);
    }
}

pub(crate) fn is_read_only(file: &Path) -> io::Result<bool> {
    fs::metadata(file).map(|metadata| metadata.permissions().readonly())
}

/// Changes the attribute: on Unix the right of the owner to write comes back, of nobody else.
fn make_read_only(file: &Path, is_read_only: bool) -> io::Result<()> {
    let mut permissions = fs::metadata(file)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = permissions.mode();
        permissions.set_mode(match is_read_only {
            true => mode & !0o222,
            false => mode | 0o200,
        });
    }
    #[cfg(not(unix))]
    permissions.set_readonly(is_read_only);
    fs::set_permissions(file, permissions)
}

fn not_set(name: &str, error: &io::Error) -> ApiError {
    ErrorCode::DocumentsNotSaved.error(
        format!("the file {name}"),
        format!("its read-only attribute cannot be changed: {error}"),
        "a file of the user on a disk that can be written",
        "check who owns the file and the disk it is on",
    )
}
