//! The new files of a status, folded (G6, GT-30, docs/decisions/0196). The walk gives every one of them; the window
//! Project has one color for a directory where git tracks nothing, and the window Commit a flag for each file, but one row
//! for a directory with more files than a person looks through, such as `node_modules` that nobody ignores yet.

/// A directory with more new files than this is looked into, and shown as one row when it is a wide one.
const MOST: usize = 1_000;
/// A directory with more entries of its own than this is a wide one.
const WIDE: usize = 200;
/// How many rows the new files have in all, about.
const ROWS: usize = 5_000;

/// The new files of the project.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct New {
    /// The outermost directories where git tracks nothing, without a `/` at the end.
    pub(crate) directories: Vec<String>,
    /// The files that are in none of them.
    pub(crate) loose: Vec<String>,
    /// What the window Commit shows: the files, and with a `/` at the end a directory that is one row.
    pub(crate) shown: Vec<String>,
}

/// The paths of the repository, in the order of their bytes, all of them after the first `base` bytes: the project may be
/// in a directory of the repository. `has_tracked` says whether git tracks something in a directory, which ends with `/`.
pub(crate) fn fold(files: &[&str], base: usize, has_tracked: &dyn Fn(&str) -> bool) -> New {
    let mut new = New::default();
    let mut left = ROWS;
    new.look(files, base, has_tracked, &mut left);
    new
}

/// An entry of a directory: a file, or a directory with the files in it.
enum Entry<'a> {
    File(&'a str),
    Directory(&'a str, &'a [&'a str]),
}

/// The entries of the directory that the first `base` bytes of the paths name.
fn entries<'a>(files: &'a [&'a str], base: usize) -> impl Iterator<Item = Entry<'a>> {
    let mut rest = files;
    std::iter::from_fn(move || {
        let path = *rest.first()?;
        let Some(end) = path[base..].find('/') else {
            rest = &rest[1..];
            return Some(Entry::File(path));
        };
        let directory = &path[..=base + end];
        let (inside, after) = rest.split_at(rest.partition_point(|file| {
            // The paths are in order: the ones of the directory are together.
            file.starts_with(directory)
        }));
        rest = after;
        Some(Entry::Directory(directory, inside))
    })
}

impl New {
    fn look(
        &mut self,
        files: &[&str],
        base: usize,
        has_tracked: &dyn Fn(&str) -> bool,
        left: &mut usize,
    ) {
        for entry in entries(files, base) {
            match entry {
                Entry::File(path) => {
                    self.loose.push(path.to_owned());
                    self.shown.push(path.to_owned());
                }
                Entry::Directory(directory, inside) if has_tracked(directory) => {
                    self.look(inside, directory.len(), has_tracked, left);
                }
                Entry::Directory(directory, inside) => {
                    let name = &directory[..directory.len() - 1];
                    self.directories.push(name.to_owned());
                    self.show(directory, inside, left);
                }
            }
        }
    }

    /// The rows of a directory where everything is new.
    fn show(&mut self, directory: &str, inside: &[&str], left: &mut usize) {
        if inside.len() <= MOST.min(*left) {
            *left -= inside.len();
            self.shown.extend(inside.iter().map(|path| (*path).into()));
            return;
        }
        let count = entries(inside, directory.len()).take(WIDE + 1).count();
        if count > WIDE.min(*left) {
            *left = left.saturating_sub(1);
            self.shown.push(directory.to_owned());
            return;
        }
        for entry in entries(inside, directory.len()) {
            match entry {
                Entry::File(path) => {
                    *left = left.saturating_sub(1);
                    self.shown.push(path.to_owned());
                }
                Entry::Directory(directory, inside) => self.show(directory, inside, left),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(files: &[&str], base: usize, tracked: &[&str]) -> New {
        let mut files = files.to_vec();
        files.sort_unstable();
        fold(&files, base, &|directory| {
            tracked.iter().any(|file| file.starts_with(directory))
        })
    }

    /// G6, GT-30: every file of a new directory is shown; the outermost directory without a tracked file has the color. A
    /// name that only begins as another one is another directory.
    #[test]
    fn g6_gt30_a_new_directory_is_shown_by_its_files() {
        let files = [
            "a.ts",
            "new/b.ts",
            "new/deep/c.ts",
            "new-er/d.ts",
            "src/e.ts",
            "src/inner/f.ts",
        ];
        let new = folded(&files, 0, &["src/old.ts"]);
        assert_eq!(new.directories, ["new-er", "new", "src/inner"]);
        assert_eq!(new.loose, ["a.ts", "src/e.ts"]);
        let mut shown = new.shown;
        shown.sort_unstable();
        let mut files = files.to_vec();
        files.sort_unstable();
        assert_eq!(shown, files);
    }

    /// G6: the project is in a directory of the repository: that directory is not a new one, though git tracks nothing in
    /// it.
    #[test]
    fn g6_the_directory_of_the_project_is_not_a_new_one() {
        let new = folded(&["app/a.ts", "app/new/b.ts"], "app/".len(), &[]);
        assert_eq!(new.directories, ["app/new"]);
        assert_eq!(new.loose, ["app/a.ts"]);
    }

    /// G6: a wide directory with very many files is one row, and what is beside it is shown by its files; a nested
    /// repository is one row as it comes.
    #[test]
    fn g6_a_wide_directory_with_many_files_is_one_row() {
        let packages: Vec<String> = (0..WIDE + 1)
            .flat_map(|package| (0..6).map(move |file| format!("app/modules/p{package}/{file}.js")))
            .collect();
        assert!(packages.len() > MOST);
        let mut files: Vec<&str> = packages.iter().map(String::as_str).collect();
        files.extend(["app/main.ts", "app/src/b.ts", "nested/"]);
        let new = folded(&files, 0, &[]);
        assert_eq!(new.directories, ["app", "nested"]);
        assert_eq!(
            new.shown,
            ["app/main.ts", "app/modules/", "app/src/b.ts", "nested/"]
        );
    }

    /// G6: the rows have an end, whatever is there.
    #[test]
    fn g6_the_rows_of_the_new_files_have_an_end() {
        let files: Vec<String> = (0..20)
            .flat_map(|top| (0..MOST).map(move |file| format!("d{top}/{file}.js")))
            .collect();
        let new = folded(
            &files.iter().map(String::as_str).collect::<Vec<_>>(),
            0,
            &[],
        );
        assert_eq!(new.directories.len(), 20);
        assert_eq!(new.shown.len(), ROWS + 15);
    }
}
