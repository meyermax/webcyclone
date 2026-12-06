//! Where the socket of a process is, who may connect to it, and how `ctl` finds the processes (plan of stage 5,
//! decision 1; docs/decisions/0091, decision 1, and 0093).
//!
//! `<data directory>/control/<pid>.sock`: one socket a process, named by its pid, so two processes of WebCyclone
//! never take each other's. The directory is `0700` and ours, the socket `0600`: another user does not reach the
//! socket at all (the system checks the directory on `connect`); the check of the peer ([`admit`]) is the second
//! wall, for whatever the directory does not stop.
//!
//! The path of a Unix socket on macOS fits `sockaddr_un.sun_path`: 104 bytes with the closing zero. When the data
//! directory is too deep for that (a long name of the user, `WEBCYCLONE_CONFIG_DIR` in a deep temporary directory),
//! the socket goes to `$TMPDIR/webcyclone-<uid>/<pid>.sock` — the `$TMPDIR` of macOS is the user's own — and
//! `<data directory>/control/<pid>.sock` is a symbolic link to it: `ctl` reads the link and connects to the short
//! path (docs/decisions/0091, question 14).

use std::{
    fs,
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _},
        net::UnixStream,
    },
    path::{Path, PathBuf},
};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

/// The directory of the sockets in the data directory.
pub const DIR: &str = "control";
/// The longest path of a socket on macOS: `sun_path` is 104 bytes, the last one the zero.
pub const MAX_SOCKET_PATH: usize = 103;
/// The soft limit of open descriptors the application raises itself to: an application started from Finder gets
/// 256, and the socket adds up to [`crate::server::Limits::max_connections`] (docs/decisions/0091, question 13).
pub const DESCRIPTORS: u64 = 4096;

/// The effective user of this process.
pub fn own_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

pub fn control_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

fn socket_name(pid: u32) -> String {
    format!("{pid}.sock")
}

/// The pid in the name of an entry of the directory, if it is the name of a socket.
fn pid_of(name: &str) -> Option<u32> {
    let pid = name.strip_suffix(".sock")?;
    match !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()) {
        true => pid.parse().ok(),
        false => None,
    }
}

fn unavailable(place: &Path, error: impl std::fmt::Display, fix: &str) -> ApiError {
    ErrorCode::ControlSocketUnavailable.error(
        format!("directory {}", place.display()),
        format!("the control API is off: {error}"),
        "a directory of the user that only the user can enter",
        fix,
    )
}

/// Makes `dir` a directory only this user enters: creates it `0700`, refuses one that is not a directory (a symbolic
/// link put there) or not ours, and closes one that others can enter.
pub fn private_dir(dir: &Path) -> Result<(), ApiError> {
    let fix = "remove the directory, or let it belong to this user, then start WebCyclone again; the rest of \
               WebCyclone works without the control API";
    if let Err(error) = fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)
    {
        return Err(unavailable(dir, error, fix));
    }
    let metadata = fs::symlink_metadata(dir).map_err(|error| unavailable(dir, error, fix))?;
    if !metadata.is_dir() {
        return Err(unavailable(dir, "it is not a directory", fix));
    }
    if metadata.uid() != own_uid() {
        let owner = format!("it belongs to the user {}", metadata.uid());
        return Err(unavailable(dir, owner, fix));
    }
    if metadata.mode() & 0o077 != 0 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|error| unavailable(dir, error, fix))?;
    }
    Ok(())
}

/// Where a process binds its socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The path given to `bind`.
    pub socket: PathBuf,
    /// The name in the data directory when the socket is elsewhere: a symbolic link to it.
    pub link: Option<PathBuf>,
}

/// The place of the socket of process `pid`. `short_dir`: where it goes when the data directory is too deep
/// ([`default_short_dir`] in the product; tests give their own).
pub fn place(data_dir: &Path, pid: u32, short_dir: &Path) -> Result<Place, ApiError> {
    let socket = control_dir(data_dir).join(socket_name(pid));
    if socket.as_os_str().len() <= MAX_SOCKET_PATH {
        return Ok(Place { socket, link: None });
    }
    let short = short_dir.join(socket_name(pid));
    if short.as_os_str().len() <= MAX_SOCKET_PATH {
        return Ok(Place {
            socket: short,
            link: Some(socket),
        });
    }
    Err(ErrorCode::ControlPathTooLong.error(
        format!("socket {}", socket.display()),
        format!(
            "the control API is off: the path of its socket is {} bytes, and {} bytes in {}; macOS takes \
             {MAX_SOCKET_PATH}",
            socket.as_os_str().len(),
            short.as_os_str().len(),
            short_dir.display()
        ),
        format!("a data directory whose socket path fits {MAX_SOCKET_PATH} bytes"),
        "set WEBCYCLONE_CONFIG_DIR to a shorter directory, or TMPDIR to a shorter private one, and start WebCyclone \
         again; the rest of WebCyclone works without the control API",
    ))
}

