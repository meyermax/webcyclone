//! How the tab of a difference is drawn (UI-28, RS-2, docs/decisions/0154, 0163). The rows are columns beside each other
//! in one viewport: the code of the old side, the numbers of both sides with the lane between them, the code of the new
//! side; in one column the numbers and the code. Each column builds the rows in sight only (`El::virtual_rows_erased`),
//! and is a text of its own to select and to copy: a selection takes the lines of one side.

use std::{borrow::Cow, collections::BTreeSet, ops::Range, rc::Rc, sync::Arc};

use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Span, TextStyle, Tx, TxHandler, WheelEvent,
    col, el, row, text,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Glyph, Look, UI_TEXT_SIZE};

use super::{
    Core, Inner, Shown, line_of,
    read::{Dress, Text},
    rows::{Row, Rows},
};
use crate::{
    commit::Check,
    diff::{
        Change, Group, Problem, Side,
        commands::{
            COLLAPSE_UNCHANGED, HAS_NEXT_FILE, HAS_PREVIOUS_FILE, JUMP_TO_SOURCE, NEXT_DIFFERENCE,
            NEXT_FILE, PREVIOUS_DIFFERENCE, PREVIOUS_FILE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT,
        },
    },
    views::parts::{self, Button, Given, button_color, separator, small},
};

/// The key of the tab: it takes the focus.
pub const ROOT: &str = "git-diff";
/// The key of the viewport of the lines.
pub const BODY: &str = "git-diff-body";

/// How much of the color of its kind a changed line has over the background, and a changed word over the line. The code
/// on them is readable in both themes (UI-5).
pub const LINE_TINT: f32 = 0.12;
pub const WORD_TINT: f32 = 0.3;

/// The key of the flag of a group, by its place in the difference.
pub fn choose_key(group: usize) -> String {
    format!("diff-choose-{group}")
}

/// The key of the arrow of a group, which takes it back.
pub fn group_key(group: usize) -> String {
    format!("diff-group-{group}")
}

/// The key of a fold, by its row.
pub fn fold_key(row: usize) -> String {
    format!("diff-fold-{row}")
}

/// The height of the bar and of the headers.
const BAR: f32 = 30.;
const HEADER: f32 = 24.;
/// The room around the numbers, and the width of the place of a flag or of an arrow in the lane.
const NUMBER_PAD: f32 = 8.;
const PLACE: f32 = 18.;
/// The room before the code of a line, and after the longest one.
const CODE_PAD: f32 = 8.;
/// The most bytes of a line that are drawn: a line of a minified file is one text of a megabyte.
const LONGEST_DRAWN: usize = 10_000;
/// How far an arrow key moves the code to a side.
const STEP_ACROSS: f32 = 40.;

pub(super) fn view(core: &Rc<Core>, look: &Look) -> El {
    core.line.set(look.code_line);
    let inner = core.inner.borrow();
    let keys_core = core.clone();
    let mut root = col()
        .key(ROOT)
        .role("region")
        .label(inner.title())
        .focusable(true)
        .no_focus_ring()
        .w_full()
        .h_full()
        .min_h(0.)
        .fill(look.editor_card())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .on_key_any(move |event: &KeyEvent, _tx: &mut Tx| on_key(&keys_core, event));
    // What the conditions of Compare Previous File and Compare Next File ask for.
    if inner.neighbor(false).is_some() {
        root = root.key_context(HAS_PREVIOUS_FILE);
    }
    if inner.neighbor(true).is_some() {
        root = root.key_context(HAS_NEXT_FILE);
    }
    root = root.child(bar(core, &inner, look));
    if let Some(headers) = headers(core, &inner, look) {
        root = root.child(headers);
    }
    root.child(body(core, &inner, look).grow(1.).min_h(0.))
}

/// Space chooses the current group; the arrows and the keys of the pages scroll.
fn on_key(core: &Rc<Core>, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let (line, page) = (core.line.get(), core.viewport.get());
    match &event.key {
        Key::Text(text) if text == " " => return core.toggle_current_group(),
        Key::Up => core.scroll_by(-line),
        Key::Down => core.scroll_by(line),
        Key::PageUp => core.scroll_by(line - page),
        Key::PageDown => core.scroll_by(page - line),
        Key::Home => core.scroll_by(f32::MIN),
        Key::End => core.scroll_by(f32::MAX),
        Key::Left => core.move_across(-STEP_ACROSS),
        Key::Right => core.move_across(STEP_ACROSS),
        _ => return false,
    }
    true
}

