//! What the core needs around a terminal, all safe: signals to a group, whether a process lives, the current
//! directory of another process.

use std::{io, path::PathBuf};

use rustix::process::{Pid, Signal};

pub use rustix::process::Signal as Sig;

fn pid(number: u32) -> io::Result<Pid> {
    i32::try_from(number)
        .ok()
        .and_then(Pid::from_raw)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

/// `kill(-group, signal)`.
pub fn signal_group(group: u32, signal: Signal) -> io::Result<()> {
    rustix::process::kill_process_group(pid(group)?, signal).map_err(io::Error::from)
}

/// `kill(pid, 0)`: the process exists (a zombie too).
pub fn is_alive(number: u32) -> bool {
    pid(number).is_ok_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

/// The current directory of a process of the same user, from the kernel: `proc_pidinfo` with
/// `PROC_PIDVNODEPATHINFO`, through `sysinfo`.
#[cfg(target_os = "macos")]
pub fn current_directory(number: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut system = System::new().ok()?;
    let pid = Pid::from_u32(number);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always),
    );
    system.process(pid)?.cwd().map(ToOwned::to_owned)
}

/// Linux: the link of procfs, no crate.
#[cfg(not(target_os = "macos"))]
pub fn current_directory(number: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{number}/cwd")).ok()
}

/// The same through `libproc` 0.15.0: its `pidcwd` returns an error on macOS, but its generic `pidinfo` takes
/// any type that names a flavor, and the structure of `libc` is that type.
#[cfg(all(target_os = "macos", feature = "libproc"))]
pub fn current_directory_libproc(number: u32) -> Option<PathBuf> {
    use libproc::libproc::proc_pid::{PIDInfo, PidInfoFlavor, pidinfo};
    use std::os::unix::ffi::OsStrExt;

    struct VnodePaths(libc::proc_vnodepathinfo);
    impl PIDInfo for VnodePaths {
        fn flavor() -> PidInfoFlavor {
            PidInfoFlavor::VNodePathInfo
        }
    }
    let info = pidinfo::<VnodePaths>(i32::try_from(number).ok()?, 0).ok()?;
    let path: Vec<u8> = info
        .0
        .pvi_cdir
        .vip_path
        .iter()
        .flatten()
        .map(|&c| c as u8)
        .take_while(|&b| b != 0)
        .collect();
    Some(std::ffi::OsStr::from_bytes(&path).into())
}
