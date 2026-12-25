//! `webcyclone merge OURS THEIRS [BASE] RESULT` of a terminal (U49, UI-176, docs/decisions/0190). git puts both sides of
//! each conflict into the result between its marks, and that file is what the person mends. A result that is empty or
//! not there yet is made as git makes it, by `git merge-file`.

use std::{
    ffi::OsStr,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

use rust_i18n::t;
use webcyclone_core::writes;

/// The marks of git at the start of a line, around the two sides.
const MARKS: [&[u8]; 2] = [b"<<<<<<< ", b">>>>>>> "];

/// The code of `git merge-file` that says of an error; a smaller one is the number of the conflicts.
const ERROR: i32 = 128;

#[derive(Debug, PartialEq, Eq)]
pub struct Merge {
    pub ours: PathBuf,
    pub theirs: PathBuf,
    /// `None`: the sides have nothing in common.
    pub base: Option<PathBuf>,
    pub result: String,
}

impl Merge {
    /// Makes the result, unless there is one.
    pub fn prepare(&self) -> Result<(), String> {
        if std::fs::metadata(&self.result).is_ok_and(|result| result.len() > 0) {
            return Ok(());
        }
        let failed =
            |reason: String| t!("terminal_command.not_merged", reason = reason).into_owned();
        let name = |path: &Path| path.file_name().unwrap_or(OsStr::new("")).to_owned();
        let base = self.base.as_deref().unwrap_or(Path::new("/dev/null"));
        let mut git = Command::new("git");
        git.args(["merge-file", "-p"]);
        for side in [&self.ours, base, &self.theirs] {
            git.arg("-L").arg(name(side));
        }
        let merged = git.arg(&self.ours).arg(base).arg(&self.theirs).output();
        let merged = merged.map_err(|error| failed(error.to_string()))?;
        if merged.status.code().is_none_or(|code| code >= ERROR) {
            return Err(failed(
                String::from_utf8_lossy(&merged.stderr).trim().into(),
            ));
        }
        let written = writes::create(Path::new(&self.result))
            .and_then(|mut result| result.write_all(&merged.stdout));
        written.map_err(|error| failed(error.to_string()))
    }

    /// Whether git itself keeps a conflict of the result, as it does while `git mergetool` runs the command: then the
    /// window of a merge has both sides and their base out of the index.
    pub fn is_in_conflict(&self) -> bool {
        let result = Path::new(&self.result);
        let (Some(folder), Some(name)) = (result.parent(), result.file_name()) else {
            return false;
        };
        let mut git = Command::new("git");
        git.current_dir(folder)
            .args(["ls-files", "--unmerged", "-z", "--"])
            .arg(name);
        git.output()
            .is_ok_and(|listed| listed.status.success() && !listed.stdout.is_empty())
    }

    /// The line of the first mark of a conflict in the result, from one.
    pub fn first_conflict(&self) -> Option<u32> {
        let result = std::fs::read(&self.result).ok()?;
        let mut lines = result.split(|byte| *byte == b'\n');
        let line = lines.position(|line| MARKS.iter().any(|mark| line.starts_with(mark)))?;
        u32::try_from(line + 1).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(dir: &Path, base: bool) -> Merge {
        Merge {
            ours: dir.join("ours.ts"),
            theirs: dir.join("theirs.ts"),
            base: base.then(|| dir.join("base.ts")),
            result: dir.join("out.ts").to_str().unwrap().into(),
        }
    }

    fn written(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        dir
    }

    /// U49, UI-176: a result that is not there, or is empty, is made of the sides and their base: what does not clash is
    /// merged, what does stands between the marks of git.
    #[test]
    fn u49_ui176_the_result_is_made_of_the_sides() {
        let dir = written(&[
            ("base.ts", "one\ntwo\nthree\nfour\nfive\n"),
            ("ours.ts", "ONE\ntwo\nthree\nfour\nFIVE\n"),
            ("theirs.ts", "one\ntwo\nthree\nfour\nfifth\n"),
        ]);
        let merge = merge(dir.path(), true);
        assert_eq!(merge.first_conflict(), None, "there is no result");
        merge.prepare().unwrap();
        let expected =
            "ONE\ntwo\nthree\nfour\n<<<<<<< ours.ts\nFIVE\n=======\nfifth\n>>>>>>> theirs.ts\n";
        assert_eq!(std::fs::read_to_string(&merge.result).unwrap(), expected);
        assert_eq!(merge.first_conflict(), Some(5));

        std::fs::write(
            dir.path().join("theirs.ts"),
            "one\ntwo\nthree\nfour\nfive\n",
        )
        .unwrap();
        std::fs::write(&merge.result, "").unwrap();
        merge.prepare().unwrap();
        let ours = "ONE\ntwo\nthree\nfour\nFIVE\n";
        assert_eq!(std::fs::read_to_string(&merge.result).unwrap(), ours);
        assert_eq!(merge.first_conflict(), None);
    }

    /// U49, G21: git keeps a conflict of the result only in its own repository, for the file that it could not merge.
    #[test]
    fn u49_g21_whether_git_keeps_the_conflict() {
        let dir = written(&[("out.ts", "one\n"), ("same.ts", "one\n")]);
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            git.current_dir(dir.path()).env("HOME", dir.path());
            git.env("GIT_CONFIG_NOSYSTEM", "1");
            let identity = ["-c", "user.name=Anna", "-c", "user.email=anna@example.org"];
            git.args(identity).args(args).output().unwrap()
        };
        let mut merge = merge(dir.path(), false);
        assert!(!merge.is_in_conflict(), "no repository");
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "first"]);
        git(&["switch", "-q", "-c", "topic"]);
        for (branch, text) in [("topic", "two\n"), ("main", "three\n")] {
            git(&["switch", "-q", branch]);
            std::fs::write(dir.path().join("out.ts"), text).unwrap();
            git(&["commit", "-q", "-am", branch]);
        }
        assert!(!merge.is_in_conflict());
        assert!(!git(&["merge", "-q", "topic"]).status.success());
        assert!(merge.is_in_conflict());
        merge.result = dir.path().join("same.ts").to_str().unwrap().into();
        assert!(!merge.is_in_conflict());
    }

    /// U49: the sides of a file that both of them added have no base.
    #[test]
    fn u49_a_merge_may_have_no_base() {
        let dir = written(&[("ours.ts", "one\n"), ("theirs.ts", "two\n")]);
        let merge = merge(dir.path(), false);
        merge.prepare().unwrap();
        let expected = "<<<<<<< ours.ts\none\n=======\ntwo\n>>>>>>> theirs.ts\n";
        assert_eq!(std::fs::read_to_string(&merge.result).unwrap(), expected);
    }

    /// U49: the result that git has made already, or the person has begun, stays as it is; a mark that is left, also the
    /// second one alone, is a conflict, and a line that only has such a sign is none.
    #[test]
    fn u49_a_result_that_is_there_stays() {
        let mine = "a <<<<<<< b\n=======\n>>>>>>> theirs.ts\n";
        let dir = written(&[
            ("ours.ts", "one\n"),
            ("theirs.ts", "two\n"),
            ("out.ts", mine),
        ]);
        let merge = merge(dir.path(), false);
        merge.prepare().unwrap();
        assert_eq!(std::fs::read_to_string(&merge.result).unwrap(), mine);
        assert_eq!(merge.first_conflict(), Some(3));
        std::fs::write(&merge.result, "a <<<<<<< b\n=======\n<<<<<<<<\n").unwrap();
        assert_eq!(merge.first_conflict(), None);
    }

    /// U49: what git cannot merge is said with its reason, and no result is made.
    #[test]
    fn u49_a_merge_that_failed_is_told() {
        let dir = written(&[("ours.ts", "one\n")]);
        let merge = merge(dir.path(), false);
        let reason = merge.prepare().unwrap_err();
        assert!(reason.contains("theirs.ts"), "{reason}");
        assert!(!Path::new(&merge.result).exists());

        let dir = written(&[("ours.ts", "one\n"), ("theirs.ts", "two\n")]);
        let merge = Merge {
            result: dir.path().join("none/out.ts").to_str().unwrap().into(),
            ..self::merge(dir.path(), false)
        };
        assert!(merge.prepare().is_err());
    }
}
