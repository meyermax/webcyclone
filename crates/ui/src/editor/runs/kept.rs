//! Where the runs of a project are (R16, docs/decisions/0201): the ones of the person in the store that the plugin has for the
//! project, the ones for everybody in files of the project, one for each, which go into version control. The runs of WebStorm
//! are read from its own files (RN-15) and never written.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use toml::{Table, Value};
use webcyclone_core::{
    ErrorCode,
    api::errors::ApiError,
    run_configurations::{
        Configuration, List,
        kept::{FOLDER, file_name, read, written},
        webstorm,
    },
    write_whole, writes,
};

/// The key of the text in the store.
pub const KEY: &str = "runs";
const VERSION: i64 = 1;

/// What the store had.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    /// Nothing, or nothing that can be read.
    Nothing,
    Read(List),
    /// A newer program wrote it: this one does not write over it.
    Newer,
}

/// The runs of the person.
pub fn of_the_store(text: Option<&str>) -> Kept {
    let Some(table) = text.and_then(|text| text.parse::<Table>().ok()) else {
        return Kept::Nothing;
    };
    match table.get("version").and_then(Value::as_integer) {
        Some(VERSION) => {}
        Some(version) if version > VERSION => return Kept::Newer,
        _ => return Kept::Nothing,
    }
    let array = |key: &str| {
        let array = table.get(key).and_then(Value::as_array);
        array.into_iter().flatten()
    };
    let runs = |key: &str| {
        let tables = array(key).filter_map(Value::as_table);
        tables.filter_map(|run| read(run).ok()).collect()
    };
    let texts = |key: &str| {
        let texts = array(key).filter_map(Value::as_str);
        texts.map(str::to_owned).collect()
    };
    let selected = table.get("selected").and_then(Value::as_str);
    Kept::Read(List {
        all: runs("run"),
        selected: selected.map(str::to_owned),
        templates: runs("template"),
        at_start: texts("at-start"),
        recent: texts("recent"),
    })
}

pub fn for_the_store(list: &List) -> String {
    let own = list.all.iter().filter(|run| !run.is_a_file());
    let table_of = |run: &Configuration| Value::Table(written(run));
    let mut table = Table::new();
    table.insert("run".into(), Value::Array(own.map(table_of).collect()));
    let templates: Vec<Value> = list.templates.iter().map(table_of).collect();
    if !templates.is_empty() {
        table.insert("template".into(), Value::Array(templates));
    }
    for (key, texts) in [("at-start", &list.at_start), ("recent", &list.recent)] {
        if !texts.is_empty() {
            let texts = texts.iter().cloned().map(Value::String);
            table.insert(key.into(), Value::Array(texts.collect()));
        }
    }
    if let Some(selected) = &list.selected {
        table.insert("selected".into(), Value::String(selected.clone()));
    }
    table.insert("version".into(), Value::Integer(VERSION));
    table.to_string()
}

/// The runs that are files of the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Files {
    /// By the path of the file.
    pub runs: BTreeMap<PathBuf, Configuration>,
    pub of_webstorm: Vec<Configuration>,
    pub errors: Vec<ApiError>,
}

