//! The way of Tab through the places of a template that went into the text (E21, E48, docs/decisions/0181). The places
//! move with the edits: what is typed at a stop grows it, what is typed elsewhere moves it, an edit across its border
//! ends the way. A template inside of a stop of another one is a way of its own, the one outside goes on after it.

use std::{ops::Range, sync::Arc};

use super::template::Expansion;

/// The most ways at once: one more drops the oldest.
const DEPTH: usize = 8;

/// What the keys do at a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The variables of a template: Tab and Enter go on, Shift+Tab goes back.
    Template,
    /// The parentheses of a call: Tab goes out of them when the caret is before the closing one, as from any brackets of
    /// WebStorm; every other key is the field's.
    Call,
}

/// Where a key moves the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go {
    /// The texts of a stop are selected, a caret in each.
    Stop(Vec<Range<usize>>),
    /// The way ended.
    End(usize),
}

#[derive(Clone, Debug)]
struct Way {
    kind: Kind,
    stops: Vec<Vec<Range<usize>>>,
    at: usize,
    end: usize,
    /// All of the text that went in.
    whole: Range<usize>,
}

/// The ways of the document in front, the innermost last.
#[derive(Debug, Default)]
pub struct Stops {
    /// The text the places are of.
    text: Arc<str>,
    ways: Vec<Way>,
}

/// An edit of a text: the bytes replaced, and how many came instead.
type Change = (Range<usize>, usize);

impl Stops {
    pub fn is_empty(&self) -> bool {
        self.ways.is_empty()
    }

    /// The text the places are of.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn clear(&mut self) {
        self.ways.clear();
    }

    /// An expansion went into the text at `at`; `text` is the text with it. Where the caret goes.
    pub fn begin(&mut self, kind: Kind, out: &Expansion, at: usize, text: Arc<str>) -> Go {
        let moved = |place: &Range<usize>| at + place.start..at + place.end;
        let end = at + out.end;
        self.text = text;
        if out.stops.is_empty() {
            return Go::End(end);
        }
        let stops = out.stops.iter();
        let way = Way {
            kind,
            stops: stops
                .map(|places| places.iter().map(moved).collect())
                .collect(),
            at: 0,
            end,
            whole: at..at + out.text.len(),
        };
        let first = way.stops[0].clone();
        if self.ways.len() == DEPTH {
            self.ways.remove(0);
        }
        self.ways.push(way);
        Go::Stop(first)
    }

    /// The program made edits of its own, in the order of their ranges: the places move with them.
    pub fn edited(&mut self, edits: &[(Range<usize>, String)], text: Arc<str>) {
        let changes: Vec<Change> = edits
            .iter()
            .map(|(range, new)| (range.clone(), new.len()))
            .collect();
        self.ways.retain_mut(|way| way.moved(&changes));
        self.text = text;
    }

    /// The person edited: the bytes `replaced` of the text before became `inserted` bytes, and the caret is at `caret`.
    pub fn follow(
        &mut self,
        text: &Arc<str>,
        replaced: Range<usize>,
        inserted: usize,
        caret: usize,
    ) {
        let old = std::mem::replace(&mut self.text, text.clone());
        if self.ways.is_empty() {
            return;
        }
        let replaced = at_the_caret(&old, text, replaced, inserted, caret);
        self.ways.retain_mut(|way| {
            let changes = match way.stops[way.at].len() {
                1 => Some(vec![(replaced.clone(), inserted)]),
                _ => way.typed_in_all(&old, text, &replaced),
            };
            changes.is_some_and(|changes| way.moved(&changes))
        });
    }

    /// The caret moved without an edit: outside of a template its way is over, at another stop it goes on from there.
    pub fn caret_moved(&mut self, caret: usize) {
        self.ways.retain_mut(|way| {
            let has = |place: &Range<usize>| place.start <= caret && caret <= place.end;
            if has(&way.stops[way.at][0]) {
                return true;
            }
            if way.kind == Kind::Call || !has(&way.whole) {
                return false;
            }
            let other = way.stops.iter().position(|places| places.iter().any(has));
            way.at = other.unwrap_or(way.at);
            true
        });
    }

    /// Tab, or Shift+Tab. `None`: the key is the field's.
    pub fn tab(&mut self, caret: usize, forward: bool) -> Option<Go> {
        let way = self.ways.last_mut()?;
        if way.kind == Kind::Call && (!forward || caret != way.stops[way.at][0].end) {
            return None;
        }
        if !forward {
            way.at = way.at.saturating_sub(1);
        } else if way.at + 1 < way.stops.len() {
            way.at += 1;
        } else {
            let end = way.end;
            self.ways.pop();
            return Some(Go::End(end));
        }
        Some(Go::Stop(way.stops[way.at].clone()))
    }

    /// Enter goes on through the variables of a template, as Tab does. `None`: the key is the field's.
    pub fn enter(&mut self, caret: usize) -> Option<Go> {
        let kind = self.ways.last()?.kind;
        (kind == Kind::Template)
            .then(|| self.tab(caret, true))
            .flatten()
    }

    /// The innermost way goes to its end at once: a call without parameters. `None`: it is no call, or there is none.
    pub fn leave_the_call(&mut self) -> Option<usize> {
        let way = self.ways.last()?;
        let end = (way.kind == Kind::Call).then_some(way.end)?;
        self.ways.pop();
        Some(end)
    }

    /// The places of the innermost template, each with whether the caret is there now. The parentheses of a call have none
    /// to show.
    pub fn places(&self) -> Vec<(Range<usize>, bool)> {
        let way = self
            .ways
            .iter()
            .rev()
            .find(|way| way.kind == Kind::Template);
        let stops = way.into_iter().flat_map(|way| {
            let numbered = way.stops.iter().enumerate();
            numbered.map(|(number, places)| (places, number == way.at))
        });
        stops
            .flat_map(|(places, now)| places.iter().map(move |place| (place.clone(), now)))
            .collect()
    }
}

