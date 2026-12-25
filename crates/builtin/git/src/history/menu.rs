//! The menu of a commit of the log (G8, docs/decisions/0197), without the screen: what may be done with it, and the menus
//! of the branches and the tags that point at it; and the menu of several commits (G10).

use webcyclone_plugin_api::texts::Message;

use super::{
    CHECKOUT, NEW_BRANCH, NEW_TAG, PUSH_UP_TO, REBASE_ONTO,
    compare::{COMPARE_LOCAL, COMPARE_VERSIONS},
    pick::{CHERRY_PICK, REVERT},
    reset::{RESET_TO_HERE, UNDO_COMMIT},
    rewrite::{DROP, EDIT_MESSAGE, FIXUP, INTERACTIVE, SQUASH, SQUASH_INTO},
    show::SHOW_REPOSITORY,
    shown,
};
use crate::{
    branch_actions::{self as of_a_branch, MenuOf},
    branch_tree::{HEAD, TAG},
    branches::{LOCAL, REMOTE},
    hosting::{COPY_COMMIT, OPEN_COMMIT},
    log::{Label, LabelKind, commands::COPY_REVISION},
    patch::{COPY_OF_COMMIT, CREATE_OF_COMMIT},
};

/// More branches or tags than these go into a submenu of their own.
const BRANCHES: usize = 2;
const TAGS: usize = 1;

/// A line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Separator,
    /// About the commit.
    Item {
        command: &'static str,
        message: Message,
        available: bool,
    },
    /// About a branch or a tag, by its full name.
    ItemOf {
        command: &'static str,
        message: Message,
        available: bool,
        element: String,
    },
    Submenu {
        name: String,
        message: Message,
        lines: Vec<Line>,
    },
}

/// The commit, and what the menu asks about it.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    /// The full id.
    pub commit: &'a str,
    pub labels: &'a [Label],
    /// The current branch, short; `None` with HEAD on a commit.
    pub current: Option<&'a str>,
    /// HEAD is here.
    pub is_head: bool,
    /// It has more than one parent.
    pub is_merge: bool,
}

/// A branch or a tag at the commit.
struct Reference<'a> {
    of: MenuOf,
    name: &'a str,
    full: String,
}

fn references(labels: &[Label]) -> Vec<Reference<'_>> {
    let mut labels: Vec<&Label> = labels.iter().collect();
    labels.sort_by_key(|label| label.kind);
    let references = labels.into_iter().filter_map(|label| {
        let (of, prefix) = match label.kind {
            LabelKind::Current => (MenuOf::Current, LOCAL),
            LabelKind::Local => (MenuOf::Local, LOCAL),
            LabelKind::Remote => (MenuOf::Remote, REMOTE),
            LabelKind::Tag => (MenuOf::Tag, TAG),
            LabelKind::Head => return None,
        };
        Some(Reference {
            of,
            name: &label.name,
            full: format!("{prefix}{}", label.name),
        })
    });
    references.collect()
}

