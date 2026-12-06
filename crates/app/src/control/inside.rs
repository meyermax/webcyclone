//! What of a project an agent reads (step 4 of stage 5, docs/decisions/0096): the files inside its root, by their
//! names on the main thread and by their real paths off it — a link of the project that leads out of it is outside,
//! as the core decides for plugins (`plugin_host::permissions::files`) — and how long a text is as JSON.

use std::path::{Path, PathBuf};

use webcyclone_core::ProjectPaths;

/// Whether a name the core gives is one of a file of the project: relative to its root. Reads no disk.
pub(super) fn by_name(name: &str) -> bool {
    !Path::new(name).is_absolute()
}

/// Whether the file of a name of the project is inside its root by its real path. Reads the disk: not on the main
/// thread (AR-4).
pub(super) fn by_real_path(paths: &ProjectPaths, name: &str) -> bool {
    let Ok(absolute) = paths.absolute(name) else {
        return false;
    };
    let root = paths
        .real_root()
        .map(Path::to_owned)
        .unwrap_or_else(|| real_path(paths.root()));
    by_name(name) && real_path(&absolute).starts_with(root)
}

/// The path without symbolic links: of the longest part of it that exists, with the rest as it is written — a file
/// that is not on the disk (not saved yet, or removed) is where its directory really is.
fn real_path(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return rest.iter().rev().fold(real, |path, name| path.join(name));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

/// How many bytes `text` takes as a string of JSON, its quotes too: as `serde_json` escapes it.
pub(super) fn json_length(text: &str) -> usize {
    let escaped = text.bytes().map(|byte| match byte {
        b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
        0..=0x1f => 6,
        _ => 1,
    });
    escaped.sum::<usize>() + 2
}

#[cfg(test)]
mod tests {
    /// AR-4: the length of a text as JSON is the one `serde_json` writes, for every kind of character it escapes.
    #[test]
    fn ar4_the_length_of_a_text_as_json_is_the_one_written() {
        for text in [
            "",
            "plain",
            "quote \" and \\ back",
            "\n\r\t\u{8}\u{c}",
            "\u{0}\u{1}\u{1f}\u{7f}",
            "👋 мир 𝄞",
        ] {
            let written = serde_json::to_string(text).unwrap();
            assert_eq!(super::json_length(text), written.len(), "{text:?}");
        }
    }

    /// AG-2, SEC-1: a link inside the project that leads out of it is outside by its real path; a file of the project
    /// that is not on the disk is inside where its directory is.
    #[test]
    fn ag2_sec1_a_link_that_leads_out_of_the_project_is_outside() {
        let dir = tempfile::tempdir().unwrap();
        let (project, outside) = (dir.path().join("project"), dir.path().join("outside"));
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(project.join("src/a.ts"), "a").unwrap();
        std::fs::write(outside.join("secret.ts"), "s").unwrap();
        std::os::unix::fs::symlink(&outside, project.join("out")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.ts"), project.join("src/link.ts")).unwrap();
        let paths = webcyclone_core::ProjectPaths::new(&project).unwrap();
        for (name, inside) in [
            ("src/a.ts", true),
            ("src/new.ts", true),
            ("src/new/deeper.ts", true),
            ("out/secret.ts", false),
            ("out/new.ts", false),
            ("src/link.ts", false),
        ] {
            assert_eq!(super::by_real_path(&paths, name), inside, "{name}");
        }
        let outside_name = outside.join("secret.ts");
        let outside_name = outside_name.to_str().unwrap();
        assert!(!super::by_name(outside_name));
        assert!(!super::by_real_path(&paths, outside_name));
    }
}
