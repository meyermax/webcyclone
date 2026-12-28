//! The check of every call of a third-party plugin (PL-14, SEC-1, docs/decisions/0078).
//!
//! Every function of the world that a plugin calls goes through its method of `generated::Checks` before its
//! service: the generator writes the call, [`Caller`] decides by `webcyclone_core::PERMISSION_RULES` — the rule
//! of the function names the helper it may use, and a helper that does not fit the rule refuses. What a person
//! allowed is in the registry of the project (`Registry::allowed`), set by the life of the plugins; a change of
//! it holds from the next call on.
//!
//! - files: by their real paths ([`ProjectFiles`]), what answers from memory by the real path found when the
//!   document was first seen open; the events about documents and files only about the ones the plugin may read
//!   ([`handlers`]);
//! - programs, hosts, commands, the clipboard, the secrets: by what a person allowed;
//! - the settings: the plugin's own and the ones of the core;
//! - what a call names: the host of the plugin that `Registry::host_of` makes checks that it is the plugin's own
//!   (`permissions.foreign-contribution`);
//! - the interfaces for built-in plugins only: refused.
//!
//! The commands that give or take back permissions are refused to every plugin, whatever it is allowed (AG-5).
//!
//! In a call an agent of the control API started (`CallOrigin::by_agent`, docs/decisions/0097) the plugin does not do
//! with its hands what is closed to the agent: no dialog and no list (`dialogs.not-asked`), no file opened and no link
//! — the focus stays where the person has it —, neither the clipboard (`control.clipboard`) nor the secrets
//! (`control.person-only`), whatever a person allowed; what it starts is the agent's, and the core refuses what is
//! closed to the agent (`Registry::set_agent_rule`).

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

use webcyclone_core::{
    ASKED_BY_PERSON_WITHIN, Allowed, CallOrigin, ErrorCode, Need, Permission, Registry, Scope,
    allows_host, allows_program,
    api::{
        self as api, BoxFuture,
        commands::Argument,
        decorations::Decoration,
        diagnostics::Diagnostic,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText},
        errors::ApiError,
        manifest::{FileScope, Permissions},
        pick_lists::PickAnchor,
        processes::{ProcessCommand, TerminalSize},
        search::SearchResult,
        status_bar::{ProgressReport, Status},
        storage::Store,
        texts::{Message, MessageArgument},
        vcs::FileStatus,
    },
    host_of, need_of, not_granted,
};

use crate::generated::Checks;

mod files;
mod handlers;

pub use files::ProjectFiles;
pub(crate) use handlers::filtered;

/// Who calls: one third-party plugin in one project. A clone is the same.
#[derive(Clone)]
pub struct Caller(Arc<Inner>);

struct Inner {
    plugin: String,
    /// `None`: the plugin may do nothing, such as one compiled to bytecode, of which nothing runs.
    project: Option<Project>,
    /// How deep the call whose code runs now is in a chain of commands that the plugin starts from its calls, as
    /// its instance last said (docs/decisions/0084).
    depth: AtomicU32,
    /// An agent of the control API started the call whose code runs now (docs/decisions/0097).
    by_agent: AtomicBool,
    /// The operation of the call whose code runs now, if it is one: `status-bar.progress` speaks of it (UI-10).
    operation: Mutex<Option<Arc<webcyclone_core::CallOperation>>>,
}

struct Project {
    registry: Registry,
    files: Arc<ProjectFiles>,
}

/// What a person allowed and what the manifest asks for.
struct Granted {
    granted: Arc<Permissions>,
    asked: Arc<Permissions>,
}

impl Caller {
    /// `plugin` in the project of `registry`: what it may do is what a person allowed it there.
    pub fn new(plugin: &str, registry: Registry, files: Arc<ProjectFiles>) -> Self {
        Self(Arc::new(Inner {
            plugin: plugin.to_owned(),
            project: Some(Project { registry, files }),
            depth: AtomicU32::new(0),
            by_agent: AtomicBool::new(false),
            operation: Mutex::default(),
        }))
    }

    /// A plugin that may do nothing.
    pub fn nobody(plugin: &str) -> Self {
        Self(Arc::new(Inner {
            plugin: plugin.to_owned(),
            project: None,
            depth: AtomicU32::new(0),
            by_agent: AtomicBool::new(false),
            operation: Mutex::default(),
        }))
    }

    pub fn plugin(&self) -> &str {
        &self.0.plugin
    }

    /// The call whose code runs now has `origin`: the instance says so when it learns which call runs.
    pub(crate) fn set_origin(&self, origin: CallOrigin) {
        self.0.depth.store(origin.depth, Ordering::SeqCst);
        self.0.by_agent.store(origin.by_agent, Ordering::SeqCst);
    }

    /// The call whose code runs now is the operation `operation`, or none: the instance says so with its origin.
    pub(crate) fn set_operation(&self, operation: Option<Arc<webcyclone_core::CallOperation>>) {
        *crate::lock(&self.0.operation) = operation;
    }

    /// An agent of the control API started the call whose code runs now.
    fn by_agent(&self) -> bool {
        self.0.by_agent.load(Ordering::SeqCst)
    }

