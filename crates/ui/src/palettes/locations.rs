//! Recent Locations (NV-90, N38, docs/decisions/0185): the places the person was at or changed something at, the last
//! one first, each with the lines of the code around it. The query is looked for in the code and in the path.
//!
//! The texts come from the documents that are open, with what is not saved, else from the disk: they are read on a thread
//! of the core (AR-4) once for the list. A place whose file or line is gone is not listed.

use std::{ops::Range, rc::Rc};

use rune::{Color, El, col, el, row, text};
use webcyclone_core::api::{documents::Documents as _, icons::Icon};
use webcyclone_view_api::{CodeKinds, Look};

use super::{Decor, Row, Target};
use crate::{
    bell::Bell,
    editor::{
        code,
        data::language_of,
        history::{places::Place, spots::Spot},
    },
    project::Project,
    surface,
};

/// How many lines are shown before the line of the place and after it.
const AROUND: usize = 2;
/// How many characters of a line are shown.
const COLUMNS: usize = 160;
/// The line with the name of the file, what is around the code.
pub(super) const HEAD: f32 = 28.;
const PADDING: f32 = 6.;
/// How much of the color of a match lies under it.
const MATCH_SHARE: f32 = 0.3;

/// The places of the list.
#[derive(Default)]
pub struct Locations {
    pieces: Vec<Rc<Piece>>,
    coming: Option<async_channel::Receiver<Vec<Piece>>>,
}

/// A place with the code around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub place: Place,
    pub is_edited: bool,
    /// The number of the first line that is shown, from 0.
    pub first: usize,
    /// The lines without the indentation they have in common, each with the kinds of its words.
    pub lines: Vec<(String, CodeKinds)>,
}

impl Locations {
    /// Reads the code around the places, the last one first.
    pub fn read(spots: Vec<Spot>, project: &Project, bell: &Bell) -> Self {
        let (sender, coming) = async_channel::bounded(1);
        let (documents, bell) = (project.documents.clone(), bell.clone());
        project.runtime.spawn(Box::pin(async move {
            let mut texts: Vec<(String, Option<String>)> = Vec::new();
            let mut pieces = Vec::new();
            for spot in spots.iter().rev() {
                let path = &spot.place.path;
                let at = match texts.iter().position(|(known, _)| known == path) {
                    Some(at) => at,
                    None => {
                        let text = documents.read(path.clone()).await.ok();
                        texts.push((path.clone(), text));
                        texts.len() - 1
                    }
                };
                pieces.extend(texts[at].1.as_deref().and_then(|text| piece(spot, text)));
            }
            if sender.send(pieces).await.is_ok() {
                bell.ring();
            }
        }));
        Self {
            pieces: Vec::new(),
            coming: Some(coming),
        }
    }

    /// Takes the texts that were read. Whether they came.
    pub fn poll(&mut self) -> bool {
        let came = self.coming.as_ref().map(|coming| coming.try_recv());
        let Some(Ok(pieces)) = came else {
            return false;
        };
        self.coming = None;
        self.pieces = pieces.into_iter().map(Rc::new).collect();
        true
    }

    pub fn is_reading(&self) -> bool {
        self.coming.is_some()
    }

    pub fn remove(&mut self, place: &Place) {
        self.pieces.retain(|piece| piece.place != *place);
    }

    /// Whether there is a place to show without a query.
    pub fn has_any(&self, edited_only: bool) -> bool {
        self.pieces
            .iter()
            .any(|piece| piece.is_edited || !edited_only)
    }

    /// The places that have every word of the query in their code or their path, in their order.
    pub fn rows(&self, query: &str, edited_only: bool) -> Vec<Row> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let pieces = self.pieces.iter();
        let shown = pieces
            .filter(|piece| piece.is_edited || !edited_only)
            .filter(|piece| {
                let has = |word: &String| {
                    let mut lines = piece.lines.iter();
                    lines.any(|(line, _)| line.to_lowercase().contains(word))
                        || piece.place.path.to_lowercase().contains(word)
                };
                words.iter().all(has)
            });
        shown.map(row_of).collect()
    }
}

