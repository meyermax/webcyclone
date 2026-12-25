//! Several files of the project made at once with their texts (U32, docs/decisions/0193): every one of them or none, and
//! nothing is written over.

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::{
    Calls, ProjectPaths,
    api::{
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
    },
    writes,
};

use super::{exists, first_made, inside, is_inside, stays_inside, told, unwritable};

/// Makes the files (their paths and what is in them) with the directories above them. What was made before one that failed is
/// taken away again; the directories stay.
pub(crate) async fn make_files(
    paths: &Arc<ProjectPaths>,
    calls: &Calls,
    command: &str,
    files: Vec<(String, Vec<u8>)>,
) -> Result<Vec<String>, ApiError> {
    let mut places: Vec<(String, PathBuf, Vec<u8>)> = Vec::new();
    for (path, text) in files {
        let name = inside(paths, command, &path)?;
        let file = paths.resolve(&name)?;
        stays_inside(paths, command, &name, &file)?;
        let is_twice = places.iter().any(|(other, ..)| *other == name);
        if is_twice || file.symlink_metadata().is_ok() {
            return Err(exists(command, &name, &file));
        }
        places.push((name, file, text));
    }
    let Some((name, file, _)) = places.first().cloned() else {
        return Ok(Vec::new());
    };
    let came: Vec<FileChange> = places
        .iter()
        .map(|(name, ..)| FileChange {
            path: first_made(paths, name),
            kind: ChangeKind::Created,
        })
        .collect();
    let names = places.iter().map(|(name, ..)| name.clone()).collect();
    let guard = paths.clone();
    let written = writes::write(
        &file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            let mut made: Vec<&Path> = Vec::new();
            for (_, file, text) in &places {
                if let Err(error) = is_inside(&guard, file).and_then(|()| make_one(file, text)) {
                    for file in made {
                        let _ = fs::remove_file(file);
                    }
                    return told(file, Err(error));
                }
                made.push(file);
            }
            told(&places[0].1, Ok(()))
        },
    );
    written.await.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => exists(command, &name, &file),
        _ => unwritable(command, &name, &file, &error),
    })?;
    // Without waiting for the watch of the disk, which a project may not have.
    calls.project_event(ProjectEvent::FilesChanged(came));
    Ok(names)
}

fn make_one(file: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        writes::create_dir_all(parent, None)?;
    }
    let mut made = writes::create_new(file)?;
    let written = made.write_all(text);
    if written.is_err() {
        let _ = fs::remove_file(file);
    }
    written
}
