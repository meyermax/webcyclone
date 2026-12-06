//! The repository of the configuration (AG-4): a commit for every change of an agent, the edits found before it in
//! a commit of their own, a rollback by a reverse commit, the list of the changes.
//!
//! The rule that keeps the edits of a person out of a rollback (question 4 of the probe):
//!
//! 1. **Everything on the disk is committed before anything changes it.** Every operation — a change of an
//!    agent, `changes.commit`, a rollback — first commits what it finds changed (configuration only, `rules`) as
//!    `found`: the edits of a person, of another program, or of an agent that never called `changes.commit`.
//!    A `found` commit is never rolled back through the control API; its edits are in the history whatever
//!    happens next.
//! 2. **A change of an agent is only what the agent made.** An action method stages exactly the bytes it wrote
//!    (`hash-object` of its own copy, `update-index`), not the file as it is on the disk a moment later.
//!    `changes.commit` takes the files of the scope the agent names (a plugin or paths); everything else changed
//!    is `found` before it, and so is a file of the scope that a person saved in WebCyclone since the last commit.
//! 3. **A rollback writes no file a person changed.** It is computed without touching the working tree
//!    (`merge-tree` against the parent of the change); lines of the change that were changed later are a
//!    conflict, refused with the paths and the later changes, and nothing is written. The files are written by
//!    a two-tree `read-tree -u`, which refuses to overwrite a file that changed after the `found` commit.
//! 4. **Never** `reset --hard`, `checkout -- .`, `clean`, `stash`, a rewrite of the history.
//!
//! What the rule cannot see: a person who edits the same file of the scope as the agent in another editor
//! between two commits — the bytes are one file, and the agent's `changes.commit` takes them. Their edit is in
//! the history then, but a rollback of the agent's change takes it along.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    git::{Git, Layout, Run},
    message::{self, Actor, Kind, Marks},
    refusal::{Refusal, codes},
    rules,
};

/// The file in the directory of git that says the repository is ours (for `.git` inside the settings).
pub const MARK: &str = "webcyclone";
/// The lock between processes of WebCyclone, in the directory of git.
pub const LOCK: &str = "webcyclone.lock";
/// The copies of what an action method wrote, for `hash-object`.
const BLOBS: &str = "webcyclone-blobs";

/// What a found commit made: its id, its paths, the paths left out.
type Found = (Option<String>, Vec<String>, Vec<String>);

/// The limits of one operation.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// A file bigger than this is not committed: an agent's change with one is refused, a found one is left out.
    pub file: u64,
    /// How long an operation waits for another process of WebCyclone.
    pub wait: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file: 32 * 1024 * 1024,
            wait: Duration::from_secs(10),
        }
    }
}

/// What the directory of git is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No repository yet: the next change makes one.
    Missing,
    Ready,
    /// `.git` in the directory of the settings that WebCyclone did not make.
    Foreign,
    /// An operation of somebody else is not finished: its name.
    InTheMiddle(&'static str),
    /// `index.lock` is there, this old.
    IndexLocked(Duration),
    /// `HEAD` is not a branch: what it is.
    Broken(String),
}

/// A file an action method wrote (`None` — removed it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

/// Which files `changes.commit` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The folder `plugins/<id>/`.
    Plugin(String),
    /// These files, relative to the directory of the settings.
    Paths(Vec<String>),
}

impl Scope {
    fn holds(&self, path: &str) -> bool {
        match self {
            Self::Plugin(id) => rules::plugin_of(path) == Some(id.as_str()),
            Self::Paths(paths) => paths.iter().any(|own| own == path),
        }
    }
}

/// What an operation committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The commit of the change; `None` when the change changed no byte.
    pub commit: Option<String>,
    pub paths: Vec<String>,
    /// The commit of the edits found before it, and their paths.
    pub found: Option<String>,
    pub found_paths: Vec<String>,
    /// Left out of the found commit: too big, or in a folder that is a repository of its own.
    pub left_out: Vec<String>,
}

/// What a rollback takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The newest change of an agent that is in effect.
    Last,
    /// A change by its id or a prefix of at least 7 characters.
    Change(String),
    /// Every change of an agent in effect after this commit, newest first: the configuration as it was then,
    /// with the edits found since.
    Since(String),
}

/// A change in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub time: SystemTime,
    pub subject: String,
    /// `None`: a commit WebCyclone did not make.
    pub marks: Option<Marks>,
    pub paths: Vec<String>,
    /// The rollback in effect that undoes it.
    pub rolled_back_by: Option<String>,
}

/// The repository of the configuration.
pub struct Repository {
    git: Git,
    layout: Layout,
    limits: Limits,
    /// One operation at a time in this process, in the order they came.
    queue: Mutex<()>,
    /// For the tests: runs right before a rollback writes the files.
    before_writing: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

/// The turn of an operation: the queue of the process and the lock between processes.
struct Turn<'a> {
    _queue: MutexGuard<'a, ()>,
    _lock: File,
}

