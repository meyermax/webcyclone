//! The window Problems (NAV-5, N12, N41, N44, docs/decisions/0184): what is wrong in the file in front, in all the files
//! of the project and in what a person inspected, each in a tab of the window. The rows are a tree of data ([`tree`]), so
//! the keys, the menu and the agents have them as any other tree; the tabs are in the title, where the native views have
//! theirs.

pub mod bulb;
pub mod by_an_agent;
pub mod fixes;
pub mod inspection;
pub mod intentions;
pub mod options;
pub mod tree;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    errors::ApiError,
    icons::Icon,
    languages::Location,
    tool_windows::TreeNode,
    values::Value,
};
use webcyclone_view_api::{ContentTab, ContentTabs};

use self::{
    inspection::Inspection,
    options::{Options, ToShow},
    tree::ByFile,
};
use super::{
    Editor,
    language::windows::{LanguageWindows, PROBLEMS_WINDOW, Shared},
};
use crate::{tool_windows::TabsOfTree, window::State};

/// A tab of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The problems of the file in front.
    #[default]
    File,
    /// The ones of every file that is known to have some.
    Project,
    /// The ones of what Inspect Code… looked through; there is no such tab before.
    Inspection,
}

/// In the order of the title.
pub const TABS: [Tab; 3] = [Tab::File, Tab::Project, Tab::Inspection];

impl Tab {
    /// What the window keeps for the next run.
    pub fn id(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Project => "project",
            Self::Inspection => "inspection",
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
    counts: [usize; 3],
    inspection: Inspection,
    options: Options,
    /// The selected problem, on its way to the editor.
    to_show: Option<ToShow>,
}

impl Shown {
    /// The title of a tab; `None`: there is no such tab now.
    fn title(&self, tab: Tab) -> Option<String> {
        Some(match tab {
            Tab::File => t!("editor.problems.file").into_owned(),
            Tab::Project => t!("editor.problems.project").into_owned(),
            Tab::Inspection => self.inspection.scope.as_ref()?.title(),
        })
    }

    /// Whether a tab is about a file.
    fn has(&self, tab: Tab, path: &str) -> bool {
        match tab {
            Tab::File => self.file.as_deref() == Some(path),
            Tab::Project => true,
            Tab::Inspection => {
                let scope = self.inspection.scope.as_ref();
                scope.is_some_and(|scope| scope.has(path))
            }
        }
    }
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
            // The types of the files are checked with the ones of the whole project.
            Tab::Inspection => {
                let mut rows = check_project(shared).await;
                rows.extend(self.inspect(shared).await);
                rows
            }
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
        let said = t!("editor.problems.hidden", count = count).into_owned();
        (count > 0).then(|| TreeNode::new(HIDDEN, said))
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
        let mut state = self.state();
        state.counts = TABS.map(|tab| {
            let of_the_tab = all.iter().filter(|(path, _)| state.has(tab, path));
            of_the_tab.map(|(_, found)| found.len()).sum()
        });
        drop(state);
        self.of_the_tab(all)
    }

    fn of_the_tab(&self, mut all: ByFile) -> ByFile {
        let state = self.state();
        all.retain(|path, _| state.has(state.tab, path));
        all
    }
}

/// Asks every plugin that can check the project; a row for each one that did not.
async fn check_project(shared: &Shared) -> Vec<TreeNode> {
    let only_stale = Argument {
        name: ONLY_STALE.into(),
        value: Value::Boolean(true),
    };
    let refused = ask_plugins(shared, CHECK_PROJECT, vec![only_stale]).await;
    let rows = refused.iter().map(|(command, error)| {
        let reason = error.message.lines().next().unwrap_or_default();
        let said = t!("editor.problems.not_checked", reason = reason);
        row_of(format!("{NOT_CHECKED}{command}"), said.into_owned())
    });
    rows.collect()
}

/// Runs the commands of the plugins whose names end so, one after another; the ones that refused, and why.
async fn ask_plugins(shared: &Shared, name: &str, args: Vec<Argument>) -> Vec<(String, ApiError)> {
    let commands = shared.calls.registry().all::<Command>().into_iter();
    let mut refused = Vec::new();
    for command in commands.filter(|command| command.value.id.ends_with(name)) {
        let id = command.value.id.as_str();
        // The ones of the editor itself start with another word and ask nobody.
        if id.starts_with("editor.") {
            continue;
        }
        let answer = match shared.calls.run_command(id, args.clone()) {
            Ok(call) => call.await,
            Err(error) => Err(error),
        };
        if let Err(error) = answer {
            refused.push((id.to_owned(), error));
        }
    }
    refused
}

/// A row that says why something is not known.
fn row_of(id: String, said: String) -> TreeNode {
    TreeNode {
        icon: Some(Icon::Severity(Severity::Warning)),
        ..TreeNode::new(id, said)
    }
}

/// The tabs of the window, for its title.
struct Tabs(LanguageWindows);

impl TabsOfTree for Tabs {
    fn tabs(&self) -> ContentTabs {
        let state = self.0.problems.state();
        let tabs = TABS.into_iter().zip(state.counts);
        let tabs = tabs.filter_map(|(tab, count)| {
            let title = state.title(tab)?;
            Some(ContentTab {
                id: tab.id().into(),
                label: match count {
                    0 => title,
                    count => format!("{title} {count}"),
                },
            })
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
        {
            let mut state = self.0.problems.state();
            // The one of an inspection of the run of the program before is gone.
            if state.title(tab).is_none() {
                return;
            }
            state.tab = tab;
        }
        refresh(&self.0);
    }
}

/// The tabs of the window, for the tool windows of the project.
pub fn tabs(windows: &LanguageWindows) -> Arc<dyn TabsOfTree> {
    Arc::new(Tabs(windows.clone()))
}

/// The place of the selected row of the window, for the code beside it (N7).
pub fn selected_place(s: &State) -> Option<Location> {
    let row = s.tool_windows.selected_node(PROBLEMS_WINDOW)?;
    let windows = &s.project.as_ref()?.language;
    let options = windows.problems.state().options;
    tree::place_of(&windows.shared()?.diagnostics, &options, &row)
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
