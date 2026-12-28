//! How files are named (`documents.wit`).

use std::{
    fmt,
    path::{self, Component, Path, PathBuf},
    sync::{Arc, OnceLock, PoisonError, RwLock},
};

use crate::{api::errors::ApiError, documents::text_file::Wanted, error::ErrorCode};

/// Says what the person said about the encoding of a file, by its name (U57, docs/decisions/0192).
pub type EncodingOf = Arc<dyn Fn(&str) -> Wanted + Send + Sync>;

#[derive(Default)]
struct Encodings(RwLock<Option<EncodingOf>>);

impl fmt::Debug for Encodings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Encodings")
    }
}

/// The names of files of one project and outside of it. Does not look at the disk, except for
/// [`ProjectPaths::find_real_root`].
#[derive(Debug)]
pub struct ProjectPaths {
    root: PathBuf,
    real_root: OnceLock<PathBuf>,
    encodings: Encodings,
}

impl ProjectPaths {
    /// A relative root is relative to the current directory.
    pub fn new(root: &Path) -> Result<Self, ApiError> {
        let absolute = path::absolute(root).map_err(|error| {
            ErrorCode::ProjectInvalidRoot.error(
                format!("project `{}`", root.display()),
                format!("there is no absolute path for it: {error}"),
                "the path of a directory",
                "give the absolute path of the project directory",
            )
        })?;
        Ok(Self {
            // Without a slash at the end.
            root: absolute.components().collect(),
            real_root: OnceLock::new(),
            encodings: Encodings::default(),
        })
    }

    /// Who is asked about the encoding of a file from now on.
    pub fn set_encodings(&self, of: EncodingOf) {
        let mut encodings = self
            .encodings
            .0
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *encodings = Some(of);
    }

    /// What the person said about the encoding of the file with this name.
    pub fn encoding_of(&self, name: &str) -> Wanted {
        let encodings = self
            .encodings
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        encodings.as_ref().map(|of| of(name)).unwrap_or_default()
    }

    /// The one the project was opened with.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The root without symbolic links, once [`ProjectPaths::find_real_root`] found it.
    pub fn real_root(&self) -> Option<&Path> {
        self.real_root.get().map(PathBuf::as_path)
    }

    /// Finds out where the root really is, so that paths without its symbolic links are recognized too:
    /// other programs know the files by those. Reads the disk: not for the thread that draws (AR-4).
    pub fn find_real_root(&self) {
        if let Ok(real) = self.root.canonicalize() {
            let _ = self.real_root.set(real);
        }
    }

    /// The only name of a file: relative for a file of the project, absolute for another one.
    pub fn name(&self, path: &str) -> Result<String, ApiError> {
        if !Path::new(path).is_absolute() {
            self.resolve(path)?;
            return Ok(path.to_owned());
        }
        let absolute = Path::new(path);
        let climbs = |component| matches!(component, Component::ParentDir);
        if path.contains('\0') || absolute.components().any(climbs) {
            return Err(self.invalid(path, "the path has `..` or a zero byte"));
        }
        let roots = [Some(self.root()), self.real_root()];
        let relative = roots
            .into_iter()
            .flatten()
            .find_map(|root| absolute.strip_prefix(root).ok());
        let Some(relative) = relative else {
            // Without doubled and trailing separators.
            let absolute: PathBuf = absolute.components().collect();
            return Ok(absolute.to_string_lossy().into_owned());
        };
        let names = relative.components();
        let names = names.map(|name| name.as_os_str().to_string_lossy());
        Ok(names.collect::<Vec<_>>().join("/"))
    }

    /// The absolute path of a file that is named either way.
    pub fn absolute(&self, path: &str) -> Result<PathBuf, ApiError> {
        let name = self.name(path)?;
        if Path::new(&name).is_absolute() {
            return Ok(name.into());
        }
        self.resolve(&name)
    }

    /// The absolute path of a file that a plugin asks for (`project.absolute-path`): `~/` at the beginning is `home`, as in
    /// the permissions of `plugin.toml`; the other paths are the ones of [`Self::absolute`].
    pub fn from_home(&self, path: &str, home: Option<&Path>) -> Result<PathBuf, ApiError> {
        let Some(rest) = path.strip_prefix("~/") else {
            return self.absolute(path);
        };
        let home = home.ok_or_else(|| {
            self.invalid(path, "the system does not say what the home directory is")
        })?;
        // `~//etc` is `etc` at home: joined as it is, it would be the one of the system.
        self.absolute(&home.join(rest.trim_start_matches('/')).to_string_lossy())
    }

    /// The absolute path of a file or a directory of the project that is named the way
    /// `project.read-directory` names it.
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ApiError> {
        let mut resolved = self.root.clone();
        if path.is_empty() {
            return Ok(resolved);
        }
        for name in path.split('/') {
            if is_name(name) {
                resolved.push(name);
            } else if leaves_the_root(path) {
                return Err(ErrorCode::ProjectOutsideRoot.error(
                    self.place(path),
                    "the path leads out of the project",
                    "a path relative to the root of the project",
                    "pass the path of something inside the project",
                ));
            } else {
                let message = format!("`{}` is not a name", name.escape_debug());
                return Err(self.invalid(path, message));
            }
        }
        Ok(resolved)
    }

    /// `project /work/app, path src/lib`
    pub(crate) fn place(&self, path: &str) -> String {
        let root = self.root.display();
        match path {
            "" => format!("project {root}, the root"),
            path => format!("project {root}, path {path}"),
        }
    }

