//! The preview of a Markdown text (L5, LG-077, ED-143, docs/decisions/0208): beside the text, under it or instead of it, as
//! the buttons in the corner say. It is drawn by the view of rune-kit from the text of the tab, so it follows every key;
//! nothing of it runs, and nothing is loaded from the network ([`pictures`], [`diagrams`]).
//!
//! The text and its preview are scrolled together ([`Scrolls`]): [`pieces`] says where the blocks of the preview begin in the
//! text, and the last frame says where they were drawn. A box of a list of tasks is a press in the text.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
};

use rune::{ScrollPos, ScrollSource, Tx};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        manifest::Contribution,
        settings::{Setting, SettingChoice, Settings as _},
        values::{Value, ValueKind},
    },
    is_for_agent,
};

use super::{
    Editor, Tab,
    code_view::{
        rows::Rows,
        settings::{choice, is_on},
    },
    edits,
    language::{link, tools},
    no_editor, plugin, sight,
    splits::view::enter_tab,
    take_focus,
    view::PAD_Y,
};
use crate::{bell::Bell, key_contexts, window::State};

pub mod addresses;
pub mod diagrams;
pub mod edit;
pub mod html;
pub mod pictures;
pub mod pieces;
pub mod provider;
#[cfg(test)]
mod tests;
pub mod view;

use addresses::Address;
use pictures::Pictures;
use pieces::Pieces;

/// Only the text, both, only the preview.
pub const TEXT: &str = "editor.markdown-text";
pub const BOTH: &str = "editor.markdown-both";
pub const PREVIEW: &str = "editor.markdown-preview";
/// The preview goes under the text or beside it.
pub const TURN: &str = "editor.markdown-turn";

/// What a text opens with, and where the preview is.
pub const LAYOUT: &str = "editor.markdown-layout";
pub const BELOW: &str = "editor.markdown-below";
pub const TOGETHER: &str = "editor.markdown-scroll-together";
/// How big the letters of the preview are.
pub const SIZE: &str = "editor.markdown-size";
const SIZES: std::ops::RangeInclusive<f64> = 8. ..=40.;
const SIZE_STANDARD: f64 = 14.;

/// What the keys know a tab by that has no text in sight ([`key_contexts::VIEW`]): the commands of a text do nothing to one
/// that the person does not see.
pub const VIEW: &str = "editor.markdown";

/// The preview of a longer text is not made.
const LONGEST: usize = 1024 * 1024;
/// A text up to this is read again with every key; a longer one, no more than once in a while.
const AT_ONCE: usize = 128 * 1024;
const WHILE: f64 = 0.3;
/// For how many frames the preview is waited for to have the blocks it was scrolled to.
const TRIES: u8 = 4;

/// What of a Markdown text is in sight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    Text,
    #[default]
    Both,
    Preview,
}

impl Layout {
    pub const ALL: [Self; 3] = [Self::Text, Self::Both, Self::Preview];

    /// The value of [`LAYOUT`].
    const fn value(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Both => "both",
            Self::Preview => "preview",
        }
    }

    pub const fn command(self) -> &'static str {
        match self {
            Self::Text => TEXT,
            Self::Both => BOTH,
            Self::Preview => PREVIEW,
        }
    }

    /// The key of its name among the choices of [`LAYOUT`].
    const fn name_key(self) -> &'static str {
        match self {
            Self::Text => "editor.markdown.layouts.text",
            Self::Both => "editor.markdown.layouts.both",
            Self::Preview => "editor.markdown.layouts.preview",
        }
    }

    fn has_text(self) -> bool {
        self != Self::Preview
    }

    fn has_preview(self) -> bool {
        self != Self::Text
    }
}

/// What the window keeps.
pub struct Window {
    /// How much of the place the text has beside its preview.
    pub share: f32,
    /// The tab that came to the front takes the focus, and its text may be out of sight.
    wants_focus: bool,
    pub toolbar: edit::toolbar::Toolbar,
    /// The part of a table that is dragged.
    pub carried: Option<edit::handles::Carried>,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            share: 0.5,
            wants_focus: false,
            toolbar: edit::toolbar::Toolbar::default(),
            carried: None,
        }
    }
}

/// What a tab keeps.
#[derive(Default)]
pub struct Preview {
    /// What the person chose for it; `None`: what the setting says.
    chosen: Option<Layout>,
    shown: Option<Shown>,
    /// Since when the text is newer than what is shown.
    waits: Option<f64>,
    scrolls: Rc<Scrolls>,
    diagrams: diagrams::Diagrams,
}