impl Way {
    /// Moves the places with edits that are in the order of their ranges. `false`: one crosses the border of a place.
    fn moved(&mut self, changes: &[Change]) -> bool {
        let now = self.at;
        for (number, places) in self.stops.iter_mut().enumerate() {
            for place in places {
                match moved(place, changes, number == now) {
                    Some(there) => *place = there,
                    None => return false,
                }
            }
        }
        let Some(whole) = moved(&self.whole, changes, true) else {
            return false;
        };
        self.whole = whole;
        // What is typed right before the end is before the caret there.
        let shift: isize = changes
            .iter()
            .filter(|(range, _)| range.end <= self.end)
            .map(|(range, new)| *new as isize - range.len() as isize)
            .sum();
        self.end = self.end.saturating_add_signed(shift);
        true
    }

    /// The same typed at each place of the stop: the carets are in all of them. `None`: it is another edit.
    fn typed_in_all(&self, old: &str, new: &str, replaced: &Range<usize>) -> Option<Vec<Change>> {
        let mut places = self.stops[self.at].clone();
        places.sort_by_key(|place| place.start);
        let (first, last) = (places.first()?, places.last()?);
        if replaced.start < first.start || replaced.end > last.end {
            return None;
        }
        let grown = new.len() as isize - old.len() as isize;
        let count = places.len() as isize;
        if grown % count != 0 {
            return None;
        }
        let length = first.len().checked_add_signed(grown / count)?;
        let typed = new.get(first.start..first.start + length)?;
        let (mut before, mut now) = (first.start, first.start);
        for place in &places {
            // Between the places the text is the same.
            let between = old.get(before..place.start)?;
            let is_the_same = new.get(now..now + between.len()) == Some(between);
            now += between.len();
            if !is_the_same || new.get(now..now + length) != Some(typed) {
                return None;
            }
            now += length;
            before = place.end;
        }
        Some(places.into_iter().map(|place| (place, length)).collect())
    }
}

