//! The schemas of the files of data (L3, LG-062, docs/decisions/0207): where one is read from and who lets it come. A schema
//! of the project is a file of it; one with an address is taken from the directory of the program, and gets there from
//! the network only when the person lets it: for one file, or for all of them with the setting [`NETWORK`]. A project that
//! is not trusted never makes the program ask the network by itself.
//!
//! The disk and the network are asked on a thread of their own, which the window gives; it hears of what came.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde_json::Value as Json;

use super::{
    Tree,
    known::{self, CATALOG, Catalog},
    schema::{Library, join},
};
use crate::{
    SettingsLayer, SettingsStore,
    api::{Host, settings::Settings as _, values::Value},
    http::send::{self, Outgoing},
    write_whole,
};

/// Whether the schemas come from the network: [`ASK`], [`ALWAYS`] or [`NEVER`].
pub const NETWORK: &str = "data-files.schemas-from-the-network";
pub const ASK: &str = "ask";
pub const ALWAYS: &str = "always";
pub const NEVER: &str = "never";

/// The schemas that the person gives files: lines such as `config/*.json = ./schemas/config.json`.
pub const SCHEMAS: &str = "data-files.schemas";

/// Among the files of the program.
const DIRECTORY: &str = "schemas";
/// How many documents a schema has at most.
const MOST_DOCUMENTS: usize = 40;
const LONGEST: u64 = 16 * 1024 * 1024;
/// After this time a schema is asked for again when the network may be asked.
const OLD: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What is known of a schema.
#[derive(Clone)]
enum Kept {
    Reading,
    Read(Arc<Library>),
    /// It is not on this computer.
    Absent,
    /// It is there and cannot be used.
    Failed(Reason),
}

/// Why a schema did not come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The address is neither `https` nor of this computer.
    NotHttps,
    /// What the server answered instead of 200.
    Status(u16),
    /// The answer is no schema.
    NotASchema,
    /// In the words of `curl` or of the reader of JSON.
    Other(String),
}

#[derive(Default)]
struct Known {
    libraries: HashMap<String, Kept>,
    catalog: Option<Arc<Catalog>>,
    is_catalog_asked: bool,
    /// The open files whose schemas are not on this computer, with their addresses.
    wanted: BTreeMap<String, String>,
    /// The schemas of the open files, for the status bar.
    used: BTreeMap<String, String>,
    /// The files the person does not want to be asked about.
    put_off: BTreeSet<String>,
    /// Why the last schema a person asked for did not come, by its address.
    failed: Option<(String, Reason)>,
    /// Grows with whatever the window shows.
    version: u64,
}

struct Shared {
    host: Host,
    settings: SettingsStore,
    root: PathBuf,
    /// Of the schemas that came; `None`: the program has no place for files.
    directory: Option<PathBuf>,
    known: Mutex<Known>,
    aside: Aside,
    /// Something came: the open documents are looked at again, and the window is drawn.
    news: Box<dyn Fn(&Schemas) + Send + Sync>,
}

/// Runs a work on a thread that may wait.
pub type Aside = fn(Box<dyn FnOnce() + Send>);

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Schemas(Arc<Shared>);

/// Why there is no document of a schema.
enum Missing {
    NotHere,
    Wrong(Reason),
}

