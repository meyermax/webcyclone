//! What a person allowed WebCyclone to download: the names of toolchains (`rust-1.100.0-aarch64-apple-darwin`) in a
//! file of the data directory, which is in no project and not in the repository of the configuration an agent rolls
//! back. Like the list of trusted projects (`crate::trust`), the process believes the file as its first reading finds
//! it — when the process starts — and then only what gives less: a name another program puts into the file is not
//! allowed before the next start, one taken out of it is not allowed from the next look (docs/decisions/0108).

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use crate::{
    api::errors::ApiError,
    error::ErrorCode,
    lock,
    writes::{self, Failure, Kind, Patience, Place},
};

/// The file of the answers in the data directory.
pub const CONSENT_FILE: &str = "rust-toolchain-allowed.toml";

const KEY: &str = "allowed";
const HEADER: &str =
    "# The toolchains of Rust a person allowed WebCyclone to download (AG-13): their names.\n";

/// The answers of the process. A clone is the same.
#[derive(Clone, Debug)]
pub(super) struct Consent {
    /// Absent without a directory for the data of the application: then an answer lasts until the process ends.
    file: Option<PathBuf>,
    /// The names this process believes; `None` until the file is first read.
    known: Arc<Mutex<Option<Vec<String>>>>,
}

impl Consent {
    pub(super) fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            known: Arc::default(),
        }
    }

    /// Reads the file now, unless it was read.
    pub(super) fn read_now(&self) {
        drop(self.known());
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Option<Vec<String>>> {
        let mut known = lock(&self.known);
        if known.is_none() {
            *known = Some(self.read().unwrap_or_default());
        }
        known
    }

    /// Whether `name` is allowed: this process knows it and the file still has it. Without a directory for the data,
    /// what the person answered in this process.
    pub(super) fn allows(&self, name: &str) -> bool {
        let known = self.known().iter().flatten().any(|known| known == name);
        if !known {
            return false;
        }
        match &self.file {
            None => true,
            Some(_) => self
                .read()
                .is_ok_and(|names| names.iter().any(|kept| kept == name)),
        }
    }

    /// From now on `name` is allowed: in this process at once, in the file when the returned future ends. A write the
    /// system refused this process is done again (docs/decisions/0114).
    pub(super) fn add(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        drop(self.known());
        let written = self.file.clone().map(|file| {
            let reader = self.clone();
            let name = name.to_owned();
            writes::write(
                &file.clone(),
                Place::Data,
                Kind::Change,
                Patience::Again,
                None,
                move || add_to(&reader, &file, &name),
            )
        });
        {
            let mut known = self.known();
            let known = known.get_or_insert_with(Vec::new);
            if !known.iter().any(|known| known == name) {
                known.push(name.to_owned());
            }
        }
        let file = self.file.clone();
        async move {
            let (Some(written), Some(file)) = (written, file) else {
                return Ok(());
            };
            match written.await {
                Ok(added) => added,
                Err(error) => Err(unwritable(&file, &error)),
            }
        }
    }

    fn read(&self) -> Result<Vec<String>, ApiError> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(unreadable(file, &error.to_string())),
        };
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| unreadable(file, error.message()))?;
        let list = match table.get(KEY) {
            None => return Ok(Vec::new()),
            Some(toml::Value::Array(list)) => list,
            Some(_) => return Err(unreadable(file, "`allowed` is not a list")),
        };
        list.iter()
            .map(|name| match name {
                toml::Value::String(name) => Ok(name.clone()),
                _ => Err(unreadable(file, "a name is not a text")),
            })
            .collect()
    }
}

/// One try of the write: the lock, the read, the name added, the file written whole. `Ok(Err(_))` when the file cannot
/// be read: then it is not written over.
fn add_to(reader: &Consent, file: &Path, name: &str) -> io::Result<Result<(), ApiError>> {
    let held = crate::paths::lock_for_writing(&file.with_extension("lock"))?;
    let mut names = match reader.read() {
        Ok(names) => names,
        Err(unreadable) => return Ok(Err(unreadable)),
    };
    if names.iter().any(|kept| kept == name) {
        return Ok(Ok(()));
    }
    names.push(name.to_owned());
    let mut table = toml::Table::new();
    let list = names.into_iter().map(toml::Value::String).collect();
    table.insert(KEY.into(), toml::Value::Array(list));
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    let partial = file.with_extension(format!("toml.{}", std::process::id()));
    let text = format!("{HEADER}{text}");
    let written = crate::paths::write_whole(file, &partial, text.as_bytes());
    drop(held);
    written.map(Ok)
}

fn unreadable(file: &Path, reason: &str) -> ApiError {
    ErrorCode::DownloadsFailed.error(
        format!("file {}", file.display()),
        format!("what the person allowed to download cannot be read: {reason}"),
        "a list of the names of toolchains: allowed = [\"rust-1.100.0-aarch64-apple-darwin\"]",
        "correct or delete the file; then allow the download in WebCyclone again",
    )
}

/// What to do follows from why (docs/decisions/0047); a refusal of the process was tried again first (0114).
fn unwritable(file: &Path, error: &io::Error) -> ApiError {
    let fix = match Failure::found_in(error).unwrap_or(Failure::Other) {
        Failure::NoRoom => "make room on the disk".to_owned(),
        Failure::ReadOnlyDisk => {
            "the directory of the data of WebCyclone is on a disk that can only be read".to_owned()
        }
        Failure::NotPermitted => {
            "let the user write the directory of the data of WebCyclone".to_owned()
        }
        Failure::RefusedToProcess => writes::refused_fix(
            "allow the download again in a minute",
            "quit WebCyclone, start it again and allow the download again",
        ),
        Failure::Other => "check the disk".to_owned(),
    };
    ErrorCode::DownloadsFailed.error(
        format!("file {}", file.display()),
        format!("the answer of the person cannot be remembered: {error}"),
        "a directory of the application that can be written",
        format!("{fix}; the download goes on, and the question comes again after WebCyclone starts again"),
    )
}
