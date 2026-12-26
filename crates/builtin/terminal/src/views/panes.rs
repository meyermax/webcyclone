//! More than one terminal in a tab (U5, UI-146, docs/decisions/0190): they are beside each other or one under the other,
//! split again as often as a person likes. The tab is a [`Group`] of the terminals of the window; one of them has the
//! keys, and the others go on and are drawn too.
//!
//! What a terminal is drawn in is known by its place in the tab, its slot: the first one has the keys of the elements of
//! a tab with one terminal, so the focus stays where it is when a tab is split or another one comes to the front.

use std::{cell::RefCell, rc::Rc};

use rune::{Cursor, Drag, El, KeyEvent, Phase, Tx, col, el, row};
use webcyclone_plugin_api::texts::Message;
use webcyclone_view_api::{Look, MenuLine};

use super::{
    Home, Rows, Terminal, guarded,
    history::History,
    keys,
    palette::{Palette, color},
    texts,
};
use crate::{
    AGENT, CLEAR, CLOSE_OTHERS, CLOSE_TAB, COPY, COPY_COMMAND, COPY_OUTPUT, EXPLAIN, FIND,
    FOLD_OUTPUT, MOVE_DOWN, MOVE_RIGHT, NEW_TAB, OPEN_AS_EDITOR_TAB, PASTE, PAUSE, PIN, RENAME_TAB,
    RETURN_TO_WINDOW, SCROLL_TO_END, SELECT_OUTPUT, SPLIT_DOWN, SPLIT_RIGHT, UNSPLIT, kept,
    settings::RUN_SOFT_WRAP,
};

/// The room of a divider between two terminals: the pointer takes it by all of it.
const DIVIDER: f32 = 5.;
/// The least size of a part of a tab, in points.
const LEAST: f32 = 60.;

/// The words of a split in what is kept of a tab, and how many splits in one another are read.
const ROW: &str = "row";
const COLUMN: &str = "column";
const DEPTH: usize = 64;

/// The key of a divider, by its number in the tab.
pub fn divider_key(number: usize) -> String {
    format!("terminal-divider-{number}")
}

/// The key of an element of a terminal, by its slot.
pub fn in_slot(key: &str, slot: usize) -> String {
    match slot {
        0 => key.to_owned(),
        slot => format!("{key}-{slot}"),
    }
}

