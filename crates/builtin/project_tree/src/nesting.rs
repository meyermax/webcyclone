//! File Nesting (U31, docs/decisions/0189): a file that is made from another one, or is its test, stands under that one
//! in the tree. Which ones they are the rules say: a person changes them in the settings.

use std::collections::{BTreeMap, HashMap, HashSet};

use webcyclone_plugin_api::project::{DirectoryEntry, EntryKind};

/// Whether the files are nested, and the rules.
pub(crate) const NESTING: &str = "project-tree.file-nesting";
pub(crate) const RULES: &str = "project-tree.nesting-rules";

/// The rules until a person changes them, a line for the end of the name of a file: the ends of the ones under it.
pub(crate) const DEFAULT_RULES: [&str; 14] = [
    ".ts: .js .js.map .d.ts .d.ts.map .spec.ts .test.ts",
    ".tsx: .js .js.map .jsx .jsx.map .d.ts .d.ts.map .spec.tsx .test.tsx .spec.ts .test.ts",
    ".mts: .mjs .mjs.map .d.mts .d.mts.map .spec.mts .test.mts",
    ".cts: .cjs .cjs.map .d.cts .d.cts.map .spec.cts .test.cts",
    ".js: .js.map .min.js .min.js.map .d.ts .spec.js .test.js",
    ".jsx: .js .js.map .jsx.map .spec.jsx .test.jsx .spec.js .test.js",
    ".mjs: .mjs.map .d.mts .spec.mjs .test.mjs",
    ".cjs: .cjs.map .d.cts .spec.cjs .test.cjs",
    ".vue: .spec.ts .test.ts .spec.js .test.js",
    ".svelte: .spec.ts .test.ts .spec.js .test.js",
    ".scss: .css .css.map .min.css .min.css.map",
    ".sass: .css .css.map .min.css .min.css.map",
    ".less: .css .css.map .min.css .min.css.map",
    ".css: .css.map .min.css .min.css.map",
];

/// How many files may stand one under the other before the top one is found: the rules of a person may go in a circle.
const MOST_ABOVE: usize = 8;

/// The files under a file, by its name.
pub(crate) type Nested = BTreeMap<String, Vec<DirectoryEntry>>;

/// One end of a name under another one.
#[derive(Debug, PartialEq, Eq)]
struct Rule {
    above: String,
    below: String,
}

/// The rules in their order: the first one that finds a file above counts.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Rules(Vec<Rule>);

impl Rules {
    /// The lines of the setting; one that says nothing is left out.
    pub(crate) fn read(lines: &[String]) -> Self {
        let lines = lines.iter().filter_map(|line| line.split_once(':'));
        let rules = lines.flat_map(|(above, below)| {
            let below = below.split(|c: char| c.is_whitespace() || c == ',');
            let below = below.filter(|below| !below.is_empty());
            below.map(|below| Rule {
                above: above.trim().to_owned(),
                below: below.to_owned(),
            })
        });
        Self(rules.filter(|rule| !rule.above.is_empty()).collect())
    }

    /// The name of the file that a file stands under, if the directory has it.
    fn above(&self, name: &str, names: &HashSet<&str>) -> Option<String> {
        self.0.iter().find_map(|rule| {
            let base = name.strip_suffix(rule.below.as_str())?;
            let above = format!("{base}{}", rule.above);
            (above != name && names.contains(above.as_str())).then_some(above)
        })
    }

    /// Takes the files that stand under others out of a directory. There is one level of them: what is under a file that
    /// is itself under another one stands under that one too. Only files are above and below: a directory has no name of one.
    pub(crate) fn nest(&self, entries: &mut Vec<DirectoryEntry>) -> Nested {
        let files = entries.iter().filter(|entry| entry.kind == EntryKind::File);
        let names: HashSet<&str> = files.map(|entry| entry.name.as_str()).collect();
        let above = names.iter().filter_map(|name| {
            let above = self.above(name, &names)?;
            Some(((*name).to_owned(), above))
        });
        let above: HashMap<String, String> = above.collect();
        let top = |name: &str| {
            let mut at = above.get(name)?;
            for _ in 0..MOST_ABOVE {
                match above.get(at) {
                    Some(next) => at = next,
                    None => return Some(at.clone()),
                }
            }
            None
        };
        let mut nested = Nested::new();
        let tops: Vec<Option<String>> = entries.iter().map(|entry| top(&entry.name)).collect();
        for (entry, top) in std::mem::take(entries).into_iter().zip(tops) {
            match top {
                Some(top) => nested.entry(top).or_default().push(entry),
                None => entries.push(entry),
            }
        }
        nested
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of a directory, and what is under its files.
    fn nested(lines: &[&str], names: &[&str]) -> (Vec<String>, Vec<String>) {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        let entries = names.iter().map(|name| DirectoryEntry {
            name: name.trim_end_matches('/').to_owned(),
            kind: match name.ends_with('/') {
                true => EntryKind::Directory,
                false => EntryKind::File,
            },
            symbolic_link: false,
        });
        let mut entries: Vec<_> = entries.collect();
        let nested = Rules::read(&lines).nest(&mut entries);
        let names = |entries: &[DirectoryEntry]| -> Vec<String> {
            entries.iter().map(|entry| entry.name.clone()).collect()
        };
        let under = nested
            .iter()
            .map(|(name, below)| format!("{name}: {}", names(below).join(" ")));
        (names(&entries), under.collect())
    }

    /// U31: what is made from a file and its tests stand under it; a file without its source stays where it is.
    #[test]
    fn u31_the_files_of_a_source_stand_under_it() {
        let (left, under) = nested(
            &DEFAULT_RULES,
            &[
                "a.ts",
                "a.js",
                "a.js.map",
                "a.d.ts",
                "a.spec.ts",
                "a.spec.js",
                "b.js",
                "b.min.js",
                "b.min.js.map",
                "c.spec.ts",
                "style.scss",
                "style.css",
                "style.css.map",
                "ab.ts",
            ],
        );
        assert_eq!(left, ["a.ts", "b.js", "c.spec.ts", "style.scss", "ab.ts"]);
        assert_eq!(
            under,
            [
                "a.ts: a.js a.js.map a.d.ts a.spec.ts a.spec.js",
                "b.js: b.min.js b.min.js.map",
                "style.scss: style.css style.css.map",
            ]
        );
    }

    /// U31: a directory is not above a file and does not go under one.
    #[test]
    fn u31_directories_are_not_nested() {
        let names = ["a.ts/", "a.js", "b.ts", "b.js/"];
        let (left, under) = nested(&DEFAULT_RULES, &names);
        assert_eq!(left, ["a.ts", "a.js", "b.ts", "b.js"]);
        assert_eq!(under, [""; 0]);
    }

    /// U31: the rules of a person: whole names, commas, lines that say nothing, and rules in a circle, which nest nothing.
    #[test]
    fn u31_the_rules_of_a_person() {
        let lines = [
            "package.json: package-lock.json, .npmrc",
            "nothing",
            ": .a",
            ".b:",
            ".x: .y",
            ".y: .x",
        ];
        let names = [".npmrc", "package-lock.json", "package.json", "a.x", "a.y"];
        let (left, under) = nested(&lines, &names);
        assert_eq!(left, ["package.json", "a.x", "a.y"]);
        assert_eq!(under, ["package.json: .npmrc package-lock.json"]);
    }
}
