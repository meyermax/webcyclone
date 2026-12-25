//! The lines of the groups with a flag each, in a tab of a commit (G5, GT-26, docs/decisions/0196): Split Chunks into
//! Smaller Parts shows them in a lane of their own beside the flag of the group. A row of two columns has one flag for the
//! line that goes and the one that comes. The arrows take the keys from line to line, Space chooses the line.

use std::rc::Rc;

use rune::{El, Tx, TxHandler, row};
use webcyclone_plugin_api::texts::Message;

use super::{Core, Go, draw::Drawing, rows::Row};
use crate::{
    commit::{Check, Resolved},
    diff::{Difference, Lines},
    views::parts::{self, SMALL_BOX},
};

/// The key of the flag of a line, by its group and its row in the group.
pub fn line_key(group: usize, line: usize) -> String {
    format!("diff-line-{group}-{line}")
}

/// The lines that a row shows, and which group; nothing for an unchanged line. The places of the lines are the ones in the
/// group of git, which a shown group may be a part of (G19): a commit takes lines of that one.
fn of_row(row: Row, difference: &Difference) -> Option<(usize, Lines)> {
    let Row::Changed { group, old, new } = row else {
        return None;
    };
    let of = difference.exact().get(difference.exact_of(group))?;
    let lines = Lines {
        old: old.map(|line| line - of.old.start).into_iter().collect(),
        new: new.map(|line| line - of.new.start).into_iter().collect(),
    };
    Some((group, lines))
}

/// The flag of these lines of a group.
fn check(state: &Resolved, lines: &Lines) -> Check {
    match state {
        Resolved::In => Check::Checked,
        Resolved::Out | Resolved::Undecided => Check::Unchecked,
        Resolved::Part(left_out) if !left_out.has_some(lines) => Check::Checked,
        Resolved::Part(left_out) if left_out.has(lines) => Check::Unchecked,
        Resolved::Part(_) => Check::Partial,
    }
}

impl Core {
    /// Split Chunks into Smaller Parts (`git.diff-by-lines`): the lines get their flags, or lose them; the tabs that open
    /// next do the same.
    pub(super) fn toggle_by_lines(&self) {
        if self.commit().is_none() {
            return;
        }
        let mut inner = self.inner.borrow_mut();
        inner.by_lines = !inner.by_lines;
        inner.line = None;
        inner.version += 1;
        self.source.set_by_lines(inner.by_lines);
    }

    /// Puts the lines of a row in the commit or leaves them out; the row is where the keys are.
    pub(super) fn choose_line(&self, index: usize, chosen: bool) {
        let Some(commit) = self.commit() else {
            return;
        };
        let mut inner = self.inner.borrow_mut();
        let (Some(row), Some(compared)) = (inner.rows.get(index), inner.compared()) else {
            return;
        };
        let difference = compared.difference.clone();
        let Some((group, lines)) = of_row(row, &difference) else {
            return;
        };
        inner.stand_at(index, group);
        *self.together.pressed.borrow_mut() = Some((inner.key.clone(), group));
        let exact = difference.exact_of(group);
        if let (Some(key), Some(of)) = (inner.keys.get(exact), difference.exact().get(exact)) {
            commit.set_lines(&inner.key.path, &inner.keys, (*key, of), &lines, chosen);
        }
    }

    /// Space: the line the keys are at in the commit, or out of it. `false`: they are at none.
    pub(super) fn toggle_current_line(&self) -> bool {
        let Some(states) = self.group_states().filter(|_| self.can_choose()) else {
            return false;
        };
        let inner = self.inner.borrow();
        let Some(index) = inner.row_of_the_keys() else {
            return false;
        };
        let compared = inner.compared();
        let found = inner
            .rows
            .get(index)
            .and_then(|row| of_row(row, &compared?.difference));
        let Some((state, lines)) =
            found.and_then(|(group, lines)| Some((states.get(group)?, lines)))
        else {
            return false;
        };
        let chosen = check(state, &lines) != Check::Checked;
        drop(inner);
        self.choose_line(index, chosen);
        true
    }

