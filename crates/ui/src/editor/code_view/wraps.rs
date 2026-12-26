//! Soft wrap (E40, ED-113, ED-114, ED-115, docs/decisions/0180): a line that does not fit goes on in the next row. The files
//! of the masks wrap, the one a person told so, and a text with a line of a hundred thousand letters.
//!
//! The field of Rune breaks the lines and tells nobody where, so the same measure is taken here, at the same width, for
//! [`Rows`](super::rows::Rows): only of the lines that may not fit, and after an edit only of the ones it touched.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    ops::Range,
};

use rune::{Direction, El, TextStyle, Tx, el, text, text::RichLayoutOptions};
use webcyclone_core::{
    SettingsStore,
    api::{settings::Settings as _, values::Value},
};
use webcyclone_view_api::Look;

use super::{
    folding::{Folding, folds::Fold},
    place::cells,
    rows::Rows,
    settings::is_on,
    stripe,
};
use crate::{
    editor::{
        Tab,
        body::Gutter,
        sight::{self, Height},
        text::{self as texts, count_line_feeds},
        view::{PAD_X, PAD_Y},
    },
    fonts::CodeFont,
    settings_window::pages::Page,
    window::State,
};

/// Whether the files of the masks wrap by themselves.
pub const SOFT_WRAP: &str = "editor.soft-wrap";
/// Whether the rows after the first one of a line begin where its letters do.
pub const INDENT: &str = "editor.soft-wrap-indent";
pub const MASKS: &str = "editor.soft-wrap-files";
/// A text with a longer line wraps whatever its name is.
pub const LONGER_THAN: &str = "editor.soft-wrap-longer-than";
/// Wraps the text in front or stops it, until its tab is closed.
pub const TOGGLE: &str = "editor.toggle-soft-wrap";
pub const CONFIGURE: &str = "editor.configure-soft-wrap";

/// The masks and the length of the reference.
pub const MASKS_STANDARD: &[&str] = &["*.md", "*.txt", "*.rst", "*.adoc"];
pub const LONGER_THAN_STANDARD: i64 = 100_000;

/// The page of the settings window with its settings.
const IN_THE_SETTINGS: Page = Page::Own("general");
/// In a window that has no room for the text the lines are as wide as this.
const LEAST: f32 = 80.;
/// After a row that goes on below, on the line of the caret.
const SIGN: &str = "↵";
/// How much of the color of the muted text the sign has.
const SHARE: f32 = 0.7;

/// The key of the sign after a row, from zero.
pub fn sign_key(row: usize) -> String {
    format!("soft-wrap-sign-{row}")
}

#[cfg(test)]
thread_local! {
    /// How many lines were laid out, for the tests.
    pub(super) static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the settings, the place and the font want of the rows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wanted {
    width: f32,
    style: TextStyle,
    tab_size: usize,
    /// The rows after the first one begin under the first letter of the line.
    is_indented: bool,
}

/// How the lines are broken: as the field does it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    of: Wanted,
    /// A row has room for so many letters whatever they are.
    fits: usize,
}

impl Measure {
    fn new(of: Wanted) -> Self {
        let style = of.style;
        let [narrow, digit, wide] = ["i", "0", "W"].map(|sign| rune::text::advance(sign, style));
        // A font a person chose may have letters of different widths: the widest are less than three digits.
        let cell = match (wide - narrow).abs() < 0.01 {
            true => wide,
            false => 3. * digit,
        };
        Self {
            of,
            fits: (of.width / cell.max(1.)) as usize,
        }
    }

    /// Where each row of a line of cells begins.
    fn starts(&self, cells: &str) -> Vec<usize> {
        if cells.len() <= self.fits {
            return vec![0];
        }
        #[cfg(test)]
        MEASURED.set(MEASURED.get() + 1);
        let measured = |cells: &str, width: f32| -> Vec<usize> {
            let options = RichLayoutOptions::new()
                .direction(Direction::Ltr)
                .wrap_anywhere();
            let rows = rune::text::measure_lines_with(cells, self.of.style, Some(width), options);
            rows.into_iter().map(|(row, _)| row.start).collect()
        };
        let mut starts = measured(cells, self.of.width);
        let indent = self.indent_of(cells);
        if let Some(&second) = starts.get(1).filter(|_| indent > 0.) {
            // The other rows are narrower than the first one.
            let rest = measured(&cells[second..], self.of.width - indent);
            starts.truncate(1);
            starts.extend(rest.into_iter().map(|start| second + start));
        }
        match starts.is_empty() {
            true => vec![0],
            false => starts,
        }
    }

