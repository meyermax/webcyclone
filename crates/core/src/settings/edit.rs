//! Setting a value in the text of a settings file.
//!
//! Everything else in the text stays byte for byte: the value is replaced in place or a line is
//! inserted. `toml_edit` finds the places; writing with it would change line ends and move dotted
//! keys.

use std::ops::Range;

use toml_edit::{Document, DocumentMut, InlineTable, Item, Key, Table};

use super::{
    diagnostic::Problem,
    document::{Contents, Entry, Found, parse},
};
use crate::{api::values::Value, error::ErrorCode};

/// The text with the setting set. The key is an id, so every part of it is a bare key of TOML.
pub(super) fn set(text: &str, key: &str, value: &Value) -> Result<String, Problem> {
    let document = parse(text)?;
    let contents = Contents::of(text, &document);
    let path: Vec<&str> = key.split('.').collect();
    let edited = edit(text, &document, &path, value).map_err(|parent| {
        let parent = path[..parent].join(".");
        conflict(key, contents.entries.get(&parent), &parent)
    })?;
    if is_only_change(contents, &edited, key, value) {
        Ok(edited)
    } else {
        Err(conflict(key, None, key))
    }
}

/// Whether the edited text says the same as before with the setting set: however a file is laid
/// out, its user must not lose anything.
fn is_only_change(mut contents: Contents, edited: &str, key: &str, value: &Value) -> bool {
    let entry = Entry {
        line: 0,
        found: Found::Value(value.clone()),
    };
    contents.entries.insert(key.to_owned(), entry);
    Contents::parse(edited).is_ok_and(|edited| edited.same(&contents))
}

/// The error says how many parts of the key lead to what is in the way.
fn edit(
    text: &str,
    document: &Document<&str>,
    path: &[&str],
    value: &Value,
) -> Result<String, usize> {
    let mut item = document.as_item();
    // How many parts of the key are in the `[header]` above.
    let mut header = 0;
    // The outermost `{ inline table }`: how many parts of the key lead to it, and where it is.
    let mut inline: Option<(usize, Range<usize>)> = None;

    for (depth, name) in path.iter().enumerate() {
        let table = item.as_table_like().ok_or(depth)?;
        match item {
            Item::Table(table) if !table.is_dotted() => header = depth,
            Item::Value(_) if inline.is_none() => inline = item.span().map(|span| (depth, span)),
            _ => {}
        }
        if let Some(next) = table.get(name) {
            item = next;
            continue;
        }
        let edited = match (inline, item) {
            (Some((outermost, span)), _) => edit_inline_table(text, path, outermost, value)
                .map(|table| splice(text, span, &table)),
            (None, Item::Table(table)) => insert(text, table, path, depth, header, value),
            _ => None,
        };
        return edited.ok_or(depth);
    }
    match (item, item.span()) {
        (Item::Value(old), Some(span)) if !old.is_inline_table() => {
            Ok(splice(text, span, &render(value)))
        }
        _ => Err(path.len()),
    }
}

/// The text without the setting: its line goes, together with the comment at the end of it; a value in an
/// `{ inline table }` goes out of the table. Everything else stays byte for byte. A text without the
/// setting is returned as it is.
pub(super) fn remove(text: &str, key: &str) -> Result<String, Problem> {
    let document = parse(text)?;
    let mut contents = Contents::of(text, &document);
    let path: Vec<&str> = key.split('.').collect();
    let Some(edited) = remove_from(text, &document, &path) else {
        return Ok(text.to_owned());
    };
    let edited = edited.map_err(|()| conflict(key, contents.entries.get(key), key))?;
    contents.entries.remove(key);
    match Contents::parse(&edited) {
        Ok(found) if found.same(&contents) => Ok(edited),
        _ => Err(conflict(key, None, key)),
    }
}

