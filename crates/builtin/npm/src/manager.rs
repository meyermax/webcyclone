//! Which package manager runs the scripts of a package: the one whose lock file is in the nearest directory
//! from the package up to the root of the project — `pnpm`, `yarn`, `bun`, otherwise `npm` (the plan of
//! stage 3, docs/decisions/0049). A directory with several lock files takes them in this order.

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::processes::ProcessCommand;

/// In the order of the decision: the first one of a directory wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Manager {
    Pnpm,
    Yarn,
    Bun,
    Npm,
}

/// The lock files and whose they are.
const LOCKS: [(&str, Manager); 6] = [
    ("pnpm-lock.yaml", Manager::Pnpm),
    ("yarn.lock", Manager::Yarn),
    ("bun.lock", Manager::Bun),
    ("bun.lockb", Manager::Bun),
    ("package-lock.json", Manager::Npm),
    ("npm-shrinkwrap.json", Manager::Npm),
];

impl Manager {
    /// The manager of a lock file, by its name.
    pub fn of_lock(name: &str) -> Option<Self> {
        let lock = LOCKS.iter().find(|(lock, _)| *lock == name);
        lock.map(|(_, manager)| *manager)
    }

    /// The program, looked for in the `PATH` of the shell of the user (docs/decisions/0060).
    pub fn program(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
            Self::Npm => "npm",
        }
    }

    /// The manager of a package in `directory` (the root is the empty path), by the lock files of the
    /// directories: `locks` has the managers of those that have one.
    pub fn of_directory(directory: &str, locks: &BTreeMap<String, BTreeSet<Manager>>) -> Self {
        let mut directory = directory;
        loop {
            if let Some(manager) = locks.get(directory).and_then(|found| found.first()) {
                return *manager;
            }
            match directory.rsplit_once('/') {
                Some((parent, _)) => directory = parent,
                None if !directory.is_empty() => directory = "",
                None => return Self::Npm,
            }
        }
    }

    /// `<manager> run <script>` in the directory of the package: each of the four takes `run` and the name as
    /// one argument, whatever is in it.
    pub fn command(self, directory: &str, script: &str) -> ProcessCommand {
        ProcessCommand {
            directory: (!directory.is_empty()).then(|| directory.to_owned()),
            ..ProcessCommand::new(self.program(), ["run", script])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUN-2: the nearest lock file up to the root decides, otherwise npm.
    #[test]
    fn run2_the_lock_file_of_the_nearest_directory_names_the_manager() {
        let locks = |found: &[(&str, &str)]| {
            let mut locks: BTreeMap<String, BTreeSet<Manager>> = BTreeMap::new();
            for (directory, lock) in found {
                let manager = Manager::of_lock(lock).expect(lock);
                locks
                    .entry((*directory).into())
                    .or_default()
                    .insert(manager);
            }
            locks
        };
        let none = locks(&[]);
        assert_eq!(Manager::of_directory("", &none), Manager::Npm);
        assert_eq!(Manager::of_directory("packages/a", &none), Manager::Npm);
        for (lock, manager) in [
            ("pnpm-lock.yaml", Manager::Pnpm),
            ("yarn.lock", Manager::Yarn),
            ("bun.lock", Manager::Bun),
            ("bun.lockb", Manager::Bun),
            ("package-lock.json", Manager::Npm),
            ("npm-shrinkwrap.json", Manager::Npm),
        ] {
            let at_root = locks(&[("", lock)]);
            assert_eq!(
                Manager::of_directory("packages/a", &at_root),
                manager,
                "{lock}"
            );
            assert_eq!(Manager::of_directory("", &at_root), manager, "{lock}");
        }
        let nested = locks(&[
            ("", "pnpm-lock.yaml"),
            ("tools/legacy", "package-lock.json"),
            ("tools/legacy", "yarn.lock"),
        ]);
        assert_eq!(
            Manager::of_directory("tools/legacy/sub", &nested),
            Manager::Yarn
        );
        assert_eq!(Manager::of_directory("tools", &nested), Manager::Pnpm);
        assert_eq!(Manager::of_lock("package.json"), None);
    }

    #[test]
    fn run2_a_script_runs_in_the_directory_of_its_package() {
        let command = Manager::Pnpm.command("packages/веб сайт", "build 'it' \"now\"");
        assert_eq!(command.program, "pnpm");
        assert_eq!(command.arguments, ["run", "build 'it' \"now\""]);
        assert_eq!(command.directory.as_deref(), Some("packages/веб сайт"));
        assert_eq!(Manager::Npm.command("", "test").directory, None);
    }
}
