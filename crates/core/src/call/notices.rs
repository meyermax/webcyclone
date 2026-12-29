//! What happened to documents and to the project, as it waits for a plugin to hear it (AR-4).
//!
//! Typing makes events faster than some plugin handles them. The ones that wait are joined: the plugin
//! hears later, but everything (docs/decisions/0021).

use std::collections::{BTreeMap, BTreeSet};

use crate::api::{
    documents::{Document, DocumentChange, DocumentEvent},
    project::{FileChange, ProjectEvent},
    text::TextEdit,
    vcs::{DirectoryChange, VcsEvent},
};

/// More edits than this, or more text, are not listed: the plugin takes the whole text.
const MAX_EDITS: usize = 1000;
const MAX_TEXT: usize = 1024 * 1024;

/// More changes of files than this are not listed: the plugin looks at some places again. It is a lot, for
/// a language server has no word for "look again": it wants the name of every file.
const MAX_FILES: usize = 50_000;

/// How many places to look at again there may be.
const MAX_PLACES: usize = 100;

/// More changed paths than this in the watched directories of a provider of version control are not listed:
/// it looks at the directories again (GIT-1). A `git gc` or a rebase changes tens; a checkout of a branch
/// with many references, hundreds.
const MAX_VCS_PATHS: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Notice {
    Document(DocumentEvent),
    Project(ProjectEvent),
    /// For the provider of version control with this id (`vcs-handler.event`).
    Vcs(String, VcsEvent),
}

impl Notice {
    pub(super) fn document(mut event: DocumentEvent) -> Self {
        if let DocumentEvent::Changed(change) = &mut event {
            bound_edits(&mut change.edits);
        }
        Self::Document(event)
    }

    pub(super) fn project(event: ProjectEvent) -> Self {
        Self::Project(match event {
            ProjectEvent::FilesChanged(files) if files.len() > MAX_FILES => {
                ProjectEvent::Rescan(places(files.into_iter().map(|file| file.path)))
            }
            ProjectEvent::Rescan(again) => ProjectEvent::Rescan(places(again.into_iter())),
            event => event,
        })
    }

    pub(super) fn vcs(provider: String, event: VcsEvent) -> Self {
        let event = match event {
            VcsEvent::Changed(changes) => bound_directories(changes),
            VcsEvent::Rescan(directories) => VcsEvent::Rescan(directories),
        };
        Self::Vcs(provider, event)
    }

    /// Whether this says now what the later one does too. What the later one has is taken then.
    pub(super) fn join(&mut self, later: &mut Self) -> bool {
        match (self, later) {
            (Self::Document(earlier), Self::Document(later)) => join_documents(earlier, later),
            (Self::Project(earlier), Self::Project(later)) => join_projects(earlier, later),
            (Self::Vcs(provider, earlier), Self::Vcs(of_later, later)) if provider == of_later => {
                join_vcs(earlier, later);
                true
            }
            _ => false,
        }
    }

    /// What says that this one is lost.
    pub(super) fn loss(&self) -> Option<Self> {
        match self {
            Self::Document(DocumentEvent::Lost)
            | Self::Project(ProjectEvent::Rescan(_))
            | Self::Vcs(_, VcsEvent::Rescan(_)) => None,
            Self::Document(_) => Some(Self::Document(DocumentEvent::Lost)),
            Self::Project(_) => Some(Self::Project(ProjectEvent::Rescan(Vec::new()))),
            Self::Vcs(provider, _) => {
                Some(Self::Vcs(provider.clone(), VcsEvent::Rescan(Vec::new())))
            }
        }
    }

