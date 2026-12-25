//! What the window Project does with the files of the project (RS-13, UI-13, UI-23, docs/decisions/0147, 0174):
//! commands of the core, since a plugin writes no disk itself (AR-3) and the contract has no such function. A file or a
//! directory is made, copied, moved — renamed too —, moved to the Trash of the system after the question of a person
//! ([`question`]), shown in the Finder. Carried over from `crates/editor/src/files.rs` of `gpui-final`.
//!
//! Only inside the project, and never the root of the project: neither by `..` nor through a symbolic link of a directory
//! that leads out of it ([`stays_inside`]). Nothing is written over: a name that is there is `editor.exists`. The writes
//! go through the layer of the core (docs/decisions/0114): a refusal of the system is the card of the window, as for
//! every write, and a directory copied in part says what is there. The tabs of a file that moved stay open with its new
//! path and its text, changes that are not saved and the history of undo; the tabs of what was deleted close
//! ([`tabs`]).
//!
//! The ones that change or take away files that are there — move and delete — only a person runs
//! (`core::PERSON_ONLY_COMMANDS`).

use std::{
    fmt,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use webcyclone_core::{
    Calls, ErrorCode, ProjectPaths, Runtime, SearchResults, SettingsStore,
    api::{
        BoxFuture,
        commands::{Argument, Command, Parameter},
        documents::Documents as _,
        errors::ApiError,
        manifest::Contribution,
        project::{ChangeKind, FileChange, ProjectEvent},
        values::{Value, ValueKind},
    },
    for_agent, is_for_agent, writes,
};

use super::{
    language::windows::{LanguageWindows, Usages},
    plugin::PATH,
    refactor::{
        asked::{self, Asked, DO_REFACTOR, Kind},
        copying::{COPY_TO, OPENS},
        declarations::MOVE_DECLARATIONS,
        delete::{self, Deletes, FIND_FILE_USAGES, SAFE_DELETE_FILE, Used},
        deleting::DELETE_SYMBOL,
        exports::CHANGE_EXPORT,
        interface_usages::EXTRACT_AN_INTERFACE,
        moving::{Services, Wanted},
        paths::{Move, directory, last},
        plan::{self, Plan},
        preview::Pending,
        signature::{changing::CHANGE_FUNCTION, object::CHANGE_PARAMETERS},
        symbol::{RENAME_SYMBOL, Rename},
    },
    requests::{Asker, Request},
};
use crate::messages::Messages;

pub(in crate::editor) mod deleted;
pub mod outside;
pub mod question;
pub(crate) mod several;
pub(in crate::editor) mod tabs;
pub(in crate::editor) mod to_git;

/// Makes a file (`path`) with the text [`BEGINS`], or an empty one, with the directories above it, and opens it.
pub const CREATE_FILE: &str = "editor.create-file";
/// What a new file has (U9, docs/decisions/0189).
const BEGINS: &str = "text";
/// Makes a directory (`path`), with the ones above it.
pub const CREATE_DIRECTORY: &str = "editor.create-directory";
/// Copies a file or a directory with what it has (`path`) to a path of the project that is not there (`to`).
pub const COPY_FILE: &str = "editor.copy-file";
/// Moves a file or a directory (`path`) to a path of the project that is not there (`to`): a rename in its directory,
/// or Cut and Paste. What names it in the project is changed with it as the setting [`asked::UPDATE_IMPORTS`] or the
/// arguments of [`asked`] say. Only a person runs it.
pub const MOVE_FILE: &str = "editor.move-file";
/// Asks the person whether to delete a file or a directory (`path`) and moves it to the Trash of the system. Only a
/// person runs it.
pub const DELETE_FILE: &str = "editor.delete-file";
/// The paths of the other files and directories that go with the one of `path` (U10, docs/decisions/0189).
pub const OTHERS: &str = "others";
/// Shows a file or a directory of the project (`path`) in the Finder.
pub const REVEAL_FILE: &str = "editor.reveal-file";

/// The argument with where a file goes.
pub const TO: &str = "to";

/// Shows a file in the Finder; the tests hear which one.
pub type Reveal = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, parameters: &[&str]| {
        let parameters = parameters.iter().map(|name| Parameter {
            name: (*name).into(),
            kind: ValueKind::Text,
            required: true,
        });
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: parameters.collect(),
        }
        .into()
    };
    // With required parameters: the project tree runs them with its rows, Find Action does not show them.
    vec![
        with_choices(
            command(CREATE_FILE, "editor.commands.create_file", &[PATH]),
            [Parameter {
                name: BEGINS.into(),
                kind: ValueKind::Text,
                required: false,
            }]
            .into_iter(),
        ),
        command(
            CREATE_DIRECTORY,
            "editor.commands.create_directory",
            &[PATH],
        ),
        with_choices(
            command(COPY_FILE, "editor.commands.copy_file", &[PATH, TO]),
            asked::of_a_copy(),
        ),
        with_choices(
            command(MOVE_FILE, "editor.commands.move_file", &[PATH, TO]),
            asked::parameters().chain([others()]),
        ),
        with_choices(
            command(DELETE_FILE, "editor.commands.delete_file", &[PATH]),
            [others()].into_iter(),
        ),
        command(REVEAL_FILE, "editor.commands.reveal_file", &[PATH]),
    ]
    .into_iter()
    .chain(asked::contributions())
    .collect()
}

/// What `create` makes.
enum Made {
    /// With this text.
    File(String),
    Directory,
}

/// The commands of the files, on the threads of the core.
#[derive(Clone)]
pub(super) struct Files {
    pub paths: Arc<ProjectPaths>,
    pub calls: Calls,
    pub runtime: Arc<dyn Runtime>,
    pub messages: Messages,
    pub asker: Asker,
    pub reveal: Option<Reveal>,
    pub settings: SettingsStore,
    /// The search of the project: which files name the one that moves.
    pub search: SearchResults,
    /// The documents come with the windows of the language, once the project has its services.
    pub windows: LanguageWindows,
}

