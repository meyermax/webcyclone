//! Built-in plugin: what Search Everywhere and Find in Files find in the project (NAV-6, NAV-7, PL-10).
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3, docs/decisions/0019): the files come from
//! `project.read-directory`, the texts and the rules of `.gitignore` from `documents.read`, the results go to
//! `search.add`. The palette and the window of results are drawn by the core. Why it is made this way:
//! `docs/decisions/0028`.
//!
//! - The source `search.files` (kind `files`) matches the names of the files, the best first; a query with `/` at its
//!   end the ones of the directories. With the directory `node_modules` in its options it looks among the files of
//!   the libraries, which are read then.
//! - The source `search.text` (kind `text`) looks for a text, a whole word or a regular expression in the
//!   files, also in what is not saved. The directory `node_modules` means the libraries here too, and another directory
//!   that the rules of the project leave out is read when the query names it.
//! - The setting `search.excluded` leaves more files and directories out, besides the rules of `.gitignore`: a
//!   directory that is marked as excluded in the window Project is a line of it (U36, docs/decisions/0189).
//! - The background task `search.list` builds the list of files when the plugin is registered; the events
//!   of the project keep it up to date.

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    errors::ApiError,
    listeners::ProjectListener,
    manifest::{Contribution, Manifest, StringResource},
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchQuery, SearchSource},
    search_handler::SearchHandler,
    settings::Setting,
    settings_handler::SettingsHandler,
    values::{Value, ValueKind},
};

mod files;
mod folders;
mod fuzzy;
mod libraries;
mod names;
mod rules;
mod tasks;
mod text;

use files::Files;

/// The source of names of files.
pub const FILES: &str = "search.files";
/// The source of the text in files.
pub const TEXT: &str = "search.text";
/// The task that builds and updates the list of files.
pub const LIST: &str = "search.list";
/// What the search leaves out, written as in `.gitignore`.
pub const EXCLUDED: &str = "search.excluded";
/// The names that the tree of the project does not show; it is a setting of the plugin `project-tree` (L14).
const IGNORED: &str = "project-tree.ignored";
/// The task that reads the files of the libraries, when somebody asks for them.
pub const LIBRARIES: &str = "search.libraries";

pub fn plugin(host: Host) -> Plugin {
    let search = Arc::new(Search {
        host,
        files: Files::new(),
        libraries: Files::asleep(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            search_handler: Some(search.clone()),
            background_handler: Some(search.clone()),
            project_handler: Some(search.clone()),
            settings_handler: Some(search),
            ..Handlers::default()
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "search".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

/// The names of files and directories that are not found, wherever they are.
fn ignored(host: &Host) -> Vec<String> {
    match host.settings.get(IGNORED.into()) {
        Ok(Value::Texts(names)) => names,
        // Without the tree of the project there is no such setting.
        _ => Vec::new(),
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        SearchSource {
            id: FILES.into(),
            kind: SearchKind::Files,
        }
        .into(),
        SearchSource {
            id: TEXT.into(),
            kind: SearchKind::Text,
        }
        .into(),
        // The list is there before the first search.
        BackgroundTask {
            id: LIST.into(),
            at_start: true,
        }
        .into(),
        BackgroundTask {
            id: LIBRARIES.into(),
            at_start: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        Setting {
            key: EXCLUDED.into(),
            kind: ValueKind::Texts,
            default: Value::Texts(Vec::new()),
            description_key: "settings.excluded".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ]
}

struct Search {
    host: Host,
    files: Files,
    /// The files of `node_modules`, once somebody asked for them.
    libraries: Files,
}

impl Search {
    /// The names that are ignored are others than when the files were read: only the plugin that has the setting is told
    /// that it changed, so whoever looks for something asks.
    fn follow_the_ignored(&self) -> Result<(), ApiError> {
        match self.files.were_read_with(&ignored(&self.host)) {
            true => Ok(()),
            false => self.start_list(self.files.record_rescan(Vec::new())),
        }
    }

    fn start_list(&self, needed: bool) -> Result<(), ApiError> {
        match needed {
            true => self.host.background.start(LIST.into()),
            false => Ok(()), // it works and finds what was written down
        }
    }

    /// Somebody looks among the libraries: they are read, unless they are known.
    fn wake_libraries(&self) -> Result<(), ApiError> {
        match self.libraries.wake() {
            true => self.host.background.start(LIBRARIES.into()),
            false => Ok(()),
        }
    }
}

impl SearchHandler for Search {
    fn search(&self, source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.follow_the_ignored()?;
            match source.as_str() {
                FILES => match folders::wanted(&query.text) {
                    Some(wanted) => folders::search(&self.files, &self.host, query, wanted).await,
                    None if libraries::is_wanted(&query) => {
                        self.wake_libraries()?;
                        names::search(&self.libraries, &self.host, query).await
                    }
                    None => names::search(&self.files, &self.host, query).await,
                },
                TEXT if libraries::is_wanted(&query) => {
                    self.wake_libraries()?;
                    text::search_libraries(&self.libraries, &self.host, query).await
                }
                TEXT => text::search(&self.files, &self.host, query).await,
                _ => Err(unexpected("search source", &source)),
            }
        })
    }
}

impl BackgroundHandler for Search {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                LIST => self.files.work(&self.host).await,
                LIBRARIES => {
                    libraries::work(&self.libraries, &self.files, &self.host).await;
                    Ok(())
                }
                _ => Err(unexpected("background task", &task)),
            }
        })
    }
}

/// Within the 50 ms of an event only what happened is written down; the task reads the disk.
impl ProjectHandler for Search {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => Ok(()),
                ProjectEvent::FilesChanged(changes) => {
                    if libraries::are_changed(&changes) {
                        self.libraries.outdate();
                    }
                    let needed = self.files.record(changes);
                    self.start_list(needed)
                }
                ProjectEvent::Rescan(paths) => {
                    let needed = self.files.record_rescan(paths);
                    self.start_list(needed)
                }
            }
        })
    }
}

impl SettingsHandler for Search {
    /// Other files are left out from now on: the list is made anew.
    fn changed(&self, key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match key == EXCLUDED {
                true => self.start_list(self.files.record_rescan(Vec::new())),
                false => Ok(()),
            }
        })
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(what: &str, id: &str) -> ApiError {
    ApiError {
        code: "search.unexpected-call".into(),
        place: format!("plugin search, {what} {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}