    /// For the place of an error: `document event, changed src/a.ts`.
    pub(super) fn describe(&self) -> String {
        match self {
            Self::Document(event) => {
                let what = match event {
                    DocumentEvent::Opened(Document { path, .. }) => format!("opened {path}"),
                    DocumentEvent::Changed(DocumentChange { path, .. }) => {
                        format!("changed {path}")
                    }
                    DocumentEvent::IndentationChanged(Document { path, .. }) => {
                        format!("indentation of {path}")
                    }
                    DocumentEvent::Saved(Document { path, .. }) => format!("saved {path}"),
                    DocumentEvent::Closed(path) => format!("closed {path}"),
                    DocumentEvent::Lost => "lost".to_owned(),
                    DocumentEvent::SelectionChanged(editor) => {
                        format!("selection in {}", editor.path)
                    }
                };
                format!("document event, {what}")
            }
            Self::Project(event) => {
                let what = match event {
                    ProjectEvent::TrustChanged(trusted) => format!("trusted: {trusted}"),
                    ProjectEvent::FilesChanged(files) => format!("{} files changed", files.len()),
                    ProjectEvent::Rescan(places) => format!("rescan of {} places", places.len()),
                    ProjectEvent::ProgramEnded(end) => format!("{:?} ended", end.program),
                };
                format!("project event, {what}")
            }
            Self::Vcs(provider, event) => {
                let what = match event {
                    VcsEvent::Changed(changes) => {
                        let paths: usize = changes.iter().map(|change| change.paths.len()).sum();
                        format!("{paths} paths changed")
                    }
                    VcsEvent::Rescan(directories) => {
                        format!("rescan of {} directories", directories.len())
                    }
                };
                format!("version control event of {provider}, {what}")
            }
        }
    }
}

/// Takes the later event of the directories of version control into the earlier one (GIT-1): the paths of
/// a directory together, in the order they came; a `rescan` covers the changes of its directories, an empty
/// one everything.
fn join_vcs(earlier: &mut VcsEvent, later: &mut VcsEvent) {
    let later = std::mem::replace(later, VcsEvent::Rescan(Vec::new()));
    let earlier_one = std::mem::replace(earlier, VcsEvent::Rescan(Vec::new()));
    *earlier = match (earlier_one, later) {
        (VcsEvent::Changed(mut changes), VcsEvent::Changed(more)) => {
            for change in more {
                match changes
                    .iter_mut()
                    .find(|own| own.directory == change.directory)
                {
                    Some(own) => {
                        for path in change.paths {
                            if !own.paths.contains(&path) {
                                own.paths.push(path);
                            }
                        }
                    }
                    None => changes.push(change),
                }
            }
            bound_directories(changes)
        }
        (VcsEvent::Rescan(again), VcsEvent::Rescan(more)) => {
            match again.is_empty() || more.is_empty() {
                true => VcsEvent::Rescan(Vec::new()),
                false => VcsEvent::Rescan(with_directories(again, more)),
            }
        }
        (VcsEvent::Rescan(again), VcsEvent::Changed(changes))
        | (VcsEvent::Changed(changes), VcsEvent::Rescan(again)) => match again.is_empty() {
            true => VcsEvent::Rescan(Vec::new()),
            false => {
                let more = changes.into_iter().map(|change| change.directory);
                VcsEvent::Rescan(with_directories(again, more))
            }
        },
    };
}

/// `again` and the ones of `more` that are not in it.
fn with_directories(mut again: Vec<String>, more: impl IntoIterator<Item = String>) -> Vec<String> {
    for directory in more {
        if !again.contains(&directory) {
            again.push(directory);
        }
    }
    again
}

/// Too many paths are a `rescan` of their directories.
fn bound_directories(changes: Vec<DirectoryChange>) -> VcsEvent {
    let paths: usize = changes.iter().map(|change| change.paths.len()).sum();
    match paths > MAX_VCS_PATHS {
        true => {
            let directories = changes.into_iter().map(|change| change.directory);
            VcsEvent::Rescan(with_directories(Vec::new(), directories))
        }
        false => VcsEvent::Changed(changes),
    }
}