/// A button of the bar runs its command as the person does with its keys, in the tab.
fn command(given: &Given, command: &'static str) -> TxHandler {
    let given = given.clone();
    TxHandler::any(move |tx: &mut Tx| {
        tx.focus(ROOT, false);
        given.run(command);
    })
}

/// The bar of the reference (UI-28): the previous and the next difference, Jump to Source, the previous and the next file
/// of the list with their count, Collapse Unchanged Fragments; at the right what the bar has to say, how many differences
/// there are (and how many are in the commit) and the two layouts.
fn bar(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let groups = inner.groups().len();
    let (previous_file, next_file) = (inner.neighbor(false), inner.neighbor(true));
    let action = |command_id, title: String, picture, enabled, on| {
        let tooltip = given.tooltip(&title, command_id);
        let press = command(given, command_id);
        Button {
            key: command_id,
            title: &title,
            tooltip,
            picture,
            enabled,
            on,
        }
        .draw(look, press)
    };
    let icon = |icon: ActionIcon, enabled| {
        given.icon(&Icon::Action(icon), look, Some(button_color(look, enabled)))
    };
    let glyph = |glyph: Glyph, enabled| given.glyph(glyph, look, Some(button_color(look, enabled)));
    let mut bar = row()
        .key("diff-toolbar")
        .role("toolbar")
        .label(given.text("diff.toolbar"))
        .w_full()
        .h(BAR)
        .px(8.)
        .gap(2.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border());
    let can_go = groups > 0 || previous_file.is_some();
    bar = bar.child(action(
        PREVIOUS_DIFFERENCE,
        given.text("commands.previous-difference"),
        icon(ActionIcon::Previous, can_go),
        can_go,
        None,
    ));
    let can_go = groups > 0 || next_file.is_some();
    bar = bar.child(action(
        NEXT_DIFFERENCE,
        given.text("commands.next-difference"),
        icon(ActionIcon::Next, can_go),
        can_go,
        None,
    ));
    let can_jump = inner.source_line().is_some();
    bar = bar.child(action(
        JUMP_TO_SOURCE,
        given.text("commands.diff-jump-to-source"),
        icon(ActionIcon::Draft, can_jump),
        can_jump,
        None,
    ));
    if let Some(files) = inner.files_text() {
        bar = bar
            .child(separator(look))
            .child(action(
                PREVIOUS_FILE,
                given.text("commands.diff-previous-file"),
                glyph(Glyph::Back, previous_file.is_some()),
                previous_file.is_some(),
                None,
            ))
            .child(small(files, look.muted()).key("diff-files").px(4.))
            .child(action(
                NEXT_FILE,
                given.text("commands.diff-next-file"),
                glyph(Glyph::Forward, next_file.is_some()),
                next_file.is_some(),
                None,
            ));
    }
    bar = bar
        .child(separator(look))
        .child(action(
            COLLAPSE_UNCHANGED,
            given.text("commands.diff-collapse-unchanged"),
            icon(ActionIcon::CollapseAll, true),
            true,
            Some(inner.collapsed),
        ))
        .child(el().grow(1.));
    if let Some(hint) = inner.hint() {
        let color = look.color(ColorRole::Info);
        bar = bar.child(small(hint, color).key("diff-hint").role("status").px(8.));
    }
    if let Some(note) = &inner.note {
        let color = look.color(ColorRole::Error);
        let note = small(note.clone(), color).key("diff-note").role("alert");
        bar = bar.child(note.px(8.).truncate().shrink());
    }
    if let Some(differences) = core.differences_text() {
        bar = bar.child(
            small(differences, look.muted())
                .key("diff-differences")
                .px(8.),
        );
    }
    // The layout that is shown is only marked; the other one switches to itself.
    let split = inner.split;
    let layout = |key, title: String, of_split: bool| {
        let enabled = split != of_split;
        let picture = layout_picture(of_split, button_color(look, enabled));
        let tooltip = given.tooltip(&title, TOGGLE_DIFF_LAYOUT);
        let press = command(given, TOGGLE_DIFF_LAYOUT);
        Button {
            key,
            title: &title,
            tooltip,
            picture,
            enabled,
            on: Some(!enabled),
        }
        .draw(look, press)
    };
    bar.child(layout("diff-split", given.text("diff.layout.split"), true))
        .child(layout(
            "diff-unified",
            given.text("diff.layout.unified"),
            false,
        ))
}