impl Schemas {
    pub fn new(
        host: Host,
        settings: SettingsStore,
        root: PathBuf,
        data: Option<PathBuf>,
        aside: Aside,
        news: impl Fn(&Self) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            host,
            settings,
            root,
            directory: data.map(|data| data.join(DIRECTORY)),
            known: Mutex::default(),
            aside,
            news: Box::new(news),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn version(&self) -> u64 {
        self.lock().version
    }

    /// The address of the schema a file waits for, when the person may let it come; with why it did not the last time.
    pub fn wanted(&self, path: &str) -> Option<(String, Option<Reason>)> {
        if self.network() == NEVER {
            return None;
        }
        let known = self.lock();
        let address = known
            .wanted
            .get(path)
            .filter(|_| !known.put_off.contains(path))?;
        let failed = known.failed.as_ref().filter(|(of, _)| of == address);
        Some((address.clone(), failed.map(|(_, reason)| reason.clone())))
    }

    pub fn put_off(&self, path: &str) {
        let mut known = self.lock();
        known.put_off.insert(path.to_owned());
        known.version += 1;
    }

    /// A project that says it in its own settings is not heard: only the person lets the network be asked.
    fn network(&self) -> String {
        let is_the_persons = self.0.settings.origin(NETWORK) == Ok(Some(SettingsLayer::User));
        match self.0.settings.get(NETWORK.into()) {
            Ok(Value::Text(how)) if is_the_persons => how,
            _ => ASK.to_owned(),
        }
    }

    /// Whether the program may ask the network without a word of the person about this file.
    fn asks_by_itself(&self) -> bool {
        self.network() == ALWAYS && self.0.host.project.is_trusted()
    }

    /// The address of the schema of a document of a file: the one it names itself, the one its name is known by, the one of
    /// the list. `named`: the one that a comment of YAML has.
    pub fn address_of(&self, path: &str, tree: &Tree, named: Option<&str>) -> Option<String> {
        if let Some(own) = known::mapped(&self.of_the_person(), path) {
            // From the root of the project.
            let root = format!("{}/", self.0.root.display());
            return (own != known::NONE).then(|| as_https(&join(&root, own)));
        }
        if let Some(own) = named.or_else(|| known::named_in(tree)) {
            let file = self.0.root.join(path);
            return Some(as_https(&join(&file.to_string_lossy(), own)));
        }
        if let Some(known) = known::of_file(path, tree) {
            return Some(known);
        }
        let catalog = self.catalog()?;
        catalog.of_file(path).map(as_https)
    }

    /// The schemas of the documents of a file. `None`: a document has none, or it is not here yet; the documents are looked
    /// at again once it is.
    pub fn for_file<'a>(
        &self,
        path: &str,
        documents: impl IntoIterator<Item = &'a Tree>,
        named: Option<&str>,
    ) -> Vec<Option<(String, Arc<Library>)>> {
        let documents = documents.into_iter();
        let addresses: Vec<Option<String>> = documents
            .map(|tree| self.address_of(path, tree, named))
            .collect();
        let mut known = self.lock();
        let used = addresses.iter().flatten().next();
        if known.used.get(path) != used {
            known.version += 1;
            match used {
                Some(address) => known.used.insert(path.to_owned(), address.clone()),
                None => known.used.remove(path),
            };
        }
        let mut found = Vec::with_capacity(addresses.len());
        let mut unread = BTreeSet::new();
        let mut wanted = None;
        for address in addresses {
            let Some(address) = address else {
                found.push(None);
                continue;
            };
            match known.libraries.get(&address) {
                Some(Kept::Read(library)) => {
                    let library = library.clone();
                    found.push(Some((address, library)));
                    continue;
                }
                // A file of the project that is not there comes from nowhere.
                Some(Kept::Absent | Kept::Failed(_)) if address.contains("://") => {
                    wanted.get_or_insert(address);
                }
                None => drop(unread.insert(address)),
                Some(_) => {}
            }
            found.push(None);
        }
        if known.wanted.get(path) != wanted.as_ref() {
            known.version += 1;
            match wanted {
                Some(address) => known.wanted.insert(path.to_owned(), address),
                None => known.wanted.remove(path),
            };
        }
        drop(known);
        for address in unread {
            self.start(address, self.asks_by_itself());
        }
        found
    }

    /// The lines of [`SCHEMAS`].
    pub fn of_the_person(&self) -> Vec<String> {
        match self.0.settings.get(SCHEMAS.into()) {
            Ok(Value::Texts(lines)) => lines,
            _ => Vec::new(),
        }
    }

    /// The schema of an open file, and whether it is here.
    pub fn of_an_open_file(&self, path: &str) -> Option<(String, bool)> {
        let known = self.lock();
        let address = known.used.get(path)?;
        let is_here = matches!(known.libraries.get(address), Some(Kept::Read(_)));
        Some((address.clone(), is_here))
    }

