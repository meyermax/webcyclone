//! Which files are left out of the list: the rules of `.gitignore`, also of the nested ones, and of
//! `.git/info/exclude`. The texts come from the service `documents`; the plugin never reads the disk itself
//! (AR-3), so of the crate `ignore` only the matcher of lines is used.
//!
//! Masks of Find in Files are written the same way: `*.ts`, `!*.test.ts`.

use std::{path::Path, sync::Arc};

use ignore::{
    Match,
    gitignore::{Gitignore, GitignoreBuilder},
};

/// What git keeps for itself, whatever the rules say.
pub(crate) const GIT: &str = ".git";
/// The rules of a directory.
pub(crate) const GITIGNORE: &str = ".gitignore";
/// The rules of the repository that are not in it.
pub(crate) const EXCLUDE: &str = ".git/info/exclude";

/// The rules of one file, for the paths below its directory.
#[derive(Debug)]
pub(crate) struct Rules(Gitignore);

impl Rules {
    /// The lines that are not rules are left out, as git does.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        // The paths are relative to the directory of the file, see `Chain::is_ignored`.
        let mut builder = GitignoreBuilder::new("");
        for line in text.lines() {
            let _ = builder.add_line(None, line);
        }
        let rules = builder.build().ok()?;
        (!rules.is_empty()).then_some(Self(rules))
    }

    /// What the person leaves out (U36): a rule on each line.
    pub(crate) fn excluded(lines: &[String]) -> Option<Self> {
        Self::parse(&lines.join("\n"))
    }

    /// Whether the rules leave a path out, whatever other rules say.
    pub(crate) fn leaves_out(&self, path: &str, is_directory: bool) -> bool {
        matches!(self.matched(path, is_directory), Match::Ignore(()))
    }

    fn matched(&self, path: &str, is_directory: bool) -> Match<()> {
        match self.0.matched(Path::new(path), is_directory) {
            Match::None => Match::None,
            Match::Ignore(_) => Match::Ignore(()),
            Match::Whitelist(_) => Match::Whitelist(()),
        }
    }
}

/// The rules that hold in a directory: its own and the ones of the directories above it.
#[derive(Debug, Default)]
pub(crate) struct Chain {
    /// The deepest first: a rule below overrides a rule above.
    levels: Vec<(Box<str>, Arc<Rules>)>,
}

impl Chain {
    /// The rules of the directory `directory`, after the ones of `self`.
    pub(crate) fn with(&self, directory: &str, rules: Arc<Rules>) -> Self {
        let mut levels = Vec::with_capacity(self.levels.len() + 1);
        levels.push((directory.into(), rules));
        levels.extend(self.levels.iter().cloned());
        Self { levels }
    }

    /// Whether a file or a directory of the project is left out. Its directory is not.
    pub(crate) fn is_ignored(&self, path: &str, is_directory: bool) -> bool {
        for (directory, rules) in &self.levels {
            let relative = match &**directory {
                "" => path,
                directory => match path
                    .strip_prefix(directory)
                    .and_then(|rest| rest.strip_prefix('/'))
                {
                    Some(relative) => relative,
                    None => continue,
                },
            };
            match rules.matched(relative, is_directory) {
                Match::None => continue,
                Match::Ignore(()) => return true,
                Match::Whitelist(()) => return false,
            }
        }
        false
    }
}

/// Masks of file names of Find in Files (`search-options.files`). A mask with a `/` is a path from the root.
#[derive(Debug)]
pub(crate) struct Masks {
    wanted: Option<Gitignore>,
    unwanted: Option<Gitignore>,
}

impl Masks {
    pub(crate) fn new(masks: &[String]) -> Self {
        let mut wanted = Vec::new();
        let mut unwanted = Vec::new();
        for mask in masks {
            let mask = mask.trim();
            match mask.strip_prefix('!') {
                Some(mask) => unwanted.push(mask.trim()),
                None => wanted.push(mask),
            }
        }
        Self {
            wanted: matcher(&wanted),
            unwanted: matcher(&unwanted),
        }
    }

    /// A mask of a directory (`fixtures/`) holds for the files in it.
    pub(crate) fn admit(&self, path: &str) -> bool {
        let path = Path::new(path);
        let matches =
            |masks: &Gitignore| masks.matched_path_or_any_parents(path, false).is_ignore();
        self.wanted.as_ref().is_none_or(matches) && !self.unwanted.as_ref().is_some_and(matches)
    }
}