/// Where the terminals of a tab are.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    /// A terminal, by its id.
    Pane(usize),
    Split(Box<Split>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Split {
    /// The parts are beside each other; one under the other otherwise.
    is_row: bool,
    /// How much of the room the first part has.
    share: f32,
    parts: [Place; 2],
}

impl Place {
    /// The parts in halves.
    fn of(first: Place, second: Place, is_row: bool) -> Self {
        Self::Split(Box::new(Split {
            is_row,
            share: 0.5,
            parts: [first, second],
        }))
    }

    /// The terminals from the left to the right and from the top to the bottom: the slots.
    pub(super) fn panes(&self) -> Vec<usize> {
        match self {
            Self::Pane(id) => vec![*id],
            Self::Split(split) => split.parts.iter().flat_map(Self::panes).collect(),
        }
    }

    /// Puts `other` after a terminal, in half of its room.
    fn put_beside(self, pane: usize, other: Place, is_row: bool) -> Self {
        match self {
            Self::Pane(id) if id == pane => Self::of(Self::Pane(id), other, is_row),
            Self::Pane(id) => Self::Pane(id),
            Self::Split(split) => {
                let Split {
                    is_row: along,
                    share,
                    parts: [first, second],
                } = *split;
                let parts = match first.panes().contains(&pane) {
                    true => [first.put_beside(pane, other, is_row), second],
                    false => [first, second.put_beside(pane, other, is_row)],
                };
                Self::Split(Box::new(Split {
                    is_row: along,
                    share,
                    parts,
                }))
            }
        }
    }

    /// Takes a terminal out: what was beside it has its room. `None`: nothing is left.
    pub(super) fn without(self, pane: usize) -> Option<Self> {
        match self {
            Self::Pane(id) => (id != pane).then_some(Self::Pane(id)),
            Self::Split(split) => {
                let Split {
                    is_row,
                    share,
                    parts: [first, second],
                } = *split;
                match (first.without(pane), second.without(pane)) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        is_row,
                        share,
                        parts: [first, second],
                    }))),
                    (one, other) => one.or(other),
                }
            }
        }
    }

    /// The place in one line for [`crate::kept`]: `row 0.5 3 column 0.4 4 5`, the two parts after what splits them.
    pub(super) fn written(&self) -> String {
        match self {
            Self::Pane(id) => id.to_string(),
            Self::Split(split) => {
                let along = match split.is_row {
                    true => ROW,
                    false => COLUMN,
                };
                let [first, second] = split.parts.each_ref().map(Self::written);
                format!("{along} {} {first} {second}", split.share)
            }
        }
    }

    /// The place that [`Place::written`] wrote.
    pub(super) fn read(text: &str) -> Option<Self> {
        fn next<'a>(words: &mut impl Iterator<Item = &'a str>, depth: usize) -> Option<Place> {
            let word = words.next()?;
            if word != ROW && word != COLUMN {
                return Some(Place::Pane(word.parse().ok()?));
            }
            let share = words.next()?.parse().ok()?;
            let depth = depth.checked_sub(1)?;
            let is_there = (0.0..=1.0).contains(&share);
            is_there.then_some(Place::Split(Box::new(Split {
                is_row: word == ROW,
                share,
                parts: [next(words, depth)?, next(words, depth)?],
            })))
        }
        let mut words = text.split(' ');
        let place = next(&mut words, DEPTH)?;
        words.next().is_none().then_some(place)
    }

    /// A split by its number: the one of the whole tab is 0, then the ones of its first part.
    fn split(&mut self, number: usize) -> Option<&mut Split> {
        fn find<'a>(place: &'a mut Place, left: &mut usize) -> Option<&'a mut Split> {
            let Place::Split(split) = place else {
                return None;
            };
            if *left == 0 {
                return Some(split);
            }
            *left -= 1;
            let [first, second] = &mut split.parts;
            match find(first, left) {
                Some(found) => Some(found),
                None => find(second, left),
            }
        }
        let mut left = number;
        find(self, &mut left)
    }
}

/// A tab of the window: the terminals in it.
pub(super) struct Group {
    /// The id of its first terminal, for the keys of the tab. It stays when that terminal is closed.
    pub(super) id: usize,
    /// The name a person gave it (U27, UI-145): it is the title whatever the programs say.
    pub(super) name: Option<String>,
    pub(super) place: Place,
    /// The terminal that has the keys while the tab is in front.
    pub(super) last: usize,
    /// It stays when the others are closed, and no other run takes it (RN-28).
    pub(super) is_pinned: bool,
}

impl Group {
    pub(super) fn new(pane: usize) -> Self {
        Self {
            id: pane,
            name: None,
            place: Place::Pane(pane),
            last: pane,
            is_pinned: false,
        }
    }
}

/// What the window keeps for a slot, whichever terminal is in it.
#[derive(Default)]
pub(super) struct Slot {
    pub(super) rows: Rows,
    pub(super) history: History,
}

/// How far the drawing of a tab is: the slot and the split that come next.
#[derive(Default)]
struct Next {
    slot: usize,
    split: usize,
}

impl Terminal {
    pub(super) fn index_of(&self, id: usize) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// The place of the tab in front among the tabs.
    pub(super) fn front(&self) -> Option<usize> {
        let id = self.active_tab()?.id;
        let mut groups = self.groups.iter();
        groups.position(|group| group.place.panes().contains(&id))
    }

    /// The terminals that are drawn, by their slots.
    pub(super) fn shown(&self) -> Vec<usize> {
        let front = self.front().and_then(|front| self.groups.get(front));
        front.map(|group| group.place.panes()).unwrap_or_default()
    }

    /// The slot of the terminal that has the keys.
    pub(super) fn active_slot(&self) -> usize {
        let id = self.active_tab().map(|tab| tab.id);
        let shown = self.shown();
        shown.iter().position(|&pane| Some(pane) == id).unwrap_or(0)
    }