impl Repository {
    pub fn new(git: Git, layout: Layout) -> Self {
        Self::with_limits(git, layout, Limits::default())
    }

    pub fn with_limits(git: Git, layout: Layout, limits: Limits) -> Self {
        Self {
            git,
            layout,
            limits,
            queue: Mutex::new(()),
            before_writing: Mutex::new(None),
        }
    }

    /// A seam for the tests: `hook` runs after a rollback is computed and before it writes the files.
    pub fn before_writing(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self
            .before_writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Box::new(hook));
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    /// What the directory of git is, from its files: no process.
    pub fn state(&self) -> State {
        let dir = &self.layout.git_dir;
        if !dir.exists() {
            return State::Missing;
        }
        if self.is_inside() && !dir.join(MARK).is_file() {
            return State::Foreign;
        }
        for (name, what) in [
            ("MERGE_HEAD", "a merge"),
            ("CHERRY_PICK_HEAD", "a cherry-pick"),
            ("REVERT_HEAD", "a revert"),
            ("rebase-merge", "a rebase"),
            ("rebase-apply", "a rebase"),
            ("sequencer", "a sequence of picks"),
            ("BISECT_LOG", "a bisect"),
        ] {
            if dir.join(name).exists() {
                return State::InTheMiddle(what);
            }
        }
        if let Ok(metadata) = fs::metadata(dir.join("index.lock")) {
            let age = metadata
                .modified()
                .ok()
                .and_then(|time| time.elapsed().ok())
                .unwrap_or_default();
            return State::IndexLocked(age);
        }
        match fs::read_to_string(dir.join("HEAD")) {
            Ok(head) if head.starts_with("ref: refs/heads/") => State::Ready,
            Ok(head) => State::Broken(format!(
                "HEAD is not a branch: {}",
                message::one_line(&head, 60)
            )),
            // Being made: the mark is there, `git init` not yet (or it was cut); `init` makes it again.
            Err(error) if error.kind() == io::ErrorKind::NotFound => State::Missing,
            Err(error) => State::Broken(format!("HEAD cannot be read: {error}")),
        }
    }

    fn is_inside(&self) -> bool {
        self.layout.git_dir == self.layout.work_tree.join(".git")
    }

    /// Makes the repository if there is none, with what is in the directory as the first commit.
    pub fn ensure(&self) -> Result<(), Refusal> {
        let _turn = self.turn()?;
        Ok(())
    }

    /// Commits the edits found on the disk, if any.
    pub fn record_found(&self) -> Result<Applied, Refusal> {
        let _turn = self.turn()?;
        let pending = self.pending()?;
        let (found, found_paths, left_out) = self.commit_found(&pending, &|_| true)?;
        Ok(Applied {
            found,
            found_paths,
            left_out,
            ..Applied::default()
        })
    }

    /// A change of an action method: the edits found are committed first, then `write` writes the files and
    /// says what it wrote, and exactly that is the commit of the agent. `declared` are the paths the method may
    /// write: one that leads out of the directory through a symbolic link is refused before anything is written.
    pub fn change<F>(
        &self,
        by: &Actor,
        method: &str,
        subject: &str,
        declared: &[&str],
        write: F,
    ) -> Result<Applied, Refusal>
    where
        F: FnOnce(&Path) -> Result<Vec<Written>, Refusal>,
    {
        let _turn = self.turn()?;
        for path in declared {
            self.check_inside(path)?;
        }
        let pending = self.pending()?;
        let (found, found_paths, left_out) = self.commit_found(&pending, &|_| true)?;
        let written = write(&self.layout.work_tree)?;
        for file in &written {
            if !rules::is_configuration(&file.path) {
                return Err(not_configuration(&file.path));
            }
            if let Some(bytes) = &file.bytes
                && bytes.len() as u64 > self.limits.file
            {
                return Err(too_big(&file.path, bytes.len() as u64, self.limits.file));
            }
        }
        let commit = self.commit_written(by, method, subject, &written)?;
        Ok(Applied {
            commit,
            paths: written.into_iter().map(|file| file.path).collect(),
            found,
            found_paths,
            left_out,
        })
    }

