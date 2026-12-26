//! The repositories of one project (G51, GT-179, GT-180, docs/decisions/0199): the one the root of the project is in,
//! and the ones inside of the project — its submodules and the repositories in its directories. Each file belongs to the
//! innermost one: its status, its base, its annotations and its difference come from there. The repositories are read on
//! the threads of the plugin, the directories are listed by the core (AR-3).

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use gix::{ObjectId, bstr::ByteSlice as _};
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    project::{DirectoryEntry, EntryKind},
    search::CommandTarget,
    settings::Setting,
    storage::Store,
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use crate::{
    Git, Wanted,
    log::{Filter, RootOf},
    repository::{self, Location, Opened, Read},
    status::{self, Statuses},
    worker,
};

/// Whether the repositories in the directories of the project are looked for.
pub const INSIDE: &str = "git.repositories-inside";

/// The window works with one repository: its branch, its log, its changes. These choose which.
pub const CHOOSE: &str = "git.choose-repository";
pub const WORK_WITH: &str = "git.work-with-repository";
/// The list of the repositories of the project.
pub const REPOSITORIES: &str = "git.repositories";
/// The parameter: the directory of the repository in the project, empty for the one of its root.
const PLACE: &str = "path";
/// Where the project remembers the choice.
const KEPT: &str = "repository";

/// How many directories below the root of the project a repository is looked for. A submodule is found at any depth.
const DEPTH: usize = 3;
/// How many directories one look reads at most.
const MOST_DIRECTORIES: usize = 2_000;
/// How many repositories inside of a project are read at most: each one costs a status after every change.
const MOST: usize = 32;
/// The directories with the packages and the builds: a repository in them is not one the person works on.
const SKIPPED: [&str; 2] = ["node_modules", "target"];

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let says = |id: &str, severity, text: &str| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        }
        .into()
    };
    let information = Severity::Information;
    let place = Parameter {
        name: PLACE.into(),
        kind: ValueKind::Text,
        required: true,
    };
    vec![
        command(CHOOSE, "commands.choose-repository", Vec::new()),
        command(WORK_WITH, "commands.work-with-repository", vec![place]),
        PickList {
            id: REPOSITORIES.into(),
            title_key: "repositories.title".into(),
            placeholder_key: Some("repositories.filter".into()),
        }
        .into(),
        says("git.one-repository", information, "repositories.one"),
        says("git.repository-busy", information, "repositories.busy"),
        says(
            "git.commits-of-several",
            information,
            "repositories.several",
        ),
        says("git.others-updated", information, "repositories.updated"),
        says(
            "git.others-not-updated",
            Severity::Error,
            "repositories.not-updated",
        ),
        says(
            "git.others-not-fetched",
            Severity::Error,
            "repositories.not-fetched",
        ),
        says("git.pushed-others", information, "repositories.pushed"),
        says(
            "git.others-not-pushed",
            Severity::Error,
            "repositories.not-pushed",
        ),
        says(
            "git.nowhere-to-push",
            Severity::Warning,
            "repositories.nowhere-to-push",
        ),
        says(
            "git.committed-in-each",
            information,
            "repositories.committed",
        ),
        says(
            "git.committed-in-part",
            Severity::Error,
            "repositories.committed-in-part",
        ),
        says(
            "git.committed-nowhere",
            Severity::Error,
            "repositories.committed-nowhere",
        ),
        Setting {
            key: INSIDE.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.repositories-inside".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ]
}

/// The repositories inside of the project at `root`, by their paths; `main` is the one the root is in, `directories` are
/// the ones with a `.git`.
pub(crate) fn inside(
    root: &Path,
    trusted: bool,
    main: Option<&Opened>,
    directories: &[String],
) -> Vec<Arc<Opened>> {
    let mut places = VecDeque::from(main.map(submodules).unwrap_or_default());
    places.extend(directories.iter().map(|directory| root.join(directory)));
    let mut looked = BTreeSet::new();
    let mut found = BTreeMap::new();
    while let Some(place) = places.pop_front() {
        if found.len() == MOST {
            break;
        }
        if !looked.insert(place.clone()) || !is_inside(&place, root) {
            continue;
        }
        let Ok(opened) = repository::open_at(&place, root, trusted) else {
            continue; // git cannot read it: a directory like any other
        };
        // There is no repository, and git took the one above it.
        if opened.location.workdir != place {
            continue;
        }
        places.extend(submodules(&opened));
        found.insert(place, Arc::new(opened));
    }
    found.into_values().collect()
}

/// Whether a repository can be at `place`: a directory of the project itself, not a link that leads elsewhere.
fn is_inside(place: &Path, root: &Path) -> bool {
    place != root
        && place.starts_with(root)
        && gix::path::realpath(place).is_ok_and(|real| real == place)
}

/// Where the configuration of a repository puts its submodules; one that is not there yet has no repository.
fn submodules(opened: &Opened) -> Vec<PathBuf> {
    let repository = opened.repository.to_thread_local();
    let Ok(Some(submodules)) = repository.submodules() else {
        return Vec::new();
    };
    let places = submodules.filter_map(|submodule| {
        let path = submodule.path().ok()?;
        Some(opened.location.workdir.join(path.to_str().ok()?))
    });
    places.collect()
}

/// The repository a path of the project belongs to: the innermost one. The directory of a repository is a path of the
/// one above it, as git has it.
pub(crate) fn of_path<'a>(
    roots: &'a [Arc<Opened>],
    root: &Path,
    path: &str,
) -> Option<&'a Arc<Opened>> {
    let path = root.join(path);
    let above = roots.iter().filter(|it| {
        let workdir = &it.location.workdir;
        path.starts_with(workdir) && path != *workdir
    });
    above.max_by_key(|it| it.location.workdir.components().count())
}