fn row_of(piece: &Rc<Piece>) -> Row {
    let (directory, name) = match piece.place.path.rsplit_once('/') {
        Some((directory, name)) => (Some(directory.to_owned()), name),
        None => (None, piece.place.path.as_str()),
    };
    Row {
        label: format!("{name}:{}", piece.place.position.line + 1),
        matches: Vec::new(),
        detail: directory,
        keys: None,
        available: true,
        group: None,
        target: Target::Place(piece.place.clone()),
        decor: Decor {
            icon: Some(Icon::File(name.to_owned()).into()),
            code: Some(piece.clone()),
            ..Decor::default()
        },
    }
}

/// The lines around a place of a text; `None` when the text has no such line any more.
fn piece(spot: &Spot, text: &str) -> Option<Piece> {
    let at = spot.place.position.line as usize;
    let from = at.saturating_sub(AROUND);
    let mut around: Vec<&str> = text
        .lines()
        .skip(from)
        .take(at - from + AROUND + 1)
        .collect();
    let line = at - from;
    // The last line of a text that ends with a line break is there, and empty.
    if line == around.len() && (text.is_empty() || text.ends_with('\n')) {
        around.push("");
    }
    if line >= around.len() {
        return None;
    }
    let is_blank = |line: &&&str| line.trim().is_empty();
    let before = around.iter().take_while(is_blank).count().min(line);
    let after = around.iter().rev().take_while(is_blank).count();
    let end = (around.len() - after).max(line + 1);
    let shown = around.get(before..end)?;
    let indentation = |line: &&str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let filled = shown.iter().filter(|line| !line.trim().is_empty());
    let common = filled.map(indentation).min().unwrap_or(0);
    let lines: Vec<String> = shown
        .iter()
        .map(|line| {
            let line = line.get(common..).unwrap_or_default().trim_end();
            line.replace('\t', "    ").chars().take(COLUMNS).collect()
        })
        .collect();
    let kinds = code::kinds_of(&language_of(&spot.place.path), &lines.join("\n"));
    Some(Piece {
        place: spot.place.clone(),
        is_edited: spot.is_edited,
        first: from + before,
        lines: with_kinds(lines, &kinds),
    })
}

/// The kinds of the words of a text by its lines: a comment may go over some of them.
fn with_kinds(lines: Vec<String>, kinds: &CodeKinds) -> Vec<(String, CodeKinds)> {
    let mut start = 0;
    let with = lines.into_iter().map(|line| {
        let end = start + line.len();
        let own = kinds
            .iter()
            .filter(|(at, _)| at.start < end && at.end > start)
            .map(|(at, kind)| (at.start.max(start) - start..at.end.min(end) - start, *kind))
            .collect();
        start = end + 1;
        (line, own)
    });
    with.collect()
}

/// Where a word is in a line, in any case.
fn found_in(line: &str, word: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, _) in line.char_indices() {
        if found.last().is_some_and(|last| at < last.end) {
            continue;
        }
        let mut wanted = word.chars().flat_map(char::to_lowercase).peekable();
        let mut end = at;
        for character in line[at..].chars() {
            if wanted.peek().is_none() {
                break;
            }
            if !character
                .to_lowercase()
                .all(|lower| wanted.next() == Some(lower))
            {
                end = at;
                break;
            }
            end += character.len_utf8();
        }
        if end > at && wanted.peek().is_none() {
            found.push(at..end);
        }
    }
    found
}

/// How high the code of a place is, with what is around it.
pub(super) fn code_height(piece: &Piece, style: rune::TextStyle) -> f32 {
    piece.lines.len() as f32 * style.line_px() + 2. * PADDING
}

