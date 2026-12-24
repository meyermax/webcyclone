//! The files that are not the person's own (E22, NV-15, docs/decisions/0177): the ones outside of the project and the
//! ones of the packages in `node_modules`. Go to Declaration often leads there, and a key pressed by accident would
//! change a library, so the first edit of such a file asks, as in WebStorm. The answer holds until the window closes.

use std::{collections::BTreeSet, path::Path};

/// The directory of the packages of npm.
const PACKAGES: &str = "node_modules";

/// Whether a document is not the person's own, by its name: relative to the root of the project, or absolute outside of
/// it.
pub fn is_foreign(name: &str) -> bool {
    Path::new(name).is_absolute() || name.split('/').any(|part| part == PACKAGES)
}

/// The directory of a document, as the documents name it; empty for the root of the project.
pub fn directory_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// What the person allows to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allow {
    /// This file.
    File,
    /// The files of its directory, and what is below it.
    Directory,
    /// Every file that is not the person's own.
    Any,
}

/// What the person allowed so far.
#[derive(Debug, Default)]
pub struct Allowed {
    files: BTreeSet<String>,
    directories: BTreeSet<String>,
    any: bool,
}

impl Allowed {
    /// Whether the document may be changed without a question.
    pub fn may_edit(&self, name: &str) -> bool {
        !is_foreign(name) || self.any || self.files.contains(name) || {
            let mut above = directory_of(name);
            loop {
                if self.directories.contains(above) {
                    break true;
                }
                match above.rsplit_once('/') {
                    Some((directory, _)) => above = directory,
                    None => break false,
                }
            }
        }
    }

    /// The answer about a document.
    pub fn allow(&mut self, name: &str, what: Allow) {
        match what {
            Allow::File => {
                self.files.insert(name.to_owned());
            }
            Allow::Directory => {
                self.directories.insert(directory_of(name).to_owned());
            }
            Allow::Any => self.any = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e22_a_file_of_a_package_or_outside_of_the_project_is_foreign() {
        assert!(is_foreign("node_modules/typescript/lib/lib.d.ts"));
        assert!(is_foreign("packages/a/node_modules/b/index.js"));
        assert!(is_foreign("/usr/lib/node/fs.d.ts"));
        assert!(!is_foreign("src/main.ts"));
        assert!(!is_foreign("src/node_modules.ts"));
        assert!(!is_foreign("my_node_modules/a.ts"));
    }

    #[test]
    fn e22_the_answer_is_about_a_file_a_directory_or_all() {
        const FILE: &str = "node_modules/a/lib/index.d.ts";
        const BESIDE: &str = "node_modules/a/lib/other.d.ts";
        const BELOW: &str = "node_modules/a/lib/deep/x.d.ts";
        const ABOVE: &str = "node_modules/a/index.js";
        const LIKE: &str = "node_modules/a/library/x.js";
        const OUTSIDE: &str = "/lib/a.ts";
        let allowed = |what: Option<Allow>| {
            let mut allowed = Allowed::default();
            if let Some(what) = what {
                allowed.allow(FILE, what);
            }
            assert!(allowed.may_edit("src/main.ts"), "the person's own");
            [FILE, BESIDE, BELOW, ABOVE, LIKE, OUTSIDE].map(|name| allowed.may_edit(name))
        };
        assert_eq!(allowed(None), [false; 6]);
        assert_eq!(
            allowed(Some(Allow::File)),
            [true, false, false, false, false, false]
        );
        assert_eq!(
            allowed(Some(Allow::Directory)),
            [true, true, true, false, false, false]
        );
        assert_eq!(allowed(Some(Allow::Any)), [true; 6]);
    }

    #[test]
    fn e22_a_directory_outside_of_the_project_is_allowed_with_what_is_below() {
        let mut allowed = Allowed::default();
        allowed.allow("/lib/a.ts", Allow::Directory);
        assert!(allowed.may_edit("/lib/deep/b.ts"));
        assert!(!allowed.may_edit("/library/b.ts"));
        assert_eq!(directory_of("a.ts"), "");
    }
}
