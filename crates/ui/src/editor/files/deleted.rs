//! What Undo puts back after Delete… (U34, UI-64, docs/decisions/0189). The Trash belongs to the system: a program may not
//! look into it, and what goes there may get another name. So what is deleted is read right before, and the undo makes it
//! again from the memory; what went to the Trash stays there. A large directory, such as `node_modules`, is not read: the
//! undo says that it is in the Trash.

use std::{
    fs::Permissions,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use webcyclone_core::{
    Calls, ProjectPaths,
    api::{
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
    },
    writes,
};

use super::{
    DELETE_FILE, Found, Step, exists, first_made, is_inside, stays_inside, steps_up_to, told,
    under, unwritable,
};

/// The most that is kept of one deletion.
const MOST_PARTS: usize = 5_000;
const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// A file or a directory that went to the Trash.
pub struct Deleted {
    /// From the root of the project.
    pub name: String,
    /// `None`: it was too large, or could not be read.
    pub(in crate::editor) kept: Option<Vec<Part>>,
}

pub(in crate::editor) struct Part {
    step: Step,
    /// Of a file.
    bytes: Vec<u8>,
    /// Not of a link.
    permissions: Option<Permissions>,
}

impl Deleted {
    /// Reads what is about to be deleted.
    pub fn read(found: &Found) -> Self {
        Self {
            name: found.name.clone(),
            kept: read(&found.file, MOST_PARTS, MOST_BYTES).ok().flatten(),
        }
    }

    /// How much memory it takes.
    pub fn size(&self) -> usize {
        let parts = self.kept.iter().flatten();
        parts.map(|part| part.bytes.len()).sum()
    }

    /// The memory is needed for a later one.
    pub fn forget(&mut self) {
        self.kept = None;
    }

    /// Makes it again where it was, unless something is there.
    pub async fn put_back(self, paths: &Arc<ProjectPaths>, calls: &Calls) -> Result<(), ApiError> {
        let Self { name, kept } = self;
        let Some(parts) = kept else {
            return Err(only_in_the_trash(&name));
        };
        let file = paths.resolve(&name)?;
        stays_inside(paths, DELETE_FILE, &name, &file)?;
        if file.symlink_metadata().is_ok() {
            return Err(exists(DELETE_FILE, &name, &file));
        }
        let made = first_made(paths, &name);
        // A try that the system refused goes on from there (docs/decisions/0114).
        let done = Arc::new(Mutex::new(0));
        let (to, guard) = (file.clone(), paths.clone());
        let written = writes::write(
            &file,
            writes::Place::Project,
            writes::Kind::Whole,
            writes::Patience::Again,
            None,
            move || {
                is_inside(&guard, &to)?;
                if let Some(parent) = to.parent() {
                    told(parent, writes::create_dir_all(parent, None))?;
                }
                let mut done = done.lock().unwrap_or_else(PoisonError::into_inner);
                for part in &parts[*done..] {
                    let made = under(&to, part.step.relative());
                    told(&made, part.make(&made))?;
                    *done += 1;
                }
                // Last: nothing is made in a directory that may not be written.
                let mut directories = parts.iter().rev();
                directories.try_for_each(|part| match (&part.step, &part.permissions) {
                    (Step::Directory(relative), Some(permissions)) => {
                        std::fs::set_permissions(under(&to, relative), permissions.clone())
                    }
                    _ => Ok(()),
                })
            },
        );
        let written = written.await;
        // Also what was made before an error is there.
        calls.project_event(ProjectEvent::FilesChanged(vec![FileChange {
            path: made,
            kind: ChangeKind::Created,
        }]));
        written.map_err(|error| unwritable(DELETE_FILE, &name, &file, &error))
    }
}

impl Part {
    fn make(&self, made: &Path) -> io::Result<()> {
        match &self.step {
            Step::Directory(relative) if relative.as_os_str().is_empty() && made.exists() => {
                Err(io::ErrorKind::AlreadyExists.into())
            }
            Step::Directory(_) => writes::create_dir_all(made, None),
            Step::File(_) => {
                let mut file = writes::create_new(made)?;
                let written = file.write_all(&self.bytes).and_then(|()| {
                    let permissions = self.permissions.clone();
                    permissions.map_or(Ok(()), |it| std::fs::set_permissions(made, it))
                });
                if written.is_err() {
                    // Not what was deleted: the next try makes it again.
                    drop(file);
                    let _ = std::fs::remove_file(made);
                }
                written
            }
            #[cfg(unix)]
            Step::Link(_, target) => writes::symlink(target, made),
            #[cfg(not(unix))]
            Step::Link(..) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}

/// What a file or a directory has; `None` when it is more than is kept.
fn read(from: &Path, most_parts: usize, most_bytes: u64) -> io::Result<Option<Vec<Part>>> {
    let Some(steps) = steps_up_to(from, most_parts)? else {
        return Ok(None);
    };
    let mut left = most_bytes;
    let mut parts = Vec::with_capacity(steps.len());
    for step in steps {
        let path: PathBuf = under(from, step.relative());
        let (mut bytes, mut permissions) = (Vec::new(), None);
        if !matches!(step, Step::Link(..)) {
            let metadata = path.metadata()?;
            permissions = Some(metadata.permissions());
            if matches!(step, Step::File(_)) {
                // A pipe or a socket has nothing to read, or never ends.
                if !metadata.is_file() || metadata.len() > left {
                    return Ok(None);
                }
                bytes = std::fs::read(&path)?;
                left = left.saturating_sub(bytes.len() as u64);
            }
        }
        parts.push(Part {
            step,
            bytes,
            permissions,
        });
    }
    Ok(Some(parts))
}

fn only_in_the_trash(name: &str) -> ApiError {
    ApiError {
        code: "editor.undo-incomplete".into(),
        place: format!("undo of the deletion of {name}"),
        message: "it was too large to keep, so only the Trash has it".into(),
        expected: "a file or a directory of up to 32 MB and 5000 files".into(),
        fix: "open the Trash in the Finder and choose Put Back".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U34: a directory is read whole, with the links as links, or not at all when it is more than is kept.
    #[test]
    fn u34_a_directory_is_kept_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a");
        std::fs::create_dir_all(from.join("empty")).unwrap();
        std::fs::write(from.join("b.ts"), "bee").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("b.ts", from.join("link.ts")).unwrap();
        let shown = |parts: Vec<Part>| -> Vec<String> {
            let parts = parts.iter().map(|part| {
                let text = String::from_utf8_lossy(&part.bytes);
                format!("{}:{text}", part.step.relative().display())
            });
            parts.collect()
        };
        let whole = read(&from, 4, 3).unwrap().expect("kept");
        assert_eq!(shown(whole), [":", "b.ts:bee", "empty:", "link.ts:"]);
        assert!(read(&from, 3, 3).unwrap().is_none(), "one too many");
        assert!(read(&from, 4, 2).unwrap().is_none(), "a byte too many");
        let file = read(&from.join("b.ts"), 1, 3).unwrap().expect("kept");
        assert_eq!(shown(file), [":bee"]);
    }
}
