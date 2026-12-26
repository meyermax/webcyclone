//! What a new project is made of (U53, UI-04, UI-05, docs/decisions/0191): the templates of the program — some files, or a line
//! for the shell that makes them — and the ones of the person, a directory of files for each, which a project is saved as.
//!
//! In the files [`NAME`] stands for the name of the project. A template of the person has its description in [`ABOUT`].

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use toml::{Table, Value};

use crate::writes;

/// What the name of the project is put in the place of.
pub const NAME: &str = "$PROJECT_NAME$";
/// The directory of the templates of the person, beside their settings.
pub const FOLDER: &str = "project-templates";
/// The file of a template of the person that says what it is; it does not go into a project.
pub const ABOUT: &str = ".webcyclone-template.toml";

/// A template of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    /// The key of its words, and of its row.
    pub id: &'static str,
    /// The files, by their paths.
    pub files: &'static [(&'static str, &'static str)],
    /// A line for the shell once they are there: a program that makes the rest and asks the person what it has to know, or
    /// takes the packages in their versions of today.
    pub line: Option<&'static str>,
}

const GIT_IGNORE: &str = "node_modules/\ndist/\n.env\n*.log\n.DS_Store\n";

/// A template that a program of others makes.
const fn made_by(id: &'static str, line: &'static str) -> Template {
    Template {
        id,
        files: &[],
        line: Some(line),
    }
}

pub const TEMPLATES: [Template; 9] = [
    Template {
        id: "empty",
        files: &[],
        line: None,
    },
    Template {
        id: "node",
        files: &[
            (
                "package.json",
                r#"{
  "name": "$PROJECT_NAME$",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {
    "start": "node src/index.js",
    "dev": "node --watch src/index.js",
    "test": "node --test"
  }
}
"#,
            ),
            (
                "src/index.js",
                "console.log(\"Hello from $PROJECT_NAME$\");\n",
            ),
            (".gitignore", GIT_IGNORE),
        ],
        line: None,
    },
    Template {
        id: "typescript",
        files: &[
            (
                "package.json",
                r#"{
  "name": "$PROJECT_NAME$",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {
    "start": "node src/index.ts",
    "dev": "node --watch src/index.ts",
    "check": "tsc",
    "test": "node --test"
  }
}
"#,
            ),
            (
                "tsconfig.json",
                r#"{
  "compilerOptions": {
    "target": "es2023",
    "module": "nodenext",
    "strict": true,
    "skipLibCheck": true,
    "noEmit": true,
    "allowImportingTsExtensions": true,
    "erasableSyntaxOnly": true,
    "types": ["node"]
  },
  "include": ["src"]
}
"#,
            ),
            (
                "src/index.ts",
                "const name: string = \"$PROJECT_NAME$\";\n\nconsole.log(`Hello from ${name}`);\n",
            ),
            (".gitignore", GIT_IGNORE),
        ],
        line: Some("npm install --save-dev typescript @types/node"),
    },
    made_by("vite", "npm create vite@latest ."),
    made_by("react", "npm create vite@latest . -- --template react-ts"),
    made_by("vue", "npm create vite@latest . -- --template vue-ts"),
    made_by("next", "npx create-next-app@latest ."),
    made_by("nest", "npx @nestjs/cli@latest new ."),
    made_by(
        "express",
        "npx express-generator --no-view --git --force . && npm install",
    ),
];

/// A template of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub name: String,
    pub description: String,
    pub directory: PathBuf,
}

/// The name as `package.json` takes it: small letters, digits and dashes.
fn package_name(name: &str) -> String {
    let letters = name.to_lowercase();
    let letters = letters.chars().map(|letter| match letter {
        'a'..='z' | '0'..='9' | '.' | '_' | '-' => letter,
        _ => '-',
    });
    let name: String = letters.collect();
    match name.trim_matches(['.', '_', '-']) {
        "" => "project".to_owned(),
        name => name.to_owned(),
    }
}

/// A text of a template for the project with this name.
fn filled(path: &Path, text: &str, name: &str) -> String {
    let is_a_manifest = path.file_name().is_some_and(|name| name == "package.json");
    match is_a_manifest {
        true => text.replace(NAME, &package_name(name)),
        false => text.replace(NAME, name),
    }
}

/// Makes the directory of a new project. One that has something in it already is refused.
fn new_directory(directory: &Path) -> io::Result<()> {
    let is_taken = match fs::read_dir(directory) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if is_taken {
        return Err(io::ErrorKind::DirectoryNotEmpty.into());
    }
    writes::create_dir_all(directory, None)
}

