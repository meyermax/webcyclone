//! The order of the tabs of a bar and what follows from it (ED-02…ED-12): where a new tab goes, the pinned tabs at the
//! left, the tab of the preview that the next one replaces, a tab that is dragged, the tabs that close together, the ones
//! over the limit, the one that comes to the front after another closed.
//!
//! It knows the tabs by their numbers only and draws nothing: a bar of a split has one of its own.

use std::collections::BTreeSet;

/// The tabs of a bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    /// From the left; the pinned ones first.
    order: Vec<u64>,
    pinned: BTreeSet<u64>,
    /// The tab the next preview replaces.
    preview: Option<u64>,
    /// The tabs that were in front, the last one at the end.
    used: Vec<u64>,
}

/// How a tab opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opening {
    /// The tab it opens beside, at its right; without one it goes to the end.
    pub beside: Option<u64>,
    /// It is a preview: the next one takes its place.
    pub preview: bool,
}

/// Which tab comes to the front when the one in front closes (ED-10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Next {
    /// The one at the left, the one at the right without it.
    #[default]
    Left,
    Right,
    /// The one that was in front before.
    Recent,
}

/// What the person chose for every bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub next: Next,
    /// A new tab goes to the end of the bar, not beside the one in front (ED-12).
    pub at_the_end: bool,
}

/// The tabs that close together (ED-03, ED-04).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Every tab, the pinned ones too, as in WebStorm.
    All,
    AllButPinned,
    /// The others leave the pinned ones where they are: that is what a pin is for.
    Others,
    ToTheLeft,
    ToTheRight,
    /// The ones whose files have no changes.
    Unmodified,
    /// The ones whose files cannot be edited.
    ReadOnly,
}

/// What the groups need to know of a tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The file differs from version control, or the text from the disk.
    pub is_changed: bool,
    pub is_read_only: bool,
}

/// The setting of [`Rules::next`], its values and the keys of their texts, the default one first.
pub const NEXT_SETTING: &str = "editor.tabs-after-closing";
pub const NEXT_CHOICES: [(&str, &str, Next); 3] = [
    ("left", "editor.tab.settings.left", Next::Left),
    ("right", "editor.tab.settings.right", Next::Right),
    ("recent", "editor.tab.settings.recent", Next::Recent),
];

/// The setting of [`Rules::at_the_end`].
pub const AT_THE_END: &str = "editor.tabs-open-at-the-end";

/// The tabs of a bar are in the order of the alphabet (ED-12), wherever they opened or were dragged.
pub const SORTED: &str = "editor.tabs-sort-alphabetically";

impl Strip {
    /// The tabs from the left.
    pub fn order(&self) -> &[u64] {
        &self.order
    }

    pub fn is_pinned(&self, id: u64) -> bool {
        self.pinned.contains(&id)
    }

    pub fn preview(&self) -> Option<u64> {
        self.preview
    }

    pub fn has(&self, id: u64) -> bool {
        self.at(id).is_some()
    }

    fn at(&self, id: u64) -> Option<usize> {
        self.order.iter().position(|tab| *tab == id)
    }

    /// How many tabs are pinned: they are the first ones.
    fn pins(&self) -> usize {
        self.pinned.len()
    }

    /// A new tab. A preview takes the place of the one before it, which is returned: the caller closes it. A tab that is
    /// there already stays where it is, and stays for good when it is opened as more than a preview.
    pub fn open(&mut self, id: u64, how: Opening) -> Option<u64> {
        if self.at(id).is_some() {
            if !how.preview {
                self.keep(id);
            }
            return None;
        }
        let replaced = self.preview.filter(|_| how.preview);
        let at = match replaced.or(how.beside).and_then(|tab| self.at(tab)) {
            // The one it replaces goes: the new one is in its place then.
            Some(at) => (at + 1).max(self.pins()),
            None => self.order.len(),
        };
        self.order.insert(at, id);
        if how.preview {
            self.preview = Some(id);
        }
        replaced
    }

    /// The tab is not a preview any more. Returns whether it was.
    pub fn keep(&mut self, id: u64) -> bool {
        let was = self.preview == Some(id);
        if was {
            self.preview = None;
        }
        was
    }

    /// Pins a tab, after the ones that are pinned, or takes its pin out: it is the first of the others then. A pinned tab
    /// is not a preview.
    pub fn pin(&mut self, id: u64, is_pinned: bool) {
        let Some(at) = self.at(id) else {
            return;
        };
        if self.is_pinned(id) == is_pinned {
            return;
        }
        self.order.remove(at);
        if is_pinned {
            self.order.insert(self.pins(), id);
            self.pinned.insert(id);
            self.keep(id);
        } else {
            self.pinned.remove(&id);
            self.order.insert(self.pins(), id);
        }
    }

