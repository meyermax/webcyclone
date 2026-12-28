//! Changelists (G37, GT-27, docs/decisions/0196): the changes of the files that git tracks lie in lists with names. A new
//! change comes into the active list, and the flags of the others are off until the person turns them on: a commit, a
//! shelf and a rollback are about one list then, and git knows nothing of them. With one list the window is as it was.
//!
//! Each list keeps the message that was typed while it was active. The store of the project has the lists and which file is
//! in which.

use std::collections::BTreeMap;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    storage::Store,
    texts::{Label, Message},
    values::ValueKind,
};

use super::{
    Change, Commit, Kind, State, Tree,
    commands::{IN_THE_COMMIT_TAB, lines, text},
};
use crate::Git;

pub const NEW: &str = "git.new-changelist";
pub const SET_ACTIVE: &str = "git.set-active-changelist";
pub const EDIT: &str = "git.edit-changelist";
pub const DELETE: &str = "git.delete-changelist";
pub const MOVE: &str = "git.move-to-changelist";
/// The answers of the fields and of the list.
pub const CREATE: &str = "git.create-changelist";
pub const RENAME: &str = "git.rename-changelist";
pub const MOVE_FILES: &str = "git.move-files-to-changelist";
const NAME: &str = "git.changelist-name";
const NEW_NAME: &str = "git.changelist-new-name";
const LISTS: &str = "git.changelists";

const TEXT: &str = "text";
const LIST: &str = "list";
/// Paths of the project, one a line.
const PATHS: &str = "paths";
/// The key of the store of the plugin (the project); a repository inside of the project has its directory after it (G51).
const KEPT: &str = "commit.lists";

/// The list that is always there; its row has the id it had when there were no others.
const FIRST: u32 = 0;
const FIRST_ROW: &str = "section:changes";
const ROW: &str = "section:list:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub id: u32,
    /// Empty: the first list as it is called by us.
    pub name: String,
    /// What was typed while the list was active.
    message: Option<String>,
}

impl List {
    fn first() -> Self {
        Self {
            id: FIRST,
            name: String::new(),
            message: None,
        }
    }

    /// The id of its row in the tree.
    pub fn row(&self) -> String {
        match self.id {
            FIRST => FIRST_ROW.to_owned(),
            id => format!("{ROW}{id}"),
        }
    }
}

/// The lists in their order and the files in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lists {
    all: Vec<List>,
    active: u32,
    /// The list of each changed file, by its path of the project; not kept while there is one list.
    of: BTreeMap<String, u32>,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            all: vec![List::first()],
            active: FIRST,
            of: BTreeMap::new(),
        }
    }
}

impl Lists {
    pub fn all(&self) -> &[List] {
        &self.all
    }

    pub fn are_several(&self) -> bool {
        self.all.len() > 1
    }

    pub fn is_active(&self, id: u32) -> bool {
        self.active == id
    }

    pub fn list_of(&self, path: &str) -> u32 {
        match self.are_several() {
            true => self.of.get(path).copied().unwrap_or(self.active),
            false => self.active,
        }
    }