fn put(directory: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let path = directory.join(path);
    if let Some(above) = path.parent() {
        writes::create_dir_all(above, None)?;
    }
    io::Write::write_all(&mut writes::create_new(&path)?, bytes)
}

/// Makes the directory of a project with the files of the template; its line is the caller's. Writes the disk.
pub fn make(directory: &Path, template: &Template, name: &str) -> io::Result<()> {
    new_directory(directory)?;
    for (path, text) in template.files {
        let path = Path::new(path);
        put(directory, path, filled(path, text, name).as_bytes())?;
    }
    Ok(())
}

/// Makes a project of a template of the person.
pub fn make_of(directory: &Path, own: &Own, name: &str) -> io::Result<()> {
    new_directory(directory)?;
    for path in files_of(&own.directory)? {
        if path == Path::new(ABOUT) {
            continue;
        }
        let from = own.directory.join(&path);
        let bytes = fs::read(&from)?;
        match std::str::from_utf8(&bytes) {
            Ok(text) if text.contains(NAME) => {
                put(directory, &path, filled(&path, text, name).as_bytes())?;
            }
            _ => put(directory, &path, &bytes)?,
        }
        let permissions = fs::metadata(&from)?.permissions();
        fs::set_permissions(directory.join(&path), permissions)?;
    }
    Ok(())
}

/// The files of a directory by their paths in it, without what git leaves out, without git itself and without links, which
/// may lead anywhere.
fn files_of(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let walk = ignore::WalkBuilder::new(directory)
        .hidden(false)
        .parents(false)
        .require_git(false)
        .git_global(false)
        .filter_entry(|entry| entry.file_name() != ".git" && entry.file_name() != "node_modules")
        .build();
    let mut files = Vec::new();
    for entry in walk {
        let entry = entry.map_err(io::Error::other)?;
        if entry.file_type().is_some_and(|kind| kind.is_file())
            && let Ok(path) = entry.path().strip_prefix(directory)
        {
            files.push(path.to_owned());
        }
    }
    files.sort();
    Ok(files)
}

/// The most files and bytes that a template has: a project with more is no template, or git does not know what to leave out.
const MOST_FILES: usize = 5_000;
const MOST_BYTES: u64 = 100 * 1024 * 1024;

/// Why a project is no template.
#[derive(Debug)]
pub enum Refused {
    TooBig,
    /// There is a template with the name already.
    Taken,
    Disk(io::Error),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

/// The directory of a template: its name without what a path cannot have.
fn directory_of(folder: &Path, name: &str) -> PathBuf {
    let letters = name.trim().chars().map(|letter| match letter {
        '/' | '\\' | ':' | '\0'..='\x1f' => '-',
        letter => letter,
    });
    let name: String = letters.collect();
    folder.join(name.trim_start_matches('.'))
}

/// Saves a project as a template of the person: the name of the project in its `package.json` files becomes [`NAME`], so that a
/// new project has its own. `folder`: [`FOLDER`] beside the settings. Reads and writes the disk.
pub fn save(
    root: &Path,
    project: &str,
    folder: &Path,
    name: &str,
    description: &str,
) -> Result<(), Refused> {
    let directory = directory_of(folder, name);
    if directory == folder || directory.exists() {
        return Err(Refused::Taken);
    }
    let files = files_of(root)?;
    let sizes = files
        .iter()
        .filter_map(|path| fs::metadata(root.join(path)).ok());
    if files.len() > MOST_FILES || sizes.map(|it| it.len()).sum::<u64>() > MOST_BYTES {
        return Err(Refused::TooBig);
    }
    let copied = (|| {
        writes::create_dir_all(&directory, None)?;
        for path in &files {
            let bytes = fs::read(root.join(path))?;
            let is_a_manifest = path.file_name().is_some_and(|name| name == "package.json");
            let text = std::str::from_utf8(&bytes).ok().filter(|_| is_a_manifest);
            match text {
                Some(text) => {
                    let own = format!("\"{}\"", package_name(project));
                    let place = format!("\"{NAME}\"");
                    let text = text.replacen(&own, &place, 1);
                    put(&directory, path, text.as_bytes())?;
                }
                None => put(&directory, path, &bytes)?,
            }
            let permissions = fs::metadata(root.join(path))?.permissions();
            fs::set_permissions(directory.join(path), permissions)?;
        }
        let mut about = Table::new();
        about.insert("name".into(), Value::String(name.trim().to_owned()));
        about.insert(
            "description".into(),
            Value::String(description.trim().to_owned()),
        );
        put(&directory, Path::new(ABOUT), about.to_string().as_bytes())
    })();
    copied.map_err(|error: io::Error| {
        // Half of a template would make half of a project.
        let _ = fs::remove_dir_all(&directory);
        Refused::Disk(error)
    })
}

/// The templates of the person by their names. Reads the disk.
pub fn own(folder: &Path) -> Vec<Own> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let directories = entries.map(|entry| entry.path()).filter(|it| it.is_dir());
    let own = directories.map(|directory| {
        let about = fs::read_to_string(directory.join(ABOUT)).unwrap_or_default();
        let about: Table = about.parse().unwrap_or_default();
        let text = |key: &str| {
            let text = about.get(key).and_then(Value::as_str);
            text.map(str::to_owned)
        };
        let called = directory.file_name().map(|name| name.to_string_lossy());
        Own {
            name: text("name").unwrap_or_else(|| called.unwrap_or_default().into_owned()),
            description: text("description").unwrap_or_default(),
            directory,
        }
    });
    let mut own: Vec<Own> = own.collect();
    own.sort_by_key(|own| own.name.to_lowercase());
    own
}

