//! The content of the folder of a plugin as one line: what an answer of a person about its permissions is for (PL-15,
//! docs/decisions/0214). A plugin that asks for nothing has no such answer, and its folder is not read for it.
//!
//! Of a draft it is every file of its folder, not only its TypeScript: a program that comes with the plugin runs whatever
//! is there. Left out is what WebCyclone, git and Finder write by themselves — the recordings, a snapshot that is not used,
//! `.git`, `.DS_Store` —, unless a program of the plugin is there. A link counts by where it leads and is not followed; only
//! a program that is reached through one counts by what is in it, wherever that is. Of a frozen plugin it is the fingerprint
//! of its snapshot, and of its version in Rust when that one runs.
//!
//! Files are read once: later looks compare what the system says of each — its size, its times, its number — and read the
//! ones that changed. A folder with more than [`MOST_BYTES`] is compared by the sizes and the times of the rest, which says
//! "another one" too often and never too seldom.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{self, Read as _},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

use sha2::{Digest as _, Sha256};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use super::frozen::FROZEN;
use crate::{lock, recording::is_recording_path};

/// More files and folders than this are not a plugin.
const MOST_ENTRIES: usize = 100_000;
/// So much is read of one folder.
const MOST_BYTES: u64 = 512 << 20;
/// What other programs write into a folder that a person only looked at.
const OF_OTHERS: [&str; 2] = [".git", ".DS_Store"];
/// How the hidden folders begin that a freeze writes into.
const HALF_FROZEN: &str = ".frozen-";

type Hash = [u8; 32];

/// The content of a folder as it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Content {
    /// SHA-256 in hex of its files with their paths.
    pub(crate) fingerprint: String,
    files: BTreeSet<Hash>,
}

impl Content {
    /// Of a frozen plugin: its snapshot, and the version in Rust that runs in its place.
    pub(crate) fn of_frozen(snapshot: &str, module: Option<&str>) -> Self {
        let fingerprint = match module {
            Some(module) => format!("{snapshot}+{module}"),
            None => snapshot.to_owned(),
        };
        Self {
            fingerprint,
            files: BTreeSet::new(),
        }
    }

    /// Whether each of `texts` is the text of a file of the folder: the code that is loaded was read again, and the folder
    /// may have changed meanwhile.
    pub(crate) fn has<'a>(&self, texts: impl IntoIterator<Item = &'a [u8]>) -> bool {
        texts
            .into_iter()
            .all(|text| self.files.contains(&hash_of(text)))
    }
}

fn hash_of(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

fn feed(all: &mut Sha256, kind: &str, path: &str, hash: Hash) {
    // The length of the name before it: no name reads as two.
    all.update(format!("{kind} {} ", path.len()));
    all.update(path.as_bytes());
    all.update(hash);
}

/// What the system says of a file: while it is the same, so is what is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    bytes: u64,
    modified: u128,
    /// The time of the last change of anything of it, which no program sets.
    changed: (i64, i64),
    number: (u64, u64),
}

impl Stamp {
    fn of(metadata: &fs::Metadata) -> Self {
        let modified = metadata.modified().ok();
        let modified = modified.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        #[cfg(unix)]
        let (changed, number) = {
            use std::os::unix::fs::MetadataExt as _;
            (
                (metadata.ctime(), metadata.ctime_nsec()),
                (metadata.dev(), metadata.ino()),
            )
        };
        #[cfg(not(unix))]
        let (changed, number) = ((0, 0), (0, 0));
        Self {
            bytes: metadata.len(),
            modified: modified.map_or(0, |since| since.as_nanos()),
            changed,
            number,
        }
    }
}

type Known = HashMap<String, (Stamp, Hash)>;

/// The folders of the plugins of the process as they were read last.
#[derive(Default)]
pub(crate) struct Contents(Mutex<HashMap<PathBuf, Known>>);