    /// What is closed to the plugin in a call an agent started (docs/decisions/0097): `code` and why.
    fn closed_to_agents(&self, function: &str, code: ErrorCode, why: &str) -> Result<(), ApiError> {
        if !self.by_agent() {
            return Ok(());
        }
        Err(code.error(
            format!("plugin {}, {function}", self.0.plugin),
            format!("an agent of the control API started the call, and {why}"),
            "the call in a command a person started",
            "do it in a command that a person runs, from a key, Find Action or a button of a notification",
        ))
    }

    fn clipboard_of_agents(&self, function: &str) -> Result<(), ApiError> {
        self.closed_to_agents(
            function,
            ErrorCode::ControlClipboard,
            "the clipboard of the system is the person's: the control API does not touch it",
        )
    }

    fn secrets_of_agents(&self, function: &str) -> Result<(), ApiError> {
        self.closed_to_agents(
            function,
            ErrorCode::ControlPersonOnly,
            "the secrets of a plugin are used only in what a person started",
        )
    }

    /// Whether the plugin may name `command` — run it, or give it to the core to run when a person presses
    /// something (PL-14, AG-5, docs/decisions/0084): `Registry::may_name_command`.
    pub(crate) fn names_command(&self, command: &str, function: &str) -> Result<(), ApiError> {
        match &self.0.project {
            Some(project) => project
                .registry
                .may_name_command(&self.0.plugin, command, function),
            None => Err(not_granted(
                &self.0.plugin,
                function,
                &format!("command {command}"),
                &format!("run the command {command}"),
                None,
                false,
            )),
        }
    }

    /// The plugin asks the core to call it back about `about`, its window or its list: that call is one deeper than
    /// the call that asks, so that a window that refreshes itself from its content, or from commands that start each
    /// other, ends (docs/decisions/0087). Only its own: whose it is the service checks, and a name of another plugin
    /// leaves nothing behind.
    fn asks_back<T: webcyclone_core::Contributed>(&self, about: &str) {
        let Some(project) = &self.0.project else {
            return;
        };
        let owner = project.registry.find::<T>(about);
        if owner.is_some_and(|entry| entry.plugin.as_str() == self.0.plugin) {
            let depth = self.0.depth.load(Ordering::SeqCst).saturating_add(1);
            project
                .registry
                .note_requested_depth(&self.0.plugin, about, depth);
        }
    }

    /// Whether a person started a command of the plugin or did something in its window lately. In a call an agent
    /// started each check refuses first, with its own words ([`Caller::closed_to_agents`]): a person may have done
    /// something with the plugin while the agent's call waited (docs/decisions/0097).
    fn person_waits(&self) -> bool {
        self.0.project.as_ref().is_some_and(|project| {
            project
                .registry
                .asked_by_person(&self.0.plugin, ASKED_BY_PERSON_WITHIN)
        })
    }

    /// A command that moves the focus, and so what a person types — `editor.open-file` — runs only while a person
    /// waits for the plugin, as a dialog is shown (docs/decisions/0087): a file opened without them would take the
    /// keys they meant for another one, and the selection the plugin chose there.
    fn moves_focus(&self, function: &str, command: &str) -> Result<(), ApiError> {
        if !webcyclone_core::SHOWING_COMMANDS.contains(&command) {
            return Ok(());
        }
        self.closed_to_agents(
            function,
            ErrorCode::DialogsNotAsked,
            "the focus stays where the person has it: a file opened now would take the keys they type",
        )?;
        if self.person_waits() {
            return Ok(());
        }
        Err(ErrorCode::DialogsNotAsked.error(
            format!("plugin {}, {function}, command {command}", self.0.plugin),
            format!(
                "the command moves the focus, and what a person types goes there: no person started a command of the \
                 plugin or did something in its window in the last {} s",
                ASKED_BY_PERSON_WITHIN.as_secs()
            ),
            "a file opened while a person waits for it: in a command they started, from an element of its window",
            "show a notification with a button that runs a command of the plugin, and open the file in that command",
        ))
    }

    /// A dialog of the plugin is shown only shortly after a person started its command or did something in its
    /// window: what they type never goes into a dialog they did not open (docs/decisions/0084).
    fn asked_by_person(&self, function: &str) -> Result<(), ApiError> {
        self.closed_to_agents(
            function,
            ErrorCode::DialogsNotAsked,
            "nobody waits for a dialog: an agent never shows one to the person",
        )?;
        let asked = self.person_waits();
        match asked {
            true => Ok(()),
            false => Err(ErrorCode::DialogsNotAsked.error(
                format!("plugin {}, {function}", self.0.plugin),
                format!(
                    "no person started a command of the plugin or did something in its window in the last {} s",
                    ASKED_BY_PERSON_WITHIN.as_secs()
                ),
                "a dialog shown while a person waits for it: in a command they started",
                "show a notification with a button that runs a command of the plugin, and ask in that command",
            )),
        }
    }

    /// The file a call names is one the plugin may read, by its name and the places a person allowed, without the
    /// disk: for what only adds to what the editor shows about a file, such as diagnostics and decorations
    /// (docs/decisions/0084).
    fn names_readable_file(&self, function: &str, path: &str) -> Result<(), ApiError> {
        self.names_readable(function, path, path)
    }