fn join_documents(earlier: &mut DocumentEvent, later: &mut DocumentEvent) -> bool {
    match (earlier, later) {
        // Whoever hears that takes everything anew.
        (DocumentEvent::Lost, _) => true,
        (DocumentEvent::Changed(earlier), DocumentEvent::Changed(later))
            if earlier.path == later.path =>
        {
            let is_next = earlier.version == later.previous_version;
            earlier.edits = match (earlier.edits.take(), later.edits.take()) {
                (Some(mut edits), Some(more)) if is_next => {
                    edits.extend(more);
                    Some(edits)
                }
                _ => None,
            };
            bound_edits(&mut earlier.edits);
            earlier.version = later.version;
            true
        }
        // The last word counts.
        (DocumentEvent::IndentationChanged(earlier), DocumentEvent::IndentationChanged(later))
            if earlier.path == later.path =>
        {
            earlier.clone_from(later);
            true
        }
        // Where the user is now, whichever editor it is (`documents.wit`).
        (DocumentEvent::SelectionChanged(earlier), DocumentEvent::SelectionChanged(later)) => {
            earlier.clone_from(later);
            true
        }
        _ => false,
    }
}

fn join_projects(earlier: &mut ProjectEvent, later: &mut ProjectEvent) -> bool {
    match (earlier, later) {
        (ProjectEvent::TrustChanged(earlier), ProjectEvent::TrustChanged(later)) => {
            *earlier = *later;
            true
        }
        (ProjectEvent::Rescan(again), ProjectEvent::Rescan(more)) => {
            *again = joined_places(std::mem::take(again), std::mem::take(more));
            true
        }
        (ProjectEvent::Rescan(_), ProjectEvent::FilesChanged(more)) if more.is_empty() => true,
        (ProjectEvent::Rescan(again), ProjectEvent::FilesChanged(more)) => {
            let more = places(std::mem::take(more).into_iter().map(|file| file.path));
            *again = joined_places(std::mem::take(again), more);
            true
        }
        (earlier @ ProjectEvent::FilesChanged(_), ProjectEvent::Rescan(more)) => {
            let ProjectEvent::FilesChanged(files) = earlier else {
                return false;
            };
            let files = std::mem::take(files);
            let more = std::mem::take(more);
            *earlier = ProjectEvent::Rescan(match files.is_empty() {
                true => more,
                false => {
                    let again = places(files.into_iter().map(|file| file.path));
                    joined_places(again, more)
                }
            });
            true
        }
        (earlier, ProjectEvent::FilesChanged(more)) => {
            let ProjectEvent::FilesChanged(files) = earlier else {
                return false;
            };
            join_files(files, std::mem::take(more));
            if files.len() > MAX_FILES {
                let files = std::mem::take(files).into_iter();
                *earlier = ProjectEvent::Rescan(places(files.map(|file| file.path)));
            }
            true
        }
        (
            _,
            ProjectEvent::TrustChanged(_) | ProjectEvent::Rescan(_) | ProjectEvent::ProgramEnded(_),
        ) => false,
    }
}

/// Two lists of places to look at again. An empty one is the whole project.
fn joined_places(again: Vec<String>, more: Vec<String>) -> Vec<String> {
    match again.is_empty() || more.is_empty() {
        true => Vec::new(),
        false => places(again.into_iter().chain(more)),
    }
}