    /// How far from the left the rows after the first one of a line of cells begin: under its first letter, and not
    /// behind the middle, as the field has them.
    fn indent_of(&self, cells: &str) -> f32 {
        if !self.of.is_indented {
            return 0.;
        }
        let blanks = cells.bytes().take_while(|&byte| byte == b' ').count();
        rune::text::advance(&cells[..blanks], self.of.style).min(self.of.width / 2.)
    }

    /// Where a row of a line of cells begins: `part` is its number in the line, from zero.
    fn left_of(&self, cells: &str, part: usize) -> f32 {
        match part {
            0 => 0.,
            _ => self.indent_of(cells),
        }
    }

    fn rows_of(&self, line: &str) -> usize {
        // No letter is wider than its bytes, but a tab is.
        let fits = |line: &str| {
            line.len() <= self.fits / self.of.tab_size || {
                let tabs = line.bytes().filter(|&byte| byte == b'\t').count();
                line.len() + tabs * (self.of.tab_size - 1) <= self.fits
            }
        };
        match fits(line) {
            true => 1,
            false => self.starts(&cells(line, self.of.tab_size)).len(),
        }
    }

    /// The lines that take more rows than one, and how many. The first of the lines is `first`.
    fn wrapped<'a>(
        &self,
        lines: impl Iterator<Item = &'a str>,
        first: usize,
    ) -> Vec<(usize, usize)> {
        let rows = lines.map(|line| self.rows_of(line)).enumerate();
        rows.filter(|(_, rows)| *rows > 1)
            .map(|(at, rows)| (first + at, rows))
            .collect()
    }
}

/// The soft wrap of a tab.
#[derive(Default)]
pub struct Wraps {
    /// What a person told this tab.
    wanted: Option<bool>,
    /// How many letters the longest line there was has; `None`: nobody looked.
    longest: Option<usize>,
    /// `None`: the lines do not wrap.
    measure: Option<Measure>,
    /// The lines that take more rows than one, as if nothing was folded.
    own: Vec<(usize, usize)>,
    /// The same of the lines a fold begins on, with what stands for it and what is behind it.
    folded: Vec<(usize, usize)>,
    /// The same of the lines with an inlay hint, which has a room in them.
    hinted: Vec<(usize, usize)>,
    /// The folds and the rooms the two are of; `None`: they are to be measured again.
    of: Option<u64>,
}

impl Wraps {
    pub(in crate::editor) fn is_on(&self) -> bool {
        self.measure.is_some()
    }

    /// How wide the field is; `None`: as wide as its longest line.
    pub(in crate::editor) fn width_of_the_field(&self) -> Option<f32> {
        self.measure.map(|measure| measure.of.width + 2. * PAD_X)
    }

    /// Whether the field begins the rows after the first one of a line under its first letter.
    pub(in crate::editor) fn is_indented(&self) -> bool {
        self.measure.is_some_and(|measure| measure.of.is_indented)
    }

    /// How many rows a line would have without the hints in it.
    #[cfg(test)]
    pub(super) fn rows_without_hints(&self, line: usize) -> usize {
        let own = self.own.iter().find(|(own, _)| *own == line);
        own.map_or(1, |(_, rows)| *rows)
    }

    /// The field shows something else in place of parts of the text.
    pub(super) fn measure_again(&mut self) {
        self.of = None;
    }

    /// The rows of the lines that are seen and take more than one, for the folds as they are now.
    pub(super) fn seen(&self, folds: &[Fold]) -> Vec<(usize, usize)> {
        if folds.is_empty() && self.hinted.is_empty() {
            return self.own.clone();
        }
        let begins_a_row = |line: usize| {
            let fold = folds.get(folds.partition_point(|fold| fold.region.last < line));
            fold.is_some_and(|fold| fold.region.first == line)
        };
        // A room makes a line longer only: one that takes more rows without it does with it.
        let has_a_hint = |line: usize| {
            let found = self.hinted.binary_search_by_key(&line, |(line, _)| *line);
            found.is_ok()
        };
        let own = self.own.iter().filter(|(line, _)| !has_a_hint(*line));
        let own = own.chain(&self.hinted);
        let own = own.filter(|(line, _)| is_apart(folds, *line));
        let folded = self.folded.iter().filter(|(line, _)| begins_a_row(*line));
        let mut seen: Vec<_> = own.chain(folded).copied().collect();
        seen.sort_unstable();
        seen
    }

