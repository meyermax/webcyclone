//! Files that the application gets from a pinned place: the service `downloads` of the host (SEC-3).
//!
//! The address and the sha512 are data of the contribution. A file is downloaded into a directory of its
//! own next to the others, its checksum is compared, and only then it is unpacked; the directory gets
//! its name when everything is in it, so a directory that is there is complete. Each download runs on a
//! thread of its own: nobody who calls the service waits for the network or the disk (AR-4). How the
//! file gets here is [`Fetch`]; the application uses [`Curl`]. Why: `docs/decisions/0025`.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use async_channel::Receiver;
use sha2::{Digest, Sha512};

use crate::{
    api::{
        BoxFuture,
        downloads::{Download, DownloadContent, Downloads},
        errors::ApiError,
    },
    error::ErrorCode,
    lock,
    operations::{CoreText, OperationText},
    registry::Registry,
    system_programs::find_system_program,
};

mod archive;
#[cfg(test)]
mod tests;

/// The biggest file that is downloaded.
const MAX_FILE: u64 = 1024 * 1024 * 1024;

/// How a file gets from its address to the disk.
pub trait Fetch: Send + Sync + 'static {
    /// Writes what is at `url` into `file`. Blocks: it runs on a thread of its own. When `cancelled`
    /// says so, it stops soon, with an error.
    fn fetch(&self, url: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String>;

    /// Why nothing can be fetched at all, said at once, without a thread: such as in the tests of the
    /// application, which do not use the network.
    fn refuses(&self, _url: &str) -> Option<String> {
        None
    }
}

/// What the application downloads with. A clone is the same service.
#[derive(Clone)]
pub struct NetworkDownloads {
    inner: Arc<Inner>,
}

struct Inner {
    registry: Registry,
    /// Absent when the user has no directory for the application.
    directory: Option<PathBuf>,
    fetcher: Arc<dyn Fetch>,
    /// The downloads that run now, by the name of their directory: one at a time for each.
    running: Mutex<BTreeMap<String, Receiver<()>>>,
}

impl NetworkDownloads {
    /// Downloads into `directory` (`Paths::downloads`).
    pub fn new(registry: Registry, directory: Option<PathBuf>, fetcher: Arc<dyn Fetch>) -> Self {
        Self {
            inner: Arc::new(Inner {
                registry,
                directory,
                fetcher,
                running: Mutex::default(),
            }),
        }
    }
}

impl Inner {
    fn contribution(&self, id: &str) -> Result<Download, ApiError> {
        let entry = self.registry.find::<Download>(id).ok_or_else(|| {
            ErrorCode::DownloadsUnknown.error(
                format!("download {id}"),
                "there is no such download",
                "the id of a registered download",
                "correct the id or enable the plugin that has the download",
            )
        })?;
        Ok(entry.value.clone())
    }

    /// The directory for everything of the downloads and the name of the one of this download.
    fn place(&self, id: &str, download: &Download) -> Result<(PathBuf, String), ApiError> {
        let directory = self.directory.clone().ok_or_else(|| {
            failed(
                id,
                download,
                "the application has no directory for its data".into(),
            )
        })?;
        let digest = from_base64(&download.sha512).unwrap_or_default();
        let hex: String = digest
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let name = file_name(&download.url);
        Ok((directory, format!("{name}-{hex}")))
    }
}

impl Inner {
    /// Waits until no other call of this service downloads the file `name`, and marks it as downloaded by this one
    /// until the mark is dropped.
    async fn turn(self: &Arc<Self>, name: &str) -> Running {
        loop {
            let other = {
                let mut running = lock(&self.running);
                match running.get(name) {
                    Some(other) => other.clone(),
                    None => {
                        let (done, waited) = async_channel::bounded(1);
                        running.insert(name.to_owned(), waited);
                        return Running {
                            inner: self.clone(),
                            name: name.to_owned(),
                            _done: done,
                        };
                    }
                }
            };
            let _ = other.recv().await;
        }
    }
}

