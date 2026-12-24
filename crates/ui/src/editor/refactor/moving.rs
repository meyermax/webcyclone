//! What changes in the project when a file or a directory is moved or gets another name (N17, NV-138, UI-61, UI-62,
//! docs/decisions/0187): the names of it in other files, the names of other files in it and, when the person asks for
//! them, the comments and the strings that speak of it.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use webcyclone_core::{
    ProjectPaths, SearchResults,
    api::{documents::Documents as _, errors::ApiError},
    documents::DocumentService,
};

use super::{
    candidates::{CODE, Candidates},
    mentions::mentions,
    paths::{Files, Move, Names, directory, last},
    plan::{Change, Group, Plan},
    specifiers::{reads_as, specifiers},
};
use crate::editor::structure::Structure;

/// What the refactorings work with.
#[derive(Clone)]
pub struct Services {
    pub search: SearchResults,
    pub documents: DocumentService,
    pub paths: Arc<ProjectPaths>,
}

impl Files for Services {
    fn is_file(&self, name: &str) -> bool {
        self.paths.resolve(name).is_ok_and(|file| file.is_file())
    }

    fn text(&self, name: &str) -> Option<String> {
        if let Some(open) = self.documents.text(name.to_owned()) {
            return Some(open.text);
        }
        std::fs::read_to_string(self.paths.resolve(name).ok()?).ok()
    }
}

/// What the person asks to be changed with the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// "Search for references".
    pub references: bool,
    /// "Search in comments and strings".
    pub mentions: bool,
}

impl Services {
    pub fn file_of(&self, name: &str) -> Result<PathBuf, ApiError> {
        self.paths.absolute(name)
    }

    pub(super) fn candidates(&self) -> Candidates<'_> {
        Candidates {
            search: &self.search,
            documents: &self.documents,
            paths: &self.paths,
        }
    }

    /// The changes of a move that is not made yet, by the names the files have before it.
    pub async fn moving(&self, change: &Move, wanted: Wanted) -> Result<Plan, ApiError> {
        let mut plan = Plan::default();
        let mut found = BTreeSet::new();
        if wanted.references {
            let aliases = Names::new(self, change).whole_aliases();
            let candidates = self.candidates();
            found = candidates
                .with(&named(change, &aliases), &CODE, None)
                .await?;
            if change.is_directory {
                let any = candidates.with(ANY_NAME, &CODE, Some(&change.from)).await?;
                found.extend(any);
            } else {
                found.insert(change.from.clone());
            }
        }
        if wanted.mentions {
            let name = regex::escape(last(&change.from));
            found.extend(self.candidates().with(&name, &[], None).await?);
        }
        for name in found {
            let Ok(text) = self.documents.read(name.clone()).await else {
                continue; // a file that is no text, or is gone since
            };
            let language = self.documents.language_of(name.clone());
            // Many files wait for their turn: another task of the core comes in between.
            futures_lite::future::yield_now().await;
            let changes = self.changes_of(&name, &language, &text, change, wanted);
            plan.add(name, text.into(), changes);
        }
        Ok(plan)
    }

    pub(super) fn changes_of(
        &self,
        name: &str,
        language: &str,
        text: &str,
        change: &Move,
        wanted: Wanted,
    ) -> Vec<Change> {
        let structure = Structure::of(reads_as(name, language), text);
        let mut changes = Vec::new();
        if wanted.references {
            let names = Names::new(self, change);
            for found in specifiers(name, &structure, text) {
                let new = names.after(name, &text[found.range.clone()], found.called);
                changes.extend(new.map(|new| Change::code(found.range, new)));
            }
        }
        if wanted.mentions {
            let mentions = mentions(&structure, text, change).into_iter();
            changes.extend(mentions.map(|(range, new)| Change {
                group: Group::Mentions,
                ..Change::code(range, new)
            }));
        }
        changes
    }
}

/// A line that may name another file at all.
pub(super) const ANY_NAME: &str = r#"["'`(]"#;

/// The regular expression of the lines that may name the file or the directory: its own name between a quote, a `/`
/// or a bracket and the end of the name; for an `index` its directory, and the paths that are only dots.
fn named(change: &Move, aliases: &[String]) -> String {
    let own = last(&change.from);
    let stem = match change.is_directory {
        true => own,
        false => {
            let own = own.trim_start_matches('_');
            let end = own.find('.').filter(|at| *at > 0).unwrap_or(own.len());
            &own[..end]
        }
    };
    let mut names = vec![format!(r"_?{}(\.[\w.-]+)?", regex::escape(stem))];
    let is_an_index = !change.is_directory && stem == "index";
    let above = last(directory(&change.from));
    if is_an_index && !above.is_empty() {
        names.push(regex::escape(above));
    }
    let mut expression = format!(r#"["'`(/]({})["'`)/?#\s]"#, names.join("|"));
    if is_an_index {
        expression.push_str(r#"|["'`]\.\.?(/\.\.)*/?["'`]"#);
    }
    for alias in aliases {
        expression.push('|');
        expression.push_str(&regex::escape(alias));
    }
    expression
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::*;

    #[test]
    fn n17_the_lines_that_may_name_a_file() {
        let is_found = |from: &str, is_directory: bool, line: &str| {
            let change = Move {
                from: from.into(),
                to: "x".into(),
                is_directory,
            };
            Regex::new(&named(&change, &["@app".into()]))
                .unwrap()
                .is_match(line)
        };
        for line in [
            "from './user'",
            "from \"../src/user.js\"",
            "import('@/user')",
            "url(user.png)",
            "@use 'user';",
            "from '@app'",
            "\"./user.ts?raw\"",
        ] {
            assert!(is_found("src/user.ts", false, line), "{line}");
        }
        for line in [
            "from './users'",
            "const user = 1;",
            "from './my-user'",
            "from '.'",
        ] {
            assert!(!is_found("src/user.ts", false, line), "{line}");
        }
        for line in [
            "from './lib'",
            "from '..'",
            "from '.'",
            "from './index.js'",
            "from '../../'",
        ] {
            assert!(is_found("src/lib/index.ts", false, line), "{line}");
        }
        for line in ["from './lib/a'", "from '@/lib'", "\"src/lib/*\""] {
            assert!(is_found("src/lib", true, line), "{line}");
        }
        assert!(!is_found("src/lib", true, "from './library'"));
    }
}