    /// The same for a `path` that means the file `at`. The error says what the plugin wrote: where the home directory is,
    /// it learns with the permission only.
    fn names_readable(&self, function: &str, path: &str, at: &str) -> Result<(), ApiError> {
        let Granted { granted, asked } = self.granted();
        let files = self.files();
        let covers = |permissions: &Permissions| {
            files.is_some_and(|files| {
                files.covers_by_name(&scopes(permissions, false), at, self.plugin())
            })
        };
        if covers(&granted) {
            return Ok(());
        }
        let named = format!("file {path}");
        // What no permission opens says so; otherwise the error names the permission that would (review C, C-11).
        let closed = files.and_then(|files| files.closed_by_name(at, self.plugin()));
        if let Some(closed) = closed {
            let doing = format!("name the file {path}: it {closed}");
            return Err(not_granted(
                &self.0.plugin,
                function,
                &named,
                &doing,
                None,
                false,
            ));
        }
        let is_outside = std::path::Path::new(path).is_absolute() || path != at;
        let needed = match is_outside {
            true => Permission::ReadFiles(Scope::Path(path.to_owned())),
            false => Permission::ReadFiles(Scope::Project),
        };
        Err(not_granted(
            &self.0.plugin,
            function,
            &named,
            "name a file it may not read",
            Some(&needed),
            covers(&asked),
        ))
    }

    /// What a person allowed: nothing for a plugin that is not registered as a third-party one — code that runs
    /// in WASM is never trusted as a built-in plugin.
    fn granted(&self) -> Granted {
        let allowed = self
            .0
            .project
            .as_ref()
            .and_then(|project| project.registry.allowed(&self.0.plugin));
        match allowed {
            Some(Allowed::Granted { granted, asked }) => Granted { granted, asked },
            Some(Allowed::Everything) | None => Granted {
                granted: Arc::default(),
                asked: Arc::default(),
            },
        }
    }

    fn files(&self) -> Option<&Arc<ProjectFiles>> {
        self.0.project.as_ref().map(|project| &project.files)
    }

