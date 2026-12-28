//! A third-party plugin that a person installs from a folder and removes again (PL-20, PL-18, U17, docs/decisions/0214).
//!
//! The folder is looked at first ([`look`]): the manifest is read, each file is hashed, and nothing is written. What the
//! question to the person shows is of that look, and only the files of it are copied ([`copy`]): one that changed since
//! ends the copy. The copy is made beside the folder of the plugins, which is watched, and comes into it whole, by one
//! rename; the version that was there goes to the Trash first. Nothing of the plugin runs: it is found as any other, and a
//! person answers about its permissions then.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read as _, Write as _},
    path::{Component, Path, PathBuf},
};

use sha2::{Digest as _, Sha256};
use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, manifest::Permissions},
    third_party_plugin_id, writes,
};

use crate::{lifecycle::describe, manifest};

/// More than this is not a plugin: the folder of a project, of the person.
const MOST_ENTRIES: usize = 20_000;
const MOST_BYTES: u64 = 256 << 20;
/// What git and Finder keep in a folder is not the plugin.
const LEFT_OUT: [&str; 2] = [".git", ".DS_Store"];
/// How the name begins of the folder that a copy is made in.
const HALF_INSTALLED: &str = ".installing-";

/// The folder of a plugin as it was looked at.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: String,
    /// Its name in English, as its texts have it.
    pub name: Option<String>,
    /// Who made it, as its manifest says.
    pub author: Option<String>,
    pub version: String,
    /// The real path of the folder.
    pub from: PathBuf,
    /// What it asks for: the person answers about it once it is installed.
    pub requested: Permissions,
    pub programs: Vec<(String, Vec<String>)>,
    pub bytes: u64,
    entries: BTreeMap<PathBuf, Entry>,
}

impl Package {
    /// How many files are copied.
    pub fn files(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    File { hash: [u8; 32], mode: u32 },
    Link(PathBuf),
}

/// Looks at the folder a person chose, to copy it into `plugins`, the folder of the global plugins. Reads the disk: not on
/// the thread that draws (AR-4).
pub fn look(from: &Path, plugins: &Path) -> Result<Package, ApiError> {
    let shown = from.display().to_string();
    let from = fs::canonicalize(from).map_err(|error| unreadable(&shown, &error))?;
    // The folder of the plugins may not be there yet.
    let inside = fs::canonicalize(plugins).unwrap_or_else(|_| plugins.to_owned());
    if from.starts_with(&inside) || inside.starts_with(&from) {
        return Err(refused(
            &shown,
            "the folder is where the plugins are installed, or has it inside",
            "choose the folder of a plugin outside of it",
        ));
    }
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    let read = manifest::read_folder(&from, &name)?;
    let described = describe(&read.manifest);
    third_party_plugin_id(&read.manifest.id)?;
    let mut found = Found::default();
    found.folder(&from, &from, &shown)?;
    Ok(Package {
        id: read.manifest.id.clone(),
        name: described.name,
        author: read.manifest.author.clone(),
        version: read.manifest.version.clone(),
        from,
        requested: read.manifest.permissions.unwrap_or_default(),
        programs: described.programs,
        bytes: found.bytes,
        entries: found.entries,
    })
}

#[derive(Default)]
struct Found {
    entries: BTreeMap<PathBuf, Entry>,
    seen: usize,
    bytes: u64,
}

impl Found {
    fn folder(&mut self, root: &Path, folder: &Path, shown: &str) -> Result<(), ApiError> {
        let read = |error: io::Error| unreadable(shown, &error);
        for entry in fs::read_dir(folder).map_err(read)? {
            let path = entry.map_err(read)?.path();
            let name = path.file_name().unwrap_or_default();
            if LEFT_OUT.iter().any(|left_out| name == *left_out) {
                continue;
            }
            self.seen += 1;
            let metadata = fs::symlink_metadata(&path).map_err(read)?;
            if metadata.is_file() {
                self.bytes += metadata.len();
            }
            if self.seen > MOST_ENTRIES || self.bytes > MOST_BYTES {
                return Err(refused(
                    shown,
                    &format!(
                        "the folder has more than {MOST_ENTRIES} files or {} MB",
                        MOST_BYTES >> 20
                    ),
                    "choose the folder of the plugin alone, without what it is built from",
                ));
            }
            let relative = path.strip_prefix(root).unwrap_or(&path).to_owned();
            if metadata.is_dir() {
                self.folder(root, &path, shown)?;
            } else if metadata.is_symlink() {
                let target = fs::read_link(&path).map_err(read)?;
                // Its words, which the copy has too, and where it leads now: through another link it may lead out.
                let real = fs::canonicalize(&path).ok();
                let is_inside = real.is_some_and(|real| real.starts_with(root));
                if !is_inside || !stays_inside(&relative, &target) {
                    return Err(refused(
                        shown,
                        &format!(
                            "the link {} leads out of the folder or nowhere",
                            relative.display()
                        ),
                        "put the file itself into the folder of the plugin",
                    ));
                }
                self.entries.insert(relative, Entry::Link(target));
            } else if metadata.is_file() {
                let hash = Sha256::digest(content(&path).map_err(read)?).into();
                let mode = mode_of(&metadata);
                self.entries.insert(relative, Entry::File { hash, mode });
            } else {
                return Err(refused(
                    shown,
                    &format!("{} is a device or a pipe", relative.display()),
                    "take it out of the folder of the plugin",
                ));
            }
        }
        Ok(())
    }
}

/// Whether a link of the folder leads to something of the folder, by its words: the copy has the same link.
fn stays_inside(link: &Path, target: &Path) -> bool {
    let mut depth = link.components().count().saturating_sub(1);
    target.components().all(|part| match part {
        Component::Normal(_) => {
            depth += 1;
            true
        }
        Component::CurDir => true,
        Component::ParentDir => {
            let is_inside = depth > 0;
            depth = depth.saturating_sub(1);
            is_inside
        }
        Component::RootDir | Component::Prefix(_) => false,
    })
}

fn mode_of(metadata: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // Who may run it: the owner reads and writes their copy, nobody else writes.
        0o644 | (metadata.permissions().mode() & 0o111)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        0o644
    }
}