    /// The list of a row of the tree, of its section or of a directory in it.
    pub fn at(&self, row: &str) -> Option<&List> {
        let row = row.strip_prefix("directory:").unwrap_or(row);
        self.all.iter().find(|list| {
            let rest = row.strip_prefix(list.row().as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        })
    }

    fn get(&self, id: u32) -> Option<&List> {
        self.all.iter().find(|list| list.id == id)
    }

    fn has_name(&self, name: &str) -> bool {
        self.all.iter().any(|list| list.name == name)
    }

    /// The files of a new status: a change that no list has comes into the active one, one that is over goes. `came` hears of
    /// each that is in a list which is not active. Whether something is other than before.
    fn follow(&mut self, changes: &[Change], mut came: impl FnMut(&Change)) -> bool {
        if !self.are_several() {
            return false;
        }
        let before = std::mem::take(&mut self.of);
        for change in changes.iter().filter(|change| is_tracked(change)) {
            // A file with another name is still the same change.
            let old = match &change.kind {
                Kind::Renamed { from } => before.get(from),
                _ => None,
            };
            let list = before.get(&change.in_project).or(old);
            let list = list.copied().unwrap_or(self.active);
            if list != self.active {
                came(change);
            }
            self.of.insert(change.in_project.clone(), list);
        }
        self.of != before
    }

    fn parse(text: &str) -> Self {
        let mut lists = Self {
            all: Vec::new(),
            ..Self::default()
        };
        for line in text.lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(kind), Some(Ok(id))) = (parts.next(), parts.next().map(str::parse)) else {
                continue;
            };
            let rest = parts.next().unwrap_or_default().to_owned();
            match kind {
                "list" if lists.get(id).is_none() => lists.all.push(List {
                    id,
                    name: rest,
                    message: None,
                }),
                "active" => lists.active = id,
                "file" => {
                    lists.of.insert(rest, id);
                }
                _ => {}
            }
        }
        // Whatever the store has, there is the first list, and the active one is there.
        if lists.get(FIRST).is_none() {
            lists.all.insert(0, List::first());
        }
        if lists.get(lists.active).is_none() {
            lists.active = FIRST;
        }
        let ids: Vec<u32> = lists.all.iter().map(|list| list.id).collect();
        lists.of.retain(|_, id| ids.contains(id));
        lists
    }

    fn written(&self) -> Option<String> {
        if !self.are_several() && self.all[0].name.is_empty() {
            return None;
        }
        let lists = self.all.iter();
        let lists = lists.map(|list| format!("list\t{}\t{}", list.id, list.name));
        let active = format!("active\t{}", self.active);
        let files = self.of.iter();
        let files = files.map(|(path, id)| format!("file\t{id}\t{path}"));
        let written: Vec<String> = lists.chain([active]).chain(files).collect();
        Some(written.join("\n"))
    }
}

/// Untracked files are in no list: git takes them when they are added.
fn is_tracked(change: &Change) -> bool {
    change.kind != Kind::Untracked
}

impl State {
    fn tree_again(&mut self) {
        if let Some(tree) = &self.tree {
            let tree = Tree::with_lists(tree.changes().to_vec(), &self.lists);
            self.tree = Some(std::sync::Arc::new(tree));
        }
    }

    /// The files of the active list are in the commit, and no others.
    fn choose_the_active(&mut self) {
        let tree = self.tree.clone().unwrap_or_default();
        for change in tree.changes().iter().filter(|change| is_tracked(change)) {
            let is_in = self.lists.is_active(self.lists.list_of(&change.in_project));
            self.choice.set(change, is_in);
        }
    }

    /// The changes of a new status find their lists. Whether something is to be kept.
    pub(super) fn follow_the_lists(&mut self, changes: &[Change]) -> bool {
        let known = self.tree.clone().unwrap_or_default();
        let choice = &mut self.choice;
        self.lists.follow(changes, |change| {
            // As the last run left it: what is not in the active list is not in the commit.
            if known.change(&change.in_project).is_none() {
                choice.set(change, false);
            }
        })
    }
}

impl Commit {
    pub fn set_lists(&self, lists: Lists) {
        let mut state = self.lock();
        if state.lists != lists {
            state.lists = lists;
            state.tree_again();
            state.choose_the_active();
            self.changed(state);
        }
    }

    /// A new list after the others, and these files in it; `None`: there is one of this name.
    pub fn add_a_list(&self, name: &str, paths: &[String]) -> Option<u32> {
        let mut state = self.lock();
        if state.lists.has_name(name) {
            return None;
        }
        // The files are in the one list there was.
        if !state.lists.are_several() {
            let tree = state.tree.clone().unwrap_or_default();
            let (changes, active) = (tree.changes().iter(), state.lists.active);
            let tracked = changes.filter(|change| is_tracked(change));
            state.lists.of = tracked
                .map(|change| (change.in_project.clone(), active))
                .collect();
        }
        let last = state.lists.all.iter().map(|list| list.id).max();
        let id = last.unwrap_or(FIRST) + 1;
        state.lists.all.push(List {
            id,
            name: name.to_owned(),
            message: None,
        });
        state.tree_again();
        self.changed(state);
        self.move_to_list(paths, id);
        Some(id)
    }

