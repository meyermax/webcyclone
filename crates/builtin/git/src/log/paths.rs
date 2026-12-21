//! The folders and the files the filter Paths of the log offers (UI-26, docs/decisions/0151): the ones of the project
//! that git has in its index, read with `gix` on a thread of the plugin. A path is the one of the repository, from its
//! root with `/`, as the filter takes it.

use std::collections::BTreeMap;

use gix::bstr::ByteSlice as _;

use crate::repository::{Read, ReadError};

/// The folders and the files of the index under `prefix` (where the project is in the working tree, empty for its
/// root), sorted by path, each with whether it is a folder; at most `max`.
pub fn of_the_index(
    repository: &gix::Repository,
    prefix: &str,
    max: usize,
) -> Read<Vec<(String, bool)>> {
    let index = repository.index_or_empty().map_err(ReadError::of)?;
    let mut paths: BTreeMap<String, bool> = BTreeMap::new();
    for entry in index.entries() {
        let path = entry.path(&index).to_str_lossy();
        let inside = prefix.is_empty()
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'));
        if !inside {
            continue;
        }
        // The folders above it, below the root of the project.
        let mut end = 0;
        while let Some(slash) = path[end..].find('/') {
            end += slash;
            let folder = &path[..end];
            if folder.len() > prefix.len() && !paths.contains_key(folder) {
                paths.insert(folder.to_owned(), true);
            }
            end += 1;
        }
        paths.insert(path.into_owned(), false);
        if paths.len() >= max {
            break;
        }
    }
    Ok(paths.into_iter().take(max).collect())
}