/// Two columns side by side, or one column with lines: the pictures of the switch of the layout.
fn layout_picture(split: bool, color: Color) -> El {
    let frame = |width| col().size(width, 12.).radius(2.).border(1., color);
    match split {
        true => row().gap(2.).child(frame(6.)).child(frame(6.)),
        false => {
            let line = || el().w(8.).h(1.).fill(color);
            frame(14.).center().gap(2.).child(line()).child(line())
        }
    }
}

/// What each side is, above it (UI-28): at the left a lock, the revision and the name of the file; at the right the
/// current version — with the flag of the whole file in a tab of a commit — or the revision with a lock.
fn headers(core: &Rc<Core>, inner: &Inner, look: &Look) -> Option<El> {
    let compared = inner.compared()?;
    let change = compared.difference.change();
    let note = match change {
        Change::Added if compared.sides.untracked => Some(Message::new("diff.change.untracked")),
        Change::Added => Some(Message::new("diff.change.added")),
        Change::Deleted => Some(Message::new("diff.change.deleted")),
        Change::Renamed => {
            let path = compared.sides.old.path.as_str();
            Some(Message::new("diff.change.renamed").with("path", path))
        }
        Change::Modified | Change::Unchanged => None,
    };
    let note = note.map(|note| inner.given.message(&note));
    // A new file says so at the left, where nothing is; a deleted or a renamed one at the right.
    let (old_note, new_note) = match change {
        Change::Added => (note, None),
        _ => (None, note),
    };
    let old = side_header(core, inner, &compared.sides.old, false, old_note, look);
    let new = side_header(core, inner, &compared.sides.new, true, new_note, look);
    let half = |side: El| side.grow(1.).flex_basis(0.).min_w(0.);
    Some(
        row()
            .key("diff-headers")
            .w_full()
            .h(HEADER)
            .fill(look.color(ColorRole::TabBarBackground))
            .border_sides([0., 0., 1., 0.], look.border())
            .child(half(old))
            .child(el().w(1.).h_full().fill(look.border()))
            .child(half(new)),
    )
}

fn side_header(
    core: &Rc<Core>,
    inner: &Inner,
    side: &Side,
    is_new: bool,
    change: Option<String>,
    look: &Look,
) -> El {
    let given = &inner.given;
    let working = is_new && inner.key.is_working();
    let title = match working {
        true => given.text("diff.current-version"),
        false => given.message(&side.label),
    };
    // The file at the left.
    let name = (!is_new).then(|| side.path.clone());
    let mut label = title.clone();
    if !working {
        label = format!("{label}, {}", given.text("diff.read-only"));
    }
    for part in name.iter().chain(&change) {
        label = format!("{label}, {part}");
    }
    let mut header = row()
        .key(if is_new {
            "diff-header-new"
        } else {
            "diff-header-old"
        })
        .role("heading")
        .label(label)
        .h_full()
        .px(8.)
        .gap(6.)
        .center_y()
        .clip_x();
    if is_new && let Some(check) = core.file_check() {
        header = header.child(file_flag(core, given, check, look));
    }
    if !working {
        let lock = Icon::Action(ActionIcon::Locked);
        header = header.child(given.icon(&lock, look, Some(look.muted())).a11y_hidden());
    }
    header = header.child(small(title, look.text()));
    for part in name.into_iter().chain(change) {
        header = header.child(small(part, look.muted()).truncate().shrink());
    }
    header
}

