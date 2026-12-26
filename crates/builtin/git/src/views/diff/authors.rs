//! Who last changed the lines of a difference (G47, GT-133, docs/decisions/0198): a column beside each side, as Annotate
//! has it in the editor. A press on a line shows its commit in the log; the menu of the line goes to the difference that
//! the commit made, annotated too: so a person comes to the one who really wrote the line (GT-131).

use std::rc::Rc;

use rune::{El, PointerHandler, TextStyle, Tx, TxHandler, row, text};
use webcyclone_plugin_api::{texts::Message, vcs::Annotation};
use webcyclone_view_api::{Look, MenuLine};

use super::{Core, rows::Row};
use crate::{
    diff::commands::{ANNOTATE, ANNOTATE_PREVIOUS, SHOW_ANNOTATED},
    views::parts::Given,
};

/// How wide the column is, in letters of the code.
const WIDTH: usize = 24;
/// A longer name of an author is cut.
const NAME: usize = 12;

/// The key of the author of a line, by its row and its side.
pub fn author_key(row: usize, old: bool) -> String {
    match old {
        true => format!("diff-author-old-{row}"),
        false => format!("diff-author-new-{row}"),
    }
}

/// The annotations of the two sides; a side without any has none of its own.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Authors {
    pub(super) old: Vec<Annotation>,
    pub(super) new: Vec<Annotation>,
}

fn of(annotations: &[Annotation], line: usize) -> Option<&Annotation> {
    let line = u32::try_from(line).ok()?;
    let after = annotations.partition_point(|one| one.lines.start.line <= line);
    let found = annotations.get(after.checked_sub(1)?)?;
    (line < found.lines.end.line).then_some(found)
}

impl Authors {
    /// Who last changed a line of a side at a row. The working file has no history of its own: its lines that are the ones
    /// of the old side have the authors of these.
    pub(super) fn at(&self, row: Row, old: bool) -> Option<&Annotation> {
        let (before, now) = match row {
            Row::Same { old, new } => (Some(old), Some(new)),
            Row::Changed { old, new, .. } | Row::Quiet { old, new } => (old, new),
            Row::Fold { .. } | Row::Talk { .. } => return None,
        };
        match (old, self.new.is_empty()) {
            (true, _) => of(&self.old, before?),
            (false, false) => of(&self.new, now?),
            (false, true) => {
                now?;
                of(
                    &self.old,
                    before.filter(|_| matches!(row, Row::Same { .. }))?,
                )
            }
        }
    }
}

/// `2026-12-24 Anna`, for the column.
fn written(one: &Annotation) -> String {
    let date = jiff::Timestamp::from_second(one.time).unwrap_or_default();
    let date = jiff::tz::TimeZone::system().to_datetime(date).date();
    let name: String = match one.author.chars().count() > NAME {
        true => one.author.chars().take(NAME - 1).chain(['…']).collect(),
        false => one.author.clone(),
    };
    format!("{date} {name}")
}

/// The width of a column in points.
pub(super) fn width(style: TextStyle) -> f32 {
    WIDTH as f32 * rune::text::advance("0", style)
}

/// What the column is drawn with.
pub(super) struct Column<'a> {
    pub(super) authors: &'a Authors,
    pub(super) given: &'a Given,
    pub(super) look: &'a Look,
    pub(super) style: TextStyle,
}

/// The author of a line in its column; the lines of one commit that are together have a word once.
pub(super) fn cell(
    core: &Rc<Core>,
    column: &Column<'_>,
    (index, row_): (usize, Row),
    above: Option<Row>,
    old: bool,
) -> El {
    let place = row().w(width(column.style)).h_full().px(8.).center_y();
    let Some(one) = column.authors.at(row_, old) else {
        return place;
    };
    let look = column.look;
    let is_first = above
        .and_then(|above| column.authors.at(above, old))
        .is_none_or(|above| above.revision != one.revision);
    let words = written(one);
    let help = Message::new("diff.author")
        .with("summary", one.summary.as_str())
        .with("author", one.author.as_str())
        .with("revision", one.revision.as_str());
    let (shown, menu) = (core.clone(), core.clone());
    let (of_press, of_menu) = (one.revision.clone(), one.revision.clone());
    let place = place
        .key(author_key(index, old))
        .role("button")
        .label(words.clone())
        .help(column.given.message(&help))
        .hover(look.hover())
        .on_press(TxHandler::any(move |_: &mut Tx| {
            shown.annotated(&of_press);
            shown.show_the_annotated();
        }))
        .on_secondary_press_local_handler(PointerHandler::any(move |press, _: &mut Tx| {
            menu.annotated(&of_menu);
            let at = press.window();
            menu.open_the_menu_of_an_author((at.x, at.y));
        }));
    let color = match is_first {
        true => look.muted(),
        false => look.muted().alpha(0.35),
    };
    place.child(text(words).font(column.style).color(color).nowrap())
}