    /// These files are in a list from now on, and in the commit if it is the active one.
    pub fn move_to_list(&self, paths: &[String], id: u32) {
        let mut state = self.lock();
        if state.lists.get(id).is_none() {
            return;
        }
        let tree = state.tree.clone().unwrap_or_default();
        let is_active = state.lists.is_active(id);
        for path in paths {
            let Some(change) = tree.change(path).filter(|change| is_tracked(change)) else {
                continue;
            };
            if state.lists.list_of(path) != id {
                state.lists.of.insert(path.clone(), id);
                state.choice.set(change, is_active);
            }
        }
        state.tree_again();
        self.changed(state);
    }

    /// New changes come into this list, a commit takes it, and the message is the one that was typed for it.
    pub fn set_active_list(&self, id: u32) {
        let mut state = self.lock();
        if state.lists.is_active(id) || state.lists.get(id).is_none() {
            return;
        }
        let typed = (!state.is_blank()).then(|| state.message.clone());
        let before = state.lists.active;
        for list in &mut state.lists.all {
            if list.id == before {
                list.message.clone_from(&typed);
            }
        }
        state.lists.active = id;
        let of_the_list = state.lists.all.iter_mut().find(|list| list.id == id);
        match of_the_list.and_then(|list| list.message.take()) {
            Some(message) => {
                state.message = message;
                state.message_caret = None;
                state.message_version += 1;
            }
            None if typed.is_some() => state.begin(),
            None => {}
        }
        state.tree_again();
        state.choose_the_active();
        self.changed(state);
    }

    /// `false`: another list has the name.
    pub fn rename_list(&self, id: u32, name: &str) -> bool {
        let mut state = self.lock();
        let mut lists = state.lists.all.iter();
        if lists.any(|list| list.id != id && list.name == name) {
            return false;
        }
        if let Some(list) = state.lists.all.iter_mut().find(|list| list.id == id) {
            list.name = name.to_owned();
        }
        self.changed(state);
        true
    }

    /// The files of the list go into the active one, or into the first one when it was active itself. The first list stays.
    pub fn delete_list(&self, id: u32) -> bool {
        if id == FIRST || self.lock().lists.get(id).is_none() {
            return false;
        }
        if self.lock().lists.is_active(id) {
            self.set_active_list(FIRST);
        }
        let mut state = self.lock();
        let active = state.lists.active;
        let files: Vec<String> = {
            let of = state.lists.of.iter().filter(|(_, list)| **list == id);
            of.map(|(path, _)| path.clone()).collect()
        };
        drop(state);
        self.move_to_list(&files, active);
        state = self.lock();
        state.lists.all.retain(|list| list.id != id);
        if !state.lists.are_several() {
            state.lists.of.clear();
        }
        state.tree_again();
        self.changed(state);
        true
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let prompt = |id: &str, title_key: &str, command: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some("commit.lists.placeholder".into()),
            command: command.into(),
        })
    };
    let notification = |id: &str, text_key: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text_key.into(),
            actions: Vec::new(),
        })
    };
    let here = Some(IN_THE_COMMIT_TAB);
    vec![
        command(
            NEW,
            "commands.new-changelist",
            here,
            vec![parameter(PATHS, false)],
        ),
        command(
            SET_ACTIVE,
            "commands.set-active-changelist",
            here,
            Vec::new(),
        ),
        command(EDIT, "commands.edit-changelist", here, Vec::new()),
        command(DELETE, "commands.delete-changelist", here, Vec::new()),
        command(MOVE, "commands.move-to-changelist", here, Vec::new()),
        command(
            CREATE,
            "commands.create-changelist",
            None,
            vec![parameter(TEXT, true), parameter(PATHS, false)],
        ),
        command(
            RENAME,
            "commands.rename-changelist",
            None,
            vec![parameter(TEXT, true), parameter(LIST, true)],
        ),
        command(
            MOVE_FILES,
            "commands.move-files-to-changelist",
            None,
            vec![parameter(LIST, true), parameter(PATHS, true)],
        ),
        prompt(NEW_NAME, "commit.lists.new-title", CREATE),
        prompt(NAME, "commit.lists.name-title", RENAME),
        PickList {
            id: LISTS.into(),
            title_key: "commit.lists.move-title".into(),
            placeholder_key: Some("commit.lists.find".into()),
        }
        .into(),
        notification("git.no-changelist", "commit.lists.none"),
        notification("git.first-changelist", "commit.lists.first"),
        notification("git.nothing-to-move", "commit.lists.nothing-to-move"),
    ]
}

