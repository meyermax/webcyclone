//! Files dropped on the terminal (UI-152, U11, U33, docs/decisions/0189). On a screen their paths come to the cursor as a
//! paste does, written so that a shell reads each as one word; nothing runs before the person presses Enter. On the bar of
//! the tabs a new tab opens in the directory, or in the one the file is in.

use std::path::{Path, PathBuf};

use rune::El;
use webcyclone_view_api::Look;

use super::{TABS, Terminal, tasks::spawn, texts};
use crate::Request;

/// The key of the place of a terminal for the window; the bar of the tabs has its own, [`TABS`].
const SCREEN_OF: &str = "terminal-files-";

pub(super) fn place_of(id: usize) -> String {
    format!("{SCREEN_OF}{id}")
}

impl Terminal {
    pub(super) fn with_files(&self, key: &str, place: El, look: &Look) -> El {
        match &self.window {
            Some(window) => window.takes_files(key, place, look),
            None => place,
        }
    }

    pub(super) fn files_dropped(&mut self, place: &str, files: &[PathBuf]) {
        if place == TABS {
            return self.open_beside(files);
        }
        let id = place.strip_prefix(SCREEN_OF).and_then(|id| id.parse().ok());
        let Some(id) = id.filter(|&id| self.index_of(id).is_some()) else {
            return;
        };
        self.bring(id);
        self.keep_tab();
        // What is typed before the shell is there waits for it.
        self.start_waiting(self.active);
        let words: Vec<String> = files.iter().filter_map(|file| word(file)).collect();
        if !words.is_empty() {
            // The next one is a word of its own.
            self.pasted(format!("{} ", words.join(" ")));
        }
        if words.len() < files.len() {
            self.notice = Some(texts::text("window.drop_refused"));
        }
        self.changed = true;
    }

    /// Where the first one is, off the main thread: the disk may be slow.
    fn open_beside(&self, files: &[PathBuf]) {
        let Some(file) = files.first().cloned() else {
            return;
        };
        let shared = self.shared.clone();
        spawn("drop", move || {
            let directory = match file.is_dir() {
                true => Some(file.as_path()),
                false => file.parent(),
            };
            if let Some(directory) = directory.and_then(Path::to_str) {
                shared.ask(Request::ShellIn(directory.to_owned()));
            }
        });
    }
}

/// A path as one word of a shell: as it is without signs that mean something there, else in quotes. `None` for a name that
/// is not a text, or has a sign that is a key for the program, such as the end of a line.
fn word(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    let is_plain = |sign: char| sign.is_alphanumeric() || "/._-+,:@%".contains(sign);
    if path.chars().all(is_plain) {
        return Some(path.to_owned());
    }
    // A backslash between quotes is a sign of its own for some shells (fish) and not for the others: out of the quotes it is
    // one for all of them.
    let quoted = path.replace('\\', "\0").replace('\'', "'\\''");
    Some(format!("'{}'", quoted.replace('\0', "'\\\\'")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-152: a shell reads a path as one word, whatever its signs are; what would be a key is left out.
    #[test]
    fn u33_ui152_a_path_is_one_word_of_the_shell() {
        let word = |path: &str| super::word(Path::new(path));
        let plain = "/work/my-app/src/a_1.test.ts";
        assert_eq!(word(plain).as_deref(), Some(plain));
        assert_eq!(word("/дом/файл.ts").as_deref(), Some("/дом/файл.ts"));
        assert_eq!(word("/a b/$(x);y").as_deref(), Some("'/a b/$(x);y'"));
        assert_eq!(word("/it's").as_deref(), Some(r"'/it'\''s'"));
        assert_eq!(word(r"/a\b").as_deref(), Some(r"'/a'\\'b'"));
        assert_eq!(word("/a\nrm b"), None);
        assert_eq!(word("/a\u{1b}[201~"), None);
    }
}