/// The flag of the whole file in a tab of a commit: three states, as the flag of the file in the window Commit; locked
/// while an operation waits.
fn file_flag(core: &Rc<Core>, given: &Given, check: Check, look: &Look) -> El {
    let can_choose = core.can_choose();
    let label = match check {
        Check::Checked => given.text("commit.checked"),
        Check::Unchecked => given.text("commit.unchecked"),
        Check::Partial => given.text("commit.partial"),
    };
    let shown = row()
        .key("diff-file-flag")
        .label(label)
        .child(parts::flag(given, check, can_choose, look));
    let shown = parts::checkbox(shown, check);
    if !can_choose {
        return shown.disabled(true);
    }
    let core = core.clone();
    shown.on_press(TxHandler::any(move |tx: &mut Tx| {
        tx.focus(ROOT, false);
        core.toggle_file();
    }))
}

/// A line instead of the difference: it is being read, there is none, or it is not text.
fn message(inner: &Inner, message: Message, look: &Look) -> El {
    let words = inner.given.message(&message);
    col().w_full().child(
        text(words)
            .key("diff-message")
            .role("status")
            .color(look.muted())
            .wrap()
            .padding(16.),
    )
}

fn body(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let compared = match &inner.shown {
        Shown::Loading => return message(inner, Message::new("diff.loading"), look),
        Shown::Problem(problem) => {
            let words = match problem {
                Problem::NoRepository => Message::new("diff.problem.no-repository"),
                Problem::OutsideOfTheRepository => Message::new("diff.problem.outside"),
                Problem::UnknownRevision => Message::new("diff.problem.unknown-revision"),
                Problem::Unreadable(reason) => {
                    Message::new("diff.problem.unreadable").with("reason", reason.as_str())
                }
            };
            return message(inner, words, look);
        }
        Shown::Difference(compared) => compared,
    };
    if compared.difference.is_binary() {
        return message(inner, Message::new("diff.binary"), look);
    }
    if compared.difference.groups().is_empty() {
        return message(inner, Message::new("diff.identical"), look);
    }
    let chosen = core.chosen_groups();
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let digit = rune::text::advance("0", style);
    let lines = compared.old.longest.max(compared.new.longest);
    let difference = &compared.difference;
    let most = difference
        .line_count(true)
        .max(difference.line_count(false));
    let digits = most.max(10).ilog10() as usize + 1;
    let drawing = Rc::new(Drawing {
        core: core.clone(),
        rows: inner.rows.clone(),
        old: compared.old.clone(),
        new: compared.new.clone(),
        difference: difference.clone(),
        dress: inner.dress.clone(),
        given: inner.given.clone(),
        look: look.clone(),
        palette: match &inner.given.host {
            Some(host) => (host.code_colors().palette)(look),
            None => Vec::new(),
        },
        style,
        split: inner.split,
        current: inner.current,
        chosen,
        can_choose: core.can_choose(),
        // A tab of a commit reverts too, as the reference does it.
        can_revert: inner.key.is_working(),
        number_width: (digits as f32 * digit).ceil() + 2. * NUMBER_PAD,
        code_width: (lines.min(LONGEST_DRAWN) as f32 * digit).ceil() + 2. * CODE_PAD,
        version: inner.version,
    });
    let columns = match inner.split {
        true => vec![
            code_column(&drawing, Column::Old),
            numbers_column(&drawing),
            code_column(&drawing, Column::New),
        ],
        false => vec![
            numbers_column(&drawing),
            code_column(&drawing, Column::Both),
        ],
    };
    let (offset, wheel) = (core.clone(), core.clone());
    col()
        .key(BODY)
        .w_full()
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| {
            offset.offset.set(at.offset[1]);
            offset.viewport.set(at.viewport[1]);
        })
        .on_wheel_any(move |event: WheelEvent, tx: &mut Tx| {
            // The wheel up and down is the viewport's.
            if event.dx.abs() <= event.dy.abs() {
                return false;
            }
            wheel.move_across(-event.dx);
            tx.live_only();
            true
        })
        .child(row().w_full().items_start().children(columns))
}

/// What a column of the code shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Old,
    New,
    /// In one column: the line that goes or the line that comes.
    Both,
}

/// What the rows are drawn with: the same for all of them.
struct Drawing {
    core: Rc<Core>,
    rows: Rc<Rows>,
    old: Arc<Text>,
    new: Arc<Text>,
    difference: Arc<crate::diff::Difference>,
    dress: Rc<Dress>,
    given: Given,
    look: Look,
    /// The colors of the kinds of tokens.
    palette: Vec<Color>,
    style: TextStyle,
    split: bool,
    current: Option<usize>,
    /// Whether each group is in the commit, in a tab of a commit.
    chosen: Option<Vec<bool>>,
    can_choose: bool,
    can_revert: bool,
    number_width: f32,
    code_width: f32,
    version: u64,
}