impl Files {
    /// Runs a command of this module: `None` for another one. [`CREATE_FILE`] gives the name of the file to open,
    /// [`COPY_FILE`] when it is asked to.
    pub(super) async fn run(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<Option<String>, ApiError>> {
        let path = text(args, PATH).unwrap_or_default();
        Some(match command {
            CREATE_FILE => {
                let begins = text(args, BEGINS).unwrap_or_default();
                let made = self.create(command, path, Made::File(begins)).await;
                self.can_be_undone(&made).await;
                made.map(Some)
            }
            CREATE_DIRECTORY => {
                let made = self.create(command, path, Made::Directory).await;
                self.can_be_undone(&made).await;
                made.map(|_| None)
            }
            COPY_FILE => {
                let to = text(args, TO).unwrap_or_default();
                let is_on = |name| asked::said(args, name).unwrap_or_default();
                let opens = is_on(OPENS).then(|| to.clone());
                let made = self.copy(path, to.clone(), is_on(asked::REFERENCES)).await;
                self.can_be_undone(&made.clone().map(|()| to)).await;
                self.told_to_the_person(made).map(|_| opens)
            }
            COPY_TO => {
                let asked = self.ask_to_copy(path, text(args, TO)).await;
                self.told_to_the_person(asked)
            }
            SAFE_DELETE_FILE => {
                let mentions = asked::said(args, asked::MENTIONS);
                let others = texts(args, OTHERS);
                let done = self.delete_safely(&path, &others, mentions).await;
                self.told_to_the_person(done)
            }
            DELETE_SYMBOL => {
                let done = self.delete_symbol(args).await;
                self.told_to_the_person(done)
            }
            FIND_FILE_USAGES => {
                let done = self.find_usages(&path).await;
                self.told_to_the_person(done)
            }
            MOVE_FILE => {
                let to = text(args, TO).unwrap_or_default();
                let made = match texts(args, OTHERS).is_empty() {
                    true => self.move_with_its_names(path, to, args, false).await,
                    false => {
                        let (files, args) = (self.clone(), args.to_vec());
                        let work = async move { files.move_several(&path, &to, &args).await };
                        self.to_the_end(MOVE_FILE, Box::pin(work)).await
                    }
                };
                self.told_to_the_person(made)
            }
            asked::RENAME_FILE | asked::MOVE => {
                let kind = match command {
                    asked::MOVE => Kind::Move,
                    _ => Kind::Rename,
                };
                let to = text(args, TO);
                let others = texts(args, OTHERS);
                let asked = self.ask_where_to(command, kind, path, &others, to).await;
                self.told_to_the_person(asked)
            }
            DO_REFACTOR => {
                let done = self.do_what_was_shown().await;
                self.told_to_the_person(done)
            }
            RENAME_SYMBOL => {
                let (files, rename) = (self.clone(), Rename::of(args));
                let work = async move { files.rename_symbol(&rename).await };
                let done = self.to_the_end(RENAME_SYMBOL, Box::pin(work)).await;
                self.told_to_the_person(done)
            }
            CHANGE_EXPORT => {
                let (files, args) = (self.clone(), args.to_vec());
                let work = async move { files.change_export(&args).await };
                let done = self.to_the_end(CHANGE_EXPORT, Box::pin(work)).await;
                self.told_to_the_person(done)
            }
            CHANGE_PARAMETERS => {
                let (files, args) = (self.clone(), args.to_vec());
                let work = async move { files.change_parameters(&args).await };
                let done = self.to_the_end(CHANGE_PARAMETERS, Box::pin(work)).await;
                self.told_to_the_person(done)
            }
            CHANGE_FUNCTION => {
                let (files, args) = (self.clone(), args.to_vec());
                let work = async move { files.change_a_function(&args).await };
                let done = self.to_the_end(CHANGE_FUNCTION, Box::pin(work)).await;
                self.told_to_the_person(done)
            }
            EXTRACT_AN_INTERFACE => {
                let (files, args) = (self.clone(), args.to_vec());
                let work = async move { files.extract_an_interface(&args).await };
                let done = self.to_the_end(EXTRACT_AN_INTERFACE, Box::pin(work)).await;
                self.told_to_the_person(done)
            }
            MOVE_DECLARATIONS => {
                let (files, args) = (self.clone(), args.to_vec());
                let work = async move { files.move_declarations(&args).await };
                let done = self.to_the_end(MOVE_DECLARATIONS, Box::pin(work)).await;
                match done {
                    Ok(opens) => Ok(opens),
                    Err(error) => self.told_to_the_person(Err(error)),
                }
            }
            asked::CANCEL_REFACTORING => {
                let shared = self.windows.shared();
                shared.and_then(|shared| shared.take_preview());
                Ok(None)
            }
            DELETE_FILE => {
                let asked = self.ask_to_delete(&path, &texts(args, OTHERS)).await;
                self.told_to_the_person(asked)
            }
            REVEAL_FILE => {
                let shown = self.show(&path);
                self.told_to_the_person(shown)
            }
            _ => return None,
        })
    }

    /// Undo in the window Project asks whether to delete what was made (U34). What an agent makes has an undo of its own.
    async fn can_be_undone(&self, made: &Result<String, ApiError>) {
        if let Ok(name) = made
            && !is_for_agent()
        {
            let keep = |answer| Request::Made {
                name: name.clone(),
                answer,
            };
            // A window that is closed has no undo.
            let _ = self.asker.ask("what undo takes back", keep).await;
        }
    }

    /// What goes wrong is a card of the window as well: the project tree that runs these does not wait for them. The same
    /// words twice are one card.
    fn told_to_the_person(&self, done: Result<(), ApiError>) -> Result<Option<String>, ApiError> {
        match done {
            Ok(()) => Ok(None),
            Err(error) => {
                // A refusal of the process is the one card of the window already (docs/decisions/0114).
                if !writes::is_refused() {
                    self.messages.command_failed(error.clone());
                }
                Err(error)
            }
        }
    }

    /// Runs `work` to its end also when nobody waits for it any more: a write that the system refuses is tried for longer
    /// than a command may take, and what follows it — the tabs, the plugins — comes after it all the same.
    async fn to_the_end<T: Send + 'static>(
        &self,
        command: &str,
        work: BoxFuture<'static, Result<T, ApiError>>,
    ) -> Result<T, ApiError> {
        let (done, ended) = async_channel::bounded(1);
        let messages = self.messages.clone();
        let by_agent = is_for_agent();
        self.runtime.spawn(Box::pin(async move {
            let result = match by_agent {
                true => AsAnAgent(work).await,
                false => work.await,
            };
            if let Err(async_channel::SendError(Err(error))) = done.send(result).await
                && !writes::is_refused()
            {
                messages.command_failed(error);
            }
        }));
        ended.recv().await.unwrap_or_else(|_| {
            Err(ErrorCode::DocumentsNotOpen.error(
                format!("command {command}"),
                "the project is closed",
                "an open project",
                "open the project again",
            ))
        })
    }

