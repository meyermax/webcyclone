//! The rows of the window Local History (U18, UI-159, docs/decisions/0193): the states of one file, or the changes of a
//! directory with their files, the last one first, with the labels between them.

use std::collections::HashSet;

use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        texts::{Label, Message},
        tool_windows::TreeNode,
    },
    local_history::{
        State, is_in, renamed_from,
        store::{Change, Moment, Record, Was, What},
    },
};
use webcyclone_view_api::dates::{self, DateFormat};

/// What a row stands for; its id is the same after every refresh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// The file as it was when the history began.
    First,
    /// The file after the record with this number.
    State(u64),
    /// The directory after the record.
    Record(u64),
    /// A file after the record.
    File(u64, String),
    /// The name of a moment.
    Label(u64),
    /// A file that is not what it was at the record.
    Since(u64, String),
}

impl Node {
    pub fn id(&self) -> String {
        match self {
            Self::First => "first".into(),
            Self::State(number) => format!("state:{number}"),
            Self::Record(number) => format!("record:{number}"),
            Self::File(number, path) => format!("file:{number}:{path}"),
            Self::Label(number) => format!("label:{number}"),
            Self::Since(number, path) => format!("since:{number}:{path}"),
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        if id == "first" {
            return Some(Self::First);
        }
        let (kind, rest) = id.split_once(':')?;
        if kind == "file" || kind == "since" {
            let (number, path) = rest.split_once(':')?;
            let (number, path) = (number.parse().ok()?, path.to_owned());
            return Some(match kind {
                "file" => Self::File(number, path),
                _ => Self::Since(number, path),
            });
        }
        let number = rest.parse().ok()?;
        match kind {
            "state" => Some(Self::State(number)),
            "record" => Some(Self::Record(number)),
            "label" => Some(Self::Label(number)),
            _ => None,
        }
    }
}

/// When it was, by the clock of the person: the time alone says little after a night.
pub fn time_of(at: Moment, now: Moment) -> Label {
    const DAY: Moment = 24 * 60 * 60 * 1000;
    let local = |at: Moment| rune::LocalTime::at(at as i64);
    let then = local(at);
    let is_day_of = |other: Moment| {
        let other = local(other);
        (then.year, then.month, then.day) == (other.year, other.month, other.day)
    };
    let (day, time) = words_of(then);
    let message = |key: &str| Label::Message(Message::new(key).with("time", time.clone()));
    if is_day_of(now) {
        message("local_history.today")
    } else if is_day_of(now.saturating_sub(DAY)) {
        message("local_history.yesterday")
    } else {
        Label::Data(format!("{day} {time}"))
    }
}

/// The time as a text: the title of a side of a comparison.
pub fn title_of(path: &str, at: Option<Moment>) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some(at) = at else {
        return t!("local_history.title_at_first", name = name).into_owned();
    };
    let (day, time) = words_of(rune::LocalTime::at(at as i64));
    format!("{name} ({day} {time})")
}

/// The day and the time as the person wants them, `2026-12-26` and `14:05` without a word of theirs (UI-115).
fn words_of(at: rune::LocalTime) -> (String, String) {
    let format = dates::chosen().unwrap_or(DateFormat::YearFirst);
    let day = format.day((at.year, at.month, at.day));
    (day, format.time(at.hour, at.minute))
}

/// What a record did to a file. The picture `History` is the one of the log of git, which this history has nothing to do with.
fn what_of(changes: &[Change], change: &Change) -> (String, ActionIcon) {
    if let Some(from) = renamed_from(changes, change) {
        let text = t!("local_history.renamed", from = from.path.as_str());
        return (text.into_owned(), ActionIcon::Draft);
    }
    let (text, icon) = match (change.before, change.after) {
        (_, Was::Absent) => (t!("local_history.deleted"), ActionIcon::Close),
        (Was::Absent, _) => (t!("local_history.created"), ActionIcon::Add),
        (_, Was::NotKept) => (t!("local_history.not_kept"), ActionIcon::Draft),
        _ => (t!("local_history.changed"), ActionIcon::Draft),
    };
    (text.into_owned(), icon)
}