/// The code of a place under its name: the number and the text of each line, what matches the query marked.
pub(super) fn code(piece: &Piece, query: &str, style: rune::TextStyle, look: &Look) -> El {
    let height = style.line_px();
    let last = piece.first + piece.lines.len();
    let numbers = rune::text::advance(&last.to_string(), style).ceil() + 16.;
    let place = piece.place.position.line as usize;
    let lines = piece.lines.iter().zip(piece.first..);
    let lines = lines.map(|((line, kinds), number)| {
        let color = match number == place {
            true => look.text(),
            false => look.muted(),
        };
        let marks = query
            .split_whitespace()
            .flat_map(|word| found_in(line, word));
        let ground: Color = surface::match_color(look).alpha(MATCH_SHARE);
        let marks = marks.map(|at| {
            let x = rune::text::advance(&line[..at.start], style);
            el().pin(Some(x), Some(0.), None, None)
                .w(rune::text::advance(&line[at], style))
                .h(height)
                .radius(2.)
                .fill(ground)
        });
        let number = text((number + 1).to_string()).font(style).color(color);
        row()
            .h(height)
            .child(
                row()
                    .w(numbers)
                    .h(height)
                    .justify_end()
                    .pr(12.)
                    .child(number),
            )
            .child(
                row()
                    .h(height)
                    .children(marks)
                    .child(code::line(line.clone(), kinds, look).font(style)),
            )
    });
    col()
        .w_full()
        .h(code_height(piece, style))
        .py(PADDING)
        .clip_x()
        .children(lines)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Position;

    use super::*;

    fn spot(path: &str, line: u32) -> Spot {
        Spot {
            place: Place::new(path, Position::new(line, 0)),
            is_edited: false,
        }
    }

    fn lines(piece: &Piece) -> Vec<&str> {
        piece.lines.iter().map(|(line, _)| line.as_str()).collect()
    }

    /// N38, NV-90: the lines around a place without the indentation they have in common and without blank ones at the
    /// ends, the line of the place itself always; a line that is not there any more is no place.
    #[test]
    fn n38_nv90_the_lines_around_a_place() {
        let text = "one\n\n\tif (a) {\n\t\tb();\n\t}\n\nseven\n";
        let cut = |line| piece(&spot("a.ts", line), text);
        let middle = cut(3).unwrap();
        assert_eq!(lines(&middle), ["if (a) {", "    b();", "}"]);
        assert_eq!(middle.first, 2);
        let blank = cut(5).unwrap();
        assert_eq!(lines(&blank), ["        b();", "    }", "", "seven"]);
        assert_eq!((blank.first, lines(&cut(0).unwrap()).len()), (3, 3));
        assert_eq!(lines(&cut(7).unwrap()), ["seven", ""]);
        assert!(cut(8).is_none());
        assert!(piece(&spot("a.ts", 7), text.trim_end()).is_none());
        let long = "x".repeat(COLUMNS + 9);
        let long = piece(&spot("a.ts", 0), &long).unwrap();
        assert_eq!(lines(&long)[0].len(), COLUMNS);
    }

    /// N38, NV-90: a comment over some lines has its kind in each of them, a word where it is in its line.
    #[test]
    fn n38_nv90_each_line_has_the_kinds_of_its_words() {
        let piece = piece(&spot("a.ts", 1), "/* one\ntwo */ const a = 1;\n").unwrap();
        let of = |line: usize| &piece.lines[line].1;
        let first = |line: usize| piece.lines[line].0[of(line)[0].0.clone()].trim();
        assert_eq!((first(0), first(1)), ("/* one", "two */"));
        assert_eq!(of(0)[0].1, of(1)[0].1, "one comment");
        let word = |(at, _): &(Range<usize>, u8)| piece.lines[1].0[at.clone()].trim() == "const";
        assert!(of(1).iter().any(word), "{:?}", of(1));
    }

    /// N38, NV-90: a word is found in any case, each time it is there.
    #[test]
    fn n38_nv90_a_word_is_found_in_any_case() {
        assert_eq!(found_in("Cart cART art", "cart"), [0..4, 5..9]);
        let at = "İx ".len().."İx ÄB".len();
        assert_eq!(found_in("İx ÄB", "äb"), std::slice::from_ref(&at));
        assert_eq!(found_in("car", "cart"), [0..0; 0]);
    }
}