/// The directory for sockets whose data directory is too deep: `$TMPDIR/webcyclone-<uid>`.
pub fn default_short_dir() -> PathBuf {
    std::env::temp_dir().join(format!("webcyclone-{}", own_uid()))
}

/// What a name in the control directory leads to: the socket itself, or the target of the link.
fn target(entry: &Path) -> io::Result<PathBuf> {
    let metadata = fs::symlink_metadata(entry)?;
    match metadata.file_type().is_symlink() {
        true => fs::read_link(entry),
        false => Ok(entry.to_path_buf()),
    }
}

/// A running process as `ctl` sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub pid: u32,
    /// The path to connect to.
    pub socket: PathBuf,
}

/// The sockets in the control directory, by pid. Nothing is connected to, nothing removed.
pub fn candidates(data_dir: &Path) -> Vec<Candidate> {
    let Ok(entries) = fs::read_dir(control_dir(data_dir)) else {
        return Vec::new();
    };
    let mut found: Vec<Candidate> = entries
        .flatten()
        .filter_map(|entry| {
            let pid = pid_of(entry.file_name().to_str()?)?;
            let socket = target(&entry.path()).ok()?;
            Some(Candidate { pid, socket })
        })
        .collect();
    found.sort_by_key(|candidate| candidate.pid);
    found
}

/// Whether a socket has a process behind it: a socket file a crashed process left refuses (`ECONNREFUSED`).
pub fn is_alive(socket: &Path) -> bool {
    match UnixStream::connect(socket) {
        Ok(_) => true,
        Err(error) => !matches!(
            error.kind(),
            ErrorKind::ConnectionRefused | ErrorKind::NotFound
        ),
    }
}

/// Removes the sockets (and their links) of processes which crashed: a socket nobody listens on. Returns how many.
/// Run before a process binds its own; costs a `connect` a socket.
pub fn remove_stale(data_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(control_dir(data_dir)) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if pid_of(&name).is_none() {
            continue;
        }
        let path = entry.path();
        let Ok(socket) = target(&path) else { continue };
        if is_alive(&socket) {
            continue;
        }
        if socket != path {
            let _ = fs::remove_file(&socket);
        }
        if fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// The second wall: the peer is this user. It compares the effective user id of the process on the other end of the
/// socket, as the kernel recorded it at `connect` (`getpeereid` through `tokio::net::UnixStream::peer_cred`), with
/// the effective user id of this process.
pub fn admit(peer_uid: u32, peer_pid: Option<i32>, own_uid: u32) -> Result<(), ApiError> {
    if peer_uid == own_uid {
        return Ok(());
    }
    let pid = peer_pid.map_or("unknown".to_owned(), |pid| pid.to_string());
    Err(ErrorCode::ControlForeignUser.error(
        format!("connection from process {pid}"),
        format!(
            "the process runs as the user {peer_uid}; the control API answers only the user {own_uid}; nothing it \
             sent was read"
        ),
        format!("a process of the user {own_uid}"),
        "run the client as the user who runs WebCyclone",
    ))
}

/// The soft and the hard limit of open descriptors of this process.
pub fn descriptor_limits() -> (Option<u64>, Option<u64>) {
    let limit = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    (limit.current, limit.maximum)
}

/// Raises the soft limit of open descriptors to `wanted`, never above the hard limit and never down; `None` is no
/// limit. Returns the soft limit after. A call of the system without `unsafe` in our code (`rustix`).
pub fn raise_descriptor_limit(wanted: u64) -> Option<u64> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    let goal = match limit.maximum {
        Some(maximum) => wanted.min(maximum),
        None => wanted,
    };
    if limit.current.is_none_or(|current| current >= goal) {
        return limit.current;
    }
    let raised = Rlimit {
        current: Some(goal),
        maximum: limit.maximum,
    };
    match setrlimit(Resource::Nofile, raised) {
        Ok(()) => Some(goal),
        Err(_) => limit.current,
    }
}
