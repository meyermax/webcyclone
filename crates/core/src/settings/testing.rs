//! What the tests of the settings share.

use std::path::{Path, PathBuf};

/// A directory that is removed with its files. Its name is one nobody has: a name made of the number of the
/// process met the directory a test that was ended had left, when the system gave its number to another
/// process (`File exists`, once in `scripts/ci.sh`, 30 such directories in the temporary directory).
pub(super) struct TempDir(tempfile::TempDir);

impl TempDir {
    pub(super) fn new() -> Self {
        let mut named = tempfile::Builder::new();
        named.prefix("webcyclone-settings-");
        Self(named.tempdir().unwrap())
    }

    pub(super) fn path(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.0.path().join(relative)
    }
}