/// The rows of a column, the ones in sight only. They are built again when something of the tab changed, or how it looks.
fn rows_of(
    drawing: &Rc<Drawing>,
    name: &'static str,
    build: impl Fn(&Rc<Drawing>, usize, Row) -> El + 'static,
) -> El {
    let look = &drawing.look;
    let version = (
        drawing.version,
        drawing.chosen.clone(),
        drawing.can_choose,
        (look.id.clone(), look.dark),
        [look.code_size.to_bits(), look.code_line.to_bits()],
    );
    let (count, line) = (drawing.rows.count(), look.code_line);
    let (drawing, keys) = (drawing.clone(), drawing.rows.clone());
    col()
        .key(format!("diff-{name}"))
        .growth(GrowthSpec::default())
        .virtual_rows_erased(
            count,
            line,
            move |_, index| {
                // A band and a line are not the same element.
                let kind = match keys.get(index) {
                    Some(Row::Fold { .. }) => "band",
                    _ => "line",
                };
                Cow::Owned(format!("{kind}-{index}"))
            },
            move |_, index| match drawing.rows.get(index) {
                Some(row) => build(&drawing, index, row).h(line).w_full(),
                None => el().h(line),
            },
        )
        .virtual_rows_version(version)
}

/// The code of a side, clipped to its column and moved to a side by the wheel, both sides together.
fn code_column(drawing: &Rc<Drawing>, side: Column) -> El {
    let core = drawing.core.clone();
    let name = match side {
        Column::Old => "code-old",
        Column::New => "code-new",
        Column::Both => "code",
    };
    let (copied, width) = (drawing.clone(), drawing.code_width);
    let lines = rows_of(drawing, name, move |drawing, index, row| {
        code_row(drawing, index, row, side)
    })
    .w(width)
    .min_w_frac(1.)
    .live_offset(&core.across)
    .selection_group(true)
    .selection_color(drawing.look.color(ColorRole::Selection))
    .virtual_document_copy(drawing.version, move |range| {
        let (start, end) = (range.start(), range.end());
        let start = (start.row_index(), start.byte_offset());
        Some(copied.text_between(side, start, (end.row_index(), end.byte_offset())))
    });
    col()
        .grow(1.)
        .flex_basis(0.)
        .min_w(0.)
        .clip_x()
        .on_layout_any(move |[_, _, column, _], _tx: &mut Tx| {
            core.across_most.set((width - column).max(0.));
            // A wider column has less to hide.
            core.move_across(0.);
        })
        .child(lines)
}

impl Drawing {
    fn text(&self, old: bool) -> &Text {
        if old { &self.old } else { &self.new }
    }

    /// The line a column shows at a row: whether it is of the old side, and its number.
    fn line(&self, row: Row, side: Column) -> Option<(bool, usize)> {
        let of = |old: bool| line_of(row, old, self.groups()).map(|(line, _)| (old, line));
        match side {
            Column::Old => of(true),
            Column::New => of(false),
            Column::Both => match row {
                Row::Changed { old: Some(_), .. } => of(true),
                _ => of(false),
            },
        }
    }

    fn groups(&self) -> &[Group] {
        self.difference.groups()
    }

    /// The text of a selection: from a byte of a row to a byte of another, the lines of the column only. The lines of a
    /// fold are in it, as they are between the ends.
    fn text_between(&self, side: Column, start: (usize, usize), end: (usize, usize)) -> String {
        let mut lines: Vec<&str> = Vec::new();
        for index in start.0..=end.0 {
            let Some(row) = self.rows.get(index) else {
                break;
            };
            if let Row::Fold { old, new, count } = row {
                let (old, first) = match side {
                    Column::Old => (true, old),
                    Column::New | Column::Both => (false, new),
                };
                let text = self.text(old);
                lines.extend((first..first + count).map(|line| text.line(line)));
                continue;
            }
            let Some((old, line)) = self.line(row, side) else {
                continue;
            };
            let line = self.text(old).line(line);
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 { end.1 } else { line.len() };
            lines.push(line.get(from..to.max(from)).unwrap_or(line));
        }
        lines.join("\n")
    }

