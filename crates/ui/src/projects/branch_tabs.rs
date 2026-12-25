//! The open files of each branch (G35, GT-20, docs/decisions/0195): when the project goes to another branch, the tabs are
//! kept for the one it left, and the ones that were open on the other branch come back. A branch the project was not on
//! before leaves the tabs as they are, but for the files it does not have.
//!
//! - The branch is what the file `HEAD` of the repository says, read when the item of the branch in the status bar changes:
//!   so a checkout in a terminal counts too. HEAD on a commit, as during a rebase, changes nothing.
//! - A tab with edits that are not saved stays, whatever the branch. A file that went with the branch closes and is open
//!   again when the branch is back.
//! - The sets are in the data of the project, the last [`BRANCHES`] of them.

use toml::{Table, Value};
use webcyclone_core::api::{
    settings::Settings as _,
    storage::{Storage as _, Store},
    values::Value as Setting,
};

use super::session::{
    self,
    file::{TabPlaces, tabs_of, tabs_table},
};
use crate::{
    bell::{Inbox, answer_of},
    editor,
    shell::title_branch,
    switcher::branch::{self, Branch},
    window::State,
};

/// Whether each branch has its tabs.
pub const SETTING: &str = "app.tabs-of-branches";

const PLUGIN: &str = "editor";
const KEY: &str = "tabs-of-branches";
/// Of how many branches the tabs are kept: of the ones that were left last.
const BRANCHES: usize = 30;

#[derive(Default)]
pub(super) struct BranchTabs {
    stored: Stored,
    /// The tabs of the branches that were left, the last one at the end.
    sets: Vec<(String, TabPlaces)>,
    /// What the item of the branch said when `HEAD` was read last.
    said: Option<String>,
    looking: Option<Inbox<Option<Branch>>>,
    /// The branch the tabs in the window are of.
    branch: Option<String>,
}

/// Whether the store is read: nothing is done before.
#[derive(Default)]
enum Stored {
    #[default]
    NotRead,
    Reading(Inbox<Option<String>>),
    Read,
}

/// The start of a frame. The tabs to open for the branch the project came to; the ones that are not of it are closed.
pub(super) fn poll(s: &mut State) -> Option<TabPlaces> {
    let project = s.project.clone()?;
    let own = &mut s.projects.branch_tabs;
    match &own.stored {
        Stored::Read => {}
        Stored::NotRead => {
            let storage = project.own.storage.of(PLUGIN);
            let read = answer_of(&project, &s.bell, async move {
                storage.read().await;
                // A store that cannot be read says so itself.
                storage.get(Store::Project, KEY.into()).ok().flatten()
            });
            own.stored = Stored::Reading(read);
            return None;
        }
        Stored::Reading(read) => {
            let text = read.drain().pop()?;
            own.sets = sets_of(text.as_deref().unwrap_or_default());
            own.stored = Stored::Read;
        }
    }
    if let Some(looking) = &own.looking {
        let found = looking.drain().pop()?;
        own.looking = None;
        return match found {
            Some(Branch::Named(branch)) => came_to(s, branch),
            _ => None,
        };
    }
    let said = title_branch::words(s);
    if said != s.projects.branch_tabs.said.as_deref() {
        let said = said.map(str::to_owned);
        let root = project.paths.root().to_owned();
        let own = &mut s.projects.branch_tabs;
        // Without an item the project has no repository, or its plugin is off.
        own.looking = said.is_some().then(|| {
            answer_of(&project, &s.bell, async move {
                // The project may be a directory of a repository.
                root.ancestors().find_map(branch::read)
            })
        });
        own.said = said;
    }
    None
}

/// The branch the tabs in the window are of, once it is known: for the tests.
pub fn branch_of_the_tabs(s: &State) -> Option<&str> {
    s.projects.branch_tabs.branch.as_deref()
}

