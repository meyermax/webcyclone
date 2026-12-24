//! The window Problems (NAV-5, N12, N41, docs/decisions/0184): what is wrong in the file in front and in all the files of
//! the project, each in a tab of the window. The rows are a tree of data ([`tree`]), so the keys, the menu and the agents
//! have them as any other tree; the tabs are in the title, where the native views have theirs.

pub mod bulb;
pub mod fixes;
pub mod intentions;
pub mod options;
pub mod tree;

#[cfg(test)]
mod tests;

use std::{
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    errors::ApiError,
    icons::Icon,
    tool_windows::TreeNode,
    values::Value,
};
use webcyclone_view_api::{ContentTab, ContentTabs};

use self::{
    options::{Options, ToShow},
    tree::ByFile,
};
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

/// A plugin that can find the errors of the files that are not open has a command of this name, `<plugin>.check-project`:
/// it starts a check and returns, and its error says why there is none. With the argument [`ONLY_STALE`] it starts one
/// only when what it found last is old. The tab of the project runs it whenever it is shown, so nothing is checked for a
/// window that nobody looks at (docs/decisions/0184).
pub const CHECK_PROJECT: &str = ".check-project";
pub const ONLY_STALE: &str = "only-stale";

/// The id of the row that says why a plugin did not check the project begins with it.
const NOT_CHECKED: &str = "not-checked:";

/// The id of the row that stands for the problems the options hide.
const HIDDEN: &str = "hidden";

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
    options: Options,
    /// The selected problem, on its way to the editor.
    to_show: Option<ToShow>,
}

impl ProblemsWindow {
    fn state(&self) -> MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The rows of the tab that is shown; the one of the project asks for a check, and says first why there is none.
    pub async fn rows(&self, shared: &Shared) -> Vec<TreeNode> {
        let tab = self.state().tab;
        let mut rows = match tab {
            Tab::File => Vec::new(),
            Tab::Project => check_project(shared).await,
        };
        let shown = self.shown(shared);
        match shown.is_empty() {
            true => rows.extend(self.hidden(shared)),
            false => rows.extend(tree::files(&shown)),
        }
        rows
    }

    /// An empty window reads as «there are no problems»: it says how many of them the options hide.
    fn hidden(&self, shared: &Shared) -> Option<TreeNode> {
        let count = self.of_the_tab(tree::problems(shared)).into_values();
        let count: usize = count.map(|found| found.len()).sum();
        (count > 0).then(|| TreeNode::new(HIDDEN, t!("editor.problems.hidden", count = count)))
    }

    /// The rows under a row.
    pub fn below(&self, shared: &Shared, parent: &str) -> Vec<TreeNode> {
        let problems = self.shown(shared);
        let grouped = self.state().options.grouped;
        tree::below(&problems, parent, grouped)
    }

    /// The problems of the tab that is shown, by their files.
    pub fn shown(&self, shared: &Shared) -> ByFile {
        let options = self.state().options;
        let mut all = tree::problems(shared);
        for found in all.values_mut() {
            found.retain(|problem| options.shows(problem.severity));
            options.sort(found);
        }
        all.retain(|_, found| !found.is_empty());
        let count = |found: &Vec<_>| found.len();
        let mut state = self.state();
        let of_the_file = state.file.as_ref().and_then(|file| all.get(file));
        state.counts = [
            of_the_file.map(count).unwrap_or_default(),
            all.values().map(count).sum(),
        ];
        drop(state);
        self.of_the_tab(all)
    }

    fn of_the_tab(&self, mut all: ByFile) -> ByFile {
        let state = self.state();
        if state.tab == Tab::File {
            all.retain(|path, _| Some(path) == state.file.as_ref());
        }
        all
    }
}

/// Asks every plugin that can check the project; a row for each one that did not.
async fn check_project(shared: &Shared) -> Vec<TreeNode> {
    let commands = shared.calls.registry().all::<Command>().into_iter();
    let checks = commands.filter(|command| command.value.id.ends_with(CHECK_PROJECT));
    let mut rows = Vec::new();
    for check in checks {
        let only_stale = Argument {
            name: ONLY_STALE.into(),
            value: Value::Boolean(true),
        };
        let id = check.value.id.as_str();
        let checked = match shared.calls.run_command(id, vec![only_stale]) {
            Ok(call) => call.await,
            Err(error) => Err(error),
        };
        if let Err(error) = checked {
            rows.push(not_checked(id, &error));
        }
    }
    rows
}

fn not_checked(command: &str, error: &ApiError) -> TreeNode {
    let message = error.message.lines().next().unwrap_or_default();
    TreeNode {
        icon: Some(Icon::Severity(Severity::Warning)),
        ..TreeNode::new(
            format!("{NOT_CHECKED}{command}"),
            t!("editor.problems.not_checked", reason = message),
        )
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