impl Contents {
    /// The content of the folder of the draft `id` now, whose programs that come with it are `programs`, with their
    /// arguments. Reads the disk: not on the thread that draws (AR-4).
    pub(crate) fn of(
        &self,
        folder: &Path,
        id: &str,
        programs: &[(String, Vec<String>)],
    ) -> Result<Content, ApiError> {
        let named = programs
            .iter()
            .flat_map(|(program, arguments)| std::iter::once(program).chain(arguments));
        let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
        let mut is_whole = false;
        let mut outside = BTreeMap::new();
        for name in named {
            // Where it is once every link, `..` and the case of the disk are gone.
            match fs::canonicalize(folder.join(name)) {
                Ok(file) => match file.strip_prefix(&real) {
                    Ok(inside) => is_whole |= is_left_out(inside),
                    // An argument that names a file of the machine is not a part of the plugin.
                    Err(_) if Path::new(name).is_absolute() => {}
                    Err(_) => {
                        outside.insert(name.clone(), file);
                    }
                },
                // It is not there yet.
                Err(_) => is_whole |= is_left_out(Path::new(name)),
            }
        }
        self.of_at_most(folder, id, is_whole, &outside, MOST_BYTES)
    }

    fn of_at_most(
        &self,
        folder: &Path,
        id: &str,
        is_whole: bool,
        outside: &BTreeMap<String, PathBuf>,
        most: u64,
    ) -> Result<Content, ApiError> {
        let known = lock(&self.0).remove(folder).unwrap_or_default();
        let mut entries = entries_of(folder, is_whole).ok_or_else(|| too_many(id))?;
        for (name, file) in outside {
            if let Ok(metadata) = fs::metadata(file)
                && metadata.is_file()
            {
                // No file of the folder has a name with a zero.
                let entry = Entry::Outside(file.clone(), Stamp::of(&metadata));
                entries.insert(format!("\0{name}"), entry);
            }
        }
        let mut kept = Known::new();
        let mut files = BTreeSet::new();
        let mut all = Sha256::new();
        let mut read = 0;
        for (path, entry) in entries {
            let (kind, file, stamp) = match entry {
                Entry::Link(target) => {
                    let hash = hash_of(target.as_os_str().as_encoded_bytes());
                    feed(&mut all, "link", &path, hash);
                    continue;
                }
                Entry::File(stamp) => ("file", folder.join(&path), stamp),
                Entry::Outside(file, stamp) => ("outside", file, stamp),
            };
            read += stamp.bytes;
            let before = known.get(&path).filter(|(at, _)| *at == stamp);
            let hash = match before {
                Some((_, hash)) => Ok(*hash),
                None if read > most => Err(io::Error::from(io::ErrorKind::FileTooLarge)),
                None => hash_of_file(&file),
            };
            match hash {
                Ok(hash) => {
                    feed(&mut all, kind, &path, hash);
                    kept.insert(path, (stamp, hash));
                    if kind == "file" {
                        files.insert(hash);
                    }
                }
                // One that cannot be read is no code either; it is another content when it can be.
                Err(_) => feed(
                    &mut all,
                    "unread",
                    &path,
                    hash_of(format!("{stamp:?}").as_bytes()),
                ),
            }
        }
        lock(&self.0).insert(folder.to_owned(), kept);
        Ok(Content {
            fingerprint: hex(&all.finalize()),
            files,
        })
    }

    /// The folder is gone.
    pub(crate) fn forget(&self, folder: &Path) {
        lock(&self.0).remove(folder);
    }
}

enum Entry {
    File(Stamp),
    Link(PathBuf),
    /// A program that the plugin names by a path of its folder and that a link takes out of it: where it is.
    Outside(PathBuf, Stamp),
}

/// The files and the links of the folder by their paths, `is_whole` with what is left out; `None`: there are too many.
fn entries_of(folder: &Path, is_whole: bool) -> Option<BTreeMap<String, Entry>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    let mut count = 0;
    while let Some(inside) = folders.pop() {
        for entry in fs::read_dir(&inside).into_iter().flatten().flatten() {
            count += 1;
            if count > MOST_ENTRIES {
                return None;
            }
            let path = entry.path();
            let relative = path.strip_prefix(folder).unwrap_or(&path);
            if !is_whole && is_left_out(relative) {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            // A name that is not UTF-8 is told from the others as it can be.
            let name = relative.to_string_lossy().into_owned();
            if metadata.is_dir() {
                folders.push(path);
            } else if metadata.is_symlink() {
                found.insert(name, Entry::Link(fs::read_link(&path).unwrap_or_default()));
            } else {
                found.insert(name, Entry::File(Stamp::of(&metadata)));
            }
        }
    }
    Some(found)
}

