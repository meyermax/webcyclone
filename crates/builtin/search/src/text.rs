//! The source of the kind `text` (NAV-7, the text tab of NAV-6): the lines of the files of the project that
//! have what the user looks for. The text comes from `documents.read`, so what is not saved is searched too.
//!
//! What the rules of the project leave out is searched when the query names it (N35, docs/decisions/0182): the directory
//! `node_modules` stands for the libraries of all the packages, any other one that is not in the list is read then.
//!
//! What is not searched (docs/decisions/0028): files whose extension says that they are not text, files that
//! the service refuses (`documents.not-text`, `documents.too-big`) and texts with a zero byte in their first
//! 8000 bytes, as git tells binary files.

use std::{
    collections::HashSet,
    future::{Future, poll_fn, ready},
    ops,
    pin::pin,
    sync::Arc,
    task::Poll,
};

use regex::{Regex, RegexBuilder};
use webcyclone_plugin_api::{
    Host,
    errors::ApiError,
    icons::Icon,
    languages::Location,
    positions::utf16_len,
    search::{SearchOptions, SearchQuery, SearchResult, SearchTarget},
    text::{Position, Range, Span},
};

use crate::{
    files::{Files, name},
    libraries,
    rules::Masks,
    tasks::{InOrder, yield_now},
};

/// Files that are read at the same time.
const READING_AT_ONCE: usize = 8;

/// Files looked at before the thread is given back, when they are read at once.
const BETWEEN_YIELDS: usize = 32;

/// At most this many results are added at once (`search.add`).
const AT_ONCE: usize = 1000;

/// How long a label is, in UTF-16 code units: the core shows 500 of them, and the `…` on both sides.
const LABEL_LENGTH: usize = 498;
/// How much of a long line stands before its first match.
const BEFORE_THE_MATCH: usize = 80;
const CUT: &str = "…";

/// What the size of a compiled expression may be: the user may type anything.
const REGEX_SIZE: usize = 10 << 20;

/// How much of a text tells whether it is binary, as git does.
const BINARY_PROBE: usize = 8000;

/// Extensions of files that are not text, in lower case.
const NOT_TEXT: &[&str] = &[
    "7z", "a", "avi", "avif", "bin", "bmp", "bz2", "class", "dat", "db", "dll", "dmg", "doc",
    "docx", "dylib", "eot", "exe", "flac", "gif", "gz", "icns", "ico", "iso", "jar", "jpeg", "jpg",
    "m4a", "mkv", "mov", "mp3", "mp4", "node", "o", "obj", "ogg", "otf", "pdf", "png", "ppt",
    "pptx", "psd", "pyc", "rar", "so", "sqlite", "tar", "tgz", "tiff", "ttf", "wasm", "wav",
    "webm", "webp", "woff", "woff2", "xls", "xlsx", "xz",
];

/// Errors of `documents.read` that leave a file out; any other one ends the search.
const SKIPPED: [&str; 4] = [
    "documents.not-text",
    "documents.too-big",
    "documents.not-found",
    "documents.unreadable",
];

/// What the user looks for, compiled.
#[derive(Debug)]
pub(crate) struct TextQuery {
    expression: Regex,
    whole_word: bool,
}

/// A line with matches.
#[derive(Debug, PartialEq)]
pub(crate) struct FoundLine {
    /// Of the first match.
    pub(crate) range: Range,
    /// The line, or the part of it around the first match.
    pub(crate) label: String,
    pub(crate) matches: Vec<Span>,
}

impl TextQuery {
    /// The error says that the regular expression is not one.
    pub(crate) fn new(text: &str, options: &SearchOptions) -> Result<Self, ApiError> {
        let pattern = match options.regular_expression {
            true => text.to_owned(),
            false => regex::escape(text),
        };
        // A line of what is typed ends as the lines of the file do.
        let pattern = pattern.replace('\n', r"\r?\n");
        let expression = RegexBuilder::new(&pattern)
            .case_insensitive(!options.match_case)
            .multi_line(true)
            .crlf(true)
            .size_limit(REGEX_SIZE)
            .dfa_size_limit(REGEX_SIZE)
            .build()
            .map_err(|error| invalid_expression(text, &error))?;
        Ok(Self {
            expression,
            whole_word: options.whole_word,
        })
    }