    /// `changes.commit`: the files the agent edited itself, in `scope`. What else changed is committed before it
    /// as found, and so is a file of the scope that a person saved in WebCyclone since the last commit
    /// (`saved_by_person`: the editor of WebCyclone knows its saves).
    pub fn commit_agent(
        &self,
        by: &Actor,
        subject: &str,
        text: &str,
        scope: &Scope,
        saved_by_person: &[String],
    ) -> Result<Applied, Refusal> {
        let _turn = self.turn()?;
        match scope {
            Scope::Plugin(id) => self.check_inside(&format!("{}/{id}", rules::PLUGINS))?,
            Scope::Paths(paths) => {
                for path in paths {
                    self.check_inside(path)?;
                }
            }
        }
        let pending = self.pending()?;
        let agents = |path: &str| scope.holds(path) && !saved_by_person.iter().any(|p| p == path);
        // Before anything is committed: the scope must be one the repository can hold.
        for path in pending.iter().filter(|path| agents(path)) {
            if path.ends_with('/') {
                return Err(nested(path));
            }
            let size = fs::symlink_metadata(self.layout.work_tree.join(path))
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            if size > self.limits.file {
                return Err(too_big(path, size, self.limits.file));
            }
        }
        let (found, found_paths, left_out) = self.commit_found(&pending, &|path| !agents(path))?;
        let own: Vec<String> = pending.into_iter().filter(|path| agents(path)).collect();
        if own.is_empty() {
            let mut refusal = Refusal::new(
                codes::NOTHING,
                scope_place(scope),
                "no file of the scope changed since the last commit",
                "edits of the agent in the scope",
                "edit the files first; changes.commit takes the files of one plugin or the paths named",
            );
            if !found_paths.is_empty() {
                refusal.message.push_str(&format!(
                    "; committed as found edits, not of the agent: {}",
                    found_paths.join(", ")
                ));
            }
            return Err(refusal);
        }
        self.add(&own)?;
        let marks = Marks {
            kind: Kind::Agent,
            by: by.clone(),
            method: Some("changes.commit".into()),
            rolls_back: None,
        };
        let commit = self.commit_index(&message::compose(subject, text, &marks))?;
        Ok(Applied {
            commit,
            paths: own,
            found,
            found_paths,
            left_out,
        })
    }

