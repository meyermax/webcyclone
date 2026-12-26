//! The folder of a run (R14, docs/decisions/0204): the reporters that its framework loads, the file they write what happens
//! to, and the coverage. It is among the temporary files of the person, nobody else sees into it, and it goes with the
//! run.

use std::{
    collections::hash_map::RandomState,
    env, fs,
    hash::{BuildHasher as _, Hasher as _},
    io::{self, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
};

use super::{
    events::{self, Event},
    frameworks::Framework,
};
use crate::writes;

const REPORTERS: [(&str, &str); 6] = [
    ("said.cjs", include_str!("reporters/said.cjs")),
    ("vitest.cjs", include_str!("reporters/vitest.cjs")),
    ("jest.cjs", include_str!("reporters/jest.cjs")),
    ("mocha.cjs", include_str!("reporters/mocha.cjs")),
    ("playwright.cjs", include_str!("reporters/playwright.cjs")),
    ("node.cjs", include_str!("reporters/node.cjs")),
];
const EVENTS: &str = "events.jsonl";
/// The most of the events that are read at once.
const PART: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub struct Folder {
    path: PathBuf,
}

impl Folder {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A folder that nobody guesses.
    pub fn new() -> io::Result<Self> {
        let name = RandomState::new().build_hasher().finish();
        let path = env::temp_dir().join(format!("webcyclone-tests-{name:016x}"));
        writes::create_dir_all(&path, Some(0o700))?;
        let folder = Self { path };
        for (name, text) in REPORTERS {
            let file = folder.path.join(name);
            writes::write_once(&file, writes::Place::Data, || {
                writes::create(&file)?.write_all(text.as_bytes())
            })?;
        }
        Ok(folder)
    }

    pub fn reporter(&self, framework: Framework) -> PathBuf {
        self.path.join(format!("{}.cjs", framework.word()))
    }

    pub fn coverage(&self) -> PathBuf {
        self.path.join("coverage")
    }

    /// Where Playwright puts its report (R24): beside the results, not in the project.
    fn report(&self) -> PathBuf {
        self.path.join("report")
    }

    /// Takes the report of Playwright out of the folder, when there is one: a person looks at it once the run is over.
    pub fn take_the_report(&self) -> Option<Report> {
        let report = self.report();
        if !report.join("index.html").is_file() {
            return None;
        }
        let mut name = self.path.file_name()?.to_owned();
        name.push("-report");
        let taken = Report {
            holder: self.path.with_file_name(name),
        };
        writes::create_dir_all(&taken.holder, Some(0o700)).ok()?;
        writes::rename(&report, &taken.path()).ok()?;
        Some(taken)
    }

    /// What the reporters write to.
    fn events(&self) -> PathBuf {
        self.path.join(EVENTS)
    }

    /// The variables of a run: where the events go. The output is read, not drawn on a terminal, so it has no colors.
    pub fn environment(&self) -> Vec<(String, String)> {
        let events = self.events().to_string_lossy().into_owned();
        let report = self.report().to_string_lossy().into_owned();
        let own = [
            ("WEBCYCLONE_TESTS", events.as_str()),
            // The report of Playwright, by its name of today and the one before; it opens when the person wants it.
            ("PLAYWRIGHT_HTML_OUTPUT_DIR", report.as_str()),
            ("PLAYWRIGHT_HTML_REPORT", report.as_str()),
            ("PLAYWRIGHT_HTML_OPEN", "never"),
            ("NO_COLOR", "1"),
            ("FORCE_COLOR", "0"),
        ];
        own.map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into()
    }

    pub fn reader(&self) -> Reader {
        Reader {
            path: self.events(),
            at: 0,
            rest: Vec::new(),
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The report of a run of Playwright: the directory that `playwright show-report` takes. It goes with the tab of the run.
#[derive(Debug)]
pub struct Report {
    /// Nobody else sees into it.
    holder: PathBuf,
}

impl Report {
    pub fn path(&self) -> PathBuf {
        self.holder.join("report")
    }
}

impl Drop for Report {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.holder);
    }
}

/// Reads the events as they come. It waits for the disk: not on the thread that draws.
#[derive(Debug)]
pub struct Reader {
    path: PathBuf,
    at: u64,
    /// The start of a line whose end is not written yet.
    rest: Vec<u8>,
}

impl Reader {
    /// What was written since the last time.
    pub fn read(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(part @ 1..) = self.read_part() {
            self.at += part;
            let end = self.rest.iter().rposition(|byte| *byte == b'\n');
            let Some(end) = end else {
                continue;
            };
            let rest = self.rest.split_off(end + 1);
            let lines = std::mem::replace(&mut self.rest, rest);
            let lines = String::from_utf8_lossy(&lines);
            events.extend(lines.lines().filter_map(events::read));
        }
        events
    }

    fn read_part(&mut self) -> io::Result<u64> {
        let mut file = fs::File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.at))?;
        let read = file.take(PART).read_to_end(&mut self.rest)?;
        Ok(read as u64)
    }
}