    /// `editor.create-file` and `editor.create-directory` (UI-13). Returns the name of what was made.
    async fn create(&self, command: &str, path: String, what: Made) -> Result<String, ApiError> {
        if path.is_empty() {
            return Err(ErrorCode::ProjectInvalidPath.error(
                format!("command {command}"),
                "there is no path",
                "the path of a file or a directory of the project to make",
                "pass the argument `path`",
            ));
        }
        let name = inside(&self.paths, command, &path)?;
        let file = self.paths.resolve(&name)?;
        stays_inside(&self.paths, command, &name, &file)?;
        if file.symlink_metadata().is_ok() {
            return Err(exists(command, &name, &file));
        }
        let made = first_made(&self.paths, &name);
        let (paths, calls) = (self.paths.clone(), self.calls.clone());
        let place = command.to_owned();
        let work = async move {
            let (target, guard) = (file.clone(), paths.clone());
            let written = writes::write(
                &file,
                writes::Place::Project,
                writes::Kind::Whole,
                writes::Patience::Again,
                None,
                // Each try tells the layer of the writes how it ended: a refusal of the process is tried again and is the
                // one card of the window (docs/decisions/0114, 0147).
                move || {
                    is_inside(&guard, &target)?;
                    let made = || match &what {
                        Made::Directory => writes::create_dir_all(&target, None),
                        Made::File(begins) => {
                            if let Some(parent) = target.parent() {
                                writes::create_dir_all(parent, None)?;
                            }
                            writes::create_new(&target)?.write_all(begins.as_bytes())
                        }
                    };
                    told(&target, made())
                },
            );
            written.await.map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => exists(&place, &name, &file),
                _ => unwritable(&place, &name, &file, &error),
            })?;
            // Without waiting for the watch of the disk, which a project may not have.
            calls.project_event(ProjectEvent::FilesChanged(vec![FileChange {
                path: made,
                kind: ChangeKind::Created,
            }]));
            Ok(name)
        };
        self.to_the_end(command, Box::pin(work)).await
    }

    /// `editor.copy-file` (UI-23): the listeners of the project hear what came without waiting for the watch of the disk.
    /// A tab whose file went away and has the new name hears of it from the watch, and asks the person.
    /// `with_its_names`: the copy names the other files from where it is, and what it declares by its own name has the
    /// new one (N50), and the directories it goes to are made.
    async fn copy(&self, path: String, to: String, with_its_names: bool) -> Result<(), ApiError> {
        let found = existing(&self.paths, COPY_FILE, &path)?;
        let (name, file) = match with_its_names {
            true => place_of_a_copy(&self.paths, &found, &to)?,
            false => target(&self.paths, COPY_FILE, &found, &to)?,
        };
        let made = first_made(&self.paths, &name);
        let (paths, calls) = (self.paths.clone(), self.calls.clone());
        let services = self.services().filter(|_| with_its_names);
        let work = async move {
            copy_all(&paths, COPY_FILE, &found, &name, &file).await?;
            let named = match services {
                Some(services) => {
                    let change = Move {
                        from: found.name,
                        to: name,
                        is_directory: found.is_directory,
                    };
                    services.name_the_copy(&change).await
                }
                None => Ok(()),
            };
            // The copy is there, whatever became of its names.
            calls.project_event(ProjectEvent::FilesChanged(vec![FileChange {
                path: made,
                kind: ChangeKind::Created,
            }]));
            named
        };
        self.to_the_end(COPY_FILE, Box::pin(work)).await
    }

    /// The services of the refactorings; `None` while the project opens.
    fn services(&self) -> Option<Services> {
        let shared = self.windows.shared()?;
        Some(Services {
            search: self.search.clone(),
            documents: shared.documents.clone(),
            paths: self.paths.clone(),
        })
    }

    /// `editor.move-file` (UI-23, N17): the file goes, its tabs follow it, and what names it in the project is changed in
    /// the same step of undo; `joins`: in the one of the file that moved right before (U34).
    async fn move_with_its_names(
        &self,
        path: String,
        to: String,
        args: &[Argument],
        joins: bool,
    ) -> Result<(), ApiError> {
        let found = existing(&self.paths, MOVE_FILE, &path)?;
        let (name, file) = target(&self.paths, MOVE_FILE, &found, &to)?;
        // A tab whose file went away has the text of the person under this name: a tab that moves does not take it.
        let of_the_target = |answer| Request::IsOpen {
            name: name.clone(),
            answer,
        };
        let place = format!("command {MOVE_FILE}");
        if self.asker.ask(&place, of_the_target).await? {
            return Err(open_without_a_file(MOVE_FILE, &name));
        }
        let how = asked::how(args, &self.settings);
        let change = Move {
            from: found.name.clone(),
            to: name.clone(),
            is_directory: found.is_directory,
        };
        let plan = match self.services() {
            Some(services) if how.wanted != Wanted::default() => {
                services.moving(&change, how.wanted).await?
            }
            _ => Plan::default(),
        };
        if how.previews
            && !plan.is_empty()
            && let Some(shared) = self.windows.shared()
        {
            shared.show_preview(Pending::of_a_move(change, plan));
            return Ok(());
        }
        if how.asks && !plan.is_empty() {
            let asked = |answer| Request::Refactor {
                asked: Asked::Names { change, plan },
                answer,
            };
            return self.asker.ask(&place, asked).await;
        }
        self.make_the_move(found, name, file, plan, joins).await
    }

    /// `editor.move-file` of several (U10): they keep their names and go to the directory of `to` one after another, so
    /// that each finds the imports as the one before left them. What would stop one of them is found before the first goes.
    /// The person is asked about the imports of all of them once.
    async fn move_several(&self, path: &str, to: &str, args: &[Argument]) -> Result<(), ApiError> {
        let directory = directory(to);
        let mut moves = Vec::new();
        for found in all_existing(&self.paths, MOVE_FILE, path, &texts(args, OTHERS))? {
            let to = asked::join(directory, last(&found.name));
            if to == found.name {
                continue; // it is there already
            }
            let (to, file) = target(&self.paths, MOVE_FILE, &found, &to)?;
            let change = Move {
                from: found.name,
                to,
                is_directory: found.is_directory,
            };
            if moves.iter().any(|other: &Move| other.to == change.to) {
                return Err(exists(MOVE_FILE, &change.to, &file));
            }
            moves.push(change);
        }
        let how = asked::how(args, &self.settings);
        if (how.asks || how.previews)
            && let Some(services) = self.services()
        {
            let mut places = 0;
            for change in &moves {
                places += services.moving(change, how.wanted).await?.count().0;
            }
            if places > 0 {
                let asked = Asked::NamesOfSeveral {
                    paths: moves.into_iter().map(|change| change.from).collect(),
                    directory: directory.to_owned(),
                    places,
                };
                return self.ask(MOVE_FILE, asked).await;
            }
        }
        let args = [
            Argument::new(asked::REFERENCES, how.wanted.references),
            Argument::new(asked::MENTIONS, how.wanted.mentions),
        ];
        let _moving = moving(&self.asker).await;
        for (index, change) in moves.into_iter().enumerate() {
            self.move_with_its_names(change.from, change.to, &args, index > 0)
                .await?;
        }
        Ok(())
    }

    /// `editor.do-refactor`: the refactoring of the preview, without what the person left out. The disk may be another one
    /// since it was shown, so the paths are looked at again.
    async fn do_what_was_shown(&self) -> Result<(), ApiError> {
        let shared = self.windows.shared();
        match shared.and_then(|shared| shared.take_preview()) {
            Some(pending) => self.do_it(pending).await,
            None => Ok(()),
        }
    }

    /// `editor.rename-symbol` (N46): what is no code for sure is looked at by the person first, and so is what the new
    /// name meets.
    async fn rename_symbol(&self, rename: &Rename) -> Result<(), ApiError> {
        let services = self.services().zip(self.windows.shared());
        let Some((services, shared)) = services else {
            return Ok(());
        };
        let pending = services.renaming(&self.calls, rename).await?;
        if rename.previews || !pending.plan.is_only_code() {
            shared.show_preview(pending);
            return Ok(());
        }
        self.do_or_ask(RENAME_SYMBOL, pending).await
    }

    /// `editor.change-export` (N48).
    async fn change_export(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        match services.changing_an_export(args).await? {
            Some(pending) => self.do_or_ask(CHANGE_EXPORT, pending).await,
            None => Ok(()),
        }
    }

    /// `editor.change-parameters` (N48).
    async fn change_parameters(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        match services.changing_parameters(&self.calls, args).await? {
            Some(pending) => self.do_or_ask(CHANGE_PARAMETERS, pending).await,
            None => Ok(()),
        }
    }

    /// `editor.change-function` (N49).
    async fn change_a_function(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        if let Some(question) = services.who_passes(&self.calls, args).await? {
            let asked = Asked::Callers(Box::new(question));
            return self.ask(CHANGE_FUNCTION, asked).await;
        }
        let pending = services.changing_a_function(&self.calls, args).await?;
        self.show_or_do(CHANGE_FUNCTION, pending, args).await
    }

    /// `editor.extract-class-interface` (N47).
    async fn extract_an_interface(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        let pending = services.extracting_an_interface(&self.calls, args).await?;
        self.show_or_do(EXTRACT_AN_INTERFACE, pending, args).await
    }

    /// Shows a refactoring when its arguments ask for the preview, or does it.
    async fn show_or_do(
        &self,
        command: &'static str,
        pending: Option<Pending>,
        args: &[Argument],
    ) -> Result<(), ApiError> {
        let Some((pending, shared)) = pending.zip(self.windows.shared()) else {
            return Ok(());
        };
        if asked::said(args, asked::PREVIEW) == Some(true) {
            shared.show_preview(pending);
            return Ok(());
        }
        self.do_or_ask(command, pending).await
    }

    /// `editor.move-declarations` (N19). Returns the file they went to when it has to open.
    async fn move_declarations(&self, args: &[Argument]) -> Result<Option<String>, ApiError> {
        let Some((services, shared)) = self.services().zip(self.windows.shared()) else {
            return Ok(None);
        };
        let Some(pending) = services.moving_declarations(args).await? else {
            return Ok(None);
        };
        let is_on = |name| asked::said(args, name) == Some(true);
        if is_on(asked::PREVIEW) {
            shared.show_preview(pending);
            return Ok(None);
        }
        // With something in the way the person is asked first.
        let opens = is_on(OPENS) && pending.conflicts.is_empty();
        let to = pending.to.clone();
        self.do_or_ask(MOVE_DECLARATIONS, pending).await?;
        Ok(opens.then_some(to))
    }

    /// Does what the code says for sure; with something in the way the person says whether it goes on.
    async fn do_or_ask(&self, command: &str, pending: Pending) -> Result<(), ApiError> {
        if pending.conflicts.is_empty() {
            return self.do_it(pending).await;
        }
        self.ask(command, Asked::Conflicts(Box::new(pending))).await
    }

    async fn do_it(&self, pending: Pending) -> Result<(), ApiError> {
        let Pending { change, plan, .. } = pending;
        let Some(change) = change else {
            let Some(services) = self.services() else {
                return Ok(());
            };
            let made = plan.made();
            if !made.is_empty() {
                plan::is_current(&services.documents, &plan).await?;
            }
            for name in made {
                let empty = Made::File(String::new());
                self.create(CREATE_FILE, name, empty).await?;
            }
            let work = async move {
                let file_of = |name: &str| services.file_of(name);
                plan::apply(&services.documents, file_of, &plan, str::to_owned).await
            };
            self.to_the_end(DO_REFACTOR, Box::pin(work)).await?;
            // A window that is closed keeps nothing.
            let _ = self.ask(DO_REFACTOR, Asked::IsDone).await;
            return Ok(());
        };
        let found = existing(&self.paths, MOVE_FILE, &change.from)?;
        let (name, file) = target(&self.paths, MOVE_FILE, &found, &change.to)?;
        self.make_the_move(found, name, file, plan, false).await
    }

    /// The move of the file and the changes of the plan: all of it or, after an error, nothing.
    async fn make_the_move(
        &self,
        found: Found,
        name: String,
        file: PathBuf,
        plan: Plan,
        joins: bool,
    ) -> Result<(), ApiError> {
        let services = self.services();
        let (paths, calls, asker) = (self.paths.clone(), self.calls.clone(), self.asker.clone());
        let work = async move {
            let _moving = moving(&asker).await;
            move_one(&paths, MOVE_FILE, &found, &name, &file).await?;
            moved(&calls, &asker, &found.name, &name).await;
            let change = Move {
                from: found.name.clone(),
                to: name.clone(),
                is_directory: found.is_directory,
            };
            let done = match &services {
                Some(services) => {
                    let file_of = |name: &str| services.file_of(name);
                    let now = |name: &str| change.after(name);
                    plan::apply(&services.documents, file_of, &plan, now).await
                }
                None => Ok(plan::Done::default()),
            };
            let done = match done {
                Ok(done) => done,
                Err(error) => {
                    // Not one of the names was changed: the file goes back to where they say it is.
                    let there = Found {
                        name: name.clone(),
                        file,
                        is_directory: found.is_directory,
                    };
                    move_one(&paths, MOVE_FILE, &there, &found.name, &found.file).await?;
                    moved(&calls, &asker, &name, &found.name).await;
                    return Err(error);
                }
            };
            let keep = |answer| Request::Refactored {
                change,
                done,
                joins,
                answer,
            };
            // A window that is closed has no undo.
            let _ = asker.ask(&format!("command {MOVE_FILE}"), keep).await;
            Ok(())
        };
        self.to_the_end(MOVE_FILE, Box::pin(work)).await
    }

    /// `editor.rename-file` and `editor.move` (N17): the dialog about the file or the directory of `path`, or about the
    /// document in front.
    async fn ask_where_to(
        &self,
        command: &str,
        kind: Kind,
        path: String,
        others: &[String],
        to: Option<String>,
    ) -> Result<(), ApiError> {
        let mut all = match others.is_empty() {
            true => vec![self.found_or_in_front(command, path)?],
            false => all_existing(&self.paths, command, &path, others)?,
        };
        let found = all.remove(0);
        let others = all.into_iter().map(|found| found.name).collect();
        let asked = Asked::WhereTo {
            kind,
            found,
            others,
            to,
        };
        self.ask(command, asked).await
    }

    /// The file or the directory of a path; without one the document in front.
    fn found_or_in_front(&self, command: &str, path: String) -> Result<Found, ApiError> {
        let of_the_front = || {
            let shared = self.windows.shared()?;
            shared.documents.active().map(|active| active.path)
        };
        let path = match path.is_empty() {
            true => of_the_front().unwrap_or_default(),
            false => path,
        };
        existing(&self.paths, command, &path)
    }

    /// Opens a dialog of the refactorings.
    async fn ask(&self, command: &str, asked: Asked) -> Result<(), ApiError> {
        let ask = |answer| Request::Refactor { asked, answer };
        self.asker.ask(&format!("command {command}"), ask).await
    }

    /// `editor.copy-to` (N50).
    async fn ask_to_copy(&self, path: String, to: Option<String>) -> Result<(), ApiError> {
        let found = self.found_or_in_front(COPY_TO, path)?;
        self.ask(COPY_TO, Asked::Copy { found, to }).await
    }

    /// `editor.safe-delete-file` (N50): the question, then with its answer who names the file. The window deletes it, or
    /// shows the places.
    async fn delete_safely(
        &self,
        path: &str,
        others: &[String],
        mentions: Option<bool>,
    ) -> Result<(), ApiError> {
        let found = all_existing(&self.paths, SAFE_DELETE_FILE, path, others)?;
        let Some(mentions) = mentions else {
            return self.ask(SAFE_DELETE_FILE, Asked::Delete(found)).await;
        };
        let Some(services) = self.services() else {
            return Ok(());
        };
        let mut usages = Vec::new();
        for found in &found {
            let of_it = services.usages_of_a_file(&found.name, found.is_directory, mentions);
            usages.extend(of_it.await?);
        }
        // What goes with them does not hold them (U10).
        let goes = |path: &str| found.iter().any(|found| tabs::is_in(path, &found.name));
        usages.retain(|place| !goes(&place.path));
        let used = Used {
            name: delete::called(&found),
            usages,
            deletes: Deletes::Files(found),
        };
        self.ask(SAFE_DELETE_FILE, Asked::Used(Box::new(used)))
            .await
    }

    /// `editor.delete-symbol` (N50).
    async fn delete_symbol(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(services) = self.services() else {
            return Ok(());
        };
        let Some(deleted) = services.deleting(&self.calls, args).await? else {
            return Ok(());
        };
        let used = Used {
            name: deleted.pending.from.clone(),
            usages: deleted.used,
            deletes: Deletes::Symbol(Box::new(deleted.pending)),
        };
        self.ask(DELETE_SYMBOL, Asked::Used(Box::new(used))).await
    }

    /// `editor.find-file-usages` (N50): who names the file, in the window Find.
    async fn find_usages(&self, path: &str) -> Result<(), ApiError> {
        let found = existing(&self.paths, FIND_FILE_USAGES, path)?;
        let services = self.services().zip(self.windows.shared());
        let Some((services, shared)) = services else {
            return Ok(());
        };
        let usages = services.usages_of_a_file(&found.name, found.is_directory, false);
        shared.set_usages(Usages {
            name: last(&found.name).to_owned(),
            at: None,
            locations: usages.await?,
        });
        Ok(())
    }

    /// `editor.delete-file`: the window asks the person; the command ends when the question is there.
    async fn ask_to_delete(&self, path: &str, others: &[String]) -> Result<(), ApiError> {
        let found = all_existing(&self.paths, DELETE_FILE, path, others)?;
        let ask = |answer| Request::AskToDelete { found, answer };
        self.asker.ask(&format!("command {DELETE_FILE}"), ask).await
    }

    /// `editor.reveal-file`: the root too, whose row is the directory of the project. The system is asked on this thread
    /// of the core.
    fn show(&self, path: &str) -> Result<(), ApiError> {
        let name = self.paths.name(path)?;
        if Path::new(&name).is_absolute() {
            return Err(outside(REVEAL_FILE, path));
        }
        let file = self.paths.resolve(&name)?;
        if file.symlink_metadata().is_err() {
            return Err(not_found(REVEAL_FILE, &name));
        }
        if !name.is_empty() {
            stays_inside(&self.paths, REVEAL_FILE, &name, &file)?;
        }
        let shown = match &self.reveal {
            Some(reveal) => reveal(&file),
            None => webcyclone_core::reveal_with_the_system(&file, Some(self.paths.root())),
        };
        shown.map_err(|why| {
            ErrorCode::SystemCannotOpen.error(
                place(REVEAL_FILE, &name),
                format!("the file manager did not show it: {why}"),
                "a system with a file manager",
                "copy its path and open it yourself",
            )
        })
    }
}

