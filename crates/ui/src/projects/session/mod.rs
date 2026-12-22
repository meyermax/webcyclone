//! The set of open projects between two runs (REL-3, docs/decisions/0041): what the start opens again and how, what is
//! kept of a project and how it is put back. The file is [`file`], when it is written [`writer`], what the start reads
//! [`look`], what the person is told [`said`].

use std::path::{Path, PathBuf};

use webcyclone_core::{Registry, TrustLevel, api::tool_windows::ToolWindow};

use super::directory::Directory;
use crate::{editor, project::Project, tool_windows, window::State};

pub(crate) mod file;
pub(crate) mod look;
pub(crate) mod said;
pub(crate) mod writer;

use file::{ProjectState, TabPlace, TabPlaces, TreeState};

/// A project the start opens.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ToOpen {
    pub root: PathBuf,
    /// The directory of the command line as it was given: the person opened it.
    pub given: Option<PathBuf>,
    /// `None`: not looked at in time.
    pub directory: Option<Directory>,
}

/// The projects the start opens in their order, and which of them is in front.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Opens {
    pub projects: Vec<ToOpen>,
    pub front: Option<usize>,
}

/// The projects of the last run that are there, and the named directory, once if it is one of them. In front: the named
/// one, else the one that was in front (`active`) if it was looked at in time, else the first one that was; when none
/// was, the one that was in front waits there (docs/decisions/0044).
pub(crate) fn to_open(
    there: Vec<(PathBuf, Option<Directory>)>,
    named: Option<(PathBuf, Directory)>,
    active: Option<PathBuf>,
) -> Opens {
    let mut projects: Vec<ToOpen> = there
        .into_iter()
        .map(|(root, directory)| ToOpen {
            root,
            given: None,
            directory,
        })
        .collect();
    if let Some((given, directory)) = named {
        let known = projects.iter().position(|open| {
            let identity = open.directory.as_ref().and_then(|found| found.identity);
            directory.is(&open.root, identity)
        });
        let front = known.unwrap_or(projects.len());
        if known.is_none() {
            projects.push(ToOpen {
                root: directory.real.clone(),
                given: None,
                directory: None,
            });
        }
        projects[front].given = Some(given);
        projects[front].directory = Some(directory);
        return Opens {
            projects,
            front: Some(front),
        };
    }
    let active = active.and_then(|active| projects.iter().position(|open| open.root == active));
    let is_looked_at = |at: &usize| projects[*at].directory.is_some();
    let front = active
        .filter(is_looked_at)
        .or_else(|| (0..projects.len()).find(is_looked_at))
        .or(active)
        .or_else(|| (!projects.is_empty()).then_some(0));
    Opens { projects, front }
}

/// How the project of a window is now, without the place of the window, which the set knows; `kept`: the tabs whose files
/// could not be read again because their disk was away.
pub(crate) fn capture(s: &State, project: &Project, kept: &[TabPlace]) -> ProjectState {
    let root = project.paths.real_root().unwrap_or(project.paths.root());
    let tabs = s.editor.tabs.iter().map(|tab| TabPlace {
        path: tab.name.clone(),
        caret: editor::caret_of(tab),
        scroll: s.projects.scroll_of(tab.id),
    });
    let mut tabs = TabPlaces {
        tabs: tabs.collect(),
        active: s.editor.front().map(|tab| tab.name.clone()),
    };
    for kept in kept {
        if !tabs.tabs.iter().any(|tab| tab.path == kept.path) {
            tabs.tabs.push(kept.clone());
        }
    }
    let trees = tool_windows::kept_trees(s).into_iter();
    let trees = trees.map(|(window, tree)| TreeState { window, tree });
    ProjectState {
        tabs,
        places: s.shell.places.place_states(),
        windows: s.shell.places.known().to_vec(),
        trees: of_built_in(&project.registry, trees),
        content_tabs: tool_windows::kept_content_tabs(s)
            .into_iter()
            .map(|(window, tab)| file::ContentTabState { window, tab })
            .collect(),
        ..ProjectState::new(root.to_owned())
    }
}

/// The trees of the tool windows of the core and of the built-in plugins (docs/decisions/0140): a window of a
/// third-party plugin, or one that is not there, is not kept and not put back.
pub(crate) fn of_built_in(
    registry: &Registry,
    trees: impl IntoIterator<Item = TreeState>,
) -> Vec<TreeState> {
    let is_built_in = |state: &TreeState| {
        let entry = registry.find::<ToolWindow>(&state.window);
        let plugin = entry.and_then(|entry| registry.plugin(entry.plugin.as_str()));
        plugin.is_some_and(|plugin| plugin.trust != TrustLevel::ThirdParty)
    };
    trees.into_iter().filter(is_built_in).collect()
}