/// Where a place is after edits. What touches the place grows it when it `grows`. `None`: an edit crosses its border.
fn moved(place: &Range<usize>, changes: &[Change], grows: bool) -> Option<Range<usize>> {
    let (mut start, mut end) = (place.start as isize, place.end as isize);
    for (range, new) in changes {
        let by = *new as isize - range.len() as isize;
        let is_inside = place.start <= range.start && range.end <= place.end;
        if is_inside && grows {
            end += by;
        } else if range.end <= place.start {
            start += by;
            end += by;
        } else if range.start >= place.end {
        } else if is_inside {
            end += by;
        } else {
            return None;
        }
    }
    Some(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

/// The comparison of two texts finds an edit among the same characters after all of them (`a|a` with an `a` typed). The
/// same text comes out when the edit is at the caret, and that is where the person made it.
fn at_the_caret(
    old: &str,
    new: &str,
    replaced: Range<usize>,
    inserted: usize,
    caret: usize,
) -> Range<usize> {
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let typed = replaced
        .is_empty()
        .then(|| caret.checked_sub(inserted))
        .flatten();
    if let Some(start) = typed
        && start < replaced.start
        && new.get(start..replaced.start) == new.get(caret..replaced.start + inserted)
    {
        return start..start;
    }
    let gone = replaced.len();
    if inserted == 0
        && caret < replaced.start
        && old.get(caret..replaced.start) == old.get(caret + gone..replaced.end)
    {
        return caret..caret + gone;
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::super::template::{Layout, Value, expand};
    use super::*;

    /// A text with the caret, as the field of the editor has it.
    struct Field {
        stops: Stops,
        text: String,
        carets: Vec<Range<usize>>,
    }

    impl Field {
        /// The template in the place of `|`.
        fn new(kind: Kind, around: &str, template: &str) -> Self {
            let at = around.find('|').expect("a caret");
            let mut field = Self {
                stops: Stops::default(),
                text: around.replace('|', ""),
                carets: std::iter::once(at..at).collect(),
            };
            field.put(kind, template);
            field
        }

        fn put(&mut self, kind: Kind, template: &str) {
            let layout = Layout {
                indent: "",
                unit: "  ",
            };
            let out = expand(template, layout, |name| Value::Asked(name.to_lowercase()));
            let at = self.carets[0].clone();
            let edit = [(at.clone(), out.text.clone())];
            self.text.replace_range(at.clone(), &out.text);
            let text: Arc<str> = Arc::from(self.text.as_str());
            self.stops.edited(&edit, text.clone());
            let go = self.stops.begin(kind, &out, at.start, text);
            self.go(Some(go));
        }

        fn go(&mut self, go: Option<Go>) -> bool {
            match go {
                Some(Go::Stop(places)) => self.carets = places,
                Some(Go::End(at)) => self.carets = std::iter::once(at..at).collect(),
                None => return false,
            }
            true
        }

        /// Replaces the selections, or deletes before the carets for an empty text, and tells the comparison of the texts.
        fn types(&mut self, new: &str) {
            let old = self.text.clone();
            let mut order: Vec<usize> = (0..self.carets.len()).collect();
            order.sort_by_key(|index| std::cmp::Reverse(self.carets[*index].start));
            for index in order {
                let mut range = self.carets[index].clone();
                if new.is_empty() && range.is_empty() {
                    range.start -= 1;
                }
                self.text.replace_range(range.clone(), new);
                let shift = new.len() as isize - range.len() as isize;
                for caret in &mut self.carets {
                    if caret.start > range.start {
                        *caret = caret.start.saturating_add_signed(shift)
                            ..caret.end.saturating_add_signed(shift);
                    }
                }
                let after = range.start + new.len();
                self.carets[index] = after..after;
            }
            let (a, b) = (old.as_bytes(), self.text.as_bytes());
            let start = a.iter().zip(b).take_while(|(a, b)| a == b).count();
            let most = a.len().min(b.len()) - start;
            let ends = a.iter().rev().zip(b.iter().rev());
            let same = ends.take(most).take_while(|(a, b)| a == b).count();
            let text: Arc<str> = Arc::from(self.text.as_str());
            let inserted = b.len() - same - start;
            let caret = self.carets[0].end;
            self.stops
                .follow(&text, start..a.len() - same, inserted, caret);
        }

        fn tab(&mut self) -> bool {
            let go = self.stops.tab(self.carets[0].end, true);
            self.go(go)
        }

        fn selected(&self) -> Vec<&str> {
            let texts = self.carets.iter().map(|caret| &self.text[caret.clone()]);
            texts.collect()
        }

        /// The text with the first caret as `|`.
        fn seen(&self) -> String {
            let mut text = self.text.clone();
            text.insert(self.carets[0].end, '|');
            text
        }
    }

    /// E48: Tab goes from stop to stop with what is typed at each, then to the end, and then it is the field's again.
    #[test]
    fn e48_tab_goes_through_the_stops_and_out() {
        let mut field = Field::new(Kind::Template, "a |z", "f($X$, $Y$) $END$;");
        assert_eq!(field.selected(), ["x"]);
        field.types("one");
        field.types("1");
        assert!(field.tab());
        assert_eq!(field.selected(), ["y"]);
        field.types("two");
        let go = field.stops.tab(field.carets[0].end, false);
        assert!(field.go(go));
        assert_eq!(field.selected(), ["one1"], "back, with what was typed");
        assert!(field.tab() && field.tab());
        assert_eq!(field.seen(), "a f(one1, two) |;z");
        assert!(field.stops.is_empty());
        assert!(!field.tab(), "the way is over");
    }

    /// E48: what is typed at a variable is typed at every place of it, and the places after it move.
    #[test]
    fn e48_every_place_of_a_variable_takes_what_is_typed() {
        let mut field = Field::new(Kind::Template, "|", "$I$ = 0; $I$ < $N$; $I$++");
        assert_eq!(field.selected(), ["i", "i", "i"]);
        field.types("row");
        field.types("s");
        field.types("");
        assert_eq!(field.text, "row = 0; row < n; row++");
        assert!(field.tab());
        assert_eq!(field.selected(), ["n"]);
        let go = field.stops.tab(field.carets[0].end, false);
        assert!(field.go(go));
        assert_eq!(field.selected(), ["row", "row", "row"]);
    }

    /// E21: Tab goes out of the parentheses of a call from before the closing one; from the middle, and with Shift or
    /// Enter, the key is the field's.
    #[test]
    fn e21_tab_goes_out_of_the_parentheses() {
        let mut field = Field::new(Kind::Call, "|;", "greet($ARGUMENTS$)$END$");
        field.types("");
        field.types(")");
        assert_eq!(
            field.seen(),
            "greet()|);",
            "the same character as the one after the caret"
        );
        assert_eq!(field.stops.tab(7, false), None);
        assert_eq!(field.stops.enter(7), None);
        assert_eq!(field.stops.tab(6, true), None, "not before the closing one");
        assert!(field.tab());
        assert_eq!(field.seen(), "greet())|;");
    }

    /// E21: a call inside of a call: Tab goes out of the inner one, then out of the outer one.
    #[test]
    fn e21_a_call_in_a_call_is_a_way_of_its_own() {
        let mut field = Field::new(Kind::Call, "|", "one($A$)$END$");
        field.put(Kind::Call, "two($B$)$END$");
        field.types("1");
        assert!(field.tab());
        assert_eq!(field.seen(), "one(two(1)|)");
        assert!(field.tab());
        assert_eq!(field.seen(), "one(two(1))|");
        assert!(!field.tab());
    }

    /// E48: an edit across the border of a place ends the way, as undo of the template does; an import that the program
    /// adds above only moves it.
    #[test]
    fn e48_an_edit_across_a_place_ends_the_way() {
        let mut field = Field::new(Kind::Template, "|", "f($X$, $Y$)");
        let import = [(0..0, "import a;\n".to_owned())];
        let text = Arc::from(format!("import a;\n{}", field.text));
        field.stops.edited(&import, text);
        assert_eq!(field.stops.places(), [(12..13, true), (15..16, false)]);
        let text: Arc<str> = Arc::from("import a;\n)");
        field.stops.follow(&text, 10..16, 0, 10);
        assert!(field.stops.is_empty());
    }

    /// E48: the caret outside of the template ends its way; at another stop the way goes on from there. The caret outside
    /// of the parentheses ends the way of a call.
    #[test]
    fn e48_the_caret_of_the_person_takes_the_way_with_it() {
        let mut field = Field::new(Kind::Template, "ab |", "f($X$, $Y$, $Z$)");
        field.stops.caret_moved(9);
        assert!(field.tab());
        assert_eq!(field.selected(), ["z"], "after the second");
        field.stops.caret_moved(3);
        assert!(
            !field.stops.is_empty(),
            "before the name, still in the template"
        );
        field.stops.caret_moved(1);
        assert!(field.stops.is_empty());
        let mut field = Field::new(Kind::Call, "|", "f($X$)$END$");
        field.stops.caret_moved(4);
        assert!(field.stops.is_empty());
    }

    /// E21: a call without parameters is left at once; a template is not.
    #[test]
    fn e21_a_call_without_parameters_is_left_at_once() {
        let mut field = Field::new(Kind::Call, "|", "now($X$)$END$");
        assert_eq!(field.stops.leave_the_call(), Some("now(x)".len()));
        assert!(field.stops.is_empty());
        let mut field = Field::new(Kind::Template, "|", "now($X$)$END$");
        assert_eq!(field.stops.leave_the_call(), None);
        assert!(!field.stops.is_empty());
    }

    /// E48: the end of a template and a stop that begins where another ends keep their own text.
    #[test]
    fn e48_what_is_typed_at_a_border_belongs_to_the_stop_of_the_caret() {
        let mut field = Field::new(Kind::Template, "|;", "$X$$Y$$END$");
        field.types("ab");
        field.types("c");
        assert!(field.tab());
        assert_eq!(field.selected(), ["y"], "the next one did not grow");
        field.types("d");
        field.types("e");
        let go = field.stops.tab(field.carets[0].end, false);
        assert!(field.go(go));
        assert_eq!(field.selected(), ["abc"], "nor did the one before");
        let go = field.stops.enter(field.carets[0].end);
        assert!(field.go(go));
        assert_eq!(field.selected(), ["de"], "Enter goes on as Tab");
        assert!(field.tab());
        assert_eq!(field.seen(), "abcde|;");
    }

    /// E48: a character deleted before the same character after the stop goes from the stop: the comparison of the texts
    /// finds the other one.
    #[test]
    fn e48_the_same_character_after_a_stop_is_not_of_it() {
        let mut field = Field::new(Kind::Template, "|", "$A$a, $B$");
        assert_eq!(field.stops.places()[0], (0..1, true));
        field.stops.follow(&Arc::from("a, b"), 1..2, 0, 0);
        assert_eq!(field.stops.places(), [(0..0, true), (3..4, false)]);
        // Another character there: it is the one after the stop that went, and the stop stays.
        let mut field = Field::new(Kind::Template, "|", "$A$x, $B$");
        field.stops.follow(&Arc::from("a, b"), 1..2, 0, 0);
        assert_eq!(field.stops.places(), [(0..1, true), (3..4, false)]);
    }

    /// E48: another text at one of the places of a variable, or between them, is an edit of its own: the way is over.
    #[test]
    fn e48_the_places_of_a_variable_that_differ_end_the_way() {
        for (now, stays) in [("ab,ab", true), ("ab,cd", false), ("ab;ab", false)] {
            let mut field = Field::new(Kind::Template, "|", "$I$,$I$");
            field.stops.follow(&Arc::from(now), 0..3, 5, 2);
            assert_eq!(!field.stops.is_empty(), stays, "{now}");
        }
    }

    /// E21: the caret that moves inside of the parentheses stays on its way.
    #[test]
    fn e21_the_caret_moves_inside_of_the_parentheses() {
        let mut field = Field::new(Kind::Call, "|", "f($X$)$END$");
        field.types("abc");
        field.stops.caret_moved(3);
        assert!(!field.stops.is_empty());
        assert!(field.stops.tab(5, true).is_some());
    }
}
