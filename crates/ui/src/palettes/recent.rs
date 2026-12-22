//! Recent Files (NAV-7, docs/decisions/0032): the files the person was in, the one before the current first, so that
//! Enter goes back to it. Typing filters them and keeps their order; a closed file opens again where the caret was.
//!
//! The command is the one of `main`, `navigation.recent-files` of the plugin `navigation`, which the window on Rune
//! registers with this one command: Back, Forward, the Switcher, File Structure and the window Structure are the
//! editor's and the next stage's. Where the person is, the editor says to the core (`DocumentStore::set_active`, the
//! station R3); the palettes follow it on every frame.

use std::sync::Arc;

use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        text::Position,
    },
    fuzzy_score,
};
use webcyclone_view_api::{MainThreadCommands, MainThreadRequests, main_thread_commands};

use super::{Row, Target, matched};
use crate::{project::Project, window::State};

/// Command that opens Recent Files.
pub const RECENT_FILES: &str = "navigation.recent-files";

/// How many files the list keeps.
const KEPT: usize = 50;

/// A file of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    /// As the documents name it.
    pub path: String,
    /// Where the caret was when the person left it; it opens there again.
    pub place: Option<Position>,
}

/// The files the person was in, the last one first.
#[derive(Debug, Default)]
pub struct Recent {
    files: Vec<RecentFile>,
}

impl Recent {
    /// The person is in a file now, at a place.
    pub fn visit(&mut self, path: &str, place: Option<Position>) {
        self.files.retain(|file| file.path != path);
        self.files.insert(
            0,
            RecentFile {
                path: path.to_owned(),
                place,
            },
        );
        self.files.truncate(KEPT);
    }

    /// The caret moved in the current file.
    fn moved(&mut self, place: Position) {
        if let Some(first) = self.files.first_mut() {
            first.place = Some(place);
        }
    }

    pub fn files(&self) -> &[RecentFile] {
        &self.files
    }

    /// The rows for a query: the file before the current one first, the current one last; typing filters and keeps
    /// the order.
    pub fn rows(&self, query: &str, project: &Project) -> Vec<Row> {
        let current = project.documents.store().active().map(|active| active.path);
        let mut files: Vec<&RecentFile> = self.files.iter().collect();
        if let Some(at) = files
            .iter()
            .position(|file| Some(&file.path) == current.as_ref())
        {
            let file = files.remove(at);
            files.push(file);
        }
        let query = query.trim();
        let rows = files.into_iter().filter_map(|file| {
            if !query.is_empty() && fuzzy_score(query, &file.path).is_none() {
                return None;
            }
            let (directory, name) = match file.path.rsplit_once('/') {
                Some((directory, name)) => (Some(directory.to_owned()), name.to_owned()),
                None => (None, file.path.clone()),
            };
            Some(Row {
                matches: matched(query, &name),
                label: name,
                detail: directory,
                keys: None,
                available: true,
                group: None,
                target: Target::Recent(file.clone()),
            })
        });
        rows.collect()
    }
}

/// Follows where the person is: the active editor of the documents. Whether the list changed.
pub fn follow(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let Some(active) = project.documents.store().active() else {
        return false;
    };
    let recent = &mut s.palettes.recent;
    match recent.files.first() {
        Some(first) if first.path == active.path => {
            if first.place != Some(active.caret) {
                recent.moved(active.caret);
            }
            false
        }
        _ => {
            recent.visit(&active.path, Some(active.caret));
            true
        }
    }
}

/// Registers the plugin `navigation` with its command Recent Files; returns the requests of the command to the window.
/// A registry that has the plugin already keeps it: its window does the command.
pub fn register(project: &Project) -> MainThreadRequests {
    let (main_thread, requests) = main_thread_commands();
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(Arc::new(Navigation(main_thread))),
            ..Handlers::default()
        },
    };
    if let Err(error) = project.registry.register(plugin, TrustLevel::BuiltIn) {
        project.messages.not_used(vec![error]);
    }
    requests
}

fn manifest() -> Manifest {
    Manifest {
        id: "navigation".into(),
        name_key: "navigation.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: vec![
            Command {
                id: RECENT_FILES.into(),
                title_key: "commands.recent_files".into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into(),
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../locales/en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

struct Navigation(MainThreadCommands);

impl CommandHandler for Navigation {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.0.run(command, args).await })
    }
}