    /// The nearest gap a tab may go into, one of another bar too, which is not pinned here.
    pub fn nearest_gap(&self, id: u64, gap: usize) -> usize {
        match self.is_pinned(id) {
            true => gap.min(self.pins()),
            false => gap.clamp(self.pins(), self.order.len()),
        }
    }

    /// Moves a tab into the gap `gap` between the tabs as they are now, 0 before the first one: a pinned tab stays among
    /// the pinned ones, and the others stay out of them. A preview that was moved stays for good. Returns whether the
    /// order changed.
    pub fn go(&mut self, id: u64, gap: usize) -> bool {
        let Some(at) = self.at(id) else {
            return false;
        };
        let gap = self.nearest_gap(id, gap);
        // Without the tab the gaps after it are one less.
        let to = if gap > at { gap - 1 } else { gap };
        if to == at {
            return false;
        }
        self.order.remove(at);
        self.order.insert(to, id);
        self.keep(id);
        true
    }

    /// The tabs in the order of their names, the pinned ones first. Whether the order changed.
    pub fn sort(&mut self, name: impl Fn(u64) -> String) -> bool {
        let mut order = self.order.clone();
        order.sort_by_cached_key(|id| (!self.is_pinned(*id), name(*id)));
        let changed = order != self.order;
        self.order = order;
        changed
    }

    /// The tab is in front now.
    pub fn use_tab(&mut self, id: u64) {
        self.used.retain(|tab| *tab != id);
        self.used.push(id);
    }

    /// The tab closed.
    pub fn close(&mut self, id: u64) {
        self.order.retain(|tab| *tab != id);
        self.used.retain(|tab| *tab != id);
        self.pinned.remove(&id);
        self.keep(id);
    }

    /// The tabs of a bar that goes come after the ones that are here, the pinned ones after the pinned; they were in
    /// front before the ones that are here. There is one preview: the one of this bar.
    pub fn join(&mut self, other: &Self) {
        for id in &other.order {
            self.open(*id, Opening::default());
        }
        for id in other.order.iter().filter(|id| other.is_pinned(**id)) {
            self.pin(*id, true);
        }
        self.preview = self.preview.or(other.preview);
        self.used.splice(0..0, other.used.iter().copied());
    }

    /// The tab that comes to the front when the tab `id` closes, before it does.
    pub fn after(&self, id: u64, next: Next) -> Option<u64> {
        let at = self.at(id)?;
        let left = at.checked_sub(1).map(|at| self.order[at]);
        let right = self.order.get(at + 1).copied();
        match next {
            Next::Left => left.or(right),
            Next::Right => right.or(left),
            Next::Recent => {
                let mut used = self.used.iter().rev().copied();
                used.find(|tab| *tab != id).or(left).or(right)
            }
        }
    }

    /// The tabs that close together, from the left; `of`: the tab the command is about, which only [`Group::All`] and the
    /// groups of a property close too.
    pub fn group(&self, group: Group, of: Option<u64>, facts: impl Fn(u64) -> Facts) -> Vec<u64> {
        let of_at = of.and_then(|of| self.at(of));
        let closes = |at: usize, id: u64| match group {
            Group::All => true,
            _ if self.is_pinned(id) => false,
            Group::AllButPinned => true,
            Group::Others => Some(at) != of_at,
            Group::ToTheLeft => of_at.is_some_and(|of| at < of),
            Group::ToTheRight => of_at.is_some_and(|of| at > of),
            Group::Unmodified => !facts(id).is_changed,
            Group::ReadOnly => facts(id).is_read_only,
        };
        let tabs = self.order.iter().copied().enumerate();
        let closed = tabs.filter(|(at, id)| closes(*at, *id));
        closed.map(|(_, id)| id).collect()
    }

