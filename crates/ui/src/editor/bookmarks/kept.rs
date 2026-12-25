//! How the bookmarks are kept between two runs (N39, docs/decisions/0185): a text in the store that the plugin has for the
//! project, outside of its folder.
//!
//! ```toml
//! version = 1
//! by-file = false
//!
//! [[list]]
//! name = ""
//! default = true
//! bookmark = [
//!     { path = "src/a.ts", line = 3, description = "…", sign = "3" },
//!     { path = "src", kind = "directory" },
//! ]
//! ```
//!
//! A file or a folder has its kind in place of a line (NV-95): a program that knows only lines leaves it out.
//!
//! No text of a line is there: a line may have a secret. A file from elsewhere is not there either. Reading leaves out what
//! it does not understand; a text of a newer program is left as it is.

use toml::{Table, Value};

use super::model::{Bookmark, Bookmarks, LIMIT, LISTS_LIMIT, List, Of};
use crate::editor::history::is_of_the_project;

/// The key of the text in the store.
pub const KEY: &str = "bookmarks";
const VERSION: i64 = 1;
/// The kinds of the bookmarks that have no line.
const KINDS: [(&str, Of); 2] = [("file", Of::File), ("directory", Of::Directory)];

/// What the store had.
#[derive(Debug, PartialEq)]
pub enum Kept {
    /// Nothing, or nothing that can be read.
    Nothing,
    Read(Bookmarks),
    /// A newer program wrote it: this one does not write over it.
    Newer,
}

pub fn read(text: Option<&str>) -> Kept {
    let Some(table) = text.and_then(|text| text.parse::<Table>().ok()) else {
        return Kept::Nothing;
    };
    match table.get("version").and_then(Value::as_integer) {
        Some(VERSION) => {}
        Some(version) if version > VERSION => return Kept::Newer,
        _ => return Kept::Nothing,
    }
    let is_true = |table: &Table, key: &str| table.get(key).and_then(Value::as_bool) == Some(true);
    let mut left = LIMIT;
    let mut lists = Vec::new();
    let mut default = 0;
    for kept in tables(&table, "list").take(LISTS_LIMIT) {
        let read = tables(kept, "bookmark").filter_map(bookmark);
        let bookmarks: Vec<Bookmark> = read.take(left).collect();
        left -= bookmarks.len();
        if is_true(kept, "default") {
            default = lists.len();
        }
        lists.push(List {
            id: 0,
            name: text_of(kept, "name"),
            bookmarks,
        });
    }
    Bookmarks::of(lists, default, is_true(&table, "by-file")).map_or(Kept::Nothing, Kept::Read)
}

fn tables<'a>(table: &'a Table, key: &str) -> impl Iterator<Item = &'a Table> {
    let all = table.get(key).and_then(Value::as_array);
    all.into_iter().flatten().filter_map(Value::as_table)
}

fn text_of(table: &Table, key: &str) -> String {
    let text = table.get(key).and_then(Value::as_str);
    text.unwrap_or_default().to_owned()
}

fn bookmark(table: &Table) -> Option<Bookmark> {
    let path = text_of(table, "path");
    let kind = text_of(table, "kind");
    let marked = match KINDS.iter().find(|(name, _)| *name == kind) {
        Some((_, of)) => Bookmark::whole(&path, *of),
        None => {
            let line = table.get("line")?.as_integer()?;
            Bookmark::new(&path, u32::try_from(line).ok()?)
        }
    };
    is_of_the_project(&path).then(|| Bookmark {
        description: text_of(table, "description"),
        // Only a line has a sign.
        sign: (text_of(table, "sign").chars().next()).filter(|_| marked.is_of_a_line()),
        ..marked
    })
}