    fn invalid(&self, path: &str, message: impl Into<String>) -> ApiError {
        ErrorCode::ProjectInvalidPath.error(
            self.place(path),
            message,
            "names joined with `/`, without `.` and `..`; the root is the empty string",
            "join the names of the entries the project gave",
        )
    }
}

/// Whether it is the name of one entry of a directory. A part of a path, such as `..`, or on Windows
/// `C:` and `a\b`, would change the directory.
fn is_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let first = components.next();
    let is_one = matches!(first, Some(Component::Normal(first)) if first == name);
    is_one && components.next().is_none() && !name.contains('\0')
}

/// Whether a path that is not valid is an absolute one or climbs above the root.
fn leaves_the_root(path: &str) -> bool {
    let mut depth = 0_usize;
    for name in path.split(path::is_separator) {
        match name {
            "" | "." => {}
            ".." => match depth.checked_sub(1) {
                Some(parent) => depth = parent,
                None => return true,
            },
            _ => depth += 1,
        }
    }
    // Has a root or, on Windows, a drive.
    let first = Path::new(path).components().next();
    matches!(first, Some(Component::RootDir | Component::Prefix(_)))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn paths() -> ProjectPaths {
        ProjectPaths::new(Path::new("/work/app")).unwrap()
    }

    #[test]
    fn nav3_a_file_has_one_name_however_it_is_called() {
        for (path, name) in [
            ("src/a.ts", "src/a.ts"),
            ("/work/app/src/a.ts", "src/a.ts"),
            ("/work/app//src/./a.ts", "src/a.ts"),
            ("/work/app/каталог/файл.ts", "каталог/файл.ts"),
            ("/work/app", ""),
            ("/work/application/a.ts", "/work/application/a.ts"),
            ("/usr/lib/lib.d.ts", "/usr/lib/lib.d.ts"),
            ("/usr//lib/", "/usr/lib"),
        ] {
            assert_eq!(paths().name(path).unwrap(), name, "{path}");
        }
    }

    #[test]
    fn nav3_a_name_leads_to_the_file() {
        for (path, absolute) in [
            ("src/a.ts", "/work/app/src/a.ts"),
            ("/work/app/src/a.ts", "/work/app/src/a.ts"),
            ("/usr/lib/lib.d.ts", "/usr/lib/lib.d.ts"),
        ] {
            let found = paths().absolute(path).unwrap();
            assert_eq!(found, Path::new(absolute), "{path}");
        }
    }

    /// `~/` is the home directory for the one function that says so, and never leads anywhere else.
    #[cfg(unix)]
    #[test]
    fn s7_pl14_a_path_from_the_home_directory_stays_in_it() {
        let paths = paths();
        let home = Some(Path::new("/Users/ada"));
        let found = |path: &str| {
            let found = paths.from_home(path, home);
            found.map(|path| path.to_string_lossy().into_owned())
        };
        assert_eq!(found("~/.ssh/config").unwrap(), "/Users/ada/.ssh/config");
        assert_eq!(found("~//etc/hosts").unwrap(), "/Users/ada/etc/hosts");
        assert_eq!(found("/etc/hosts").unwrap(), "/etc/hosts");
        let root = paths.root().to_string_lossy().into_owned();
        assert_eq!(found("src/~/a.ts").unwrap(), format!("{root}/src/~/a.ts"));
        for path in ["~/../grace/.ssh", "~/a/../../b", "~/a\0b", "../b"] {
            assert!(found(path).is_err(), "{path}");
        }
        assert_eq!(
            paths.from_home("~/a", None).unwrap_err().code,
            "project.invalid-path"
        );
        // Everywhere else it is a name in the project.
        let there = paths.absolute("~/a").unwrap();
        assert_eq!(there.to_string_lossy(), format!("{root}/~/a"));
    }

    #[test]
    fn ag6_a_path_that_may_be_several_files_is_refused() {
        for path in ["/work/app/../b.ts", "/usr/../a", "/a\0b", "a/./b", "a//b"] {
            let error = paths().name(path).unwrap_err();
            assert_eq!(error.code, "project.invalid-path", "{path:?}");
        }
        for path in ["../b.ts", "a/../../b"] {
            let error = paths().name(path).unwrap_err();
            assert_eq!(error.code, "project.outside-root", "{path}");
        }
        assert_eq!(
            paths().resolve("/work/app/a.ts").unwrap_err().code,
            "project.outside-root",
            "a directory is named relative to the root only"
        );
    }

    /// A language server answers with the real path.
    #[test]
    fn nav3_the_root_is_recognized_without_its_symbolic_links() {
        use std::{fs, os::unix::fs::symlink};

        let dir = std::env::temp_dir().join(format!("webcyclone-paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("real")).unwrap();
        symlink(dir.join("real"), dir.join("link")).unwrap();
        let paths = ProjectPaths::new(&dir.join("link")).unwrap();
        let real = dir.join("real").canonicalize().unwrap().join("a.ts");
        let real = real.to_str().unwrap();

        assert_eq!(paths.name(real).unwrap(), real);
        paths.find_real_root();
        assert_eq!(paths.name(real).unwrap(), "a.ts");
        let link = dir.join("link/a.ts");
        assert_eq!(paths.name(link.to_str().unwrap()).unwrap(), "a.ts");
        fs::remove_dir_all(&dir).unwrap();
    }
}