fn is_while_closed(record: &Record) -> bool {
    matches!(
        record.what,
        What::Files {
            while_closed: true,
            ..
        }
    )
}

/// …and whether anybody looked when it was done.
fn with_when(what: String, record: &Record) -> String {
    match is_while_closed(record) {
        true => t!("local_history.while_closed", what = what).into_owned(),
        false => what,
    }
}

fn label_row(record: &Record, name: &str, now: Moment) -> TreeNode {
    TreeNode {
        label: time_of(record.at, now),
        detail: Some(name.to_owned()),
        icon: Some(Icon::Action(ActionIcon::Tag)),
        ..TreeNode::new(Node::Label(record.number).id(), "")
    }
}

/// Of a longer message the beginning is kept.
const LONGEST_WORDS: usize = 100;

/// The first line of a message with words in it.
pub fn one_line(words: &str) -> String {
    let mut lines = words.lines().map(str::trim);
    let line = lines.find(|line| !line.is_empty()).unwrap_or_default();
    let line = line.replace(char::is_control, " ");
    match line.char_indices().nth(LONGEST_WORDS) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

fn words_of_a_turn(words: &str) -> String {
    match words.is_empty() {
        true => t!("local_history.turn").into_owned(),
        false => t!("local_history.turn_with", words = words).into_owned(),
    }
}

/// A message to an agent.
pub fn of_a_turn(record: &Record, now: Moment) -> TreeNode {
    let words = match &record.what {
        What::Turn(words) => words.as_str(),
        _ => "",
    };
    label_row(record, &words_of_a_turn(words), now)
}

/// The label or the message to an agent that a record is.
fn named(record: &Record, now: Moment) -> Option<TreeNode> {
    match &record.what {
        What::Label(name) => Some(label_row(record, name, now)),
        What::Turn(_) => Some(of_a_turn(record, now)),
        What::Files { .. } => None,
    }
}

/// The files that are not what they were at the record with this number.
pub fn since(number: u64, changes: &[Change]) -> Vec<TreeNode> {
    let renamed = changes
        .iter()
        .filter_map(|change| renamed_from(changes, change));
    let renamed: HashSet<&str> = renamed.map(|from| from.path.as_str()).collect();
    let files = changes.iter();
    let files = files.filter(|change| !renamed.contains(change.path.as_str()));
    let rows = files.map(|change| TreeNode {
        detail: Some(what_of(changes, change).0),
        icon: Some(Icon::File(change.path.clone())),
        path: Some(change.path.clone()),
        ..TreeNode::new(
            Node::Since(number, change.path.clone()).id(),
            change.path.clone(),
        )
    });
    rows.collect()
}

/// The rows of a file, whose states these are; `records`: all of them, for the labels.
pub fn of_a_file(states: &[State], records: &[Record], now: Moment) -> Vec<TreeNode> {
    let mut rows: Vec<(u64, TreeNode)> = Vec::new();
    for state in states {
        let Some(record) = &state.record else {
            let detail = t!("local_history.at_first").into_owned();
            rows.push((
                0,
                TreeNode {
                    detail: Some(detail),
                    label: Label::Data(state.path.clone()),
                    ..TreeNode::new(Node::First.id(), "")
                },
            ));
            continue;
        };
        let What::Files { changes, .. } = &record.what else {
            continue;
        };
        let change = changes.iter().find(|change| change.path == state.path);
        let Some(change) = change else {
            continue;
        };
        let (what, icon) = what_of(changes, change);
        rows.push((
            record.number,
            TreeNode {
                label: time_of(record.at, now),
                detail: Some(with_when(what, record)),
                icon: Some(Icon::Action(icon)),
                ..TreeNode::new(Node::State(record.number).id(), "")
            },
        ));
    }
    // A label before the file was there says nothing of it.
    let oldest = rows.last().map_or(u64::MAX, |(number, _)| *number);
    let later = records.iter().filter(|record| record.number > oldest);
    rows.extend(later.filter_map(|record| Some((record.number, named(record, now)?))));
    rows.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// The changes of a record in a directory; the old name of a renamed file is with the new one.
fn changes_in<'a>(record: &'a Record, directory: &str) -> Vec<&'a Change> {
    let What::Files { changes, .. } = &record.what else {
        return Vec::new();
    };
    let of = changes.iter();
    let renamed: HashSet<&str> = of
        .filter(|change| is_in(&change.path, directory))
        .filter_map(|change| renamed_from(changes, change))
        .map(|from| from.path.as_str())
        .collect();
    let of = changes.iter();
    of.filter(|change| is_in(&change.path, directory) && !renamed.contains(change.path.as_str()))
        .collect()
}