/// `None` when the text does not set the key; an error when what it has there is not a value.
fn remove_from(text: &str, document: &Document<&str>, path: &[&str]) -> Option<Result<String, ()>> {
    let mut item = document.as_item();
    // The outermost `{ inline table }`: how many parts of the key lead to it, and where it is.
    let mut inline: Option<(usize, Range<usize>)> = None;
    for (depth, name) in path.iter().enumerate() {
        let table = item.as_table_like()?;
        if let Item::Value(_) = item
            && inline.is_none()
        {
            inline = item.span().map(|span| (depth, span));
        }
        item = table.get(name)?;
    }
    let Item::Value(value) = item else {
        return Some(Err(()));
    };
    if value.is_inline_table() {
        return Some(Err(()));
    }
    if let Some((outermost, span)) = inline {
        let table = remove_from_inline_table(text, path, outermost);
        return Some(table.map(|table| splice(text, span, &table)).ok_or(()));
    }
    let span = item.span()?;
    // The value begins on the line of its key; a list may end lines later.
    let mut start = text[..span.start].rfind('\n').map_or(0, |end| end + 1);
    if start == 0 && text.starts_with('\u{feff}') {
        start = '\u{feff}'.len_utf8();
    }
    let end = text[span.end..]
        .find('\n')
        .map_or(text.len(), |end| span.end + end + 1);
    Some(Ok(splice(text, start..end, "")))
}

/// The inline table without the value. Other parts of the file are not touched, so `toml_edit` may write
/// it.
fn remove_from_inline_table(text: &str, path: &[&str], outermost: usize) -> Option<String> {
    let mut document: DocumentMut = text.parse().ok()?;
    let mut item = document.as_item_mut();
    for name in &path[..outermost] {
        item = item.get_mut(*name)?;
    }
    let outermost_table = item.as_inline_table_mut()?;
    let (last, parents) = path[outermost..].split_last()?;
    let mut table = &mut *outermost_table;
    for name in parents {
        table = table.get_mut(name)?.as_inline_table_mut()?;
    }
    let was_last = table.iter().last().is_some_and(|(name, _)| name == *last);
    let removed = table.remove(last)?;
    if was_last && let Some((_, value)) = table.iter_mut().last() {
        // The space before `}` was the one of the removed value: `{ a = 1, b = 2 }` is not `{ a = 1}`.
        let suffix = removed.decor().suffix().cloned().unwrap_or_default();
        value.decor_mut().set_suffix(suffix);
    }
    outermost_table.decor_mut().clear();
    Some(outermost_table.to_string())
}

/// `table` is the last one on the path that exists.
fn insert(
    text: &str,
    table: &Table,
    path: &[&str],
    depth: usize,
    header: usize,
    value: &Value,
) -> Option<String> {
    if table.is_dotted() {
        // A header for it would define it twice, so the key is dotted as well.
        let name = path[header..].join(".");
        return Some(insert_line(text, &last_line(table)?, &name, value));
    }
    if depth + 1 < path.len() || table.is_implicit() {
        return Some(append_section(text, path, value));
    }
    // Without values the line goes under the header.
    let previous = last_line(table).or_else(|| table.span())?;
    Some(insert_line(text, &previous, path[depth], value))
}

/// The last `key = value` of the table itself.
fn last_line(table: &Table) -> Option<Range<usize>> {
    let lines = table.iter().filter_map(|(name, item)| match item {
        Item::Value(value) => {
            let key = table.key(name).and_then(Key::span)?;
            Some(key.start..value.span()?.end)
        }
        Item::Table(table) if table.is_dotted() => last_line(table),
        _ => None,
    });
    lines.max_by_key(|line| line.end)
}

/// Adds a line after another one, with the same indentation.
fn insert_line(text: &str, previous: &Range<usize>, name: &str, value: &Value) -> String {
    let line_start = text[..previous.start].rfind('\n').map_or(0, |end| end + 1);
    let indent = &text[line_start..previous.start];
    let indent = &indent[..indent.len() - indent.trim_start_matches([' ', '\t']).len()];
    let line = format!("{indent}{name} = {}", render(value));
    let line_end = line_end(text);
    match text[previous.end..].find('\n') {
        Some(end) => {
            let next = previous.end + end + 1;
            splice(text, next..next, &format!("{line}{line_end}"))
        }
        None => format!("{text}{line_end}{line}{line_end}"),
    }
}

fn append_section(text: &str, path: &[&str], value: &Value) -> String {
    let line_end = line_end(text);
    let mut edited = text.to_owned();
    if !text.trim_start_matches('\u{feff}').trim().is_empty() {
        if !edited.ends_with('\n') {
            edited += line_end;
        }
        if !edited.ends_with("\n\n") && !edited.ends_with("\n\r\n") {
            edited += line_end;
        }
    }
    let (name, table) = path.split_last().expect("a key is not empty");
    let (table, value) = (table.join("."), render(value));
    edited + &format!("[{table}]{line_end}{name} = {value}{line_end}")
}