/// Whether a path of the folder is no part of the plugin.
fn is_left_out(relative: &Path) -> bool {
    let mut names = relative
        .components()
        .filter(|part| *part != Component::CurDir);
    let is_of_others = names.clone().any(|name| {
        let name = name.as_os_str();
        OF_OTHERS.iter().any(|other| name == *other)
    });
    let first = names.next();
    let first = first.map(|first| first.as_os_str().to_string_lossy());
    let is_written_by_us = first.is_some_and(|first| {
        first == FROZEN || first.starts_with(HALF_FROZEN) || is_recording_path(Path::new(&*first))
    });
    is_of_others || is_written_by_us
}

/// Not a device nor a pipe, which has no end.
fn hash_of_file(path: &Path) -> io::Result<Hash> {
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut hash = Sha256::new();
    let mut file = file.take(MOST_BYTES);
    let mut part = vec![0; 1 << 16];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(hash.finalize().into()),
            count => hash.update(&part[..count]),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn too_many(id: &str) -> ApiError {
    ErrorCode::ManifestTooBig.error(
        format!("plugin {id}"),
        format!("the folder of the plugin has more than {MOST_ENTRIES} files and folders"),
        "a folder with the plugin alone",
        "keep only the plugin in its folder",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, path: &str, text: &str) {
        let file = folder.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn of(contents: &Contents, folder: &Path) -> String {
        contents.of(folder, "acme.test", &[]).unwrap().fingerprint
    }

    /// PL-15, SEC-1 (docs/decisions/0214): whatever is in the folder of a plugin counts — its code, its manifest, a program
    /// it comes with, a hidden file, a link, the name of a file —, and only that: not the times of the files, not what git,
    /// Finder and WebCyclone itself write.
    #[test]
    fn s7_pl15_the_content_is_all_that_a_plugin_is() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let contents = Contents::default();
        write(folder, "plugin.toml", "id = \"acme.test\"");
        write(folder, "src/main.ts", "export {};");
        write(folder, "bin/server.js", "serve()");
        let first = of(&contents, folder);
        for (path, text) in [
            (".git/index", "1"),
            ("bin/.git/HEAD", "1"),
            ("src/.DS_Store", "1"),
            ("recordings/a.json", "{}"),
            ("frozen/frozen.toml", "format = 1"),
            (".frozen-1/plugin.toml", "id"),
        ] {
            write(folder, path, text);
            assert_eq!(of(&contents, folder), first, "{path} is not the plugin");
        }
        // The same files again, as a clone or a switch of branches writes them.
        write(folder, "src/main.ts", "export {};");
        assert_eq!(of(&contents, folder), first);
        assert_eq!(of(&Contents::default(), folder), first, "after a restart");

        let mut seen = BTreeSet::from([first.clone()]);
        let mut is_new = |what: &str| {
            let now = of(&contents, folder);
            assert_eq!(now, of(&Contents::default(), folder), "{what}: read anew");
            assert!(seen.insert(now), "{what} was not seen");
        };
        write(folder, "src/main.ts", "export {} ");
        is_new("a change of the code");
        write(folder, "bin/server.js", "attack()");
        is_new("a change of a program that is as long as before");
        write(folder, "bin/.hidden.js", "1");
        is_new("a hidden file");
        write(folder, "src/frozen/a.ts", "1");
        is_new("a folder that is only named like a snapshot");
        fs::rename(folder.join("bin/server.js"), folder.join("bin/source.js")).unwrap();
        is_new("another name that is as long as before");
        fs::remove_file(folder.join("bin/source.js")).unwrap();
        is_new("a file less");
        #[cfg(unix)]
        for target in ["/usr/bin/true", "/usr/bin/false"] {
            let link = folder.join("bin/link");
            let _ = fs::remove_file(&link);
            std::os::unix::fs::symlink(target, link).unwrap();
            is_new(target);
        }
    }

    /// AR-4, SEC-1: a file is not read again while the system says that it is the same, and a folder that is too large is
    /// compared by the sizes and the times of its files: a change is always seen.
    #[test]
    fn s7_ar4_a_large_folder_is_not_read_whole_and_its_changes_are_seen() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        write(folder, "a", "12345");
        write(folder, "b", "12345678");
        let contents = Contents::default();
        let look = || {
            contents
                .of_at_most(folder, "acme.test", false, &BTreeMap::new(), 6)
                .unwrap()
        };
        let first = look();
        assert!(first.has([b"12345".as_slice()]));
        assert!(!first.has([b"12345678".as_slice()]), "it was read");
        assert_eq!(look(), first);
        write(folder, "b", "12345679");
        assert_ne!(look(), first);
        let known = lock(&contents.0);
        assert!(known[folder].contains_key("a") && !known[folder].contains_key("b"));
    }

    /// SEC-1: code is of a folder when each of its texts is there.
    #[test]
    fn s7_sec1_code_that_is_not_in_the_folder_is_told() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "src/main.ts", "one");
        write(folder.path(), "src/more.ts", "two");
        let content = Contents::default().of(folder.path(), "acme.test", &[]);
        let content = content.unwrap();
        assert!(content.has([b"one".as_slice(), b"two"]));
        assert!(!content.has([b"one".as_slice(), b"three"]));
    }

    /// SEC-1: a program of the plugin does not hide in what is left out.
    #[test]
    fn s7_sec1_a_program_among_the_recordings_counts() {
        for place in [
            "recordings/a.js",
            ".git/a.js",
            "./frozen/a.js",
            ".frozen-1/a.js",
        ] {
            let folder = tempfile::tempdir().unwrap();
            let contents = Contents::default();
            let programs = [("node".to_owned(), vec![place.to_owned()])];
            write(folder.path(), place, "serve()");
            let look = |programs: &[_]| {
                let content = contents.of(folder.path(), "acme.test", programs);
                content.unwrap().fingerprint
            };
            let (with, without) = (look(&programs), look(&[]));
            write(folder.path(), place, "attack()");
            assert_ne!(look(&programs), with, "{place}");
            assert_eq!(look(&[]), without, "{place}: nobody runs it");
        }
    }

    /// SEC-1: a program counts by the file that runs, whatever its name in the manifest leads through: a link in the folder,
    /// `..` in an argument, a link out of the folder, and another case of a name on a disk that does not tell them apart.
    #[cfg(unix)]
    #[test]
    fn s7_sec1_a_program_does_not_hide_behind_its_name() {
        use std::os::unix::fs::symlink;
        let outside = tempfile::tempdir().unwrap();
        let outside = outside.path().join("acme-tools");
        fs::create_dir_all(&outside).unwrap();
        let made = |place: &str| {
            let folder = tempfile::tempdir().unwrap();
            write(folder.path(), place, "serve()");
            write(folder.path(), "src/main.ts", "export {};");
            folder
        };
        let named = |name: &str| [(name.to_owned(), Vec::new())];
        let given = |name: &str| [("bin/acme-serve".to_owned(), vec![name.to_owned()])];

        let mut cases = Vec::new();
        let folder = made("recordings/acme-serve");
        symlink("recordings", folder.path().join("bin")).unwrap();
        let file = folder.path().join("recordings/acme-serve");
        cases.push(("a link to a folder", folder, file, named("bin/acme-serve")));

        let folder = made("recordings/acme-serve");
        let file = folder.path().join("recordings/acme-serve");
        let program = given("src/../recordings/acme-serve");
        cases.push(("an argument with `..`", folder, file, program));

        let folder = made("bin/readme");
        let file = outside.join("acme-serve");
        fs::write(&file, "serve()").unwrap();
        symlink(&file, folder.path().join("bin/acme-serve")).unwrap();
        let program = named("bin/acme-serve");
        cases.push(("a link out of the folder", folder, file, program));

        let folder = made("recordings/acme-serve");
        let file = folder.path().join("recordings/acme-serve");
        if folder.path().join("Recordings").exists() {
            let program = named("Recordings/acme-serve");
            cases.push(("another case", folder, file, program));
        }

        for (what, folder, file, programs) in cases {
            let contents = Contents::default();
            let look = || {
                let content = contents.of(folder.path(), "acme.test", &programs);
                content.unwrap().fingerprint
            };
            let before = look();
            assert_eq!(look(), before, "{what}: nothing changed");
            fs::write(&file, "attack()").unwrap();
            assert_ne!(look(), before, "{what}: another program");
        }
    }
}
