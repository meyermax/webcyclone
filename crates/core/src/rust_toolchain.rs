//! The toolchain of Rust that the ports of plugins are built with (AG-13, docs/decisions/0127).
//!
//! It is not a part of the application: three archives of the channel of the version of `rust-toolchain.toml` —
//! `rustc`, `cargo` and the standard library for `wasm32-wasip2` — are downloaded by the service `downloads` once a
//! person allowed it, with the sha512 the application carries (`toolchain.toml`), and laid out by the `manifest.in` of
//! each into `<data>/toolchains/rust-<version>-<host>/`, which gets its name when it is complete: there is no half
//! installed toolchain. No `rustup`, nothing of `~/.cargo` or `~/.rustup` of the person.
//!
//! The person is asked before the first download: what is downloaded, how much, where it lies. Only the person
//! answers, with a button in the window (AG-5): the control API has no method and no input for it, and the command
//! that shows the question is one only a person runs. The answer "yes" is remembered for that version in the data
//! directory, so a download that broke off is repeated without a question; another version asks again. The old
//! version is removed when the new one is installed. A download that broke off starts from the beginning.
//!
//! Everything here that waits for the network or the disk runs on threads of its own or tasks of the runtime, never
//! on the thread that draws (AR-4).

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    api::{
        downloads::{Download, DownloadContent},
        errors::ApiError,
    },
    downloads::{Fetch, NetworkDownloads},
    error::ErrorCode,
    lock,
    operations::Operations,
    registry::Registry,
    runtime::Runtime,
    updates::{Subscribers, Updates},
};

mod consent;
mod install;
#[cfg(test)]
mod tests;

pub use consent::CONSENT_FILE;

/// The toolchain of this build.
const PINNED: &str = include_str!("rust_toolchain/toolchain.toml");

/// The directory of the toolchains in the data directory.
pub const TOOLCHAINS: &str = "toolchains";

/// One archive of a toolchain, as the channel of its version has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    /// `rustc`, `cargo`, `rust-std`.
    pub package: String,
    /// The machine it is for: the host, or `wasm32-wasip2` for the standard library of the modules.
    pub target: String,
    pub url: String,
    /// In hex, as the manifest of the channel gives it.
    pub sha256: String,
    /// In base64, as the service `downloads` compares it: what the application believes.
    pub sha512: String,
    /// What is downloaded.
    pub bytes: u64,
    /// What its files take on the disk when they are laid out.
    pub installed_bytes: u64,
}

/// A toolchain: its version, the machine it runs on and its archives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    pub version: String,
    pub host: String,
    pub archives: Vec<Archive>,
}