    /// Before a call of the plugin: the real paths of the documents that are open now are known, so that what
    /// answers from memory is checked by them.
    pub(crate) fn prepare(&self, open: Vec<Document>) -> BoxFuture<'static, ()> {
        let Some(files) = self.files() else {
            return Box::pin(async {});
        };
        let granted = self.granted().granted;
        if scopes(&granted, false).is_empty() {
            // It may read no file: nothing to find on the disk.
            return Box::pin(async {});
        }
        let open = open
            .into_iter()
            .map(|document| (document.path, document.version))
            .collect();
        files.refresh(open, granted)
    }

    /// `function` may use a helper for `kinds` only if its rule is one of them: the rules are the data, this code
    /// follows them.
    fn rule(&self, function: &str, kinds: &[Need]) -> Result<Need, ApiError> {
        match need_of(function) {
            Some(need) if kinds.contains(&need) => Ok(need),
            need => Err(ErrorCode::PermissionsNotGranted.error(
                format!("plugin {}, {function}", self.0.plugin),
                format!(
                    "the rule of `{function}` is {}, and its check is for {kinds:?}: a defect of WebCyclone",
                    need.map_or("absent".to_owned(), |need| need.to_string())
                ),
                "a check that follows `core::PERMISSION_RULES`",
                "report it as a defect of WebCyclone",
            )),
        }
    }

    fn refuse(&self, function: &str, named: &str, doing: &str, needed: &Permission) -> ApiError {
        let asked = needed.is_in(&Permission::all(&self.granted().asked));
        not_granted(&self.0.plugin, function, named, doing, Some(needed), asked)
    }

    /// A function that needs nothing.
    fn nothing(&self, function: &str) -> bool {
        self.rule(function, &[Need::Nothing]).is_ok()
    }

    /// A function whose contribution or number the host of the plugin checks (`Registry::host_of`).
    fn own(&self, function: &str) -> Result<(), ApiError> {
        self.rule(function, &[Need::Own]).map(|_| ())
    }

    fn own_later(&self, function: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        let own = self.own(function);
        Box::pin(async move { own })
    }

    /// A function for built-in plugins only.
    fn built_in(&self, function: &str) -> Result<(), ApiError> {
        self.rule(function, &[Need::BuiltInOnly])?;
        Err(not_granted(
            &self.0.plugin,
            function,
            "",
            &format!("call `{function}`: it is for built-in plugins only"),
            None,
            false,
        ))
    }

    fn built_in_later(&self, function: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        let refused = self.built_in(function);
        Box::pin(async move { refused })
    }

    /// A program, as the command writes it, of `processes` (PL-12, PL-14).
    fn program(&self, function: &str, program: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        let checked = self.rule(function, &[Need::Process]).and_then(|_| {
            match allows_program(&self.granted().granted, program) {
                true => Ok(()),
                false => Err(self.refuse(
                    function,
                    &format!("program {program}"),
                    &format!("run the program {program}"),
                    &Permission::Process(program.to_owned()),
                )),
            }
        });
        Box::pin(async move { checked })
    }

    /// One of the things a person allows without a place: the clipboard, the secrets.
    fn simple(
        &self,
        function: &str,
        need: Need,
        needed: Permission,
        doing: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let checked = self.rule(function, &[need]).and_then(|_| {
            match needed.is_in(&Permission::all(&self.granted().granted)) {
                true => Ok(()),
                false => Err(self.refuse(function, "", doing, &needed)),
            }
        });
        Box::pin(async move { checked })
    }

    /// Files, by their real paths: each of `paths` is one the plugin may read (or write, by the rule).
    fn files_of(
        &self,
        function: &'static str,
        paths: Vec<String>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let need = match self.rule(function, &[Need::ReadFiles, Need::WriteFiles]) {
            Ok(need) => need,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let write = need == Need::WriteFiles;
        let Granted { granted, asked } = self.granted();
        let Some(files) = self.files().cloned() else {
            let refused = not_granted(&self.0.plugin, function, "", "use files", None, false);
            return Box::pin(async move { Err(refused) });
        };
        if scopes(&granted, write).is_empty() {
            // Nothing of files is allowed: refused without the disk.
            let first = paths.first().cloned().unwrap_or_default();
            let refused = self.unread_file_error(function, &files, write, &asked, &first);
            return Box::pin(async move { Err(refused) });
        }
        let this = self.clone();
        Box::pin(async move {
            let found = files.find(paths, granted.clone()).await;
            let scopes = scopes(&granted, write);
            for file in &found {
                let allowed = file
                    .real
                    .as_ref()
                    .is_ok_and(|real| files.allows(&scopes, real, write, this.plugin()));
                if !allowed {
                    return Err(this.file_error(function, &files, write, &asked, file));
                }
            }
            Ok(())
        })
    }

    fn file_error(
        &self,
        function: &str,
        files: &ProjectFiles,
        write: bool,
        asked: &Permissions,
        found: &files::Found,
    ) -> ApiError {
        let kind = if write { "write" } else { "read" };
        let named = format!("file {}", found.name);
        let real = match &found.real {
            Ok(real) => real,
            Err(why) => {
                return ErrorCode::PermissionsUnknownFile.error(
                    format!("plugin {}, {function}, {named}", self.0.plugin),
                    format!("the real path of the file cannot be found: {why}"),
                    "a file, or a new file in a directory that exists, named without `..`",
                    match found.name.starts_with("~/") {
                        // The most likely mistake of someone who has just written it in `plugin.toml`.
                        true => "`~/` is a name in the project here: pass what `project.absolute-path` gives for it",
                        false => "check the path",
                    },
                );
            }
        };
        if let Some(why) = files.closed(real, write, self.plugin()) {
            return not_granted(
                &self.0.plugin,
                function,
                &named,
                &format!("{kind} this file: {} {why}", real.display()),
                None,
                false,
            );
        }
        let scope = match files.is_in_project(real) {
            true => Scope::Project,
            false => Scope::Path(real.parent().map_or_else(
                || real.display().to_string(),
                |dir| dir.display().to_string(),
            )),
        };
        let needed = match write {
            true => Permission::WriteFiles(scope),
            false => Permission::ReadFiles(scope),
        };
        let asked = needed.is_in(&Permission::all(asked));
        not_granted(
            &self.0.plugin,
            function,
            &named,
            &format!("{kind} this file: its real path is {}", real.display()),
            Some(&needed),
            asked,
        )
    }

    /// `permissions.not-granted` for a file of a plugin that may use no files: by its name, without the disk.
    fn unread_file_error(
        &self,
        function: &str,
        files: &ProjectFiles,
        write: bool,
        asked: &Permissions,
        path: &str,
    ) -> ApiError {
        let name = files.name(path).unwrap_or_else(|_| path.to_owned());
        let scope = match std::path::Path::new(&name).is_absolute() {
            false => Scope::Project,
            true => Scope::Path(
                std::path::Path::new(&name)
                    .parent()
                    .map_or_else(|| name.clone(), |dir| dir.display().to_string()),
            ),
        };
        let (kind, needed) = match write {
            true => ("write", Permission::WriteFiles(scope)),
            false => ("read", Permission::ReadFiles(scope)),
        };
        let asked = needed.is_in(&Permission::all(asked));
        not_granted(
            &self.0.plugin,
            function,
            &format!("file {name}"),
            &format!("{kind} files: it is not allowed any"),
            Some(&needed),
            asked,
        )
    }

    /// Whether the plugin may read an open document at `version`, by the real path found for that version: a
    /// document that has another version by now, such as one read again from the disk through a link, is not shown
    /// until its real path is found again before the next call (docs/decisions/0084).
    pub(crate) fn may_read_document(&self, path: &str, version: u32) -> bool {
        let Some(files) = self.files() else {
            return false;
        };
        let granted = self.granted().granted;
        let scopes = scopes(&granted, false);
        match files.document(path, version) {
            Some(Some(real)) => files.allows(&scopes, &real, false, self.plugin()),
            // Not known at this version, or without a real path: not shown.
            _ => false,
        }
    }

    /// Whether the plugin could read a document that was open, by what was found while it was: for the event of
    /// its closing.
    pub(crate) fn may_read_closed_document(&self, path: &str) -> bool {
        let Some(files) = self.files() else {
            return false;
        };
        let granted = self.granted().granted;
        let scopes = scopes(&granted, false);
        match files.last_known(path) {
            Some(Some(real)) => files.allows(&scopes, &real, false, self.plugin()),
            _ => false,
        }
    }

    /// Whether the plugin may read these files, looked at now on the disk: for events about files.
    pub(crate) async fn readable(&self, paths: Vec<String>) -> Vec<bool> {
        let count = paths.len();
        let Some(files) = self.files().cloned() else {
            return vec![false; count];
        };
        let granted = self.granted().granted;
        let scopes = scopes(&granted, false);
        if scopes.is_empty() {
            return vec![false; count];
        }
        let found = files.find(paths, granted.clone()).await;
        let readable = found.iter().map(|file| {
            file.real
                .as_ref()
                .is_ok_and(|real| files.allows(&scopes, real, false, self.plugin()))
        });
        let mut readable: Vec<bool> = readable.collect();
        readable.resize(count, false);
        readable
    }

    /// Whether the plugin may write all these files: for the edits of its quick fixes.
    pub(crate) fn writes(
        &self,
        function: &'static str,
        paths: Vec<String>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.files_of(function, paths)
    }
}

