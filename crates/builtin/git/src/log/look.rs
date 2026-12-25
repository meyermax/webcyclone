//! How the log looks (G45, docs/decisions/0197): its columns, what is highlighted in it, what is beside the commits, and
//! which commits of the branches there are. Each of these is a command, and the store of the plugin keeps the ones that
//! are not as they were at first.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{commands::Command, manifest::Contribution};

use super::commands::IN_THE_LOG;

/// Something of the log that is there or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Author,
    Date,
    Hash,
    /// The branches and the tags before the subject, not after it.
    ReferencesOnTheLeft,
    /// The subjects of the commits of the person are bold.
    MyCommits,
    /// The commits that the current branch has stand on a faint ground.
    CurrentBranch,
    /// The panel of the selected commit.
    Details,
    /// The difference of the selected file, in the window.
    DiffPreview,
    /// The files of a commit under their folders, else as a list with their paths.
    Directories,
    /// Only the first parents of merges are followed.
    FirstParent,
    /// Merges are left out.
    NoMerges,
}

impl Part {
    pub const ALL: [Self; 11] = [
        Self::Author,
        Self::Date,
        Self::Hash,
        Self::ReferencesOnTheLeft,
        Self::MyCommits,
        Self::CurrentBranch,
        Self::Details,
        Self::DiffPreview,
        Self::Directories,
        Self::FirstParent,
        Self::NoMerges,
    ];

    /// The groups of the menu, with a line between them.
    pub const GROUPS: [&'static [Self]; 4] = [
        &[
            Self::Author,
            Self::Date,
            Self::Hash,
            Self::ReferencesOnTheLeft,
        ],
        &[Self::MyCommits, Self::CurrentBranch],
        &[Self::FirstParent, Self::NoMerges],
        &[Self::Details, Self::DiffPreview, Self::Directories],
    ];

    pub const fn command(self) -> &'static str {
        match self {
            Self::Author => "git.log-show-author",
            Self::Date => "git.log-show-date",
            Self::Hash => "git.log-show-hash",
            Self::ReferencesOnTheLeft => "git.log-references-left",
            Self::MyCommits => "git.log-highlight-mine",
            Self::CurrentBranch => "git.log-highlight-current",
            Self::Details => "git.log-show-details",
            Self::DiffPreview => "git.log-show-diff-preview",
            Self::Directories => "git.log-group-directories",
            Self::FirstParent => "git.log-first-parent",
            Self::NoMerges => "git.log-no-merges",
        }
    }

    pub fn of(command: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.command() == command)
    }

    /// The title of the command, and its line in the menu.
    fn title(self) -> &'static str {
        match self {
            Self::Author => "commands.log-show-author",
            Self::Date => "commands.log-show-date",
            Self::Hash => "commands.log-show-hash",
            Self::ReferencesOnTheLeft => "commands.log-references-left",
            Self::MyCommits => "commands.log-highlight-mine",
            Self::CurrentBranch => "commands.log-highlight-current",
            Self::Details => "commands.log-show-details",
            Self::DiffPreview => "commands.log-show-diff-preview",
            Self::Directories => "commands.log-group-directories",
            Self::FirstParent => "commands.log-first-parent",
            Self::NoMerges => "commands.log-no-merges",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Author => "log.look.author",
            Self::Date => "log.look.date",
            Self::Hash => "log.look.hash",
            Self::ReferencesOnTheLeft => "log.look.references-left",
            Self::MyCommits => "log.look.mine",
            Self::CurrentBranch => "log.look.current",
            Self::Details => "log.look.details",
            Self::DiffPreview => "log.look.diff-preview",
            Self::Directories => "log.look.directories",
            Self::FirstParent => "log.look.first-parent",
            Self::NoMerges => "log.look.no-merges",
        }
    }

    /// Whether it is there before the person chose.
    fn is_there_at_first(self) -> bool {
        matches!(
            self,
            Self::Author | Self::Date | Self::Details | Self::Directories
        )
    }
}

/// What the person chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The parts that are not as they were at first.
    changed: BTreeSet<Part>,
}

impl Look {
    pub fn has(&self, part: Part) -> bool {
        part.is_there_at_first() != self.changed.contains(&part)
    }

    pub fn toggle(&mut self, part: Part) {
        if !self.changed.remove(&part) {
            self.changed.insert(part);
        }
    }

    /// What the store keeps: the commands of the parts that were changed; `None` when none was.
    pub fn kept(&self) -> Option<String> {
        let changed: Vec<&str> = self.changed.iter().map(|part| part.command()).collect();
        (!changed.is_empty()).then(|| changed.join(" "))
    }

    /// The look of what was kept; a part that is not known any more is left out.
    pub fn of(kept: Option<&str>) -> Self {
        let words = kept.unwrap_or_default().split(' ');
        Self {
            changed: words.filter_map(Part::of).collect(),
        }
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let commands = Part::ALL.into_iter().map(|part| {
        let command = Command {
            id: part.command().into(),
            title_key: part.title().into(),
            condition: Some(IN_THE_LOG.into()),
            parameters: Vec::new(),
        };
        command.into()
    });
    commands.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G45, GT-80: what was changed is kept and comes back; the parts that are as at first are not named, so that another
    /// version may begin with others.
    #[test]
    fn g45_gt80_the_look_that_is_kept() {
        let mut look = Look::default();
        assert!(look.has(Part::Author) && !look.has(Part::Hash));
        assert_eq!(look.kept(), None);
        look.toggle(Part::Author);
        look.toggle(Part::Hash);
        look.toggle(Part::NoMerges);
        look.toggle(Part::NoMerges);
        let kept = look.kept();
        assert_eq!(
            kept.as_deref(),
            Some("git.log-show-author git.log-show-hash")
        );
        let again = Look::of(kept.as_deref());
        assert_eq!(again, look);
        assert!(!again.has(Part::Author) && again.has(Part::Hash));
        assert_eq!(Look::of(Some("git.gone")), Look::default());
        let in_groups: usize = Part::GROUPS.iter().map(|group| group.len()).sum();
        assert_eq!(in_groups, Part::ALL.len());
        for part in Part::ALL {
            assert_eq!(Part::of(part.command()), Some(part));
        }
    }
}
