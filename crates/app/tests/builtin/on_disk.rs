//! What the tests with a project on the disk share.

use std::{fs, sync::Mutex, time::Duration};

use tempfile::TempDir;
use webcyclone_core::{Runtime, api::BoxFuture};

/// A directory with these files, and with empty directories where a path ends with `/`.
pub(crate) fn directory(paths: &[&str]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for name in paths {
        let path = root.path().join(name);
        if name.ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }
    root
}

/// Keeps the tasks until the test runs them.
#[derive(Default)]
pub(crate) struct HeldTasks(pub(crate) Mutex<Vec<BoxFuture<'static, ()>>>);

impl Runtime for HeldTasks {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.0.lock().unwrap().push(task);
    }

    fn timer(&self, _: Duration) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}