/// The places of files a plugin may read (writing gives reading) or write.
fn scopes(granted: &Permissions, write: bool) -> Vec<&FileScope> {
    match write {
        true => granted.files.write.iter().collect(),
        false => granted
            .files
            .read
            .iter()
            .chain(&granted.files.write)
            .collect(),
    }
}

/// The checks of the functions, in the order of the world. Each says which rule it follows.
impl Checks for Caller {
    fn documents_open_documents(&self, answer: Vec<Document>) -> Vec<Document> {
        if self
            .rule("documents.open-documents", &[Need::ReadFiles])
            .is_err()
        {
            return Vec::new();
        }
        answer
            .into_iter()
            .filter(|document| self.may_read_document(&document.path, document.version))
            .collect()
    }

    fn documents_active(&self, answer: Option<ActiveEditor>) -> Option<ActiveEditor> {
        self.rule("documents.active", &[Need::ReadFiles]).ok()?;
        answer.filter(|active| self.may_read_document(&active.path, active.version))
    }

    fn documents_language_of(&self, _path: &str, answer: String) -> String {
        match self.nothing("documents.language-of") {
            true => answer,
            false => String::new(),
        }
    }

    fn documents_text(&self, path: &str, answer: Option<DocumentText>) -> Option<DocumentText> {
        self.rule("documents.text", &[Need::ReadFiles]).ok()?;
        answer.filter(|text| self.may_read_document(path, text.version))
    }

    fn documents_read(&self, path: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.files_of("documents.read", vec![path.to_owned()])
    }