/// The repositories with their statuses.
pub(crate) type OfRoots = Vec<(Arc<Opened>, Statuses)>;

/// The statuses of every repository, each without what belongs to one inside of it; `None` when `stop` was set.
/// A repository inside that cannot be read has none; `first`, the one the window works with, has to be read.
pub(crate) fn statuses(
    roots: &[Arc<Opened>],
    first: &Arc<Opened>,
    root: &Path,
    stop: &Arc<AtomicBool>,
) -> Read<Option<OfRoots>> {
    let mut all = Vec::new();
    for opened in roots {
        let others = roots.iter().filter(|other| !Arc::ptr_eq(other, opened));
        let inner = others.filter_map(|other| {
            let workdir = other.location.workdir.to_str()?;
            opened.location.in_repository(workdir, root)
        });
        match status::statuses(opened, stop, &inner.collect::<Vec<_>>()) {
            Ok(Some(statuses)) => all.push((opened.clone(), statuses)),
            Ok(None) => return Ok(None),
            Err(error) if Arc::ptr_eq(opened, first) => return Err(error),
            Err(_) => {}
        }
    }
    Ok(Some(all))
}

/// Whether a path is this one or is in this directory.
pub(crate) fn is_in(path: &str, directory: &str) -> bool {
    let rest = path.strip_prefix(directory.trim_end_matches('/'));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The name of a repository: the one of its directory.
pub(crate) fn name(location: &Location) -> String {
    let name = location.workdir.file_name();
    name.map_or_else(
        || location.workdir.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The repository that has a commit, by its full id: `first` when it does, or when none does.
fn with_commit(first: &Arc<Opened>, roots: &[Arc<Opened>], commit: &str) -> Arc<Opened> {
    let Ok(id) = gix::ObjectId::from_hex(commit.as_bytes()) else {
        return first.clone();
    };
    let has = |opened: &&Arc<Opened>| opened.repository.to_thread_local().find_object(id).is_ok();
    let mut all = std::iter::once(first).chain(roots);
    all.find(has).unwrap_or(first).clone()
}

fn below(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        _ => format!("{directory}/{name}"),
    }
}

impl Git {
    pub(crate) fn looks_inside(&self) -> bool {
        !matches!(
            self.host.settings.get(INSIDE.into()),
            Ok(Value::Boolean(false))
        )
    }

    /// The directories of the project with a `.git` in them, the root without, as the core lists them (AR-3).
    pub(crate) async fn directories_with_git(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut waiting = VecDeque::from([(String::new(), 0)]);
        let mut read = 0;
        while let Some((directory, depth)) = waiting.pop_front() {
            if read == MOST_DIRECTORIES {
                break;
            }
            read += 1;
            let Ok(entries) = self.host.project.read_directory(directory.clone()).await else {
                continue;
            };
            if depth > 0 && entries.iter().any(|entry| entry.name == ".git") {
                found.push(directory.clone());
            }
            if depth == DEPTH {
                continue;
            }
            let is_wanted = |entry: &&DirectoryEntry| {
                entry.kind == EntryKind::Directory
                    && !entry.symbolic_link
                    && !entry.name.starts_with('.')
                    && !SKIPPED.contains(&entry.name.as_str())
            };
            let names = entries.iter().filter(is_wanted);
            let mut names: Vec<&str> = names.map(|entry| entry.name.as_str()).collect();
            names.sort_unstable();
            let inner = names
                .into_iter()
                .map(|name| (below(&directory, name), depth + 1));
            waiting.extend(inner);
        }
        found
    }

    /// What is in a directory of the project besides the repositories `inner` in it: the directory itself has no one
    /// status any more.
    pub(crate) async fn around(&self, directory: &str, inner: &[String]) -> Vec<String> {
        let mut found = Vec::new();
        let mut waiting = vec![directory.to_owned()];
        while let Some(path) = waiting.pop() {
            if inner.contains(&path) {
                continue;
            }
            if !inner.iter().any(|it| is_in(it, &path)) {
                found.push(path);
                continue;
            }
            let entries = self.host.project.read_directory(path.clone()).await;
            let entries = entries.unwrap_or_default().into_iter();
            waiting.extend(entries.map(|entry| below(&path, &entry.name)));
        }
        found
    }

    /// The repository a path of the project belongs to and the root of the project, once the plugin has looked for them.
    pub(crate) async fn known_repository_of(&self, path: &str) -> Option<(Arc<Opened>, PathBuf)> {
        let (current, root) = self.known_repository().await?;
        let state = self.state();
        let of_path = of_path(&state.roots, &root, path).cloned();
        Some((of_path.unwrap_or(current), root))
    }

    /// The repository that has a commit, by its full id, and the root of the project: a tab may show a commit of another
    /// repository than the one the window works with now.
    pub(crate) async fn known_repository_with(
        &self,
        commit: Option<&str>,
    ) -> Option<(Arc<Opened>, PathBuf)> {
        let (current, root) = self.known_repository().await?;
        let roots = self.state().roots.clone();
        let (Some(commit), true) = (commit, roots.len() > 1) else {
            return Some((current, root));
        };
        let (first, commit) = (current.clone(), commit.to_owned());
        let read = self
            .read
            .run(move |_| with_commit(&first, &roots, &commit))
            .await;
        Some(match read {
            Ok(opened) => (opened, root),
            Err(worker::Gone) => (current, root),
        })
    }

    /// Some commits by their repositories.
    pub(crate) async fn by_repository(
        &self,
        commits: &[ObjectId],
    ) -> Vec<(Arc<Opened>, Vec<ObjectId>)> {
        let mut all: Vec<(Arc<Opened>, Vec<ObjectId>)> = Vec::new();
        for commit in commits {
            let id = commit.to_string();
            let Some((opened, _)) = self.known_repository_with(Some(&id)).await else {
                continue;
            };
            match all
                .iter_mut()
                .find(|(known, _)| Arc::ptr_eq(known, &opened))
            {
                Some((_, commits)) => commits.push(*commit),
                None => all.push((opened, vec![*commit])),
            }
        }
        all
    }

    /// The repositories that the log of a filter has, with their numbers, the one the window works with first, and all the
    /// ones of the project by their numbers; none of these when there is only one.
    pub(crate) fn roots_of_the_log(
        &self,
        filter: &Filter,
    ) -> (Vec<(u8, Arc<Opened>)>, Vec<RootOf>) {
        let state = self.state();
        let Some(current) = state.repository.clone() else {
            return Default::default();
        };
        if state.roots.len() < 2 {
            return (vec![(0, current)], Vec::new());
        }
        let all = state.roots.iter().map(|opened| RootOf {
            name: name(&opened.location),
            place: opened.location.inside.clone(),
            ..RootOf::default()
        });
        let is_wanted = |opened: &Arc<Opened>| match (&filter.root, &filter.path) {
            (Some(place), _) => opened.location.inside == *place,
            // A path is one of the repository that the window works with.
            (None, Some(_)) => Arc::ptr_eq(opened, &current),
            (None, None) => true,
        };
        let numbered = (0_u8..).zip(&state.roots);
        let mut wanted: Vec<_> = numbered
            .filter(|(_, opened)| is_wanted(opened))
            .map(|(number, opened)| (number, opened.clone()))
            .collect();
        wanted.sort_by_key(|(_, opened)| !Arc::ptr_eq(opened, &current));
        (wanted, all.collect())
    }

    /// The number of the repository that the window works with.
    pub(crate) fn number_of_the_chosen(&self) -> u8 {
        let state = self.state();
        let Some(chosen) = &state.repository else {
            return 0;
        };
        let mut roots = (0_u8..).zip(&state.roots);
        let found = roots.find(|(_, opened)| Arc::ptr_eq(opened, chosen));
        found.map_or(0, |(number, _)| number)
    }

    /// Where the repository with this number is ([`crate::log::Commit::root`]).
    pub(crate) fn location_of(&self, root: u8) -> Option<Location> {
        let opened = self.state().roots.get(usize::from(root)).cloned();
        match opened {
            Some(opened) => Some(opened.location.clone()),
            None => self.location(),
        }
    }

    /// The window works with the repository that has these commits, by their full ids; another name changes nothing.
    /// `false`: not now, or they are of several ones, and the person was told so.
    pub(crate) async fn work_with_the_one_with(
        &self,
        commits: &[String],
    ) -> Result<bool, ApiError> {
        let ids = commits.iter();
        let ids = ids.filter_map(|id| ObjectId::from_hex(id.as_bytes()).ok());
        let ids: Vec<ObjectId> = ids.collect();
        if ids.is_empty() || self.state().roots.len() < 2 {
            return Ok(true);
        }
        let found = self.by_repository(&ids).await;
        match found.as_slice() {
            [] => Ok(true),
            [(opened, _)] => self.work_with(&opened.location.inside),
            _ => self.say("git.commits-of-several").map(|()| false),
        }
    }

    /// The branch as the status bar says it: with its repository when the project has several.
    pub(crate) fn with_repository(&self, branch: &str) -> String {
        let state = self.state();
        match &state.repository {
            Some(opened) if state.roots.len() > 1 => {
                format!("{}: {branch}", name(&opened.location))
            }
            _ => branch.to_owned(),
        }
    }

    /// The item of the list of branches that leads to the other repositories, when there are some.
    pub(crate) fn repository_item(&self) -> Option<PickItem> {
        let state = self.state();
        let opened = state
            .repository
            .as_ref()
            .filter(|_| state.roots.len() > 1)?;
        let label = Message::new("repositories.item").with("name", name(&opened.location));
        Some(PickItem {
            label: Label::Message(label),
            detail: None,
            icon: None,
            group_key: None,
            pinned: true,
            command: CommandTarget {
                command: CHOOSE.into(),
                arguments: Vec::new(),
            },
        })
    }

    /// `None` for another list.
    pub(crate) fn repository_items(&self, list: &str) -> Option<Vec<PickItem>> {
        let current = self.location();
        let items = self.locations().into_iter().map(|location| {
            let name = name(&location);
            let label = match Some(&location) == current.as_ref() {
                true => Label::Message(Message::new("branches.current").with("branch", name)),
                false => Label::Data(name),
            };
            PickItem {
                label,
                detail: Some(location.inside.clone()).filter(|inside| !inside.is_empty()),
                icon: Some(Icon::Action(ActionIcon::Branch)),
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: WORK_WITH.into(),
                    arguments: vec![Argument::new(PLACE, location.inside)],
                },
            }
        });
        (list == REPOSITORIES).then(|| items.collect())
    }

    /// `None` for another command.
    pub(crate) async fn repository_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if !matches!(command, CHOOSE | WORK_WITH) {
            return None;
        }
        if self.known_repository().await.is_none() {
            return Some(self.say("git.no-repository-branches"));
        }
        match command {
            CHOOSE if self.locations().len() < 2 => Some(self.say("git.one-repository")),
            CHOOSE => {
                let lists = &self.host.pick_lists;
                Some(lists.show(REPOSITORIES.into(), None, PickAnchor::Center))
            }
            _ => {
                let place = arguments.iter().find_map(|argument| match &argument.value {
                    Value::Text(place) if argument.name == PLACE => Some(place.as_str()),
                    _ => None,
                });
                Some(self.work_with(place.unwrap_or_default()).map(|_| ()))
            }
        }
    }

    /// The window works with the repository that a file of the project is in, as after a click on an annotation. `false`:
    /// not now, and the person was told why.
    pub(crate) fn work_with_the_one_of(&self, path: &str) -> Result<bool, ApiError> {
        let place = {
            let state = self.state();
            let root = state.root.as_ref().filter(|_| !path.is_empty());
            let opened = root.and_then(|root| of_path(&state.roots, root, path));
            opened.map(|opened| opened.location.inside.clone())
        };
        match place {
            Some(place) => self.work_with(&place),
            None => Ok(true),
        }
    }

    /// From now on the window works with the repository in this directory of the project. An operation that runs or waits
    /// was asked for in the one before, so it ends first; what was asked about that one goes away, since an answer would be
    /// about this one.
    fn work_with(&self, place: &str) -> Result<bool, ApiError> {
        let opened = {
            let state = self.state();
            let mut roots = state.roots.iter();
            let opened = roots
                .find(|opened| opened.location.inside == place)
                .cloned();
            let current = state.repository.as_ref();
            match opened {
                Some(opened) if current.is_some_and(|now| Arc::ptr_eq(now, &opened)) => {
                    return Ok(true);
                }
                opened => opened,
            }
        };
        let Some(opened) = opened else {
            return self.say("git.no-repository-branches").map(|()| false);
        };
        if self.branching.operations.is_busy() {
            return self.say("git.repository-busy").map(|()| false);
        }
        {
            let mut state = self.state();
            state.repository = Some(opened);
            state.snapshot = None;
            state.chosen = Some(place.to_owned());
        }
        let storage = &self.host.storage;
        let _ = storage.set(Store::Project, KEPT.into(), Some(place.to_owned()));
        *self.pushing() = Default::default();
        self.forget_the_files();
        for contribution in crate::contributions() {
            if let Contribution::Notification(asks) = contribution
                && !asks.actions.is_empty()
            {
                let _ = self.host.notifications.hide(asks.id);
            }
        }
        self.commit.another_repository();
        // The log has the commits of every repository; only a path is one of the repository there was.
        self.log.set_path(None);
        self.want(Wanted::DISCOVER).map(|()| true)
    }

    /// Which of the repositories the window works with: the one an operation runs in, the one the person chose, now or in
    /// an earlier run, else the first one.
    pub(crate) fn the_chosen_of(&self, roots: &[Arc<Opened>]) -> Option<Arc<Opened>> {
        let of = |place: &str| roots.iter().find(|opened| opened.location.inside == place);
        let busy = self.branching.operations.is_busy();
        let current = self.location().filter(|_| busy);
        if let Some(opened) = current.and_then(|location| of(&location.inside)) {
            return Some(opened.clone());
        }
        let chosen = self.state().chosen.clone().or_else(|| {
            let kept = self.host.storage.get(Store::Project, KEPT.into());
            kept.ok().flatten()
        });
        let chosen = chosen.and_then(|place| of(&place));
        chosen.or_else(|| roots.first()).cloned()
    }

    /// Where every repository of the project is, by their paths.
    pub fn locations(&self) -> Vec<repository::Location> {
        let state = self.state();
        let locations = state.roots.iter().map(|opened| opened.location.clone());
        locations.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g51_a_path_is_in_a_directory_by_whole_names() {
        assert!(is_in("lib/a.ts", "lib") && is_in("lib", "lib/") && is_in("lib/a.ts", "lib/"));
        assert!(!is_in("library/a.ts", "lib") && !is_in("li", "lib"));
    }
}