impl Pinned {
    /// The toolchain of this build: `toolchain.toml`, which a test compares with `rust-toolchain.toml` and the
    /// manifest of the channel.
    pub fn of_this_build() -> &'static Pinned {
        static PARSED: OnceLock<Pinned> = OnceLock::new();
        PARSED.get_or_init(|| match Pinned::parse(PINNED) {
            Ok(pinned) => pinned,
            // A test reads the same file: a build whose data is broken never gets far.
            Err(error) => panic!("toolchain.toml of the build: {error}"),
        })
    }

    /// Reads the data of a toolchain in the form of `toolchain.toml`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| error.to_string())?;
        let text_of = |table: &toml::Table, key: &str| match table.get(key) {
            Some(toml::Value::String(value)) if !value.is_empty() => Ok(value.clone()),
            _ => Err(format!("`{key}` is not a text")),
        };
        let number = |table: &toml::Table, key: &str| match table.get(key) {
            Some(toml::Value::Integer(value)) if *value > 0 => Ok(*value as u64),
            _ => Err(format!("`{key}` is not a number")),
        };
        let archives = match table.get("archive") {
            Some(toml::Value::Array(archives)) => archives,
            _ => return Err("`archive` is not a list".into()),
        };
        let archives = archives
            .iter()
            .map(|archive| {
                let toml::Value::Table(archive) = archive else {
                    return Err("an archive is not a table".to_owned());
                };
                Ok(Archive {
                    package: text_of(archive, "package")?,
                    target: text_of(archive, "target")?,
                    url: text_of(archive, "url")?,
                    sha256: text_of(archive, "sha256")?,
                    sha512: text_of(archive, "sha512")?,
                    bytes: number(archive, "bytes")?,
                    installed_bytes: number(archive, "installed-bytes")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if archives.is_empty() {
            return Err("there is no archive".into());
        }
        Ok(Self {
            version: text_of(&table, "version")?,
            host: text_of(&table, "host")?,
            archives,
        })
    }

    /// The name of its directory and of the answer of a person: `rust-1.100.0-aarch64-apple-darwin`.
    pub fn name(&self) -> String {
        format!("rust-{}-{}", self.version, self.host)
    }

    /// What is downloaded, all archives together.
    pub fn download_bytes(&self) -> u64 {
        self.archives.iter().map(|archive| archive.bytes).sum()
    }

    /// What it takes on the disk when it is installed.
    pub fn installed_bytes(&self) -> u64 {
        self.archives
            .iter()
            .map(|archive| archive.installed_bytes)
            .sum()
    }

    /// The download of an archive by the service `downloads`.
    fn download(archive: &Archive) -> Download {
        Download {
            id: format!("rust-{}-{}", archive.package, archive.target),
            url: archive.url.clone(),
            sha512: archive.sha512.clone(),
            content: DownloadContent::TarGz,
        }
    }

    /// The name of the file of an archive: the last part of its address.
    fn file_of(archive: &Archive) -> &str {
        archive.url.rsplit('/').next().unwrap_or_default()
    }
}

/// Whether the toolchain is on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolchainState {
    /// Installed: its root, where `bin/cargo` is.
    Installed(PathBuf),
    /// Not installed and not being downloaded.
    Missing,
    /// Being downloaded and laid out now.
    Downloading,
}

/// What the question to the person says: what is downloaded, how much, where it lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// `1.100.0`.
    pub version: String,
    /// The files that are downloaded, by name.
    pub files: Vec<String>,
    /// The server they come from: `static.rust-lang.org`.
    pub server: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    /// The directory it is installed into; `None` without a directory for the data of the application.
    pub place: Option<PathBuf>,
    /// The room there is on that disk; `None`: the system did not say.
    pub free_bytes: Option<u64>,
}

impl Question {
    /// Whether what is downloaded and what it is unpacked into have room together: the archives go when it is installed.
    pub fn has_room(&self) -> bool {
        let needed = self.download_bytes + self.installed_bytes;
        self.free_bytes.is_none_or(|free| free >= needed)
    }
}

/// The room for the user on the disk of `place`, or of the nearest directory above it that is there.
fn free_bytes(place: &Path) -> Option<u64> {
    let there = place.ancestors().find(|above| above.is_dir())?;
    let disk = rustix::fs::statvfs(there).ok()?;
    disk.f_bavail.checked_mul(disk.f_frsize)
}

/// The toolchain of the process: one for every project, a clone is the same.
#[derive(Clone)]
pub struct RustToolchain {
    inner: Arc<Inner>,
}

struct Inner {
    pinned: Pinned,
    /// `<data>/toolchains`; `None` without a directory for the data of the application: then nothing is installed.
    toolchains: Option<PathBuf>,
    consent: consent::Consent,
    downloads: NetworkDownloads,
    operations: Option<Operations>,
    runtime: Arc<dyn Runtime>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The install that runs: what stops it.
    installing: Option<Arc<AtomicBool>>,
    /// Why the last install did not end with a toolchain, until the next one begins.
    failed: Option<ApiError>,
    /// Something needed the toolchain while it was missing and not allowed: the window asks the person, until they
    /// answer.
    asking: bool,
    /// The application quits: no install begins.
    quitting: bool,
    /// The root, once a look at the disk or an install found it: what the thread that draws may ask.
    known: Option<PathBuf>,
    subscribers: Subscribers<()>,
}

impl RustToolchain {
    /// The toolchain of this build in `data_dir` (`Paths::data_dir`), downloaded with `fetch` into
    /// `<data_dir>/downloads`; the install is an operation of the process in `operations`.
    pub fn new(
        data_dir: Option<&Path>,
        fetch: Arc<dyn Fetch>,
        operations: Option<Operations>,
        runtime: Arc<dyn Runtime>,
    ) -> Self {
        Self::with_pinned(
            Pinned::of_this_build().clone(),
            data_dir,
            fetch,
            operations,
            runtime,
        )
    }

