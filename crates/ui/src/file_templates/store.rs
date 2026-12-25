//! The templates on the disk (U32, docs/decisions/0193): the ones of the person among their settings, and the ones of a
//! project in its `.webcyclone`, which go with it to the others who work on it. A file is a template of one file:
//! `React Component.tsx`. A directory is one of several: `Nest Module/${NAME}.module.ts`, `${NAME}.service.ts`… What is
//! in the directory `includes` makes nothing by itself: the templates name it.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
};

use webcyclone_core::{ErrorCode, Paths, api::errors::ApiError, writes};

const DIRECTORY: &str = "file-templates";
const INCLUDES: &str = "includes";
/// The largest file of a template that is read.
const LARGEST: u64 = 1024 * 1024;
/// The most files of a template, and how deep they may be in its directory.
const MOST: usize = 100;
const DEEPEST: usize = 6;

/// Where the templates are.
#[derive(Clone, Debug)]
pub struct Store {
    person: Option<PathBuf>,
    project: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    /// Of the project, not of the person alone.
    pub is_of_the_project: bool,
    /// By their names; at least one.
    pub files: Vec<TemplateFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateFile {
    /// The path of what it makes, from the directory the person chose, with its variables.
    pub makes: String,
    pub file: PathBuf,
    /// The text of a template of WebCyclone's own, which is no file.
    pub text: Option<&'static str>,
}

/// The directory of the templates of the person.
pub fn of_the_person(paths: &Paths) -> PathBuf {
    paths.config_dir().join(DIRECTORY)
}

impl Store {
    pub fn new(person: Option<&Paths>, project: &Path) -> Self {
        let settings = Paths::project_settings(project);
        Self {
            person: person.map(of_the_person),
            project: settings.with_file_name(DIRECTORY),
        }
    }

    /// The directories, the one that wins last.
    fn directories(&self) -> impl DoubleEndedIterator<Item = (&Path, bool)> {
        let person = self.person.as_deref().map(|person| (person, false));
        person.into_iter().chain([(self.project.as_path(), true)])
    }

    /// Every template by its name; the one of the project instead of the one of the person with its name. Reads the
    /// disk.
    pub fn all(&self) -> Vec<Template> {
        let mut found = BTreeMap::new();
        for (directory, is_of_the_project) in self.directories() {
            for (name, file, is_directory) in entries(directory) {
                if name == INCLUDES || name.starts_with('.') {
                    continue;
                }
                let (name, files) = match is_directory {
                    true => {
                        let mut files = Vec::new();
                        below(&file, "", DEEPEST, &mut files);
                        files.sort_by(|a, b| a.makes.cmp(&b.makes));
                        (name, files)
                    }
                    false => {
                        let (title, makes) = of_one(&name);
                        (
                            title,
                            vec![TemplateFile {
                                makes,
                                file,
                                text: None,
                            }],
                        )
                    }
                };
                if files.is_empty() {
                    continue;
                }
                let template = Template {
                    name: name.clone(),
                    is_of_the_project,
                    files,
                };
                found.insert((name.to_lowercase(), name), template);
            }
        }
        found.into_values().collect()
    }

    pub fn find(&self, name: &str) -> Option<Template> {
        self.all()
            .into_iter()
            .find(|template| template.name == name)
    }

    /// The text of an include; the one of the project first.
    pub fn include(&self, name: &str) -> Option<String> {
        let mut parts = Path::new(name).components();
        let is_a_name = matches!(
            (parts.next(), parts.next()),
            (Some(std::path::Component::Normal(_)), None)
        );
        if !is_a_name {
            return None;
        }
        let mut directories = self.directories().rev();
        directories.find_map(|(directory, _)| read(&directory.join(INCLUDES).join(name)).ok())
    }

    /// Whether a file is one of the templates of the person.
    pub fn is_of_the_person(&self, file: &Path) -> bool {
        self.person
            .as_ref()
            .is_some_and(|own| file.starts_with(own))
    }