/// The text the preview is made of.
struct Shown {
    text: Arc<str>,
    /// Where what is shown begins: the settings of a page before its text are not a part of it.
    start: usize,
    pieces: Pieces,
    pictures: Pictures,
}

impl Shown {
    fn body(&self) -> &str {
        &self.text[self.start..]
    }

    fn is_too_long(&self) -> bool {
        self.text.len() > LONGEST
    }
}

/// Where the text and the preview are scrolled to, and who goes after whom.
#[derive(Default)]
struct Scrolls {
    /// Where the text was at the last look.
    text: Cell<Option<f32>>,
    /// The text was scrolled for the preview: where it stops is no wish of the person.
    is_sent: Cell<bool>,
    /// The person scrolled the preview last, and the text goes after it.
    leads: Cell<bool>,
    /// The other one has to go after the one that leads.
    asks: Cell<bool>,
    /// The next scroll of the preview is one of the person: they pressed a link.
    by_a_link: Cell<bool>,
    /// The preview: how far it is scrolled, how far it goes and how high its place is.
    now: Cell<f32>,
    most: Cell<f32>,
    room: Cell<f32>,
    /// It was drawn anew, and Rune forgot where it was.
    back: Cell<Option<f32>>,
    /// Where the blocks that are drawn were in the last frame.
    seen: RefCell<Seen>,
    /// A block near the ones that are drawn.
    near: Cell<usize>,
    tries: Cell<u8>,
}

/// Blocks of the preview, one after another: the number of the first one, then the top and the height of each.
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    first: usize,
    places: Vec<[f32; 2]>,
}

impl Seen {
    /// Where a block ends: where the next one begins.
    fn end_of(&self, at: usize) -> f32 {
        let [top, height] = self.places[at];
        self.places
            .get(at + 1)
            .map_or(top + height, |[top, _]| *top)
    }

    /// How far down a place of a block is; `None`: it is not drawn.
    fn point_of(&self, block: usize, share: f32) -> Option<f32> {
        let at = block.checked_sub(self.first)?;
        let [top, _] = *self.places.get(at)?;
        Some(top + share * (self.end_of(at) - top))
    }

    /// The block at a point and how much of it is above; `None`: there are blocks that are not drawn between. The preview has
    /// `count` blocks.
    fn at(&self, point: f32, count: usize) -> Option<(usize, f32)> {
        let last = self.places.len().checked_sub(1)?;
        let next = self.places.partition_point(|[top, _]| *top <= point);
        let is_before = next == 0 && self.first > 0;
        let is_after = next > last && self.first + last + 1 < count && point > self.end_of(last);
        if is_before || is_after {
            return None;
        }
        let at = next.saturating_sub(1);
        let ([top, _], end) = (self.places[at], self.end_of(at));
        let share = (point - top) / (end - top).max(f32::EPSILON);
        Some((self.first + at, share.clamp(0., 1.)))
    }
}

/// A place that is scrolled: what is `total` high and goes up by `most` at the end. What is at the same share of the
/// viewport as the scroll is of the way stands beside each other, so both begin and end together.
#[derive(Clone, Copy, Debug)]
struct Way {
    most: f32,
    total: f32,
}

impl Way {
    /// The point of the content beside the other side when it is scrolled to `now`.
    fn point(self, now: f32) -> f32 {
        match self.most > 0. {
            true => now * self.total / self.most,
            false => 0.,
        }
    }

    fn scroll(self, point: f32) -> f32 {
        let scroll = point * self.most / self.total.max(1.);
        scroll.clamp(0., self.most.max(0.))
    }
}

/// The lines of a text in points.
struct Lines<'a> {
    rows: &'a Rows,
    line: f32,
}