/// The places to look at for these files and directories: themselves, or directories they are in when there
/// are too many. The whole project is an empty list.
fn places(paths: impl Iterator<Item = String>) -> Vec<String> {
    let paths: Vec<_> = paths.collect();
    let mut levels = BTreeMap::<usize, BTreeSet<&str>>::new();
    for path in &paths {
        levels.entry(depth(path)).or_default().insert(path);
    }
    if levels.contains_key(&0) {
        return Vec::new();
    }
    let mut count: usize = levels.values().map(BTreeSet::len).sum();
    while count > MAX_PLACES
        && let Some((depth, deepest)) = levels.pop_last()
    {
        if depth == 1 {
            return Vec::new();
        }
        let parents = levels.entry(depth - 1).or_default();
        count -= deepest.len() + parents.len();
        parents.extend(deepest.into_iter().filter_map(parent));
        count += parents.len();
    }
    // What is inside of a place is looked at with it.
    let all: BTreeSet<&str> = levels.into_values().flatten().collect();
    let is_inside = |path: &&&str| {
        let mut directories = std::iter::successors(parent(path), |path| parent(path));
        directories.any(|directory| all.contains(directory))
    };
    let outermost = all.iter().filter(|path| !is_inside(path));
    outermost.map(|path| (*path).to_owned()).collect()
}

/// How many names a path has. The root of the project has none.
fn depth(path: &str) -> usize {
    let names = path.split(std::path::is_separator);
    names.filter(|name| !name.is_empty()).count()
}

fn parent(path: &str) -> Option<&str> {
    let (parent, _) = path.rsplit_once(std::path::is_separator)?;
    (!parent.is_empty()).then_some(parent)
}

/// A file that is saved again and again is one change.
fn join_files(files: &mut Vec<FileChange>, more: Vec<FileChange>) {
    for change in more {
        if files.last() != Some(&change) {
            files.push(change);
        }
    }
}

fn bound_edits(edits: &mut Option<Vec<TextEdit>>) {
    let is_too_much = |edits: &Vec<TextEdit>| {
        let text = edits.iter().map(|edit| edit.new_text.len()).sum::<usize>();
        edits.len() > MAX_EDITS || text > MAX_TEXT
    };
    if edits.as_ref().is_some_and(is_too_much) {
        *edits = None;
    }
}