/// The inline table with the value in it. Other parts of the file are not touched, so `toml_edit` may
/// write it.
fn edit_inline_table(text: &str, path: &[&str], outermost: usize, value: &Value) -> Option<String> {
    let mut document: DocumentMut = text.parse().ok()?;
    let mut item = document.as_item_mut();
    for name in &path[..outermost] {
        item = item.get_mut(*name)?;
    }
    let outermost_table = item.as_inline_table_mut()?;
    let (last, parents) = path[outermost..].split_last()?;

    let mut table = &mut *outermost_table;
    for name in parents {
        if !table.contains_key(name) {
            remove_last_space(table);
        }
        let next = table.get_or_insert(*name, InlineTable::new());
        table = next.as_inline_table_mut()?;
    }
    remove_last_space(table);
    table.insert(*last, toml_value(value));
    outermost_table.decor_mut().clear();
    Some(outermost_table.to_string())
}

/// `{ a = 1 }` would become `{ a = 1 , b = 2 }`.
fn remove_last_space(table: &mut InlineTable) {
    if let Some((_, value)) = table.iter_mut().last()
        && let Some(suffix) = value.decor().suffix().and_then(|suffix| suffix.as_str())
        && suffix.trim_matches(' ').is_empty()
    {
        value.decor_mut().set_suffix("");
    }
}

fn splice(text: &str, range: Range<usize>, replacement: &str) -> String {
    format!(
        "{}{replacement}{}",
        &text[..range.start],
        &text[range.end..]
    )
}

fn line_end(text: &str) -> &'static str {
    match text.contains("\r\n") {
        true => "\r\n",
        false => "\n",
    }
}

fn render(value: &Value) -> String {
    toml_value(value).to_string()
}

fn toml_value(value: &Value) -> toml_edit::Value {
    match value {
        Value::Boolean(value) => (*value).into(),
        Value::Integer(value) => (*value).into(),
        Value::Number(value) => (*value).into(),
        Value::Text(value) => value.into(),
        Value::Texts(values) => values.iter().collect(),
    }
}

