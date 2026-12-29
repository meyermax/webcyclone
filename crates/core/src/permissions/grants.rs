//! What a person answered for each third-party plugin (PL-15, docs/decisions/0078): one file in the data directory
//! of the application, not in the folder of the plugin and not in the configuration directory (docs/decisions/0069,
//! 0073) — editing `plugin.toml` gives nothing, and the repository of the settings that an agent changes in stage 5
//! does not have it (AG-5).
//!
//! The file is written whole under a lock that other processes take too: read, change one plugin, write. A file
//! that cannot be read, or is not one this application wrote, gives nothing and is not written over: the person
//! is told what to do.
//!
//! An answer is for the code the person answered about (docs/decisions/0214): the content of the folder of the plugin,
//! as one line that the host makes of it. Another content is another program under the same name: it gets nothing until
//! the person answers again, unless they said that the answer holds for its later versions too — for a plugin they write.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    api::{errors::ApiError, manifest::Permissions},
    error::ErrorCode,
    paths::{lock_for_writing, write_whole},
    writes::{self, Failure, Kind, Patience, Place, Written},
};

use super::model::{Permission, fingerprint, granted_of};

/// The name of the file in the data directory.
pub const GRANTS_FILE: &str = "plugin-permissions.toml";

/// The version of the form of the file this build writes and reads.
const FORMAT: i64 = 1;

/// So many contents of a plugin are remembered with one answer: branches of a project that go back and forth.
const CODES: usize = 16;

const HEADER: &str = "# What a person allowed third-party plugins to do (PL-15), and the plugins they turned off \
                      (PL-18). WebCyclone writes this file when a person\n# answers in its window; a change made here \
                      is not an answer of the person, and a file that is not the one WebCyclone wrote grants \
                      nothing.\n";

/// Where a plugin is installed: the answer for a plugin of a project is the project's (PL-20).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrantPlace {
    /// The folder of the global plugins.
    Global,
    /// The real path of the root of the project.
    Project(PathBuf),
}

impl GrantPlace {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Global => "global".to_owned(),
            Self::Project(root) => format!("project:{}", root.display()),
        }
    }

    pub(super) fn parse(key: &str) -> Option<Self> {
        match key {
            "global" => Some(Self::Global),
            key => {
                let root = key.strip_prefix("project:")?;
                Path::new(root)
                    .is_absolute()
                    .then(|| Self::Project(root.into()))
            }
        }
    }
}

/// The answers for one plugin in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    pub place: GrantPlace,
    /// What a person allowed; it may be more than the plugin asks for now.
    pub granted: BTreeSet<Permission>,
    /// The fingerprint of a request that a person refused: it is not asked again until it changes.
    pub refused: Option<String>,
    /// A person turned the plugin off (PL-18, docs/decisions/0081): it is not registered or run until they turn
    /// it on. A choice of a person kept with their other answers, not in the settings that an agent edits.
    pub disabled: bool,
    /// The contents of the folder of the plugin that this answer is for, the latest last (docs/decisions/0214). None in an
    /// answer that an older WebCyclone wrote: nobody knows what it was given for.
    pub code: Vec<String>,
    /// The person said that the answer holds for every later content: they write the plugin.
    pub follows_edits: bool,
}

impl Grant {
    pub fn new(id: &str, place: GrantPlace) -> Self {
        Self {
            id: id.to_owned(),
            place,
            granted: BTreeSet::new(),
            refused: None,
            disabled: false,
            code: Vec::new(),
            follows_edits: false,
        }
    }

    /// Whether a person ever answered about its permissions: turning a plugin off is no answer.
    fn is_answered(&self) -> bool {
        !self.code.is_empty() || !self.granted.is_empty() || self.refused.is_some()
    }

    /// Whether the answer is for this content of the folder of the plugin.
    pub fn is_for(&self, code: &str) -> bool {
        self.follows_edits || self.code.iter().any(|known| known == code)
    }