    /// The file is closed: nobody asks about it.
    pub fn closed(&self, path: &str) {
        let mut known = self.lock();
        known.wanted.remove(path);
        known.used.remove(path);
    }

    /// The person lets the schema come from the network.
    pub fn download(&self, address: String) {
        self.lock().failed = None;
        self.start(address, true);
    }

    /// The setting changed: what was not here may come now.
    pub fn follow_the_setting(&self) {
        let mut known = self.lock();
        known
            .libraries
            .retain(|_, kept| matches!(kept, Kept::Reading | Kept::Read(_)));
        known.is_catalog_asked = known.catalog.is_some();
        known.version += 1;
        drop(known);
        (self.0.news)(self);
    }

    /// Files of the project changed: the schemas among them are read again.
    pub fn changed<'a>(&self, paths: impl Iterator<Item = &'a str>) {
        let files: Vec<String> = paths
            .map(|path| self.0.root.join(path).to_string_lossy().into_owned())
            .collect();
        let mut known = self.lock();
        let before = known.libraries.len();
        known.libraries.retain(|address, kept| {
            let has = |file: &String| match kept {
                Kept::Read(library) => library.has(file),
                _ => address == file,
            };
            !files.iter().any(has)
        });
        let is_changed = known.libraries.len() != before;
        drop(known);
        if is_changed {
            (self.0.news)(self);
        }
    }

    /// The list of the Schema Store, once it is on this computer or may come.
    fn catalog(&self) -> Option<Arc<Catalog>> {
        let mut known = self.lock();
        if known.catalog.is_some() || known.is_catalog_asked {
            return known.catalog.clone();
        }
        known.is_catalog_asked = true;
        drop(known);
        let may_ask = self.asks_by_itself();
        let own = self.clone();
        (self.0.aside)(Box::new(move || {
            if let Ok(document) = own.document(CATALOG, may_ask) {
                own.lock().catalog = Some(Arc::new(Catalog::read(&document)));
                own.is_news();
            }
        }));
        None
    }

    fn start(&self, address: String, may_ask: bool) {
        self.lock().libraries.insert(address.clone(), Kept::Reading);
        let own = self.clone();
        (self.0.aside)(Box::new(move || {
            let kept = match own.library(&address, may_ask) {
                Ok(library) => Kept::Read(Arc::new(library)),
                Err(Missing::NotHere) => Kept::Absent,
                Err(Missing::Wrong(reason)) => Kept::Failed(reason),
            };
            let mut known = own.lock();
            if let Kept::Failed(reason) = &kept {
                known.failed = Some((address.clone(), reason.clone()));
            }
            known.libraries.insert(address, kept);
            drop(known);
            own.is_news();
        }));
    }

    fn is_news(&self) {
        self.lock().version += 1;
        (self.0.news)(self);
    }

    /// The schema with the documents it refers to. One that is missing among them says nothing: the rest works.
    fn library(&self, address: &str, may_ask: bool) -> Result<Library, Missing> {
        let mut library = Library::default();
        library.add(address, self.document(address, may_ask)?);
        let mut missing = BTreeSet::new();
        for _ in 0..MOST_DOCUMENTS {
            let mut needed = library.needs().into_iter();
            let Some(next) = needed.find(|address| !missing.contains(address)) else {
                break;
            };
            match self.document(&next, may_ask) {
                Ok(document) => library.add(&next, document),
                Err(_) => drop(missing.insert(next)),
            }
        }
        Ok(library)
    }

    fn document(&self, address: &str, may_ask: bool) -> Result<Arc<Json>, Missing> {
        let address = address.split('#').next().unwrap_or(address);
        if !address.contains("://") {
            return read(Path::new(address));
        }
        let place = self.0.directory.as_ref();
        let place = place.map(|directory| directory.join(file_name(address)));
        let Some(place) = place else {
            return Err(Missing::NotHere);
        };
        let changed = fs::metadata(&place).and_then(|metadata| metadata.modified());
        let age = changed
            .ok()
            .map(|changed| changed.elapsed().unwrap_or_default());
        let is_fresh = age.is_some_and(|age| age < OLD);
        if is_fresh || !may_ask {
            return read(&place);
        }
        match self.fetch(address, &place) {
            Ok(document) => Ok(document),
            // An old one is better than none.
            Err(_) if age.is_some() => read(&place),
            Err(reason) => Err(Missing::Wrong(reason)),
        }
    }

    /// Asks the network and keeps the answer.
    fn fetch(&self, address: &str, place: &Path) -> Result<Arc<Json>, Reason> {
        if !may_be_asked(address) {
            return Err(Reason::NotHttps);
        }
        let program = send::curl(Some(&self.0.root)).map_err(Reason::Other)?;
        let request = Outgoing {
            method: "GET".into(),
            address: address.to_owned(),
            headers: vec![(
                "Accept".into(),
                "application/schema+json, application/json".into(),
            )],
            ..Outgoing::default()
        };
        let answer = send::send(&program, &request, &std::env::temp_dir(), &|| false);
        let answer = answer.map_err(Reason::Other)?;
        if answer.status != 200 {
            return Err(Reason::Status(answer.status));
        }
        if let Some(reason) = answer.broken {
            return Err(Reason::Other(reason));
        }
        let document = serde_json::from_slice::<Json>(&answer.body).ok();
        let document = document.filter(|document| document.is_object());
        let document = document.ok_or(Reason::NotASchema)?;
        // Without it the schema is asked for the next time again.
        let _ = write_whole(place, &place.with_extension("partial"), &answer.body);
        Ok(Arc::new(document))
    }
}

