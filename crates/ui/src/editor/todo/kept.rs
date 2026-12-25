//! How the person wants to see the notes, kept between two runs (N40, docs/decisions/0185): a text in the store that the
//! plugin `todo` has for the project, outside of its folder. The notes themselves are not there: they are looked for anew.
//!
//! ```toml
//! version = 1
//! by-folder = true
//! autoscroll = false
//! scope = "open"
//! filter = "Urgent"
//! ```

use toml::{Table, Value};

use super::notes::{Scope, Shown};

/// The key of the text in the store.
pub const KEY: &str = "todo";
const VERSION: i64 = 1;

/// `None`: there is nothing that this version can read. The tab is the one of `now`: the window keeps it itself.
pub fn read(text: &str, now: &Shown) -> Option<Shown> {
    let table = text.parse::<Table>().ok()?;
    if table.get("version").and_then(Value::as_integer) != Some(VERSION) {
        return None;
    }
    let is_true = |key: &str| table.get(key).and_then(Value::as_bool) == Some(true);
    let text = |key: &str| table.get(key).and_then(Value::as_str);
    let named = text("named-scope");
    Some(Shown {
        tab: now.tab,
        scope: match named {
            Some(_) => Scope::Named,
            None => text("scope").and_then(Scope::of).unwrap_or_default(),
        },
        named: named.map(str::to_owned),
        filter: text("filter").map(str::to_owned),
        by_folder: is_true("by-folder"),
        scrolls: is_true("autoscroll"),
    })
}

pub fn written(shown: &Shown) -> String {
    let mut table = Table::new();
    table.insert("version".into(), Value::Integer(VERSION));
    table.insert("by-folder".into(), Value::Boolean(shown.by_folder));
    table.insert("autoscroll".into(), Value::Boolean(shown.scrolls));
    table.insert("scope".into(), Value::String(shown.scope.id().into()));
    if let (Scope::Named, Some(name)) = (shown.scope, &shown.named) {
        table.insert("named-scope".into(), Value::String(name.clone()));
    }
    if let Some(filter) = &shown.filter {
        table.insert("filter".into(), Value::String(filter.clone()));
    }
    table.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::todo::notes::Tab;

    /// N40: what is written is read again, with the tab the window has now; a text of another version or a spoilt one is
    /// as if there was none.
    #[test]
    fn n40_how_the_notes_are_shown_is_kept() {
        let shown = Shown {
            tab: Tab::Changes,
            scope: Scope::Viewed,
            named: None,
            filter: Some("my \"own\"".into()),
            by_folder: true,
            scrolls: true,
        };
        let text = written(&shown);
        let now = Shown {
            tab: Tab::Changes,
            ..Shown::default()
        };
        assert_eq!(read(&text, &now), Some(shown));
        assert_eq!(read(&written(&now), &now), Some(now.clone()));
        assert_eq!(
            read(&text.replace("version = 1", "version = 2"), &now),
            None
        );
        assert_eq!(read("version = ", &now), None);
        let odd = "version = 1\nscope = \"moon\"\nby-folder = 3";
        assert_eq!(read(odd, &now), Some(now));
    }
}