    /// Whether the text of a file is to wrap. What a person told the tab goes before the settings.
    fn is_wanted(&self, settings: &SettingsStore, name: &str) -> bool {
        if let Some(wanted) = self.wanted {
            return wanted;
        }
        let most = match settings.get(LONGER_THAN.into()) {
            Ok(Value::Integer(most)) => usize::try_from(most).unwrap_or(0),
            _ => 0,
        };
        let is_long = most > 0 && self.longest.is_some_and(|longest| longest > most);
        is_long || is_on(settings, SOFT_WRAP) && is_masked(settings, name)
    }
}

/// Whether a mask of the settings is the one of a file.
fn is_masked(settings: &SettingsStore, path: &str) -> bool {
    matches!(settings.get(MASKS.into()), Ok(Value::Texts(masks)) if is_among(&masks, path))
}

/// Whether one of the masks is the one of a file.
pub(in crate::editor) fn is_among(masks: &[String], path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let name: Vec<char> = name.chars().collect();
    // The reference writes them in one line with `;`: such a one is taken too.
    let mut masks = masks.iter().flat_map(|masks| masks.split(';'));
    masks.any(|mask| {
        let mask: Vec<char> = mask.trim().to_lowercase().chars().collect();
        !mask.is_empty() && fits(&mask, &name)
    })
}

/// Whether a mask is the one of a file: of its name, and with a slash of its whole path.
pub(in crate::editor) fn is_of_a_file(mask: &str, path: &str) -> bool {
    let of = match mask.contains('/') {
        true => path,
        false => path.rsplit('/').next().unwrap_or(path),
    };
    let letters = |text: &str| text.to_lowercase().chars().collect::<Vec<char>>();
    fits(&letters(mask), &letters(of))
}

/// Whether a name is the one of a mask, where `*` is any letters and `?` one.
fn fits(mask: &[char], name: &[char]) -> bool {
    let (mut at, mut of) = (0, 0);
    // The last `*` and how much of the name it has taken.
    let mut star = None;
    while of < name.len() {
        match mask.get(at) {
            Some('*') => {
                star = Some((at, of));
                at += 1;
            }
            Some(sign) if *sign == '?' || *sign == name[of] => {
                at += 1;
                of += 1;
            }
            _ => {
                let Some((from, taken)) = star else {
                    return false;
                };
                star = Some((from, taken + 1));
                at = from + 1;
                of = taken + 1;
            }
        }
    }
    mask[at..].iter().all(|sign| *sign == '*')
}

/// How many letters the longest of some lines has.
fn longest<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    let longest = lines.max_by_key(|line| line.len());
    longest.map_or(0, |line| line.chars().count())
}

/// Whether no fold begins on a line or hides it.
fn is_apart(folds: &[Fold], line: usize) -> bool {
    let fold = folds.get(folds.partition_point(|fold| fold.region.last < line));
    fold.is_none_or(|fold| line < fold.region.first)
}

/// The folds that are seen and the rooms, as one number.
fn stamp(folding: &Folding) -> u64 {
    let mut hasher = DefaultHasher::new();
    for fold in folding.folds().seen() {
        (fold.region.first, fold.region.last, &fold.region.hidden).hash(&mut hasher);
    }
    folding.rooms().hash(&mut hasher);
    hasher.finish()
}

/// Measures the lines the folds begin on, and the ones with a hint.
fn measure_what_is_shown(tab: &mut Tab) {
    let folding = &tab.parts.code_view.folding;
    let folds = folding.folds().seen();
    let of = stamp(folding);
    let (folded, hinted) = match tab.parts.code_view.wraps.measure {
        None => (Vec::new(), Vec::new()),
        Some(measure) => {
            let rows_of = |line: usize| (line, measure.starts(&tab.whole_row(line)).len());
            // One that begins where the one before it ends is in its row.
            let mut before = None;
            let firsts = folds.iter().filter_map(|fold| {
                let is_first = before.replace(fold.region.last) != Some(fold.region.first);
                is_first.then_some(fold.region.first)
            });
            let folded = firsts.map(rows_of).filter(|(_, rows)| *rows > 1).collect();
            let hinted = tab.parts.code_view.hints.lines().into_iter();
            let hinted = hinted.filter(|line| is_apart(folds, *line));
            let hinted = hinted.map(rows_of).filter(|(_, rows)| *rows > 1).collect();
            (folded, hinted)
        }
    };
    let wraps = &mut tab.parts.code_view.wraps;
    wraps.folded = folded;
    wraps.hinted = hinted;
    wraps.of = Some(of);
}

