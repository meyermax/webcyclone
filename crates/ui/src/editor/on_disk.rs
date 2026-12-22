//! What the file of an open document is now, found out on a thread of the core (ED-5, AR-4): the same as
//! `crates/editor/src/disk_news.rs` of `main`, without its edits — the tab makes them on the main thread.

use std::path::Path;

use webcyclone_core::{
    ErrorCode,
    api::errors::ApiError,
    documents::{Now, Stamp, Unreadable, disk},
};

/// Looks at the file of a document. A file of the project that became a symbolic link out of it is not read again
/// silently: the document keeps its text and says why (docs/decisions/0084) — a branch of a repository could point it
/// at a key of the person.
pub fn look(file: &Path, name: &str, known: Option<(Stamp, u64)>) -> Now {
    if let Some(error) = leads_out(file, name) {
        return Now::NotText(Unreadable {
            stamp: None,
            hash: None,
            error,
        });
    }
    disk::now(file, name, known)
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
        match look(&file, "a.txt", None) {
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
            matches!(look(&linked, "b.txt", None), Now::Changed(_)),
            "a link inside the project is read"
        );
    }
}
