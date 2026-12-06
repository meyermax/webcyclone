//! The tests of the channel with the sample application (`crate::testing`): the socket and who may connect, the
//! messages and their limits, the main thread, the idle socket. The faces — `ctl` and the bridge of MCP, which are
//! the binary of the application — and two processes are tested in `crates/app/tests/control`.

mod idle;
mod main_thread;
mod messages;
mod socket;

use std::{path::Path, time::Duration};

use crate::server::Options;

/// A temporary directory whose sockets fit the limit of the path.
pub(crate) fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

pub(crate) fn data(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("data")
}

/// Limits short enough for a test.
pub(crate) fn short(options: &mut Options) {
    options.limits.partial_timeout = Duration::from_millis(300);
    options.limits.write_timeout = Duration::from_millis(300);
}

/// The permission bits of a path.
pub(crate) fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::symlink_metadata(path)
        .expect("it is there")
        .permissions()
        .mode()
        & 0o777
}