/// The menu, in the groups of the reference.
pub fn menu(place: &Place<'_>) -> Vec<Line> {
    let item = |command: &'static str, key: &str| Line::Item {
        command,
        message: Message::new(key)
            .with("commit", shown(place.commit))
            .with("current", place.current.unwrap_or(HEAD)),
        available: true,
    };
    // The changes of a merge are the ones of its commits.
    let of_changes = |line: Line, is_here: bool| match place.is_merge || is_here {
        true => gray(line),
        false => line,
    };
    let references = references(place.labels);
    let (tags, branches): (Vec<_>, Vec<_>) = references
        .iter()
        .partition(|reference| reference.of == MenuOf::Tag);
    let mut changes = vec![
        item(RESET_TO_HERE, "history.menu.reset-to-here"),
        of_changes(item(REVERT, "history.menu.revert"), false),
    ];
    if place.is_head {
        // Revert is for a commit that others may have.
        let is_pushed = branches.iter().any(|branch| branch.of == MenuOf::Remote);
        changes.push(of_changes(
            item(UNDO_COMMIT, "history.menu.undo-commit"),
            is_pushed,
        ));
    }
    let mut history = Vec::new();
    if place.current.is_some() {
        history.push(match place.is_head {
            true => gray(item(REBASE_ONTO, "history.menu.rebase-onto")),
            false => item(REBASE_ONTO, "history.menu.rebase-onto"),
        });
        history.push(item(PUSH_UP_TO, "history.menu.push-up-to"));
    }
    let of_branches = ("branches", "history.menu.branches");
    let mut marks = submenus(&branches, BRANCHES, of_branches, place.current);
    let of_tags = ("tags", "history.menu.tags");
    marks.extend(submenus(&tags, TAGS, of_tags, place.current));
    marks.push(item(NEW_BRANCH, "history.menu.new-branch"));
    marks.push(item(NEW_TAG, "history.menu.new-tag"));
    // A merge is not made anew (G11).
    let made_anew = |line: Line| match place.is_merge {
        true => gray(line),
        false => line,
    };
    let rewritten = vec![
        made_anew(item(EDIT_MESSAGE, "history.menu.edit-message")),
        made_anew(item(FIXUP, "history.menu.fixup")),
        made_anew(item(SQUASH_INTO, "history.menu.squash-into")),
        made_anew(item(DROP, "history.menu.drop")),
        made_anew(item(INTERACTIVE, "history.menu.rebase-interactively")),
    ];
    let groups = [
        vec![
            item(COPY_REVISION, "commands.log-copy-revision"),
            of_changes(item(CREATE_OF_COMMIT, "history.menu.create-patch"), false),
            of_changes(item(COPY_OF_COMMIT, "history.menu.copy-patch"), false),
            of_changes(item(CHERRY_PICK, "history.menu.cherry-pick"), place.is_head),
        ],
        vec![
            checkout(place, &branches),
            item(SHOW_REPOSITORY, "history.menu.show-repository"),
            item(COMPARE_LOCAL, "history.menu.compare-local"),
        ],
        changes,
        rewritten,
        history,
        marks,
        // Its page on the server (G31).
        vec![
            item(COPY_COMMIT, "commands.log-copy-link"),
            item(OPEN_COMMIT, "commands.log-view-in-browser"),
        ],
    ];
    joined(groups)
}

/// The menu of several selected commits (G10): only what is done with all of them. `has_merge`: one of them is a merge.
pub fn menu_of_several(count: usize, has_merge: bool) -> Vec<Line> {
    let item = |command: &'static str, key: &str, available: bool| Line::Item {
        command,
        message: Message::new(key),
        available,
    };
    joined([
        vec![
            item(COPY_REVISION, "history.menu.copy-revisions", true),
            item(CHERRY_PICK, "history.menu.cherry-pick", !has_merge),
        ],
        vec![item(
            COMPARE_VERSIONS,
            "history.menu.compare-versions",
            count == 2,
        )],
        vec![
            item(REVERT, "history.menu.revert-several", !has_merge),
            item(SQUASH, "history.menu.squash", !has_merge),
            item(DROP, "history.menu.drop-several", !has_merge),
        ],
    ])
}

/// The groups with a line between them.
fn joined(groups: impl IntoIterator<Item = Vec<Line>>) -> Vec<Line> {
    let mut lines = Vec::new();
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !lines.is_empty() {
            lines.push(Line::Separator);
        }
        lines.extend(group);
    }
    lines
}

fn gray(line: Line) -> Line {
    match line {
        Line::Item {
            command, message, ..
        } => Line::Item {
            command,
            message,
            available: false,
        },
        line => line,
    }
}

/// Checkout of the revision; with branches at the commit a submenu, where they come first.
fn checkout(place: &Place<'_>, branches: &[&Reference<'_>]) -> Line {
    let others = branches
        .iter()
        .filter(|branch| branch.of != MenuOf::Current);
    let mut lines: Vec<Line> = others
        .map(|branch| Line::ItemOf {
            command: of_a_branch::CHECKOUT,
            message: Message::new("history.menu.checkout-branch").with("branch", branch.name),
            available: true,
            element: branch.full.clone(),
        })
        .collect();
    let revision = |key: &str| Line::Item {
        command: CHECKOUT,
        message: Message::new(key).with("commit", shown(place.commit)),
        // HEAD on this commit already, and on no branch.
        available: !place.is_head || place.current.is_some(),
    };
    if lines.is_empty() {
        return revision("history.menu.checkout-revision");
    }
    lines.push(revision("history.menu.revision"));
    Line::Submenu {
        name: "checkout".into(),
        message: Message::new("history.menu.checkout"),
        lines,
    }
}