fn came_to(s: &mut State, branch: String) -> Option<TabPlaces> {
    let project = s.project.clone()?;
    let left = s.projects.branch_tabs.branch.replace(branch.clone())?;
    let is_on = project.settings.get(SETTING.into()) != Ok(Setting::Boolean(false));
    if left == branch || !is_on {
        return None;
    }
    let open = session::capture(s, &project, &[]).tabs;
    let own = &mut s.projects.branch_tabs;
    keep(&mut own.sets, left, open);
    let theirs = own.sets.iter().find(|(name, _)| *name == branch);
    // The files of the ones that are open are looked for too.
    let theirs = theirs.or(own.sets.last()).map(|(_, tabs)| tabs.clone());
    let text = text_of(&own.sets);
    // A store that cannot be written says so itself.
    let storage = project.own.storage.of(PLUGIN);
    let _ = storage.set(Store::Project, KEY.into(), Some(text));
    let theirs = theirs?;
    let is_theirs = |name: &str| theirs.tabs.iter().any(|tab| tab.path == name);
    let is_outside = |name: &str| std::path::Path::new(name).is_absolute();
    let names = s.editor.tabs.iter().map(|tab| tab.name.clone());
    let names = names.filter(|name| !is_theirs(name) && !is_outside(name));
    for name in names.collect::<Vec<String>>() {
        close(s, &name);
    }
    Some(theirs)
}

/// Closes the file, unless it has edits that are not on the disk.
pub(super) fn close(s: &mut State, name: &str) {
    let is_busy = |tab: &editor::tab::Tab| tab.has_edits() || tab.saving || tab.conflict.is_some();
    // It may have a tab in several splits; each close takes one.
    while let Some(tab) = s.editor.named(name).filter(|tab| !is_busy(tab)) {
        let id = tab.id;
        editor::close(&mut s.editor, id);
    }
}

/// Keeps the tabs of the branch that was left, and forgets the branches that were left long ago.
fn keep(sets: &mut Vec<(String, TabPlaces)>, branch: String, tabs: TabPlaces) {
    sets.retain(|(name, _)| *name != branch);
    sets.push((branch, tabs));
    sets.drain(..sets.len().saturating_sub(BRANCHES));
}

fn sets_of(text: &str) -> Vec<(String, TabPlaces)> {
    // What is no TOML any more is as nothing.
    let table = text.parse::<Table>().unwrap_or_default();
    let sets = table.get("branch").and_then(Value::as_array);
    let sets = sets.map(Vec::as_slice).unwrap_or_default().iter();
    let sets = sets.filter_map(Value::as_table).filter_map(|table| {
        let name = table.get("name")?.as_str()?;
        Some((name.to_owned(), tabs_of(table)))
    });
    sets.take(BRANCHES).collect()
}

fn text_of(sets: &[(String, TabPlaces)]) -> String {
    let sets = sets.iter().map(|(name, tabs)| {
        let mut table = tabs_table(tabs);
        table.insert("name".into(), Value::String(name.clone()));
        Value::Table(table)
    });
    let mut table = Table::new();
    table.insert("branch".into(), Value::Array(sets.collect()));
    table.to_string()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Position;

    use super::{super::session::file::TabPlace, *};

    fn tabs(paths: &[&str]) -> TabPlaces {
        let place = |path: &&str| TabPlace {
            path: (*path).to_owned(),
            caret: Position {
                line: 3,
                character: 1,
            },
            scroll: (0., 40.),
            is_pinned: path.starts_with('p'),
        };
        TabPlaces {
            tabs: paths.iter().map(place).collect(),
            active: paths.first().map(|path| (*path).to_owned()),
            splits: None,
        }
    }

    /// G35: the tabs of the branches come back from their text; a branch that is left again has its new ones, and the one
    /// that was left first of too many is forgotten.
    #[test]
    fn g35_gt20_the_tabs_of_the_branches_are_kept() {
        let mut sets = Vec::new();
        keep(&mut sets, "main".into(), tabs(&["a.ts"]));
        keep(&mut sets, "feature/x".into(), tabs(&["pinned.ts", "b.ts"]));
        keep(&mut sets, "main".into(), tabs(&["c.ts", "d.ts"]));
        let names: Vec<&str> = sets.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["feature/x", "main"]);
        assert_eq!(sets[1].1, tabs(&["c.ts", "d.ts"]));
        assert_eq!(sets_of(&text_of(&sets)), sets);
        assert!(sets_of("broken [").is_empty());
        for number in 0..BRANCHES {
            keep(&mut sets, format!("topic-{number}"), tabs(&["a.ts"]));
        }
        assert_eq!(sets.len(), BRANCHES);
        assert_eq!(sets[0].0, "topic-0");
    }
}
