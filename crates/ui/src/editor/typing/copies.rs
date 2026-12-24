//! What was copied, for Paste from History (E31, docs/decisions/0178): the last texts, the newest first. They are in the memory
//! of the program only: a copied password must not be on the disk (SEC-3), and no agent reads them.

use std::collections::VecDeque;

/// How many copies are kept unless the setting says another number, as in WebStorm.
pub const LIMIT: usize = 100;
/// How many bytes all of them may take: a copied log of a hundred megabytes is not kept a hundred times.
const BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub struct Copies {
    texts: VecDeque<String>,
}

impl Copies {
    /// A text was copied. One that is there already comes first again; the oldest ones go when there are more than `limit`.
    pub fn add(&mut self, text: &str, limit: usize) {
        if text.is_empty() || self.texts.front().is_some_and(|first| first == text) {
            return;
        }
        self.texts.retain(|one| one != text);
        if text.len() > BYTES {
            return;
        }
        self.texts.push_front(text.to_owned());
        self.texts.truncate(limit.max(1));
        let mut bytes = 0;
        let fit = self.texts.iter().take_while(|text| {
            bytes += text.len();
            bytes <= BYTES
        });
        let fit = fit.count();
        self.texts.truncate(fit);
    }

    pub fn get(&self, index: usize) -> Option<&str> {
        self.texts.get(index).map(String::as_str)
    }

    /// Forgets a copy, as the person asks in the list.
    pub fn remove(&mut self, index: usize) {
        self.texts.remove(index);
    }

    /// The copies with all the words of the query, capital letters or not, the newest first.
    pub fn found(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let has_all = |text: &String| {
            let text = text.to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let texts = self.texts.iter().enumerate();
        texts
            .filter(|(_, text)| words.is_empty() || has_all(text))
            .map(|(index, _)| index)
            .collect()
    }
}

/// The length of a row of the list, in characters.
const ROW: usize = 160;

/// A copy as a row of the list: its lines in one, without the blanks around them.
pub fn row(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let mut row = String::new();
    let mut length = 0;
    for line in lines {
        if !row.is_empty() {
            row.push_str(" ⏎ ");
            length += 3;
        }
        for one in line.chars() {
            if length == ROW {
                row.push('…');
                return row;
            }
            row.push(if one == '\t' { ' ' } else { one });
            length += 1;
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(texts: &[&str]) -> Copies {
        let mut copies = Copies::default();
        texts.iter().for_each(|text| copies.add(text, 3));
        copies
    }

    fn all(copies: &Copies) -> Vec<&str> {
        copies.texts.iter().map(String::as_str).collect()
    }

    /// E31: the newest copy is the first one, one copied again is there once, the oldest go.
    #[test]
    fn e31_the_last_copies_are_kept_once_each() {
        assert_eq!(all(&of(&["a", "b", "a"])), ["a", "b"]);
        assert_eq!(all(&of(&["a", "b", "c", "d"])), ["d", "c", "b"]);
        assert_eq!(all(&of(&["a", ""])), ["a"]);
        let mut copies = of(&["a", "b", "c"]);
        copies.remove(1);
        assert_eq!(all(&copies), ["c", "a"]);
        assert_eq!(copies.get(1), Some("a"));
        assert_eq!(copies.get(2), None);
    }

    /// E31, NFR-2: the copies take no more memory than they are given; one larger than all of it is not kept.
    #[test]
    fn e31_the_copies_have_a_limit_of_memory() {
        let large = |one: &str| one.repeat(BYTES / 2);
        let (a, b, c) = (large("a"), large("b"), large("c"));
        assert_eq!(all(&of(&[&a, &b, &c])).len(), 2);
        assert_eq!(all(&of(&["d", &"e".repeat(BYTES + 1)])), ["d"]);
    }

    /// E31: the search finds all of its words anywhere in a copy, in any script.
    #[test]
    fn e31_the_copies_are_searched() {
        let copies = of(&["const a = 1;", "Привет, мир", "let b;\nconst c;"]);
        assert_eq!(copies.found(""), [0, 1, 2]);
        assert_eq!(copies.found("CONST"), [0, 2]);
        assert_eq!(copies.found("c b"), [0]);
        assert_eq!(copies.found("привет"), [1]);
        assert_eq!(copies.found("x"), [] as [usize; 0]);
    }

    /// E31: a copy of several lines is one row.
    #[test]
    fn e31_a_copy_is_one_row() {
        assert_eq!(row("  a {\n\n\tb: 1\n  }\n"), "a { ⏎ b: 1 ⏎ }");
        assert_eq!(row("   "), "");
        let long = row(&"я".repeat(ROW + 1));
        assert_eq!(long.chars().count(), ROW + 1);
        assert!(long.ends_with("я…"));
    }
}
