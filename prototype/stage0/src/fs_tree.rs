//! Reads a project directory into a sorted in-memory tree for the Project panel.
//!
//! Pure filesystem code with no UI types, so it runs on a background thread
//! and never blocks input or a frame (AR-4).

use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
};

/// Directory names that are never descended into.
const SKIPPED_DIRS: &[&str] = &[".git", "node_modules", "target", ".DS_Store"];

/// Upper bound on entries read in one scan, so a huge tree cannot stall the scan.
pub const DEFAULT_MAX_ENTRIES: usize = 50_000;

/// One file or directory of the project tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsNode {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub children: Vec<FsNode>,
}

/// Result of a scan: the tree and whether the entry limit cut it short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub root: FsNode,
    pub truncated: bool,
}

/// Scans `root` recursively. Directories come first, then files, each group
/// sorted by name without regard to case. Unreadable subdirectories are
/// skipped; an unreadable `root` is an error.
pub fn scan(root: &Path, max_entries: usize) -> io::Result<Scan> {
    let mut budget = max_entries;
    let children = read_children(root, &mut budget, true)?;
    let name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    Ok(Scan {
        root: FsNode {
            path: root.to_path_buf(),
            name,
            is_dir: true,
            children,
        },
        truncated: budget == 0,
    })
}

fn read_children(dir: &Path, budget: &mut usize, is_root: bool) -> io::Result<Vec<FsNode>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if is_root => return Err(error),
        Err(_) => return Ok(Vec::new()),
    };

    let mut nodes = Vec::new();
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if SKIPPED_DIRS.contains(&name.as_str()) {
            continue;
        }
        // `file_type` does not follow symlinks, so a link cycle cannot recurse forever.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        *budget -= 1;
        let path = entry.path();
        let is_dir = file_type.is_dir();
        let children = if is_dir {
            read_children(&path, budget, false)?
        } else {
            Vec::new()
        };
        nodes.push(FsNode {
            path,
            name,
            is_dir,
            children,
        });
    }

    nodes.sort_by(compare_nodes);
    Ok(nodes)
}

fn compare_nodes(a: &FsNode, b: &FsNode) -> Ordering {
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.name.cmp(&b.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"").unwrap();
    }

    fn names(nodes: &[FsNode]) -> Vec<&str> {
        nodes.iter().map(|node| node.name.as_str()).collect()
    }

    #[test]
    fn project_tree_lists_directories_first_then_files_ignoring_case() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("zeta.ts"));
        touch(&dir.path().join("Alpha.ts"));
        touch(&dir.path().join("beta.ts"));
        touch(&dir.path().join("src/index.ts"));
        touch(&dir.path().join("Docs/readme.md"));

        let scan = scan(dir.path(), DEFAULT_MAX_ENTRIES).unwrap();

        assert_eq!(
            names(&scan.root.children),
            ["Docs", "src", "Alpha.ts", "beta.ts", "zeta.ts"]
        );
        assert!(!scan.truncated);
        let src = &scan.root.children[1];
        assert!(src.is_dir);
        assert_eq!(names(&src.children), ["index.ts"]);
    }

    #[test]
    fn project_tree_skips_vcs_and_dependency_directories() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join(".git/HEAD"));
        touch(&dir.path().join("node_modules/pkg/index.js"));
        touch(&dir.path().join("target/debug/app"));
        touch(&dir.path().join("src/main.ts"));

        let scan = scan(dir.path(), DEFAULT_MAX_ENTRIES).unwrap();

        assert_eq!(names(&scan.root.children), ["src"]);
    }

    #[test]
    fn project_tree_stops_at_the_entry_limit_and_reports_it() {
        let dir = tempfile::tempdir().unwrap();
        for ix in 0..10 {
            touch(&dir.path().join(format!("file{ix}.ts")));
        }

        let scan = scan(dir.path(), 4).unwrap();

        assert_eq!(scan.root.children.len(), 4);
        assert!(scan.truncated);
    }

    #[test]
    fn project_tree_reports_a_missing_root_as_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(scan(&dir.path().join("missing"), DEFAULT_MAX_ENTRIES).is_err());
    }
}