    /// Another toolchain: the tests, with archives of their own.
    pub fn with_pinned(
        pinned: Pinned,
        data_dir: Option<&Path>,
        fetch: Arc<dyn Fetch>,
        operations: Option<Operations>,
        runtime: Arc<dyn Runtime>,
    ) -> Self {
        let downloads = data_dir.map(|data| data.join("downloads"));
        Self {
            inner: Arc::new(Inner {
                pinned,
                toolchains: data_dir.map(|data| data.join(TOOLCHAINS)),
                consent: consent::Consent::new(data_dir.map(|data| data.join(CONSENT_FILE))),
                // The archives are no contribution of a plugin: the registry stays empty.
                downloads: NetworkDownloads::new(Registry::new(), downloads, fetch),
                operations,
                runtime,
                state: Mutex::default(),
            }),
        }
    }

    pub fn pinned(&self) -> &Pinned {
        &self.inner.pinned
    }

    /// Where the toolchain is installed, whether it is there or not.
    pub fn root(&self) -> Option<PathBuf> {
        let toolchains = self.inner.toolchains.as_ref()?;
        Some(toolchains.join(self.inner.pinned.name()))
    }

    /// Whether it is installed, missing or being downloaded. One look at the disk: not on the thread that draws.
    pub fn state(&self) -> ToolchainState {
        if lock(&self.inner.state).installing.is_some() {
            return ToolchainState::Downloading;
        }
        match self.root() {
            Some(root) if install::is_complete(&root) => {
                lock(&self.inner.state).known = Some(root.clone());
                ToolchainState::Installed(root)
            }
            _ => {
                lock(&self.inner.state).known = None;
                ToolchainState::Missing
            }
        }
    }

    /// The state as this process last saw it, without a look at the disk: for the thread that draws. Installed only
    /// once [`state`](Self::state) or an install found it.
    pub fn known_state(&self) -> ToolchainState {
        let state = lock(&self.inner.state);
        match (&state.installing, &state.known) {
            (Some(_), _) => ToolchainState::Downloading,
            (None, Some(root)) => ToolchainState::Installed(root.clone()),
            (None, None) => ToolchainState::Missing,
        }
    }

    /// Why the last install failed, until the next one begins.
    pub fn failed(&self) -> Option<ApiError> {
        lock(&self.inner.state).failed.clone()
    }

    /// What the question to the person says. Asks the disk for the room: not on the thread that draws.
    pub fn question(&self) -> Question {
        let pinned = &self.inner.pinned;
        let server = pinned.archives.first().map(|archive| archive.url.as_str());
        let server = server
            .and_then(|url| url.strip_prefix("https://"))
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        Question {
            version: pinned.version.clone(),
            files: pinned
                .archives
                .iter()
                .map(|archive| Pinned::file_of(archive).to_owned())
                .collect(),
            server: server.to_owned(),
            download_bytes: pinned.download_bytes(),
            installed_bytes: pinned.installed_bytes(),
            free_bytes: self.root().as_deref().and_then(free_bytes),
            place: self.root(),
        }
    }

    /// Reads the answers of the person now: the process believes the file as it is when it starts and then only what
    /// gives less (docs/decisions/0108). The product calls it when the process starts, off the main thread.
    pub fn read_now(&self) {
        self.inner.consent.read_now();
    }

    /// Whether the person allowed the download of this version: in this process, or before it started, and the file
    /// still says so. Reads the disk.
    pub fn is_allowed(&self) -> bool {
        self.inner.consent.allows(&self.inner.pinned.name())
    }

    /// What a build calls first: the root of the toolchain when it is installed. Otherwise `port.toolchain-missing`,
    /// and the person is asked in the window — or, when they allowed this version already, the download begins again
    /// without a question. Reads the disk: not on the thread that draws.
    pub fn require(&self) -> Result<PathBuf, ApiError> {
        let missing = |why: &str, fix: &str| {
            ErrorCode::PortToolchainMissing.error(
                format!("the compiler of Rust {}", self.inner.pinned.version),
                why,
                "the compiler of Rust installed by WebCyclone",
                fix,
            )
        };
        match self.state() {
            ToolchainState::Installed(root) => return Ok(root),
            ToolchainState::Downloading => {
                return Err(missing(
                    "it is being downloaded now",
                    "repeat when it is installed; the person sees how far the download is in WebCyclone",
                ));
            }
            ToolchainState::Missing => {}
        }
        if self.root().is_none() {
            return Err(missing(
                "the application has no directory for its data",
                "start WebCyclone with a home directory",
            ));
        }
        if self.is_allowed() {
            self.install();
            return Err(missing(
                "it was allowed and is being downloaded again",
                "repeat when it is installed",
            ));
        }
        self.ask();
        Err(missing(
            "it is not installed, and only a person allows WebCyclone to download it",
            "ask the person to allow the download of the compiler of Rust in the window of WebCyclone, then repeat",
        ))
    }