/// Whether a change of this path of the project is one of the files.
pub fn is_a_file(path: &str) -> bool {
    let is_in = |folder: &str| {
        let rest = path.strip_prefix(folder);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    is_in(FOLDER) || path == webstorm::WORKSPACE || webstorm::FOLDERS.into_iter().any(is_in)
}

/// The files of a folder with an extension, in the order of their names.
fn files_of(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    paths.retain(|path| path.extension().is_some_and(|it| it == extension));
    paths.sort();
    paths
}

/// The runs that the project has for WebStorm, each name once: the files for everybody first. What cannot be read is left out:
/// the files are not ours.
fn of_webstorm(root: &Path) -> Vec<Configuration> {
    /// A workspace has much more than the runs, but not this much.
    const LARGEST: u64 = 8 * 1024 * 1024;
    let folders = webstorm::FOLDERS.into_iter();
    let files = folders.flat_map(|folder| files_of(&root.join(folder), "xml"));
    let mut found: Vec<Configuration> = Vec::new();
    for path in files.chain([root.join(webstorm::WORKSPACE)]) {
        let is_small = fs::metadata(&path).is_ok_and(|it| it.len() <= LARGEST);
        let text = is_small.then(|| fs::read_to_string(&path).ok()).flatten();
        for run in webstorm::read(&text.unwrap_or_default()) {
            if found.iter().all(|other| other.name != run.name) {
                found.push(run);
            }
        }
    }
    found
}

/// Reads the folder and what WebStorm has. A file of ours with a mistake is told and left out.
pub fn read_the_files(root: &Path) -> Files {
    let mut files = Files {
        of_webstorm: of_webstorm(root),
        ..Files::default()
    };
    for path in files_of(&root.join(FOLDER), "toml") {
        let error = |message: String| {
            ErrorCode::SettingsInvalidFile.error(
                format!("file {}", path.display()),
                message,
                "a run: `name`, `kind` and the fields of its kind",
                "correct the file, or take it away",
            )
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(wrong) => {
                files
                    .errors
                    .push(error(format!("cannot read the file: {wrong}")));
                continue;
            }
        };
        let table = match text.parse::<Table>() {
            Ok(table) => table,
            Err(wrong) => {
                files.errors.push(error(wrong.message().to_owned()));
                continue;
            }
        };
        match read(&table) {
            Ok(run) if files.runs.values().any(|other| other.name == run.name) => {
                let message = format!("another file has a run `{}` already", run.name);
                files.errors.push(error(message));
            }
            Ok(run) => {
                let run = Configuration {
                    is_shared: true,
                    is_temporary: false,
                    ..run
                };
                files.runs.insert(path, run);
            }
            Err(wrong) => files.errors.push(error(wrong.to_owned())),
        }
    }
    files
}

impl Files {
    /// The list with the runs of the files as they are now: they stand where they stood, new ones at the end; a run of the
    /// person with the name of one of them gets another name. A run of WebStorm is there only while no other has its name.
    pub fn put_into(&self, list: &mut List) {
        list.all.retain_mut(|run| {
            let mut own = self.of_webstorm.iter();
            match own.find(|it| run.is_of_webstorm && it.name == run.name) {
                Some(now) => {
                    *run = now.clone();
                    true
                }
                None => !run.is_of_webstorm,
            }
        });
        let mut new: Vec<&Configuration> = self.runs.values().collect();
        list.all.retain_mut(|run| {
            let at = new.iter().position(|it| it.name == run.name);
            match (run.is_shared, at) {
                (true, Some(at)) => {
                    *run = new.remove(at).clone();
                    true
                }
                (true, None) => false,
                (false, _) => true,
            }
        });
        for run in new {
            list.all
                .retain(|it| !(it.is_of_webstorm && it.name == run.name));
            if list.get(&run.name).is_some() {
                let free = list.free_name(&run.name);
                if let Some(own) = list.all.iter_mut().find(|it| it.name == run.name) {
                    own.name.clone_from(&free);
                }
                list.renamed(&run.name, &free);
            }
            list.all.push(run.clone());
        }
        for run in &self.of_webstorm {
            if list.get(&run.name).is_none() {
                list.all.push(run.clone());
            }
        }
        let is_there = |name: &String| list.get(name).is_some();
        if !list.selected.as_ref().is_some_and(is_there) {
            list.selected = None;
        }
    }

    /// What has to be written so that the files are the shared runs of the list: the texts by their paths, `None` for a file
    /// that goes. They are the files from now on.
    pub fn follow(&mut self, root: &Path, list: &List) -> Vec<(PathBuf, Option<String>)> {
        let shared: Vec<&Configuration> = list.all.iter().filter(|run| run.is_shared).collect();
        let mut changes = Vec::new();
        self.runs.retain(|path, run| {
            let is_there = shared.iter().any(|it| it.name == run.name);
            if !is_there {
                changes.push((path.clone(), None));
            }
            is_there
        });
        for run in shared {
            let known = self.runs.iter().find(|(_, it)| it.name == run.name);
            let path = match known {
                Some((_, known)) if known == run => continue,
                Some((path, _)) => path.clone(),
                None => self.free_path(root, &run.name),
            };
            changes.push((path.clone(), Some(written(run).to_string())));
            self.runs.insert(path, run.clone());
        }
        // A run that got another name has a new file: the old one goes first.
        changes.sort_by_key(|(_, text)| text.is_some());
        changes
    }

    fn free_path(&self, root: &Path, name: &str) -> PathBuf {
        let folder = root.join(FOLDER);
        let own = folder.join(file_name(name));
        let mut others = (2..).map(|number| folder.join(file_name(&format!("{name} {number}"))));
        match self.runs.contains_key(&own) {
            false => own,
            true => others
                .find(|path| !self.runs.contains_key(path))
                .unwrap_or(own),
        }
    }
}

/// Writes the files one after another. The first one that cannot be written ends it.
pub async fn write(changes: Vec<(PathBuf, Option<String>)>) -> Result<(), ApiError> {
    for (path, text) in changes {
        let file = path.clone();
        let written = writes::write(
            &path,
            writes::Place::Project,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || put(&file, text.as_deref()),
        );
        written.await.map_err(|error| {
            ErrorCode::SettingsUnwritableFile.error(
                format!("file {}", path.display()),
                format!("cannot write the file: {error}"),
                "a file that can be written",
                "allow to write the file and its directory",
            )
        })?;
    }
    Ok(())
}

fn put(path: &Path, text: Option<&str>) -> io::Result<()> {
    let Some(text) = text else {
        return match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            done => done,
        };
    };
    if let Some(folder) = path.parent() {
        writes::create_dir_all(folder, None)?;
    }
    write_whole(path, &path.with_extension("toml.partial"), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use webcyclone_core::run_configurations::Kind;

    use super::*;

    fn run(name: &str, line: &str, is_shared: bool) -> Configuration {
        let kind = Kind::Command { line: line.into() };
        Configuration {
            is_shared,
            ..Configuration::new(name, kind)
        }
    }

    fn names(list: &List) -> Vec<String> {
        let all = list.all.iter();
        all.map(|run| format!("{}{}", run.name, if run.is_shared { "*" } else { "" }))
            .collect()
    }

    /// RN-07: the runs of the person are kept with the selected one, without the ones of the files.
    #[test]
    fn r16_rn07_the_runs_of_the_person_are_kept() {
        let list = List {
            all: vec![run("a", "ls", false), run("b", "pwd", true)],
            selected: Some("b".into()),
            templates: vec![run("command", "exit 1", false)],
            at_start: vec!["b".into()],
            recent: vec!["ls".into()],
        };
        let Kept::Read(kept) = of_the_store(Some(&for_the_store(&list))) else {
            panic!("it is there");
        };
        assert_eq!(names(&kept), ["a"]);
        assert_eq!(kept.templates, list.templates);
        assert_eq!(kept.at_start, ["b"]);
        assert_eq!(kept.recent, ["ls"]);
        assert_eq!(kept.selected.as_deref(), Some("b"));
        assert_eq!(of_the_store(Some("version = 2")), Kept::Newer);
        assert_eq!(of_the_store(None), Kept::Nothing);
    }

    /// RN-14: a shared run is a file; another name is another file, a run that is not shared any more has none; what somebody
    /// else wrote comes into the list, and a run of the person with the same name keeps its place under another one.
    #[test]
    fn r16_rn14_the_files_of_the_runs() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let write_all = |changes: Vec<(PathBuf, Option<String>)>| {
            for (path, text) in changes {
                put(&path, text.as_deref()).unwrap();
            }
        };
        let mut files = read_the_files(root);
        let mut list = List {
            all: vec![run("api/dev", "ls", true), run("own", "pwd", false)],
            ..List::default()
        };
        write_all(files.follow(root, &list));
        let file = root.join(FOLDER).join("api_dev.toml");
        assert_eq!(read_the_files(root).runs[&file], list.all[0]);
        assert!(files.follow(root, &list).is_empty(), "nothing is new");

        list.all[0].name = "web".into();
        write_all(files.follow(root, &list));
        let now = read_the_files(root);
        assert_eq!(now, files);
        assert_eq!(now.runs.len(), 1);
        assert!(!file.exists());

        fs::write(
            root.join(FOLDER).join("x.toml"),
            "name = \"own\"\nkind = \"command\"",
        )
        .unwrap();
        fs::write(root.join(FOLDER).join("y.toml"), "name = ").unwrap();
        let now = read_the_files(root);
        assert_eq!(now.errors.len(), 1);
        now.put_into(&mut list);
        assert_eq!(names(&list), ["web*", "own (1)", "own*"]);
        fs::remove_file(root.join(FOLDER).join("web.toml")).unwrap();
        read_the_files(root).put_into(&mut list);
        assert_eq!(names(&list), ["own (1)", "own*"]);
        assert!(is_a_file(".webcyclone/runs/x.toml") && !is_a_file(".webcyclone/runs.toml"));
    }

    /// RN-15: the runs of WebStorm are in the list as its files have them, but not in the place of a run of the person or of the
    /// project; nothing of them is written.
    #[test]
    fn r16_rn15_the_runs_of_webstorm() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let one = |name: &str, script: &str| {
            format!(
                "<component name=\"ProjectRunConfigurationManager\"><configuration name=\"{name}\" \
                 type=\"js.build_tools.npm\"><scripts><script value=\"{script}\" /></scripts></configuration></component>"
            )
        };
        let folder = root.join(".idea/runConfigurations");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(root.join(".run")).unwrap();
        fs::write(folder.join("dev.xml"), one("dev", "dev")).unwrap();
        fs::write(folder.join("own.xml"), one("own", "x")).unwrap();
        fs::write(folder.join("bad.xml"), "<component").unwrap();
        fs::write(root.join(".run/web.run.xml"), one("web", "web")).unwrap();
        let workspace = one("mine", "x").replace("ProjectRunConfigurationManager", "RunManager");
        let workspace = format!("<project>{workspace}</project>");
        fs::write(root.join(".idea/workspace.xml"), workspace).unwrap();
        let mut list = List::default();
        list.all.push(run("own", "pwd", false));
        let mut files = read_the_files(root);
        assert!(files.errors.is_empty(), "they are not our files");
        files.put_into(&mut list);
        assert_eq!(names(&list), ["own", "dev", "web", "mine"]);
        assert!(files.follow(root, &list).is_empty());
        let kept = of_the_store(Some(&for_the_store(&list)));
        assert!(matches!(kept, Kept::Read(kept) if names(&kept) == ["own"]));

        list.selected = Some("dev".into());
        fs::write(folder.join("dev.xml"), one("dev", "start")).unwrap();
        fs::remove_file(root.join(".run/web.run.xml")).unwrap();
        read_the_files(root).put_into(&mut list);
        assert_eq!(names(&list), ["own", "dev", "mine"]);
        let kind = &list.get("dev").unwrap().kind;
        assert!(matches!(kind, Kind::Npm { script, .. } if script == "start"));
        assert_eq!(list.selected.as_deref(), Some("dev"));

        // A run of ours with the name takes its place.
        let shared = "name = \"dev\"\nkind = \"command\"";
        fs::create_dir_all(root.join(FOLDER)).unwrap();
        fs::write(root.join(FOLDER).join("dev.toml"), shared).unwrap();
        read_the_files(root).put_into(&mut list);
        assert_eq!(names(&list), ["own", "mine", "dev*"]);
        for path in [
            ".idea/workspace.xml",
            ".idea/runConfigurations/a.xml",
            ".run/a.run.xml",
        ] {
            assert!(is_a_file(path), "{path}");
        }
        assert!(!is_a_file(".idea/vcs.xml"));
    }
}
