//! What the application is started with: a project and the files of the user, always the same ones.

use std::{
    env, fs, io,
    path::PathBuf,
    process,
    sync::atomic::{AtomicU32, Ordering},
};

use crate::source;

const DIRECTORIES: usize = 40;
const FILES_IN_DIRECTORY: usize = 25;
/// With the directories they fill the tree from top to bottom.
const FILES_IN_ROOT: usize = 20;

/// The user chose a theme and changed a key, so both files are read and have an effect.
const SETTINGS: &str = "[ui]\ntheme = \"themes.dark\"\n";
const KEYMAP: &str = "[[bindings]]\nkeys = \"f6\"\ncommand = \"ui.find-action\"\n";

/// Directories in the temporary directory. They are removed when this is dropped.
pub struct Fixture {
    root: PathBuf,
}

impl Fixture {
    pub fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("webcyclone-benchmark-{}-{count}", process::id());
        let this = Self {
            root: env::temp_dir().join(name),
        };
        fs::create_dir_all(this.config())?;
        fs::write(this.config().join("settings.toml"), SETTINGS)?;
        fs::write(this.config().join("keymap.toml"), KEYMAP)?;
        for directory in 0..DIRECTORIES {
            let directory = this.project().join(format!("package-{directory:02}"));
            fs::create_dir_all(&directory)?;
            for file in 0..FILES_IN_DIRECTORY {
                let text = format!("export const value = {file};\n");
                fs::write(directory.join(format!("module-{file:02}.ts")), text)?;
            }
        }
        for file in 0..FILES_IN_ROOT {
            fs::write(this.project().join(format!("file-{file:02}.json")), "{}\n")?;
        }
        for file in source::FILES {
            fs::write(this.project().join(file.path), file.text())?;
        }
        Ok(this)
    }

    pub fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_the_project_is_the_same_every_time_and_goes_away() {
        let (one, two) = (Fixture::new().unwrap(), Fixture::new().unwrap());
        assert_ne!(one.root, two.root);
        let names = |fixture: &Fixture| {
            let entries = fs::read_dir(fixture.project()).unwrap();
            let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };
        assert_eq!(names(&one).len(), DIRECTORIES + FILES_IN_ROOT);
        assert_eq!(names(&one), names(&two));
        let package = one.project().join("package-39");
        assert_eq!(fs::read_dir(package).unwrap().count(), FILES_IN_DIRECTORY);

        for file in source::FILES {
            let text = fs::read_to_string(one.project().join(file.path)).unwrap();
            assert_eq!(text, file.text());
        }

        let root = one.root.clone();
        drop(one);
        assert!(!root.exists());
        assert!(two.config().join("settings.toml").exists());
    }
}