    fn documents_apply(&self, edits: &[DocumentEdits]) -> BoxFuture<'static, Result<(), ApiError>> {
        let paths = edits.iter().map(|edits| edits.path.clone()).collect();
        self.files_of("documents.apply", paths)
    }

    fn documents_save(&self, paths: &[String]) -> BoxFuture<'static, Result<(), ApiError>> {
        self.files_of("documents.save", paths.to_vec())
    }

    fn diagnostics_publish(
        &self,
        _provider: &str,
        path: &str,
        _version: &Option<u32>,
        _diagnostics: &[Diagnostic],
    ) -> Result<(), ApiError> {
        self.own("diagnostics.publish")?;
        self.names_readable_file("diagnostics.publish", path)
    }

    fn commands_execute(&self, command: &str, _args: &[Argument]) -> Result<(), ApiError> {
        const FUNCTION: &str = "commands.execute";
        self.rule(FUNCTION, &[Need::CommandOfOthers])?;
        self.names_command(command, FUNCTION)?;
        self.moves_focus(FUNCTION, command)?;
        // The command is one deeper than the call that starts it; the core ends the chain (`call.too-many`). In a call
        // of an agent it is the agent's: the core refuses what is closed to the agent (docs/decisions/0097).
        let origin = CallOrigin {
            depth: self.0.depth.load(Ordering::SeqCst),
            by_agent: self.by_agent(),
        };
        webcyclone_core::set_next_call_origin(origin.next());
        Ok(())
    }

    fn settings_get(&self, key: &str) -> Result<(), ApiError> {
        const FUNCTION: &str = "settings.get";
        self.rule(FUNCTION, &[Need::SettingOfOthers])?;
        let Some(project) = &self.0.project else {
            return Err(foreign_setting(&self.0.plugin, key, "an unknown plugin"));
        };
        let Some(entry) = project.registry.find::<api::settings::Setting>(key) else {
            // The service says that it is unknown.
            return Ok(());
        };
        let owner = entry.plugin.as_str();
        let is_of_the_core = matches!(owner, "ui" | "navigation" | "editor" | "app");
        if is_of_the_core && webcyclone_core::PERSONAL_SETTINGS.contains(&key) {
            return Err(foreign_setting(
                &self.0.plugin,
                key,
                "the person: it says what they have on their computer or what they write",
            ));
        }
        match owner == self.0.plugin || is_of_the_core {
            true => Ok(()),
            false => Err(foreign_setting(
                &self.0.plugin,
                key,
                &format!("the plugin {owner}"),
            )),
        }
    }

    fn tool_windows_refresh(&self, window: &str, _parent: &Option<String>) -> Result<(), ApiError> {
        self.own("tool-windows.refresh")?;
        self.asks_back::<api::tool_windows::ToolWindow>(window);
        Ok(())
    }

    fn tool_windows_show(&self, window: &str, _focus: bool) -> Result<(), ApiError> {
        self.own("tool-windows.show")?;
        self.asks_back::<api::tool_windows::ToolWindow>(window);
        Ok(())
    }

    fn tool_windows_toggle(&self, window: &str) -> Result<(), ApiError> {
        self.own("tool-windows.toggle")?;
        self.asks_back::<api::tool_windows::ToolWindow>(window);
        Ok(())
    }

    fn tool_windows_select(&self, _window: &str, _node: &str) -> Result<(), ApiError> {
        self.own("tool-windows.select")
    }

    fn project_root(&self, answer: String) -> String {
        match self.nothing("project.root") {
            true => answer,
            false => String::new(),
        }
    }

    fn project_read_directory(&self, path: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.files_of("project.read-directory", vec![path.to_owned()])
    }

    fn project_read_times(&self, path: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.files_of("project.read-times", vec![path.to_owned()])
    }

    fn project_absolute_path(&self, path: &str) -> Result<(), ApiError> {
        const FUNCTION: &str = "project.absolute-path";
        self.rule(FUNCTION, &[Need::ReadFiles])?;
        if !path.starts_with("~/") {
            return self.names_readable_file(FUNCTION, path);
        }
        // Without a home directory, or with `..`, it is no file: refused as one that the plugin may not read.
        let at = self.files().and_then(|files| files.at_home(path));
        self.names_readable(FUNCTION, path, at.as_deref().unwrap_or("/.."))
    }

    fn project_is_trusted(&self, answer: bool) -> bool {
        self.nothing("project.is-trusted") && answer
    }

    fn search_add(&self, _run: u32, results: &[SearchResult]) -> Result<(), ApiError> {
        const FUNCTION: &str = "search.add";
        self.own(FUNCTION)?;
        for result in results {
            if let api::search::SearchTarget::Command(target) = &result.target {
                self.names_command(&target.command, FUNCTION)?;
            }
        }
        Ok(())
    }

    fn status_bar_update(&self, _item: &str, status: &Option<Status>) -> Result<(), ApiError> {
        const FUNCTION: &str = "status-bar.update";
        self.own(FUNCTION)?;
        match status.as_ref().and_then(|status| status.command.as_deref()) {
            Some(command) => self.names_command(command, FUNCTION),
            None => Ok(()),
        }
    }

    /// Of the call whose code runs: the service hears which one (UI-10). Nothing is needed.
    fn status_bar_progress(&self, _report: &Option<ProgressReport>) -> Result<(), ApiError> {
        webcyclone_core::report_for(crate::lock(&self.0.operation).clone());
        Ok(())
    }

    fn notifications_show(
        &self,
        _notification: &str,
        _arguments: &[MessageArgument],
    ) -> Result<(), ApiError> {
        self.own("notifications.show")
    }

    fn notifications_hide(&self, _notification: &str) -> Result<(), ApiError> {
        self.own("notifications.hide")
    }

    fn background_start(&self, _task: &str) -> Result<(), ApiError> {
        self.built_in("background.start")
    }

    fn background_sleep(&self, _milliseconds: u32) {
        // Waiting is nothing to allow; the rule says so.
        let _ = self.nothing("background.sleep");
    }

    fn background_finish_before_leaving(
        &self,
        _task: &str,
        _doing: &Option<Message>,
    ) -> Result<(), ApiError> {
        self.built_in("background.finish-before-leaving")
    }

    fn background_take_turn(&self, _task: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("background.take-turn")
    }

    fn background_end_turn(&self, _task: &str) -> Result<(), ApiError> {
        self.built_in("background.end-turn")
    }

    fn background_want_turn(&self, _task: &str) -> Result<(), ApiError> {
        self.built_in("background.want-turn")
    }

    fn processes_start(
        &self,
        _process: &str,
        command: &ProcessCommand,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.program("processes.start", &command.program)
    }

    fn processes_write(&self, _process: u32, _data: &[u8]) -> Result<(), ApiError> {
        self.own("processes.write")
    }

    fn processes_close_input(&self, _process: u32) -> Result<(), ApiError> {
        self.own("processes.close-input")
    }

    fn processes_read(&self, _process: u32) -> BoxFuture<'static, Result<(), ApiError>> {
        self.own_later("processes.read")
    }

    fn processes_kill(&self, _process: u32) -> Result<(), ApiError> {
        self.own("processes.kill")
    }

    fn processes_finish_before_leaving(
        &self,
        _process: u32,
        _doing: &Message,
    ) -> Result<(), ApiError> {
        self.own("processes.finish-before-leaving")
    }

    fn processes_resize(&self, _process: u32, _size: &TerminalSize) -> Result<(), ApiError> {
        self.own("processes.resize")
    }

    fn processes_foreground(&self, _process: u32) -> Result<(), ApiError> {
        self.own("processes.foreground")
    }

    fn downloads_fetch(&self, _download: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("downloads.fetch")
    }

    fn downloads_find(&self, _download: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("downloads.find")
    }

    fn native_views_open(&self, _view: &str, _key: &str, _focus: bool) -> Result<(), ApiError> {
        self.built_in("native-views.open")
    }

    fn native_views_close(&self, _view: &str, _key: &str) -> Result<(), ApiError> {
        self.built_in("native-views.close")
    }

    fn vcs_set_statuses(&self, _provider: &str, _statuses: &[FileStatus]) -> Result<(), ApiError> {
        self.built_in("vcs.set-statuses")
    }

    fn vcs_bases_changed(
        &self,
        _provider: &str,
        _paths: &Option<Vec<String>>,
    ) -> Result<(), ApiError> {
        self.built_in("vcs.bases-changed")
    }

    fn vcs_watch(&self, _provider: &str, _directories: &[String]) -> Result<(), ApiError> {
        self.built_in("vcs.watch")
    }

    fn pick_lists_show(
        &self,
        list: &str,
        _context: &Option<String>,
        anchor: &PickAnchor,
    ) -> Result<(), ApiError> {
        const FUNCTION: &str = "pick-lists.show";
        self.own(FUNCTION)?;
        self.asks_back::<api::pick_lists::PickList>(list);
        // Over its own item of the status bar: a list over the branch of git is not of git.
        if let PickAnchor::StatusItem(item) = anchor {
            let owner = self.0.project.as_ref().and_then(|project| {
                let entry = project.registry.find::<api::status_bar::StatusItem>(item)?;
                Some(entry.plugin.as_str().to_owned())
            });
            if owner.as_deref().is_some_and(|owner| owner != self.0.plugin) {
                return Err(ErrorCode::PermissionsForeignContribution.error(
                    format!("plugin {}, {FUNCTION}, status item {item}", self.0.plugin),
                    format!(
                        "the status item {item} is of the plugin {}",
                        owner.unwrap_or_default()
                    ),
                    "a status item of the plugin, or the middle of the window",
                    "anchor the list over a status item of the plugin",
                ));
            }
        }
        self.asked_by_person(FUNCTION)
    }

    fn dialogs_ask_text(
        &self,
        _prompt: &str,
        _initial: &str,
        _error: &Option<Message>,
        _arguments: &[Argument],
    ) -> Result<(), ApiError> {
        self.own("dialogs.ask-text")?;
        self.asked_by_person("dialogs.ask-text")
    }

    fn dialogs_confirm(
        &self,
        _confirmation: &str,
        _texts: &[MessageArgument],
        _arguments: &[Argument],
    ) -> Result<(), ApiError> {
        self.own("dialogs.confirm")?;
        self.asked_by_person("dialogs.confirm")
    }

    fn terminals_run(
        &self,
        _title: &str,
        command: &ProcessCommand,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.program("terminals.run", &command.program)
    }

    fn terminals_wait(&self, _run: u32) -> BoxFuture<'static, Result<(), ApiError>> {
        self.own_later("terminals.wait")
    }

    fn terminals_stop(&self, _run: u32) -> Result<(), ApiError> {
        self.own("terminals.stop")
    }

    fn terminals_ended(
        &self,
        _provider: &str,
        _run: u32,
        _code: &Option<i32>,
    ) -> Result<(), ApiError> {
        self.built_in("terminals.ended")
    }

    fn system_open_url(&self, url: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        const FUNCTION: &str = "system.open-url";
        let checked = self.rule(FUNCTION, &[Need::Network]).and_then(|_| {
            self.closed_to_agents(
                FUNCTION,
                ErrorCode::DialogsNotAsked,
                "a link opens another application in front of the person, who does not wait for it",
            )?;
            let host = host_of(url);
            match host.as_deref() {
                // It brings another application to the front, as a dialog is shown (docs/decisions/0216).
                Some(host) if allows_host(&self.granted().granted, host) => {
                    match self.person_waits() {
                        true => Ok(()),
                        false => Err(not_waited_for(&self.0.plugin, FUNCTION)),
                    }
                }
                Some(host) => Err(self.refuse(
                    FUNCTION,
                    &format!("link {url}"),
                    &format!("open a link to the host {host}"),
                    &Permission::Network(host.to_owned()),
                )),
                // `mailto:` and the like: what is in it goes out, and there is no host to allow. Nor is there in a link whose
                // host a browser may read otherwise.
                None => Err(not_granted(
                    &self.0.plugin,
                    FUNCTION,
                    &format!("link {url}"),
                    "open a link without a host, such as `mailto:`, or with one that is not a name of a host",
                    None,
                    false,
                )),
            }
        });
        Box::pin(async move { checked })
    }

    fn storage_get(&self, _store: &Store, _key: &str) -> Result<(), ApiError> {
        self.own("storage.get")
    }

    fn storage_keys(&self, _store: &Store, _prefix: &str) -> Result<(), ApiError> {
        self.own("storage.keys")
    }

    fn storage_set(
        &self,
        _store: &Store,
        _key: &str,
        _value: &Option<String>,
    ) -> Result<(), ApiError> {
        self.own("storage.set")
    }

    fn storage_flush(&self, _store: &Store) -> BoxFuture<'static, Result<(), ApiError>> {
        self.own_later("storage.flush")
    }

    fn clipboard_read_text(&self) -> BoxFuture<'static, Result<(), ApiError>> {
        if let Err(error) = self.clipboard_of_agents("clipboard.read-text") {
            return Box::pin(async move { Err(error) });
        }
        self.simple(
            "clipboard.read-text",
            Need::ReadClipboard,
            Permission::ReadClipboard,
            "read the clipboard",
        )
    }

    fn clipboard_write_text(&self, _text: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        if let Err(error) = self.clipboard_of_agents("clipboard.write-text") {
            return Box::pin(async move { Err(error) });
        }
        self.simple(
            "clipboard.write-text",
            Need::WriteClipboard,
            Permission::WriteClipboard,
            "write to the clipboard",
        )
    }

    fn secrets_get(&self, _name: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        if let Err(error) = self.secrets_of_agents("secrets.get") {
            return Box::pin(async move { Err(error) });
        }
        self.simple(
            "secrets.get",
            Need::Secrets,
            Permission::Secrets,
            "read its secrets",
        )
    }

    fn secrets_set(&self, _name: &str, _value: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        if let Err(error) = self.secrets_of_agents("secrets.set") {
            return Box::pin(async move { Err(error) });
        }
        self.simple(
            "secrets.set",
            Need::Secrets,
            Permission::Secrets,
            "keep a secret",
        )
    }

    fn secrets_delete(&self, _name: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        if let Err(error) = self.secrets_of_agents("secrets.delete") {
            return Box::pin(async move { Err(error) });
        }
        self.simple(
            "secrets.delete",
            Need::Secrets,
            Permission::Secrets,
            "delete a secret",
        )
    }

    fn leaving_mark(&self, _doing: &Option<Message>) -> Result<(), ApiError> {
        self.own("leaving.mark")
    }

    fn decorations_set(
        &self,
        _source: &str,
        path: &str,
        _version: &Option<u32>,
        decorations: &[Decoration],
    ) -> Result<(), ApiError> {
        const FUNCTION: &str = "decorations.set";
        self.own(FUNCTION)?;
        self.names_readable_file(FUNCTION, path)?;
        // A click on its icon runs a command the plugin may name (docs/decisions/0084).
        for decoration in decorations {
            if let api::decorations::DecorationKind::GutterIcon(icon) = &decoration.kind
                && let Some(target) = &icon.command
            {
                self.names_command(&target.command, FUNCTION)?;
            }
        }
        Ok(())
    }

    // What a person does to plugins (docs/decisions/0081): never a third-party plugin.
    fn plugins_all(&self) -> Result<(), ApiError> {
        self.built_in("plugins.all")
    }

    fn plugins_console(&self, _plugin: &str, _count: u32) -> Result<(), ApiError> {
        self.built_in("plugins.console")
    }

    fn plugins_changed(&self, _after: u64) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.changed")
    }

    fn plugins_reload(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.reload")
    }

    fn plugins_set_enabled(
        &self,
        _plugin: &str,
        _enabled: bool,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.set-enabled")
    }

    fn plugins_freeze(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.freeze")
    }

    fn plugins_unfreeze(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.unfreeze")
    }

    fn plugins_show_folder(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.show-folder")
    }

    fn plugins_start_recording(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.start-recording")
    }

    fn plugins_stop_recording(&self, _plugin: &str) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.stop-recording")
    }

    fn plugins_agent_session(
        &self,
        _agent: &str,
        _program: &str,
        _arguments: &[String],
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.built_in_later("plugins.agent-session")
    }
}

/// `dialogs.not-asked` of a link: the browser would come over what the person does.
fn not_waited_for(plugin: &str, function: &str) -> ApiError {
    ErrorCode::DialogsNotAsked.error(
        format!("plugin {plugin}, {function}"),
        format!(
            "a link opens another application in front of the person: no person started a command of the plugin or did \
             something in its window in the last {} s",
            ASKED_BY_PERSON_WITHIN.as_secs()
        ),
        "a link opened while a person waits for it: in a command they started",
        "show a notification with a button that runs a command of the plugin, and open the link in that command",
    )
}

fn foreign_setting(plugin: &str, key: &str, owner: &str) -> ApiError {
    ErrorCode::PermissionsForeignSetting.error(
        format!("plugin {plugin}, settings.get, setting {key}"),
        format!("the plugin {plugin} may not read a setting of {owner}"),
        "a setting of the plugin itself or of the core",
        "read the plugin's own settings; another plugin keeps its settings to itself",
    )
}

#[cfg(test)]
mod measure;
#[cfg(test)]
mod tests;