impl NetworkDownloads {
    /// Downloads a file the core needs for itself, not a contribution of a plugin: the archives of the toolchain of
    /// Rust that ports of plugins are built with (AG-13, docs/decisions/0127). The same job as for a contribution —
    /// a directory of its own, the sha512 compared, unpacked, named when complete — on a thread of its own, without
    /// an operation of its own: the caller shows one and stops the download with `cancelled`. `download.id` names
    /// the file in the errors. Returns the directory with what was downloaded.
    pub async fn fetch_pinned(
        &self,
        download: Download,
        cancelled: Arc<AtomicBool>,
    ) -> Result<PathBuf, ApiError> {
        let (directory, name) = self.inner.place(&download.id, &download)?;
        if directory.join(&name).is_dir() {
            return Ok(directory.join(name));
        }
        if let Some(reason) = self.inner.fetcher.refuses(&download.url) {
            return Err(failed(&download.id, &download, reason));
        }
        let _running = self.inner.turn(&name).await;
        let job = Job {
            id: download.id.clone(),
            download,
            directory,
            name,
            fetcher: self.inner.fetcher.clone(),
            cancelled,
        };
        on_thread("download", move || job.run()).await?
    }

    /// Where [`fetch_pinned`](Self::fetch_pinned) puts `download` when it is complete, whether it is there or not.
    pub fn pinned_place(&self, download: &Download) -> Result<PathBuf, ApiError> {
        let (directory, name) = self.inner.place(&download.id, download)?;
        Ok(directory.join(name))
    }
}

/// The service of the host.
impl Downloads for NetworkDownloads {
    fn fetch(&self, download: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let contribution = self.inner.contribution(&download)?;
            let (directory, name) = self.inner.place(&download, &contribution)?;
            if directory.join(&name).is_dir() {
                return Ok(directory.join(name).to_string_lossy().into_owned());
            }
            if let Some(reason) = self.inner.fetcher.refuses(&contribution.url) {
                return Err(failed(&download, &contribution, reason));
            }
            let _running = self.inner.turn(&name).await;
            let job = Job {
                id: download.clone(),
                download: contribution,
                directory,
                name,
                fetcher: self.inner.fetcher.clone(),
                cancelled: Arc::default(),
            };
            let cancelled = CancelOnDrop(job.cancelled.clone());
            // An operation of the project, under the name of the file; a person may stop it as a dropped call does
            // (UI-10). Its size is not known before it is there: the bar only shows that it goes on.
            let operation = self.inner.registry.operations().map(|operations| {
                let file = job.download.url.rsplit('/').next().unwrap_or_default();
                let operation = operations.begin(OperationText::Core(CoreText::Downloading {
                    download: file.to_owned(),
                }));
                let stopping = job.cancelled.clone();
                operation.set_stop(Some(Arc::new(move || {
                    stopping.store(true, Ordering::SeqCst)
                })));
                operation
            });
            let result = on_thread("download", move || job.run()).await;
            drop(cancelled);
            let result = result.and_then(|result| result);
            if result.is_err()
                && let Some(operation) = operation
            {
                operation.fail();
            }
            result.map(|path| path.to_string_lossy().into_owned())
        })
    }

    fn find(&self, download: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async move {
            let contribution = self.inner.contribution(&download)?;
            let (directory, name) = self.inner.place(&download, &contribution)?;
            // One look at the directory of the application, like the start of every download.
            let complete = directory.join(name);
            let found = complete.is_dir().then_some(complete);
            Ok(found.map(|path| path.to_string_lossy().into_owned()))
        })
    }
}

/// The mark of a download that runs; dropped, it lets the next one go.
struct Running {
    inner: Arc<Inner>,
    name: String,
    _done: async_channel::Sender<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        lock(&self.inner.running).remove(&self.name);
    }
}

struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// What a thread of its own does, without waiting for it in a thread of the runtime.
pub(crate) async fn on_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let (result, receiver) = async_channel::bounded(1);
    let spawned = thread::Builder::new().name(name.into()).spawn(move || {
        let _ = result.try_send(work());
    });
    if let Err(error) = spawned {
        return Err(ErrorCode::DownloadsFailed.error(
            "downloads",
            format!("no thread for the download: {error}"),
            "a system that starts threads",
            "close other programs and repeat",
        ));
    }
    receiver.recv().await.map_err(|_| {
        ErrorCode::DownloadsFailed.error(
            "downloads",
            "the download stopped without a result",
            "a download that ends",
            "repeat the download",
        )
    })
}