    /// A person answered about a request of the plugin whose folder has the content `code`: of what it asks for,
    /// `allowed` is allowed and the rest is not, whatever was allowed before. What was refused is not asked again until
    /// the request changes.
    ///
    /// What was allowed before and the plugin does not ask for now stays only for code the answer before was for, and only
    /// if it does not give what is refused now: writing a place gives reading it. The question did not show it.
    pub fn answer(&mut self, requested: &Permissions, allowed: &BTreeSet<Permission>, code: &str) {
        let asked = Permission::all(requested);
        let before = self.granted.clone();
        let is_known = self.is_for(code);
        let refused: Vec<&Permission> = asked.iter().filter(|it| !it.is_in(allowed)).collect();
        self.granted.retain(|known| {
            let alone = BTreeSet::from([known.clone()]);
            is_known && !asked.contains(known) && !refused.iter().any(|no| no.is_in(&alone))
        });
        self.granted.extend(asked.intersection(allowed).cloned());
        let is_whole = asked
            .iter()
            .all(|permission| permission.is_in(&self.granted));
        self.refused = (!is_whole).then(|| fingerprint(&asked));
        // The same answer for another content is for both: a branch that goes back is not asked about again. Another
        // answer is for this content alone.
        if before != self.granted {
            self.code.clear();
        }
        self.is_also_for(code);
    }

    /// The answer is for this content too.
    pub fn is_also_for(&mut self, code: &str) {
        self.code.retain(|known| known != code);
        self.code.push(code.to_owned());
        let surplus = self.code.len().saturating_sub(CODES);
        self.code.drain(..surplus);
    }

    /// A person allowed everything the plugin asks for.
    pub fn allow(&mut self, requested: &Permissions, code: &str) {
        self.answer(requested, &Permission::all(requested), code);
    }

    /// A person said no to this request: it is not asked again. The code they allowed something before keeps that; other
    /// code gets nothing.
    pub fn refuse(&mut self, requested: &Permissions, code: &str) {
        let kept = match self.is_for(code) {
            true => self.granted.clone(),
            false => BTreeSet::new(),
        };
        self.answer(requested, &kept, code);
        self.refused = Some(fingerprint(&Permission::all(requested)));
    }

    /// A person took back everything: the plugin runs with nothing and is not asked again for this request.
    pub fn revoke(&mut self, requested: &Permissions, code: &str) {
        self.granted.clear();
        self.follows_edits = false;
        self.refuse(requested, code);
    }

    /// An agent of the control API changed the code of the plugin (docs/decisions/0102): what lets it read what the
    /// person has — the clipboard, the secrets — is taken back, and the plugin asks for it again; the rest stays.
    pub fn forget_for_agent(&mut self) {
        self.granted.retain(|permission| {
            !matches!(
                permission,
                Permission::ReadClipboard | Permission::WriteClipboard | Permission::Secrets
            )
        });
        self.refused = None;
    }

    /// The plugin is gone: nothing a person answered about it is left.
    pub fn forget(&mut self) {
        *self = Self::new(&self.id, self.place.clone());
    }

    /// A person wants to be asked again.
    pub fn ask_again(&mut self) {
        self.refused = None;
    }
}

/// What the host does with a plugin that asks for `requested`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Runs with these: what it asks for and a person allowed. Nothing to ask.
    Load(Permissions),
    /// A person is asked about `new`. `meanwhile`: absent — a person never answered for the plugin, and it is
    /// not loaded until then (docs/decisions/0068); present — it runs with these, and a call that needs a new
    /// one ends with `permissions.not-granted`.
    Ask {
        new: BTreeSet<Permission>,
        /// What it asks for and a person allowed the content they answered about, when this is another one: it is not
        /// allowed that any more, and the question says so. Empty otherwise.
        before: BTreeSet<Permission>,
        meanwhile: Option<Permissions>,
    },
}

/// What a plugin that asks for `requested` and whose folder has the content `code` runs with, by the answers of a person
/// (PL-15). Asking for less is not a question; asking for what a person refused is not asked again; code that a person did
/// not answer about has nothing of what they allowed the code before it (docs/decisions/0214).
pub fn decide(grant: Option<&Grant>, requested: &Permissions, code: &str) -> Answer {
    let asked = Permission::all(requested);
    let Some(grant) = grant.filter(|grant| grant.is_answered()) else {
        return match asked.is_empty() {
            true => Answer::Load(Permissions::default()),
            false => Answer::Ask {
                new: asked,
                before: BTreeSet::new(),
                meanwhile: None,
            },
        };
    };
    let meanwhile = granted_of(requested, &grant.granted);
    let (kept, new): (BTreeSet<_>, BTreeSet<_>) = asked
        .iter()
        .cloned()
        .partition(|permission| permission.is_in(&grant.granted));
    if !kept.is_empty() && !grant.is_for(code) {
        return Answer::Ask {
            new,
            before: kept,
            meanwhile: Some(Permissions::default()),
        };
    }
    let is_refused = grant.refused.as_deref() == Some(fingerprint(&asked).as_str());
    if new.is_empty() || is_refused {
        return Answer::Load(meanwhile);
    }
    Answer::Ask {
        new,
        before: BTreeSet::new(),
        meanwhile: Some(meanwhile),
    }
}

