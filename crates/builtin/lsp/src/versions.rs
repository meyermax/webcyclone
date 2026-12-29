//! Two versions of TypeScript in one project (L2, LG-008, docs/decisions/0217). A package of a repository may have a version of
//! its own; what builds its code answers about it too. So beside the first server there may be a second one, a client of
//! the same kind with a process and documents of its own. A project with one version has one server, and any TypeScript 7
//! answers for any other TypeScript 7.
//!
//! The first document says which version the first server is of; the first one that wants another starts the second. A third
//! version goes to the first server: a process for each of many versions costs more than it is worth.

use std::collections::HashMap;

use webcyclone_plugin_api::{documents::Document, errors::ApiError};

use crate::{
    Ids, Kind, Lsp, PROVIDER,
    locate::{Wanted, directories_above, join},
    status::Shown,
    tsserver,
};

/// Which TypeScript answers about a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Version {
    /// TypeScript 7, whichever it is.
    Seven,
    /// An older one, exactly: what it finds wrong differs from one to another.
    Old(String),
}

/// Which client a document belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    First,
    Second,
}

/// The versions of the open documents and of the two servers. Both clients see the same.
#[derive(Default)]
pub(crate) struct Versions {
    of: HashMap<String, Version>,
    first: Option<Version>,
    second: Option<Version>,
    answering: Answering,
}

/// The language servers of plugins that know TypeScript and JavaScript too, as the application says it ([`crate::ANSWERING`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answering {
    /// The one that the person gave the files to, by its name: neither of the two here answers then.
    pub(crate) instead: Option<String>,
    /// The project has such a server, whoever answers.
    pub(crate) beside: bool,
}

impl Versions {
    fn place_of(&self, version: Option<&Version>) -> Place {
        let is = |place: &Option<Version>| version.is_some() && place.as_ref() == version;
        match is(&self.second) && !is(&self.first) {
            true => Place::Second,
            false => Place::First,
        }
    }

    pub(crate) fn place(&self, path: &str) -> Place {
        self.place_of(self.of.get(path))
    }

    /// A document that is open wants a version. A server that no open document wants any more gives its place to it: which one
    /// did, its process is of another version.
    fn opened(&mut self, path: &str, version: Version) -> Option<Place> {
        self.of.remove(path);
        let is_wanted = |of: &HashMap<String, Version>, place: &Option<Version>| {
            place
                .as_ref()
                .is_some_and(|place| of.values().any(|other| other == place))
        };
        let is_there = [&self.first, &self.second].contains(&&Some(version.clone()));
        let mut given = None;
        if !is_there {
            if !is_wanted(&self.of, &self.first) {
                let before = self.first.replace(version.clone());
                given = before.map(|_| Place::First);
            } else if !is_wanted(&self.of, &self.second) {
                let before = self.second.replace(version.clone());
                given = before.map(|_| Place::Second);
            }
        }
        self.of.insert(path.to_owned(), version);
        given
    }

    fn closed(&mut self, path: &str) {
        self.of.remove(path);
    }

    /// The documents are placed anew. The servers keep their versions: a person sees each at its place in the status bar.
    fn clear(&mut self) {
        self.of.clear();
    }
}

impl Ids {
    /// The ids of the second server: it has the provider, the commands and the notifications of the first one, and tasks, a
    /// process and an item of the status bar of its own.
    pub(crate) fn of_the_second() -> Self {
        let own = |what: &str| format!("lsp.second-{what}");
        Self {
            status: own("status"),
            conversation: own("conversation"),
            server: own("server"),
            diagnostics: own("diagnostics"),
            own_checks: own("own-checks"),
            ..Self::of("lsp", PROVIDER)
        }
    }
}

impl Lsp {
    /// Whether a document goes to the server of this client.
    pub(crate) fn serves_document(&self, document: &Document) -> bool {
        self.serves(&document.language) && self.versions().place(&document.path) == self.place
    }

    pub(crate) fn is_second(&self) -> bool {
        self.place == Place::Second
    }

    pub(crate) fn answering(&self) -> Answering {
        self.versions().answering.clone()
    }

    /// Whether the server of a plugin has the files of TypeScript and JavaScript instead.
    pub(crate) fn is_given_away(&self) -> bool {
        self.versions().answering.instead.is_some()
    }

    /// The person gave the files to the language server of a plugin, or took them back. What nobody asks ends and gives its memory
    /// back; ESLint, Prettier and the check of the whole project stay ours.
    pub(crate) fn hear_who_answers(&self, now: Answering) -> Result<(), ApiError> {
        let instead = now.instead.clone();
        let before = std::mem::replace(&mut self.versions().answering, now);
        if before.instead.is_some() == instead.is_some() {
            return Ok(());
        }
        for server in self.servers() {
            // The conversation looks anew who answers.
            server.restart()?;
            // One that waits for its turn looks when that comes; its item does not wait.
            let is_between_starts = {
                let state = server.state();
                state.is_talking && state.process.is_none() && !state.holds_turn
            };
            if is_between_starts {
                server.show(match instead.is_some() {
                    true => Shown::Nothing,
                    false => Shown::Waiting,
                })?;
            }
        }
        Ok(())
    }

