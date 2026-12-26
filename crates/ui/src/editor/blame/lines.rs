//! What the provider of version control said of the lines of a base (GIT-6): the runs of lines of one commit, and what is
//! written of a commit.

use std::collections::HashMap;

use rune::LocalTime;
use rust_i18n::t;
use webcyclone_core::api::vcs::Annotation;
use webcyclone_view_api::dates::{self, DateFormat};

use super::{inline::Part, shows::Shows};

/// Who last changed the lines of a base.
#[derive(Debug, Default, PartialEq)]
pub struct Blamed {
    /// The runs in the order of the lines; they do not overlap.
    runs: Vec<Run>,
    commits: Vec<Commit>,
}

#[derive(Debug, PartialEq, Eq)]
struct Run {
    first: usize,
    /// The line after the last one.
    end: usize,
    /// Which of the commits.
    commit: usize,
}

/// One commit that changed a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub revision: String,
    pub author: String,
    /// Which of the authors of the file it is, from the first one that comes.
    pub by: usize,
    /// `25.12.2026` or as the person chose (`ui.date-format`), in their time zone.
    pub date: String,
    /// `14:05`.
    pub time: String,
    pub summary: String,
    /// How new it is among the commits of the file: 0 is the oldest, 1 the newest.
    pub newness: f32,
}

impl Blamed {
    pub fn of(annotations: Vec<Annotation>) -> Self {
        let mut times: Vec<i64> = annotations.iter().map(|one| one.time).collect();
        times.sort_unstable();
        times.dedup();
        let mut known: HashMap<String, usize> = HashMap::new();
        let mut authors: HashMap<String, usize> = HashMap::new();
        let mut blamed = Self::default();
        let format = dates::chosen().unwrap_or(DateFormat::Dots);
        for one in annotations {
            let (first, end) = (one.lines.start.line as usize, one.lines.end.line as usize);
            let commit = *known.entry(one.revision.clone()).or_insert_with(|| {
                let place = times.partition_point(|time| *time < one.time);
                let newness = match times.len() {
                    // The only one is as new as it gets.
                    0 | 1 => 1.,
                    count => place as f32 / (count - 1) as f32,
                };
                let at = LocalTime::at(one.time.saturating_mul(1000));
                let next = authors.len();
                let by = *authors.entry(one.author.clone()).or_insert(next);
                blamed.commits.push(Commit {
                    revision: one.revision,
                    author: one.author,
                    by,
                    date: format.day((at.year, at.month, at.day)),
                    time: format.time(at.hour, at.minute),
                    summary: one.summary,
                    newness,
                });
                blamed.commits.len() - 1
            });
            blamed.runs.push(Run { first, end, commit });
        }
        blamed.runs.sort_by_key(|run| run.first);
        blamed
    }

    /// The commit that last changed a line of the base.
    pub fn at(&self, line: usize) -> Option<&Commit> {
        let after = self.runs.partition_point(|run| run.first <= line);
        let run = &self.runs[after.checked_sub(1)?];
        (line < run.end).then(|| &self.commits[run.commit])
    }

    /// The authors of a range of lines, the one of the most lines first.
    pub fn authors(&self, lines: std::ops::Range<usize>) -> Vec<&str> {
        let from = self.runs.partition_point(|run| run.end <= lines.start);
        let there = self.runs[from..]
            .iter()
            .take_while(|run| run.first < lines.end);
        let mut counted: Vec<(&str, usize)> = Vec::new();
        for run in there {
            let count = run.end.min(lines.end) - run.first.max(lines.start);
            let author = self.commits[run.commit].author.as_str();
            match counted.iter_mut().find(|(known, _)| *known == author) {
                Some((_, all)) => *all += count,
                None => counted.push((author, count)),
            }
        }
        counted.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counted.into_iter().map(|(author, _)| author).collect()
    }

    /// How many letters the widest line of the column has.
    pub fn widest(&self, shows: Shows) -> usize {
        let commits = self.commits.iter();
        let widths = commits.map(|commit| commit.short(shows).chars().count());
        widths.max().unwrap_or(0)
    }
}

impl Commit {
    /// `25.12.2026 Anna Petrova`, for the column.
    pub fn short(&self, shows: Shows) -> String {
        shows.words(&self.revision, &self.date, &self.author)
    }

    /// `Anna Petrova, 25.12.2026 14:05 • The first line of the message`, after the end of the line.
    pub fn inline(&self) -> String {
        let parts = self.inline_parts().into_iter();
        parts.map(|(_, words)| words).collect()
    }

    /// The same by its parts, which have colors of their own.
    pub fn inline_parts(&self) -> Vec<(Part, String)> {
        let mut parts = vec![
            (Part::Author, self.author.clone()),
            (Part::Between, ", ".to_owned()),
            (Part::When, format!("{} {}", self.date, self.time)),
        ];
        if !self.summary.is_empty() {
            parts.push((Part::Between, " • ".to_owned()));
            parts.push((Part::Summary, self.summary.clone()));
        }
        parts
    }

    /// The tooltip: the message, the author with the time, the revision.
    pub fn tooltip(&self) -> String {
        let when = format!("{} {}", self.date, self.time);
        let by = t!("editor.blame.by", author = self.author, when = when);
        format!("{}\n\n{by}\n{}", self.summary, self.revision)
    }
}