    /// Rolls back changes of agents by reverse commits. Who may roll back what: an agent — changes of agents and
    /// rollbacks made by agents (a redo); a person — changes of agents and every rollback. Edits found, the first
    /// commit and commits WebCyclone did not make are never rolled back here.
    pub fn rollback(&self, by: &Actor, target: &Target) -> Result<Applied, Refusal> {
        let _turn = self.turn()?;
        let pending = self.pending()?;
        let (found, found_paths, left_out) = self.commit_found(&pending, &|_| true)?;
        let history = self.history(None)?;
        let targets = self.targets(by, target, &history)?;
        if targets.is_empty() {
            return Err(Refusal::new(
                codes::NOTHING_TO_ROLL_BACK,
                "repository of the configuration",
                "no change of an agent is in effect after that commit",
                "a change of an agent",
                "nothing to do",
            ));
        }
        let head = self.head()?;
        let mut ours = head.clone();
        let mut paths = BTreeSet::new();
        for change in &targets {
            let parent = format!("{}^", change.id);
            let merged = self.git.run(
                &self.layout,
                Run::read([
                    "merge-tree",
                    "--write-tree",
                    "-z",
                    "--name-only",
                    "--no-messages",
                    &format!("--merge-base={}", change.id),
                    &ours,
                    &parent,
                ]),
            )?;
            let fields: Vec<&[u8]> = merged.stdout.split(|byte| *byte == 0).collect();
            let tree = String::from_utf8_lossy(fields.first().copied().unwrap_or_default())
                .trim()
                .to_owned();
            match merged.code {
                Some(0) => {}
                Some(1) => {
                    let conflicted: Vec<String> = fields[1..]
                        .iter()
                        .filter(|field| !field.is_empty())
                        .map(|field| String::from_utf8_lossy(field).into_owned())
                        .collect();
                    return Err(self.conflict(change, &conflicted, &history));
                }
                _ => {
                    return Err(Refusal::new(
                        codes::GIT_FAILED,
                        format!("change {}", short(&change.id)),
                        format!("git merge-tree: {}", merged.error_text()),
                        "the reverse of the change",
                        "see the words of git; nothing was changed",
                    ));
                }
            }
            paths.extend(change.paths.iter().cloned());
            let marks = Marks {
                kind: Kind::Rollback,
                by: by.clone(),
                method: Some("changes.rollback".into()),
                rolls_back: Some(change.id.clone()),
            };
            let text = format!("Rolls back {} of {}.", short(&change.id), describe(change));
            let message =
                message::compose(&format!("Roll back: {}", change.subject), &text, &marks);
            let made = self.git.ok(
                &self.layout,
                Run::write([
                    "commit-tree",
                    "--no-gpg-sign",
                    &tree,
                    "-p",
                    &ours,
                    "-F",
                    "-",
                ])
                .input(message),
            )?;
            ours = made.text().trim().to_owned();
        }
        if let Some(hook) = &*self
            .before_writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            hook();
        }
        // The files: from the tree of HEAD to the tree of the last rollback; a file that is not as the index
        // says (a write after the found commit) stops it before anything is written.
        let updated = self.git.run(
            &self.layout,
            Run::write(["read-tree", "-m", "-u", &head, &ours]),
        )?;
        if updated.code != Some(0) {
            return Err(Refusal::new(
                codes::CHANGED_MEANWHILE,
                "repository of the configuration",
                format!(
                    "a file changed on the disk while the rollback was made: {}",
                    updated.error_text()
                ),
                "the files as they were committed a moment before",
                "roll back again; nothing was written",
            ));
        }
        self.git.ok(
            &self.layout,
            Run::write([
                "update-ref",
                "-m",
                "webcyclone: rollback",
                "HEAD",
                &ours,
                &head,
            ]),
        )?;
        Ok(Applied {
            commit: Some(ours),
            paths: paths.into_iter().collect(),
            found,
            found_paths,
            left_out,
        })
    }

    /// The changes, newest first; `limit` of them.
    pub fn changes(&self, limit: usize) -> Result<Vec<Change>, Refusal> {
        if self.state() == State::Missing {
            return Ok(Vec::new());
        }
        // A rollback is newer than what it rolls back: the newest `limit` commits say all about themselves.
        self.history(Some(limit))
    }

    // ---- the steps ----

    fn turn(&self) -> Result<Turn<'_>, Refusal> {
        let queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        match self.state() {
            State::Missing => {}
            State::Ready => {}
            State::Foreign => return Err(foreign(&self.layout.git_dir)),
            State::InTheMiddle(what) => return Err(in_the_middle(&self.layout, what)),
            State::IndexLocked(age) => return Err(index_locked(&self.layout, age)),
            State::Broken(why) => return Err(broken(&self.layout, &why)),
        }
        if !self.layout.git_dir.exists() {
            fs::create_dir_all(&self.layout.git_dir)
                .map_err(|error| cannot_write(&self.layout.git_dir, &error))?;
            // Before anything else: another process that looks now sees a repository of WebCyclone being made.
            write_mark(&self.layout.git_dir)?;
        }
        let lock = lock_between_processes(&self.layout.git_dir.join(LOCK), self.limits.wait)?;
        let turn = Turn {
            _queue: queue,
            _lock: lock,
        };
        // Another process may have made it, or changed it, while this one waited.
        match self.state() {
            State::Missing | State::Ready => {}
            State::Foreign => return Err(foreign(&self.layout.git_dir)),
            State::InTheMiddle(what) => return Err(in_the_middle(&self.layout, what)),
            State::IndexLocked(age) => return Err(index_locked(&self.layout, age)),
            State::Broken(why) => return Err(broken(&self.layout, &why)),
        }
        if !self.layout.git_dir.join("HEAD").exists() {
            self.init()?;
        }
        Ok(turn)
    }

    fn init(&self) -> Result<(), Refusal> {
        // No template: no sample hooks, no `info/exclude` of the system, nothing of `GIT_TEMPLATE_DIR`.
        let templates = self.layout.git_dir.join("webcyclone-no-templates");
        fs::create_dir_all(&templates).map_err(|error| cannot_write(&templates, &error))?;
        let mut template = std::ffi::OsString::from("--template=");
        template.push(&templates);
        self.git.ok(
            &self.layout,
            Run::write([
                "init".into(),
                "-q".into(),
                "--initial-branch=main".into(),
                template,
            ]),
        )?;
        let _ = fs::remove_dir(&templates);
        let info = self.layout.git_dir.join("info");
        fs::create_dir_all(&info).map_err(|error| cannot_write(&info, &error))?;
        fs::write(info.join("exclude"), rules::EXCLUDE)
            .map_err(|error| cannot_write(&info, &error))?;
        write_mark(&self.layout.git_dir)?;
        let pending = self.pending()?;
        let (paths, _) = self.committable(&pending, &|_| true);
        if !paths.is_empty() {
            self.add(&paths)?;
        }
        let marks = Marks {
            kind: Kind::Initial,
            by: Actor::WebCyclone,
            method: None,
            rolls_back: None,
        };
        let message = message::compose("The configuration as it was", "", &marks);
        self.git.ok(
            &self.layout,
            Run::write([
                "commit",
                "-q",
                "--no-verify",
                "--no-gpg-sign",
                "--allow-empty",
                "-F",
                "-",
            ])
            .input(message),
        )?;
        Ok(())
    }

    /// The paths of configuration that differ from `HEAD`: changed, new, removed; also the ones a `.gitignore`
    /// hides. A path that ends with `/` is a folder git does not enter: a repository of its own.
    fn pending(&self) -> Result<Vec<String>, Refusal> {
        let output = self.git.run(
            &self.layout,
            Run::read([
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--no-renames",
                "--",
                "settings.toml",
                "keymap.toml",
                "plugins",
            ]),
        )?;
        if output.code != Some(0) {
            return Err(self.diagnose(&output));
        }
        let mut paths = BTreeSet::new();
        for record in output.stdout.split(|byte| *byte == 0) {
            let record = String::from_utf8_lossy(record);
            let path = match record.split_at_checked(2) {
                Some(("1 ", rest)) => rest.splitn(8, ' ').nth(7),
                Some(("u ", rest)) => rest.splitn(10, ' ').nth(9),
                Some(("? ", rest)) | Some(("! ", rest)) => Some(rest),
                _ => None,
            };
            let Some(path) = path else { continue };
            if path.ends_with('/') {
                // A folder git did not enter: a repository of its own, or ignored by a `.gitignore` as a whole.
                self.expand(path, &mut paths);
            } else if rules::is_configuration(path) {
                paths.insert(path.to_owned());
            }
        }
        Ok(paths.into_iter().collect())
    }

    /// The files of configuration in a folder `git status` named without entering it; a folder with `.git` in
    /// it is a repository of its own and stays one entry that ends with `/`.
    fn expand(&self, folder: &str, into: &mut BTreeSet<String>) {
        if rules::plugin_of(folder).is_none() {
            return;
        }
        let directory = self.layout.work_tree.join(folder);
        if directory.join(".git").exists() {
            into.insert(folder.to_owned());
            return;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_directory {
                let below = format!("{folder}{name}/");
                // Hidden folders and packages are not configuration: not entered.
                if rules::is_configuration(&format!("{below}x")) {
                    self.expand(&below, into);
                }
            } else {
                let path = format!("{folder}{name}");
                if rules::is_configuration(&path) {
                    into.insert(path);
                }
            }
        }
    }

    /// A failure of `status`: a broken repository, said as one.
    fn diagnose(&self, output: &crate::git::Output) -> Refusal {
        let words = output.error_text();
        broken(&self.layout, &message::one_line(&words, 300))
    }

    /// What of `pending` may go into a commit for `wanted`, and what is left out.
    fn committable(
        &self,
        pending: &[String],
        wanted: &dyn Fn(&str) -> bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut paths = Vec::new();
        let mut left_out = Vec::new();
        for path in pending.iter().filter(|path| wanted(path)) {
            if path.ends_with('/') {
                left_out.push(path.clone());
                continue;
            }
            let size = fs::symlink_metadata(self.layout.work_tree.join(path))
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            if size > self.limits.file {
                left_out.push(path.clone());
                continue;
            }
            paths.push(path.clone());
        }
        (paths, left_out)
    }

    fn commit_found(
        &self,
        pending: &[String],
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<Found, Refusal> {
        let (paths, left_out) = self.committable(pending, wanted);
        if paths.is_empty() {
            return Ok((None, Vec::new(), left_out));
        }
        self.add(&paths)?;
        let marks = Marks {
            kind: Kind::Found,
            by: Actor::WebCyclone,
            method: None,
            rolls_back: None,
        };
        let subject = format!("Edits found: {}", summary(&paths));
        let commit = self.commit_index(&message::compose(&subject, "", &marks))?;
        Ok((commit, paths, left_out))
    }

    /// Stages the paths as they are on the disk, removed ones too, ignored by a `.gitignore` or not.
    fn add(&self, paths: &[String]) -> Result<(), Refusal> {
        let mut list = Vec::new();
        for path in paths {
            list.extend_from_slice(path.as_bytes());
            list.push(0);
        }
        self.git.ok(
            &self.layout,
            Run::write([
                "add",
                "-A",
                "-f",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ])
            .input(list),
        )?;
        Ok(())
    }

    /// Commits the index; `None` when it is the tree of `HEAD`.
    fn commit_index(&self, message: &str) -> Result<Option<String>, Refusal> {
        let output = self.git.run(
            &self.layout,
            Run::write(["commit", "-q", "--no-verify", "--no-gpg-sign", "-F", "-"])
                .input(message.to_owned()),
        )?;
        match output.code {
            Some(0) => Ok(Some(self.head()?)),
            // Nothing to commit: `git` says so on its standard output.
            Some(1)
                if output.text().contains("nothing") || output.text().contains("no changes") =>
            {
                Ok(None)
            }
            code => Err(Refusal::new(
                codes::GIT_FAILED,
                "git commit",
                format!(
                    "git ended with {code:?}: {} {}",
                    output.text().trim(),
                    output.error_text()
                ),
                "a commit",
                "see the words of git; the files are as they were",
            )),
        }
    }

    /// The commit of an action method: exactly the bytes it wrote.
    fn commit_written(
        &self,
        by: &Actor,
        method: &str,
        subject: &str,
        written: &[Written],
    ) -> Result<Option<String>, Refusal> {
        let copies = self.layout.git_dir.join(BLOBS);
        fs::create_dir_all(&copies).map_err(|error| cannot_write(&copies, &error))?;
        let mut names = String::new();
        let mut kept = Vec::new();
        for (number, file) in written.iter().enumerate() {
            if let Some(bytes) = &file.bytes {
                let copy = copies.join(number.to_string());
                fs::write(&copy, bytes).map_err(|error| cannot_write(&copy, &error))?;
                names.push_str(&copy.to_string_lossy());
                names.push('\n');
                kept.push(file);
            }
        }
        let mut ids = Vec::new();
        if !kept.is_empty() {
            let hashed = self.git.ok(
                &self.layout,
                Run::write(["hash-object", "-w", "--no-filters", "--stdin-paths"]).input(names),
            )?;
            ids = hashed.text().lines().map(str::to_owned).collect();
        }
        let _ = fs::remove_dir_all(&copies);
        let mut info = Vec::new();
        let mut ids = ids.into_iter();
        for file in written {
            let (mode, id) = match &file.bytes {
                Some(_) => ("100644", ids.next().unwrap_or_default()),
                None => ("0", "0".repeat(40)),
            };
            info.extend_from_slice(format!("{mode} {id}\t{}", file.path).as_bytes());
            info.push(0);
        }
        self.git.ok(
            &self.layout,
            Run::write(["update-index", "-z", "--index-info"]).input(info),
        )?;
        let marks = Marks {
            kind: Kind::Agent,
            by: by.clone(),
            method: Some(method.to_owned()),
            rolls_back: None,
        };
        self.commit_index(&message::compose(subject, "", &marks))
    }

    /// The full id of `HEAD`, read from the files: no process.
    pub fn head(&self) -> Result<String, Refusal> {
        let dir = &self.layout.git_dir;
        let head = fs::read_to_string(dir.join("HEAD"))
            .map_err(|error| broken(&self.layout, &error.to_string()))?;
        let Some(name) = head.trim().strip_prefix("ref: ") else {
            return Ok(head.trim().to_owned());
        };
        if let Ok(id) = fs::read_to_string(dir.join(name)) {
            return Ok(id.trim().to_owned());
        }
        let packed = fs::read_to_string(dir.join("packed-refs")).unwrap_or_default();
        packed
            .lines()
            .filter_map(|line| line.split_once(' '))
            .find(|(_, reference)| *reference == name)
            .map(|(id, _)| id.to_owned())
            .ok_or_else(|| broken(&self.layout, &format!("{name} is missing")))
    }

    /// Every commit from `HEAD`, newest first, with what rolled each back.
    fn history(&self, limit: Option<usize>) -> Result<Vec<Change>, Refusal> {
        let mut arguments = vec![
            "log".to_owned(),
            "-z".into(),
            "--no-renames".into(),
            "--name-only".into(),
            "--format=%x1e%H%x1f%at%x1f%B%x1f".into(),
        ];
        if let Some(limit) = limit {
            arguments.push(format!("-n{limit}"));
        }
        let output = self.git.ok(&self.layout, Run::read(arguments))?;
        let mut changes = Vec::new();
        for record in output.stdout.split(|byte| *byte == 0x1e).skip(1) {
            let mut fields = record.splitn(4, |byte| *byte == 0x1f);
            let id = String::from_utf8_lossy(fields.next().unwrap_or_default()).into_owned();
            let time: u64 = String::from_utf8_lossy(fields.next().unwrap_or_default())
                .parse()
                .unwrap_or(0);
            let body = String::from_utf8_lossy(fields.next().unwrap_or_default()).into_owned();
            let names = fields.next().unwrap_or_default();
            let paths = names
                .split(|byte| *byte == 0)
                .map(|name| String::from_utf8_lossy(name).trim_matches('\n').to_owned())
                .filter(|name| !name.is_empty())
                .collect();
            changes.push(Change {
                id,
                time: SystemTime::UNIX_EPOCH + Duration::from_secs(time),
                subject: body.lines().next().unwrap_or_default().to_owned(),
                marks: message::parse(&body),
                paths,
                rolled_back_by: None,
            });
        }
        // Newest first: a rollback is newer than what it rolls back, so its own state is known first.
        let mut in_effect_rollbacks: BTreeMap<String, String> = BTreeMap::new();
        let mut rolled: BTreeSet<String> = BTreeSet::new();
        for change in &mut changes {
            if let Some(by) = in_effect_rollbacks.get(&change.id) {
                change.rolled_back_by = Some(by.clone());
                rolled.insert(change.id.clone());
            }
            if let Some(Marks {
                kind: Kind::Rollback,
                rolls_back: Some(target),
                ..
            }) = &change.marks
                && !rolled.contains(&change.id)
            {
                in_effect_rollbacks.insert(target.clone(), change.id.clone());
            }
        }
        Ok(changes)
    }

    /// The changes a rollback takes, newest first.
    fn targets(
        &self,
        by: &Actor,
        target: &Target,
        history: &[Change],
    ) -> Result<Vec<Change>, Refusal> {
        let may = |change: &Change| -> bool {
            match &change.marks {
                Some(Marks {
                    kind: Kind::Agent, ..
                }) => true,
                Some(Marks {
                    kind: Kind::Rollback,
                    by: rolled_by,
                    ..
                }) => !by.is_agent() || rolled_by.is_agent(),
                _ => false,
            }
        };
        let find = |id: &str| -> Result<&Change, Refusal> {
            let id = id.trim();
            let matching: Vec<&Change> =
                if id.len() >= 7 && id.chars().all(|c| c.is_ascii_hexdigit()) {
                    history
                        .iter()
                        .filter(|change| change.id.starts_with(&id.to_lowercase()))
                        .collect()
                } else {
                    Vec::new()
                };
            match matching.as_slice() {
                [one] => Ok(one),
                _ => Err(Refusal::new(
                    codes::UNKNOWN_CHANGE,
                    format!("change {}", message::one_line(id, 64)),
                    if matching.is_empty() {
                        "no change has this id"
                    } else {
                        "more than one change begins with this id"
                    },
                    "the id of a change, at least 7 characters, from changes.list",
                    "take the id from changes.list",
                )),
            }
        };
        match target {
            Target::Last => history
                .iter()
                .find(|change| {
                    matches!(
                        &change.marks,
                        Some(Marks {
                            kind: Kind::Agent,
                            ..
                        })
                    ) && change.rolled_back_by.is_none()
                })
                .cloned()
                .map(|change| vec![change])
                .ok_or_else(|| {
                    Refusal::new(
                        codes::NOTHING_TO_ROLL_BACK,
                        "repository of the configuration",
                        "no change of an agent is in effect",
                        "a change of an agent",
                        "nothing to do",
                    )
                }),
            Target::Change(id) => {
                let change = find(id)?;
                if !may(change) {
                    return Err(not_rollable(change, by));
                }
                if let Some(rollback) = &change.rolled_back_by {
                    return Err(Refusal::new(
                        codes::ALREADY_ROLLED_BACK,
                        format!("change {}", short(&change.id)),
                        format!("the change was rolled back by {}", short(rollback)),
                        "a change in effect",
                        format!("roll back {} to bring the change back", short(rollback)),
                    ));
                }
                Ok(vec![change.clone()])
            }
            Target::Since(mark) => {
                let mark = find(mark)?;
                let newer = history.iter().take_while(|change| change.id != mark.id);
                Ok(newer
                    .filter(|change| {
                        matches!(
                            &change.marks,
                            Some(Marks {
                                kind: Kind::Agent,
                                ..
                            })
                        ) && change.rolled_back_by.is_none()
                    })
                    .cloned()
                    .collect())
            }
        }
    }

    fn conflict(&self, change: &Change, conflicted: &[String], history: &[Change]) -> Refusal {
        let later: Vec<String> = history
            .iter()
            .take_while(|other| other.id != change.id)
            .filter(|other| other.paths.iter().any(|path| conflicted.contains(path)))
            .map(|other| format!("{} ({})", short(&other.id), describe(other)))
            .collect();
        Refusal::new(
            codes::CONFLICT,
            format!("change {}: {}", short(&change.id), conflicted.join(", ")),
            format!(
                "lines this change made were changed later, by {}; a rollback would take those edits along",
                if later.is_empty() {
                    "edits found".to_owned()
                } else {
                    later.join(", ")
                }
            ),
            "the lines as the change left them",
            "roll back the later changes of agents first, or change the files by hand; nothing was changed",
        )
    }

    /// A path the method declares: it must not lead out of the directory through a symbolic link.
    fn check_inside(&self, path: &str) -> Result<(), Refusal> {
        let relative = Path::new(path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            || !(rules::is_configuration(path) || is_plugin_folder(path))
        {
            return Err(not_configuration(path));
        }
        let root = fs::canonicalize(&self.layout.work_tree)
            .unwrap_or_else(|_| self.layout.work_tree.clone());
        let mut current = self.layout.work_tree.clone();
        for part in relative.components() {
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    let real = fs::canonicalize(&current).unwrap_or_else(|_| current.clone());
                    if !real.starts_with(&root) {
                        return Err(Refusal::new(
                            codes::OUTSIDE,
                            path.to_owned(),
                            format!(
                                "{path} is a symbolic link to {}, outside of the directory of the settings: a \
                                 change there is not in the repository and cannot be rolled back",
                                real.display()
                            ),
                            "a file inside the directory of the settings",
                            "a person changes this file; or replace the link with the file",
                        ));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Writes a file whole, as the core writes the settings: a temporary file beside it, then a rename.
pub fn write_file(root: &Path, path: &str, bytes: &[u8]) -> Result<Written, Refusal> {
    let target = root.join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| cannot_write(parent, &error))?;
    }
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temporary = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&temporary, bytes).map_err(|error| cannot_write(&temporary, &error))?;
    fs::rename(&temporary, &target).map_err(|error| cannot_write(&target, &error))?;
    Ok(Written {
        path: path.to_owned(),
        bytes: Some(bytes.to_vec()),
    })
}

/// Removes a file.
pub fn remove_file(root: &Path, path: &str) -> Result<Written, Refusal> {
    let target = root.join(path);
    match fs::remove_file(&target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(cannot_write(&target, &error)),
    }
    Ok(Written {
        path: path.to_owned(),
        bytes: None,
    })
}

fn is_plugin_folder(path: &str) -> bool {
    rules::is_configuration(&format!("{path}/x")) && path.matches('/').count() == 1
}

fn write_mark(git_dir: &Path) -> Result<(), Refusal> {
    fs::write(
        git_dir.join(MARK),
        "This repository is kept by WebCyclone: every change of an agent to the settings, the key bindings and the \
         plugins is a commit here. Do not rewrite its history.\n",
    )
    .map_err(|error| cannot_write(git_dir, &error))
}

fn lock_between_processes(path: &Path, wait: Duration) -> Result<File, Refusal> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| cannot_write(path, &error))?;
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < wait => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            Err(_) => {
                return Err(Refusal::new(
                    codes::BUSY,
                    path.display().to_string(),
                    format!(
                        "another WebCyclone changes the configuration and did not finish in {wait:?}"
                    ),
                    "the repository free",
                    "try again in a moment",
                ));
            }
        }
    }
}