    /// Gives the keys to a terminal, its tab to the front. The question of a close is answered no.
    pub(super) fn bring(&mut self, id: usize) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if index == self.active && self.front().is_some() {
            return self.seen(id);
        }
        self.keep_tab();
        let before = self.front();
        self.active = index;
        let front = self.front();
        if let Some(group) = front.and_then(|front| self.groups.get_mut(front)) {
            group.last = id;
        }
        if before != front {
            self.draw_the_shown_again();
        }
        self.cursor_on = true;
        self.seen(id);
        self.changed = true;
        self.unkept();
    }

    /// The terminals of the tab in front show what they have now, in the places they have now.
    pub(super) fn draw_the_shown_again(&mut self) {
        self.asks_focus |= self.focused;
        let shown = self.shown();
        for tab in &mut self.tabs {
            tab.fresh |= shown.contains(&tab.id);
        }
    }

    /// The next (`1`) or the previous (`-1`) tab, round.
    pub(super) fn step(&mut self, by: isize) {
        if let Some(front) = self.front()
            && let Some(group) = self.groups.get(round(front, by, self.groups.len()))
        {
            self.bring(group.last);
        }
    }

    /// The next (`1`) or the previous (`-1`) terminal of the tab in front, round.
    pub(super) fn step_in_the_tab(&mut self, by: isize) {
        let shown = self.shown();
        if let Some(&pane) = shown.get(round(self.active_slot(), by, shown.len())) {
            self.bring(pane);
        }
    }

    /// A shell beside the terminal that has the keys (or under it), the same one and in the directory that one is in; beside
    /// a server another connection to it.
    pub(super) fn split(&mut self, is_row: bool) {
        let Some(tab) = self.active_tab() else {
            return self.new_tab();
        };
        // Beside the program of another plugin a shell.
        let (beside, process, runs) = (tab.id, tab.session.process(), tab.runs.clone());
        // Asked of the core once, as at a close.
        let foreground = process.and_then(|process| self.host.processes.foreground(process).ok());
        let directory = foreground.flatten().and_then(|it| it.directory);
        let id = self.start_session_of(runs, directory);
        let mut groups = self.groups.iter_mut();
        let group = groups.find(|group| group.place.panes().contains(&beside));
        match group {
            Some(group) => {
                let place = std::mem::replace(&mut group.place, Place::Pane(id));
                group.place = place.put_beside(beside, Place::Pane(id), is_row);
            }
            None => self.groups.push(Group::new(id)),
        }
        self.draw_the_shown_again();
        self.bring(id);
        self.look_again();
    }

    /// Every terminal of the tab in front in a tab of its own.
    pub(super) fn unsplit(&mut self) {
        let shown = self.shown();
        if let Some(front) = self.front().filter(|_| shown.len() > 1) {
            let Group { name, last, .. } = &mut self.groups[front];
            let (mut name, last) = (name.take(), *last);
            // The name stays with the terminal that has the keys.
            let alone = shown.into_iter().map(|pane| Group {
                name: name.take_if(|_| pane == last),
                ..Group::new(pane)
            });
            let alone: Vec<Group> = alone.collect();
            self.groups.splice(front..=front, alone);
            self.draw_the_shown_again();
            self.changed = true;
            self.unkept();
        }
    }

    /// The tab in front goes into the one before it (the first one into the next), beside what is there or under it.
    pub(super) fn move_into_the_tab_before(&mut self, is_row: bool) {
        let Some(front) = self.front().filter(|_| self.groups.len() > 1) else {
            return;
        };
        let moved = self.groups.remove(front);
        let into = &mut self.groups[front.saturating_sub(1)];
        let place = std::mem::replace(&mut into.place, Place::Pane(moved.last));
        into.place = Place::of(place, moved.place, is_row);
        into.last = moved.last;
        into.name = into.name.take().or(moved.name);
        self.draw_the_shown_again();
        self.changed = true;
        self.unkept();
    }

    /// Ends the programs of terminals and closes them; a tab without terminals goes. The last tab hides the window: the
    /// next show opens a shell (`Request::Shown`). A terminal where a program runs (not the shell waiting for a command)
    /// asks first; the same command again, Enter or the button Close answers yes (finding 13 of the review B).
    pub(super) fn close_panes(&mut self, ids: Vec<usize>) {
        if self.asks_first(&ids) {
            return;
        }
        self.confirming = None;
        self.notice = None;
        for id in ids {
            self.close_pane(id);
        }
        self.look_again();
        if self.tabs.is_empty() && !self.is_in_the_editors() {
            let _ = self.host.tool_windows.toggle(self.window_id().into());
        }
        self.changed = true;
        self.unkept();
    }

    /// Whether the close of terminals waits for the answer of the person; `false`: nothing runs in them, or the person
    /// asked for the same again.
    pub(super) fn asks_first(&mut self, ids: &[usize]) -> bool {
        let asked = self.confirming.as_deref() == Some(ids);
        let of_them = self.tabs.iter().filter(|tab| ids.contains(&tab.id));
        let running = of_them.filter_map(|tab| Some((tab.id, self.running_program(tab)?)));
        let (busy, programs): (Vec<usize>, Vec<String>) = running.unzip();
        // The one that has the keys keeps them; in a tab that is not in front it is the one that had them last.
        let front = self.active_tab().map(|tab| tab.id);
        let had_them = |busy: &&usize| self.groups.iter().any(|group| group.last == **busy);
        let of_the_question = busy.iter().find(|busy| Some(**busy) == front);
        let of_the_question = of_the_question.or_else(|| busy.iter().find(had_them));
        let of_the_question = of_the_question.or(busy.first()).copied();
        if let Some(busy) = of_the_question.filter(|_| !asked) {
            self.bring(busy);
            self.confirming = Some(ids.to_vec());
            self.notice = Some(texts::message(
                &Message::new("window.close_running").with("program", programs.join(", ")),
            ));
            self.changed = true;
            return true;
        }
        false
    }

    /// The keys of the one that is closed go to the terminal after it in its tab, else to the one before it; without
    /// another one there, to the next tab.
    fn close_pane(&mut self, id: usize) {
        let front = self.active_tab().map(|tab| tab.id);
        if let Some(index) = self.index_of(id) {
            super::close(&self.host, self.tabs.remove(index));
            kept::keep_output(&*self.host.storage, id, None);
        }
        let mut groups = self.groups.iter();
        let at = groups.position(|group| group.place.panes().contains(&id));
        let mut next = None;
        if let Some(at) = at {
            let group = &mut self.groups[at];
            let slot = group.place.panes().iter().position(|&pane| pane == id);
            let place = std::mem::replace(&mut group.place, Place::Pane(id));
            match place.without(id) {
                Some(place) => {
                    let left = place.panes();
                    group.place = place;
                    if group.last == id {
                        let slot = slot.unwrap_or(0).min(left.len() - 1);
                        group.last = left[slot];
                    }
                    next = Some(group.last);
                }
                None => {
                    self.groups.remove(at);
                    let after = self.groups.get(at).or(self.groups.last());
                    next = after.map(|group| group.last);
                }
            }
        }
        let wanted = front.filter(|&front| front != id).or(next);
        self.active = wanted.and_then(|id| self.index_of(id)).unwrap_or(0);
        self.draw_the_shown_again();
    }

    /// The menu of a terminal or of a tab, which is in front already.
    pub(super) fn open_menu(&mut self, at: (f32, f32), is_of_a_tab: bool) {
        let command = self.pointed_command.filter(|_| !is_of_a_tab);
        self.pointed_command = command;
        let Some(window) = &self.window else {
            return;
        };
        let is_split = self.shown().len() > 1;
        let has_others = self.groups.len() > 1;
        let runs = self.active_tab().filter(|tab| tab.ended.is_none());
        let pause = match runs.is_some_and(|tab| tab.session.is_paused()) {
            true => "window.go_on",
            false => "commands.pause",
        };
        let of_the_text = [
            Some((COPY, "commands.copy", true)),
            Some((PASTE, "commands.paste", true)),
            Some((CLEAR, "commands.clear", true)),
            Some((FIND, "commands.find", true)),
            Some((PAUSE, pause, runs.is_some())),
            Some((SCROLL_TO_END, "commands.scroll_to_end", true)),
            None,
        ];
        let of_the_command = [
            Some((COPY_COMMAND, "commands.copy_command", true)),
            Some((COPY_OUTPUT, "commands.copy_output", true)),
            Some((SELECT_OUTPUT, "commands.select_output", true)),
            Some((FOLD_OUTPUT, "commands.fold_output", true)),
            None,
        ];
        let of_the_command = match command {
            Some(_) => &of_the_command[..],
            None => &[],
        };
        // With the plugin of the agents only.
        let of_the_agent = [Some((EXPLAIN, "commands.explain", true)), None];
        let of_the_agent = match self.host.settings.get(AGENT.into()) {
            Ok(_) => &of_the_agent[..],
            Err(_) => &[],
        };
        let front = self.front().and_then(|front| self.groups.get(front));
        let pin = match front.is_some_and(|group| group.is_pinned) {
            true => "window.unpin",
            false => "commands.pin",
        };
        let has_shells = self.home == Home::Window;
        let of_the_tab = [
            Some((NEW_TAB, "commands.new_tab", has_shells)),
            Some((RENAME_TAB, "commands.rename_tab", true)),
            Some((PIN, pin, true)),
            Some((CLOSE_TAB, "commands.close_tab", true)),
            Some((CLOSE_OTHERS, "commands.close_others", has_others)),
            None,
        ];
        let of_the_split = [
            Some((SPLIT_RIGHT, "commands.split_right", true)),
            Some((SPLIT_DOWN, "commands.split_down", true)),
        ];
        let of_the_window = [
            Some((MOVE_RIGHT, "commands.move_right", has_others)),
            Some((MOVE_DOWN, "commands.move_down", has_others)),
            Some((UNSPLIT, "commands.unsplit", is_split)),
            None,
            Some((OPEN_AS_EDITOR_TAB, "commands.open_as_editor_tab", true)),
        ];
        let of_the_editors = [
            None,
            Some((RETURN_TO_WINDOW, "commands.return_to_window", true)),
        ];
        let first = match is_of_a_tab {
            true => &of_the_tab[..],
            false => &of_the_text[..],
        };
        let last = match self.is_in_the_editors() {
            true => &of_the_editors[..],
            false => &of_the_window[..],
        };
        let item = |line: &Option<(&str, &str, bool)>| match line {
            None => MenuLine::Separator,
            Some((command, title, available)) => MenuLine::Item {
                command: (*command).to_owned(),
                title: texts::text(title),
                available: *available,
            },
        };
        let mut lines: Vec<MenuLine> = first.iter().map(item).collect();
        if self.home == Home::Runs && !is_of_a_tab {
            let wrap = MenuLine::Switch {
                setting: RUN_SOFT_WRAP.into(),
                title: texts::text("window.soft_wrap"),
            };
            // Before the line under what is about the text.
            lines.insert(lines.len().saturating_sub(1), wrap);
        }
        let of_the_agent = of_the_agent.iter().filter(|_| !is_of_a_tab);
        let others = of_the_command.iter().chain(of_the_agent);
        let others = others.chain(&of_the_split).chain(last);
        lines.extend(others.map(item));
        window.open_menu(at, lines);
    }

    /// Whether a key is for the window and not for the program: with one terminal in the tab the keys that go over them
    /// are the program's, and so is the one of the completions while no shell of ours reads a line.
    pub(super) fn is_kept(&self, event: &KeyEvent) -> bool {
        keys::is_kept_by_the_ide(event)
            || (keys::is_for_a_split(event) && self.shown().len() > 1)
            || (keys::is_for_completions(event) && self.may_complete())
    }

    /// The tab in front, or the empty screen of a window without one.
    pub(super) fn tab_in_front(
        &mut self,
        look: &Look,
        palette: &Palette,
        bar: Option<El>,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let front = self.front().and_then(|front| self.groups.get(front));
        let place = front.map(|group| group.place.clone());
        let count = self.shown().len().max(1);
        self.slots.resize_with(count, Slot::default);
        let mut bar = bar;
        match place {
            Some(place) => {
                let mut next = Next::default();
                self.part(&place, &mut next, look, palette, &mut bar, state)
            }
            None => self.scrollback(None, 0, look, palette, state),
        }
    }

    /// The bar of the search is over the terminal that has the keys.
    fn part(
        &mut self,
        place: &Place,
        next: &mut Next,
        look: &Look,
        palette: &Palette,
        bar: &mut Option<El>,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let split = match place {
            Place::Pane(id) => {
                let slot = next.slot;
                next.slot += 1;
                let index = self.index_of(*id);
                let bar = match index == Some(self.active) {
                    true => bar.take(),
                    false => None,
                };
                let pane = self.scrollback(index, slot, look, palette, state);
                return pane.children(bar);
            }
            Place::Split(split) => split,
        };
        let number = next.split;
        next.split += 1;
        let [first, second] = &split.parts;
        let first = self.part(first, next, look, palette, bar, state);
        let second = self.part(second, next, look, palette, bar, state);
        let half = |share: f32, part: El| {
            let half = col().grow(share).min_w(0.).min_h(0.).child(part);
            match split.is_row {
                true => half.h_full(),
                false => half.w_full(),
            }
        };
        let is_row = split.is_row;
        let layout_state = state.clone();
        let whole = if is_row { row() } else { col() };
        whole
            .key(self.key_of(&format!("terminal-split-{number}")))
            .w_full()
            .grow(1.)
            .min_w(0.)
            .min_h(0.)
            .on_layout_any(move |[_, _, width, height], tx| {
                // Nothing that is drawn asks for it.
                tx.live_only();
                guarded(&layout_state, (), |terminal| {
                    let length = if is_row { width } else { height };
                    if terminal.lengths.len() <= number {
                        terminal.lengths.resize(number + 1, 0.);
                    }
                    terminal.lengths[number] = length;
                });
            })
            .child(half(split.share, first))
            .child(self.divider(number, is_row, look, palette, state))
            .child(half(1. - split.share, second))
    }

    fn divider(
        &self,
        number: usize,
        is_row: bool,
        look: &Look,
        palette: &Palette,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let state = state.clone();
        let line = el().fill(look.border());
        let divider = row()
            .key(self.key_of(&divider_key(number)))
            .role("separator")
            .label(texts::text("window.divider"))
            .shrink_by(0.)
            .center()
            .fill(color(palette.background))
            .hover_fill(look.hover())
            .preserve_focus_on_press(true)
            .on_drag_any(move |drag: &mut Drag, _tx: &mut Tx| {
                guarded(&state, (), |terminal| terminal.divider_moved(number, drag));
            });
        match is_row {
            true => divider
                .w(DIVIDER)
                .h_full()
                .cursor(Cursor::ResizeColumn)
                .child(line.w(1.).h_full()),
            false => divider
                .h(DIVIDER)
                .w_full()
                .cursor(Cursor::ResizeRow)
                .child(line.h(1.).w_full()),
        }
    }

    /// The divider goes with the pointer.
    fn divider_moved(&mut self, number: usize, drag: &mut Drag) {
        let length = self.lengths.get(number).copied().unwrap_or_default();
        let front = self.front().and_then(|front| self.groups.get_mut(front));
        let Some(split) = front.and_then(|group| group.place.split(number)) else {
            return;
        };
        if drag.phase == Phase::Down {
            drag.data = split.share;
            return;
        }
        let moved = if split.is_row { drag.dx } else { drag.dy };
        let share = shared_out(drag.data, moved, length);
        if share != split.share {
            split.share = share;
            self.changed = true;
        }
    }
}