    /// The keys go to the next changed line, or the one before; from the group they were at, else from the end they come
    /// from. The line is in sight then. `false`: the lines have no flags, and the arrows scroll.
    pub(super) fn step_line(&self, forward: bool) -> bool {
        let mut inner = self.inner.borrow_mut();
        if !inner.by_lines || self.source.commit().is_none() || !inner.key.for_commit {
            return false;
        }
        let rows = inner.rows.clone();
        // A line that goes on below itself has one flag, at its first row.
        let is_changed = |index: &usize| {
            matches!(rows.get(*index), Some(Row::Changed { .. })) && rows.part(*index) == 0
        };
        let count = rows.count();
        let next = match (inner.row_of_the_keys(), forward) {
            (Some(at), true) => (at + 1..count).find(is_changed),
            (Some(at), false) => (0..at).rev().find(is_changed),
            (None, _) if inner.current.is_some() => {
                inner.current.and_then(|group| rows.of_group(group))
            }
            (None, true) => (0..count).find(is_changed),
            (None, false) => (0..count).rev().find(is_changed),
        };
        let Some((index, Row::Changed { group, .. })) =
            next.and_then(|index| Some((index, rows.get(index)?)))
        else {
            return true;
        };
        inner.stand_at(index, group);
        let (line, top, height) = (self.line.get(), self.offset.get(), self.viewport.get());
        let y = index as f32 * line;
        let is_in_sight = y >= top && y + line <= top + height;
        if line > 0. && !is_in_sight {
            let to = if y < top { y } else { y + line - height };
            let row = (to / line).floor();
            inner.go = Some(Go {
                row: row as usize,
                shift: to - row * line,
            });
        }
        true
    }
}

impl super::Inner {
    /// The row the keys are at among the flags of the lines.
    fn row_of_the_keys(&self) -> Option<usize> {
        let first = self.rows.of_group(self.current?)?;
        self.by_lines.then_some(first + self.line?)
    }

    fn stand_at(&mut self, index: usize, group: usize) {
        self.current = Some(group);
        let first = self.rows.of_group(group);
        self.line = first.and_then(|first| index.checked_sub(first));
        self.version += 1;
    }
}

impl Drawing {
    /// How wide the lane of the flags of the lines is; there is none without them.
    pub(super) fn lines_lane(&self) -> f32 {
        match self.by_lines && self.states.is_some() {
            true => self.look.code_line,
            false => 0.,
        }
    }

    /// The place of a row in that lane: with a flag at a changed line.
    pub(super) fn line_flag(self: &Rc<Self>, index: usize, row_: Row) -> El {
        let place = row().w(self.lines_lane()).h_full().shrink_by(0.);
        if !self.by_lines || self.goes_on(index) {
            return place;
        }
        let found = of_row(row_, &self.difference);
        let state = found.as_ref().and_then(|(group, _)| {
            let states = self.states.as_ref()?;
            states.get(*group)
        });
        let (Some((group, lines)), Some(state)) = (&found, state) else {
            return place;
        };
        let at = index - self.rows.of_group(*group).unwrap_or(index);
        let label = match row_ {
            Row::Changed { new: Some(new), .. } => {
                Message::new("commit.include-line").with("line", (new + 1).to_string())
            }
            Row::Changed { old: Some(old), .. } => {
                Message::new("commit.include-deleted-line").with("line", (old + 1).to_string())
            }
            _ => return place,
        };
        let check = check(state, lines);
        let picture = parts::flag(&self.given, check, self.can_choose, SMALL_BOX, &self.look);
        let mut flag = row()
            .key(line_key(*group, at))
            .label(self.given.message(&label))
            .grow(1.)
            .h_full()
            .center()
            .radius(4.)
            .child(picture);
        if self.current == Some(*group) && self.line_of_the_keys == Some(at) {
            flag = flag.fill(self.look.accent().alpha(0.15));
        }
        let flag = parts::checkbox(flag, check);
        place.child(match self.can_choose {
            true => {
                let core = self.core.clone();
                flag.on_press(TxHandler::any(move |tx: &mut Tx| {
                    tx.focus(core.together.root, false);
                    core.choose_line(index, check != Check::Checked);
                }))
            }
            false => flag.disabled(true),
        })
    }
}