/// Files move from now on: no undo takes back a part of what goes together until this is dropped (U34). A window that is
/// closed has no undo.
async fn moving(asker: &Asker) -> Option<Arc<()>> {
    let begin = |answer| Request::Moving { answer };
    asker.ask(&format!("command {MOVE_FILE}"), begin).await.ok()
}

/// The tabs follow what moved, then the listeners of the project hear of it, without waiting for the watch of the disk:
/// the plugins hear of the files with the documents under their new names. A window that is closed has no tabs to follow.
async fn moved(calls: &Calls, asker: &Asker, from: &str, to: &str) {
    let follow = |answer| Request::Moved {
        from: from.to_owned(),
        to: to.to_owned(),
        answer,
    };
    let _ = asker.ask(&format!("command {MOVE_FILE}"), follow).await;
    calls.project_event(came_and_went(to, from));
}

fn came_and_went(came: &str, went: &str) -> ProjectEvent {
    let change = |path: &str, kind| FileChange {
        path: path.to_owned(),
        kind,
    };
    ProjectEvent::FilesChanged(vec![
        change(came, ChangeKind::Created),
        change(went, ChangeKind::Deleted),
    ])
}

/// The undo of a move, on a thread of the core: what is at `from` goes back to `to`, unless something is there.
pub(super) async fn move_back(
    paths: &Arc<ProjectPaths>,
    calls: &Calls,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    let found = existing(paths, MOVE_FILE, from)?;
    let (name, file) = target(paths, MOVE_FILE, &found, to)?;
    move_one(paths, MOVE_FILE, &found, &name, &file).await?;
    calls.project_event(came_and_went(to, from));
    Ok(())
}