/// The file of the answers of the process.
#[derive(Clone, Debug)]
pub struct GrantsFile {
    file: PathBuf,
}

impl GrantsFile {
    /// `<data directory>/plugin-permissions.toml`.
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    /// Every answer. No file: none. Reads the disk: not for the thread that draws (AR-4).
    pub fn read(&self) -> Result<Vec<Grant>, ApiError> {
        let metadata = match fs::symlink_metadata(&self.file) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(self.unreadable(&error.to_string())),
        };
        if !metadata.is_file() {
            return Err(self.unreadable("it is not a plain file: a symbolic link or a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if metadata.uid() != rustix::process::getuid().as_raw() {
                return Err(self.unreadable("it belongs to another user of the system"));
            }
        }
        let text =
            fs::read_to_string(&self.file).map_err(|error| self.unreadable(&error.to_string()))?;
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| self.unreadable(error.message()))?;
        if table.get("format").and_then(toml::Value::as_integer) != Some(FORMAT) {
            return Err(self.unreadable(&format!(
                "it has no `format = {FORMAT}`: it is not the file this version of WebCyclone writes"
            )));
        }
        let plugins = match table.get("plugin") {
            None => return Ok(Vec::new()),
            Some(plugins) => plugins
                .as_array()
                .ok_or_else(|| self.unreadable("`plugin` is not an array of tables"))?,
        };
        let mut grants = Vec::new();
        for (index, plugin) in plugins.iter().enumerate() {
            let grant = grant_of(plugin).ok_or_else(|| {
                self.unreadable(&format!(
                    "the plugin number {} is not an id, a place, what was granted and what was refused",
                    index + 1
                ))
            })?;
            grants.push(grant);
        }
        Ok(grants)
    }

    /// The answer for a plugin in a place.
    pub fn find(&self, id: &str, place: &GrantPlace) -> Result<Option<Grant>, ApiError> {
        let grants = self.read()?;
        Ok(grants
            .into_iter()
            .find(|grant| grant.id == id && grant.place == *place))
    }

    /// Changes the answer for one plugin under the lock that other processes take too; the file is written
    /// whole. A file that cannot be read is not written over (`Ok(Err(_))`). The end is every answer as the file has
    /// them then, with the ones other processes wrote. A write the system refused this process is done again whole —
    /// the lock, the read, the change, the write —, after the earlier changes of the file (docs/decisions/0114).
    pub fn change(
        &self,
        id: &str,
        place: &GrantPlace,
        change: Arc<dyn Fn(&mut Grant) + Send + Sync>,
    ) -> Written<Result<Vec<Grant>, ApiError>> {
        let (this, id, place) = (self.clone(), id.to_owned(), place.clone());
        writes::write(
            &self.file,
            Place::Data,
            Kind::Change,
            Patience::Again,
            None,
            move || this.change_now(&id, &place, &*change),
        )
    }

    /// One try of [`Self::change`].
    fn change_now(
        &self,
        id: &str,
        place: &GrantPlace,
        change: &dyn Fn(&mut Grant),
    ) -> io::Result<Result<Vec<Grant>, ApiError>> {
        let lock = self.file.with_extension("toml.lock");
        let held = lock_for_writing(&lock)?;
        let mut grants = match self.read() {
            Ok(grants) => grants,
            Err(unreadable) => return Ok(Err(unreadable)),
        };
        let index = grants
            .iter()
            .position(|grant| grant.id == id && grant.place == *place);
        let mut grant = match index {
            Some(index) => grants.remove(index),
            None => Grant::new(id, place.clone()),
        };
        change(&mut grant);
        grants.push(grant);
        grants.sort_by(|a, b| (&a.id, &a.place).cmp(&(&b.id, &b.place)));
        let partial = self
            .file
            .with_extension(format!("toml.{}", std::process::id()));
        let written = write_whole(&self.file, &partial, text_of(&grants).as_bytes());
        drop(held);
        written.map(|()| Ok(grants))
    }

    /// The end of [`Self::change`] as the answers of the process take it: why the file was not written, and what to
    /// do (docs/decisions/0047, 0114).
    pub fn ended(
        &self,
        ended: io::Result<Result<Vec<Grant>, ApiError>>,
    ) -> Result<Vec<Grant>, ApiError> {
        ended.unwrap_or_else(|error| Err(self.unwritable(&error)))
    }

    fn unreadable(&self, why: &str) -> ApiError {
        ErrorCode::PermissionsUnreadable.error(
            format!("file {}", self.file.display()),
            format!("the answers about the permissions of plugins cannot be read: {why}; no third-party plugin is allowed anything"),
            "the file that WebCyclone writes, or none",
            "remove the file and answer the questions about the permissions of the plugins again",
        )
    }

    fn unwritable(&self, error: &io::Error) -> ApiError {
        ErrorCode::PermissionsUnreadable.error(
            format!("file {}", self.file.display()),
            format!("the answer about the permissions of a plugin is not written: {error}; it holds until the application quits"),
            "a data directory that the application may write",
            unwritten_fix(error, "answer again"),
        )
    }
}

