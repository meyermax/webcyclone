//! The version of version control beside the text (G18, GT-136, docs/decisions/0198): the document at the right is the one
//! of every other tab, with its completion, its problems and its undo, and at the left is the text it is compared with.
//! Edit of a tab of a difference opens the file so: a mistake is mended where it was seen.
//!
//! The two scroll together ([`across`]); each change has an arrow that takes it back, or with Cmd puts the old lines
//! after the new ones. The changes are the ones of the marks before the numbers ([`super::changes`]).

use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, OnceLock},
};

use rune::{ScrollPos, ScrollSource, Tx};
use webcyclone_core::{
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        values::{Value, ValueKind},
    },
    line_changes::Base,
};
use webcyclone_view_api::CodeKinds;

use super::{
    Editor, Tab,
    code::kinds_of,
    code_view::rows::Rows,
    no_editor, plugin,
    view::{PAD_Y, scroll_key},
};
use crate::{bell::Bell, key_contexts::EDITOR, window::State};

mod across;
#[cfg(test)]
mod tests;
pub mod view;

use across::{Side, across};

/// Opens the old version beside the text in front, or closes it.
pub const COMPARE: &str = "editor.compare-beside";
/// Opens a file with it: what Edit of a difference runs.
pub const EDIT: &str = "editor.edit-beside";
const PATH: &str = "path";
const LINE: &str = "line";

/// Where in the viewport the lines stand beside each other, from its top: what the person reads is there, not at the edge.
const ANCHOR: f32 = 1. / 3.;
/// A text longer than this has no colors on the old side.
const LARGEST_COLORED: usize = 2 * 1024 * 1024;

/// What the window keeps: the file that opens with its old version.
#[derive(Default)]
pub struct Window {
    waits: Option<String>,
}

/// What a tab keeps.
#[derive(Default)]
pub struct Beside {
    pub is_open: bool,
    scrolls: Rc<Scrolls>,
    colors: Option<Colors>,
}

/// What is known of the old text: its colors are made on a thread of the core.
struct Colors {
    of: Arc<Base>,
    kinds: Arc<OnceLock<CodeKinds>>,
    /// How many bytes its longest line has.
    longest: usize,
}

/// Where the two texts are scrolled to.
#[derive(Default)]
struct Scrolls {
    is_on: Cell<bool>,
    /// Where the person scrolled the old side to, until the next frame.
    by_the_person: Cell<Option<f32>>,
    /// How far the old side goes.
    most: Cell<f32>,
    /// The place of the text the old side stands beside.
    beside: Cell<Option<f32>>,
    /// The text was scrolled for the old side: where it stops is its place, and the old side stays.
    is_follower: Cell<bool>,
}

/// What hears the scroll of the text of a tab, for [`super::sight::follow`].
pub(super) struct Heard(Rc<Scrolls>);

impl Heard {
    pub(super) fn moved(&self, bell: &Bell) {
        if self.0.is_on.get() {
            bell.ring();
        }
    }
}

impl Beside {
    pub(super) fn heard(&self) -> Heard {
        Heard(self.scrolls.clone())
    }

    /// The kinds of the tokens of the old text, once they are known.
    fn kinds(&self) -> &[(std::ops::Range<usize>, u8)] {
        let kinds = self.colors.as_ref().and_then(|colors| colors.kinds.get());
        kinds.map_or(&[], Vec::as_slice)
    }

    fn longest(&self) -> usize {
        self.colors.as_ref().map_or(0, |colors| colors.longest)
    }

    pub(super) fn close(&mut self) {
        self.put(false);
    }

    fn put(&mut self, is_open: bool) {
        self.is_open = is_open;
        self.scrolls.is_on.set(is_open);
        self.scrolls.beside.set(None);
        if !is_open {
            self.colors = None;
        }
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    vec![
        command(
            COMPARE,
            "editor.beside.commands.compare",
            Some(EDITOR),
            Vec::new(),
        ),
        command(
            EDIT,
            "editor.beside.commands.edit",
            None,
            vec![
                parameter(PATH, ValueKind::Text, true),
                parameter(LINE, ValueKind::Integer, false),
            ],
        ),
    ]
}

pub(super) fn run(s: &mut State, command: &str, args: &[Argument]) -> Option<Result<(), ApiError>> {
    match command {
        COMPARE => {
            let Some(tab) = s.editor.front_mut() else {
                return Some(Err(no_editor(command)));
            };
            let is_open = tab.parts.beside.is_open;
            tab.parts.beside.put(!is_open);
        }
        EDIT => open(s, args),
        _ => return None,
    }
    Some(Ok(()))
}

/// The file opens as every file does; its old version comes with it ([`asked_for`]).
fn open(s: &mut State, args: &[Argument]) {
    let of = |name: &str| args.iter().find(|argument| argument.name == name);
    let Some(Value::Text(path)) = of(PATH).map(|argument| &argument.value) else {
        return;
    };
    let mut place = vec![Argument::new("path", path.as_str())];
    if let Some(Value::Integer(line)) = of(LINE).map(|argument| &argument.value) {
        place.push(Argument::new("line", *line));
        place.push(Argument::new("character", 0_i64));
    }
    s.editor.parts.beside.waits = Some(path.clone());
    if let Some(project) = &s.project {
        project.runner.run_with(plugin::OPEN_FILE, place);
    }
}

/// A file was opened by somebody: the one that waits for its old version gets it.
pub(super) fn asked_for(editor: &mut Editor, id: u64) {
    let waits = editor.parts.beside.waits.take();
    if let Some(tab) = editor.tab_mut(id)
        && waits.as_ref() == Some(&tab.name)
    {
        tab.parts.beside.put(true);
    }
}

/// The start of a frame: the side that the person did not scroll goes after the other one, and a new old text gets its
/// colors.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let line = s.code_font.style().line_px();
    let editor = &mut s.editor;
    let mut is_new = false;
    let groups = editor.parts.splits.layout().groups();
    let fronts: Vec<u64> = groups.iter().filter_map(|group| group.front()).collect();
    for id in fronts {
        let height = editor.height.points_of(id);
        let Some((tab, link)) = editor.tab_and_link(id) else {
            continue;
        };
        if !tab.parts.beside.is_open {
            continue;
        }
        let base = tab.changes.base().cloned();
        let known = tab.parts.beside.colors.as_ref().map(|colors| &colors.of);
        if let Some(base) = base
            && !known.is_some_and(|known| Arc::ptr_eq(known, &base))
        {
            is_new = true;
            let kinds = Arc::new(OnceLock::new());
            tab.parts.beside.colors = Some(Colors {
                of: base.clone(),
                kinds: kinds.clone(),
                longest: base.text().split('\n').map(str::len).max().unwrap_or(0),
            });
            if base.text().len() <= LARGEST_COLORED {
                let (language, bell) = (tab.language.clone(), s.bell.clone());
                link.runtime.spawn(Box::pin(async move {
                    let _ = kinds.set(kinds_of(&language, base.text()));
                    bell.ring();
                }));
            }
        }
        scroll(tab, line, height, tx);
    }
    is_new
}