/// Whether a file or a directory can go to a path: what the dialogs say before they close.
pub(super) fn may_go(paths: &ProjectPaths, path: &str, to: &str) -> Result<(), ApiError> {
    let found = existing(paths, MOVE_FILE, path)?;
    target(paths, MOVE_FILE, &found, to).map(drop)
}

/// The files and the directories of the paths, `path` first (U10): one that is in another of them goes with it, so it is
/// left out.
fn all_existing(
    paths: &ProjectPaths,
    command: &str,
    path: &str,
    others: &[String],
) -> Result<Vec<Found>, ApiError> {
    let mut all: Vec<Found> = Vec::new();
    for path in [path].into_iter().chain(others.iter().map(String::as_str)) {
        let found = existing(paths, command, path)?;
        if all
            .iter()
            .any(|other| tabs::is_in(&found.name, &other.name))
        {
            continue;
        }
        all.retain(|other| !tabs::is_in(&other.name, &found.name));
        all.push(found);
    }
    Ok(all)
}

/// Whether a file or a directory can be copied to a path, whose directories may be missing.
pub(super) fn may_be_copied(paths: &ProjectPaths, path: &str, to: &str) -> Result<(), ApiError> {
    let found = existing(paths, COPY_FILE, path)?;
    place_of_a_copy(paths, &found, to).map(drop)
}

