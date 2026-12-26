//! How the breakpoints are kept between two runs (R8, docs/decisions/0203): a text in the store that the plugin has for the
//! project, outside of its folder, as the bookmarks are (`editor::bookmarks::kept`).
//!
//! ```toml
//! version = 1
//! breakpoint = [{ path = "src/a.ts", line = 3, condition = "id > 5", off = true }]
//! watch = [{ expression = "cart.total" }, { expression = "id", path = "src/a.ts", line = 3 }]
//! ```
//!
//! What is as in a new breakpoint is not there. A file from elsewhere, such as a library, is not there either.

use toml::{Table, Value};

use super::{
    model::{Breakpoint, Breakpoints, LIMIT},
    watches::Watch,
};
use crate::editor::history::is_of_the_project;

/// The key of the text in the store.
pub const KEY: &str = "breakpoints";
const VERSION: i64 = 1;

/// What the store had.
#[derive(Debug)]
pub enum Kept {
    /// Nothing, or nothing that can be read.
    Nothing,
    Read(Breakpoints),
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
    let tables = |key: &str| {
        let all = table.get(key).and_then(Value::as_array);
        all.into_iter().flatten().filter_map(Value::as_table)
    };
    let all = tables("breakpoint").filter_map(breakpoint).take(LIMIT);
    let mut breakpoints = Breakpoints::of(all);
    for (expression, at) in tables("watch").filter_map(watch) {
        breakpoints.watches.add(&expression, at);
    }
    Kept::Read(breakpoints)
}

/// The place of a table: a file of the project and a line.
fn place(table: &Table) -> Option<(String, u32)> {
    let path = table.get("path")?.as_str()?;
    let line = u32::try_from(table.get("line")?.as_integer()?).ok()?;
    is_of_the_project(path).then(|| (path.to_owned(), line))
}

fn watch(table: &Table) -> Option<(String, Option<(String, u32)>)> {
    let expression = table.get("expression")?.as_str()?;
    Some((expression.to_owned(), place(table)))
}

fn written_watch(watch: &Watch) -> Value {
    let mut table = Table::new();
    let expression = Value::String(watch.expression.clone());
    table.insert("expression".into(), expression);
    let at = watch.at.as_ref();
    if let Some((path, line)) = at.filter(|(path, _)| is_of_the_project(path)) {
        table.insert("path".into(), Value::String(path.clone()));
        table.insert("line".into(), Value::Integer((*line).into()));
    }
    Value::Table(table)
}

fn breakpoint(table: &Table) -> Option<Breakpoint> {
    let text = |key: &str| {
        let text = table.get(key).and_then(Value::as_str);
        text.unwrap_or_default().to_owned()
    };
    let is = |key: &str| table.get(key).and_then(Value::as_bool) == Some(true);
    let (path, line) = place(table)?;
    let column = table.get("column").and_then(Value::as_integer);
    Some(Breakpoint {
        column: column.and_then(|column| u32::try_from(column).ok()),
        is_on: !is("off"),
        suspends: !is("goes-on"),
        condition: text("condition"),
        says_hit: is("says-hit"),
        says_stack: is("says-stack"),
        expression: text("expression"),
        is_once: is("once"),
        ..Breakpoint::new(&path, line)
    })
}

pub fn written(breakpoints: &Breakpoints) -> String {
    let all = breakpoints.all().iter();
    let all = all.filter(|breakpoint| is_of_the_project(&breakpoint.path));
    let all = all.map(|breakpoint| {
        let mut table = Table::new();
        table.insert("path".into(), Value::String(breakpoint.path.clone()));
        table.insert("line".into(), Value::Integer(breakpoint.line.into()));
        if let Some(column) = breakpoint.column {
            table.insert("column".into(), Value::Integer(column.into()));
        }
        for (key, is_so) in [
            ("off", !breakpoint.is_on),
            ("goes-on", !breakpoint.suspends),
            ("says-hit", breakpoint.says_hit),
            ("says-stack", breakpoint.says_stack),
            ("once", breakpoint.is_once),
        ] {
            if is_so {
                table.insert(key.into(), Value::Boolean(true));
            }
        }
        for (key, text) in [
            ("condition", &breakpoint.condition),
            ("expression", &breakpoint.expression),
        ] {
            if !text.is_empty() {
                table.insert(key.into(), Value::String(text.clone()));
            }
        }
        Value::Table(table)
    });
    let mut table = Table::new();
    table.insert("breakpoint".into(), Value::Array(all.collect()));
    let watches = breakpoints.watches.all().iter().map(written_watch);
    table.insert("watch".into(), Value::Array(watches.collect()));
    table.insert("version".into(), Value::Integer(VERSION));
    table.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R8: what is written is read again, every part of it; a file from elsewhere is not kept.
    #[test]
    fn r8_the_breakpoints_are_kept() {
        let whole = Breakpoint {
            is_on: false,
            condition: "id > \"5\"".into(),
            says_hit: true,
            says_stack: true,
            is_once: true,
            column: Some(12),
            ..Breakpoint::logging("src/a.ts", 3, "cart")
        };
        let plain = Breakpoint::new("b.ts", 0);
        let elsewhere = Breakpoint::new("/lib/i.js", 1);
        let mut breakpoints = Breakpoints::of([whole, plain, elsewhere]);
        breakpoints.watches.add("a[\"b\"]", None);
        breakpoints.watches.add("id", Some(("src/a.ts".into(), 3)));
        let text = written(&breakpoints);
        assert!(!text.contains("/lib"), "{text}");
        let Kept::Read(read) = read(Some(&text)) else {
            panic!("{text}");
        };
        assert_eq!(read.all(), &breakpoints.all()[..2]);
        assert_eq!(read.watches.all(), breakpoints.watches.all());
    }

    /// R8: a spoilt text gives nothing, a spoilt entry is left out, a newer text is not written over.
    #[test]
    fn r8_a_spoilt_text_stops_nothing() {
        for spoilt in [None, Some(""), Some("version = "), Some("breakpoint = []")] {
            assert!(matches!(read(spoilt), Kept::Nothing), "{spoilt:?}");
        }
        assert!(matches!(read(Some("version = 2")), Kept::Newer));
        let text = r#"
            version = 1
            breakpoint = [
                { path = "a.ts", line = -1 },
                { path = "../b.ts", line = 1 },
                { path = "c.ts" },
                "d.ts",
                { path = "e.ts", line = 5, condition = 7 },
                { path = "e.ts", line = 5 },
            ]
        "#;
        let Kept::Read(read) = read(Some(text)) else {
            panic!("the good one");
        };
        assert_eq!(read.all().len(), 1);
        assert_eq!(
            (read.all()[0].path.as_str(), read.all()[0].line),
            ("e.ts", 5)
        );
    }
}