/// What a person does about a file of the answers that is not written, then `again` (docs/decisions/0047, 0114).
pub(super) fn unwritten_fix(error: &io::Error, again: &str) -> String {
    match Failure::found_in(error).unwrap_or(Failure::Other) {
        Failure::NoRoom => format!("make room on the disk, then {again}"),
        Failure::ReadOnlyDisk => {
            "the data directory of WebCyclone is on a disk that can only be read".to_owned()
        }
        Failure::NotPermitted => {
            format!(
                "let the user write the data directory of WebCyclone (its permissions), then {again}"
            )
        }
        Failure::RefusedToProcess => writes::refused_fix(
            &format!("{again} in a minute"),
            &format!("quit WebCyclone, start it again and {again}"),
        ),
        Failure::Other => {
            format!("check the rights of the data directory of WebCyclone, then {again}")
        }
    }
}

fn grant_of(plugin: &toml::Value) -> Option<Grant> {
    let id = plugin.get("id")?.as_str()?.to_owned();
    let place = GrantPlace::parse(plugin.get("place")?.as_str()?)?;
    let granted = plugin.get("granted")?.as_array()?;
    let granted: Option<BTreeSet<Permission>> = granted
        .iter()
        .map(|line| Permission::parse(line.as_str()?))
        .collect();
    let refused = match plugin.get("refused") {
        None => None,
        Some(refused) => {
            let refused = refused.as_str()?;
            let is_hash = refused.len() == 64 && refused.bytes().all(|b| b.is_ascii_hexdigit());
            Some(is_hash.then(|| refused.to_owned())?)
        }
    };
    // Absent in the files of the builds before the window Plugins.
    let disabled = match plugin.get("disabled") {
        None => false,
        Some(disabled) => disabled.as_bool()?,
    };
    // Absent in the files of the builds before docs/decisions/0214.
    let code = match plugin.get("code") {
        None => Vec::new(),
        Some(code) => {
            let code = code.as_array()?.iter();
            code.map(|line| line.as_str().map(str::to_owned))
                .collect::<Option<Vec<String>>>()?
        }
    };
    let follows_edits = match plugin.get("follows-edits") {
        None => false,
        Some(follows) => follows.as_bool()?,
    };
    Some(Grant {
        id,
        place,
        granted: granted?,
        refused,
        disabled,
        code,
        follows_edits,
    })
}

fn text_of(grants: &[Grant]) -> String {
    let mut document = toml::Table::new();
    document.insert("format".into(), toml::Value::Integer(FORMAT));
    let plugins = grants.iter().map(|grant| {
        let mut table = toml::Table::new();
        table.insert("id".into(), grant.id.clone().into());
        table.insert("place".into(), grant.place.key().into());
        let granted = grant
            .granted
            .iter()
            .map(|permission| permission.to_string().into());
        table.insert("granted".into(), toml::Value::Array(granted.collect()));
        if let Some(refused) = &grant.refused {
            table.insert("refused".into(), refused.clone().into());
        }
        if grant.disabled {
            table.insert("disabled".into(), true.into());
        }
        if !grant.code.is_empty() {
            let code = grant.code.iter().map(|code| code.clone().into());
            table.insert("code".into(), toml::Value::Array(code.collect()));
        }
        if grant.follows_edits {
            table.insert("follows-edits".into(), true.into());
        }
        toml::Value::Table(table)
    });
    document.insert("plugin".into(), toml::Value::Array(plugins.collect()));
    let body = toml::to_string(&document).unwrap_or_default();
    format!("{HEADER}\n{body}")
}