/// A file of a tab read again, or its place when the disk it is on is away; a file that is gone is `None`.
pub(crate) enum Tab {
    Read(Box<editor::Opened>, TabPlace),
    Away(TabPlace),
    Gone,
}

/// Reads the files of the tabs, in a task of the project (AR-4).
pub(crate) fn read_tabs(paths: &webcyclone_core::ProjectPaths, tabs: Vec<TabPlace>) -> Vec<Tab> {
    let configs = webcyclone_core::documents::editorconfig::EditorConfigs::new();
    let read = |place: TabPlace| match editor::read(paths, &configs, &place.path) {
        Ok(opened) => Tab::Read(Box::new(opened), place),
        // The file is gone while its directory is there: the tab goes. Else its disk is away, and the tab is kept for the
        // next run (docs/decisions/0044).
        Err(_) if is_gone(paths, &place.path) => Tab::Gone,
        Err(_) => Tab::Away(place),
    };
    tabs.into_iter().map(read).collect()
}

fn is_gone(paths: &webcyclone_core::ProjectPaths, name: &str) -> bool {
    let Ok(file) = paths.absolute(name) else {
        return true;
    };
    // A file that is there and is no text goes too: the editor has nothing to show of it.
    file.is_file() || file.parent().is_some_and(Path::is_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looked(root: &str, file: u64) -> (PathBuf, Option<Directory>) {
        let directory = Directory {
            real: root.into(),
            identity: Some((1, file)),
        };
        (root.into(), Some(directory))
    }

    fn roots(opens: &Opens) -> Vec<&str> {
        let roots = opens
            .projects
            .iter()
            .map(|open| open.root.to_str().unwrap());
        roots.collect()
    }

    /// REL-3: the projects of the last run in their order, the one that was in front in front; the first one when that one
    /// is not there; without any nothing.
    #[test]
    fn rs3_rel3_the_project_that_was_in_front_comes_in_front() {
        let there = || vec![looked("/a", 1), looked("/b", 2)];
        let opens = to_open(there(), None, Some("/b".into()));
        assert_eq!((roots(&opens), opens.front), (vec!["/a", "/b"], Some(1)));
        assert_eq!(to_open(there(), None, Some("/gone".into())).front, Some(0));
        assert_eq!(to_open(there(), None, None).front, Some(0));
        assert_eq!(
            to_open(Vec::new(), None, Some("/b".into())),
            Opens::default()
        );
    }

    /// REL-3 (docs/decisions/0044): a project that was not looked at in time is not in front while another one was; when
    /// none was, the one that was in front waits there.
    #[test]
    fn rs3_rel3_a_project_on_a_slow_disk_is_in_front_only_without_others() {
        let there = vec![(PathBuf::from("/slow"), None), looked("/b", 2)];
        assert_eq!(to_open(there, None, Some("/slow".into())).front, Some(1));
        let slow = vec![(PathBuf::from("/a"), None), (PathBuf::from("/b"), None)];
        assert_eq!(
            to_open(slow.clone(), None, Some("/b".into())).front,
            Some(1)
        );
        assert_eq!(to_open(slow, None, None).front, Some(0));
    }

    /// UI-8, REL-3: the named directory opens in front, after the ones of the last run; when it is one of them, by its
    /// path or by its file, it opens once, in its place.
    #[test]
    fn rs3_ui8_a_named_directory_is_in_front_and_opens_once() {
        let named = |real: &str, file| {
            let directory = Directory {
                real: real.into(),
                identity: Some((1, file)),
            };
            Some((PathBuf::from("given"), directory))
        };
        let there = || vec![looked("/a", 1), looked("/b", 2)];
        let opens = to_open(there(), named("/c", 3), Some("/a".into()));
        assert_eq!(roots(&opens), ["/a", "/b", "/c"]);
        assert_eq!(opens.front, Some(2));
        assert_eq!(opens.projects[2].given, Some("given".into()));
        assert_eq!(opens.projects[0].given, None);
        // The same directory by another real path.
        let opens = to_open(there(), named("/volumes/a", 1), Some("/b".into()));
        assert_eq!((roots(&opens), opens.front), (vec!["/a", "/b"], Some(0)));
        assert_eq!(opens.projects[0].given, Some("given".into()));
    }
}