/// The share of the first part after its divider moved by so many points: both parts keep the least size, and have halves
/// where there is no room for it.
fn shared_out(from: f32, moved: f32, length: f32) -> f32 {
    let least = match length > 0. {
        true => (LEAST / length).min(0.5),
        false => 0.5,
    };
    (from + moved / length.max(1.)).clamp(least, 1. - least)
}

/// The number after one (`1`) or before it (`-1`) of `count`, round.
fn round(at: usize, by: isize, count: usize) -> usize {
    match count {
        0 => 0,
        count => (at as isize + by).rem_euclid(count as isize) as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(id: usize) -> Place {
        Place::Pane(id)
    }

    /// UI-146: a terminal is put after the one it splits, in half of its room, and the rest stays.
    #[test]
    fn u5_ui146_a_split_is_after_its_terminal() {
        let right = pane(1).put_beside(1, pane(2), true);
        assert_eq!(right, Place::of(pane(1), pane(2), true));
        let mut nested = right.put_beside(1, pane(3), false);
        assert_eq!(
            nested,
            Place::of(Place::of(pane(1), pane(3), false), pane(2), true)
        );
        nested = nested.put_beside(2, pane(4), false);
        assert_eq!(nested.panes(), [1, 3, 2, 4]);
        let same = nested.clone().put_beside(9, pane(5), true);
        assert_eq!(same.panes(), [1, 3, 2, 4], "there is no such terminal");
        // The numbers of the dividers: the whole, the first part, the second one.
        let rows = [0, 1, 2].map(|number| nested.split(number).unwrap().is_row);
        assert_eq!(rows, [true, false, false]);
        nested.split(2).unwrap().share = 0.25;
        let Place::Split(whole) = &nested else {
            panic!("{nested:?}");
        };
        let [Place::Split(first), Place::Split(second)] = &whole.parts else {
            panic!("{whole:?}");
        };
        assert_eq!((whole.share, first.share, second.share), (0.5, 0.5, 0.25));
        assert!(nested.split(3).is_none());
        assert!(pane(1).split(0).is_none());
    }

    /// UI-146: what was beside a terminal that goes has its room.
    #[test]
    fn u5_ui146_a_terminal_leaves_its_room() {
        let three = Place::of(pane(1), Place::of(pane(2), pane(3), false), true);
        assert_eq!(
            three.clone().without(1),
            Some(Place::of(pane(2), pane(3), false))
        );
        assert_eq!(
            three.clone().without(3),
            Some(Place::of(pane(1), pane(2), true))
        );
        assert_eq!(three.clone().without(9), Some(three));
        assert_eq!(pane(1).without(1), None);
    }

    /// UI-146: the divider goes with the pointer until a part has its least size.
    #[test]
    fn u5_ui146_the_divider_moves() {
        assert_eq!(shared_out(0.5, 100., 1000.), 0.6);
        assert_eq!(shared_out(0.5, -100., 1000.), 0.4);
        assert_eq!(shared_out(0.5, -900., 1000.), LEAST / 1000.);
        assert_eq!(shared_out(0.5, 900., 1000.), 1. - LEAST / 1000.);
        assert_eq!(shared_out(0.7, 10., 100.), 0.5, "no room for two");
        assert_eq!(shared_out(0.7, 10., 0.), 0.5, "not laid out yet");
    }

    #[test]
    fn u5_ui146_round() {
        assert_eq!([round(0, 1, 3), round(2, 1, 3), round(0, -1, 3)], [1, 0, 2]);
        assert_eq!([round(0, 1, 1), round(0, -1, 0)], [0, 0]);
    }

    /// U27: the place of the terminals is read as it was written, and nothing else is read.
    #[test]
    fn u27_ui147_a_place_is_written_in_a_line() {
        let place = Place::Pane(3)
            .put_beside(3, Place::Pane(4), true)
            .put_beside(4, Place::Pane(12), false);
        assert_eq!(place.written(), "row 0.5 3 column 0.5 4 12");
        assert_eq!(Place::read(&place.written()), Some(place));
        assert_eq!(Place::read("7"), Some(Place::Pane(7)));
        for other in [
            "",
            "x",
            "row",
            "row 0.5 3",
            "row 1.5 3 4",
            "row -0.1 3 4",
            "row NaN 3 4",
            "3 4",
            "box 0.5 3 4",
        ] {
            assert_eq!(Place::read(other), None, "{other:?}");
        }
        let deep = |splits: usize| format!("{}1", "row 0.5 1 ".repeat(splits));
        assert!(Place::read(&deep(DEPTH)).is_some());
        assert_eq!(Place::read(&deep(DEPTH + 1)), None);
    }
}