fn short(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
}

fn describe(change: &Change) -> String {
    match &change.marks {
        Some(marks) => match (&marks.kind, &marks.method) {
            (Kind::Found, _) => "edits found".to_owned(),
            (Kind::Initial, _) => "the first commit".to_owned(),
            (_, Some(method)) => format!("{} {method}", marks.by),
            (_, None) => marks.by.to_string(),
        },
        None => "a commit made with git by hand".to_owned(),
    }
}

fn summary(paths: &[String]) -> String {
    let mut groups: Vec<String> = Vec::new();
    for path in paths {
        let group = match rules::plugin_of(path) {
            Some(id) => format!("plugin {id}"),
            None => path.clone(),
        };
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    let shown: Vec<String> = groups.iter().take(4).cloned().collect();
    let more = groups.len().saturating_sub(4);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

fn scope_place(scope: &Scope) -> String {
    match scope {
        Scope::Plugin(id) => format!("plugin {}", message::one_line(id, 80)),
        Scope::Paths(paths) => message::one_line(&paths.join(", "), 200),
    }
}

fn cannot_write(path: &Path, error: &io::Error) -> Refusal {
    Refusal::new(
        codes::GIT_FAILED,
        path.display().to_string(),
        format!("cannot write: {error}"),
        "a directory that can be written",
        "check the disk and the rights of the directory",
    )
}

fn not_configuration(path: &str) -> Refusal {
    Refusal::new(
        codes::NOT_CONFIGURATION,
        message::one_line(path, 200),
        "not a file of the configuration",
        "settings.toml, keymap.toml or a file in plugins/<id>/ whose names do not begin with a dot",
        "change only the files of the configuration",
    )
}

fn too_big(path: &str, size: u64, limit: u64) -> Refusal {
    Refusal::new(
        codes::TOO_BIG,
        path.to_owned(),
        format!("the file has {size} bytes"),
        format!("at most {limit} bytes"),
        "keep big files out of the folder of the plugin",
    )
}

fn nested(path: &str) -> Refusal {
    Refusal::new(
        codes::NESTED,
        path.to_owned(),
        "the folder is a git repository of its own: its files cannot be committed in the repository of the \
         configuration, and a rollback would not reach them",
        "a folder of a plugin without .git",
        "remove .git of the folder, or keep the repository elsewhere and copy its files into the folder",
    )
}

fn not_rollable(change: &Change, by: &Actor) -> Refusal {
    let what = describe(change);
    Refusal::new(
        codes::NOT_ROLLABLE,
        format!("change {}", short(&change.id)),
        format!("{what} cannot be rolled back by {by}"),
        "a change of an agent, or a rollback an agent made",
        "a person changes the files; changes.list says what each change is",
    )
}

fn foreign(git_dir: &Path) -> Refusal {
    Refusal::new(
        codes::FOREIGN,
        git_dir.display().to_string(),
        "the directory of the settings is a git repository WebCyclone did not make",
        "a repository of WebCyclone",
        "WebCyclone does not commit into your repository; changes of an agent need the repository in the data \
         directory of WebCyclone",
    )
}

fn in_the_middle(layout: &Layout, what: &str) -> Refusal {
    Refusal::new(
        codes::IN_THE_MIDDLE,
        layout.git_dir.display().to_string(),
        format!("{what} in the repository of the configuration is not finished"),
        "a repository without an operation in progress",
        format!(
            "a person finishes or aborts it: git --git-dir=\"{}\" --work-tree=\"{}\" status; reading works meanwhile",
            layout.git_dir.display(),
            layout.work_tree.display()
        ),
    )
}

fn index_locked(layout: &Layout, age: Duration) -> Refusal {
    Refusal::new(
        codes::INDEX_LOCKED,
        layout.git_dir.join("index.lock").display().to_string(),
        format!(
            "another git works in the repository of the configuration, or one was stopped: index.lock is {} s old",
            age.as_secs()
        ),
        "no index.lock",
        "try again; if no git runs, a person removes index.lock",
    )
}

fn broken(layout: &Layout, why: &str) -> Refusal {
    Refusal::new(
        codes::BROKEN,
        layout.git_dir.display().to_string(),
        format!("the repository of the configuration cannot be read: {why}"),
        "a repository git can read",
        format!(
            "a person moves {} away; WebCyclone makes a new one with the next change (the history stays in the \
             moved one)",
            layout.git_dir.display()
        ),
    )
}

#[allow(dead_code)]
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}