    /// The next match at or after `at` that is not empty and, if asked, a whole word.
    fn find(&self, text: &str, mut at: usize) -> Option<ops::Range<usize>> {
        while at <= text.len() {
            let found = self.expression.find_at(text, at)?;
            let range = found.range();
            if range.is_empty() {
                at = next_character(text, range.end);
                continue;
            }
            if self.whole_word && !is_whole_word(text, range.clone()) {
                at = next_character(text, range.start);
                continue;
            }
            return Some(range);
        }
        None
    }

    /// The lines of a text that have matches, one result per line. A match over several lines is shown in its
    /// first one.
    pub(crate) fn lines(&self, text: &str) -> Vec<FoundLine> {
        let mut found = Vec::new();
        let Some(first) = self.find(text, 0) else {
            return found;
        };
        let lines = LineIndex::new(text);
        let mut next = Some(first);
        while let Some(first) = next {
            let line = lines.line_of(first.start);
            let content = lines.content(text, line);
            let next_line = lines.start(line + 1).unwrap_or(text.len() + 1);
            let window = window(text, content.clone(), first.start);
            let mut matches = vec![first.clone()];
            let mut cursor = first.end;
            next = loop {
                let Some(found) = self.find(text, cursor) else {
                    break None;
                };
                if found.start >= next_line {
                    break Some(found);
                }
                if found.start < window.end {
                    cursor = found.end;
                    matches.push(found);
                } else {
                    // The rest of a long line is not shown.
                    cursor = next_line;
                }
            };
            let start = lines.position(text, first.start);
            let end = lines.position(text, first.end);
            found.push(label(
                text,
                &window,
                &content,
                &matches,
                Range::new(start, end),
            ));
        }
        found
    }
}

/// The part of a line that is shown: all of it, or what is around the first match.
fn window(text: &str, line: ops::Range<usize>, first: usize) -> ops::Range<usize> {
    // No text has more units than bytes.
    if line.len() <= LABEL_LENGTH {
        return line;
    }
    let start = match first - line.start <= LABEL_LENGTH - BEFORE_THE_MATCH {
        true => line.start,
        false => {
            let before = text[line.start..first].char_indices().rev();
            let back = before.take(BEFORE_THE_MATCH).last();
            back.map_or(first, |(at, _)| line.start + at)
        }
    };
    let mut units = 0;
    let mut end = line.end;
    for (at, character) in text[start..line.end].char_indices() {
        units += character.len_utf16();
        if units > LABEL_LENGTH {
            end = start + at;
            break;
        }
    }
    start..end
}

fn label(
    text: &str,
    window: &ops::Range<usize>,
    line: &ops::Range<usize>,
    matches: &[ops::Range<usize>],
    range: Range,
) -> FoundLine {
    let before = if window.start > line.start { CUT } else { "" };
    let after = if window.end < line.end { CUT } else { "" };
    let shift = utf16_len(before);
    let mut spans = Vec::with_capacity(matches.len());
    // The matches are in order: their units are counted once over the window.
    let mut unit = 0;
    let mut offset = window.start;
    let mut units_at = |target: usize| {
        unit += utf16_len(&text[offset..target]);
        offset = target;
        unit
    };
    for found in matches {
        let start = found.start.clamp(window.start, window.end);
        let end = found.end.clamp(window.start, window.end);
        if start == end {
            continue;
        }
        let (start, end) = (units_at(start), units_at(end));
        spans.push(Span {
            start: start + shift,
            end: end + shift,
        });
    }
    FoundLine {
        range,
        label: format!("{before}{}{after}", &text[window.clone()]),
        matches: spans,
    }
}

/// Whether a match is not a part of a longer word: a side of it that is a character of a word must not have
/// one next to it. `.x` is found in `a.x`, `x` is not found in `ax`.
fn is_whole_word(text: &str, range: ops::Range<usize>) -> bool {
    let matched = &text[range.clone()];
    let first = matched.chars().next();
    let last = matched.chars().next_back();
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    let starts = !first.is_some_and(is_word) || !before.is_some_and(is_word);
    let ends = !last.is_some_and(is_word) || !after.is_some_and(is_word);
    starts && ends
}