/// The text is another version: the lines the edit touched are measured, the ones after it go with it.
pub(in crate::editor) fn edited(tab: &mut Tab, change: &texts::Change) {
    let content = tab.snapshot.clone();
    let start = change.replaced.start;
    let first = change.edit.range.start.line as usize;
    let count = count_line_feeds(&content.as_bytes()[start..start + change.inserted]);
    let from = content[..start].rfind('\n').map_or(0, |feed| feed + 1);
    let lines = || content[from..].split('\n').take(count + 1);
    let wraps = &mut tab.parts.code_view.wraps;
    if let Some(was) = wraps.longest {
        wraps.longest = Some(was.max(longest(lines())));
    }
    let Some(measure) = wraps.measure else {
        return;
    };
    let before = count.saturating_add_signed(-change.lines);
    let own = &mut wraps.own;
    let start = own.partition_point(|(line, _)| *line < first);
    let end = own.partition_point(|(line, _)| *line <= first + before);
    for (line, _) in &mut own[end..] {
        *line = line.saturating_add_signed(change.lines);
    }
    own.splice(start..end, measure.wrapped(lines(), first));
    measure_what_is_shown(tab);
}

/// Wraps the texts in sight, or stops them, when the settings, the width of their place or the font want it; `false`: they
/// look as they did. What stood at the top stays there.
pub(in crate::editor) fn follow(s: &mut State, tx: &mut Tx) -> bool {
    let editor = &mut s.editor;
    let Some(settings) = editor.link.as_ref().map(|link| link.settings.clone()) else {
        return false;
    };
    let height = editor.height.clone();
    let mut changed = false;
    for id in editor.texts_in_sight() {
        // The rows are of a version, the field is newer.
        if editor.dirty && editor.front == Some(id) {
            continue;
        }
        let Some(tab) = editor.tab_mut(id) else {
            continue;
        };
        let Some(is_scrolled) = wrap(tab, &settings, &s.code_font, &height) else {
            continue;
        };
        changed = true;
        if is_scrolled {
            sight::show(editor, id, tx);
        }
    }
    changed
}

/// Wraps a text or stops it; `None`: it looks as it did. Whether it is scrolled for that.
fn wrap(tab: &mut Tab, settings: &SettingsStore, font: &CodeFont, height: &Height) -> Option<bool> {
    let across = height.across_of(tab.id);
    let wraps = &mut tab.parts.code_view.wraps;
    if wraps.longest.is_none() {
        wraps.longest = Some(longest(tab.snapshot.split('\n')));
    }
    let wanted = (across > 0. && wraps.is_wanted(settings, &tab.name)).then(|| {
        let style = font.style_of(tab.lines);
        let gutter = Gutter::of(Some(settings), tab, style).width();
        let width = across - gutter - stripe::WIDTH - 2. * PAD_X;
        let centered = tab.parts.code_view.centered;
        let width = centered.map_or(width, |centered| width.min(centered.width));
        let tab_size = tab.indentation.size.max(1) as usize;
        Wanted {
            width: width.max(LEAST),
            style,
            tab_size,
            is_indented: is_on(settings, INDENT),
        }
    });
    let wraps = &tab.parts.code_view.wraps;
    let now = wraps.measure.map(|measure| measure.of);
    let is_same = now == wanted;
    let of = stamp(&tab.parts.code_view.folding);
    if is_same && (wanted.is_none() || wraps.of == Some(of)) {
        return None;
    }
    let top = height.top_of(tab);
    if !is_same {
        let measure = wanted.map(Measure::new);
        let own = measure.map(|measure| measure.wrapped(tab.snapshot.split('\n'), 0));
        let wraps = &mut tab.parts.code_view.wraps;
        wraps.measure = measure;
        wraps.own = own.unwrap_or_default();
    }
    measure_what_is_shown(tab);
    Some(sight::keep(tab, height, top))
}

/// Whether the long lines of the tab in front go on below.
pub fn wraps_in_front(editor: &crate::editor::Editor) -> bool {
    let tab = editor.front();
    tab.is_some_and(|tab| tab.parts.code_view.wraps.is_on())
}

/// Does a command of the soft wrap; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        TOGGLE => {
            if let Some(tab) = s.editor.front_mut() {
                let wraps = &mut tab.parts.code_view.wraps;
                wraps.wanted = Some(!wraps.is_on());
            }
            s.editor.touched();
        }
        CONFIGURE => crate::settings_window::open_at(s, IN_THE_SETTINGS, tx),
        _ => return false,
    }
    true
}