/// The file of settings of Jest nearest to a file, when it is not the one of the package: `test/jest-e2e.json` beside the
/// tests of a server is not found by Jest itself. `package` is the directory of its `package.json`.
pub fn settings_near(framework: Framework, file: &Path, package: &Path) -> Option<PathBuf> {
    if framework != Framework::Jest {
        return None;
    }
    let name = file.file_name()?.to_string_lossy().into_owned();
    let mut directory = file.parent()?;
    while directory != package && directory.starts_with(package) {
        let found = named(directory, |name| {
            name.starts_with("jest.config.") || is_for_the_whole(name)
        });
        if found.is_some() {
            return found;
        }
        directory = directory.parent()?;
    }
    // The package has one more beside its own.
    match name.contains("e2e") {
        true => named(package, is_for_the_whole),
        false => None,
    }
}

/// The settings of the tests that go from one end of a program to the other.
fn is_for_the_whole(name: &str) -> bool {
    name.starts_with("jest") && name.contains("e2e")
}

/// The first file of a directory whose name is wanted.
fn named(directory: &Path, is_wanted: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let entries = fs::read_dir(directory).ok()?;
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|name| is_wanted(name)).collect();
    names.sort();
    Some(directory.join(names.into_iter().next()?))
}

/// The nearest `package.json` above a file, up to the root of the project, with a framework in it: a package of a
/// repository of several may have only its code, and the tools in the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub directory: PathBuf,
    pub frameworks: Vec<Framework>,
    /// It has `tsx`, which Node.js runs TypeScript with.
    pub has_tsx: bool,
}

impl Package {
    /// The package of a file or of a directory; `None`: there is no `package.json` in the project above it.
    pub fn of(path: &Path, root: &Path) -> Option<Self> {
        let mut first = None;
        let mut next = match path.is_dir() {
            true => Some(path),
            false => path.parent(),
        };
        while let Some(directory) = next.filter(|directory| directory.starts_with(root)) {
            if let Some(package) = Self::in_directory(directory) {
                if !package.frameworks.is_empty() {
                    return Some(package);
                }
                first.get_or_insert(package);
            }
            next = directory.parent();
        }
        first
    }

    fn in_directory(directory: &Path) -> Option<Self> {
        let manifest = fs::read(directory.join("package.json")).ok()?;
        // One that is being written says nothing of its frameworks.
        let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap_or_default();
        let entries = fs::read_dir(directory).ok()?;
        let files = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let files: Vec<String> = files.collect();
        let has_tsx = ["dependencies", "devDependencies"].iter().any(|kind| {
            let list = manifest.get(kind);
            list.is_some_and(|list| list.get("tsx").is_some())
        });
        Some(Self {
            directory: directory.to_owned(),
            frameworks: super::frameworks::frameworks_of(&manifest, &files),
            has_tsx,
        })
    }

    /// The program of a framework: the one of the package, or of a directory above it up to the root of the project.
    pub fn program(&self, framework: Framework, root: &Path) -> Option<PathBuf> {
        self.installed(framework.program()?, root)
    }