/// Takes a template of the person away; the trash keeps it.
pub fn forget(folder: &Path, own: &Own) -> io::Result<()> {
    if own.directory.parent() != Some(folder) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    writes::trash(&own.directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// UI-04: every template of the program makes its files with the name of the project, and each `package.json` is one; a
    /// directory with something in it is not touched.
    #[test]
    fn u53_ui04_the_files_of_the_templates() {
        let home = tempfile::tempdir().unwrap();
        for template in TEMPLATES {
            let directory = home.path().join(template.id);
            make(&directory, &template, "My Shop").unwrap();
            let files = files_of(&directory).unwrap();
            assert_eq!(files.len(), template.files.len(), "{}", template.id);
            for path in files {
                let text = read(directory.join(&path));
                assert!(!text.contains(NAME), "{}", path.display());
                if path == Path::new("package.json") {
                    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
                    assert_eq!(manifest["name"], "my-shop");
                }
            }
        }
        assert!(read(home.path().join("node/src/index.js")).contains("My Shop"));
        let taken = make(&home.path().join("node"), &TEMPLATES[2], "x").unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::DirectoryNotEmpty);
        assert!(read(home.path().join("node/src/index.js")).contains("My Shop"));
    }

    /// UI-05: a project becomes a template without what git leaves out, and a new project of it has its own name.
    #[test]
    fn u53_ui05_a_project_is_a_template() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("shop");
        for (path, text) in [
            ("package.json", "{ \"name\": \"shop\", \"main\": \"shop\" }"),
            ("src/a.ts", "shop;\n"),
            (".gitignore", "dist\n"),
            ("dist/a.js", "x"),
            ("node_modules/x/index.js", "x"),
            (".git/HEAD", "x"),
        ] {
            put(&project, Path::new(path), text.as_bytes()).unwrap();
        }
        let folder = home.path().join(FOLDER);
        save(&project, "shop", &folder, "Our/API", "With everything").unwrap();
        assert!(matches!(
            save(&project, "shop", &folder, "Our/API", ""),
            Err(Refused::Taken)
        ));
        assert!(matches!(
            save(&project, "shop", &folder, " ", ""),
            Err(Refused::Taken)
        ));
        let all = own(&folder);
        let [template] = all.as_slice() else {
            panic!("{all:?}");
        };
        assert_eq!(template.name, "Our/API");
        assert_eq!(template.description, "With everything");
        let made = home.path().join("new");
        make_of(&made, template, "New One").unwrap();
        let files = files_of(&made).unwrap();
        let expected = [".gitignore", "package.json", "src/a.ts"].map(PathBuf::from);
        assert_eq!(files, expected);
        let manifest = read(made.join("package.json"));
        assert_eq!(manifest, "{ \"name\": \"new-one\", \"main\": \"shop\" }");
        assert_eq!(own(&home.path().join("nowhere")), []);
        let stranger = Own {
            directory: project,
            ..template.clone()
        };
        assert!(forget(&folder, &stranger).is_err());
    }

    #[test]
    fn u53_ui04_a_name_that_a_package_may_have() {
        for (name, expected) in [
            ("My Shop", "my-shop"),
            ("api.v2", "api.v2"),
            ("Магазин", "project"),
            ("_x_", "x"),
        ] {
            assert_eq!(package_name(name), expected, "{name}");
        }
    }
}