impl Git {
    /// Does a command of the lists; `None` for another command.
    pub(super) fn lists_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let name = text(args, TEXT).unwrap_or_default().trim().to_owned();
        let given = text(args, LIST).and_then(|list| list.parse().ok());
        let at_cursor = {
            let state = self.commit.lock();
            let cursor = state.cursor.as_deref().unwrap_or_default();
            match cursor.strip_prefix("file:") {
                Some(path) => state.lists.get(state.lists.list_of(path)).cloned(),
                None => state.lists.at(cursor).cloned(),
            }
        };
        let done = match command {
            NEW => self.ask_for_a_list(lines(args, PATHS), None),
            CREATE if name.is_empty() => Ok(()),
            CREATE => {
                let paths = lines(args, PATHS);
                match self.commit.add_a_list(&name, &paths) {
                    Some(_) => Ok(()),
                    None => self.ask_for_a_list(paths, Some(name)),
                }
            }
            SET_ACTIVE | EDIT | DELETE => {
                let Some(list) = at_cursor else {
                    return Some(self.say("git.no-changelist"));
                };
                match command {
                    SET_ACTIVE => {
                        self.commit.set_active_list(list.id);
                        Ok(())
                    }
                    EDIT => self.ask_to_rename_a_list(&list, None),
                    _ => match self.commit.delete_list(list.id) {
                        true => Ok(()),
                        false => self.say("git.first-changelist"),
                    },
                }
            }
            RENAME => match given {
                Some(id) if !name.is_empty() && !self.commit.rename_list(id, &name) => {
                    let list = self.commit.lock().lists.get(id).cloned();
                    match list {
                        Some(list) => self.ask_to_rename_a_list(&list, Some(name)),
                        None => Ok(()),
                    }
                }
                _ => Ok(()),
            },
            MOVE => {
                let changes = self.commit.lock().changes_at_cursor();
                let paths = changes.iter().filter(|change| is_tracked(change));
                let paths: Vec<String> = paths.map(|change| change.in_project.clone()).collect();
                if paths.is_empty() {
                    return Some(self.say("git.nothing-to-move"));
                }
                let lists = &self.host.pick_lists;
                return Some(lists.show(LISTS.into(), Some(paths.join("\n")), PickAnchor::Center));
            }
            MOVE_FILES => {
                if let Some(id) = given {
                    self.commit.move_to_list(&lines(args, PATHS), id);
                }
                Ok(())
            }
            _ => return None,
        };
        self.keep_lists();
        Some(done)
    }

    /// The field of the name of a new list; `taken`: another list has this one.
    fn ask_for_a_list(&self, paths: Vec<String>, taken: Option<String>) -> Result<(), ApiError> {
        let error = taken.is_some().then(|| Message::new("commit.lists.taken"));
        let arguments = vec![Argument::new(PATHS, paths.join("\n"))];
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(NEW_NAME.into(), taken.unwrap_or_default(), error, arguments)
    }

    fn ask_to_rename_a_list(&self, list: &List, taken: Option<String>) -> Result<(), ApiError> {
        let error = taken.is_some().then(|| Message::new("commit.lists.taken"));
        let name = taken.unwrap_or_else(|| list.name.clone());
        let arguments = vec![Argument::new(LIST, list.id.to_string())];
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(NAME.into(), name, error, arguments)
    }

    /// The lists that files can go into; `None` for another list of ours.
    pub(crate) fn list_items(&self, list: &str, context: Option<&str>) -> Option<Vec<PickItem>> {
        if list != LISTS {
            return None;
        }
        let paths = context.unwrap_or_default();
        let lists = self.commit.lock().lists.clone();
        // The one that has all of the files already is no place to go.
        let is_there = |id: u32| paths.lines().all(|path| lists.list_of(path) == id);
        let item = |label: Label, command: &str, arguments: Vec<Argument>, pinned| PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned,
            command: CommandTarget {
                command: command.into(),
                arguments,
            },
        };
        let files = || Argument::new(PATHS, paths);
        let new = Label::Message(Message::new("commands.new-changelist"));
        let mut items = vec![item(new, NEW, vec![files()], true)];
        for list in lists.all().iter().filter(|list| !is_there(list.id)) {
            let label = match list.name.is_empty() {
                true => Label::Message(Message::new("commit.changes")),
                false => Label::Data(list.name.clone()),
            };
            let arguments = vec![Argument::new(LIST, list.id.to_string()), files()];
            items.push(item(label, MOVE_FILES, arguments, false));
        }
        Some(items)
    }

    /// The lists of the last run, before the first status.
    pub fn read_lists(&self) {
        let kept = self
            .host
            .storage
            .get(Store::Project, self.key_of_the_lists());
        let kept = kept.ok().flatten().unwrap_or_default();
        self.commit.set_lists(Lists::parse(&kept));
    }

    /// A store that cannot keep them leaves the lists to this run.
    pub(crate) fn keep_lists(&self) {
        let written = self.commit.lock().lists.written();
        let key = self.key_of_the_lists();
        let _ = self.host.storage.set(Store::Project, key, written);
    }

    /// The lists are of the repository that the window works with: another one has other files.
    fn key_of_the_lists(&self) -> String {
        let location = self.location();
        match location.map(|location| location.inside).unwrap_or_default() {
            place if place.is_empty() => KEPT.into(),
            place => format!("{KEPT}:{place}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::tests::change;

    fn files() -> Vec<Change> {
        vec![
            change("a.ts", Kind::Modified),
            change("b.ts", Kind::Modified),
            change("n.ts", Kind::Untracked),
        ]
    }

    /// The names of the lists with their files, `*` for the active one, and the files of the commit.
    fn shown(commit: &Commit) -> (Vec<String>, Vec<String>) {
        let state = commit.lock();
        let tree = state.tree.clone().unwrap();
        let lists = state.lists.all().iter().map(|list| {
            let files = tree.changes_under(&list.row()).into_iter();
            let files: Vec<&str> = files.map(|change| change.in_project.as_str()).collect();
            let mark = if state.lists.is_active(list.id) {
                "*"
            } else {
                ""
            };
            format!("{mark}{}: {}", list.name, files.join(" "))
        });
        let chosen = state.chosen_changes().into_iter();
        (
            lists.collect(),
            chosen.map(|change| change.in_project).collect(),
        )
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    /// GT-27: the files that are there stay in the list there was; a list that becomes active has its files in the commit
    /// and the ones of the others out of it, and new changes come into it.
    #[test]
    fn g37_the_active_list_is_what_a_commit_takes() {
        let commit = Commit::new();
        commit.set_changes(files());
        let list = commit
            .add_a_list("Fix", &strings(&["b.ts", "n.ts"]))
            .unwrap();
        let expected = (strings(&["*: a.ts", "Fix: b.ts"]), strings(&["a.ts"]));
        assert_eq!(shown(&commit), expected, "an untracked file is in no list");
        commit.set_active_list(list);
        let mut more = files();
        more.push(change("c.ts", Kind::Added));
        assert!(commit.set_changes(more));
        let lists = strings(&[": a.ts", "*Fix: b.ts c.ts"]);
        assert_eq!(shown(&commit), (lists, strings(&["b.ts", "c.ts"])));
        // The person says otherwise, and a new status does not take it back.
        commit.toggle("file:a.ts");
        commit.set_changes(files());
        assert_eq!(shown(&commit).1, ["a.ts", "b.ts"]);
        assert_eq!(commit.add_a_list("Fix", &[]), None, "the name is taken");
    }

    /// GT-27: two lists have no name in common; a list may keep its own.
    #[test]
    fn g37_the_names_of_the_lists() {
        let commit = Commit::new();
        commit.set_changes(files());
        let fix = commit.add_a_list("Fix", &[]).unwrap();
        let other = commit.add_a_list("Other", &[]).unwrap();
        assert!(!commit.rename_list(other, "Fix"));
        assert!(commit.rename_list(fix, "Fix"), "as it was");
        assert!(commit.rename_list(other, "Later"));
        let state = commit.lock();
        let names = state.lists.all().iter().map(|list| list.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["", "Fix", "Later"]);
    }

    /// GT-27: each list has the message that was typed for it.
    #[test]
    fn g37_each_list_has_its_message() {
        let commit = Commit::new();
        commit.set_changes(files());
        let list = commit.add_a_list("Fix", &[]).unwrap();
        commit.set_message("Of the first".into());
        commit.set_active_list(list);
        assert_eq!(commit.lock().message, "");
        commit.set_message("Of the fix".into());
        commit.set_active_list(FIRST);
        assert_eq!(commit.lock().message, "Of the first");
        commit.set_active_list(list);
        assert_eq!(commit.lock().message, "Of the fix");
    }

    /// GT-27: a deleted list gives its files to the active one, the active one to the first; the first list stays.
    #[test]
    fn g37_a_deleted_list_gives_its_files_back() {
        let commit = Commit::new();
        commit.set_changes(files());
        let fix = commit.add_a_list("Fix", &strings(&["a.ts"])).unwrap();
        let other = commit.add_a_list("Other", &strings(&["b.ts"])).unwrap();
        commit.set_active_list(fix);
        assert!(commit.delete_list(other));
        assert_eq!(shown(&commit).0, [": ", "*Fix: a.ts b.ts"]);
        assert_eq!(shown(&commit).1, ["a.ts", "b.ts"]);
        assert!(!commit.delete_list(FIRST));
        assert!(commit.delete_list(fix));
        assert_eq!(shown(&commit).0, ["*: a.ts b.ts"]);
        assert_eq!(shown(&commit).1, ["a.ts", "b.ts"]);
        assert!(!commit.delete_list(fix), "it is gone");
    }

    /// GT-27: the lists come back in the next run, with the flags of the ones that are not active off; a file with another
    /// name stays in its list, and what is over is forgotten.
    #[test]
    fn g37_the_lists_are_kept() {
        let commit = Commit::new();
        commit.set_changes(files());
        assert_eq!(commit.lock().lists.written(), None);
        let list = commit
            .add_a_list("Fix\u{e9} it", &strings(&["b.ts"]))
            .unwrap();
        let written = commit.lock().lists.written().unwrap();
        let again = Commit::new();
        again.set_lists(Lists::parse(&written));
        assert!(!again.set_changes(files()), "nothing is new");
        assert_eq!(shown(&again), shown(&commit));
        assert_eq!(shown(&again).1, ["a.ts"]);
        let renamed = Kind::Renamed {
            from: "b.ts".into(),
        };
        assert!(again.set_changes(vec![change("dir/b.ts", renamed)]));
        assert_eq!(again.lock().lists.list_of("dir/b.ts"), list);
        assert!(again.set_changes(Vec::new()));
        assert!(again.lock().lists.of.is_empty());

        for broken in ["", "list\tx\ty", "active\t7", "file\t9\ta.ts\nother"] {
            assert_eq!(Lists::parse(broken), Lists::default(), "{broken:?}");
        }
        // One number is one list.
        let twice = Lists::parse("list\t0\t\nlist\t1\tOne\nlist\t1\tTwo");
        let names = twice.all().iter().map(|list| list.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["", "One"]);
    }

    /// GT-27: the list of a row, of its section and of a directory in it.
    #[test]
    fn g37_the_list_of_a_row() {
        let commit = Commit::new();
        commit.set_changes(files());
        for name in ["One", "Two"] {
            commit.add_a_list(name, &[]).unwrap();
        }
        let lists = commit.lock().lists.clone();
        let at = |row: &str| lists.at(row).map(|list| list.id);
        assert_eq!(at("section:changes"), Some(FIRST));
        assert_eq!(at("directory:section:changes:src"), Some(FIRST));
        assert_eq!(at("section:list:2"), Some(2));
        assert_eq!(at("directory:section:list:1:src/a"), Some(1));
        assert_eq!(at("section:list:12"), None);
        assert_eq!(at("section:untracked"), None);
    }
}
