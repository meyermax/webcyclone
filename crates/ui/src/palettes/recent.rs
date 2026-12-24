//! The rows of Recent Files (NAV-7, docs/decisions/0032) and of the Switcher (UI-3): files by name, their directories
//! after it. Typing filters them and keeps their order; a closed file opens again where the caret was, an open one whose
//! file is gone is struck through as its tab is. Which files they are the editor knows (`crate::editor::history`).

use webcyclone_core::fuzzy_score;

use super::{Decor, Row, Target, matched};
use crate::editor::history::File;

/// The files that match a query, in their order.
pub fn rows(files: &[File], query: &str) -> Vec<Row> {
    let query = query.trim();
    let shown = files
        .iter()
        .filter(|file| query.is_empty() || fuzzy_score(query, &file.path).is_some());
    let rows = shown.map(|file| {
        let (directory, name) = match file.path.rsplit_once('/') {
            Some((directory, name)) => (Some(directory.to_owned()), name.to_owned()),
            None => (None, file.path.clone()),
        };
        Row {
            matches: matched(query, &name),
            label: name,
            detail: directory,
            keys: None,
            available: true,
            group: None,
            target: Target::Recent(file.clone()),
            decor: Decor {
                struck: file.is_deleted,
                ..Decor::default()
            },
        }
    });
    rows.collect()
}