    /// The tabs over the limit (ED-09), the one that was in front longest ago first; 0 is no limit. The pinned ones do not
    /// count and stay, the one in front stays, and so does a tab that cannot close without a word of the person: then
    /// there are more tabs than the limit.
    pub fn over(
        &self,
        limit: usize,
        front: Option<u64>,
        can_close: impl Fn(u64) -> bool,
    ) -> Vec<u64> {
        let count = self.order.len() - self.pins();
        if limit == 0 || count <= limit {
            return Vec::new();
        }
        let last_use = |id: &u64| self.used.iter().position(|tab| tab == id);
        let free = self.order.iter().copied().filter(|id| !self.is_pinned(*id));
        let mut old: Vec<u64> = free
            .filter(|id| front != Some(*id) && can_close(*id))
            .collect();
        // A tab that was never in front is older than any that was; `None` is before `Some`.
        old.sort_by_key(last_use);
        old.truncate(count - limit);
        old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabs 1…`count` in their order, each opened at the end.
    fn strip(count: u64) -> Strip {
        let mut strip = Strip::default();
        for id in 1..=count {
            strip.open(id, Opening::default());
        }
        strip
    }

    fn beside(id: u64) -> Opening {
        Opening {
            beside: Some(id),
            preview: false,
        }
    }

    fn preview(beside: u64) -> Opening {
        Opening {
            beside: Some(beside),
            preview: true,
        }
    }

    /// ED-12: a new tab is at the right of the one it opens beside, at the end without one; opened again, it stays.
    #[test]
    fn e53_a_new_tab_goes_beside_the_one_in_front() {
        let mut strip = strip(3);
        assert_eq!(strip.open(4, beside(1)), None);
        assert_eq!(strip.order(), [1, 4, 2, 3]);
        strip.open(5, Opening::default());
        assert_eq!(strip.order(), [1, 4, 2, 3, 5]);
        strip.open(2, beside(5));
        assert_eq!(strip.order(), [1, 4, 2, 3, 5], "it is there already");
    }

    /// ED-12, ED-08: the order of the names, among the pinned tabs and among the others; tabs with one name stay as they
    /// are.
    #[test]
    fn e53_the_tabs_are_sorted_by_their_names() {
        let mut strip = strip(5);
        strip.pin(4, true);
        strip.pin(2, true);
        let name = |id: u64| ["", "d", "e", "c", "a", "c"][id as usize].to_owned();
        assert!(strip.sort(name));
        assert_eq!(strip.order(), [4, 2, 3, 5, 1]);
        assert!(!strip.sort(name), "they are in order already");
    }

    /// ED-07: the next preview takes the place of the one before it; a tab opened for good, kept or moved is not
    /// replaced.
    #[test]
    fn e23_the_next_preview_takes_the_place_of_the_one_before() {
        let mut strip = strip(3);
        assert_eq!(strip.open(4, preview(1)), None);
        assert_eq!(
            (strip.order(), strip.preview()),
            (&[1, 4, 2, 3][..], Some(4))
        );
        // The person is at the last tab: the preview stays where the one before was.
        assert_eq!(strip.open(5, preview(3)), Some(4));
        strip.close(4);
        assert_eq!(
            (strip.order(), strip.preview()),
            (&[1, 5, 2, 3][..], Some(5))
        );
        assert_eq!(strip.open(5, preview(3)), None, "the same file again");
        assert_eq!(strip.preview(), Some(5));
        assert_eq!(strip.open(8, beside(3)), None, "opened for good");
        assert_eq!(strip.preview(), Some(5), "the preview stays beside it");
        strip.close(8);
        strip.open(5, beside(3));
        assert_eq!(strip.preview(), None, "opened for good");
        assert_eq!(strip.open(6, preview(3)), None);
        assert!(strip.keep(6));
        assert!(!strip.keep(6), "it was kept before");
        assert_eq!(strip.open(7, preview(3)), None, "nothing is replaced");
        assert!(strip.go(7, 1));
        assert_eq!(strip.preview(), None, "moved by the person");
    }

    /// ED-08: a pinned tab goes after the pinned ones, out of its pin it is the first of the others; new tabs and
    /// dragged ones do not get among the pinned.
    #[test]
    fn e24_the_pinned_tabs_are_at_the_left() {
        let mut strip = strip(4);
        strip.pin(3, true);
        strip.pin(2, true);
        assert_eq!(strip.order(), [3, 2, 1, 4]);
        strip.pin(2, true);
        assert_eq!(strip.order(), [3, 2, 1, 4], "it is pinned already");
        strip.open(5, beside(3));
        assert_eq!(strip.order(), [3, 2, 5, 1, 4]);
        assert!(
            strip.go(4, 0),
            "to the first place that is not of the pinned"
        );
        assert_eq!(strip.order(), [3, 2, 4, 5, 1]);
        assert!(strip.go(3, 5), "to the last place of the pinned");
        assert_eq!(strip.order(), [2, 3, 4, 5, 1]);
        strip.pin(2, false);
        assert_eq!(strip.order(), [3, 2, 4, 5, 1]);
        assert!(!strip.is_pinned(2));
        strip.open(6, preview(1));
        strip.pin(6, true);
        assert_eq!(strip.preview(), None, "a pinned tab stays for good");
    }

    /// ED-11: a tab goes into the gap it is dropped at; beside itself nothing changes.
    #[test]
    fn e25_a_tab_goes_into_the_gap_it_is_dropped_at() {
        let mut strip = strip(4);
        assert!(!strip.go(2, 1), "before itself");
        assert!(!strip.go(2, 2), "after itself");
        assert_eq!(strip.order(), [1, 2, 3, 4]);
        assert!(strip.go(2, 4));
        assert_eq!(strip.order(), [1, 3, 4, 2]);
        assert!(strip.go(2, 0));
        assert_eq!(strip.order(), [2, 1, 3, 4]);
        assert!(!strip.go(9, 0), "there is no such tab");
    }

    /// ED-10: after the tab in front closes, the one at the left, at the right or the one before it in time.
    #[test]
    fn e25_the_tab_after_the_one_that_closed() {
        let mut strip = strip(4);
        for id in [4, 1, 3] {
            strip.use_tab(id);
        }
        assert_eq!(strip.after(3, Next::Left), Some(2));
        assert_eq!(strip.after(3, Next::Right), Some(4));
        assert_eq!(strip.after(3, Next::Recent), Some(1));
        assert_eq!(
            strip.after(1, Next::Left),
            Some(2),
            "nothing is at the left"
        );
        assert_eq!(strip.after(4, Next::Right), Some(3), "nor at the right");
        strip.close(1);
        assert_eq!(
            strip.after(3, Next::Recent),
            Some(4),
            "a closed one is gone"
        );
        let one = self::strip(1);
        assert_eq!(one.after(1, Next::Recent), None);
    }

    /// E26: the tabs of two bars come together: the pinned ones stay pinned, the preview of this bar is the only one,
    /// the ones that were in front here were so later.
    #[test]
    fn e25_two_bars_become_one() {
        let mut here = strip(3);
        here.pin(1, true);
        here.open(4, preview(3));
        here.use_tab(2);
        let mut other = Strip::default();
        for id in 5..=7 {
            other.open(id, Opening::default());
        }
        other.pin(7, true);
        other.open(8, preview(6));
        other.use_tab(6);
        let mut both = here.clone();
        both.join(&other);
        assert_eq!(both.order(), [1, 7, 2, 3, 4, 5, 6, 8]);
        assert!(both.is_pinned(7) && !both.is_pinned(5));
        assert_eq!(both.preview(), Some(4));
        assert_eq!(both.after(9, Next::Recent), None, "there is no such tab");
        assert_eq!(both.after(3, Next::Recent), Some(2));
        assert_eq!(both.after(2, Next::Recent), Some(6));
        here.keep(4);
        here.join(&other);
        assert_eq!(here.preview(), Some(8));
    }

    /// ED-03, ED-04: what each command closes; only Close All closes the pinned ones.
    #[test]
    fn e2_what_each_command_closes() {
        let mut strip = strip(6);
        strip.pin(1, true);
        let facts = |id| Facts {
            is_changed: id == 3,
            is_read_only: id == 5 || id == 1,
        };
        let closed = |group| strip.group(group, Some(4), facts);
        assert_eq!(closed(Group::All), [1, 2, 3, 4, 5, 6]);
        assert_eq!(closed(Group::AllButPinned), [2, 3, 4, 5, 6]);
        assert_eq!(closed(Group::Others), [2, 3, 5, 6]);
        assert_eq!(closed(Group::ToTheLeft), [2, 3]);
        assert_eq!(closed(Group::ToTheRight), [5, 6]);
        assert_eq!(closed(Group::Unmodified), [2, 4, 5, 6]);
        assert_eq!(closed(Group::ReadOnly), [5]);
        assert_eq!(strip.group(Group::ToTheLeft, None, facts), [0; 0]);
    }

    /// ED-09: over the limit the tabs that were in front longest ago close, not the pinned ones, the one in front or one
    /// that would ask the person.
    #[test]
    fn e24_the_tabs_used_longest_ago_are_over_the_limit() {
        let mut strip = strip(5);
        for id in [2, 5, 1, 4] {
            strip.use_tab(id);
        }
        let over = |strip: &Strip, limit| strip.over(limit, Some(4), |_| true);
        assert_eq!(over(&strip, 5), [0; 0]);
        assert_eq!(over(&strip, 0), [0; 0], "no limit");
        assert_eq!(over(&strip, 3), [3, 2], "3 was never in front");
        assert_eq!(strip.over(3, Some(4), |id| id != 3), [2, 5]);
        assert_eq!(strip.over(3, Some(3), |_| true), [2, 5]);
        strip.pin(3, true);
        assert_eq!(over(&strip, 3), [2], "a pinned tab does not count");
        assert_eq!(over(&strip, 1), [2, 5, 1], "the one in front stays");
    }
}
