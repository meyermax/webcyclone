//! Which files of the reviews the person has viewed (G28, GT-183, docs/decisions/0200). The servers do not tell it to a
//! program, so the project remembers it: by the review and the path, with the mark of the change that was viewed.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::detail::ReviewFile;

/// So many reviews are remembered, the ones whose files were marked last.
const REMEMBERED: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Viewed(Vec<(u64, BTreeMap<String, String>)>);

impl Viewed {
    pub(crate) fn of(kept: &str) -> Self {
        let kept: Value = serde_json::from_str(kept).unwrap_or_default();
        let reviews = kept.as_array().into_iter().flatten();
        let reviews = reviews.filter_map(|review| {
            let files = review["files"].as_object()?.iter();
            let files =
                files.filter_map(|(path, mark)| Some((path.clone(), mark.as_str()?.to_owned())));
            Some((review["number"].as_u64()?, files.collect()))
        });
        Self(reviews.collect())
    }

    pub(crate) fn kept(&self) -> String {
        let reviews = self.0.iter();
        let reviews = reviews.map(|(number, files)| json!({"number": number, "files": files}));
        Value::Array(reviews.collect()).to_string()
    }

    /// Whether the file was viewed as it is now.
    pub(crate) fn has(&self, number: u64, file: &ReviewFile) -> bool {
        let review = self.0.iter().find(|(known, _)| *known == number);
        let mark = review.and_then(|(_, files)| files.get(&file.changed.path));
        mark == Some(&file.mark)
    }

    pub(crate) fn set(&mut self, number: u64, files: &[ReviewFile], is_viewed: bool) {
        let at = self.0.iter().position(|(known, _)| *known == number);
        let (_, mut marks) = at.map(|at| self.0.remove(at)).unwrap_or_default();
        for file in files {
            match is_viewed {
                true => marks.insert(file.changed.path.clone(), file.mark.clone()),
                false => marks.remove(&file.changed.path),
            };
        }
        if !marks.is_empty() {
            self.0.insert(0, (number, marks));
            self.0.truncate(REMEMBERED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{ChangeKind, ChangedFile};

    fn file(path: &str, mark: &str) -> ReviewFile {
        ReviewFile {
            changed: ChangedFile {
                kind: ChangeKind::Modified,
                path: path.into(),
                old_path: None,
            },
            mark: mark.into(),
        }
    }

    #[test]
    fn g28_gt183_a_viewed_file_is_not_viewed_after_it_changed() {
        let mut viewed = Viewed::default();
        let (one, two) = (file("a.ts", "1"), file("b.ts", "2"));
        viewed.set(12, &[one.clone(), two.clone()], true);
        assert!(viewed.has(12, &one) && viewed.has(12, &two));
        assert!(!viewed.has(13, &one), "another review");
        assert!(!viewed.has(12, &file("a.ts", "3")), "another change");
        viewed.set(12, std::slice::from_ref(&two), false);
        assert!(viewed.has(12, &one) && !viewed.has(12, &two));
        assert_eq!(Viewed::of(&viewed.kept()), viewed);
        viewed.set(12, &[one], false);
        assert_eq!(viewed, Viewed::default());
        assert_eq!(Viewed::of("{}"), Viewed::default());
    }

    #[test]
    fn g28_gt183_the_last_reviews_are_remembered() {
        let mut viewed = Viewed::default();
        let one = file("a.ts", "1");
        for number in 0..=REMEMBERED as u64 {
            viewed.set(number, std::slice::from_ref(&one), true);
        }
        assert!(!viewed.has(0, &one) && viewed.has(1, &one));
    }
}