impl Lines<'_> {
    fn way(&self, room: f32) -> Way {
        let total = 2. * PAD_Y + self.rows.count() as f32 * self.line;
        Way {
            most: (total - room).max(0.),
            total,
        }
    }

    fn at(&self, point: f32) -> f32 {
        let row = ((point - PAD_Y) / self.line).max(0.);
        let last = self.rows.count().saturating_sub(1);
        if row as usize > last {
            return self.rows.line_at(last).0 as f32 + 1.;
        }
        let (line, part) = self.rows.line_at(row as usize);
        let height = self.rows.height_of(line).max(1) as f32;
        line as f32 + (part as f32 + row.fract()) / height
    }

    fn point_of(&self, at: f32) -> f32 {
        let line = at as usize;
        let row = self.rows.of(line) as f32 + at.fract() * self.rows.height_of(line) as f32;
        PAD_Y + row * self.line
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let anywhere = format!(
        "{} || {} == {VIEW}",
        key_contexts::EDITOR,
        key_contexts::VIEW
    );
    let commands = [
        (TEXT, "editor.markdown.commands.text"),
        (BOTH, "editor.markdown.commands.both"),
        (PREVIEW, "editor.markdown.commands.preview"),
        (TURN, "editor.markdown.commands.turn"),
    ];
    let commands = commands.into_iter().map(|(id, title)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(anywhere.clone()),
            parameters: Vec::new(),
        })
    });
    let setting = |key: &str, kind, default, description: &str| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description.into(),
        choices: Vec::new(),
        program: false,
    };
    let layouts = Layout::ALL.map(|layout| SettingChoice {
        value: Value::Text(layout.value().into()),
        title_key: layout.name_key().into(),
    });
    let first = Value::Text(Layout::default().value().into());
    let settings = [
        Setting {
            choices: layouts.into(),
            ..setting(
                LAYOUT,
                ValueKind::Text,
                first,
                "editor.markdown.settings.layout",
            )
        },
        setting(
            BELOW,
            ValueKind::Boolean,
            Value::Boolean(false),
            "editor.markdown.settings.below",
        ),
        setting(
            TOGETHER,
            ValueKind::Boolean,
            Value::Boolean(true),
            "editor.markdown.settings.together",
        ),
        setting(
            SIZE,
            ValueKind::Number,
            Value::Number(SIZE_STANDARD),
            "editor.markdown.settings.size",
        ),
    ];
    let settings = settings.into_iter().map(Contribution::from);
    commands
        .chain(settings)
        .chain(edit::commands::contributions())
        .collect()
}

/// Whether the text of a tab has a preview.
fn is_markdown(tab: &Tab) -> bool {
    tab.language == "markdown"
}

/// What of a tab is in sight. Beside its old version (G18) a text has no room for a preview.
pub fn layout_of(settings: Option<&SettingsStore>, tab: &Tab) -> Layout {
    if !is_markdown(tab) || tab.parts.beside.is_open {
        return Layout::Text;
    }
    if let Some(chosen) = tab.parts.markdown.chosen {
        return chosen;
    }
    let wanted = settings.map(|settings| choice(settings, LAYOUT));
    let wanted = Layout::ALL
        .into_iter()
        .find(|layout| wanted.as_deref() == Some(layout.value()));
    wanted.unwrap_or(match settings {
        Some(_) => Layout::default(),
        None => Layout::Text,
    })
}

fn settings_of(editor: &Editor) -> Option<&SettingsStore> {
    editor.link.as_ref().map(|link| &link.settings)
}

/// Whether the text of the tab in front is out of sight, behind its preview.
pub fn hides_the_text(editor: &Editor) -> bool {
    let front = editor.front();
    front.is_some_and(|tab| !layout_of(settings_of(editor), tab).has_text())
}

fn size_of(settings: &SettingsStore) -> f32 {
    match settings.get(SIZE.into()) {
        Ok(Value::Number(size)) if SIZES.contains(&size) => size as f32,
        _ => SIZE_STANDARD as f32,
    }
}

pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<Result<(), ApiError>> {
    if let Some(done) = edit::commands::run(s, command) {
        return Some(done);
    }
    let layout = Layout::ALL.into_iter().find(|it| it.command() == command);
    if layout.is_none() && command != TURN {
        return None;
    }
    let Some(id) = s
        .editor
        .front()
        .filter(|tab| is_markdown(tab))
        .map(|tab| tab.id)
    else {
        return Some(Err(no_editor(command)));
    };
    match layout {
        Some(layout) => put(s, id, layout, tx),
        None => super::code_view::settings::toggle(s, BELOW),
    }
    Some(Ok(()))
}