/// Whether code can go to a path (N19): the file that is there, or `None` for one that can be made.
pub(super) fn may_take_code(paths: &ProjectPaths, to: &str) -> Result<Option<PathBuf>, ApiError> {
    let name = inside(paths, MOVE_DECLARATIONS, to)?;
    let file = paths.resolve(&name)?;
    stays_inside(paths, MOVE_DECLARATIONS, &name, &file)?;
    if file.is_dir() {
        return Err(exists(MOVE_DECLARATIONS, &name, &file));
    }
    if file.symlink_metadata().is_ok() {
        return Ok(Some(file));
    }
    let mut above = file.ancestors().skip(1);
    let nearest = above.find(|directory| directory.symlink_metadata().is_ok());
    match nearest.is_some_and(Path::is_dir) {
        true => Ok(None),
        false => Err(no_directory(MOVE_DECLARATIONS, &name)),
    }
}

/// The command with the parameters that say what is changed with the file.
fn with_choices(command: Contribution, choices: impl Iterator<Item = Parameter>) -> Contribution {
    match command {
        Contribution::Command(mut command) => {
            command.parameters.extend(choices);
            Contribution::Command(command)
        }
        other => other,
    }
}

/// A future whose steps are a part of a call of an agent (docs/decisions/0102): the mark of the thread does not come to a
/// task by itself.
struct AsAnAgent<T>(BoxFuture<'static, T>);

impl<T> Future for AsAnAgent<T> {
    type Output = T;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<T> {
        for_agent(|| self.0.as_mut().poll(cx))
    }
}

/// The texts of an argument; none without it.
fn texts(args: &[Argument], name: &str) -> Vec<String> {
    let mut args = args.iter().filter(|argument| argument.name == name);
    let texts = args.find_map(|argument| match &argument.value {
        Value::Texts(texts) => Some(texts.clone()),
        _ => None,
    });
    texts.unwrap_or_default()
}

/// The parameter [`OTHERS`].
pub(super) fn others() -> Parameter {
    Parameter {
        name: OTHERS.into(),
        kind: ValueKind::Texts,
        required: false,
    }
}

/// The text of an argument.
fn text(args: &[Argument], name: &str) -> Option<String> {
    args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.clone()),
        _ => None,
    })
}

/// A file or a directory of the project that is there; a scratch file (`crate::scratches`) has its absolute path for a
/// name.
#[derive(Clone, Debug)]
pub struct Found {
    /// From the root of the project.
    pub name: String,
    pub file: PathBuf,
    pub is_directory: bool,
}

fn place(command: &str, name: &str) -> String {
    format!("command {command}, path {name}")
}

fn outside(command: &str, path: &str) -> ApiError {
    ErrorCode::ProjectOutsideRoot.error(
        place(command, path),
        "the path is not in the project",
        "a path relative to the root of the project",
        "pass the path of something inside the project",
    )
}

fn not_found(command: &str, name: &str) -> ApiError {
    ErrorCode::ProjectNotFound.error(
        place(command, name),
        "the project has no file or directory with this path",
        "the path of a file or a directory the project has",
        "read the directory again: it may have gone meanwhile",
    )
}

/// The name of a path of the project, not the root: the commands act inside the project only.
fn inside(paths: &ProjectPaths, command: &str, path: &str) -> Result<String, ApiError> {
    let name = paths.name(path)?;
    if Path::new(&name).is_absolute() {
        return Err(outside(command, path));
    }
    if name.is_empty() {
        return Err(ErrorCode::EditorProjectRoot.error(
            place(command, path),
            "the root of the project is not moved, renamed, deleted or copied",
            "the path of a file or a directory inside the project",
            "pass the path of something inside the project",
        ));
    }
    Ok(name)
}

/// The directory of a path is out of the project: a symbolic link leads there.
#[derive(Debug)]
struct LeadsOut(PathBuf);

impl fmt::Display for LeadsOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let to = self.0.display();
        write!(f, "its directory is a link to {to}, out of the project")
    }
}

impl std::error::Error for LeadsOut {}

/// Whether the directory of `file`, or the nearest one above it that is there, is in the project by its real path. The
/// last name of the path may be a link itself: it is moved, copied and deleted as a link, not as what it leads to.
fn is_inside(paths: &ProjectPaths, file: &Path) -> io::Result<()> {
    let real_root = match paths.real_root() {
        Some(real) => real.to_owned(),
        None => paths.root().canonicalize()?,
    };
    for directory in file.ancestors().skip(1) {
        // A link that leads nowhere is there too: what it would lead to is not known.
        if directory.symlink_metadata().is_err() {
            continue;
        }
        let real = directory.canonicalize()?;
        return match real.starts_with(&real_root) {
            true => Ok(()),
            false => Err(io::Error::other(LeadsOut(real))),
        };
    }
    Ok(())
}