    /// The client whose server has an open document, or would answer about a file that is not open.
    pub(crate) async fn server_of(&self, path: &str) -> &Self {
        let Some(second) = &self.second else {
            return self;
        };
        let is_alone = self.versions().second.is_none();
        if is_alone {
            return self;
        }
        let known = self.versions().of.get(path).cloned();
        let version = match known {
            Some(version) => Some(version),
            None => self.version_for(path).await,
        };
        match self.versions().place_of(version.as_ref()) {
            Place::First => self,
            Place::Second => second,
        }
    }

    /// The client that a document is with since it was opened.
    pub(crate) fn server_with(&self, path: &str) -> &Self {
        match (&self.second, self.versions().place(path)) {
            (Some(second), Place::Second) => second,
            _ => self,
        }
    }

    /// Both clients of TypeScript, or the only one.
    pub(crate) fn servers(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.second.as_deref())
    }

    /// Which TypeScript answers about a file: the one of the nearest package above it. `None`: there is none, or the person
    /// chose one for the whole project, or the one of the project may not run.
    async fn version_for(&self, path: &str) -> Option<Version> {
        let is_chosen = self.wanted_version() != Wanted::Project;
        if is_chosen || !self.host.project.is_trusted() || path.starts_with('/') {
            return None;
        }
        for directory in directories_above(path) {
            let folder = join(directory, "node_modules/typescript");
            if let Some(version) = self.version_in(&folder).await {
                let is_old = tsserver::numbers(&version)[0] < 7;
                return Some(match is_old {
                    true => Version::Old(version),
                    false => Version::Seven,
                });
            }
        }
        None
    }

    /// A document was opened: its version decides which server gets it.
    pub(crate) async fn place_document(&self, path: &str) -> Result<(), ApiError> {
        if !matches!(self.kind, Kind::TypeScript) {
            return Ok(());
        }
        let Some(version) = self.version_for(path).await else {
            return Ok(());
        };
        let given = self.versions().opened(path, version);
        match (given, &self.second) {
            (Some(Place::First), _) => self.restart(),
            (Some(Place::Second), Some(second)) => second.restart(),
            _ => Ok(()),
        }
    }

    pub(crate) fn forget_the_place(&self, path: &str) {
        self.versions().closed(path);
    }

    /// The trust or the choice of the person changed: each open document goes to the server that it wants now.
    pub(crate) async fn place_everything(&self) -> Result<(), ApiError> {
        let Some(second) = &self.second else {
            return Ok(());
        };
        let active = self.host.documents.active().map(|active| active.path);
        let open = self.host.documents.open_documents().into_iter();
        let mut open: Vec<Document> = open.filter(|it| self.serves(&it.language)).collect();
        open.sort_by_key(|document| Some(&document.path) != active.as_ref());
        self.versions().clear();
        for document in &open {
            self.place_document(&document.path).await?;
        }
        for server in [self, second.as_ref()] {
            server.send_everything(&mut server.state());
            server.pull_diagnostics();
        }
        // It may be of another version now, or have nothing of its own: then it ends by itself.
        second.restart()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(version: &str) -> Version {
        Version::Old(version.to_owned())
    }

    /// LG-008: the first version has the first server, another one the second, a third one goes to the first; a server that
    /// nobody wants gives its place away.
    #[test]
    fn l2_lg008_the_places_of_the_versions() {
        let mut versions = Versions::default();
        assert_eq!(versions.opened("a.ts", old("5.9.3")), None);
        versions.opened("b.ts", Version::Seven);
        versions.opened("c.ts", old("6.0.3"));
        versions.opened("d.ts", Version::Seven);
        let places =
            ["a.ts", "b.ts", "c.ts", "d.ts", "unknown.ts"].map(|path| versions.place(path));
        let (first, second) = (Place::First, Place::Second);
        assert_eq!(places, [first, second, first, second, first]);

        versions.closed("b.ts");
        versions.opened("c.ts", old("6.0.3"));
        assert_eq!(
            versions.place("c.ts"),
            first,
            "`d.ts` wants the second still"
        );
        versions.closed("d.ts");
        assert_eq!(versions.opened("c.ts", old("6.0.3")), Some(second));
        assert_eq!(versions.place("c.ts"), second);
        versions.closed("a.ts");
        assert_eq!(versions.opened("e.ts", Version::Seven), Some(first));
        assert_eq!(versions.place("e.ts"), first);
        assert_eq!(versions.place("c.ts"), second, "it stays where it is");

        // Placed anew, whichever document comes first; until then the first server has all of them.
        versions.clear();
        assert_eq!(versions.place("c.ts"), first);
        assert_eq!(versions.opened("c.ts", old("6.0.3")), None);
        assert_eq!(versions.opened("e.ts", Version::Seven), None);
        assert_eq!(
            (versions.place("c.ts"), versions.place("e.ts")),
            (second, first)
        );

        // The package has another version now: what its document wanted before keeps no place.
        let mut versions = Versions::default();
        versions.opened("a.ts", old("5.9.3"));
        assert_eq!(versions.opened("a.ts", old("6.0.3")), Some(first));
        assert_eq!(versions.place("a.ts"), first);
    }
}
