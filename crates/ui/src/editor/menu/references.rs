//! What Copy Path/Reference… puts on the clipboard (E9, ED-37, UI-65, docs/decisions/0177): the path of a document from
//! the roots a person counts from, its name, its place, and the page of the place on the hosting of its repository.

use std::path::Path;

use rust_i18n::t;

/// The place of a document that is copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    /// The absolute path of the file.
    pub file: &'a Path,
    /// As the documents name it: relative to the root of the project, or absolute outside of it.
    pub name: &'a str,
    /// The root of the repository the file is in.
    pub repository: Option<&'a Path>,
    /// The line of the caret, from one.
    pub line: usize,
}

/// A way to write the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    AbsolutePath,
    FileName,
    /// From the root of the project.
    ContentRoot,
    RepositoryRoot,
    /// The path from the root of the project and the line: what Copy Reference puts.
    Reference,
}

impl Kind {
    /// In the order of the list.
    pub const ALL: [Self; 5] = [
        Self::AbsolutePath,
        Self::FileName,
        Self::ContentRoot,
        Self::RepositoryRoot,
        Self::Reference,
    ];

    /// What its row says.
    pub fn title(self) -> String {
        let title = match self {
            Self::AbsolutePath => t!("editor.menu.references.absolute_path"),
            Self::FileName => t!("editor.menu.references.file_name"),
            Self::ContentRoot => t!("editor.menu.references.content_root"),
            Self::RepositoryRoot => t!("editor.menu.references.repository_root"),
            Self::Reference => t!("editor.menu.references.reference"),
        };
        title.into_owned()
    }
}

/// The place written this way; `None` when the file is not below the root it counts from.
pub fn written(place: &Place, kind: Kind) -> Option<String> {
    let is_outside = Path::new(place.name).is_absolute();
    match kind {
        Kind::AbsolutePath => Some(place.file.to_string_lossy().into_owned()),
        Kind::FileName => Some(place.file.file_name()?.to_string_lossy().into_owned()),
        Kind::ContentRoot => (!is_outside).then(|| place.name.to_owned()),
        Kind::RepositoryRoot => {
            let path = place.file.strip_prefix(place.repository?).ok()?;
            Some(path.to_string_lossy().replace('\\', "/"))
        }
        Kind::Reference => Some(format!("{}:{}", place.name, place.line)),
    }
}

/// The root of the repository of a file: the nearest directory above it with `.git`, which is a file in a work tree of
/// its own. Reads the disk: not for the thread that draws (AR-4).
pub fn repository_of(file: &Path) -> Option<&Path> {
    let mut above = file.ancestors().skip(1);
    above.find(|directory| directory.join(".git").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(place: &Place) -> Vec<Option<String>> {
        Kind::ALL.map(|kind| written(place, kind)).to_vec()
    }

    #[test]
    fn e9_a_place_is_written_from_each_root() {
        let place = Place {
            file: Path::new("/work/repo/app/src/main.ts"),
            name: "src/main.ts",
            repository: Some(Path::new("/work/repo")),
            line: 12,
        };
        let expected = [
            "/work/repo/app/src/main.ts",
            "main.ts",
            "src/main.ts",
            "app/src/main.ts",
            "src/main.ts:12",
        ];
        assert_eq!(all(&place), expected.map(|text| Some(text.to_owned())));
    }

    #[test]
    fn e9_a_file_outside_of_the_project_has_no_path_from_it() {
        let place = Place {
            file: Path::new("/lib/a.d.ts"),
            name: "/lib/a.d.ts",
            repository: None,
            line: 1,
        };
        let expected = [
            Some("/lib/a.d.ts"),
            Some("a.d.ts"),
            None,
            None,
            Some("/lib/a.d.ts:1"),
        ];
        assert_eq!(all(&place), expected.map(|text| text.map(str::to_owned)));
    }

    #[test]
    fn e9_the_repository_is_the_nearest_one_above_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let inner = root.join("packages/inner");
        std::fs::create_dir_all(inner.join("src")).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        // A work tree of its own has a file.
        std::fs::write(inner.join(".git"), "gitdir: elsewhere\n").unwrap();
        assert_eq!(repository_of(&root.join("a.ts")), Some(root));
        assert_eq!(repository_of(&inner.join("src/b.ts")), Some(&*inner));
    }
}