    /// Something needs the toolchain and the person has not allowed it: the window shows the question's notification.
    fn ask(&self) {
        let mut state = lock(&self.inner.state);
        if !state.asking {
            state.asking = true;
            state.subscribers.notify([()]);
        }
    }

    /// Whether the window should ask the person now.
    pub fn is_asking(&self) -> bool {
        lock(&self.inner.state).asking
    }

    /// The person answered "Download" in the window: remembered for this version, in this process at once and in
    /// the data directory when the returned future ends, and the download begins. Only the window of the application
    /// calls it (AG-5). The error says why the answer was not written; the download goes on anyway. The first try of
    /// the write is done here and waits for the disk: not on the thread that draws (AR-4).
    pub fn allowed_by_person(&self) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        let written = self.inner.consent.add(&self.inner.pinned.name());
        {
            let mut state = lock(&self.inner.state);
            state.asking = false;
            state.subscribers.notify([()]);
        }
        self.install();
        written
    }

    /// The person answered "Don't Download": nothing is downloaded, the window stops asking until something needs the
    /// toolchain again.
    pub fn declined_by_person(&self) {
        let mut state = lock(&self.inner.state);
        if state.asking {
            state.asking = false;
            state.subscribers.notify([()]);
        }
    }

    /// Begins the install of an allowed toolchain unless it runs, is there or the application quits. Returns whether
    /// an install runs now.
    pub fn install(&self) -> bool {
        let cancelled = {
            let mut state = lock(&self.inner.state);
            if state.installing.is_some() {
                return true;
            }
            if state.quitting {
                return false;
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            state.installing = Some(cancelled.clone());
            state.failed = None;
            state.subscribers.notify([()]);
            cancelled
        };
        let this = self.clone();
        self.inner.runtime.spawn(Box::pin(async move {
            let ended = install::install(&this.inner, cancelled).await;
            let mut state = lock(&this.inner.state);
            state.installing = None;
            state.known = ended.as_ref().ok().cloned();
            state.failed = ended.err();
            state.subscribers.notify([()]);
        }));
        true
    }

    /// Stops the install that runs: what a person does with the button of its operation, what the end of the
    /// application does.
    pub fn stop(&self) {
        if let Some(cancelled) = &lock(&self.inner.state).installing {
            cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// The application quits: the install that runs stops, none begins.
    pub fn quit(&self) {
        lock(&self.inner.state).quitting = true;
        self.stop();
    }

    /// Whenever the state, the question or the end of an install changes.
    pub fn subscribe(&self) -> Updates<()> {
        lock(&self.inner.state).subscribers.add()
    }

    /// Waits until no install runs: the root of the toolchain, or why it is not there.
    pub async fn installed(&self) -> Result<PathBuf, ApiError> {
        let mut updates = self.subscribe();
        loop {
            {
                let state = lock(&self.inner.state);
                if state.installing.is_none() {
                    if let Some(failed) = &state.failed {
                        return Err(failed.clone());
                    }
                    drop(state);
                    return match self.state() {
                        ToolchainState::Installed(root) => Ok(root),
                        _ => Err(ErrorCode::PortToolchainMissing.error(
                            format!("the compiler of Rust {}", self.inner.pinned.version),
                            "it is not installed",
                            "the compiler of Rust installed by WebCyclone",
                            "ask the person to allow its download",
                        )),
                    };
                }
            }
            if updates.next().await.is_none() {
                return Err(ErrorCode::DownloadsFailed.error(
                    "the compiler of Rust",
                    "the install stopped without a result",
                    "an install that ends",
                    "repeat",
                ));
            }
        }
    }
}
