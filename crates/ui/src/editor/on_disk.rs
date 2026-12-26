//! What the file of an open document is now, found out on a thread of the core (ED-5, AR-4): the same as
//! `crates/editor/src/disk_news.rs` of `main`, without its edits — the tab makes them on the main thread. And how it
//! differs from the text of the tab (U48, docs/decisions/0193).

use std::path::Path;

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        manifest::Contribution,
    },
    documents::{Now, Stamp, Unreadable, disk, text_file::Wanted},
};

use super::{no_editor, tab::Conflict};
use crate::{key_contexts, window::State};

/// The file on the disk against the text of the tab in front.
pub const SHOW_DIFFERENCE: &str = "editor.show-disk-difference";

/// The command of the plugin of git that shows how a text differs from a file, and its parameters.
const COMPARE_TEXT: &str = "git.compare-text";

pub(super) fn command() -> Contribution {
    Command {
        id: SHOW_DIFFERENCE.into(),
        title_key: "editor.autosave.commands.show_disk_difference".into(),
        condition: Some(key_contexts::EDITOR.into()),
        parameters: Vec::new(),
    }
    .into()
}

pub(super) fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    (command == SHOW_DIFFERENCE).then(|| match s.editor.front().map(|tab| tab.id) {
        Some(id) => show_difference(s, id),
        None => Err(no_editor(command)),
    })
}

/// A tab with the text of the disk at the left and the one of the editor at the right, whose differences can be taken
/// over one by one. Without a conflict the disk has what the editor read or wrote last.
pub(super) fn show_difference(s: &State, id: u64) -> Result<(), ApiError> {
    let (Some(project), Some(tab)) = (&s.project, s.editor.tab(id)) else {
        return Err(no_editor(SHOW_DIFFERENCE));
    };
    let of_the_disk = match &tab.conflict {
        Some(Conflict::Changed(read)) => read.file.text.clone(),
        Some(Conflict::NotText { reason }) => return Err(not_text(&tab.name, reason)),
        None => tab.saved.to_string(),
    };
    let title = t!("editor.autosave.on_disk").into_owned();
    let arguments = vec![
        Argument::new("text", of_the_disk),
        Argument::new("title", title),
        Argument::new("path", tab.name.clone()),
    ];
    project
        .runner
        .execute_by_person(COMPARE_TEXT.into(), arguments)
}

fn not_text(name: &str, reason: &str) -> ApiError {
    ErrorCode::DocumentsNotText.error(
        format!("command {SHOW_DIFFERENCE}, file {name}"),
        format!("the file on the disk cannot be read as a text: {reason}"),
        "a text file",
        "open the file in another program to see what it is",
    )
}

/// Looks at the file of a document. A file of the project that became a symbolic link out of it is not read again
/// silently: the document keeps its text and says why (docs/decisions/0084) — a branch of a repository could point it
/// at a key of the person.
pub fn look(file: &Path, name: &str, known: Option<(Stamp, u64)>, wanted: Wanted) -> Now {
    if let Some(error) = leads_out(file, name) {
        return Now::NotText(Unreadable {
            stamp: None,
            hash: None,
            error,
        });
    }
    disk::now(file, name, known, wanted)
}

/// Why the file of a document of the project is not read again: by its real path it is out of the project now.
fn leads_out(file: &Path, name: &str) -> Option<ApiError> {
    let relative = Path::new(name);
    if relative.is_absolute() {
        return None;
    }
    let root = file.ancestors().nth(relative.components().count())?;
    let real_root = root.canonicalize().ok()?;
    let real = file.canonicalize().ok()?;
    if real.starts_with(&real_root) {
        return None;
    }
    Some(ErrorCode::DocumentsNotText.error(
        format!("file {name}"),
        format!(
            "the file of the project is a link to {} now, out of the project: it is not read again",
            real.display()
        ),
        "a file of the project",
        "open the file the link leads to, if you want to see it",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review A, finding A-3 (PL-14, ED-5), carried over from `main`: a file of the project that became a symbolic link
    /// out of it is not read again — the document keeps its text and says why; a link inside the project is read as
    /// before.
    #[cfg(unix)]
    #[test]
    fn ru5_pl14_ed5_a_file_that_became_a_link_out_of_the_project_is_not_read_again() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("id_rsa"), "PRIVATE KEY\n").unwrap();
        std::fs::write(root.path().join("inside.txt"), "inside\n").unwrap();
        let file = root.path().join("a.txt");
        std::os::unix::fs::symlink(outside.path().join("id_rsa"), &file).unwrap();
        match look(&file, "a.txt", None, Wanted::default()) {
            Now::NotText(unreadable) => assert!(
                unreadable.error.message.contains("out of the project"),
                "{}",
                unreadable.error
            ),
            other => panic!("the link out of the project was read: {other:?}"),
        }
        let linked = root.path().join("b.txt");
        std::os::unix::fs::symlink(root.path().join("inside.txt"), &linked).unwrap();
        assert!(
            matches!(
                look(&linked, "b.txt", None, Wanted::default()),
                Now::Changed(_)
            ),
            "a link inside the project is read"
        );
    }
}
