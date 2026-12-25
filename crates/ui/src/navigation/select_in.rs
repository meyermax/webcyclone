//! Select In (NV-08, UI-80, N27, docs/decisions/0185): a list of the places where the document in front can be shown —
//! the windows Project, Structure and Commit, the file manager of the system, the browser for a page, the window
//! Bookmarks for a file that has some. The windows are
//! the ones the program has: a plugin that is off takes its row with it.

use std::path::Path;

use rust_i18n::t;
use webcyclone_core::{
    api::{commands::Argument, errors::ApiError, tool_windows::ToolWindow},
    fuzzy_score,
};

use super::STRUCTURE;
use crate::{
    editor::{bookmarks::plugin as bookmarks, plugin::PATH},
    palettes::{Decor, Row, Target, matched},
    project::Project,
};

/// The windows of the plugins and the commands that select a file in them.
const PROJECT: &str = "project-tree.project";
const SELECT_IN_PROJECT: &str = "project-tree.select-path";
const COMMIT: &str = "git.commit-window";
const SELECT_IN_COMMIT: &str = "git.select-opened-file-in-changes";
const REVEAL_FILE: &str = crate::editor::files::REVEAL_FILE;

/// The files a browser shows as a page.
const PAGES: [&str; 4] = ["html", "htm", "xhtml", "svg"];

/// Where a file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Project,
    Structure,
    Commit,
    FileManager,
    Browser,
    Bookmarks,
}

/// The rows for the document: in the order of the reference, each with its number, which finds it as its name does.
pub(crate) fn rows(path: Option<&str>, query: &str, project: &Project) -> Vec<Row> {
    let Some(path) = path else {
        return Vec::new();
    };
    // A file from elsewhere is in no window of the project, but the ones about the text know it.
    let is_inside = !Path::new(path).is_absolute();
    let windows = project.registry.all::<ToolWindow>();
    let window = |place: Place, id: &str, available: bool| {
        let entry = windows.iter().find(|entry| entry.value.id == id)?;
        let title = &entry.value.title_key;
        let title = project.registry.text(entry.plugin.as_str(), title, "en");
        Some((place, title, entry.value.icon.clone(), available))
    };
    let extension = Path::new(path).extension().and_then(|it| it.to_str());
    let is_a_page = extension.is_some_and(|it| PAGES.contains(&it.to_ascii_lowercase().as_str()));
    let file_manager = t!("select_in.file_manager").into_owned();
    let browser = t!("select_in.browser").into_owned();
    let marked = bookmark_in(path, project);
    let places = [
        window(Place::Project, PROJECT, is_inside),
        window(Place::Structure, STRUCTURE, true),
        window(Place::Commit, COMMIT, is_inside),
        Some((Place::FileManager, file_manager, None, is_inside)),
        is_a_page.then_some((Place::Browser, browser, None, is_inside)),
        marked.and_then(|_| window(Place::Bookmarks, bookmarks::WINDOW, true)),
    ];
    let query = query.trim();
    let rows = places.into_iter().flatten().enumerate();
    let rows = rows.filter_map(|(index, (place, label, icon, available))| {
        let number = (index + 1).to_string();
        if !query.is_empty() && query != number && fuzzy_score(query, &label).is_none() {
            return None;
        }
        Some(Row {
            matches: matched(query, &label),
            label,
            detail: None,
            keys: Some(number),
            available,
            group: None,
            target: Target::SelectIn(place),
            decor: Decor {
                icon,
                ..Decor::default()
            },
        })
    });
    rows.collect()
}

/// Shows the file there.
pub(crate) fn select(place: Place, path: &str, project: &Project) -> Result<(), ApiError> {
    let with_the_path = |command: &str| {
        let arguments = vec![Argument::new(PATH, path)];
        project.runner.execute_by_person(command.into(), arguments)
    };
    let windows = &project.host.tool_windows;
    match place {
        Place::Project => with_the_path(SELECT_IN_PROJECT),
        // It follows the caret by itself.
        Place::Structure => windows.show(STRUCTURE.into(), true),
        Place::Commit => {
            windows.show(COMMIT.into(), true)?;
            project
                .runner
                .execute_by_person(SELECT_IN_COMMIT.into(), Vec::new())
        }
        Place::FileManager => with_the_path(REVEAL_FILE),
        Place::Browser => {
            let file = project.paths.resolve(path)?;
            (project.open_file)(&file, Some(project.paths.root()));
            Ok(())
        }
        Place::Bookmarks => {
            windows.show(bookmarks::WINDOW.into(), true)?;
            bookmark_in(path, project).map_or(Ok(()), |node| {
                windows.select(bookmarks::WINDOW.into(), node.id())
            })
        }
    }
}

/// The first bookmark of the lines of a file, or the one of the file itself, as the window Bookmarks names it.
fn bookmark_in(path: &str, project: &Project) -> Option<bookmarks::Node> {
    let all = project.bookmarks.bookmarks.lock();
    let first = all.in_file(path).first().copied();
    let found = first.or_else(|| all.whole(path));
    found.map(|bookmark| bookmarks::Node::Bookmark(bookmark.id))
}
