//! The files of the project (`src/scan.ts`): walked with `project.read-directory`, read with `documents.read`. Both
//! need the permission to read the files of the project (PL-14), which plugin.toml asks for; without it they end with
//! `permissions.not-granted`.

use webcyclone_plugin_sdk::api::{
    documents,
    errors::ApiError,
    project::{self, EntryKind},
};

/// Folders of tools and packages rather than of the code of the user; and every name that starts with a dot.
const SKIPPED: [&str; 6] = ["node_modules", "dist", "build", "out", "coverage", "target"];
/// Languages of data, not of code: no marks are looked for there.
const NOT_CODE: [&str; 2] = ["plaintext", "json"];
/// At most this many files in one look at the project.
pub const MOST_FILES: usize = 2000;

/// What a look at the files found.
#[derive(Default)]
pub struct Found {
    /// The texts of the files of code, by path, in the order they were first read (a `Map` of JavaScript): the open
    /// ones with the edits that are not saved.
    pub texts: Vec<(String, String)>,
    /// The first error of a service and what it was about; the other files were read.
    pub problem: Option<(String, ApiError)>,
    /// There were more files than `MOST_FILES`: only that many were read.
    pub partial: bool,
}

impl Found {
    fn set(&mut self, path: &str, text: String) {
        match self.texts.iter_mut().find(|(kept, _)| kept == path) {
            Some((_, kept)) => *kept = text,
            None => self.texts.push((path.to_owned(), text)),
        }
    }
}

/// Whether marks are looked for in the file: by its language, which the core tells by the name.
pub fn is_code(path: &str) -> bool {
    !NOT_CODE.contains(&documents::language_of(path).as_str())
}

/// Reads the files of code of the whole project.
pub async fn look_at_project() -> Found {
    let mut found = Found::default();
    let mut files: Vec<String> = Vec::new();
    let mut folders = vec![String::new()];
    let mut folder = folders.pop();
    while let Some(current) = folder.take().filter(|_| !found.partial) {
        match project::read_directory(current.clone()).await {
            Err(error) => remember(&mut found, &current, error),
            Ok(entries) => {
                for entry in entries {
                    // A link is skipped: it may lead to a folder that is read already, or outside of the project.
                    if entry.name.starts_with('.') || entry.symbolic_link {
                        continue;
                    }
                    let path = if current.is_empty() {
                        entry.name.clone()
                    } else {
                        format!("{current}/{}", entry.name)
                    };
                    if entry.kind == EntryKind::Directory && !SKIPPED.contains(&entry.name.as_str())
                    {
                        folders.push(path);
                    } else if entry.kind == EntryKind::File && is_code(&path) {
                        files.push(path);
                    }
                }
                found.partial = files.len() > MOST_FILES;
            }
        }
        folder = folders.pop();
    }
    for path in files.iter().take(MOST_FILES) {
        read_into(&mut found, path).await;
    }
    found
}

/// Reads these files again; a file that is not there any more is not in `texts`.
pub async fn look_at_files(paths: &[String]) -> Found {
    let mut found = Found::default();
    for path in paths {
        if is_code(path) {
            read_into(&mut found, path).await;
        }
    }
    found
}

async fn read_into(found: &mut Found, path: &str) {
    match documents::read(path.to_owned()).await {
        Ok(text) => found.set(path, text),
        Err(error) => {
            // Gone since it was listed, not text, too big for the editor: nothing to show. Anything else is told.
            let quiet = [
                "documents.not-found",
                "documents.not-text",
                "documents.too-big",
            ];
            if !quiet.contains(&error.code.as_str()) {
                remember(found, path, error);
            }
        }
    }
}

fn remember(found: &mut Found, path: &str, error: ApiError) {
    if found.problem.is_none() {
        found.problem = Some((path.to_owned(), error));
    }
}
