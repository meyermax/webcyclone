//! What was copied, for Paste from History (E31, docs/decisions/0178): the last texts, the newest first. They are in the memory
//! of the program only: a copied password must not be on the disk (SEC-3), and no agent reads them.

use std::collections::VecDeque;

/// How many copies are kept unless the setting says another number, as in WebStorm.
pub const LIMIT: usize = 100;
/// How many bytes all of them may take: a copied log of a hundred megabytes is not kept a hundred times.
const BYTES: usize = 32 * 1024 * 1024;

/// What a copy is, which Paste asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// Whole lines that were copied without a selection (E6).
    Lines,
    /// A piece of a string, which has its backslashes already (E30).
    OfAString,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub text: String,
    pub kind: Kind,
}

#[derive(Default)]
pub struct Copies {
    all: VecDeque<Copy>,
}

impl Copies {
    /// A text was copied. One that is there already comes first again; the oldest ones go when there are more than `limit`.
    pub fn add(&mut self, text: &str, kind: Kind, limit: usize) {
        if text.is_empty() {
            return;
        }
        self.all.retain(|one| one.text != text);
        if text.len() > BYTES {
            return;
        }
        let text = text.to_owned();
        self.all.push_front(Copy { text, kind });
        self.all.truncate(limit.max(1));
        let mut bytes = 0;
        let fit = self.all.iter().take_while(|copy| {
            bytes += copy.text.len();
            bytes <= BYTES
        });
        let fit = fit.count();
        self.all.truncate(fit);
    }

    /// The clipboard has this text: another program may have copied it since the last copy here.
    pub fn found_in_the_clipboard(&mut self, text: &str, limit: usize) {
        if self.kind_of(text).is_none() {
            self.add(text, Kind::Text, limit);
        }
    }

    /// What the last copy is, if it has this text.
    pub fn kind_of(&self, text: &str) -> Option<Kind> {
        let last = self.all.front().filter(|copy| copy.text == text);
        last.map(|copy| copy.kind)
    }

    pub fn get(&self, index: usize) -> Option<&Copy> {
        self.all.get(index)
    }

    /// Forgets a copy, as the person asks in the list.
    pub fn remove(&mut self, index: usize) {
        self.all.remove(index);
    }

    /// The copies with all the words of the query, capital letters or not, the newest first.
    pub fn found(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let has_all = |copy: &Copy| {
            let text = copy.text.to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let all = self.all.iter().enumerate();
        all.filter(|(_, copy)| words.is_empty() || has_all(copy))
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
        texts
            .iter()
            .for_each(|text| copies.add(text, Kind::Text, 3));
        copies
    }

    fn all(copies: &Copies) -> Vec<&str> {
        copies.all.iter().map(|copy| copy.text.as_str()).collect()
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
        assert_eq!(copies.get(1).unwrap().text, "a");
        assert_eq!(copies.get(2), None);
    }

    /// E6, E30: only the last copy says what the clipboard has, and only while it has the same text.
    #[test]
    fn e31_the_last_copy_knows_what_it_is() {
        let mut copies = Copies::default();
        copies.add("a\n", Kind::Lines, 3);
        assert_eq!(copies.kind_of("a\n"), Some(Kind::Lines));
        assert_eq!(copies.kind_of("a"), None);
        copies.found_in_the_clipboard("a\n", 3);
        assert_eq!(copies.kind_of("a\n"), Some(Kind::Lines), "it is ours");
        copies.add("a\n", Kind::Text, 3);
        assert_eq!(copies.kind_of("a\n"), Some(Kind::Text), "copied again");
        copies.found_in_the_clipboard("b", 3);
        assert_eq!(copies.kind_of("b"), Some(Kind::Text));
        assert_eq!(copies.kind_of("a\n"), None);
        assert_eq!(all(&copies), ["b", "a\n"]);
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
