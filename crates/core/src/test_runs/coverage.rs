//! Which lines the tests went through (R25, docs/decisions/0204): the reports of Istanbul (`coverage-final.json` of Jest,
//! Vitest and nyc) and of Node.js (`lcov.info`), as how often each line ran.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

/// How often a line ran, and whether a branch of it did not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hits {
    pub count: u64,
    pub is_partial: bool,
}

/// The lines of a file that have code, from zero.
pub type Lines = BTreeMap<u32, Hits>;

/// The files by their absolute paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage(pub BTreeMap<PathBuf, Lines>);

impl Coverage {
    /// Reads the report in a folder of a run. `directory`: where the run was, for the paths that begin there. `None`: there
    /// is no report. It waits for the disk.
    pub fn read(folder: &Path, directory: &Path) -> Option<Self> {
        if let Ok(json) = fs::read(folder.join("coverage-final.json")) {
            return Self::of_istanbul(&json);
        }
        let lcov = fs::read_to_string(folder.join("lcov.info")).ok()?;
        Some(Self::of_lcov(&lcov, directory))
    }

    fn of_istanbul(json: &[u8]) -> Option<Self> {
        let files: Value = serde_json::from_slice(json).ok()?;
        let mut coverage = Self::default();
        for (path, file) in files.as_object()? {
            // The older ones have the data one step deeper.
            let file = file.get("data").unwrap_or(file);
            coverage.0.insert(PathBuf::from(path), lines_of(file));
        }
        Some(coverage)
    }

    fn of_lcov(text: &str, directory: &Path) -> Self {
        let mut coverage = Self::default();
        let mut file: Option<&mut Lines> = None;
        for line in text.lines() {
            let Some((name, value)) = line.split_once(':') else {
                if line.trim() == "end_of_record" {
                    file = None;
                }
                continue;
            };
            if name == "SF" {
                file = Some(coverage.0.entry(directory.join(value)).or_default());
                continue;
            }
            let Some(lines) = &mut file else {
                continue;
            };
            let mut numbers = value.split(',');
            let mut next = || numbers.next();
            let Some(line) = next().and_then(|line| line.parse::<u32>().ok()) else {
                continue;
            };
            let Some(line) = line.checked_sub(1) else {
                continue;
            };
            match name {
                "DA" => {
                    let count = next().and_then(|count| count.parse().ok()).unwrap_or(0);
                    lines.entry(line).or_default().count = count;
                }
                // `BRDA:line,block,branch,taken`.
                "BRDA" => {
                    let is_missed = matches!(numbers.nth(2), Some("0" | "-"));
                    lines.entry(line).or_default().is_partial |= is_missed;
                }
                _ => {}
            }
        }
        coverage
    }

    /// How many of the lines with code ran, of a hundred; `None`: no line has code.
    pub fn percent(&self) -> Option<usize> {
        let lines = || self.0.values().flat_map(BTreeMap::values);
        let ran = lines().filter(|hits| hits.count > 0).count();
        (ran * 100).checked_div(lines().count())
    }
}

fn line_of(place: &Value) -> Option<u32> {
    let line = place.get("start")?.get("line")?.as_u64()?;
    u32::try_from(line).ok()?.checked_sub(1)
}

/// The lines of a file of Istanbul: a line has the most of the statements that begin in it.
fn lines_of(file: &Value) -> Lines {
    let mut lines = Lines::new();
    let each = |map: &str, counts: &str| {
        let map = file
            .get(map)
            .and_then(Value::as_object)
            .into_iter()
            .flatten();
        let pairs = map.filter_map(move |(id, place)| Some((place, file.get(counts)?.get(id)?)));
        pairs.collect::<Vec<_>>()
    };
    for (place, count) in each("statementMap", "s") {
        let (Some(line), Some(count)) = (line_of(place), count.as_u64()) else {
            continue;
        };
        let hits = lines.entry(line).or_default();
        hits.count = hits.count.max(count);
    }
    for (branch, counts) in each("branchMap", "b") {
        let line = branch.get("loc").and_then(line_of);
        let line = line.or_else(|| {
            let line = branch.get("line")?.as_u64()?;
            u32::try_from(line).ok()?.checked_sub(1)
        });
        let counts = counts.as_array().into_iter().flatten();
        let is_missed = counts.filter_map(Value::as_u64).any(|count| count == 0);
        if let Some(hits) = line.and_then(|line| lines.get_mut(&line)) {
            hits.is_partial |= is_missed;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn hits(count: u64, is_partial: bool) -> Hits {
        Hits { count, is_partial }
    }

    /// RN-82: the lines of a report of Istanbul: the most of the statements of a line, a branch that was not taken.
    #[test]
    fn r25_rn82_the_report_of_istanbul() {
        let json = r#"{ "/p/a.ts": {
            "statementMap": {
                "0": { "start": { "line": 1 } }, "1": { "start": { "line": 1 } }, "2": { "start": { "line": 4 } }
            },
            "s": { "0": 5, "1": 1, "2": 0 },
            "branchMap": { "0": { "loc": { "start": { "line": 1 } } }, "1": { "line": 9 } },
            "b": { "0": [2, 0], "1": [0] }
        } }"#;
        let coverage = Coverage::of_istanbul(json.as_bytes()).unwrap();
        let lines = &coverage.0[Path::new("/p/a.ts")];
        let expected = Lines::from([(0, hits(5, true)), (3, hits(0, false))]);
        assert_eq!(*lines, expected);
        assert_eq!(coverage.percent(), Some(50));
        assert_eq!(Coverage::default().percent(), None);
        assert_eq!(Coverage::of_istanbul(b"["), None);
    }

    /// RN-82: the report of Node.js names the files from the directory of the run.
    #[test]
    fn r25_rn82_the_report_of_node() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(Coverage::read(directory.path(), Path::new("/p")), None);
        let text = "TN:\nSF:src/a.js\nBRDA:2,0,0,0\nBRDA:1,0,0,3\nDA:1,3\nDA:2,1\nDA:5,0\nDA:0,1\nend_of_record\nDA:1,1\n";
        fs::write(directory.path().join("lcov.info"), text).unwrap();
        let coverage = Coverage::read(directory.path(), Path::new("/p")).unwrap();
        let expected = Lines::from([(0, hits(3, false)), (1, hits(1, true)), (4, hits(0, false))]);
        assert_eq!(coverage.0[Path::new("/p/src/a.js")], expected);
        assert_eq!(coverage.0.len(), 1);
    }
}