pub fn written(bookmarks: &Bookmarks) -> String {
    let text = |text: &str| Value::String(text.to_owned());
    let list = |list: &List| {
        let there = list.bookmarks.iter();
        let there = there.filter(|bookmark| is_of_the_project(&bookmark.path));
        let there = there.map(|bookmark| {
            let mut table = Table::new();
            table.insert("path".into(), text(&bookmark.path));
            match KINDS.iter().find(|(_, of)| *of == bookmark.of) {
                Some((kind, _)) => table.insert("kind".into(), text(kind)),
                None => table.insert("line".into(), Value::Integer(bookmark.line.into())),
            };
            if !bookmark.description.is_empty() {
                table.insert("description".into(), text(&bookmark.description));
            }
            if let Some(sign) = bookmark.sign {
                table.insert("sign".into(), Value::String(sign.into()));
            }
            Value::Table(table)
        });
        let mut table = Table::new();
        table.insert("bookmark".into(), Value::Array(there.collect()));
        table.insert("name".into(), text(&list.name));
        if bookmarks.is_default(list.id) {
            table.insert("default".into(), Value::Boolean(true));
        }
        Value::Table(table)
    };
    let mut table = Table::new();
    table.insert("version".into(), Value::Integer(VERSION));
    table.insert("by-file".into(), Value::Boolean(bookmarks.is_by_file()));
    let lists = bookmarks.lists().iter().map(list);
    table.insert("list".into(), Value::Array(lists.collect()));
    table.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N39: what is written is read again: the lists, the default one, the descriptions and the signs; neither the text
    /// of a line nor a file from elsewhere is there.
    #[test]
    fn n39_the_bookmarks_are_kept() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle("src/a.ts", 3);
        bookmarks.toggle("/etc/hosts", 1);
        bookmarks.learn("src/a.ts", |_| "const token = 'secret';");
        let later = bookmarks.add_list("Later").unwrap();
        bookmarks.set_default(later);
        bookmarks.sign("b.ts", 7, 'Q');
        let id = bookmarks.signed('Q').unwrap().id;
        bookmarks.describe(id, "here \"it\" breaks");
        bookmarks.group_by_file();
        let text = written(&bookmarks);
        assert!(
            !text.contains("secret") && !text.contains("hosts"),
            "{text}"
        );
        let Kept::Read(read) = read(Some(&text)) else {
            panic!("{text}");
        };
        let names: Vec<&str> = read.lists().iter().map(|list| list.name.as_str()).collect();
        assert_eq!(names, ["", "Later"]);
        assert!(read.is_default(read.lists()[1].id) && read.is_by_file());
        let first = &read.lists()[0].bookmarks;
        assert_eq!(first.len(), 1);
        assert_eq!((first[0].path.as_str(), first[0].line), ("src/a.ts", 3));
        assert_eq!(first[0].text, None);
        let signed = read.signed('Q').unwrap();
        assert_eq!((signed.path.as_str(), signed.line), ("b.ts", 7));
        assert_eq!(signed.description, "here \"it\" breaks");
    }

    /// N39: a spoilt text gives nothing, a spoilt entry is left out, a newer text is not written over; of two bookmarks
    /// with a sign the first one has it.
    #[test]
    fn n39_a_spoilt_text_stops_nothing() {
        assert_eq!(read(None), Kept::Nothing);
        assert_eq!(read(Some("version = ")), Kept::Nothing);
        assert_eq!(read(Some("[[list]]\nname = \"a\"")), Kept::Nothing);
        assert_eq!(read(Some("version = 1")), Kept::Nothing);
        assert_eq!(read(Some("version = 2")), Kept::Newer);
        let text = r#"
            version = 1
            [[list]]
            bookmark = [
                { path = "a.ts", line = -1 },
                { path = "../b.ts", line = 1 },
                { path = "c.ts" },
                "d.ts",
                { path = "e.ts", line = 5, sign = "4" },
                { path = "f.ts", line = 6, sign = "4" },
                { path = "g.ts", line = 7, sign = "?" },
            ]
        "#;
        let Kept::Read(read) = read(Some(text)) else {
            panic!("the good ones");
        };
        let all = read.all();
        let all: Vec<_> = all.map(|it| (it.path.as_str(), it.sign)).collect();
        assert_eq!(all, [("e.ts", Some('4')), ("f.ts", None), ("g.ts", None)]);
    }

    /// N54, NV-95: a file and a folder are kept with their kinds and no line, so a program that knows only lines leaves
    /// them out; none of them has a sign.
    #[test]
    fn n54_nv95_the_bookmarks_of_files_are_kept() {
        let mut bookmarks = Bookmarks::default();
        bookmarks.toggle_whole("src", Of::Directory);
        bookmarks.toggle_whole("src/a.ts", Of::File);
        bookmarks.toggle("src/a.ts", 3);
        let of_the_file = bookmarks.whole("src/a.ts").unwrap().id;
        bookmarks.describe(of_the_file, "the start");
        let text = written(&bookmarks);
        assert_eq!(text.matches("line = ").count(), 1, "{text}");
        let Kept::Read(read) = read(Some(&text)) else {
            panic!("{text}");
        };
        let all = read.all();
        let all: Vec<_> = all.map(|it| (&*it.path, it.of, it.line)).collect();
        assert_eq!(
            all,
            [
                ("src", Of::Directory, 0),
                ("src/a.ts", Of::File, 0),
                ("src/a.ts", Of::Line, 3)
            ]
        );
        assert_eq!(read.whole("src/a.ts").unwrap().description, "the start");

        let text = r#"
            version = 1
            [[list]]
            bookmark = [
                { path = "a.ts", kind = "file", sign = "1" },
                { path = "b.ts", kind = "something new" },
                { path = "../c", kind = "directory" },
            ]
        "#;
        let Kept::Read(read) = super::read(Some(text)) else {
            panic!("the good one");
        };
        let all: Vec<_> = read.all().map(|it| (&*it.path, it.of, it.sign)).collect();
        assert_eq!(all, [("a.ts", Of::File, None)]);
    }
}
