//! The files with errors (U37, docs/decisions/0189): the window Project and the tabs draw a wavy line under their names,
//! and the tree under the names of the directories above them, so that it is seen where something is broken without the
//! window Problems. They are the errors the store of the core has, the ones of the window Problems.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rune::{El, TextDecoration};
use webcyclone_core::{
    Published,
    api::{diagnostics::Severity, themes::ColorRole},
};
use webcyclone_view_api::Look;

/// The files with errors, and how many of them are below each directory; the root of the project is the empty path.
#[derive(Debug, Default)]
pub(crate) struct Errors {
    files: BTreeSet<String>,
    below: HashMap<String, usize>,
}

impl Errors {
    /// Everything the providers said before the window listened.
    pub(super) fn of(files: &BTreeMap<String, Vec<Published>>) -> Self {
        let mut errors = Self::default();
        for (path, published) in files {
            errors.said(path, published);
        }
        errors
    }

    /// What the providers say about a file now. Whether it got errors or lost them.
    pub(super) fn said(&mut self, path: &str, published: &[Published]) -> bool {
        let mut problems = published.iter().flat_map(|it| it.diagnostics.iter());
        let is_broken = problems.any(|problem| problem.severity == Severity::Error);
        let has_changed = match is_broken {
            true => self.files.insert(path.to_owned()),
            false => self.files.remove(path),
        };
        if !has_changed {
            return false;
        }
        for directory in above(path) {
            match is_broken {
                true => *self.below.entry(directory.to_owned()).or_default() += 1,
                false => {
                    if let Some(count) = self.below.get_mut(directory) {
                        *count -= 1;
                        if *count == 0 {
                            self.below.remove(directory);
                        }
                    }
                }
            }
        }
        true
    }

    /// Whether the file has errors, or a file below the directory.
    pub(crate) fn are_in(&self, path: &str) -> bool {
        self.files.contains(path) || self.below.contains_key(path)
    }
}

/// The directories a file of the project is in, up to the root. One of another place has none here.
fn above(path: &str) -> impl Iterator<Item = &str> {
    let is_of_the_project = !std::path::Path::new(path).is_absolute();
    let first = is_of_the_project.then(|| parent(path)).flatten();
    std::iter::successors(first, |directory| parent(directory))
}

fn parent(path: &str) -> Option<&str> {
    match path.rsplit_once('/') {
        Some((directory, _)) => Some(directory),
        None => (!path.is_empty()).then_some(""),
    }
}

/// The name of a file or of a directory with errors: a wavy line under it, as under an error in the text.
pub(crate) fn marked(name: El, length: usize, look: &Look) -> El {
    let line = TextDecoration::underline(0..length).wavy();
    name.text_decoration(line.color(look.color(ColorRole::Error)))
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        diagnostics::Diagnostic,
        text::{Position, Range},
    };

    use super::*;

    fn published(severities: &[Severity]) -> [Published; 1] {
        let problem = |severity: &Severity| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            severity: *severity,
            message: "wrong".into(),
            code: None,
            source: None,
            tags: Vec::new(),
            related: Vec::new(),
        };
        [Published {
            provider: "p".into(),
            version: None,
            diagnostics: severities.iter().map(problem).collect(),
        }]
    }

    /// U37: a directory is marked as long as a file below it has an error; a warning marks nothing.
    #[test]
    fn u37_the_directories_above_a_file_with_errors_are_marked() {
        let broken = published(&[Severity::Warning, Severity::Error]);
        let mut errors = Errors::default();
        assert!(errors.said("src/a/one.ts", &broken));
        assert!(!errors.said("src/a/one.ts", &broken), "as it was");
        assert!(errors.said("src/two.ts", &broken));
        assert!(!errors.said("lib/b.ts", &published(&[Severity::Warning])));
        for path in ["src/a/one.ts", "src/a", "src", "", "src/two.ts"] {
            assert!(errors.are_in(path), "{path:?}");
        }
        for path in ["src/b", "lib", "lib/b.ts", "a", "src/a/one"] {
            assert!(!errors.are_in(path), "{path:?}");
        }
        assert!(errors.said("src/a/one.ts", &published(&[])));
        assert!(!errors.are_in("src/a") && errors.are_in("src") && errors.are_in(""));
        assert!(errors.said("src/two.ts", &[]));
        assert!(!errors.are_in("src") && !errors.are_in(""));
        assert!(errors.below.is_empty());
    }

    /// U37: a file of another place has no directory in the tree.
    #[test]
    fn u37_a_file_of_another_place_marks_no_directory() {
        let path = if cfg!(windows) {
            "C:/x/a.ts"
        } else {
            "/x/a.ts"
        };
        let mut errors = Errors::default();
        assert!(errors.said(path, &published(&[Severity::Error])));
        assert!(errors.are_in(path) && !errors.are_in("") && errors.below.is_empty());
    }
}