    /// The background of a changed line, and of a changed word in it.
    fn changed(&self, old: bool) -> (Color, Color) {
        let color = self.look.color(match old {
            true => ColorRole::Error,
            false => ColorRole::Success,
        });
        (color.alpha(LINE_TINT), color.alpha(WORD_TINT))
    }

    /// Where the other side has a line and this one has none, and a fold.
    fn nothing(&self) -> Color {
        self.look.color(ColorRole::MutedBackground)
    }
}

/// A line of the code, or the band of a fold.
fn code_row(drawing: &Rc<Drawing>, index: usize, row_: Row, side: Column) -> El {
    if let Row::Fold { count, .. } = row_ {
        // The words of a fold are in the first column of the code; the bands of the others go on from it.
        let words = Message::new("diff.unchanged-lines").with("count", count.to_string());
        let words = (side != Column::New).then(|| drawing.given.message(&words));
        return fold(drawing, index, words);
    }
    let Some((old, line)) = drawing.line(row_, side) else {
        return el().fill(drawing.nothing());
    };
    let text_of = drawing.text(old);
    let bytes = text_of.range(line);
    let mut shown = text_of.line(line);
    if shown.len() > LONGEST_DRAWN {
        let end = (0..=LONGEST_DRAWN)
            .rev()
            .find(|at| shown.is_char_boundary(*at));
        shown = &shown[..end.unwrap_or(0)];
    }
    let place = line_of(row_, old, drawing.groups()).and_then(|(_, place)| place);
    let (background, word) = drawing.changed(old);
    let words = place.map_or(&[][..], |(group, at)| drawing.dress.words(old, group, at));
    let kinds = colors(&drawing.dress, old, bytes, &drawing.palette);
    let code = text(shown.to_owned())
        .font(drawing.style)
        .color(drawing.look.text())
        .nowrap()
        .selectable(true)
        .span_radius(3.)
        .spans(spans(shown.len(), &kinds, words, word))
        .pl(CODE_PAD);
    let line = row().child(code);
    match place {
        Some(_) => line.fill(background),
        None => line,
    }
}

/// The colors of the tokens of a line, by its bytes.
pub(super) fn colors(
    dress: &Dress,
    old: bool,
    line: Range<usize>,
    palette: &[Color],
) -> Vec<(Range<usize>, Color)> {
    let kinds = dress.kinds(old, line);
    kinds
        .filter_map(|(range, kind)| Some((range, *palette.get(kind as usize)?)))
        .collect()
}

/// The spans of a line: the colors of its tokens and the backgrounds of its changed words, in pieces that do not
/// overlap.
pub(super) fn spans(
    length: usize,
    kinds: &[(Range<usize>, Color)],
    words: &[Range<usize>],
    word: Color,
) -> Vec<Span> {
    let edges = kinds
        .iter()
        .map(|(range, _)| range)
        .chain(words)
        .flat_map(|range| [range.start, range.end]);
    let edges: BTreeSet<usize> = edges.filter(|edge| *edge <= length).collect();
    let edges: Vec<usize> = edges.into_iter().collect();
    let pieces = edges.windows(2).filter_map(|piece| {
        let (start, end) = (piece[0], piece[1]);
        let covers = |range: &Range<usize>| range.start <= start && end <= range.end;
        let color = kinds.iter().find(|(range, _)| covers(range));
        let is_changed = words.iter().any(covers);
        if color.is_none() && !is_changed {
            return None;
        }
        let mut span = Span::new(start, end);
        if let Some((_, color)) = color {
            span = span.color(*color);
        }
        if is_changed {
            span = span.bg(word, 0.);
        }
        Some(span)
    });
    pieces.collect()
}

/// The band of a fold: a press shows its lines.
fn fold(drawing: &Rc<Drawing>, index: usize, words: Option<String>) -> El {
    let look = &drawing.look;
    let mut band = row()
        .center_y()
        .fill(drawing.nothing())
        .hover(look.hover())
        .px(CODE_PAD);
    if let Some(words) = words {
        band = band
            .key(fold_key(index))
            .role("button")
            .label(words.clone())
            .child(small(words, look.muted()));
    } else {
        band = band.a11y_hidden();
    }
    let core = drawing.core.clone();
    let band = band.on_press(TxHandler::any(move |_tx: &mut Tx| core.open_fold(index)));
    // The key of the row itself is the list's.
    row().child(band.grow(1.).h_full())
}