/// The menu of each branch or tag, all in one submenu when they are many.
fn submenus(
    references: &[&Reference<'_>],
    most: usize,
    (name, title): (&str, &str),
    current: Option<&str>,
) -> Vec<Line> {
    let is_many = references.len() > most;
    let lines: Vec<Line> = references
        .iter()
        .map(|reference| {
            let key = match (is_many, reference.of) {
                (true, _) => "history.menu.name",
                (false, MenuOf::Tag) => "history.menu.tag",
                (false, _) => "history.menu.branch",
            };
            Line::Submenu {
                name: reference.full.clone(),
                message: Message::new(key).with("branch", reference.name),
                lines: of(reference, current.unwrap_or(HEAD)),
            }
        })
        .collect();
    match is_many {
        true => vec![Line::Submenu {
            name: name.into(),
            message: Message::new(title),
            lines,
        }],
        false => lines,
    }
}

/// The menu that the branch or the tag has in the tree of the branches.
fn of(reference: &Reference<'_>, current: &str) -> Vec<Line> {
    let lines = of_a_branch::menu(reference.of, reference.name, current).into_iter();
    let lines = lines.map(|line| match line {
        of_a_branch::Line::Separator => Line::Separator,
        of_a_branch::Line::Item {
            command,
            message,
            available,
        } => Line::ItemOf {
            command,
            message,
            available,
            element: reference.full.clone(),
        },
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef01234567";

    fn label(kind: LabelKind, name: &str) -> Label {
        Label {
            kind,
            name: name.into(),
        }
    }

    /// The lines of a menu: the text's key without its table, its arguments, `(gray)`, the lines of a submenu.
    fn read(lines: &[Line]) -> Vec<String> {
        let words = |message: &Message, available: bool| {
            let key = message.key.rsplit('.').next().unwrap_or_default();
            let arguments = message.arguments.iter();
            let values: Vec<&str> = arguments.map(|it| it.value.as_str()).collect();
            let gray = if available { "" } else { " (gray)" };
            format!("{key} {}{gray}", values.join(" "))
        };
        let lines = lines.iter().map(|line| match line {
            Line::Separator => "—".into(),
            Line::Item {
                message, available, ..
            } => words(message, *available),
            Line::ItemOf {
                message,
                available,
                element,
                ..
            } => format!("{} of {element}", words(message, *available)),
            Line::Submenu { name, message, .. } => format!("{} ▸ {name}", words(message, true)),
        });
        lines.collect()
    }

    fn inside<'a>(lines: &'a [Line], wanted: &str) -> &'a [Line] {
        let mut lines = lines.iter();
        let found = lines.find_map(|line| match line {
            Line::Submenu { name, lines, .. } if name == wanted => Some(lines.as_slice()),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("no submenu {wanted}"))
    }

    /// G8, GT-89, 90, 91, 96, 98: a commit without a name; the one HEAD is on has no rebase onto itself; with HEAD on a
    /// commit nothing is about the current branch, and this commit is not checked out again.
    #[test]
    fn g8_the_menu_of_a_commit() {
        let place = Place {
            commit: ID,
            labels: &[],
            current: Some("main"),
            is_head: false,
            is_merge: false,
        };
        let marks = [
            "new-branch 01234567 main",
            "new-tag 01234567 main",
            "—",
            "log-copy-link 01234567 main",
            "log-view-in-browser 01234567 main",
        ];
        let mut expected = vec![
            "log-copy-revision 01234567 main",
            "create-patch 01234567 main",
            "copy-patch 01234567 main",
            "cherry-pick 01234567 main",
            "—",
            "checkout-revision 01234567",
            "show-repository 01234567 main",
            "compare-local 01234567 main",
            "—",
            "reset-to-here 01234567 main",
            "revert 01234567 main",
            "—",
            "edit-message 01234567 main",
            "fixup 01234567 main",
            "squash-into 01234567 main",
            "drop 01234567 main",
            "rebase-interactively 01234567 main",
            "—",
            "rebase-onto 01234567 main",
            "push-up-to 01234567 main",
            "—",
        ];
        expected.extend(marks);
        assert_eq!(read(&menu(&place)), expected);
        let at_head = Place {
            is_head: true,
            ..place
        };
        expected[3] = "cherry-pick 01234567 main (gray)";
        expected[18] = "rebase-onto 01234567 main (gray)";
        expected.insert(11, "undo-commit 01234567 main");
        assert_eq!(read(&menu(&at_head)), expected);
        let detached = Place {
            current: None,
            ..at_head
        };
        let expected = [
            "log-copy-revision 01234567 HEAD",
            "create-patch 01234567 HEAD",
            "copy-patch 01234567 HEAD",
            "cherry-pick 01234567 HEAD (gray)",
            "—",
            "checkout-revision 01234567 (gray)",
            "show-repository 01234567 HEAD",
            "compare-local 01234567 HEAD",
            "—",
            "reset-to-here 01234567 HEAD",
            "revert 01234567 HEAD",
            "undo-commit 01234567 HEAD",
            "—",
            "edit-message 01234567 HEAD",
            "fixup 01234567 HEAD",
            "squash-into 01234567 HEAD",
            "drop 01234567 HEAD",
            "rebase-interactively 01234567 HEAD",
            "—",
            "new-branch 01234567 HEAD",
            "new-tag 01234567 HEAD",
            "—",
            "log-copy-link 01234567 HEAD",
            "log-view-in-browser 01234567 HEAD",
        ];
        assert_eq!(read(&menu(&detached)), expected);
        let elsewhere = Place {
            is_head: false,
            ..detached
        };
        assert_eq!(read(&menu(&elsewhere))[5], "checkout-revision 01234567");
    }

    /// G9, GT-92, GT-93, GT-95: a merge has no changes of its own for a patch, to pick, to revert or to undo; the last commit is not
    /// undone once a server has it, and is reverted then.
    #[test]
    fn g9_what_may_be_done_with_a_merge_and_with_a_pushed_commit() {
        let grays = |place: &Place<'_>| {
            let lines = read(&menu(place)).into_iter();
            let grays = lines.filter(|line| line.ends_with("(gray)"));
            grays
                .map(|line| line.split(' ').next().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        let merge = Place {
            commit: ID,
            labels: &[],
            current: Some("main"),
            is_head: false,
            is_merge: true,
        };
        let not_anew = [
            "edit-message",
            "fixup",
            "squash-into",
            "drop",
            "rebase-interactively",
        ];
        let with =
            |first: &[&'static str], last: &[&'static str]| [first, &not_anew[..], last].concat();
        let of_its_changes = ["create-patch", "copy-patch", "cherry-pick", "revert"];
        assert_eq!(grays(&merge), with(&of_its_changes, &[]));
        let last = Place {
            is_head: true,
            ..merge
        };
        let of_the_last = [&of_its_changes[..], &["undo-commit"]].concat();
        let of_the_last = with(&of_the_last, &["rebase-onto"]);
        assert_eq!(grays(&last), of_the_last);
        let labels = [
            label(LabelKind::Current, "main"),
            label(LabelKind::Remote, "origin/main"),
        ];
        let pushed = Place {
            labels: &labels,
            is_merge: false,
            ..last
        };
        assert_eq!(
            grays(&pushed),
            ["cherry-pick", "undo-commit", "rebase-onto"]
        );
        let only_here = Place {
            labels: &labels[..1],
            ..pushed
        };
        assert_eq!(grays(&only_here), ["cherry-pick", "rebase-onto"]);
    }

    /// G8, GT-89, GT-99: the branches of the commit are checked out from Checkout, but for the current one; each branch
    /// and each tag has the menu it has in the tree of the branches.
    #[test]
    fn g8_the_branches_and_the_tags_of_a_commit_have_their_menus() {
        let labels = [
            label(LabelKind::Tag, "v1"),
            label(LabelKind::Remote, "origin/main"),
            label(LabelKind::Current, "main"),
        ];
        let place = Place {
            commit: ID,
            labels: &labels,
            current: Some("main"),
            is_head: true,
            is_merge: false,
        };
        let lines = menu(&place);
        let shown = read(&lines);
        assert_eq!(shown[5], "checkout  ▸ checkout");
        assert_eq!(
            of_the_labels(&lines),
            [
                "branch main ▸ refs/heads/main",
                "branch origin/main ▸ refs/remotes/origin/main",
                "tag v1 ▸ refs/tags/v1",
            ]
        );
        assert_eq!(
            read(inside(&lines, "checkout")),
            [
                "checkout-branch origin/main of refs/remotes/origin/main",
                "revision 01234567"
            ]
        );
        let of_main = inside(&lines, "refs/heads/main");
        let in_the_tree = of_a_branch::menu(MenuOf::Current, "main", "main");
        assert_eq!(of_main.len(), in_the_tree.len());
        assert_eq!(read(of_main)[0], "new-from main main of refs/heads/main");
        assert!(read(of_main).contains(&"delete main main (gray) of refs/heads/main".to_owned()));
        assert!(read(of_main).contains(&"—".to_owned()));
        let of_the_tag = read(inside(&lines, "refs/tags/v1"));
        assert_eq!(of_the_tag[0], "checkout v1 main of refs/tags/v1");
    }

    /// The submenus of the branches and the tags of the commit.
    fn of_the_labels(lines: &[Line]) -> Vec<String> {
        let kinds = ["branch ", "tag ", "branches ", "tags "];
        let lines = read(lines).into_iter();
        lines
            .filter(|line| line.contains(" ▸ ") && kinds.iter().any(|kind| line.starts_with(kind)))
            .collect()
    }

    /// G8, GT-99: more than two branches and more than one tag are in a submenu; HEAD on a commit is no branch.
    #[test]
    fn g8_many_branches_and_tags_are_in_a_submenu() {
        let mut labels = vec![
            label(LabelKind::Head, "HEAD"),
            label(LabelKind::Local, "a"),
            label(LabelKind::Local, "b"),
            label(LabelKind::Tag, "v1"),
        ];
        let read_with = |labels: &[Label]| {
            let place = Place {
                commit: ID,
                labels,
                current: None,
                is_head: true,
                is_merge: false,
            };
            menu(&place)
        };
        let few = read_with(&labels);
        assert_eq!(
            of_the_labels(&few),
            [
                "branch a ▸ refs/heads/a",
                "branch b ▸ refs/heads/b",
                "tag v1 ▸ refs/tags/v1"
            ]
        );
        labels.push(label(LabelKind::Remote, "origin/c"));
        labels.push(label(LabelKind::Tag, "v2"));
        let many = read_with(&labels);
        assert_eq!(
            of_the_labels(&many),
            ["branches  ▸ branches", "tags  ▸ tags"]
        );
        assert_eq!(
            read(inside(&many, "branches")),
            [
                "name a ▸ refs/heads/a",
                "name b ▸ refs/heads/b",
                "name origin/c ▸ refs/remotes/origin/c",
            ]
        );
        assert_eq!(
            read(inside(&many, "tags")),
            ["name v1 ▸ refs/tags/v1", "name v2 ▸ refs/tags/v2"]
        );
    }

    /// G10, GT-73, GT-100: several commits have what is done with all of them; two are compared, and with a merge among
    /// them nothing is picked or reverted.
    #[test]
    fn g10_the_menu_of_several_commits() {
        let read = |count, has_merge| -> Vec<String> {
            let lines = read(&menu_of_several(count, has_merge)).into_iter();
            // None of them has arguments.
            let lines = lines.map(|line| line.replace("  ", " ").trim_end().to_owned());
            lines.collect()
        };
        let expected = [
            "copy-revisions",
            "cherry-pick",
            "—",
            "compare-versions",
            "—",
            "revert-several",
            "squash",
            "drop-several",
        ];
        assert_eq!(read(2, false), expected);
        let grays = |count, has_merge| {
            let lines = read(count, has_merge).into_iter();
            let grays = lines.filter(|line| line.ends_with("(gray)"));
            grays.collect::<Vec<_>>()
        };
        assert_eq!(grays(3, false), ["compare-versions (gray)"]);
        assert_eq!(
            grays(2, true),
            [
                "cherry-pick (gray)",
                "revert-several (gray)",
                "squash (gray)",
                "drop-several (gray)"
            ]
        );
    }
}