    /// Makes a file of a template of the person; `false`: there is one.
    pub async fn make(&self, command: &str, path: &str, text: String) -> Result<Made, ApiError> {
        let Some(own) = &self.person else {
            return Err(ErrorCode::ProjectNotFound.error(
                format!("command {command}"),
                "WebCyclone has no directory for the files of the user, so there is no place for a template",
                "a home directory",
                "set HOME, or WEBCYCLONE_CONFIG_DIR, and start WebCyclone again",
            ));
        };
        let file = own.join(path);
        let target = file.clone();
        let made = writes::write(
            &file,
            writes::Place::Data,
            writes::Kind::Change,
            writes::Patience::Again,
            None,
            move || {
                let made = make_one(&target, &text);
                match made {
                    Ok(()) => {
                        writes::wrote(writes::Place::Data);
                        Ok(())
                    }
                    Err(error) => Err(writes::failed_to_write(writes::Place::Data, &target, error)),
                }
            },
        );
        match made.await {
            Ok(()) => Ok(Made::File(file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(Made::IsTaken),
            Err(error) => {
                let failure = writes::Failure::found_in(&error)
                    .unwrap_or_else(|| writes::Failure::of(&error, &file));
                Err(ErrorCode::DocumentsUnwritable.error(
                    format!("command {command}, path {}", file.display()),
                    format!("the template cannot be written: {error}"),
                    "a directory the user may write to",
                    failure.fix(),
                ))
            }
        }
    }
}

/// How making a file of a template ended.
pub enum Made {
    File(PathBuf),
    /// There is something with this name.
    IsTaken,
}

fn make_one(file: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        writes::create_dir_all(parent, None)?;
    }
    let mut made = writes::create_new(file)?;
    if let Err(error) = made.write_all(text.as_bytes()) {
        // Half of a text is no template.
        let _ = fs::remove_file(file);
        return Err(error);
    }
    Ok(())
}

/// What a directory has: the name, the path and whether it is a directory. Links are not followed: a template of a
/// project does not read what is outside of it.
fn entries(directory: &Path) -> Vec<(String, PathBuf, bool)> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new(); // nobody made one yet
    };
    let entries = entries.flatten().filter_map(|entry| {
        let kind = entry.file_type().ok()?;
        let name = entry.file_name().into_string().ok()?;
        (kind.is_file() || kind.is_dir()).then(|| (name, entry.path(), kind.is_dir()))
    });
    entries.collect()
}

/// The files below a directory of a template.
fn below(directory: &Path, path: &str, left: usize, files: &mut Vec<TemplateFile>) {
    for (name, file, is_directory) in entries(directory) {
        if name == ".DS_Store" || files.len() == MOST {
            continue;
        }
        let makes = match path {
            "" => name,
            path => format!("{path}/{name}"),
        };
        match is_directory {
            true if left > 0 => below(&file, &makes, left - 1, files),
            true => {}
            false => files.push(TemplateFile {
                makes,
                file,
                text: None,
            }),
        }
    }
}

/// The name of a template of one file and what it makes: the extension is everything after the first dot.
fn of_one(name: &str) -> (String, String) {
    let (title, extension) = match name.split_once('.') {
        Some((title, extension)) => (title, format!(".{extension}")),
        None => (name, String::new()),
    };
    (title.to_owned(), format!("${{NAME}}{extension}"))
}

/// The text of a file of a template.
pub fn read(file: &Path) -> io::Result<String> {
    // Not a link, and not a pipe that never ends.
    if !fs::symlink_metadata(file)?.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut bytes = Vec::new();
    let opened = fs::File::open(file)?;
    opened.take(LARGEST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST {
        return Err(io::Error::other("it is larger than 1 MB"));
    }
    String::from_utf8(bytes).map_err(|_| io::Error::other("it is not a text in UTF-8"))
}