/// One download on its thread.
struct Job {
    id: String,
    download: Download,
    directory: PathBuf,
    name: String,
    fetcher: Arc<dyn Fetch>,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    fn run(self) -> Result<PathBuf, ApiError> {
        let complete = self.directory.join(&self.name);
        if complete.is_dir() {
            return Ok(complete);
        }
        let disk = |error: io::Error| self.failed(format!("the disk: {error}"));
        fs::create_dir_all(&self.directory).map_err(disk)?;
        // One download at a time, also between processes: another one of the same file waits and takes what the
        // first one made. Without it a second process removed the partial download of the first one as a
        // leftover, and its `curl` failed writing (the tests of the language server in a new `target`).
        let _locked = self.lock().map_err(disk)?;
        if complete.is_dir() {
            return Ok(complete);
        }
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(self.failed("the download was cancelled".into()));
        }
        self.remove_leftovers();
        let partial = self
            .directory
            .join(format!(".partial-{}-{}", self.name, unique()));
        fs::create_dir(&partial).map_err(disk)?;
        let _partial = RemoveOnDrop(partial.clone());

        let file = partial.join("download");
        let cancelled = || self.cancelled.load(Ordering::SeqCst);
        let fetched = self.fetcher.fetch(&self.download.url, &file, &cancelled);
        fetched.map_err(|reason| self.failed(reason))?;
        if cancelled() {
            return Err(self.failed("the download was cancelled".into()));
        }
        let sha512 = sha512_base64(&file).map_err(disk)?;
        if sha512 != self.download.sha512 {
            return Err(ErrorCode::DownloadsChecksum.error(
                self.place(),
                format!("the sha512 of the file is {sha512}"),
                format!("the sha512 {}", self.download.sha512),
                "do not use the file: it is not the one the plugin was made for",
            ));
        }
        let content = partial.join("content");
        fs::create_dir(&content).map_err(disk)?;
        match self.download.content {
            DownloadContent::File => {
                let named = content.join(file_name(&self.download.url));
                fs::rename(&file, named).map_err(disk)?;
            }
            DownloadContent::TarGz => {
                archive::unpack(&file, &content, &cancelled).map_err(|reason| {
                    self.failed(format!("the archive cannot be unpacked: {reason}"))
                })?;
            }
        }
        match fs::rename(&content, &complete) {
            Ok(()) => Ok(complete),
            // Another instance of the application was faster.
            Err(_) if complete.is_dir() => Ok(complete),
            Err(error) => Err(disk(error)),
        }
    }

    /// Waits until no other download into the directory runs, in this process or another, and holds the lock
    /// until it is dropped. The lock is the one of the system on the directory itself (`flock`): no file is left,
    /// and it goes with a process that ends. Downloads are rare, so one at a time is no loss.
    #[cfg(unix)]
    fn lock(&self) -> io::Result<fs::File> {
        use rustix::fs::{FlockOperation, flock};

        let file = fs::File::open(&self.directory)?;
        loop {
            match flock(&file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => return Ok(file),
                Err(rustix::io::Errno::WOULDBLOCK) if !self.cancelled.load(Ordering::SeqCst) => {
                    thread::sleep(LOCK_POLL);
                }
                // Cancelled while it waits: the one that runs goes on.
                Err(rustix::io::Errno::WOULDBLOCK) => return Ok(file),
                Err(error) => return Err(error.into()),
            }
        }
    }

    #[cfg(not(unix))]
    fn lock(&self) -> io::Result<()> {
        Ok(())
    }

    /// What a download that did not end left behind: under the lock, nobody downloads this name now.
    fn remove_leftovers(&self) {
        let prefix = format!(".partial-{}-", self.name);
        let Ok(entries) = fs::read_dir(&self.directory) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    fn place(&self) -> String {
        format!("download {}, {}", self.id, self.download.url)
    }

    fn failed(&self, reason: String) -> ApiError {
        failed(&self.id, &self.download, reason)
    }
}

fn failed(id: &str, download: &Download, reason: String) -> ApiError {
    ErrorCode::DownloadsFailed.error(
        format!("download {id}, {}", download.url),
        reason,
        "the file at the address, downloaded and unpacked",
        "check the network and the disk, then repeat",
    )
}

/// How often a download that waits for another process looks whether it may go on.
const LOCK_POLL: Duration = Duration::from_millis(100);