/// The document an event is about; `None`: about all of them.
pub(super) fn path_of(event: &DocumentEvent) -> Option<&str> {
    match event {
        DocumentEvent::Opened(document)
        | DocumentEvent::Saved(document)
        | DocumentEvent::IndentationChanged(document) => Some(&document.path),
        DocumentEvent::Changed(change) => Some(&change.path),
        DocumentEvent::Closed(path) => Some(path),
        DocumentEvent::SelectionChanged(editor) => Some(&editor.path),
        DocumentEvent::Lost => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{
        documents::Indentation,
        project::ChangeKind,
        text::{Position, Range},
    };

    fn change(path: &str, previous_version: u32, version: u32, texts: &[&str]) -> Notice {
        let edits = texts.iter().map(|text| {
            let at = Range::at(Position::new(version, 0));
            TextEdit::new(at, *text)
        });
        Notice::document(DocumentEvent::Changed(DocumentChange {
            path: path.into(),
            previous_version,
            version,
            edits: Some(edits.collect()),
        }))
    }

    fn files(paths: &[&str]) -> Notice {
        let changes = paths.iter().map(|path| FileChange {
            path: (*path).into(),
            kind: ChangeKind::Changed,
        });
        Notice::project(ProjectEvent::FilesChanged(changes.collect()))
    }

    fn joined(mut earlier: Notice, mut later: Notice) -> Option<Notice> {
        earlier.join(&mut later).then_some(earlier)
    }

    fn edits(notice: &Notice) -> Option<usize> {
        let Notice::Document(DocumentEvent::Changed(change)) = notice else {
            panic!("a change");
        };
        change.edits.as_ref().map(Vec::len)
    }

    #[test]
    fn pl6_changes_of_one_document_are_joined_in_order() {
        let both = joined(change("a", 1, 2, &["x"]), change("a", 2, 4, &["y", "z"])).unwrap();
        let Notice::Document(DocumentEvent::Changed(change)) = both else {
            panic!("a change");
        };
        assert_eq!((change.previous_version, change.version), (1, 4));
        let texts = change.edits.unwrap().into_iter().map(|edit| edit.new_text);
        assert_eq!(texts.collect::<Vec<_>>(), ["x", "y", "z"]);
    }

    #[test]
    fn pl6_changes_of_different_documents_are_not_joined() {
        assert_eq!(
            joined(change("a", 1, 2, &["x"]), change("b", 2, 3, &["y"])),
            None
        );
        let closed = || Notice::document(DocumentEvent::Closed("a".into()));
        assert_eq!(joined(change("a", 1, 2, &["x"]), closed()), None);
        assert_eq!(joined(closed(), change("a", 2, 3, &["x"])), None);
        assert_eq!(joined(change("a", 1, 2, &["x"]), files(&["a"])), None);
        assert_eq!(joined(files(&["a"]), change("a", 1, 2, &["x"])), None);
    }

    /// The edits between would be missing.
    #[test]
    fn pl6_changes_that_do_not_follow_each_other_have_no_edits() {
        let both = joined(change("a", 1, 2, &["x"]), change("a", 3, 4, &["y"])).unwrap();
        assert_eq!(edits(&both), None);
        let next = joined(both, change("a", 4, 5, &["z"])).unwrap();
        assert_eq!(edits(&next), None);
    }

    #[test]
    fn ar4_too_many_edits_are_replaced_with_the_whole_text() {
        let many = ["x"; MAX_EDITS];
        let big = "й".repeat(MAX_TEXT / 2 + 1);
        assert_eq!(edits(&change("a", 1, 2, &many)), Some(MAX_EDITS));
        assert_eq!(edits(&change("a", 1, 2, &[&big])), None);
        let both = joined(change("a", 1, 2, &many), change("a", 2, 3, &["y"])).unwrap();
        assert_eq!(edits(&both), None);
    }

    #[test]
    fn rel1_whoever_lost_events_needs_no_more_of_them() {
        let lost = || Notice::document(DocumentEvent::Lost);
        assert_eq!(joined(lost(), change("a", 1, 2, &["x"])), Some(lost()));
        assert_eq!(joined(lost(), lost()), Some(lost()));
        let rescan = || rescan(&[]);
        assert_eq!(joined(rescan(), files(&["a"])), Some(rescan()));
        assert_eq!(joined(files(&["a"]), rescan()), Some(rescan()));
        assert_eq!(joined(rescan(), rescan()), Some(rescan()));
        assert_eq!(joined(rescan(), lost()), None);
        let trusted = Notice::project(ProjectEvent::TrustChanged(true));
        assert_eq!(joined(rescan(), trusted), None, "nothing else says so");
    }

    #[test]
    fn pl6_changes_of_files_are_joined_up_to_the_limit() {
        let both = joined(files(&["a", "b"]), files(&["b", "c"])).unwrap();
        assert_eq!(both, files(&["a", "b", "c"]));
        // As many as switching a branch changes.
        let many = vec!["src/a"; 50_000];
        assert_eq!(files(&many), files(&many), "listed");
        assert!(matches!(
            files(&many),
            Notice::Project(ProjectEvent::FilesChanged(_))
        ));
        let both = joined(files(&many), files(&["src/b"])).unwrap();
        assert_eq!(both, rescan(&["src/a", "src/b"]));
        let many = vec!["src/a"; 50_001];
        assert_eq!(files(&many), rescan(&["src/a"]));
    }

    fn rescan(places: &[&str]) -> Notice {
        let places = places.iter().map(|place| (*place).to_owned());
        Notice::Project(ProjectEvent::Rescan(places.collect()))
    }

    /// `npm install` in a project: the search does not look at the rest of it again.
    #[test]
    fn nav6_too_many_changes_are_the_directories_they_are_in() {
        let packages = (0..3_000).flat_map(|package| {
            let files = (0..20).map(move |file| format!("node_modules/p{package}/lib/f{file}.js"));
            files.chain([format!("node_modules/p{package}/package.json")])
        });
        let mut paths: Vec<_> = packages.collect();
        paths.push("package-lock.json".into());
        paths.push("src/app/generated.ts".into());
        let paths: Vec<_> = paths.iter().map(String::as_str).collect();
        assert_eq!(
            files(&paths),
            rescan(&["node_modules", "package-lock.json", "src"])
        );
    }

    #[test]
    fn nav6_places_to_look_at_again_are_joined() {
        let joined = |earlier, later| joined(earlier, later).unwrap();
        assert_eq!(
            joined(rescan(&["b/c"]), rescan(&["a", "b/d"])),
            rescan(&["a", "b/c", "b/d"])
        );
        assert_eq!(
            joined(rescan(&["b/c", "bc"]), rescan(&["b"])),
            rescan(&["b", "bc"]),
            "what is inside is looked at with it"
        );
        assert_eq!(
            joined(rescan(&["a"]), files(&["b", "a/c"])),
            rescan(&["a", "b"])
        );
        assert_eq!(joined(files(&["b"]), rescan(&["a"])), rescan(&["a", "b"]));
        for everything in [
            joined(rescan(&["a"]), rescan(&[])),
            joined(rescan(&[]), rescan(&["a"])),
            joined(files(&["a"]), rescan(&[])),
            joined(rescan(&["a"]), rescan(&[""])),
        ] {
            assert_eq!(everything, rescan(&[]));
        }
        assert_eq!(joined(rescan(&["a"]), files(&[])), rescan(&["a"]));
        assert_eq!(joined(files(&[]), rescan(&["a"])), rescan(&["a"]));
        // Outside of the project too.
        assert_eq!(
            joined(rescan(&["/usr/lib"]), files(&["/usr/lib/a.ts"])),
            rescan(&["/usr/lib"])
        );
        // So many that only everything is left.
        let many: Vec<_> = (0..=MAX_PLACES).map(|place| place.to_string()).collect();
        let many: Vec<_> = many.iter().map(String::as_str).collect();
        assert_eq!(
            Notice::project(ProjectEvent::Rescan(
                many.iter().map(|place| (*place).to_owned()).collect()
            )),
            rescan(&[])
        );
    }

    #[test]
    fn ed6_the_last_word_about_the_indentation_counts() {
        let indented = |path: &str, size| {
            Notice::document(DocumentEvent::IndentationChanged(Document {
                path: path.into(),
                language: "typescript".into(),
                version: 1,
                indentation: Indentation { size, tabs: false },
            }))
        };
        assert_eq!(
            joined(indented("a", 2), indented("a", 4)),
            Some(indented("a", 4))
        );
        assert_eq!(joined(indented("a", 2), indented("b", 4)), None);
        assert_eq!(joined(indented("a", 2), change("a", 1, 2, &["x"])), None);
    }

    #[test]
    fn sec2_the_last_word_about_trust_counts() {
        let trust = |trusted| Notice::project(ProjectEvent::TrustChanged(trusted));
        assert_eq!(joined(trust(true), trust(false)), Some(trust(false)));
        assert_eq!(joined(trust(true), files(&["a"])), None);
        assert_eq!(joined(files(&["a"]), trust(true)), None);
    }

    fn vcs(provider: &str, changes: &[(&str, &[&str])]) -> Notice {
        let changes = changes.iter().map(|(directory, paths)| DirectoryChange {
            directory: (*directory).into(),
            paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        });
        Notice::vcs(provider.into(), VcsEvent::Changed(changes.collect()))
    }

    fn vcs_rescan(provider: &str, directories: &[&str]) -> Notice {
        let directories = directories.iter().map(|directory| (*directory).to_owned());
        Notice::vcs(provider.into(), VcsEvent::Rescan(directories.collect()))
    }

    /// GIT-1: what changed in the directories of one provider while the plugin was busy is one event, the
    /// paths of a directory together.
    #[test]
    fn git1_changes_of_the_directories_of_a_provider_are_joined() {
        let both = joined(
            vcs("a.git", &[(".git", &["HEAD", "index"])]),
            vcs(
                "a.git",
                &[
                    ("/main/.git", &["packed-refs"]),
                    (".git", &["index", "ORIG_HEAD"]),
                ],
            ),
        );
        assert_eq!(
            both,
            Some(vcs(
                "a.git",
                &[
                    (".git", &["HEAD", "index", "ORIG_HEAD"]),
                    ("/main/.git", &["packed-refs"])
                ]
            ))
        );
        assert_eq!(
            joined(
                vcs("a.git", &[(".git", &["HEAD"])]),
                vcs("b.git", &[(".git", &["HEAD"])])
            ),
            None,
            "another provider"
        );
        assert_eq!(
            joined(vcs("a.git", &[(".git", &["HEAD"])]), files(&[".git"])),
            None
        );
        assert_eq!(
            joined(files(&["a"]), vcs("a.git", &[(".git", &["HEAD"])])),
            None
        );
    }

    /// GIT-1, REL-1: looking at a directory again covers what changed in it; looking at all of them, the rest.
    #[test]
    fn rel1_a_rescan_of_the_directories_covers_their_changes() {
        let changed = || vcs("a.git", &[(".git", &["HEAD"]), ("/main/.git", &["config"])]);
        assert_eq!(
            joined(vcs_rescan("a.git", &[".git"]), changed()),
            Some(vcs_rescan("a.git", &[".git", "/main/.git"]))
        );
        assert_eq!(
            joined(changed(), vcs_rescan("a.git", &["/other"])),
            Some(vcs_rescan("a.git", &["/other", ".git", "/main/.git"]))
        );
        assert_eq!(
            joined(vcs_rescan("a.git", &[]), changed()),
            Some(vcs_rescan("a.git", &[]))
        );
        assert_eq!(
            joined(changed(), vcs_rescan("a.git", &[])),
            Some(vcs_rescan("a.git", &[]))
        );
        assert_eq!(
            joined(
                vcs_rescan("a.git", &[".git"]),
                vcs_rescan("a.git", &[".git", "/x"])
            ),
            Some(vcs_rescan("a.git", &[".git", "/x"]))
        );
        assert_eq!(
            joined(vcs_rescan("a.git", &[".git"]), vcs_rescan("a.git", &[])),
            Some(vcs_rescan("a.git", &[]))
        );
        assert_eq!(changed().loss(), Some(vcs_rescan("a.git", &[])));
        assert_eq!(vcs_rescan("a.git", &[".git"]).loss(), None);
    }

    /// AR-4: a `git gc` of a big repository or a checkout with thousands of references is not listed path by
    /// path: the provider looks at the directories again.
    #[test]
    fn ar4_too_many_paths_of_version_control_are_a_rescan() {
        let many: Vec<String> = (0..=MAX_VCS_PATHS)
            .map(|number| format!("refs/tags/{number}"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            vcs("a.git", &[(".git", &many)]),
            vcs_rescan("a.git", &[".git"])
        );
        let half = &many[..MAX_VCS_PATHS];
        assert!(matches!(
            vcs("a.git", &[(".git", half)]),
            Notice::Vcs(_, VcsEvent::Changed(_))
        ));
        let both = joined(
            vcs("a.git", &[(".git", half)]),
            vcs("a.git", &[("/main/.git", &["x"])]),
        );
        assert_eq!(both, Some(vcs_rescan("a.git", &[".git", "/main/.git"])));
    }

    #[test]
    fn rel1_a_lost_event_leaves_one_mark_of_its_kind() {
        let lost = Notice::document(DocumentEvent::Lost);
        assert_eq!(change("a", 1, 2, &["x"]).loss(), Some(lost));
        assert_eq!(files(&["a"]).loss(), Some(rescan(&[])));
        assert_eq!(Notice::document(DocumentEvent::Lost).loss(), None);
        assert_eq!(rescan(&["a"]).loss(), None);
    }
}