/// What is copied cannot be read by its permissions: no refusal of a write, which another try or a new start of the
/// program would help (docs/decisions/0114).
#[derive(Debug)]
struct Unreadable {
    file: PathBuf,
    error: io::Error,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` cannot be read: {}",
            self.file.display(),
            self.error
        )
    }
}

impl std::error::Error for Unreadable {}

/// Opens a file to copy it.
fn open_to_copy(file: &Path) -> io::Result<std::fs::File> {
    std::fs::File::open(file).map_err(|error| match error.kind() {
        // EPERM is what a program that protects the machine answers while it decides: it is tried again.
        io::ErrorKind::PermissionDenied if error.raw_os_error() != Some(1) => {
            io::Error::other(Unreadable {
                file: file.to_owned(),
                error,
            })
        }
        _ => error,
    })
}

fn leads_out(error: &io::Error) -> Option<&LeadsOut> {
    error.get_ref()?.downcast_ref()
}

/// [`is_inside`] as the error of a command.
fn stays_inside(
    paths: &ProjectPaths,
    command: &str,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    is_inside(paths, file).map_err(|error| unwritable(command, name, file, &error))
}

/// The file or the directory of `path`, which must be there.
fn existing(paths: &ProjectPaths, command: &str, path: &str) -> Result<Found, ApiError> {
    let name = inside(paths, command, path)?;
    let file = paths.resolve(&name)?;
    let Ok(metadata) = file.symlink_metadata() else {
        return Err(not_found(command, &name));
    };
    stays_inside(paths, command, &name, &file)?;
    Ok(Found {
        name,
        file,
        is_directory: metadata.is_dir(),
    })
}

/// A path of the project where nothing is, and not inside `found`.
fn free(
    paths: &ProjectPaths,
    command: &str,
    found: &Found,
    to: &str,
) -> Result<(String, PathBuf), ApiError> {
    let name = inside(paths, command, to)?;
    if tabs::is_in(&name, &found.name) {
        return Err(ErrorCode::EditorIntoItself.error(
            place(command, &found.name),
            format!("`{name}` is in `{}` itself", found.name),
            "a place outside of the directory",
            "choose another place",
        ));
    }
    let file = paths.resolve(&name)?;
    match file.symlink_metadata() {
        Ok(_) => Err(exists(command, &name, &file)),
        Err(_) => Ok((name, file)),
    }
}

fn no_directory(command: &str, name: &str) -> ApiError {
    ErrorCode::ProjectNotFound.error(
        place(command, name),
        "the directory where it goes is not there",
        "a path in a directory the project has",
        "make the directory first, or choose another place",
    )
}

/// Where `found` goes: a path of the project that is not there, in a directory that is, and not inside `found`.
pub(crate) fn target(
    paths: &ProjectPaths,
    command: &str,
    found: &Found,
    to: &str,
) -> Result<(String, PathBuf), ApiError> {
    let (name, file) = free(paths, command, found, to)?;
    if !file.parent().is_some_and(Path::is_dir) {
        return Err(no_directory(command, &name));
    }
    stays_inside(paths, command, &name, &file)?;
    Ok((name, file))
}

/// Where the dialog Copy puts a copy of `found`: as [`target`], and the directories that are missing are made.
fn place_of_a_copy(
    paths: &ProjectPaths,
    found: &Found,
    to: &str,
) -> Result<(String, PathBuf), ApiError> {
    let (name, file) = free(paths, COPY_FILE, found, to)?;
    let mut above = file.ancestors().skip(1);
    let nearest = above.find(|directory| directory.symlink_metadata().is_ok());
    if !nearest.is_some_and(Path::is_dir) {
        return Err(no_directory(COPY_FILE, &name));
    }
    stays_inside(paths, COPY_FILE, &name, &file)?;
    Ok((name, file))
}

/// The first of the names of a path that is not there: what the listeners of the project hear was made.
fn first_made(paths: &ProjectPaths, name: &str) -> String {
    let names: Vec<&str> = name.split('/').collect();
    let mut prefixes = (1..=names.len()).map(|count| names[..count].join("/"));
    let made = prefixes.find(|prefix| {
        let path = paths.resolve(prefix);
        path.is_ok_and(|path| path.symlink_metadata().is_err())
    });
    made.unwrap_or_else(|| name.to_owned())
}

fn exists(command: &str, name: &str, file: &Path) -> ApiError {
    let what = match file.is_dir() {
        true => "a directory",
        false => "a file",
    };
    ErrorCode::EditorExists.error(
        place(command, name),
        format!("the project has {what} with this path: nothing is written over"),
        "the path of nothing in the project",
        "choose another name",
    )
}

/// The file of an open document is gone, its text is in the tab.
fn open_without_a_file(command: &str, name: &str) -> ApiError {
    ErrorCode::EditorExists.error(
        place(command, name),
        "a document with this path is open, though its file is not on the disk: its text would be lost",
        "the path of nothing in the project",
        "save or close that document first, or choose another name",
    )
}

/// Tells the layer of the writes how a try ended (docs/decisions/0047, 0114): a refusal of this process is tried again
/// and is the card of the window when the tries end.
fn told<T>(file: &Path, tried: io::Result<T>) -> io::Result<T> {
    match tried {
        Ok(value) => {
            writes::wrote(writes::Place::Project);
            Ok(value)
        }
        Err(error) => Err(writes::failed_to_write(writes::Place::Project, file, error)),
    }
}

/// What a write that failed says.
fn unwritable(command: &str, name: &str, file: &Path, error: &io::Error) -> ApiError {
    if let Some(out) = leads_out(error) {
        return ErrorCode::ProjectOutsideRoot.error(
            place(command, name),
            format!("the path leads out of the project: {out}"),
            "a path whose directories are in the project",
            "do it in the directory that the link leads to, with another program",
        );
    }
    let failure =
        writes::Failure::found_in(error).unwrap_or_else(|| writes::Failure::of(error, file));
    ErrorCode::DocumentsUnwritable.error(
        place(command, name),
        format!("it cannot be written: {error}"),
        "a path in a directory the user may write to",
        failure.fix(),
    )
}

/// One step of the system: what another process put at the new path meanwhile is never replaced.
async fn move_one(
    paths: &Arc<ProjectPaths>,
    command: &str,
    found: &Found,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    let (from, to, guard) = (found.file.clone(), file.to_owned(), paths.clone());
    let moved = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            is_inside(&guard, &from)?;
            is_inside(&guard, &to)?;
            told(&to, writes::rename_no_replace(&from, &to))
        },
    );
    moved.await.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => exists(command, name, file),
        _ => unwritable(command, name, file, &error),
    })
}

/// What a copy of a directory makes, in order: the directories before what they have.
#[derive(Clone)]
enum Step {
    Directory(PathBuf),
    File(PathBuf),
    Link(PathBuf, PathBuf),
}

impl Step {
    /// From what is copied; empty for itself.
    fn relative(&self) -> &Path {
        match self {
            Self::Directory(relative) | Self::File(relative) | Self::Link(relative, _) => relative,
        }
    }
}

/// How far a copy came: a try that the system refused goes on from there (docs/decisions/0114).
#[derive(Default)]
struct Copying {
    steps: Option<Vec<Step>>,
    done: usize,
}

/// A file, or a directory with what it has; links are copied as links. A directory copied in part stays, and the
/// error says how much of it is there. A thing of another place has an absolute name (U33).
async fn copy_all(
    paths: &Arc<ProjectPaths>,
    command: &str,
    found: &Found,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    let copying = Arc::new(Mutex::new(Copying::default()));
    let (from, to, guard) = (found.file.clone(), file.to_owned(), paths.clone());
    let progress = copying.clone();
    let is_of_the_project = !Path::new(&found.name).is_absolute();
    let copied = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            if is_of_the_project {
                is_inside(&guard, &from)?;
            }
            is_inside(&guard, &to)?;
            if let Some(parent) = to.parent().filter(|parent| !parent.is_dir()) {
                told(parent, writes::create_dir_all(parent, None))?;
            }
            let mut copying = progress.lock().unwrap_or_else(PoisonError::into_inner);
            if copying.steps.is_none() {
                copying.steps = Some(steps(&from)?);
            }
            let steps = copying.steps.clone().unwrap_or_default();
            for step in &steps[copying.done..] {
                let made = under(&to, step.relative());
                told(&made, copy_step(&from, &made, step))?;
                copying.done += 1;
            }
            Ok(())
        },
    );
    copied.await.map_err(|error| {
        let copying = copying.lock().unwrap_or_else(PoisonError::into_inner);
        let total = copying.steps.as_ref().map_or(0, Vec::len);
        match (copying.done, error.kind()) {
            (0, io::ErrorKind::AlreadyExists) => exists(command, name, file),
            (0, _) => unwritable(command, name, file, &error),
            (done, _) => ErrorCode::EditorPartlyDone.error(
                place(command, name),
                format!(
                    "{done} of the {total} files and directories of `{}` are copied to `{name}`, the rest is not: \
                     {error}",
                    found.name
                ),
                "a copy of the whole directory",
                "look at what is there, delete what is not needed and copy again",
            ),
        }
    })
}

/// `relative` of `path`, or `path` itself: `join` of the empty path would add a separator, and a file is then a directory
/// to the system.
fn under(path: &Path, relative: &Path) -> PathBuf {
    match relative.as_os_str().is_empty() {
        true => path.to_owned(),
        false => path.join(relative),
    }
}

/// The steps of a copy of `from`: itself, then what it has, a directory before what is in it.
fn steps(from: &Path) -> io::Result<Vec<Step>> {
    steps_up_to(from, usize::MAX).map(Option::unwrap_or_default)
}

/// The same; `None` when there are more than `most`.
fn steps_up_to(from: &Path, most: usize) -> io::Result<Option<Vec<Step>>> {
    let mut steps = Vec::new();
    let mut waiting = vec![PathBuf::new()];
    while let Some(relative) = waiting.pop() {
        if steps.len() == most {
            return Ok(None);
        }
        let path = under(from, &relative);
        let metadata = path.symlink_metadata()?;
        if metadata.is_symlink() {
            steps.push(Step::Link(relative, std::fs::read_link(&path)?));
        } else if metadata.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(&path)?
                .map(|entry| entry.map(|entry| relative.join(entry.file_name())))
                .collect::<io::Result<_>>()?;
            entries.sort();
            entries.reverse();
            steps.push(Step::Directory(relative));
            waiting.extend(entries);
        } else {
            steps.push(Step::File(relative));
        }
    }
    Ok(Some(steps))
}

/// Makes `made`, the copy of a step of `from`.
fn copy_step(from: &Path, made: &Path, step: &Step) -> io::Result<()> {
    let source = under(from, step.relative());
    match step {
        // What another program made there meanwhile is not mixed with the copy.
        Step::Directory(relative) if relative.as_os_str().is_empty() && made.exists() => {
            Err(io::ErrorKind::AlreadyExists.into())
        }
        // Made in a try before this one.
        Step::Directory(_) if made.is_dir() => Ok(()),
        Step::Directory(_) => writes::create_dir_all(made, None).and_then(|()| {
            let mode = std::fs::metadata(&source)?.permissions();
            std::fs::set_permissions(made, mode)
        }),
        Step::File(_) => {
            let mut reading = open_to_copy(&source)?;
            let mut writing = writes::create_new(made)?;
            let copied = io::copy(&mut reading, &mut writing)
                .and_then(|_| writing.sync_all())
                .and_then(|()| std::fs::set_permissions(made, reading.metadata()?.permissions()));
            if copied.is_err() {
                // Not a copy: the next try makes it again.
                drop(writing);
                let _ = std::fs::remove_file(made);
            }
            copied
        }
        #[cfg(unix)]
        Step::Link(_, target) => writes::symlink(target, made),
        #[cfg(not(unix))]
        Step::Link(relative, _) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("`{}` is a link", relative.display()),
        )),
    }
}

/// Moves what the person agreed to delete to the Trash of the system: the end of the write, and the error the person
/// reads; `None` for a refusal of the process, which is the one card of the window already (docs/decisions/0114).
pub(crate) async fn to_the_trash(
    paths: Arc<ProjectPaths>,
    found: &Found,
) -> Result<(), Option<ApiError>> {
    let file = found.file.clone();
    let is_outside = Path::new(&found.name).is_absolute();
    let trashed = writes::write(
        &found.file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            if !is_outside {
                is_inside(&paths, &file)?;
            }
            told(&file, writes::trash(&file))
        },
    );
    trashed.await.map_err(|error| {
        if writes::is_refused() {
            return None;
        }
        let is_refusal =
            writes::Failure::found_in(&error) == Some(writes::Failure::RefusedToProcess);
        if is_refusal || leads_out(&error).is_some() {
            return Some(unwritable(DELETE_FILE, &found.name, &found.file, &error));
        }
        Some(ErrorCode::EditorNotTrashed.error(
            place(DELETE_FILE, &found.name),
            format!("it did not go to the Trash, so it is where it was: {error}"),
            "a file or a directory on a disk with the Trash of the system",
            "delete it in the Finder",
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rs13_ui23_a_copy_makes_a_directory_before_what_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a");
        std::fs::create_dir_all(from.join("b")).unwrap();
        std::fs::write(from.join("b/c.ts"), "c").unwrap();
        std::fs::write(from.join("d.ts"), "d").unwrap();
        let steps = steps(&from).unwrap();
        let shown = steps.iter().map(|step| {
            let kind = match step {
                Step::Directory(_) => "dir",
                Step::File(_) => "file",
                Step::Link(..) => "link",
            };
            format!("{kind} {}", step.relative().display())
        });
        let shown: Vec<String> = shown.collect();
        assert_eq!(shown, ["dir ", "dir b", "file b/c.ts", "file d.ts"]);
    }
}