fn read(path: &Path) -> Result<Arc<Json>, Missing> {
    let length = fs::metadata(path).map_err(|_| Missing::NotHere)?.len();
    let bytes = match length <= LONGEST {
        true => fs::read(path).map_err(|_| Missing::NotHere)?,
        false => return Err(Missing::NotHere),
    };
    let document = serde_json::from_slice(&bytes);
    document
        .map(Arc::new)
        .map_err(|error| Missing::Wrong(Reason::Other(error.to_string())))
}

/// The old addresses of the Schema Store have no `s`.
fn as_https(address: &str) -> String {
    match address.strip_prefix("http://") {
        Some(rest) if !is_of_this_computer(rest) => format!("https://{rest}"),
        _ => address.to_owned(),
    }
}

fn is_of_this_computer(rest: &str) -> bool {
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    matches!(host, "localhost" | "127.0.0.1")
}

fn may_be_asked(address: &str) -> bool {
    address.starts_with("https://")
        || address
            .strip_prefix("http://")
            .is_some_and(is_of_this_computer)
}

/// The host of an address, for a person who lets it be asked.
pub fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

/// The name of the file of an address: what a person can read of it, and a number, since two of them may read the same.
fn file_name(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let of_a_name = |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '.' | '-');
    let name = rest
        .chars()
        .map(|sign| if of_a_name(sign) { sign } else { '_' });
    let name: String = name.take(120).collect();
    let mut hasher = DefaultHasher::new();
    address.hash(&mut hasher);
    format!("{name}-{:016x}.json", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l3_sec2_the_addresses_of_the_network() {
        assert_eq!(
            as_https("http://json.schemastore.org/a"),
            "https://json.schemastore.org/a"
        );
        assert_eq!(as_https("http://127.0.0.1:80/a"), "http://127.0.0.1:80/a");
        assert!(may_be_asked("https://a.b/c") && may_be_asked("http://localhost:1/a"));
        assert!(!may_be_asked("http://a.b/c") && !may_be_asked("ftp://a.b") && !may_be_asked("/a"));
        assert!(!may_be_asked("http://localhost.evil/a"));
        assert_eq!(host_of("https://a.b/c/d"), "a.b");
        let name = file_name("https://a.b/c d/e.json");
        assert!(
            name.starts_with("a.b_c_d_e.json-") && name.ends_with(".json"),
            "{name}"
        );
        assert_ne!(file_name("https://a.b/c_d"), file_name("https://a.b/c/d"));
        assert!(!file_name("https://a.b/../../x").contains('/'));
    }
}