/// Removes a directory with everything in it, unless it was renamed.
pub(crate) struct RemoveOnDrop(pub(crate) PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A part of a name that no other download of this process has.
pub(crate) fn unique() -> String {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let number = LAST.fetch_add(1, Ordering::SeqCst);
    format!("{}-{number}", std::process::id())
}

/// The last part of the address, with only the characters that every file system takes.
fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let name: String = last
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || "._-".contains(*character))
        .take(64)
        .collect();
    match name.trim_start_matches('.') {
        "" => "download".into(),
        name => name.into(),
    }
}

/// The sha512 of a file in base64, as `dist.integrity` of npm without `sha512-`.
fn sha512_base64(file: &Path) -> io::Result<String> {
    let mut file = fs::File::open(file)?;
    let mut hasher = Sha512::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            read => hasher.update(&buffer[..read]),
        }
    }
    Ok(to_base64(&hasher.finalize()))
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub(crate) fn to_base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(char::from(
                    ALPHABET[(value >> (18 - 6 * index) & 63) as usize],
                ));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// The bytes of standard base64; `None` if it is not that.
pub(crate) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=');
    let mut bytes = Vec::with_capacity(digits.len() * 3 / 4);
    let (mut value, mut bits) = (0u32, 0);
    for character in digits.bytes() {
        let digit = ALPHABET.iter().position(|known| *known == character)?;
        value = value << 6 | digit as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((value >> bits) as u8);
            value &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

/// Downloads with the program `curl` of the system: on macOS and Windows 10 and later it is always there,
/// on Linux almost always. It knows the certificates and the proxies of the system.
///
/// SEC-2: the program is the one of the system, never one that a project brings, whatever the `PATH` and
/// the current directory of the application say. It is the known path of the system first (`system_curl`),
/// otherwise the first `curl` in the absolute directories of `PATH`; whatever really lies inside the
/// project is skipped (`find_system_program`). It runs in the directory of the download, and `--disable` keeps `.curlrc` of the
/// user from changing what it does. Why: `docs/decisions/0025`.
pub struct Curl {
    /// The root of the project, as the application was given it.
    project: Option<PathBuf>,
}

/// Where the system keeps its `curl`.
pub(crate) fn system_curl() -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from);
        let root = root.filter(|root| root.is_absolute());
        root.map(|root| root.join("System32").join("curl.exe"))
            .into_iter()
            .collect()
    } else {
        vec!["/usr/bin/curl".into(), "/bin/curl".into()]
    }
}

impl Curl {
    /// Never runs a program that lies in `project`.
    pub fn new(project: Option<PathBuf>) -> Self {
        Self { project }
    }

    fn arguments(url: &str, file: &Path) -> Vec<std::ffi::OsString> {
        let mut arguments: Vec<std::ffi::OsString> = [
            // The first argument or none: no `.curlrc` (SEC-2).
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            // Only https, also after a redirect.
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "30",
            // Less than a kilobyte a second for a minute: the network is gone.
            "--speed-limit",
            "1024",
            "--speed-time",
            "60",
            "--retry",
            "2",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        arguments.extend(["--max-filesize".into(), MAX_FILE.to_string().into()]);
        arguments.extend(["--output".into(), file.as_os_str().to_owned(), url.into()]);
        arguments
    }
}

const CURL: &str = if cfg!(windows) { "curl.exe" } else { "curl" };

impl Fetch for Curl {
    fn fetch(&self, url: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        let path = std::env::var_os("PATH");
        let project = self.project.as_deref();
        let program = find_system_program(CURL, &system_curl(), path.as_deref(), project)?;
        run_curl(&program, url, file, cancelled)
    }
}

/// Runs `program` as `curl` until it ends or `cancelled` says so.
fn run_curl(
    program: &Path,
    url: &str,
    file: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    // The directory of the download, not the current one of the application, which may be the
    // project.
    let directory = file.parent().unwrap_or(file);
    let started = Instant::now();
    let mut child = Command::new(program)
        .args(Curl::arguments(url, file))
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "the program curl is not installed".to_owned(),
            _ => format!("the program curl does not start: {error}"),
        })?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        // A process in its first milliseconds may take seconds to kill (docs/plans/stage-0).
        if cancelled() && started.elapsed() >= Duration::from_millis(50) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the download was cancelled".into());
        }
        thread::sleep(Duration::from_millis(20));
    };
    if status.success() {
        return Ok(());
    }
    let mut told = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut told);
    }
    let told = told.trim();
    Err(match told {
        "" => format!("curl ended with {status}"),
        told => told.to_owned(),
    })
}