/// A character of a name in JavaScript and TypeScript, in any alphabet.
fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

fn next_character(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(at + 1, |character| at + character.len_utf8())
}

/// Where the lines of a text start, by the rules of `text.wit`: `\n`, `\r\n` and a `\r` alone end a line.
/// `positions::Lines` gives the same; this one tells the line of an offset without counting its units.
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        for (index, byte) in bytes.iter().enumerate() {
            match byte {
                b'\r' if bytes.get(index + 1) == Some(&b'\n') => {}
                b'\n' | b'\r' => starts.push(index + 1),
                _ => {}
            }
        }
        Self { starts }
    }

    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset) - 1
    }

    fn start(&self, line: usize) -> Option<usize> {
        self.starts.get(line).copied()
    }

    /// Without the line break.
    fn content(&self, text: &str, line: usize) -> ops::Range<usize> {
        let start = self.starts[line];
        let end = match self.starts.get(line + 1) {
            Some(&next) => {
                let line = &text[start..next];
                let line = line.strip_suffix('\n').unwrap_or(line);
                start + line.strip_suffix('\r').unwrap_or(line).len()
            }
            None => text.len(),
        };
        start..end
    }

    /// An offset inside a line break is the end of the line.
    fn position(&self, text: &str, offset: usize) -> Position {
        let line = self.line_of(offset);
        let content = self.content(text, line);
        let offset = offset.min(content.end);
        let column = utf16_len(&text[content.start..offset]);
        Position::new(u32::try_from(line).unwrap_or(u32::MAX), column)
    }
}

/// Whether the name of a file says that it is not text.
fn is_not_text(path: &str) -> bool {
    let name = name(path);
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    let extension = extension.as_str();
    NOT_TEXT.contains(&extension)
}

/// A zero byte near the start, as git tells binary files.
fn looks_binary(text: &str) -> bool {
    let probe = &text.as_bytes()[..text.len().min(BINARY_PROBE)];
    probe.contains(&0)
}

fn is_in(path: &str, directory: Option<&str>) -> bool {
    match directory {
        None | Some("") => true,
        Some(directory) => path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/')),
    }
}