/// Shows the text of a tab, its preview or both. What comes stands where the other one was.
pub(super) fn put(s: &mut State, id: u64, layout: Layout, tx: &mut Tx) {
    let line = s.code_font.style().line_px();
    let editor = &mut s.editor;
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let before = layout_of(settings_of(editor), tab);
    let scrolls = tab.parts.markdown.scrolls.clone();
    if !before.has_text() && layout.has_text() {
        let room = editor.height.points_of(id);
        if let Some(to) = place_of_the_text(tab, line, room) {
            let [x, _] = tab.scroll.get();
            tab.scroll.set([x, to]);
            scrolls.is_sent.set(true);
            sight::show(editor, id, tx);
        }
    }
    if !before.has_preview() && layout.has_preview() {
        scrolls.leads.set(false);
        scrolls.asks.set(true);
    }
    if let Some(tab) = editor.tab_mut(id) {
        tab.parts.markdown.chosen = Some(layout);
        // The old version beside the text gives its place to the preview.
        if layout.has_preview() {
            tab.parts.beside.close();
        }
    }
    match layout.has_text() {
        true => {
            take_focus(editor);
        }
        false => tx.focus(view::scroll_key(id), false),
    }
}

/// Another tab came to the front.
pub(super) fn came_to_the_front(editor: &mut Editor, _before: Option<u64>) {
    editor.parts.markdown.wants_focus = true;
}

/// The files that `is_touched` names changed on the disk: the pictures of the previews are read again.
pub(super) fn look_again(editor: &Editor, is_touched: impl Fn(&str) -> bool) {
    let Some(paths) = editor.link.as_ref().map(|link| link.paths.clone()) else {
        return;
    };
    for tab in &editor.tabs {
        if let Some(shown) = &tab.parts.markdown.shown {
            shown.pictures.look_again(|file: &Path| {
                let name = paths.name(&file.to_string_lossy());
                name.is_ok_and(|name| is_touched(&name))
            });
        }
    }
}

/// The start of a frame, when the texts are versions of their documents: the previews in sight get the texts of now, and
/// the side that is behind goes after the other one.
pub(super) fn tick(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let line = s.code_font.style().line_px();
    let bell = s.bell.clone();
    let editor = &mut s.editor;
    if std::mem::take(&mut editor.parts.markdown.wants_focus)
        && hides_the_text(editor)
        && let Some(front) = editor.front
    {
        tx.focus(view::scroll_key(front), false);
    }
    let groups = editor.parts.splits.layout().groups();
    let fronts: Vec<u64> = groups.iter().filter_map(|group| group.front()).collect();
    let mut changed = edit::toolbar::tick(editor, now, tx);
    for id in fronts {
        let settings = settings_of(editor);
        let layout = editor.tab(id).map(|tab| layout_of(settings, tab));
        let Some(layout) = layout.filter(|layout| layout.has_preview()) else {
            continue;
        };
        let is_together = settings.is_none_or(|settings| is_on(settings, TOGETHER));
        changed |= renew(editor, id, &bell, now, tx);
        let room = editor.height.points_of(id);
        let is_wanted = editor.wanted_in_sight == Some(id);
        let Some(tab) = editor.tab(id) else {
            continue;
        };
        let scrolls = &tab.parts.markdown.scrolls;
        if let Some(back) = scrolls.back.take() {
            tx.scroll_to_instant(view::scroll_key(id), 0., back);
        }
        if layout == Layout::Preview && is_wanted {
            show_the_caret(tab, tx);
        }
        // Without its text the preview goes only where the text was when it came.
        if is_together || layout == Layout::Preview {
            changed |= follow(tab, layout, line, room, tx);
        }
    }
    changed
}

/// The preview gets the text of now, a long one after a while; whether there is something else to draw.
fn renew(editor: &mut Editor, id: u64, bell: &Bell, now: f64, tx: &mut Tx) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let (runtime, root) = (link.runtime.clone(), link.paths.root().to_owned());
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let preview = &mut tab.parts.markdown;
    let shown = preview.shown.as_ref();
    let has_drawn = shown.is_some_and(|shown| shown.pictures.poll());
    if shown.is_some_and(|shown| Arc::ptr_eq(&shown.text, &tab.snapshot)) {
        preview.waits = None;
        return has_drawn;
    }
    let is_long = tab.snapshot.len() > AT_ONCE;
    if shown.is_some() && is_long {
        let since = *preview.waits.get_or_insert(now);
        if now < since + WHILE {
            tx.wake_at(since + WHILE);
            return has_drawn;
        }
    }
    preview.waits = None;
    let pictures = shown.map(|shown| shown.pictures.clone());
    let pictures = pictures.filter(|pictures| pictures.are_of(&tab.file));
    let pictures = pictures.unwrap_or_else(|| Pictures::new(&tab.file, &root, runtime, bell));
    let text = tab.snapshot.clone();
    let start = html::settings_before(&text);
    let pieces = match text.len() > LONGEST {
        true => Pieces::default(),
        false => {
            let before = text[..start].matches('\n').count();
            Pieces::of(&text[start..], before, &html::transform())
        }
    };
    preview.shown = Some(Shown {
        text,
        start,
        pieces,
        pictures,
    });
    // At the end of a text the person sees what they write there.
    let scrolls = &preview.scrolls;
    let is_at_the_end = scrolls.most.get() > 0. && scrolls.now.get() >= scrolls.most.get() - 1.;
    if is_at_the_end {
        scrolls.asks.set(true);
    }
    true
}