/// Scrolls the side that is behind.
fn scroll(tab: &Tab, line: f32, height: f32, tx: &mut Tx) {
    let scrolls = &tab.parts.beside.scrolls;
    if line <= 0. || height <= 0. {
        return;
    }
    let rows = tab.rows();
    let place = Place {
        rows: &rows,
        line,
        anchor: height * ANCHOR,
        most: (2. * PAD_Y + rows.count() as f32 * line - height).max(0.),
    };
    let groups = tab.changes.groups();
    let [x, now] = tab.scroll.get();
    if let Some(old) = scrolls.by_the_person.take() {
        let to = place.of_the_text(across(groups, Side::Old, place.line_of_the_old(old)));
        let to = to.clamp(0., place.most);
        // The text is there already: nothing follows, and its next scroll is one of the person.
        if (to - now).abs() < 0.5 {
            scrolls.beside.set(Some(now));
            return;
        }
        scrolls.beside.set(Some(to));
        scrolls.is_follower.set(true);
        tx.scroll_to_instant(scroll_key(tab.id), x, to);
        return;
    }
    if scrolls.beside.get() == Some(now) {
        // The text came to where it was sent: from here on it is scrolled by the person.
        scrolls.is_follower.set(false);
        return;
    }
    scrolls.beside.set(Some(now));
    if scrolls.is_follower.take() {
        return;
    }
    let most = scrolls.most.get();
    let to = match now >= place.most - 1. && place.most > 0. {
        // The ends of both are seen together, whatever the last change is.
        true => most,
        false => place.of_the_old(across(groups, Side::New, place.line_of_the_text(now))),
    };
    tx.scroll_to_instant(view::scroll_key_of_the_old(tab.id), 0., to.clamp(0., most));
}

/// The points and the lines of the two texts.
struct Place<'a> {
    rows: &'a Rows,
    line: f32,
    anchor: f32,
    most: f32,
}

impl Place<'_> {
    /// The line of the text, with its part, that stands at the anchor when it is scrolled to `y`.
    fn line_of_the_text(&self, y: f32) -> f32 {
        let row = ((y + self.anchor - PAD_Y) / self.line).max(0.);
        let last = self.rows.count().saturating_sub(1);
        if row as usize > last {
            return row - last as f32 + self.rows.line_at(last).0 as f32;
        }
        let (line, part) = self.rows.line_at(row as usize);
        line as f32 + (part as f32 + row.fract()) / self.rows.height_of(line).max(1) as f32
    }

    /// Where the text is scrolled to when the line stands at the anchor.
    fn of_the_text(&self, at: f32) -> f32 {
        let line = at as usize;
        let row = self.rows.of(line) as f32 + at.fract() * self.rows.height_of(line) as f32;
        PAD_Y + row * self.line - self.anchor
    }

    /// The same of the old text, whose lines are rows.
    fn line_of_the_old(&self, y: f32) -> f32 {
        ((y + self.anchor - PAD_Y) / self.line).max(0.)
    }

    fn of_the_old(&self, at: f32) -> f32 {
        PAD_Y + at * self.line - self.anchor
    }
}

/// Hears the scroll of the old side.
fn scrolled(tab: &Tab, bell: &Bell) -> impl Fn(ScrollPos) + 'static {
    let (scrolls, bell) = (tab.parts.beside.scrolls.clone(), bell.clone());
    move |at: ScrollPos| {
        if scrolls.most.replace(at.max[1]) != at.max[1] {
            // How far it goes is known now: it goes to the place of the text.
            scrolls.beside.set(None);
            bell.ring();
        }
        let is_of_the_person = matches!(
            at.source,
            ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
        );
        if is_of_the_person {
            scrolls.by_the_person.set(Some(at.offset[1]));
            bell.ring();
        }
    }
}