/// The numbers of both sides; between them in two columns, after them in one, the lane of the flags and the arrows.
fn numbers_column(drawing: &Rc<Drawing>) -> El {
    let lane = match drawing.chosen {
        Some(_) => 2. * PLACE,
        None => PLACE,
    };
    let width = 2. * drawing.number_width + lane;
    rows_of(drawing, "numbers", move |drawing, index, row_| {
        if matches!(row_, Row::Fold { .. }) {
            return fold(drawing, index, None);
        }
        let number = |old: bool| {
            let line = line_of(row_, old, drawing.groups());
            // In one column a changed line has the number of its side only.
            let mut place = row()
                .w(drawing.number_width)
                .h_full()
                .px(NUMBER_PAD)
                .justify_end();
            if let Some((line, group)) = line {
                let words = text((line + 1).to_string())
                    .font(drawing.style)
                    .color(drawing.look.muted());
                place = place.child(words);
                if group.is_some() {
                    place = place.fill(drawing.changed(old).0);
                }
            }
            place.a11y_hidden()
        };
        let group = match row_ {
            Row::Changed { group, .. } if drawing.rows.of_group(group) == Some(index) => {
                Some(group)
            }
            _ => None,
        };
        let mut middle = row().w(lane).h_full();
        if let Some(group) = group {
            middle = middle.children(marks(drawing, group));
        }
        let numbers = row();
        match drawing.split {
            true => numbers
                .child(number(true))
                .child(middle)
                .child(number(false)),
            false => numbers
                .child(number(true))
                .child(number(false))
                .child(middle),
        }
    })
    .w(width)
}

/// What the lane has at the first line of a group (UI-28): the flag of the commit, in a tab of a commit, and the arrow
/// that takes the group back — or where the current one is.
fn marks(drawing: &Rc<Drawing>, group: usize) -> Vec<El> {
    let (look, given) = (&drawing.look, &drawing.given);
    let mut marks = Vec::new();
    if let Some(chosen) = &drawing.chosen {
        let is_chosen = chosen.get(group).copied().unwrap_or(true);
        let check = match is_chosen {
            true => Check::Checked,
            false => Check::Unchecked,
        };
        let shown = row()
            .key(choose_key(group))
            .label(given.text("commit.include-change"))
            .size(PLACE, look.code_line)
            .center()
            .child(parts::flag(given, check, drawing.can_choose, look));
        let shown = parts::checkbox(shown, check);
        marks.push(match drawing.can_choose {
            true => {
                let core = drawing.core.clone();
                shown.on_press(TxHandler::any(move |tx: &mut Tx| {
                    tx.focus(ROOT, false);
                    core.choose_group(group, !is_chosen);
                }))
            }
            false => shown.disabled(true),
        });
    }
    let is_current = drawing.current == Some(group);
    let color = match is_current {
        true => look.accent(),
        false => look.muted(),
    };
    let mut arrow = row()
        .key(group_key(group))
        .size(PLACE, look.code_line)
        .center()
        .radius(3.);
    if is_current {
        arrow = arrow.fill(look.accent().alpha(0.15));
    }
    if drawing.can_revert {
        let title = given.text("diff.revert-marker");
        let (core, given_) = (drawing.core.clone(), given.clone());
        arrow = arrow
            .role("button")
            .help(given.tooltip(&title, REVERT_DIFFERENCE))
            .label(title)
            .hover(look.hover())
            .child(given.glyph(Glyph::Undo, look, Some(color)).a11y_hidden())
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                // The group is the current one, then the button runs the command, as Find Action does (UI-4).
                core.inner.borrow_mut().current = Some(group);
                core.inner.borrow_mut().version += 1;
                tx.focus(ROOT, false);
                given_.run(REVERT_DIFFERENCE);
            }));
        marks.push(arrow);
    } else if is_current {
        marks.push(arrow.child(small("▸", color)));
    }
    marks
}