/// A command moved the caret, and the text is out of sight: its line comes into sight in the preview.
fn show_the_caret(tab: &Tab, tx: &mut Tx) {
    let preview = &tab.parts.markdown;
    let block = preview.shown.as_ref().and_then(|shown| {
        Some((
            shown.pieces.at(tab.caret_line as f32)?,
            shown.pieces.count(),
        ))
    });
    if let Some(((block, _), count)) = block {
        preview.scrolls.near.set(block);
        preview.scrolls.leads.set(true);
        let above = preview.scrolls.room.get() / 3.;
        tx.scroll_key_to(view::block_path(tab.id, count, block), above);
    }
}

/// Where the text stands when it is beside its preview as that is scrolled now.
fn place_of_the_text(tab: &Tab, line: f32, room: f32) -> Option<f32> {
    let preview = &tab.parts.markdown;
    let (scrolls, pieces) = (&preview.scrolls, &preview.shown.as_ref()?.pieces);
    let rows = tab.rows();
    let lines = Lines { rows: &rows, line };
    let way = lines.way(room);
    let (now, of_the_preview) = (scrolls.now.get(), scrolls.way());
    if of_the_preview.most <= 0. || now <= 0. {
        return Some(0.);
    }
    // The ends of both are seen together.
    if now >= of_the_preview.most - 1. {
        return Some(way.most);
    }
    let point = of_the_preview.point(now);
    let (block, share) = scrolls.seen.borrow().at(point, pieces.count())?;
    let at = pieces.line_of(block, share)?;
    Some(way.scroll(lines.point_of(at)))
}

impl Scrolls {
    fn way(&self) -> Way {
        let most = self.most.get();
        Way {
            most,
            total: most + self.room.get(),
        }
    }

    /// Whether what asks for another scroll may ask once more: the blocks it is for are drawn in the next frames.
    fn tries_again(&self) -> bool {
        let tries = self.tries.get();
        self.tries.set(if tries < TRIES { tries + 1 } else { 0 });
        self.asks.set(tries < TRIES);
        tries < TRIES
    }
}

/// Scrolls the side that is behind; whether another frame is needed for it.
fn follow(tab: &Tab, layout: Layout, line: f32, room: f32, tx: &mut Tx) -> bool {
    let preview = &tab.parts.markdown;
    let scrolls = &preview.scrolls;
    let Some(shown) = &preview.shown else {
        return false;
    };
    if line <= 0. || room <= 0. || shown.pieces.count() == 0 {
        return false;
    }
    let [x, now] = tab.scroll.get();
    if scrolls.text.replace(Some(now)) == Some(now) {
        scrolls.is_sent.set(false);
    } else if !scrolls.is_sent.take() {
        scrolls.leads.set(false);
        scrolls.asks.set(true);
    }
    if !scrolls.asks.take() {
        return false;
    }
    if scrolls.leads.get() {
        if !layout.has_text() {
            return false;
        }
        let Some(to) = place_of_the_text(tab, line, room) else {
            return scrolls.tries_again();
        };
        scrolls.tries.set(0);
        if (to - now).abs() >= 0.5 {
            scrolls.is_sent.set(true);
            tx.scroll_to_instant(super::view::scroll_key(tab.id), x, to);
        }
        return false;
    }
    let rows = tab.rows();
    let lines = Lines { rows: &rows, line };
    let way = lines.way(room);
    let of_the_preview = scrolls.way();
    let to = if way.most <= 0. || now <= 0. {
        // A text without a scroll says nothing of its preview.
        match layout.has_text() && way.most <= 0. {
            true => scrolls.now.get(),
            false => 0.,
        }
    } else if now >= way.most - 1. {
        of_the_preview.most
    } else {
        let Some((block, share)) = shown.pieces.at(lines.at(way.point(now))) else {
            return false;
        };
        let point = scrolls.seen.borrow().point_of(block, share);
        let Some(point) = point else {
            scrolls.near.set(block);
            let path = view::block_path(tab.id, shown.pieces.count(), block);
            tx.scroll_key_to(path, 0.);
            return scrolls.tries_again();
        };
        of_the_preview.scroll(point)
    };
    scrolls.tries.set(0);
    if (to - scrolls.now.get()).abs() >= 0.5 {
        tx.scroll_to_instant(view::scroll_key(tab.id), 0., to);
    }
    false
}

