//! The scratch files on the disk (U47, docs/decisions/0193): one directory among the data of the program, so every project
//! has the same ones, and only the person can read it. A file is there from the moment it is asked for: `scratch.ts`,
//! `scratch_1.ts`…

use std::{
    fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    time::SystemTime,
};

use webcyclone_core::{Paths, api::errors::ApiError, error::ErrorCode, writes};

/// Among the data of the program.
const DIRECTORY: &str = "scratches";
/// How much of a file is read for what the list says about it.
const HEAD: u64 = 2048;
/// The longest beginning the list shows, in characters.
const BEGINS: usize = 80;

/// The directory of the scratch files.
#[derive(Clone, Debug)]
pub struct Directory(PathBuf);

/// A scratch file as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scratch {
    pub name: String,
    pub file: PathBuf,
    /// Its first line that says something.
    pub begins: Option<String>,
}

impl Directory {
    pub fn of(paths: &Paths) -> Self {
        Self(paths.data_dir().join(DIRECTORY))
    }

    /// The path of a scratch file with this name.
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Whether a path is the one of a scratch file: right in the directory, there or not.
    pub fn has(&self, file: &Path) -> bool {
        file.parent() == Some(&self.0) && file.file_name().is_some()
    }

    /// Every scratch file, the one that changed last first. Reads the disk.
    pub fn all(&self) -> Vec<Scratch> {
        let Ok(entries) = fs::read_dir(&self.0) else {
            return Vec::new(); // nobody made one yet
        };
        let mut found: Vec<(SystemTime, Scratch)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() || name.starts_with('.') {
                continue;
            }
            let file = entry.path();
            let changed = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let begins = begins(&file);
            found.push((changed, Scratch { name, file, begins }));
        }
        found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.name.cmp(&y.name)));
        found.into_iter().map(|(_, scratch)| scratch).collect()
    }

    /// Makes the next scratch file with a text in it; nothing is written over.
    pub async fn make(
        &self,
        command: &str,
        extension: &str,
        text: String,
    ) -> Result<PathBuf, ApiError> {
        let (directory, extension) = (self.clone(), extension.to_owned());
        let first = self.file(&name_of(0, &extension));
        let made = writes::write(
            &first.clone(),
            writes::Place::Data,
            writes::Kind::Change,
            writes::Patience::Again,
            None,
            move || told(&first, directory.make_next(&extension, &text)),
        );
        made.await
            .map_err(|error| unwritable(command, &self.0, &error))
    }

    fn make_next(&self, extension: &str, text: &str) -> io::Result<PathBuf> {
        writes::create_dir_all(&self.0, Some(0o700))?;
        let mut number = 0;
        loop {
            let file = self.file(&name_of(number, extension));
            match writes::create_new(&file) {
                Ok(mut made) => {
                    if let Err(error) = made.write_all(text.as_bytes()) {
                        // Half of a text is no scratch file.
                        let _ = fs::remove_file(&file);
                        return Err(error);
                    }
                    return Ok(file);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// A scratch file goes to another path where nothing is, in the directory or in a project. `false`: something is
    /// there by now.
    pub async fn rename(&self, command: &str, from: &Path, to: &Path) -> Result<bool, ApiError> {
        let (source, target) = (from.to_owned(), to.to_owned());
        let place = match self.has(to) {
            true => writes::Place::Data,
            false => writes::Place::Project,
        };
        let moved = writes::write(
            to,
            place,
            writes::Kind::Change,
            writes::Patience::Again,
            None,
            move || {
                let moved = match writes::rename_no_replace(&source, &target) {
                    // The project is on another disk than the data of the program.
                    Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                        carry(&source, &target)
                    }
                    moved => moved,
                };
                match moved {
                    Ok(()) => {
                        writes::wrote(place);
                        Ok(())
                    }
                    Err(error) => Err(writes::failed_to_write(place, &target, error)),
                }
            },
        );
        match moved.await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(unwritable(command, to, &error)),
        }
    }
}

/// `scratch.ts`, `scratch_1.ts`…
fn name_of(number: u32, extension: &str) -> String {
    match number {
        0 => format!("scratch.{extension}"),
        number => format!("scratch_{number}.{extension}"),
    }
}

/// The first line of a file that is not empty; `None`: there is none, or it is no text.
fn begins(file: &Path) -> Option<String> {
    let mut head = Vec::new();
    let opened = fs::File::open(file).ok()?;
    opened.take(HEAD).read_to_end(&mut head).ok()?;
    if head.contains(&0) {
        return None;
    }
    let head = String::from_utf8_lossy(&head);
    let line = head.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(BEGINS).collect())
}

/// Copies a file where nothing is and takes the first one away.
fn carry(from: &Path, to: &Path) -> io::Result<()> {
    let text = fs::read(from)?;
    let mut made = writes::create_new(to)?;
    if let Err(error) = made.write_all(&text).and_then(|()| made.sync_all()) {
        let _ = fs::remove_file(to);
        return Err(error);
    }
    fs::remove_file(from)
}

/// Tells the layer of the writes how a try ended (docs/decisions/0047, 0114).
fn told<T>(file: &Path, tried: io::Result<T>) -> io::Result<T> {
    match tried {
        Ok(value) => {
            writes::wrote(writes::Place::Data);
            Ok(value)
        }
        Err(error) => Err(writes::failed_to_write(writes::Place::Data, file, error)),
    }
}

fn unwritable(command: &str, file: &Path, error: &io::Error) -> ApiError {
    let failure =
        writes::Failure::found_in(error).unwrap_or_else(|| writes::Failure::of(error, file));
    ErrorCode::DocumentsUnwritable.error(
        format!("command {command}, path {}", file.display()),
        format!("the scratch file cannot be written: {error}"),
        "a directory the user may write to",
        failure.fix(),
    )
}