impl Core {
    /// The line the menu or the press is about.
    fn annotated(&self, revision: &str) {
        self.inner.borrow_mut().annotated = Some(revision.to_owned());
    }

    /// Shows the commit of the line in the log.
    pub(super) fn show_the_annotated(&self) {
        let inner = self.inner.borrow();
        if let Some(revision) = &inner.annotated {
            let shown = self.source.show_commit(&inner.key, revision);
            super::read::act(&self.shared, "diff.jump-failed", shown);
        }
    }

    /// Goes to the difference that the commit of the line made to the file.
    pub(super) fn annotate_before(&self) {
        let inner = self.inner.borrow();
        if let Some(revision) = &inner.annotated {
            let opened = self.source.annotate_before(&inner.key, revision);
            super::read::act(&self.shared, "diff.jump-failed", opened);
        }
    }

    fn open_the_menu_of_an_author(&self, at: (f32, f32)) {
        let inner = self.inner.borrow();
        let Some(host) = inner.given.host.clone() else {
            return;
        };
        let item = |command: &str, title: &str| MenuLine::Item {
            command: command.into(),
            title: inner.given.text(title),
            available: true,
        };
        let lines = vec![
            item(SHOW_ANNOTATED, "commands.diff-show-commit"),
            item(ANNOTATE_PREVIOUS, "commands.diff-annotate-previous"),
            MenuLine::Separator,
            item(ANNOTATE, "diff.close-annotations"),
        ];
        drop(inner);
        host.open_menu(at, lines);
    }

    /// Shows who changed the lines, or hides it; the tabs that open next do the same in this run.
    pub(super) fn toggle_authors(&self) {
        let is_on = !self.inner.borrow().is_annotated;
        self.source.set_annotated(is_on);
        {
            let mut inner = self.inner.borrow_mut();
            inner.is_annotated = is_on;
            inner.authors = Rc::default();
            inner.version += 1;
        }
        if is_on {
            self.ask_for_authors();
        }
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::text::{Position, Range};

    use super::*;

    fn one(first: u32, end: u32, author: &str) -> Annotation {
        Annotation {
            lines: Range::new(Position::new(first, 0), Position::new(end, 0)),
            revision: format!("of {author}"),
            author: author.into(),
            time: 1_798_113_600,
            summary: String::new(),
        }
    }

    /// GT-133: a side has its own authors; the lines of the working file that did not change have the ones of the old side,
    /// a changed one has none.
    #[test]
    fn g47_gt133_who_changed_the_lines_of_a_side() {
        let of_a_file = Authors {
            old: vec![one(0, 2, "Anna"), one(3, 5, "Boris")],
            new: Vec::new(),
        };
        let at = |authors: &Authors, row: Row, old: bool| {
            authors.at(row, old).map(|one| one.author.clone())
        };
        let same = Row::Same { old: 1, new: 7 };
        assert_eq!(at(&of_a_file, same, true).as_deref(), Some("Anna"));
        assert_eq!(at(&of_a_file, same, false).as_deref(), Some("Anna"));
        assert_eq!(at(&of_a_file, Row::Same { old: 2, new: 2 }, true), None);
        let changed = Row::Changed {
            group: 0,
            old: Some(4),
            new: Some(4),
        };
        assert_eq!(at(&of_a_file, changed, true).as_deref(), Some("Boris"));
        assert_eq!(at(&of_a_file, changed, false), None);
        let of_a_commit = Authors {
            old: Vec::new(),
            new: vec![one(4, 5, "Clara")],
        };
        assert_eq!(at(&of_a_commit, changed, false).as_deref(), Some("Clara"));
        assert_eq!(at(&of_a_commit, changed, true), None);
        assert!(written(&one(0, 1, "A very long name")).ends_with(" A very long…"));
    }
}