fn content(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Copies what was looked at into the folder of the global plugins; what is there under the same id goes to the Trash.
/// Returns the folder of the plugin. A write the system refused this process is done again whole
/// (docs/decisions/0114).
pub async fn copy(package: &Package, plugins: &Path) -> Result<PathBuf, ApiError> {
    let target = plugins.join(&package.id);
    let (copied, to, plugins) = (package.clone(), target.clone(), plugins.to_owned());
    let written = writes::write(
        &target,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || copy_now(&copied, &plugins, &to),
    );
    let written = written.await.map_err(|error| {
        ErrorCode::PluginNotInstalled.error(
            format!("plugin {}", package.id),
            format!("the plugin is not installed: {error}"),
            "a folder of the settings that can be written, and the files as they were",
            "install the plugin again",
        )
    });
    written.map(|()| target)
}

/// One try.
fn copy_now(package: &Package, plugins: &Path, target: &Path) -> io::Result<()> {
    writes::create_dir_all(plugins, None)?;
    // Beside the folder that is watched: on the same disk, so the rename is one step.
    let beside = plugins.parent().unwrap_or(plugins);
    let half = beside.join(format!(
        "{HALF_INSTALLED}{}-{}",
        package.id,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&half);
    let copied = copy_files(package, &half).and_then(|()| {
        if fs::symlink_metadata(target).is_ok() {
            writes::trash(target)?;
        }
        writes::rename_no_replace(&half, target)
    });
    if copied.is_err() {
        let _ = fs::remove_dir_all(&half);
    }
    copied
}

fn copy_files(package: &Package, half: &Path) -> io::Result<()> {
    writes::create_dir_all(half, None)?;
    for (relative, entry) in &package.entries {
        let (from, to) = (package.from.join(relative), half.join(relative));
        if let Some(folder) = to.parent() {
            writes::create_dir_all(folder, None)?;
        }
        match entry {
            #[cfg(unix)]
            Entry::Link(target) => writes::symlink(target, &to)?,
            #[cfg(not(unix))]
            Entry::Link(_) => {}
            Entry::File { hash, mode } => {
                // Not through a link that came meanwhile.
                let is_file = fs::symlink_metadata(&from)?.is_file();
                let bytes = if is_file { content(&from)? } else { Vec::new() };
                if !is_file || <[u8; 32]>::from(Sha256::digest(&bytes)) != *hash {
                    let changed = format!("{} changed meanwhile", relative.display());
                    return Err(io::Error::other(changed));
                }
                let mut file = writes::create_new(&to)?;
                file.write_all(&bytes)?;
                allow_to_run(&file, *mode)?;
            }
        }
    }
    Ok(())
}

fn allow_to_run(file: &fs::File, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (file, mode);
        Ok(())
    }
}

/// Moves the folder of an installed plugin to the Trash, whence the person takes it back in the Finder.
pub async fn remove(id: &str, folder: &Path) -> Result<(), ApiError> {
    let removed = folder.to_owned();
    let written = writes::write(
        folder,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || match fs::symlink_metadata(&removed) {
            // Gone already.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => writes::trash(&removed),
        },
    );
    written.await.map_err(|error| {
        ErrorCode::PluginNotRemoved.error(
            format!("plugin {id}"),
            format!("its folder did not go to the Trash, so it is where it was: {error}"),
            "a folder on a disk with the Trash of the system",
            "turn the plugin off, or delete its folder in the Finder",
        )
    })
}

fn unreadable(folder: &str, error: &io::Error) -> ApiError {
    refused(
        folder,
        &format!("the folder cannot be read: {error}"),
        "check that the folder and its files can be read",
    )
}

fn refused(folder: &str, why: &str, fix: &str) -> ApiError {
    ErrorCode::PluginNotInstalled.error(
        format!("folder {folder}"),
        format!("the plugin is not installed: {why}"),
        "a folder with plugin.toml and the files of one plugin",
        fix,
    )
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    use super::*;

    struct Place {
        _dir: tempfile::TempDir,
        from: PathBuf,
        plugins: PathBuf,
        trash: PathBuf,
    }

    fn write(file: PathBuf, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let from = root.join("downloads/some-plugin");
        write(
            from.join("plugin.toml"),
            "id = \"acme.one\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
             [permissions]\nsecrets = true\n",
        );
        write(from.join("strings/en.toml"), "name = \"One\"\n");
        write(from.join("bin/run.sh"), "echo one\n");
        write(from.join(".git/config"), "secret");
        write(from.join("bin/.DS_Store"), "x");
        fs::create_dir_all(root.join("trash")).unwrap();
        Place {
            plugins: root.join("config/plugins"),
            trash: root.join("trash"),
            from,
            _dir: dir,
        }
    }

    fn why(looked: Result<Package, ApiError>) -> String {
        let error = looked.expect_err("refused");
        assert_eq!(error.code, "plugin.not-installed", "{error:?}");
        error.message
    }

    /// PL-20, U17 (docs/decisions/0214): the folder is copied as it was looked at, under the id of the plugin, and what was
    /// there goes to the Trash; nothing is left beside. Another look says what changed.
    #[cfg(unix)]
    #[test]
    fn s7_pl20_a_folder_is_installed_whole_and_removed_into_the_trash() {
        use std::os::unix::fs::PermissionsExt as _;
        let place = place();
        let _trash = writes::trash_into(&place.trash);
        let run = place.from.join("bin/run.sh");
        fs::set_permissions(&run, fs::Permissions::from_mode(0o777)).unwrap();
        std::os::unix::fs::symlink("run.sh", place.from.join("bin/again.sh")).unwrap();
        let package = look(&place.from, &place.plugins).unwrap();
        assert_eq!((package.id.as_str(), package.files()), ("acme.one", 4));
        assert_eq!(package.name.as_deref(), Some("One"));
        assert!(package.requested.secrets);

        let folder = block_on(copy(&package, &place.plugins)).unwrap();
        assert_eq!(folder, place.plugins.join("acme.one"));
        let read = |path: &str| fs::read_to_string(folder.join(path)).unwrap();
        assert_eq!(read("bin/again.sh"), "echo one\n");
        let mode = fs::metadata(folder.join("bin/run.sh")).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        assert!(!folder.join(".git").exists() && !folder.join("bin/.DS_Store").exists());

        // Another version over it: the one that was there is in the Trash.
        write(run.clone(), "echo two\n");
        let newer = look(&place.from, &place.plugins).unwrap();
        block_on(copy(&newer, &place.plugins)).unwrap();
        assert_eq!(read("bin/run.sh"), "echo two\n");
        let trashed = || fs::read_dir(&place.trash).unwrap().count();
        assert_eq!(trashed(), 1);

        // Changed after the look: not what the person agreed to. What is installed stays.
        write(run, "echo three\n");
        let error = block_on(copy(&newer, &place.plugins)).unwrap_err();
        assert_eq!(error.code, "plugin.not-installed");
        assert!(error.message.contains("bin/run.sh changed"), "{error:?}");
        assert_eq!(read("bin/run.sh"), "echo two\n");
        let beside = fs::read_dir(place.plugins.parent().unwrap()).unwrap();
        assert_eq!(beside.count(), 1, "nothing half installed is left");

        block_on(remove("acme.one", &folder)).unwrap();
        assert!(!folder.exists());
        assert_eq!(trashed(), 2);
        block_on(remove("acme.one", &folder)).expect("it is gone already");
    }

    /// PL-20, SEC-1: what is no plugin, or reaches out of its folder, is not installed.
    #[cfg(unix)]
    #[test]
    fn s7_sec1_a_folder_that_reaches_out_is_not_installed() {
        let place = place();
        let link = place.from.join("bin/link");
        for (target, is_fine) in [
            ("/etc/passwd", false),
            ("../../outside", false),
            ("../bin/../../some-plugin/plugin.toml", false),
            ("../strings/en.toml", true),
            ("./run.sh", true),
        ] {
            let _ = fs::remove_file(&link);
            std::os::unix::fs::symlink(target, &link).unwrap();
            let looked = look(&place.from, &place.plugins);
            match is_fine {
                true => assert!(looked.is_ok(), "{target}: {looked:?}"),
                false => assert!(why(looked).contains("leads out"), "{target}"),
            }
        }
        fs::remove_file(&link).unwrap();
        // A link to a folder and a link through it: each stays inside by its words.
        let deep = place.from.join("bin/deep");
        std::os::unix::fs::symlink("..", &deep).unwrap();
        std::os::unix::fs::symlink("deep/../../some", &link).unwrap();
        let outside = place.from.ancestors().nth(2).unwrap();
        write(outside.join("some"), "of the person");
        assert!(why(look(&place.from, &place.plugins)).contains("leads out"));
        fs::remove_file(&link).unwrap();
        fs::remove_file(&deep).unwrap();
        let inside = place.from.join("plugins");
        assert!(why(look(&place.from, &inside)).contains("where the plugins"));
        let installed = place.plugins.join("acme.one");
        fs::create_dir_all(place.plugins.parent().unwrap()).unwrap();
        fs::create_dir_all(&place.plugins).unwrap();
        fs::rename(&place.from, &installed).unwrap();
        assert!(why(look(&installed, &place.plugins)).contains("where the plugins"));
        assert!(why(look(&place.from, &place.plugins)).contains("cannot be read"));
        // No manifest, and an id of the program.
        let error = look(&place.trash, &place.plugins).unwrap_err();
        assert_eq!(error.code, "plugin.missing-file");
        let reserved = place.trash.join("reserved");
        write(
            reserved.join("plugin.toml"),
            "id = \"ui.one\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n",
        );
        let error = look(&reserved, &place.plugins).unwrap_err();
        assert_eq!(error.code, "plugin.reserved-id");
    }
}