/// The signs after the rows of the line of the caret that go on below. `left`: where the field begins.
pub(in crate::editor) fn signs(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> Vec<El> {
    let line = rows.shown(tab.caret_line);
    let count = rows.height_of(line);
    let Some(measure) = tab.parts.code_view.wraps.measure.filter(|_| count > 1) else {
        return Vec::new();
    };
    let (first, height) = (rows.of(line), style.line_px());
    let whole = tab.whole_row(line);
    let starts = measure.starts(&whole);
    // The rows are of the last version, the line may be a newer one.
    let ends = starts.windows(2).take(count - 1).enumerate();
    let signs = ends.map(|(at, row)| {
        let shown = whole[row[0]..row[1]].trim_end();
        let x = left + PAD_X + measure.left_of(&whole, at) + rune::text::advance(shown, style);
        el().key(sign_key(first + at))
            .pin(
                Some(x),
                Some(PAD_Y + (first + at) as f32 * height),
                None,
                None,
            )
            .h(height)
            .a11y_hidden()
            .child(text(SIGN).font(style).color(look.muted().alpha(SHARE)))
    });
    signs.collect()
}

impl Tab {
    /// What the row of a line shows, as if it did not wrap: what stands for the folds in it, too.
    fn whole_row(&self, line: usize) -> String {
        let content = &*self.snapshot;
        let folds = self.parts.code_view.folding.folds().seen();
        let at = folds.partition_point(|fold| fold.region.first < line);
        let mut last = line;
        for fold in &folds[at..] {
            if fold.region.first != last {
                break;
            }
            last = fold.region.last;
        }
        let start = self.start_of(last);
        let end = content[start..].find('\n');
        self.before_in_row(end.map_or(content.len(), |end| start + end))
    }

    /// In which of the rows of its line a place is, from zero, and how far from the left of the text it is there.
    /// `line`: the line that has the row.
    pub(in crate::editor) fn in_its_row(
        &self,
        line: usize,
        at: usize,
        style: TextStyle,
    ) -> (usize, f32) {
        let before = self.before_in_row(at);
        let Some(measure) = &self.parts.code_view.wraps.measure else {
            return (0, rune::text::advance(&before, style));
        };
        let whole = self.whole_row(line);
        let starts = measure.starts(&whole);
        let part = starts.partition_point(|start| *start <= before.len());
        let part = part.saturating_sub(1);
        match before.get(starts[part]..) {
            Some(before) => {
                let left = measure.left_of(&whole, part);
                (part, left + rune::text::advance(before, style))
            }
            None => (0, rune::text::advance(&before, style)),
        }
    }

    /// The bytes of the cells of a line, without folds, that one of its rows has, and where the row begins.
    pub(super) fn part_of(&self, line: &str, part: usize) -> (Range<usize>, f32) {
        let Some(measure) = &self.parts.code_view.wraps.measure else {
            return (0..usize::MAX, 0.);
        };
        let cells = cells(line, measure.of.tab_size);
        let starts = measure.starts(&cells);
        let start = starts.get(part).copied().unwrap_or(usize::MAX);
        let end = starts.get(part + 1).copied().unwrap_or(usize::MAX);
        (start..end, measure.left_of(&cells, part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E40, ED-114: a mask is of the whole name, in letters of any case.
    #[test]
    fn e40_ed114_a_mask_is_the_one_of_a_name() {
        let fits = |mask: &str, name: &str| {
            let [mask, name] = [mask, name].map(|text| text.chars().collect::<Vec<_>>());
            super::fits(&mask, &name)
        };
        for (mask, name) in [
            ("*.md", "readme.md"),
            ("*.md", ".md"),
            ("read*", "readme.md"),
            ("*a*b?", "xaybabc"),
            ("notes", "notes"),
            ("заметки.*", "заметки.txt"),
        ] {
            assert!(fits(mask, name), "{mask} {name}");
        }
        for (mask, name) in [
            ("*.md", "readme.mdx"),
            ("*.md", "md"),
            ("?.txt", ".txt"),
            ("notes", "notes.txt"),
            ("", "a"),
        ] {
            assert!(!fits(mask, name), "{mask} {name}");
        }
    }

    /// E40: the longest line in letters, not in bytes.
    #[test]
    fn e40_the_longest_line_is_counted_in_letters() {
        assert_eq!(longest("ab\nпривет\nabc".split('\n')), 6);
        assert_eq!(longest("".split('\n')), 0);
    }
}