/// Hears where the preview of a tab is scrolled to.
fn heard(tab: &Tab, bell: &Bell) -> impl Fn(ScrollPos) + 'static {
    let (scrolls, bell) = (tab.parts.markdown.scrolls.clone(), bell.clone());
    move |at: ScrollPos| {
        let ([_, now], [_, most], [_, room]) = (at.offset, at.max, at.viewport);
        let before = scrolls.now.replace(now);
        let is_as_high = scrolls.most.replace(most) == most;
        let is_as_high = (scrolls.room.replace(room) == room) && is_as_high;
        let is_of_the_person = matches!(
            at.source,
            ScrollSource::Direct | ScrollSource::Momentum | ScrollSource::EdgeReturn
        );
        let is_moved = now != before;
        if is_moved && at.source == ScrollSource::None && now == 0. {
            scrolls.back.set(Some(before));
            bell.ring();
        } else if is_moved && (is_of_the_person || scrolls.by_a_link.take()) {
            scrolls.leads.set(true);
            scrolls.asks.set(true);
            bell.ring();
        } else if !is_as_high {
            // It is as high as the pictures and the lines that were read make it: the other side goes to its new place.
            scrolls.asks.set(true);
            bell.ring();
        }
    }
}

/// A box of a list of tasks was pressed: it is a sign in the text, at a byte of what is shown.
fn check(s: &mut State, id: u64, at: usize, is_checked: bool) {
    enter_tab(&mut s.editor, id);
    let editor = &mut s.editor;
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let shown = tab.parts.markdown.shown.as_ref();
    let Some(at) = shown.map(|shown| shown.start + at) else {
        return;
    };
    // The text may be another one since the frame that was pressed.
    let is_there = shown.is_some_and(|shown| *shown.text == *tab.edit.text)
        && tab
            .edit
            .text
            .get(at..at + 3)
            .is_some_and(|sign| sign.starts_with('[') && sign.ends_with(']'));
    if !is_there {
        return;
    }
    let sign = if is_checked { "x" } else { " " };
    let wanted = editor.wanted_in_sight;
    edits::make(editor, id, &[(at + 1..at + 2, sign.to_owned())], None);
    // The person looks at the box, not at the caret.
    editor.wanted_in_sight = wanted;
}

/// A link of a preview was pressed: a heading of the text comes into sight, a file opens here, a page in the browser.
fn press(s: &mut State, id: u64, address: &str, tx: &mut Tx) {
    if is_for_agent() {
        return;
    }
    enter_tab(&mut s.editor, id);
    let Some(tab) = s.editor.tab(id) else {
        return;
    };
    let paths = s.editor.link.as_ref().map(|link| link.paths.clone());
    let leads = paths.and_then(|paths| {
        let address = addresses::of(address, &tab.file, paths.root())?;
        Some((address, paths))
    });
    match leads {
        Some((Address::Page(page), _)) => return link::open_address(s, &page, tx),
        Some((Address::Heading(heading), _)) => {
            let preview = &tab.parts.markdown;
            let shown = preview.shown.as_ref();
            let block = shown.and_then(|shown| {
                let block = shown.pieces.heading(&heading)?;
                Some((block, shown.pieces.count()))
            });
            if let Some((block, count)) = block {
                preview.scrolls.near.set(block);
                preview.scrolls.by_a_link.set(true);
                tx.scroll_key_to(view::block_path(id, count, block), 0.);
                return;
            }
        }
        Some((Address::File { file, line }, paths)) => {
            if let Ok(name) = paths.name(&file.to_string_lossy()) {
                let mut place = vec![Argument::new(plugin::PATH, name.as_str())];
                if let Some(line) = line {
                    place.push(Argument::new(plugin::LINE, i64::from(line)));
                    place.push(Argument::new(plugin::CHARACTER, 0_i64));
                }
                if let Some(project) = &s.project {
                    project.runner.run_with(plugin::OPEN_FILE, place);
                }
                return;
            }
        }
        None => {}
    }
    let said = t!("editor.markdown.no_place", link = address);
    tools::say(&mut s.editor, said.into_owned());
}