/// `None` when there are no masks. Names are compared in any case, as the file system of macOS does.
fn matcher(masks: &[&str]) -> Option<Gitignore> {
    let mut builder = GitignoreBuilder::new("");
    builder.case_insensitive(true).ok()?;
    let mut any = false;
    for mask in masks.iter().filter(|mask| !mask.is_empty()) {
        // A mask is not a comment, and `!` has been taken off.
        let line = match mask.starts_with('#') {
            true => format!("\\{mask}"),
            false => (*mask).to_owned(),
        };
        any |= builder.add_line(None, &line).is_ok();
    }
    builder.build().ok().filter(|_| any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(files: &[(&str, &str)]) -> Chain {
        let mut chain = Chain::default();
        for (directory, text) in files {
            let rules = Rules::parse(text).expect("rules");
            chain = chain.with(directory, Arc::new(rules));
        }
        chain
    }

    #[test]
    fn nav6_the_rules_of_a_gitignore_leave_files_out() {
        let chain = chain(&[(
            "",
            "# a comment\nnode_modules/\n*.log\n/dist\n!keep.log\nbuild\n\\#hash\n",
        )]);
        for (path, is_directory, ignored) in [
            ("node_modules", true, true),
            ("node_modules", false, false),
            ("src/node_modules", true, true),
            ("error.log", false, true),
            ("src/deep/error.log", false, true),
            ("keep.log", false, false),
            ("dist", true, true),
            ("src/dist", true, false),
            ("build", false, true),
            ("src/build", true, true),
            ("#hash", false, true),
            ("main.ts", false, false),
            ("главная.ts", false, false),
        ] {
            assert_eq!(
                chain.is_ignored(path, is_directory),
                ignored,
                "{path} {is_directory}"
            );
        }
    }

    /// A rule of a deeper `.gitignore` is stronger, and holds only below its directory.
    #[test]
    fn nav6_nested_rules_hold_below_their_directory() {
        let chain = chain(&[
            ("", "*.gen.ts\n"),
            ("packages/app", "!*.gen.ts\n/local\nтайное/\n"),
        ]);
        for (path, is_directory, ignored) in [
            ("a.gen.ts", false, true),
            ("packages/a.gen.ts", false, true),
            ("packages/app/a.gen.ts", false, false),
            ("packages/app/src/a.gen.ts", false, false),
            ("packages/app/local", true, true),
            ("packages/app/src/local", true, false),
            ("local", true, false),
            ("packages/app/тайное", true, true),
            ("packages/application/a.gen.ts", false, true),
        ] {
            assert_eq!(
                chain.is_ignored(path, is_directory),
                ignored,
                "{path} {is_directory}"
            );
        }
    }

    /// U36: the lines of the person are rules from the root of the project.
    #[test]
    fn u36_the_person_leaves_out_directories_and_masks() {
        let lines = ["/dist/", "*.min.js", "# a note", "!keep.min.js"].map(str::to_owned);
        let rules = Rules::excluded(&lines).expect("rules");
        for (path, is_directory, is_out) in [
            ("dist", true, true),
            ("dist", false, false),
            ("src/dist", true, false),
            ("src/a.min.js", false, true),
            ("src/keep.min.js", false, false),
            ("src/a.js", false, false),
        ] {
            assert_eq!(rules.leaves_out(path, is_directory), is_out, "{path}");
        }
        assert!(Rules::excluded(&[]).is_none());
    }

    #[test]
    fn nav6_a_file_without_rules_has_none() {
        assert!(Rules::parse("").is_none());
        assert!(Rules::parse("# only a comment\n\n   \n").is_none());
        // A line that is not a glob is left out, the others hold.
        let rules = Rules::parse("[\n*.tmp\n").expect("one rule");
        let chain = Chain::default().with("", Arc::new(rules));
        assert!(chain.is_ignored("a.tmp", false));
        assert!(!Chain::default().is_ignored("anything", true));
    }

    #[test]
    fn nav7_masks_admit_names_and_leave_out_the_ones_with_an_exclamation_mark() {
        let masks =
            |list: &[&str]| Masks::new(&list.iter().map(|&mask| mask.into()).collect::<Vec<_>>());
        let all = masks(&[]);
        assert!(all.admit("src/main.ts") && all.admit("README"));

        let scripts = masks(&["*.ts", " *.TSX ", "!*.test.ts", ""]);
        for (path, admitted) in [
            ("main.ts", true),
            ("src/deep/main.ts", true),
            ("App.tsx", true),
            ("src/main.test.ts", false),
            ("main.js", false),
            ("главная.TS", true),
        ] {
            assert_eq!(scripts.admit(path), admitted, "{path}");
        }

        let without_tests = masks(&["!*.test.ts", "!fixtures/"]);
        assert!(without_tests.admit("main.ts"));
        assert!(!without_tests.admit("a.test.ts"));
        assert!(!without_tests.admit("fixtures/data.ts"));
        assert!(without_tests.admit("src/fixtures.ts"));

        let in_source = masks(&["src/*.ts"]);
        assert!(in_source.admit("src/main.ts"));
        assert!(!in_source.admit("lib/src/main.ts"));
        assert!(!in_source.admit("main.ts"));

        let odd = masks(&["#notes.md", "!"]);
        assert!(odd.admit("#notes.md"));
        assert!(!odd.admit("notes.md"));
    }
}
