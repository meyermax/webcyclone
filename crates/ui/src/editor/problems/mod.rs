//! The window Problems (NAV-5, N12, N41, docs/decisions/0184): what is wrong in the file in front and in all the files of
//! the project, each in a tab of the window. The rows are a tree of data ([`tree`]), so the keys, the menu and the agents
//! have them as any other tree; the tabs are in the title, where the native views have theirs.

pub mod tree;

#[cfg(test)]
mod tests;

use std::{
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use rust_i18n::t;
use webcyclone_view_api::{ContentTab, ContentTabs};

use self::tree::ByFile;
use super::{
    Editor,
    language::windows::{LanguageWindows, PROBLEMS_WINDOW, Shared},
};
use crate::tool_windows::DataTabs;

/// A tab of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The problems of the file in front.
    #[default]
    File,
    /// The ones of every file that is known to have some.
    Project,
}

/// In the order of the title.
pub const TABS: [Tab; 2] = [Tab::File, Tab::Project];

impl Tab {
    /// What the window keeps for the next run.
    pub fn id(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Project => "project",
        }
    }

    fn title(self, count: usize) -> String {
        let title = match self {
            Self::File => t!("editor.problems.file"),
            Self::Project => t!("editor.problems.project"),
        };
        match count {
            0 => title.into_owned(),
            count => format!("{title} {count}"),
        }
    }
}

/// Which problems the window shows. The window of the project and the handler of its rows share it.
#[derive(Clone, Default)]
pub struct ProblemsWindow(Arc<Mutex<Shown>>);

#[derive(Default)]
struct Shown {
    tab: Tab,
    /// The file in front.
    file: Option<String>,
    /// How many problems each tab has, in the order of [`TABS`]: as the rows were made last.
    counts: [usize; 2],
}

impl ProblemsWindow {
    fn state(&self) -> MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The problems of the tab that is shown, by their files.
    pub fn shown(&self, shared: &Shared) -> ByFile {
        let mut all = tree::problems(shared);
        let count = |found: &Vec<_>| found.len();
        let mut state = self.state();
        let of_the_file = state.file.as_ref().and_then(|file| all.get(file));
        state.counts = [
            of_the_file.map(count).unwrap_or_default(),
            all.values().map(count).sum(),
        ];
        if state.tab == Tab::File {
            all.retain(|path, _| Some(path) == state.file.as_ref());
        }
        all
    }
}

/// The tabs of the window, for its title.
struct Tabs(LanguageWindows);

impl DataTabs for Tabs {
    fn tabs(&self) -> ContentTabs {
        let state = self.0.problems.state();
        let tabs = TABS
            .iter()
            .zip(state.counts)
            .map(|(tab, count)| ContentTab {
                id: tab.id().into(),
                label: tab.title(count),
            });
        ContentTabs {
            tabs: tabs.collect(),
            selected: state.tab.id().into(),
        }
    }

    fn select(&self, id: &str) {
        let Some(tab) = TABS.into_iter().find(|tab| tab.id() == id) else {
            return;
        };
        self.0.problems.state().tab = tab;
        refresh(&self.0);
    }
}

/// The windows of the editors with tabs over their data, for the tool windows of the project.
pub fn data_tabs(windows: &LanguageWindows) -> Vec<(&'static str, Rc<dyn DataTabs>)> {
    vec![(PROBLEMS_WINDOW, Rc::new(Tabs(windows.clone())))]
}

/// The window asks for its rows again, if it is shown.
fn refresh(windows: &LanguageWindows) {
    if let Some(shared) = windows.shared() {
        let _ = shared.tool_windows.refresh(PROBLEMS_WINDOW.into(), None);
    }
}

/// The start of a frame: the tab of the file goes after the one in front.
pub(super) fn follow_the_front(editor: &Editor) {
    let Some(link) = &editor.link else {
        return;
    };
    let front = editor.current().map(|tab| &tab.name);
    let mut state = link.windows.problems.state();
    if state.file.as_ref() == front {
        return;
    }
    state.file = front.cloned();
    // The number in the title of the tab is the one of the file, also while another tab is shown.
    drop(state);
    refresh(&link.windows);
}