/// The rows of a directory; the root is an empty path.
pub fn of_a_directory(records: &[Record], directory: &str, now: Moment) -> Vec<TreeNode> {
    let mut rows = Vec::new();
    for record in records.iter().rev() {
        if let Some(row) = named(record, now) {
            rows.push(row);
            continue;
        }
        let changes = changes_in(record, directory);
        let detail = match &changes[..] {
            [] => continue,
            [only] => in_the_directory(&only.path, directory).to_owned(),
            [first, ..] => {
                let first = in_the_directory(&first.path, directory);
                t!(
                    "local_history.files",
                    first = first,
                    more = changes.len() - 1
                )
                .into_owned()
            }
        };
        rows.push(TreeNode {
            label: time_of(record.at, now),
            detail: Some(with_when(detail, record)),
            icon: Some(Icon::Action(ActionIcon::Draft)),
            expandable: true,
            ..TreeNode::new(Node::Record(record.number).id(), "")
        });
    }
    rows
}

/// The files of a row of [`of_a_directory`].
pub fn files_of(record: &Record, directory: &str) -> Vec<TreeNode> {
    let What::Files { changes, .. } = &record.what else {
        return Vec::new();
    };
    let of = changes_in(record, directory).into_iter();
    let rows = of.map(|change| TreeNode {
        detail: Some(what_of(changes, change).0),
        icon: Some(Icon::File(change.path.clone())),
        path: Some(change.path.clone()),
        ..TreeNode::new(
            Node::File(record.number, change.path.clone()).id(),
            in_the_directory(&change.path, directory),
        )
    });
    rows.collect()
}

