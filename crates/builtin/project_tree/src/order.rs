//! The order of the rows of a directory (U7, docs/decisions/0189).

use std::cmp::Ordering;

use webcyclone_plugin_api::project::{DirectoryEntry, EntryKind};

/// How the person wants the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    /// The directories stand above the files, else among them.
    pub(crate) folders_first: bool,
    /// The files with one extension stand together.
    pub(crate) by_type: bool,
}

impl Order {
    pub(crate) fn sort(self, entries: &mut [DirectoryEntry]) {
        entries.sort_by(|one, other| self.compare(one, other));
    }

    fn compare(self, one: &DirectoryEntry, other: &DirectoryEntry) -> Ordering {
        let is_file = |entry: &DirectoryEntry| entry.kind != EntryKind::Directory;
        let folders = match self.folders_first {
            true => is_file(one).cmp(&is_file(other)),
            false => Ordering::Equal,
        };
        let types = || match self.by_type {
            // A directory has no type: it stands before the files.
            true => {
                let of = |entry: &DirectoryEntry| is_file(entry).then(|| extension(&entry.name));
                of(one).cmp(&of(other))
            }
            false => Ordering::Equal,
        };
        folders
            .then_with(types)
            .then_with(|| by_name(&one.name, &other.name))
    }
}

/// `ts` of `a.test.ts`; nothing for `.gitignore` and `Makefile`.
fn extension(name: &str) -> String {
    let (before, extension) = name.rsplit_once('.').unwrap_or_default();
    match before {
        "" => String::new(),
        _ => extension.to_lowercase(),
    }
}

/// The names as a person reads them: the case does not count, and a number in a name is a number, so `a2` stands before
/// `a10`. The exact names order the ones that are the same so.
fn by_name(one: &str, other: &str) -> Ordering {
    let (mut left, mut right) = (one, other);
    loop {
        let (number, rest) = number(left);
        let (other_number, other_rest) = self::number(right);
        if !number.is_empty() && !other_number.is_empty() {
            let digits = |number: &str| number.trim_start_matches('0').len();
            let by_value = digits(number).cmp(&digits(other_number)).then_with(|| {
                let value = |number: &'_ str| number.trim_start_matches('0').to_owned();
                value(number).cmp(&value(other_number))
            });
            if by_value.is_ne() {
                return by_value;
            }
            (left, right) = (rest, other_rest);
            continue;
        }
        let (mut letters, mut other_letters) = (left.chars(), right.chars());
        let (letter, other_letter) = match (letters.next(), other_letters.next()) {
            (None, None) => return one.cmp(other),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(letter), Some(other_letter)) => (letter, other_letter),
        };
        let by_letter = letter.to_lowercase().cmp(other_letter.to_lowercase());
        if by_letter.is_ne() {
            return by_letter;
        }
        (left, right) = (letters.as_str(), other_letters.as_str());
    }
}

/// The digits at the beginning of a text, and what is after them.
fn number(text: &str) -> (&str, &str) {
    let is_other = |character: char| !character.is_ascii_digit();
    text.split_at(text.find(is_other).unwrap_or(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(folders_first: bool, by_type: bool, names: &[&str]) -> Vec<String> {
        let entries = names.iter().map(|name| DirectoryEntry {
            name: name.trim_end_matches('/').to_owned(),
            kind: match name.ends_with('/') {
                true => EntryKind::Directory,
                false => EntryKind::File,
            },
            symbolic_link: false,
        });
        let mut entries: Vec<_> = entries.collect();
        let order = Order {
            folders_first,
            by_type,
        };
        order.sort(&mut entries);
        entries.into_iter().map(|entry| entry.name).collect()
    }

    /// U7: a number in a name is a number, the case does not count.
    #[test]
    fn u7_the_names_are_in_the_order_a_person_reads_them() {
        let names = [
            "a10.ts", "b.ts", "A2.ts", "a2b.ts", "a.ts", ".env", "a02.ts", "a2.ts",
        ];
        assert_eq!(
            sorted(true, false, &names),
            [
                ".env", "a.ts", "A2.ts", "a02.ts", "a2.ts", "a2b.ts", "a10.ts", "b.ts"
            ]
        );
        let long = ["v100000000000000000000", "v99999999999999999999", "v", "v0"];
        assert_eq!(
            sorted(true, false, &long),
            ["v", "v0", "v99999999999999999999", "v100000000000000000000"]
        );
    }

    /// U7: the directories stand first or among the files; by type, the files with one extension stand together.
    #[test]
    fn u7_the_order_of_the_directories_and_of_the_types() {
        let names = ["b.ts", "c/", "a.TS", "d.css", "a/", "Makefile", ".npmrc"];
        assert_eq!(
            sorted(true, false, &names),
            ["a", "c", ".npmrc", "a.TS", "b.ts", "d.css", "Makefile"]
        );
        assert_eq!(
            sorted(false, false, &names),
            [".npmrc", "a", "a.TS", "b.ts", "c", "d.css", "Makefile"]
        );
        let by_type = ["a", "c", ".npmrc", "Makefile", "d.css", "a.TS", "b.ts"];
        assert_eq!(sorted(true, true, &names), by_type);
        assert_eq!(sorted(false, true, &names), by_type);
    }
}
