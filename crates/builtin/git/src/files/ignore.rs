//! Add to .gitignore and Add to .git/info/exclude (G6, GT-31, docs/decisions/0196): a line for each new file or directory,
//! from the directory of the file it is written to. The nearest `.gitignore` above a file is the one; where there is none,
//! git makes one in the root of the project with a patch, as the plugin has no files of its own to write. A file that is
//! there is changed as a document: with an undo where it is open.

use std::collections::BTreeMap;

use webcyclone_plugin_api::{
    documents::DocumentEdits,
    errors::ApiError,
    positions,
    text::{Range, TextEdit},
};

use super::{NOT_IGNORED, NOTHING_TO_IGNORE, add::is_in, named};
use crate::{
    Git, Wanted,
    commit::{Change, Kind, Outside},
    operations::{Operation, Told},
    repository::Location,
    run::{Access, GitRun},
};

const GITIGNORE: &str = ".gitignore";

/// Where the lines go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The `.gitignore` of the project, which everybody gets.
    Gitignore,
    /// `.git/info/exclude`, for this copy of the repository only.
    Exclude,
}

/// What to ignore for these paths of the project: a new directory as a whole, with a `/` at its end, else each new file.
fn to_ignore(changes: &[Change], outside: &Outside, paths: &[String]) -> Vec<String> {
    let new = changes
        .iter()
        .filter(|change| change.kind == Kind::Untracked)
        .map(|change| change.in_project.as_str());
    let new: Vec<&str> = new.collect();
    let mut found: Vec<String> = Vec::new();
    for path in paths {
        let path = path.trim_end_matches('/');
        let mut inside = new.iter().filter(|file| is_in(file, path)).peekable();
        let is_a_file = inside.peek().is_some_and(|file| **file == path);
        let is_new = |outer: &String| is_in(path, outer);
        let is_new = !path.is_empty() && outside.new_directories.iter().any(is_new);
        match (inside.peek().is_some(), is_new) {
            (true, true) if !is_a_file => found.push(format!("{path}/")),
            (true, _) => found.extend(inside.map(|file| (*file).to_owned())),
            // In a directory that is one row: git does not say what it is.
            (false, true) => found.push(path.to_owned()),
            (false, false) => {}
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

/// The line that ignores this path, from the directory of the file it is in. The signs of patterns in a name are signs of
/// the name; a name of two lines has no line.
fn line_for(path: &str) -> Option<String> {
    if path.contains(['\n', '\r']) {
        return None;
    }
    let mut line = String::from("/");
    for sign in path.chars() {
        if matches!(sign, '\\' | '*' | '?' | '[') {
            line.push('\\');
        }
        line.push(sign);
    }
    if line.ends_with(' ') {
        line.insert(line.len() - 1, '\\');
    }
    Some(line)
}

/// What to add to a text so that it has these lines too; `None` when it has them all.
fn missing(text: &str, lines: &[String]) -> Option<String> {
    let has = |line: &&String| text.lines().any(|there| there == line.as_str());
    let new: Vec<&str> = lines
        .iter()
        .filter(|line| !has(line))
        .map(String::as_str)
        .collect();
    let before = match text.is_empty() || text.ends_with('\n') {
        true => "",
        false => "\n",
    };
    (!new.is_empty()).then(|| format!("{before}{}\n", new.join("\n")))
}

/// The patch that makes a file of the repository with these lines.
fn new_file(path: &str, lines: &[String]) -> String {
    let count = lines.len();
    let added: Vec<String> = lines.iter().map(|line| format!("+{line}\n")).collect();
    format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{count} @@\n{}",
        added.concat()
    )
}

/// The directories above a path of the repository, the nearest first, the root of it last.
fn above(path: &str) -> impl Iterator<Item = &str> {
    fn up(directory: &str) -> Option<&str> {
        match directory.rsplit_once('/') {
            Some((above, _)) => Some(above),
            None => (!directory.is_empty()).then_some(""),
        }
    }
    let path = path.trim_end_matches('/');
    std::iter::successors(Some(path), |at| up(at)).skip(1)
}

fn joined(directory: &str, name: &str) -> String {
    match directory.is_empty() {
        true => name.to_owned(),
        false => format!("{directory}/{name}"),
    }
}

/// How the documents name a file of the repository: one out of the project by its absolute path.
fn document(location: &Location, path: &str) -> String {
    location.in_project(path).unwrap_or_else(|| {
        let path = location.workdir.join(path);
        path.to_string_lossy().into_owned()
    })
}

impl Git {
    /// The operation. The rows and the colors of the files say that it is done.
    pub(super) async fn ignore_files(
        &self,
        operation: &Operation,
        paths: &[String],
        place: Place,
    ) -> Option<Told> {
        let found = {
            let state = self.commit.lock();
            let tree = state.tree.clone().unwrap_or_default();
            to_ignore(tree.changes(), &state.outside, paths)
        };
        let Some(location) = self.location().filter(|_| !found.is_empty()) else {
            return Some(Told::new(NOTHING_TO_IGNORE).with("files", named(paths)));
        };
        // The lines of each file of git, by the directory it is in.
        let mut lines: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut known: BTreeMap<String, bool> = BTreeMap::new();
        for path in found {
            let path = joined(&location.prefix, &path);
            let directory = match place {
                Place::Exclude => String::new(),
                Place::Gitignore => self.nearest(&location, &path, &mut known).await,
            };
            let inside = path.strip_prefix(&directory).unwrap_or(&path);
            let line = line_for(inside.trim_start_matches('/'));
            lines.entry(directory).or_default().extend(line);
        }
        lines.retain(|_, lines| !lines.is_empty());
        for (directory, lines) in lines {
            let file = joined(&directory, GITIGNORE);
            let is_there = known.get(&directory) == Some(&true);
            let (document, done) = match place {
                Place::Exclude => {
                    let exclude = location.common_dir.join("info").join("exclude");
                    let exclude = exclude.to_string_lossy().into_owned();
                    (exclude.clone(), self.append(exclude, &lines).await)
                }
                Place::Gitignore if is_there => {
                    let document = document(&location, &file);
                    (document.clone(), self.append(document, &lines).await)
                }
                Place::Gitignore => {
                    let run = GitRun::new(Access::Write, ["apply", "--whitespace=nowarn", "-"])
                        .with_input(new_file(&file, &lines).into_bytes());
                    if let Err(failure) = self.run_git_as(operation, run).await {
                        return Some(self.failed(&failure, operation));
                    }
                    continue;
                }
            };
            if let Err(error) = done {
                let told = Told::new(NOT_IGNORED).with("file", document);
                return Some(told.with("reason", error.message));
            }
        }
        // Nobody watches `.git/info`.
        let _ = self.want(Wanted::STATUSES);
        None
    }

    /// The directory of the nearest `.gitignore` above a path of the repository; the root of the project without one.
    async fn nearest(
        &self,
        location: &Location,
        path: &str,
        known: &mut BTreeMap<String, bool>,
    ) -> String {
        for directory in above(path) {
            let is_there = match known.get(directory) {
                Some(is_there) => *is_there,
                None => {
                    let file = document(location, &joined(directory, GITIGNORE));
                    let is_there = self.host.documents.read(file).await.is_ok();
                    known.insert(directory.to_owned(), is_there);
                    is_there
                }
            };
            if is_there {
                return directory.to_owned();
            }
        }
        location.prefix.clone()
    }

    /// The lines at the end of a file that is there, and on the disk, where git reads it.
    async fn append(&self, document: String, lines: &[String]) -> Result<(), ApiError> {
        let documents = &self.host.documents;
        let (version, text) = match documents.text(document.clone()) {
            Some(open) => (Some(open.version), open.text),
            None => (None, documents.read(document.clone()).await?),
        };
        let Some(new_text) = missing(&text, lines) else {
            return Ok(());
        };
        let end = positions::position(&text, text.len());
        let range = Range::new(end, end);
        let edits = DocumentEdits {
            path: document.clone(),
            version,
            edits: vec![TextEdit { range, new_text }],
        };
        documents.apply(vec![edits]).await?;
        documents.save(vec![document]).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G6, GT-31: a new directory is ignored as one, a new file beside tracked ones by itself; what git tracks is not
    /// ignored by a line.
    #[test]
    fn g6_gt31_what_is_ignored_for_the_selected_rows() {
        let change = |path: &str, kind| Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        };
        let changes = [
            change("a.ts", Kind::Modified),
            change("big/", Kind::Untracked),
            change("new/deep/b.ts", Kind::Untracked),
            change("new/c.ts", Kind::Untracked),
            change("src/d.ts", Kind::Untracked),
            change("src/e.ts", Kind::Modified),
        ];
        let outside = Outside {
            ignored: Vec::new(),
            new_directories: vec!["big".into(), "new".into()],
        };
        let of = |paths: &[&str]| {
            let paths: Vec<String> = paths.iter().map(|path| (*path).into()).collect();
            to_ignore(&changes, &outside, &paths)
        };
        assert_eq!(of(&["new"]), ["new/"]);
        assert_eq!(of(&["new/deep"]), ["new/deep/"]);
        assert_eq!(of(&["new/c.ts", "new/c.ts"]), ["new/c.ts"]);
        assert_eq!(of(&["big/"]), ["big/"]);
        assert_eq!(of(&["big/one.js"]), ["big/one.js"]);
        assert_eq!(of(&["src"]), ["src/d.ts"], "not what is beside it");
        assert_eq!(of(&["a.ts", "src/e.ts", "newer"]), [""; 0]);
    }

    /// G6: the signs of patterns in a name are only signs of the name.
    #[test]
    fn g6_a_line_is_about_one_name() {
        let line = |path: &str| line_for(path);
        assert_eq!(line("src/a.ts").as_deref(), Some("/src/a.ts"));
        assert_eq!(line("new/").as_deref(), Some("/new/"));
        assert_eq!(line("#[a]*?.ts").as_deref(), Some("/#\\[a]\\*\\?.ts"));
        assert_eq!(line("a\\b").as_deref(), Some("/a\\\\b"));
        assert_eq!(line("end ").as_deref(), Some("/end\\ "));
        assert_eq!(line("two\nlines"), None);
    }

    /// G6: a line that is there is not written again, and a last line without a line break stays one.
    #[test]
    fn g6_the_lines_go_to_the_end() {
        let lines = ["/a".to_owned(), "/b".to_owned()];
        assert_eq!(missing("", &lines).as_deref(), Some("/a\n/b\n"));
        assert_eq!(missing("/x\n/a\n", &lines).as_deref(), Some("/b\n"));
        assert_eq!(missing("/x", &lines).as_deref(), Some("\n/a\n/b\n"));
        assert_eq!(missing("/b\r\n/a", &lines), None);
    }

    #[test]
    fn g6_the_directories_above_a_path() {
        let of = |path| above(path).collect::<Vec<_>>();
        assert_eq!(of("a/b/c.ts"), ["a/b", "a", ""]);
        assert_eq!(of("a/b/"), ["a", ""]);
        assert_eq!(of("c.ts"), [""]);
    }
}
