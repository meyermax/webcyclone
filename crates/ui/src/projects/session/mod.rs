//! The set of open projects between two runs (REL-3, docs/decisions/0041): what the start opens again and how, what is
//! kept of a project and how it is put back. The file is [`file`], when it is written [`writer`], what the start reads
//! [`look`], what the person is told [`said`].

use std::path::{Path, PathBuf};

use webcyclone_core::{ErrorCode, Registry, TrustLevel, api::tool_windows::ToolWindow};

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
/// could not be read again because their disk was away. A file outside of the project is not among the tabs: the next run
/// opens nothing outside of the projects.
pub(crate) fn capture(s: &State, project: &Project, kept: &[TabPlace]) -> ProjectState {
    let root = project.paths.real_root().unwrap_or(project.paths.root());
    let of_the_project = |name: &str| !Path::new(name).is_absolute();
    let place = |tab: &editor::tab::Tab| {
        of_the_project(&tab.name).then(|| TabPlace {
            path: tab.name.clone(),
            caret: editor::caret_of(tab),
            scroll: tab.scroll.get().into(),
            is_pinned: s.editor.is_pinned(tab.id),
        })
    };
    let tabs = editor::splits::kept::documents(&s.editor);
    let mut tabs = TabPlaces {
        tabs: tabs.into_iter().filter_map(place).collect(),
        splits: editor::splits::kept::kept(&s.editor, &place),
        active: s
            .editor
            .current()
            .map(|tab| tab.name.clone())
            .filter(|name| of_the_project(name)),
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
        places: s.view_modes.without_the_mode(s.shell.places.place_states()),
        arrangement: s
            .view_modes
            .arrangement_without_the_mode(s.shell.places.arrangement()),
        documentation: editor::language::documentation::kept(&s.editor),
        windows: s.shell.places.known().to_vec(),
        trees: of_built_in(&project.registry, trees),
        content_tabs: tool_windows::kept_content_tabs(s)
            .into_iter()
            .map(|(window, tab)| file::ContentTabState { window, tab })
            .collect(),
        file_types: editor::kinds::types::kept(&s.editor)
            .into_iter()
            .map(|(path, language)| file::FileTypeState { path, language })
            .collect(),
        history: s.editor.history.borrow().kept(s.editor.current().is_some()),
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

/// A file of a tab read again, or its place when the disk did not give it.
pub(crate) enum Tab {
    Read(Box<editor::Opened>, TabPlace),
    /// The root of the project cannot be reached, or the disk refuses to read the file: it may be there once the disk is.
    /// The tab is kept for the next run (docs/decisions/0044).
    Kept(TabPlace),
    /// It is not a text file of the project any more: not there while its project is, not a text, a name that leads out
    /// of the project. The tab goes, and nobody is told: the person sees the tabs that could be opened.
    Gone(TabPlace),
}

/// Reads the files of the tabs, in a task of the project (AR-4).
pub(crate) fn read_tabs(paths: &webcyclone_core::ProjectPaths, tabs: Vec<TabPlace>) -> Vec<Tab> {
    let configs = webcyclone_core::documents::editorconfig::EditorConfigs::new();
    let root = paths.root().canonicalize().ok();
    let read = |place: TabPlace| match read_tab(paths, root.as_deref(), &configs, &place.path) {
        Ok(opened) => Tab::Read(Box::new(opened), place),
        Err(NotRead::Gone) => Tab::Gone(place),
        Err(NotRead::Unreachable) => Tab::Kept(place),
    };
    tabs.into_iter().map(read).collect()
}

/// Why the file of a tab is not opened again: [`Tab::Gone`], [`Tab::Kept`].
enum NotRead {
    Gone,
    Unreachable,
}

/// The file of a tab, read, if it is a text file of the project: its name is a name of the project, and the file it leads
/// to, links followed, is inside the real root (SEC-2).
fn read_tab(
    paths: &webcyclone_core::ProjectPaths,
    real_root: Option<&Path>,
    configs: &webcyclone_core::documents::editorconfig::EditorConfigs,
    name: &str,
) -> Result<editor::Opened, NotRead> {
    // An absolute name and one that leads out are no names of the project.
    let file = paths.resolve(name).map_err(|_| NotRead::Gone)?;
    // Without the root nothing of the project can be told apart from a disk that is away.
    let real_root = real_root.ok_or(NotRead::Unreachable)?;
    let real = file.canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => NotRead::Gone,
        _ => NotRead::Unreachable,
    })?;
    if !real.starts_with(real_root) || !real.is_file() {
        return Err(NotRead::Gone);
    }
    editor::read(paths, configs, name).map_err(|error| {
        match error.code == ErrorCode::DocumentsUnreadable.as_str() {
            true => NotRead::Unreachable,
            false => NotRead::Gone,
        }
    })
}

/// Which of the tabs that opened is the current one: the one that was (`active`, its place among the ones asked for), else
/// the one after it, else the one before it. `opened`: their places in order.
pub(crate) fn current_of(opened: &[usize], active: Option<usize>) -> Option<usize> {
    let after = active.and_then(|active| opened.iter().find(|&&at| at >= active));
    after.or(opened.last()).copied()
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
