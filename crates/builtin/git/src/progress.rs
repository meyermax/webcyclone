//! The progress of a run of `git` (GIT-5): `--progress` writes it to the error output, a record after `\r`
//! while it counts and after `\n` when a phase is done, `remote: ` before the ones of the server.
//!
//! The splitting on both `\r` and `\n` is adapted from OpenIDEA (https://github.com/l0ng-ai/openidea, commit
//! 5006e1934da26a991b6369120aef39681755a997), `crates/ide-vcs/src/cli.rs` (`spawn_reader`), Copyright 2026
//! OpenIDEA contributors, licensed under the Apache License, Version 2.0. Changed: the parts come from the
//! service `processes` instead of a pipe the plugin reads, a part may end inside a record or a character, and
//! a record is parsed into its numbers instead of matched against a list of phases.

/// One record of progress: `Receiving objects:  45% (450/1000), 1.20 MiB | 2.00 MiB/s`,
/// `remote: Counting objects: 100% (4/4), done.`, `Enumerating objects: 4, done.`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Of the server: the record had `remote: ` before it.
    pub remote: bool,
    /// `Receiving objects`: data, shown as it is.
    pub phase: String,
    pub percent: Option<u8>,
    /// How many are done.
    pub count: u64,
    /// Out of how many, when `git` knows.
    pub total: Option<u64>,
    /// The phase is over.
    pub done: bool,
}

impl Progress {
    /// The record, if `line` is one; other lines of the error output, such as `Delta compression using up to 12
    /// threads` or an error, are not.
    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end();
        let (remote, line) = match line.strip_prefix("remote: ") {
            Some(rest) => (true, rest.trim_start()),
            None => (false, line),
        };
        let (phase, rest) = line.split_once(": ")?;
        let is_phase = !phase.is_empty()
            && phase.starts_with(|letter: char| letter.is_ascii_uppercase())
            && phase
                .chars()
                .all(|letter| letter.is_ascii_alphabetic() || letter == ' ');
        if !is_phase {
            return None;
        }
        let rest = rest.trim_start();
        let done = rest.ends_with(", done.") || rest.ends_with(", done");
        let first = rest.split(',').next()?.trim();
        let (percent, count, total) = match first.split_once("% (") {
            Some((percent, counts)) => {
                let percent = percent.trim().parse::<u8>().ok()?;
                let (count, total) = counts.strip_suffix(')')?.split_once('/')?;
                let total = total.parse::<u64>().ok()?;
                (Some(percent), count.parse::<u64>().ok()?, Some(total))
            }
            None => (None, first.parse::<u64>().ok()?, None),
        };
        Some(Self {
            remote,
            phase: phase.to_owned(),
            percent,
            count,
            total,
            done,
        })
    }
}

/// Cuts the error output into records as its parts come: at `\r` and at `\n`.
#[derive(Default)]
pub(crate) struct Records {
    unfinished: Vec<u8>,
}

impl Records {
    /// The records that `part` ends; what comes after the last end waits for the next part.
    pub(crate) fn take(&mut self, part: &[u8]) -> Vec<String> {
        let mut records = Vec::new();
        for &byte in part {
            if byte == b'\r' || byte == b'\n' {
                self.end(&mut records);
            } else {
                self.unfinished.push(byte);
            }
        }
        records
    }

    /// The last record, which `git` may end without a line break.
    pub(crate) fn finish(&mut self) -> Vec<String> {
        let mut records = Vec::new();
        self.end(&mut records);
        records
    }

    fn end(&mut self, records: &mut Vec<String>) {
        if self.unfinished.is_empty() {
            return;
        }
        let record = String::from_utf8_lossy(&self.unfinished);
        let record = record.trim_end();
        if !record.is_empty() {
            records.push(record.to_owned());
        }
        self.unfinished.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-5: the records of `push --progress` and of the server, `docs/plans/stage-3/evidence/
    /// step-1-git-writes.md`, 34 and 37.
    #[test]
    fn git5_a_record_of_progress_is_parsed() {
        assert_eq!(
            Progress::parse("Counting objects:  25% (1/4)"),
            Some(Progress {
                remote: false,
                phase: "Counting objects".into(),
                percent: Some(25),
                count: 1,
                total: Some(4),
                done: false,
            })
        );
        assert_eq!(
            Progress::parse("remote: Counting objects: 100% (4/4), done.        "),
            Some(Progress {
                remote: true,
                phase: "Counting objects".into(),
                percent: Some(100),
                count: 4,
                total: Some(4),
                done: true,
            })
        );
        let writing = "Writing objects: 100% (3/3), 332 bytes | 332.00 KiB/s, done.";
        let writing = Progress::parse(writing).unwrap();
        assert_eq!(
            (writing.count, writing.total, writing.done),
            (3, Some(3), true)
        );
        let enumerating = Progress::parse("remote: Enumerating objects: 2512, done.").unwrap();
        assert_eq!(
            (enumerating.percent, enumerating.count, enumerating.total),
            (None, 2512, None)
        );
        let receiving = "Receiving objects:  45% (450/1000), 1.20 MiB | 2.00 MiB/s";
        assert_eq!(Progress::parse(receiving).unwrap().percent, Some(45));
        for other in [
            "Delta compression using up to 12 threads",
            "Total 3 (delta 0), reused 0 (delta 0), pack-reused 0 (from 0)",
            "error: failed to push some refs to '/tmp/origin.git'",
            "fatal: Could not read from remote repository.",
            "hint: Updates were rejected because the remote contains work that you do not",
            "To /tmp/origin.git",
            "",
        ] {
            assert_eq!(Progress::parse(other), None, "{other}");
        }
    }

    /// GIT-5: records end at `\r` and at `\n`, also when a part of the output ends inside one or inside a
    /// character.
    #[test]
    fn git5_the_error_output_is_cut_into_records() {
        let mut records = Records::default();
        let output = "remote: Counting objects:  50% (1/2)        \rremote: Counting objects: 100% (2/2), \
                      done.        \nОшибка: всё\n";
        let bytes = output.as_bytes();
        let mut got = Vec::new();
        // Parts of three bytes: some end inside the Cyrillic letters.
        for part in bytes.chunks(3) {
            got.extend(records.take(part));
        }
        got.extend(records.finish());
        assert_eq!(
            got,
            [
                "remote: Counting objects:  50% (1/2)",
                "remote: Counting objects: 100% (2/2), done.",
                "Ошибка: всё",
            ]
        );
        assert_eq!(records.take(b"last without an end"), Vec::<String>::new());
        assert_eq!(records.finish(), ["last without an end"]);
    }
}