/// Looks for the text in the files of the project, or in the directory of the query when the list of the project does not
/// have it.
pub(crate) async fn search(files: &Files, host: &Host, query: SearchQuery) -> Result<(), ApiError> {
    let directory = query.options.directory.clone();
    let left_out = match directory {
        Some(directory) if !files.has_directory(&directory).await => vec![directory],
        directory => return look_in(files, host, &query, directory.as_deref()).await,
    };
    let own = Files::asleep();
    own.wake();
    let mut reading = pin!(own.work_on(host, || ready(left_out.clone())));
    let mut looking = pin!(look_in(&own, host, &query, None));
    let mut is_read = false;
    // The list is read as long as somebody looks at it.
    poll_fn(|cx| {
        is_read = is_read || reading.as_mut().poll(cx).is_ready();
        match looking.as_mut().poll(cx) {
            Poll::Ready(result) => Poll::Ready(result),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Looks for the text in the libraries of all the packages of the project.
pub(crate) async fn search_libraries(
    files: &Files,
    host: &Host,
    query: SearchQuery,
) -> Result<(), ApiError> {
    debug_assert!(libraries::is_wanted(&query));
    look_in(files, host, &query, None).await
}

/// Looks for the text in the files of a list, in the order of their paths, and adds a result for each line. While the
/// list is built, it looks at what is there, then at what comes.
async fn look_in(
    files: &Files,
    host: &Host,
    query: &SearchQuery,
    directory: Option<&str>,
) -> Result<(), ApiError> {
    let wanted = TextQuery::new(&query.text, &query.options)?;
    let masks = Masks::new(&query.options.files);
    let mut seen = 0;
    let mut epoch = None;
    let mut done: HashSet<Arc<str>> = HashSet::new();
    let mut looked_at = 0;
    loop {
        let snapshot = files.snapshot();
        if epoch != Some(snapshot.epoch) {
            epoch = Some(snapshot.epoch);
            seen = 0;
        }
        let fresh = &snapshot.list[seen.min(snapshot.list.len())..];
        seen = snapshot.list.len();
        let mut paths: Vec<&Arc<str>> = fresh
            .iter()
            .filter(|path| is_in(path, directory) && masks.admit(path) && !is_not_text(path))
            .filter(|path| !done.contains(*path))
            .collect();
        paths.sort_unstable();
        let mut reading = InOrder::new();
        let mut waiting = paths.into_iter();
        loop {
            while reading.len() < READING_AT_ONCE
                && let Some(path) = waiting.next()
            {
                let path = path.clone();
                reading.push(Box::pin(async move {
                    let text = host.documents.read(path.to_string()).await;
                    (path, text)
                }));
            }
            let Some((path, text)) = reading.next().await else {
                break;
            };
            looked_at += 1;
            if looked_at % BETWEEN_YIELDS == 0 {
                yield_now().await;
            }
            done.insert(path.clone());
            let text = match text {
                Ok(text) => text,
                Err(error) if SKIPPED.contains(&error.code.as_str()) => continue,
                Err(error) => return Err(error),
            };
            if looks_binary(&text) {
                continue;
            }
            let found = wanted.lines(&text);
            drop(text);
            for part in found.chunks(AT_ONCE) {
                let results = part.iter().map(|line| result(&path, line)).collect();
                if !host.search.add(query.run, results)? {
                    return Ok(()); // cancelled, or there are enough
                }
            }
        }
        if snapshot.complete {
            return Ok(());
        }
        // Not held while it waits: the list grows meanwhile, and a list that is held is copied.
        let generation = snapshot.generation;
        drop(snapshot);
        files.changed(generation).await;
    }
}

fn result(path: &str, line: &FoundLine) -> SearchResult {
    let name = name(path);
    SearchResult {
        label: line.label.clone(),
        matches: line.matches.clone(),
        detail: Some(format!("{name}:{}", line.range.start.line + 1)),
        icon: Some(Icon::File(path.to_owned())),
        rank: 0,
        target: SearchTarget::Location(Location {
            path: path.to_owned(),
            range: line.range,
        }),
    }
}

fn invalid_expression(text: &str, error: &regex::Error) -> ApiError {
    // The first line of the explanation says what is wrong, the rest draws it.
    let reason = error.to_string();
    let reason = reason.lines().last().unwrap_or("it cannot be read").trim();
    let reason = reason.strip_prefix("error: ").unwrap_or(reason);
    ApiError {
        code: "search.invalid-expression".into(),
        place: format!("plugin search, regular expression `{text}`"),
        message: format!("it is not a regular expression: {reason}"),
        expected: "a regular expression in the syntax of the crate regex".into(),
        fix: "correct the expression or look for the text as it is".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::positions::{self, Lines};

    use super::*;

    fn options(match_case: bool, whole_word: bool, regular_expression: bool) -> SearchOptions {
        SearchOptions {
            directory: None,
            match_case,
            whole_word,
            regular_expression,
            files: Vec::new(),
        }
    }

    fn plain() -> SearchOptions {
        options(false, false, false)
    }

    /// The lines that are found and what is highlighted in each of them.
    fn found(query: &str, options: &SearchOptions, text: &str) -> Vec<(u32, Vec<String>)> {
        let query = TextQuery::new(query, options).unwrap();
        let lines = query.lines(text);
        let found = lines.iter().map(|line| {
            let units: Vec<u16> = line.label.encode_utf16().collect();
            let matched = line.matches.iter().map(|span| {
                String::from_utf16(&units[span.start as usize..span.end as usize]).unwrap()
            });
            (line.range.start.line, matched.collect())
        });
        found.collect()
    }

    fn line(number: u32, matched: &[&str]) -> (u32, Vec<String>) {
        (
            number,
            matched.iter().map(|&text| text.to_owned()).collect(),
        )
    }

    #[test]
    fn nav7_text_is_found_in_any_case_unless_the_case_is_asked_for() {
        let text = "let User = user;\nconst USERS = [];\nnothing here\n";
        assert_eq!(
            found("user", &plain(), text),
            [line(0, &["User", "user"]), line(1, &["USER"])]
        );
        assert_eq!(
            found("User", &options(true, false, false), text),
            [line(0, &["User"])]
        );
        // Not an expression unless asked: the characters mean themselves.
        assert_eq!(found("[]", &plain(), text), [line(1, &["[]"])]);
        assert_eq!(found("u.er", &plain(), text), []);
    }

    #[test]
    fn nav7_a_whole_word_is_not_a_part_of_a_longer_one() {
        let text = "user users _user $user user_id\nsuper.user(user)\nпользователь пользователи\n";
        let whole = options(false, true, false);
        assert_eq!(
            found("user", &whole, text),
            [line(0, &["user"]), line(1, &["user", "user"])]
        );
        assert_eq!(
            found("пользователь", &whole, text),
            [line(2, &["пользователь"])]
        );
        // A side that is not a character of a word needs no space next to it.
        assert_eq!(found(".user", &whole, text), [line(1, &[".user"])]);
        assert_eq!(
            found("us", &options(false, true, true), text),
            Vec::<(u32, Vec<String>)>::new()
        );
        // A part of a longer occurrence does not hide the next one.
        assert_eq!(found("aa", &whole, "aaa aa\n"), [line(0, &["aa"])]);
    }

    #[test]
    fn nav7_a_regular_expression_is_one_when_asked_for() {
        let text = "const a1 = 1;\nconst b22 = 2;\r\nlet c = 3;\rconst d = 4;";
        let expression = options(false, false, true);
        assert_eq!(
            found(r"const \w+\d", &expression, text),
            [line(0, &["const a1"]), line(1, &["const b22"])]
        );
        // `^` and `$` are the ends of lines of any kind.
        assert_eq!(
            found(r";$", &expression, text),
            [
                line(0, &[";"]),
                line(1, &[";"]),
                line(2, &[";"]),
                line(3, &[";"])
            ]
        );
        assert_eq!(found(r"^let", &expression, text), [line(2, &["let"])]);
        // Empty matches are not results.
        assert_eq!(found(r"x*", &expression, text), []);
        let error = TextQuery::new("(unclosed", &expression).unwrap_err();
        assert_eq!(error.code, "search.invalid-expression");
        assert!(error.message.contains("unclosed"), "{}", error.message);
        // The same text without the option is found as it is.
        assert_eq!(
            found("(unclosed", &plain(), "f(unclosed\n"),
            [line(0, &["(unclosed"])]
        );
    }

    /// The positions are lines and UTF-16 units, as everywhere in the API, also with Cyrillic, emoji and
    /// every kind of line break.
    #[test]
    fn nav7_places_of_matches_are_lines_and_utf16_units() {
        let text = "// 🎉 праздник\r\nuse(праздник);\rй праздник\n👩‍👩‍👧 праздник";
        let query = TextQuery::new("праздник", &plain()).unwrap();
        let lines = query.lines(text);
        let reference = Lines::new(text);
        let offsets: Vec<usize> = text.match_indices("праздник").map(|(at, _)| at).collect();
        assert_eq!(lines.len(), offsets.len());
        for (line, offset) in lines.iter().zip(offsets) {
            let expected = reference.range(text, offset..offset + "праздник".len());
            assert_eq!(line.range, expected);
            let line_text = &text[reference.line(text, expected.start.line as usize).unwrap()];
            assert_eq!(line.label, line_text);
            let column = expected.start.character;
            assert_eq!(
                line.matches,
                [Span {
                    start: column,
                    end: column + 8
                }]
            );
        }
        // A match over several lines: its end is in another line.
        let query = TextQuery::new(r"праздник\r\nuse", &options(false, false, true)).unwrap();
        let lines = query.lines(text);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].range.end, Position::new(1, 3));
        assert_eq!(lines[0].matches, [Span { start: 6, end: 14 }]);
    }

    /// The index of lines and the one of the API agree.
    /// N35: a query of several lines is found whatever the lines of the file end with, and stands in its first line; the
    /// ends of its lines may be the ones of the lines of the file.
    #[test]
    fn n35_a_query_of_several_lines() {
        for text in ["one {\n  two\n}\n", "one {\r\n  two\r\n}\r\n"] {
            assert_eq!(
                found("{\n  two", &plain(), text),
                [line(0, &["{"])],
                "{text:?}"
            );
            assert_eq!(
                found("^one.*\n\\s+t", &options(true, false, true), text),
                [line(0, &["one {"])],
                "{text:?}"
            );
            let wanted = TextQuery::new("{\n  two", &plain()).unwrap();
            let range = wanted.lines(text)[0].range;
            assert_eq!(range, Range::new(Position::new(0, 4), Position::new(1, 5)));
        }
        assert_eq!(found("one\ntwo", &plain(), "one two\none\n\ntwo"), []);
    }

    #[test]
    fn nav7_lines_are_told_apart_as_the_api_does() {
        for text in [
            "",
            "a",
            "a\n",
            "a\r\nb",
            "a\rb\r",
            "\n\n\r\r\n",
            "й\r\n👋\rx",
        ] {
            let ours = LineIndex::new(text);
            let theirs = Lines::new(text);
            assert_eq!(ours.starts.len(), theirs.count(), "{text:?}");
            for offset in (0..=text.len()).filter(|&at| text.is_char_boundary(at)) {
                assert_eq!(
                    ours.position(text, offset),
                    positions::position(text, offset),
                    "{text:?} at {offset}"
                );
            }
        }
    }

    /// AR-4: a line of a minified file is not a label of megabytes, and the rest of it is not searched.
    #[test]
    fn ar4_a_long_line_is_shown_around_its_first_match() {
        for filler in ["x", "й", "👋"] {
            let text = format!(
                "{}NEEDLE{}needle{}\nneedle\n",
                filler.repeat(3_000),
                filler.repeat(10),
                filler.repeat(100_000)
            );
            let query = TextQuery::new("needle", &plain()).unwrap();
            let lines = query.lines(&text);
            assert_eq!(lines.len(), 2, "{filler}");
            let first = &lines[0];
            assert!(positions::utf16_len(&first.label) <= 500, "{filler}");
            assert!(first.label.starts_with('…') && first.label.ends_with('…'));
            let units: Vec<u16> = first.label.encode_utf16().collect();
            let matched: Vec<String> = first
                .matches
                .iter()
                .map(|span| {
                    String::from_utf16(&units[span.start as usize..span.end as usize]).unwrap()
                })
                .collect();
            assert_eq!(matched, ["NEEDLE", "needle"], "{filler}");
            let column = positions::utf16_len(&filler.repeat(3_000));
            assert_eq!(first.range.start, Position::new(0, column));
            assert_eq!(lines[1].label, "needle");
        }
        // Near the start, the line is shown from its start.
        let text = format!("a needle {}", "x".repeat(10_000));
        let lines = TextQuery::new("needle", &plain()).unwrap().lines(&text);
        assert!(lines[0].label.starts_with("a needle x") && lines[0].label.ends_with('…'));
    }

    #[test]
    fn nav7_binary_files_are_told_by_the_name_and_by_a_zero_byte() {
        for (path, is_binary) in [
            ("logo.PNG", true),
            ("assets/font.woff2", true),
            ("dist/app.wasm", true),
            ("src/main.ts", false),
            ("Makefile", false),
            (".png", true),
            ("archive.tar.gz", true),
            ("notes.txt", false),
        ] {
            assert_eq!(is_not_text(path), is_binary, "{path}");
        }
        assert!(looks_binary("PK\u{3}\u{4}\0\0"));
        assert!(!looks_binary("plain text"));
        let late = format!("{}\0", "x".repeat(BINARY_PROBE));
        assert!(!looks_binary(&late), "only the start is looked at");
    }

    #[test]
    fn nav7_a_directory_limits_the_files() {
        assert!(is_in("src/main.ts", Some("src")));
        assert!(is_in("src/deep/main.ts", Some("src")));
        assert!(!is_in("src-old/main.ts", Some("src")));
        assert!(!is_in("main.ts", Some("src")));
        assert!(is_in("main.ts", None) && is_in("main.ts", Some("")));
    }
}