fn in_the_directory<'a>(path: &'a str, directory: &str) -> &'a str {
    let rest = path.strip_prefix(directory);
    let rest = rest.map(|rest| rest.trim_start_matches('/'));
    rest.filter(|rest| !rest.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::local_history::store::TextId;

    use super::*;

    const NOW: Moment = 1_798_000_000_000;

    fn text(text: &str) -> Was {
        Was::Text(TextId::of(text.as_bytes()))
    }

    fn change(path: &str, before: Was, after: Was) -> Change {
        Change {
            path: path.into(),
            before,
            after,
        }
    }

    fn record(number: u64, changes: Vec<Change>) -> Record {
        Record {
            number,
            at: NOW - 60_000 * (100 - number),
            what: What::Files {
                changes,
                while_closed: number == 3,
            },
        }
    }

    fn label(number: u64, name: &str) -> Record {
        Record {
            number,
            at: NOW,
            what: What::Label(name.into()),
        }
    }

    fn shown(rows: &[TreeNode]) -> Vec<(&str, &str)> {
        let rows = rows.iter();
        let rows = rows.map(|row| (row.id.as_str(), row.detail.as_deref().unwrap_or_default()));
        rows.collect()
    }

    #[test]
    fn u18_ui159_a_row_keeps_its_id() {
        let nodes = [
            Node::First,
            Node::State(7),
            Node::Record(7),
            Node::File(7, "a:b/c.ts".into()),
            Node::Label(7),
            Node::Since(7, "a:b/c.ts".into()),
        ];
        for node in nodes {
            assert_eq!(Node::of(&node.id()), Some(node));
        }
        for wrong in ["", "state", "state:x", "file:7", "other:7"] {
            assert_eq!(Node::of(wrong), None, "{wrong}");
        }
    }

    /// UI-159: the day is said when it is another one.
    #[test]
    fn u18_ui159_the_time_of_a_change() {
        const HOUR: Moment = 60 * 60 * 1000;
        let key = |label: Label| match label {
            Label::Message(message) => message.key,
            Label::Data(text) => text,
        };
        assert_eq!(key(time_of(NOW, NOW)), "local_history.today");
        assert_eq!(
            key(time_of(NOW - 24 * HOUR, NOW)),
            "local_history.yesterday"
        );
        let old = key(time_of(NOW - 72 * HOUR, NOW));
        assert!(
            old.starts_with("20") && old.len() == "2026-12-20 10:00".len(),
            "{old}"
        );
    }

    /// UI-159: the states of a file from the last one, what made each, and the labels since the file is there.
    #[test]
    fn u18_ui159_the_rows_of_a_file() {
        let renamed = vec![
            change("old.ts", text("1"), Was::Absent),
            change("a.ts", Was::Absent, text("1")),
        ];
        let records = [
            label(1, "too early"),
            record(2, vec![change("old.ts", Was::Absent, text("1"))]),
            record(3, renamed),
            label(4, "before the merge"),
            record(5, vec![change("a.ts", text("1"), text("2"))]),
            record(6, vec![change("a.ts", text("2"), Was::Absent)]),
        ];
        let state = |path: &str, was, at: usize| State {
            path: path.into(),
            was,
            record: Some(records[at].clone()),
        };
        let states = [
            state("a.ts", Was::Absent, 5),
            state("a.ts", text("2"), 4),
            state("a.ts", text("1"), 2),
            state("old.ts", text("1"), 1),
        ];
        let rows = of_a_file(&states, &records, NOW);
        let expected = [
            ("state:6", "Deleted"),
            ("state:5", "Changed"),
            ("label:4", "before the merge"),
            (
                "state:3",
                "Renamed from old.ts, while the project was closed",
            ),
            ("state:2", "Created"),
        ];
        assert_eq!(shown(&rows), expected);
        let first = State {
            path: "b.ts".into(),
            was: text("b"),
            record: None,
        };
        let rows = of_a_file(&[first], &records, NOW);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["label:4", "label:1", "first"]);
    }

    /// UI-159: the changes of a directory: only its own files, a renamed file once.
    #[test]
    fn u18_ui159_the_rows_of_a_directory() {
        let records = [
            record(1, vec![change("srcs/x.ts", text("1"), text("2"))]),
            record(2, vec![change("src/a.ts", text("1"), text("2"))]),
            label(4, "named"),
            record(
                5,
                vec![
                    change("src/b.ts", text("b"), Was::Absent),
                    change("src/c.ts", Was::Absent, text("b")),
                    change("src/deep/d.ts", Was::Absent, text("d")),
                    change("other.ts", Was::Absent, text("o")),
                ],
            ),
        ];
        let rows = of_a_directory(&records, "src", NOW);
        let expected = [
            ("record:5", "c.ts and 1 more"),
            ("label:4", "named"),
            ("record:2", "a.ts"),
        ];
        assert_eq!(shown(&rows), expected);
        let files = files_of(&records[3], "src");
        let expected = [
            ("file:5:src/c.ts", "Renamed from src/b.ts"),
            ("file:5:src/deep/d.ts", "Created"),
        ];
        assert_eq!(shown(&files), expected);
        let labels: Vec<_> = files.into_iter().map(|row| row.label).collect();
        assert_eq!(
            labels,
            [Label::Data("c.ts".into()), Label::Data("deep/d.ts".into())]
        );
        assert_eq!(of_a_directory(&records, "", NOW).len(), 4);
    }
}
