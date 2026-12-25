//! The scripts that the terminal gives its shells (U29, docs/decisions/0190), as files: the shells read them from the
//! folder of the data of the application. A plugin writes no files of its own, so the application does it.

use std::{fs, io, path::Path};

use webcyclone_builtin_terminal::integration;
use webcyclone_core::{write_whole, writes};

const FOLDER: &str = "shell";

/// The scripts are written into the folder of the data before the first shell starts, off the main thread. Without them
/// — the disk is full — a shell starts as it is.
pub(crate) fn keep_in(data: &Path) {
    let folder = data.join(FOLDER);
    integration::keep_with(move || {
        let written = integration::FILES
            .iter()
            .try_for_each(|(name, script)| keep(&folder.join(name), script));
        written.is_ok().then(|| folder.clone())
    });
}

/// Another version of the application may have left another script.
fn keep(file: &Path, script: &str) -> io::Result<()> {
    if fs::read(file).is_ok_and(|there| there == script.as_bytes()) {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        writes::create_dir_all(folder, Some(0o700))?;
    }
    // Two instances of the application may write at once.
    let partial = file.with_extension(format!("{}.partial", std::process::id()));
    write_whole(file, &partial, script.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U29: the scripts are in the folder of the data, for their owner only, and an old one is replaced.
    #[test]
    fn u29_the_scripts_are_kept() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join(FOLDER);
        for (name, script) in integration::FILES {
            let file = folder.join(name);
            keep(&file, "old").unwrap();
            keep(&file, script).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), script);
            let written = fs::metadata(&file).unwrap().modified().unwrap();
            keep(&file, script).unwrap();
            let now = fs::metadata(&file).unwrap().modified().unwrap();
            assert_eq!(written, now, "{name} is as it was");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = fs::metadata(file.parent().unwrap()).unwrap().permissions();
                assert_eq!(mode.mode() & 0o777, 0o700);
            }
        }
        let left = fs::read_dir(&folder).unwrap().count();
        assert_eq!(left, 2, "nothing but the scripts");
    }
}