fn conflict(key: &str, in_the_way: Option<&Entry>, parent: &str) -> Problem {
    let message = match in_the_way {
        Some(entry) => format!("`{parent}` is {}", entry.found.describe()),
        None => "the value has no place in the file".to_owned(),
    };
    let expected = match parent == key {
        true => "a value or nothing",
        false => "a table or nothing",
    };
    Problem {
        code: ErrorCode::SettingsConflict,
        line: in_the_way.map(|entry| entry.line),
        column: None,
        key: Some(key.to_owned()),
        message,
        expected: expected.into(),
        fix: "remove or rename what is in the way in the file, then change the setting again",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str, key: &str, value: impl Into<Value>) -> String {
        super::set(text, key, &value.into())
            .unwrap_or_else(|problem| panic!("{text}: {}", problem.message))
    }

    /// What stays in the file is there byte for byte, in the same order.
    #[test]
    fn ui6_a_value_is_replaced_in_place() {
        for (before, after) in [
            // Comments, spaces, order.
            (
                "# my settings\n\n[themes]\n  current   =   'light' # day\nother = 1\n\n# the end",
                "# my settings\n\n[themes]\n  current   =   \"new\" # day\nother = 1\n\n# the end",
            ),
            // Line ends of Windows and the byte order mark.
            (
                "\u{feff}[themes]\r\ncurrent = \"light\" # day\r\nother = 1\r\n",
                "\u{feff}[themes]\r\ncurrent = \"new\" # day\r\nother = 1\r\n",
            ),
            // Without a line end.
            ("[themes]\ncurrent = \"\"", "[themes]\ncurrent = \"new\""),
            // Any spelling of the place.
            ("themes.current=1\n", "themes.current=\"new\"\n"),
            (
                "themes = {a = 1,current = 'x' , b = 2}\n",
                "themes = {a = 1,current = \"new\" , b = 2}\n",
            ),
            (
                "['themes']\n\"current\" = 1\n",
                "['themes']\n\"current\" = \"new\"\n",
            ),
            // A value of another kind, on several lines.
            (
                "[themes]\ncurrent = [\n  1, # one\n  2,\n] # list\nother = 1\n",
                "[themes]\ncurrent = \"new\" # list\nother = 1\n",
            ),
            // Dotted keys that `toml_edit` would bring together.
            (
                "a.x = 1\nthemes.current = 2\na.y = 3\n[b]\nc.x = 1\nd = 2\nc.y = 3\n",
                "a.x = 1\nthemes.current = \"new\"\na.y = 3\n[b]\nc.x = 1\nd = 2\nc.y = 3\n",
            ),
        ] {
            assert_eq!(set(before, "themes.current", "new"), after);
        }
    }

    #[test]
    fn ui6_a_new_value_goes_to_the_end_of_its_table() {
        for (before, after) in [
            (
                "[themes]\na = 1 # one\n\n# before b\n[b]\nc = 2\n",
                "[themes]\na = 1 # one\ncurrent = \"new\"\n\n# before b\n[b]\nc = 2\n",
            ),
            (
                "[themes]\r\n\ta = [\r\n\t\t1,\r\n\t] # one\r\n[b]\r\n",
                "[themes]\r\n\ta = [\r\n\t\t1,\r\n\t] # one\r\n\tcurrent = \"new\"\r\n[b]\r\n",
            ),
            (
                "[themes] # empty\n# only comments\n",
                "[themes] # empty\ncurrent = \"new\"\n# only comments\n",
            ),
            ("[themes]", "[themes]\ncurrent = \"new\"\n"),
            ("[themes]\na = 1", "[themes]\na = 1\ncurrent = \"new\"\n"),
            // Not into the tables below it.
            (
                "[themes]\na = 1\n[themes.more]\nb = 2\n",
                "[themes]\na = 1\ncurrent = \"new\"\n[themes.more]\nb = 2\n",
            ),
            (
                "[themes]\nmore.b = 2\n[c]\n",
                "[themes]\nmore.b = 2\ncurrent = \"new\"\n[c]\n",
            ),
            // Dotted keys stay dotted.
            (
                "themes.a = 1 # one\nother = 2\n[b]\n",
                "themes.a = 1 # one\nthemes.current = \"new\"\nother = 2\n[b]\n",
            ),
            (
                "themes.a.b = 1\nthemes.c = 2\nd = 3\n",
                "themes.a.b = 1\nthemes.c = 2\nthemes.current = \"new\"\nd = 3\n",
            ),
            // Inline tables stay inline.
            (
                "themes = { a = 1 } # t\nb = 2\r\n",
                "themes = { a = 1, current = \"new\" } # t\nb = 2\r\n",
            ),
            ("themes = {}\n", "themes = { current = \"new\" }\n"),
        ] {
            assert_eq!(set(before, "themes.current", "new"), after);
        }
        for (before, after) in [
            (
                "[acme]\nhello.a = 1\nb = 2\n",
                "[acme]\nhello.a = 1\nhello.greet = \"new\"\nb = 2\n",
            ),
            (
                "acme = { hello.a = 1 }\n",
                "acme = { hello.a = 1, hello.greet = \"new\" }\n",
            ),
            (
                "acme = { b = 1 }\n",
                "acme = { b = 1, hello = { greet = \"new\" } }\n",
            ),
            (
                "[x]\nacme = 1\n[acme]\nhello = { a = 1 }\n",
                "[x]\nacme = 1\n[acme]\nhello = { a = 1, greet = \"new\" }\n",
            ),
            (
                "acme.b = 1\nc = 2\n[d]\n",
                "acme.b = 1\nacme.hello.greet = \"new\"\nc = 2\n[d]\n",
            ),
        ] {
            assert_eq!(set(before, "acme.hello.greet", "new"), after);
        }
    }

    #[test]
    fn ui6_a_new_table_goes_to_the_end_of_the_file() {
        for (before, after) in [
            ("", "[themes]\ncurrent = \"new\"\n"),
            ("\u{feff}", "\u{feff}[themes]\ncurrent = \"new\"\n"),
            (
                "# my settings\n",
                "# my settings\n\n[themes]\ncurrent = \"new\"\n",
            ),
            (
                "[a]\r\nb = 1\r\n\r\n# c = 2",
                "[a]\r\nb = 1\r\n\r\n# c = 2\r\n\r\n[themes]\r\ncurrent = \"new\"\r\n",
            ),
            (
                "[a]\nb = 1\n\n",
                "[a]\nb = 1\n\n[themes]\ncurrent = \"new\"\n",
            ),
            (
                "[[a]]\nb = 1\n[[a]]\n",
                "[[a]]\nb = 1\n[[a]]\n\n[themes]\ncurrent = \"new\"\n",
            ),
            // The table exists only as a part of another one.
            (
                "[themes.more]\nb = 2\n[c]\n",
                "[themes.more]\nb = 2\n[c]\n\n[themes]\ncurrent = \"new\"\n",
            ),
        ] {
            assert_eq!(set(before, "themes.current", "new"), after);
        }
        assert_eq!(
            set("[acme]\na = 1\n", "acme.hello.greet", "new"),
            "[acme]\na = 1\n\n[acme.hello]\ngreet = \"new\"\n"
        );
        assert_eq!(
            set("[acme.other]\na = 1\n", "acme.hello.greet", "new"),
            "[acme.other]\na = 1\n\n[acme.hello]\ngreet = \"new\"\n"
        );
    }

    #[test]
    fn ui6_every_kind_is_written_so_that_it_is_read_back() {
        let long = "a \"quoted\" 'text'\\ with\ttabs\r\nand lines \u{1} é";
        for value in [
            true.into(),
            i64::MIN.into(),
            1.0.into(),
            (-0.1).into(),
            1e300.into(),
            f64::INFINITY.into(),
            f64::NAN.into(),
            "".into(),
            long.into(),
            Value::Texts(Vec::new()),
            Value::Texts(vec![long.to_owned(), String::new()]),
        ] {
            for before in ["", "[a]\nb = 0\n", "a = { c = 0 }\r\n"] {
                let text = set(before, "a.b", value.clone());
                let found = Contents::parse(&text).unwrap().value("a.b", value.kind());
                let found = found.unwrap_or_else(|| panic!("{text}"));
                assert!(super::super::same(&found, &value), "{text}");
            }
        }
        // A number stays a number.
        assert_eq!(set("", "a.b", 2.0), "[a]\nb = 2.0\n");
        assert_eq!(
            set("", "a.b", vec!["x".to_owned(), "y".to_owned()]),
            "[a]\nb = [\"x\", \"y\"]\n"
        );
    }

    /// `nan` in the file is not a reason to refuse to change something else.
    #[test]
    fn ui6_other_values_of_any_type_do_not_matter() {
        let before = "[a]\nb = nan\nc = 2026-11-24\nd = [1, \"x\"]\n[[e]]\nf = 1\n";
        assert_eq!(
            set(before, "a.g", 1),
            "[a]\nb = nan\nc = 2026-11-24\nd = [1, \"x\"]\ng = 1\n[[e]]\nf = 1\n"
        );
    }

    #[test]
    fn ui6_an_edit_that_changes_anything_else_is_recognized() {
        let before = "[a]\nb = 1\nc = [1]\n[d]\ne = nan\n";
        let is_only_change = |edited: &str| {
            let contents = Contents::parse(before).unwrap();
            is_only_change(contents, edited, "a.x", &2.into())
        };
        assert!(is_only_change(
            "# moved\nd.e = nan\n[a]\nx = 2\nb = 1\nc = [1]"
        ));
        for edited in [
            // Without the value, with another one.
            "[a]\nb = 1\nc = [1]\n[d]\ne = nan\n",
            "[a]\nx = 3\nb = 1\nc = [1]\n[d]\ne = nan\n",
            // Without something, with something else, with something new.
            "[a]\nx = 2\nb = 1\nc = [1]\n[d]\n",
            "[a]\nx = 2\nb = 1\nc = [1]\n",
            "[a]\nx = 2\nb = 2\nc = [1]\n[d]\ne = nan\n",
            "[a]\nx = 2\nb = 1\nc = []\n[d]\ne = nan\n",
            "[a]\nx = 2\nb = 1\nc = [true]\n[d]\ne = nan\n",
            "[a]\nx = 2\nb = 1\nc = [1]\n[d]\ne = nan\nf = 1\n",
            "[a]\nx = 2\nb = {}\nc = [1]\n[d]\ne = nan\n",
            // Not TOML.
            "[a]\nx = 2\nb = 1\nc = [1]\n[d]\ne = nan\ne = nan\n",
        ] {
            assert!(!is_only_change(edited), "{edited}");
        }
    }

    fn remove(text: &str, key: &str) -> String {
        super::remove(text, key).unwrap_or_else(|problem| panic!("{text}: {}", problem.message))
    }

    /// UI-6: a reset removes the line of the value; comments, order and line ends stay.
    #[test]
    fn ui6_a_value_is_removed_with_its_line() {
        for (before, after) in [
            (
                "# my settings\n\n[themes]\n# the theme\n  current   =   'light' # day\nother = 1\n\n# the end",
                "# my settings\n\n[themes]\n# the theme\nother = 1\n\n# the end",
            ),
            (
                "\u{feff}[themes]\r\ncurrent = \"light\" # day\r\nother = 1\r\n",
                "\u{feff}[themes]\r\nother = 1\r\n",
            ),
            ("\u{feff}themes.current = 1\r\nb = 2", "\u{feff}b = 2"),
            (
                "[themes]\nother = 1\ncurrent = \"\"",
                "[themes]\nother = 1\n",
            ),
            ("themes.current=1\n", ""),
            (
                "a.x = 1\nthemes.current = 2\na.y = 3\n[b]\nc.x = 1\n",
                "a.x = 1\na.y = 3\n[b]\nc.x = 1\n",
            ),
            (
                "[themes]\ncurrent = [\n  \"a\", # one\n  \"b\",\n] # list\nother = 1\n",
                "[themes]\nother = 1\n",
            ),
            (
                "themes = {a = 1,current = 'x' , b = 2}\n",
                "themes = {a = 1, b = 2}\n",
            ),
            (
                "themes = { a = 1, current = 'x' } # t\nb = 2\n",
                "themes = { a = 1 } # t\nb = 2\n",
            ),
            ("themes = { current = 'x' }\n", "themes = {}\n"),
            (
                "[themes.more]\nb = 2\n[themes]\ncurrent = 1\n[c]\nd = 3\n",
                "[themes.more]\nb = 2\n[themes]\n[c]\nd = 3\n",
            ),
        ] {
            assert_eq!(remove(before, "themes.current"), after, "{before}");
        }
        assert_eq!(
            remove(
                "acme = { hello = { greet = 1, a = 2 } }\n",
                "acme.hello.greet"
            ),
            "acme = { hello = { a = 2 } }\n"
        );
        assert_eq!(
            remove("[acme]\nhello.greet = 1\nhello.a = 2\n", "acme.hello.greet"),
            "[acme]\nhello.a = 2\n"
        );
    }

    #[test]
    fn ui6_a_value_that_is_not_there_is_not_removed() {
        for text in [
            "",
            "# nothing\n",
            "[themes]\nother = 1\n",
            "themes = 1\n",
            "[[themes]]\ncurrent = 1\n",
            "\"themes.current\" = 1\n",
        ] {
            assert_eq!(remove(text, "themes.current"), text);
        }
    }

    #[test]
    fn ag6_a_table_in_the_place_of_the_value_is_not_removed() {
        for (text, line) in [
            ("[themes.current]\na = 1\n", 1),
            ("\nthemes.current = { a = 1 }\n", 2),
        ] {
            let problem = super::remove(text, "themes.current").unwrap_err();
            assert_eq!(problem.code.as_str(), "settings.conflict", "{text}");
            assert_eq!(problem.line, Some(line), "{text}");
        }
        let problem = super::remove("[themes]\nx", "themes.current").unwrap_err();
        assert_eq!(problem.code.as_str(), "settings.invalid-file");
    }

    #[test]
    fn ag6_what_is_in_the_way_is_not_overwritten() {
        for (text, line, message) in [
            ("\nacme = 1", 2, "`acme` is an integer"),
            ("[acme]\n\nhello = 1", 3, "`acme.hello` is an integer"),
            ("[[acme]]", 1, "`acme` is an array of tables"),
            ("[acme.hello.greet]", 1, "`acme.hello.greet` is a table"),
            (
                "[acme]\nhello.greet.x = 1",
                2,
                "`acme.hello.greet` is a table",
            ),
            (
                "acme = { hello = { greet = {} } }",
                1,
                "`acme.hello.greet` is a table",
            ),
            ("acme = { hello = 1 }", 1, "`acme.hello` is an integer"),
        ] {
            let problem = super::set(text, "acme.hello.greet", &1.into()).unwrap_err();
            assert_eq!(problem.code.as_str(), "settings.conflict", "{text}");
            assert_eq!(problem.message, message, "{text}");
            assert_eq!(problem.line, Some(line), "{text}");
        }
        let problem = super::set("[acme]\nx", "acme.hello", &1.into()).unwrap_err();
        assert_eq!(problem.code.as_str(), "settings.invalid-file");
        assert_eq!(problem.line, Some(2));
    }
}
