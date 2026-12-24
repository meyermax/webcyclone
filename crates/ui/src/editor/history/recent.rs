//! The files the user was in, the last one first (NAV-7): what Recent Files shows. Closed files stay in it,
//! with the place of the caret, so that they open where the user left them.
//!
//! The list is plain data: the set of projects keeps [`Recent::files`] between two runs and gives it back to
//! [`Recent::restore`] (`super::kept`).

use webcyclone_core::api::text::{Position, TextEdit};

use super::places::moved;

/// How many files the list keeps.
pub const RECENT_LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    /// As the documents name it.
    pub path: String,
    /// Where the caret was the last time.
    pub caret: Position,
    /// The person changed it (NV-88).
    pub is_edited: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent(Vec<RecentFile>);

impl Recent {
    /// The last one first.
    pub fn files(&self) -> &[RecentFile] {
        &self.0
    }

    /// A list of another run; what is over the limit is left out.
    pub fn restore(files: Vec<RecentFile>) -> Self {
        let mut files = files;
        files.truncate(RECENT_LIMIT);
        Self(files)
    }

    /// The user is in this file, with the caret here.
    pub fn visited(&mut self, path: &str, caret: Position) {
        match self.0.iter().position(|file| file.path == path) {
            Some(0) => {}
            Some(index) => {
                let file = self.0.remove(index);
                self.0.insert(0, file);
            }
            None => {
                let path = path.to_owned();
                let file = RecentFile {
                    path,
                    caret,
                    is_edited: false,
                };
                self.0.insert(0, file);
                self.0.truncate(RECENT_LIMIT);
            }
        }
        self.0[0].caret = caret;
    }

    /// The person changed the file.
    pub fn changed(&mut self, path: &str) {
        for file in self.0.iter_mut().filter(|file| file.path == path) {
            file.is_edited = true;
        }
    }

    /// The edits of a document move the caret that is kept for it.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        for file in self.0.iter_mut().filter(|file| file.path == path) {
            for edit in edits {
                file.caret = moved(file.caret, edit);
            }
        }
    }

    pub fn renamed(&mut self, old: &str, new: &str) {
        self.0.retain(|file| file.path != new);
        for file in self.0.iter_mut().filter(|file| file.path == old) {
            new.clone_into(&mut file.path);
        }
    }

    /// The file is gone from the disk.
    pub fn forget(&mut self, path: &str) {
        self.0.retain(|file| file.path != path);
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Range;

    use super::*;

    fn paths(recent: &Recent) -> Vec<&str> {
        recent
            .files()
            .iter()
            .map(|file| file.path.as_str())
            .collect()
    }

    #[test]
    fn rs1_nav7_the_file_the_user_was_in_last_comes_first() {
        let mut recent = Recent::default();
        for path in ["a.ts", "b.ts", "c.ts", "a.ts"] {
            recent.visited(path, Position::new(0, 0));
        }
        assert_eq!(paths(&recent), ["a.ts", "c.ts", "b.ts"]);
        recent.visited("a.ts", Position::new(7, 1));
        assert_eq!(paths(&recent), ["a.ts", "c.ts", "b.ts"]);
        assert_eq!(recent.files()[0].caret, Position::new(7, 1));
    }

    #[test]
    fn rs1_nav7_the_list_has_a_limit() {
        let mut recent = Recent::default();
        for number in 0..RECENT_LIMIT + 3 {
            recent.visited(&format!("{number}.ts"), Position::new(0, 0));
        }
        assert_eq!(recent.files().len(), RECENT_LIMIT);
        assert_eq!(recent.files()[0].path, format!("{}.ts", RECENT_LIMIT + 2));
        let restored = Recent::restore(vec![recent.files()[0].clone(); RECENT_LIMIT + 1]);
        assert_eq!(restored.files().len(), RECENT_LIMIT);
    }

    #[test]
    fn rs1_nav7_the_kept_caret_follows_the_edits_and_the_name() {
        let mut recent = Recent::default();
        recent.visited("a.ts", Position::new(3, 2));
        recent.visited("b.ts", Position::new(0, 0));
        let inserted = TextEdit::new(Range::at(Position::new(0, 0)), "// 👋\n");
        recent.edited("a.ts", &[inserted]);
        assert_eq!(recent.files()[1].caret, Position::new(4, 2));
        recent.renamed("a.ts", "c.ts");
        assert_eq!(paths(&recent), ["b.ts", "c.ts"]);
        recent.forget("b.ts");
        assert_eq!(paths(&recent), ["c.ts"]);
    }
}