    /// A program of `node_modules/.bin`: of the package, or of a directory above it up to the root of the project.
    pub fn installed(&self, name: &str, root: &Path) -> Option<PathBuf> {
        let mut next = Some(self.directory.as_path());
        while let Some(directory) = next.filter(|directory| directory.starts_with(root)) {
            let program = directory.join("node_modules/.bin").join(name);
            if program.exists() {
                return Some(program);
            }
            next = directory.parent();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_runs::events::State;

    fn write(root: &Path, file: &str, text: &str) -> PathBuf {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// R14: the reporters are there while the run is, only for the person; an event counts once its line has its end.
    #[test]
    fn r14_rn73_the_folder_of_a_run() {
        let folder = Folder::new().unwrap();
        let path = folder.path.clone();
        for framework in Framework::ALL {
            assert!(folder.reporter(framework).is_file(), "{framework:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let mut reader = folder.reader();
        assert!(reader.read().is_empty(), "nothing is written yet");
        let line = r#"{"is":"test","file":"/a","names":["a"],"state":"passed"}"#;
        let (start, end) = line.split_at(20);
        fs::write(folder.events(), format!("{line}\n{start}")).unwrap();
        assert_eq!(reader.read().len(), 1);
        assert!(reader.read().is_empty());
        let file = fs::OpenOptions::new().append(true).open(folder.events());
        writeln!(file.unwrap(), "{end}").unwrap();
        let events = reader.read();
        assert_eq!((events.len(), events[0].state), (1, State::Passed));
        let environment = folder.environment();
        assert!(environment[0].1.ends_with(EVENTS));
        drop(folder);
        assert!(!path.exists());
    }

    /// RN-68: the package of a file is the nearest one with a framework, the program may be in the root; the settings of
    /// the tests of a whole server are the ones beside them.
    #[test]
    fn r13_rn68_the_package_of_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        write(
            root,
            "package.json",
            r#"{ "devDependencies": { "jest": "1", "tsx": "4" } }"#,
        );
        write(root, "node_modules/.bin/jest", "");
        write(root, "packages/a/package.json", "{}");
        let inner = write(root, "packages/a/src/a.spec.ts", "");
        let package = Package::of(&inner, root).unwrap();
        assert_eq!(package.directory, root);
        assert_eq!(
            (package.frameworks.as_slice(), package.has_tsx),
            (&[Framework::Jest][..], true)
        );
        let program = package.program(Framework::Jest, root);
        assert_eq!(program, Some(root.join("node_modules/.bin/jest")));
        assert_eq!(package.program(Framework::Mocha, root), None);
        assert_eq!(package.program(Framework::Node, root), None);

        write(root, "packages/a/package.json", "{ \"scripts\": ");
        write(root, "packages/a/vitest.config.ts", "");
        let package = Package::of(&inner, root).unwrap();
        assert_eq!(package.frameworks, [Framework::Vitest]);
        assert_eq!(package.directory, root.join("packages/a"));
        assert_eq!(Package::of(&root.join("packages/a"), root), Some(package));
        assert_eq!(Package::of(Path::new("/elsewhere/a.ts"), root), None);

        let near = |file: &Path| settings_near(Framework::Jest, file, root);
        assert_eq!(near(&inner), None);
        let e2e = write(root, "test/app.e2e-spec.ts", "");
        assert_eq!(near(&e2e), None);
        let settings = write(root, "jest.e2e.config.js", "");
        assert_eq!(near(&e2e), Some(settings));
        let settings = write(root, "test/jest-e2e.json", "{}");
        assert_eq!(near(&e2e), Some(settings));
        assert_eq!(settings_near(Framework::Vitest, &e2e, root), None);
    }
    /// RN-71: the report of Playwright outlives the folder of its run, and goes when nobody shows it any more.
    #[test]
    fn r24_rn71_the_report_outlives_the_folder() {
        let folder = Folder::new().unwrap();
        assert!(folder.take_the_report().is_none());
        let variables = folder.environment();
        let said = variables
            .iter()
            .find(|(name, _)| name == "PLAYWRIGHT_HTML_OUTPUT_DIR");
        write(Path::new(&said.unwrap().1), "index.html", "hi");
        let report = folder.take_the_report().unwrap();
        drop(folder);
        assert_eq!(
            fs::read_to_string(report.path().join("index.html")).unwrap(),
            "hi"
        );
        let holder = report.holder.clone();
        drop(report);
        assert!(!holder.exists());
    }
}
