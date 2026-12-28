//! How the tab of a difference is drawn (UI-28, RS-2, docs/decisions/0154, 0163). The rows are columns beside each other
//! in one viewport: the code of the old side, the numbers of both sides with the lane between them, the code of the new
//! side; in one column the numbers and the code. Each column builds the rows in sight only (`El::virtual_rows_erased`),
//! and is a text of its own to select and to copy: a selection takes the lines of one side.

use std::{borrow::Cow, collections::BTreeSet, ops::Range, rc::Rc, sync::Arc};

use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Span, TextEdit, TextStyle, Tx, TxHandler,
    col, el, row, text,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Glyph, Look, UI_TEXT_SIZE};

use super::{
    Core, Inner, Shown, across,
    authors::{self, Authors},
    cells, line_of, lists, pictures,
    read::{Compared, Dress, LONGEST_DRAWN, Text},
    rows::{PART, Row, Rows, Shows},
    talk,
};
use crate::{
    commit::{Check, Resolved},
    diff::{
        Change, Group, Highlighting, Side,
        commands::{
            ANNOTATE, BY_LINES, COLLAPSE_UNCHANGED, EDIT, HAS_NEXT_FILE, HAS_PREVIOUS_FILE,
            IGNORE_DIFFERENCES, JUMP_TO_SOURCE, NEXT_DIFFERENCE, NEXT_FILE, OF_A_COMMIT,
            PREVIOUS_DIFFERENCE, PREVIOUS_FILE, REVERT_DIFFERENCE, SHOW_ALL, SHOW_OPTIONS,
            TOGGLE_DIFF_LAYOUT,
        },
        compare::{BLANK, OF_TWO, PASTE, SWAP_SIDES},
        three::THREE_SIDES,
    },
    views::parts::{
        self, Button, Given, Picture, SMALL_BOX, SMALL_PICTURE, Tool, WIDE_BUTTON, bar_height,
        button_color, separator, small,
    },
};

/// The key of the tab: it takes the focus.
pub const ROOT: &str = "git-diff";
/// The key of the viewport of the lines.
pub const BODY: &str = "git-diff-body";
/// What the viewport is called for the tests once the lines are dressed: the colors of the code are not in the tree of the
/// elements, and they come after the lines.
pub const DRESSED: &str = "git-diff-dressed";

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

/// The key of the arrow that shows a part of a fold, by its row: the lines after the ones above it, or before the ones
/// under it.
pub fn part_key(row: usize, below: bool) -> String {
    match below {
        true => format!("diff-fold-{row}-below"),
        false => format!("diff-fold-{row}-above"),
    }
}

/// The key of the sign of a line, by its row and its side.
pub fn sign_key(row: usize, old: bool) -> String {
    match old {
        true => format!("diff-sign-old-{row}"),
        false => format!("diff-sign-new-{row}"),
    }
}

/// The key of the signs of the spaces of a line, by its row and its side.
pub fn blanks_key(row: usize, old: bool) -> String {
    match old {
        true => format!("diff-blanks-old-{row}"),
        false => format!("diff-blanks-new-{row}"),
    }
}

/// How much of the muted color the signs of the spaces have.
const BLANKS_SHARE: f32 = 0.6;

/// How much of the muted background the band of a fold has, and the place of a line that one side does not have.
const FOLD_SHARE: f32 = 0.35;
const NOTHING_SHARE: f32 = 0.3;

/// The height of the bar and of the headers.
const BAR: f32 = 29.;
const HEADER: f32 = 24.;
/// The room at the edges of a side.
const EDGE: f32 = 8.;
/// The numbers have 0.7 of the size of the code for each digit, and room around them; after them is this much of it.
const DIGIT: f32 = 0.7;
const NUMBER_ROOM: f32 = 16.;
const AFTER_NUMBER: f32 = 8.;
/// The place of the sign of a changed line, before its code.
const SIGN: f32 = 16.;
/// The line between the two sides.
const BORDER: f32 = 1.;
/// The lane of the flag and the arrow, in heights of a line.
const LANE: f32 = 2.;
/// The height of the buttons of a fold, when the line has room for it.
const FOLD_BUTTON: f32 = 20.;
/// The column with the words of the folds lies over the code after it.
const OVER_THE_CODE: i16 = 1;
/// How far an arrow key moves the code to a side.
const STEP_ACROSS: f32 = 40.;

pub(super) fn view(core: &Rc<Core>, comment: &TextEdit, look: &Look) -> El {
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
    if inner.key.is_of_two() {
        root = root.key_context(OF_TWO);
    }
    if inner.key.is_blank() {
        root = root.key_context(BLANK);
    }
    if core.commit().is_some() {
        root = root.key_context(OF_A_COMMIT);
    }
    root = root.child(bar(core, &inner, look));
    if let Some(headers) = headers(core, &inner, look) {
        root = root.child(headers);
    }
    root.child(body(core, &inner, comment, look).grow(1.).min_h(0.))
}

/// Space chooses the current group; the arrows and the keys of the pages scroll. Where the lines have flags, the arrows go
/// from one to another, Space chooses the line and Shift+Space the group.
fn on_key(core: &Rc<Core>, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let (line, page) = (core.line.get(), core.viewport.get());
    match &event.key {
        Key::Text(text) if text == " " => {
            let is_line = !event.mods.shift && core.toggle_current_line();
            return is_line || core.toggle_current_group();
        }
        Key::Up | Key::Down if core.step_line(event.key == Key::Down) => {}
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
fn command(given: &Given, root: &'static str, command: &'static str) -> TxHandler {
    let given = given.clone();
    TxHandler::any(move |tx: &mut Tx| {
        tx.focus(root, false);
        given.run(command);
    })
}

/// A button of the bar of a tab, whose element with the focus is `root`; `on` says whether a switch is on.
pub(super) fn action(
    (given, look, root): (&Given, &Look, &'static str),
    id: &'static str,
    title: String,
    picture: Picture,
    enabled: bool,
    on: Option<bool>,
) -> El {
    let tool = Tool {
        key: id,
        command: id,
        title: &title,
        picture,
        enabled,
        on,
    };
    tool.in_bar(given, look, command(given, root, id))
}

/// The two layouts: the one that is shown is only marked, the other one switches to itself.
pub(super) fn layouts((given, look, root): (&Given, &Look, &'static str), split: bool) -> [El; 2] {
    let layout = |key, title: &str, of_split: bool| {
        let title = given.text(title);
        let enabled = split != of_split;
        let picture = layout_picture(of_split, button_color(look, enabled));
        let tooltip = given.tooltip(&title, TOGGLE_DIFF_LAYOUT);
        Button {
            key,
            title: &title,
            tooltip,
            picture,
            enabled,
            on: Some(!enabled),
        }
        .in_bar(WIDE_BUTTON, look, command(given, root, TOGGLE_DIFF_LAYOUT))
    };
    [
        layout("diff-split", "diff.layout.split", true),
        layout("diff-unified", "diff.layout.unified", false),
    ]
}

/// The bar of the reference (UI-28): the previous and the next difference, Jump to Source, the previous and the next file
/// of the list with their count, Collapse Unchanged Fragments; at the right what the bar has to say, how many differences
/// there are (and how many are in the commit) and the two layouts. What is at the right goes to a line of its own when the tab is
/// too narrow for both: no button is behind the edge.
fn bar(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let groups = inner.groups().len();
    let (previous_file, next_file) = (inner.neighbor(false), inner.neighbor(true));
    let place = (given, look, ROOT);
    let action = |id, title, picture, enabled, on| action(place, id, title, picture, enabled, on);
    let icon = |icon: ActionIcon| Picture::Icon(Icon::Action(icon));
    let mut bar = row()
        .key("diff-toolbar")
        .role("toolbar")
        .label(given.text("diff.toolbar"))
        .w_full()
        .min_h(bar_height(look, BAR))
        .flex_wrap()
        .px(8.)
        .gap(2.)
        .center_y()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border());
    // One version of a file is compared with nothing (G14): it has no differences to go to, to fold and to lay out.
    let is_one = inner.key.is_one();
    let steps = [
        (
            PREVIOUS_DIFFERENCE,
            "commands.previous-difference",
            ActionIcon::Previous,
            previous_file.is_some(),
        ),
        (
            NEXT_DIFFERENCE,
            "commands.next-difference",
            ActionIcon::Next,
            next_file.is_some(),
        ),
    ];
    for (id, title, picture, has_file) in steps.into_iter().filter(|_| !is_one) {
        let can_go = groups > 0 || has_file;
        bar = bar.child(action(id, given.text(title), icon(picture), can_go, None));
    }
    let can_jump = inner.source_line().is_some();
    bar = bar.child(action(
        JUMP_TO_SOURCE,
        given.text("commands.diff-jump-to-source"),
        Picture::Tinted(Icon::Action(ActionIcon::Draft)),
        can_jump,
        None,
    ));
    bar = bar.child(action(
        EDIT,
        given.text("commands.diff-edit"),
        Picture::Glyph(Glyph::Compare),
        core.can_edit(),
        None,
    ));
    if let Some(files) = inner.files_text() {
        bar = bar
            .child(separator(look))
            .child(action(
                SHOW_ALL,
                given.text("commands.diff-show-all-files"),
                icon(ActionIcon::ExpandAll),
                true,
                None,
            ))
            .child(action(
                PREVIOUS_FILE,
                given.text("commands.diff-previous-file"),
                Picture::Glyph(Glyph::Back),
                previous_file.is_some(),
                None,
            ))
            .child(small(files, look.muted()).key("diff-files").px(4.))
            .child(action(
                NEXT_FILE,
                given.text("commands.diff-next-file"),
                Picture::Glyph(Glyph::Forward),
                next_file.is_some(),
                None,
            ));
    }
    if !is_one {
        bar = bar
            .child(separator(look))
            .child(action(
                COLLAPSE_UNCHANGED,
                given.text("commands.diff-collapse-unchanged"),
                icon(ActionIcon::CollapseAll),
                true,
                Some(inner.collapsed),
            ))
            .child(action(
                ANNOTATE,
                given.text("commands.diff-annotate"),
                icon(ActionIcon::History),
                true,
                Some(inner.is_annotated),
            ))
            .child(lists::ignore_button(
                core,
                inner,
                look,
                command(given, ROOT, IGNORE_DIFFERENCES),
            ));
    }
    if inner.key.is_of_two() {
        bar = bar.child(action(
            SWAP_SIDES,
            given.text("commands.diff-swap-sides"),
            Picture::Glyph(Glyph::Compare),
            true,
            None,
        ));
    }
    if inner.key.is_blank() {
        bar = bar.child(action(
            PASTE,
            given.text("commands.diff-paste"),
            icon(ActionIcon::Add),
            inner.pastes_into_old().is_some(),
            None,
        ));
        bar = bar.child(action(
            THREE_SIDES,
            given.text("commands.diff-three-sides"),
            Picture::Glyph(Glyph::Directories),
            true,
            None,
        ));
    }
    if core.commit().is_some() {
        bar = bar.child(action(
            BY_LINES,
            given.text("commands.diff-by-lines"),
            icon(ActionIcon::ExpandAll),
            groups > 0,
            Some(inner.by_lines),
        ));
    }
    let mut right = row()
        .key("diff-toolbar-right")
        // Not `shrink`: a group that may shrink to nothing lies over the buttons instead of going to the next line.
        .grow(1.)
        .max_w_frac(1.)
        .gap(2.)
        .center_y()
        .justify_end();
    if let Some(hint) = inner.hint() {
        let color = look.color(ColorRole::Info);
        right = right.child(small(hint, color).key("diff-hint").role("status").px(8.));
    }
    if let Some(note) = &inner.note {
        let color = look.color(ColorRole::Error);
        let note = small(note.clone(), color).key("diff-note").role("alert");
        right = right.child(note.px(8.).truncate().shrink());
    }
    if let Some(differences) = core.differences_text() {
        right = right.child(
            small(differences, look.muted())
                .key("diff-differences")
                .px(8.),
        );
    }
    if !is_one {
        right = right
            .children(layouts(place, inner.split))
            .child(lists::options_button(
                core,
                inner,
                look,
                command(given, ROOT, SHOW_OPTIONS),
            ));
    }
    bar.child(right)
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
        // Two files have names of their own, which the sides show.
        Change::Renamed if inner.key.is_of_two() => None,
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
    let headers = row()
        .key("diff-headers")
        .w_full()
        .h(HEADER)
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border());
    if inner.key.is_one() {
        return Some(headers.child(half(new)));
    }
    Some(
        headers
            .child(match inner.is_split() {
                true => half(old).border_sides([0., BORDER, 0., 0.], look.border()),
                false => half(old),
            })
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
    let is_of_two = inner.key.is_of_two();
    let working = is_new && inner.key.is_working() && !is_of_two;
    let title = match working {
        true => given.text("diff.current-version"),
        false => given.message(&side.label),
    };
    // The file at the left; of two files, each one its own. A text is in none.
    let is_text = match is_new {
        true => inner.key.new.is_given(),
        false => inner.key.old.is_given(),
    };
    let has_name = !is_new || is_of_two || inner.key.is_one();
    let name = (has_name && !is_text).then(|| side.path.clone());
    let is_blank = inner.key.is_blank();
    let read_only = !(is_new && inner.key.is_working()) && !is_blank;
    // Where the next pasted text goes.
    let change = match inner.pastes_into_old() == Some(!is_new) {
        true => Some(given.text("diff.paste-here")),
        false => change,
    };
    let mut label = title.clone();
    if read_only {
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
    if let Some(about) = &side.about {
        header = header.help(given.message(about));
    }
    if is_new && let Some(check) = core.file_check() {
        header = header.child(file_flag(core, given, check, look));
    }
    if read_only {
        let lock = Icon::Action(ActionIcon::Locked);
        header = header.child(given.icon(&lock, look, Some(look.muted())).a11y_hidden());
    }
    header = header.child(small(title, look.text()));
    for part in name.into_iter().chain(change) {
        header = header.child(small(part, look.muted()).truncate().shrink());
    }
    if is_blank {
        let core = core.clone();
        header = header.on_press(TxHandler::any(move |tx: &mut Tx| {
            tx.focus(ROOT, false);
            let mut inner = core.inner.borrow_mut();
            inner.paste_into_old = Some(!is_new);
            inner.version += 1;
        }));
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
        .child(parts::flag(given, check, can_choose, SMALL_BOX, look));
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

fn body(core: &Rc<Core>, inner: &Inner, comment: &TextEdit, look: &Look) -> El {
    let compared = match &inner.shown {
        Shown::Loading => return message(inner, Message::new("diff.loading"), look),
        Shown::Problem(problem) => {
            return message(inner, problem.message(), look);
        }
        Shown::Difference(compared) => compared,
    };
    let is_one = inner.key.is_one();
    if !is_one && pictures::are_pictures(compared) {
        return pictures::view(core, inner, look);
    }
    if compared.difference.is_binary() {
        let words = match is_one {
            true => "diff.binary-file",
            false => "diff.binary",
        };
        return message(inner, Message::new(words), look);
    }
    if is_one && compared.sides.new.is_absent() {
        return message(inner, Message::new("diff.no-such-file"), look);
    }
    if compared.difference.groups().is_empty() && !is_one {
        let is_blank = inner.key.is_blank() && compared.difference.line_count(true) == 0;
        let words = match compared.difference.exact().is_empty() {
            // Git has changes, and all of them are ignored.
            false => "diff.only-ignored",
            true if is_blank => "diff.nothing-pasted",
            true => "diff.identical",
        };
        return message(inner, Message::new(words), look);
    }
    let drawing = drawing_of(core, inner, compared, look, 1);
    let authors = |old: bool| inner.is_annotated.then(|| authors_column(&drawing, old));
    let columns = match inner.is_split() {
        true => vec![
            authors(true),
            Some(signs_column(&drawing)),
            Some(code_column(&drawing, Column::Old)),
            Some(numbers_column(&drawing)),
            Some(code_column(&drawing, Column::New)),
            authors(false),
        ],
        false => vec![
            authors(false),
            Some(numbers_column(&drawing)),
            Some(code_column(&drawing, Column::Both)),
        ],
    };
    let columns: Vec<El> = columns.into_iter().flatten().collect();
    let offset = core.clone();
    let viewport = col()
        .key(BODY)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| {
            offset.offset.set(at.offset[1]);
            offset.viewport.set(at.viewport[1]);
        })
        .on_wheel_any(across::wheel(core))
        .child(
            // The conversations are over the columns, at the rows that have room for them.
            col()
                .w_full()
                .child(row().w_full().items_start().children(columns))
                .children(talk::blocks(core, inner, comment, look)),
        );
    let viewport = match inner.dress.is_made() {
        true => viewport.test_id(DRESSED),
        false => viewport,
    };
    let widths = match inner.is_split() {
        true => [EDGE + SIGN, drawing.numbers_width(), drawing.wider()],
        false => [drawing.numbers_width(), 0., 0.],
    };
    col()
        .w_full()
        .child(inner.given.scroll_bar(viewport, false, look))
        .child(across::bars(core, inner.is_split(), widths, look))
}

/// What the rows of a difference are drawn with, their numbers with room for `digits` at least.
pub(super) fn drawing_of(
    core: &Rc<Core>,
    inner: &Inner,
    compared: &Compared,
    look: &Look,
    digits: usize,
) -> Rc<Drawing> {
    let states = core.group_states();
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let digit = rune::text::advance("0", style);
    let lines = compared.old.longest.max(compared.new.longest);
    let difference = &compared.difference;
    let most = difference
        .line_count(true)
        .max(difference.line_count(false));
    let digits = (most.max(1).ilog10() as usize + 1).max(digits);
    Rc::new(Drawing {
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
        split: inner.is_split(),
        is_one: inner.key.is_one(),
        current: inner.current,
        line_of_the_keys: inner.line,
        by_lines: inner.by_lines,
        states,
        can_choose: core.can_choose(),
        // A tab of a commit reverts too, as the reference does it.
        can_revert: inner.key.is_working(),
        number_width: match inner.options.numbers {
            true => look.code_size * DIGIT * digits as f32 + NUMBER_ROOM,
            false => 0.,
        },
        // Lines that go on below themselves are as wide as their side.
        code_width: match inner.options.wraps {
            true => 0.,
            false => (lines.min(LONGEST_DRAWN) as f32 * digit).ceil() + EDGE,
        },
        digit,
        columns: Some(inner.columns).filter(|columns| inner.options.wraps && *columns > 0),
        has_ground: inner.options.highlighting != Highlighting::Nothing,
        has_numbers: inner.options.numbers,
        has_blanks: inner.options.whitespace,
        version: inner.version,
        authors: inner.authors.clone(),
        has_talk: core.talks.are_there(),
    })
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
pub(super) struct Drawing {
    pub(super) core: Rc<Core>,
    pub(super) rows: Rc<Rows>,
    old: Arc<Text>,
    new: Arc<Text>,
    pub(super) difference: Arc<crate::diff::Difference>,
    dress: Rc<Dress>,
    pub(super) given: Given,
    pub(super) look: Look,
    /// The colors of the kinds of tokens.
    palette: Vec<Color>,
    style: TextStyle,
    split: bool,
    /// The tab shows one version of a file.
    is_one: bool,
    pub(super) current: Option<usize>,
    /// The line of the current group the keys are at, and whether the lines have flags (`super::lines`).
    pub(super) line_of_the_keys: Option<usize>,
    pub(super) by_lines: bool,
    /// What each group is in the commit, in a tab of a commit.
    pub(super) states: Option<Vec<Resolved>>,
    pub(super) can_choose: bool,
    can_revert: bool,
    number_width: f32,
    code_width: f32,
    /// How wide a letter of the code is.
    digit: f32,
    /// How many letters a row has, when a line goes on below itself.
    columns: Option<usize>,
    /// The changed lines are painted.
    has_ground: bool,
    has_numbers: bool,
    /// The spaces have signs.
    has_blanks: bool,
    version: u64,
    /// Who last changed the lines.
    authors: Rc<Authors>,
    /// The person may say something at a line.
    has_talk: bool,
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
        drawing.states.clone(),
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
                    Some(Row::Talk { .. }) => "talk",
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
    let digit = drawing.digit;
    // The sides are as wide as each other: the lane is on the new one, its sign and its edge too. So much more of the
    // code has room on the old one.
    let wider = match side {
        Column::Old => drawing.wider(),
        Column::New | Column::Both => 0.,
    };
    let lines = rows_of(drawing, name, move |drawing, index, row| {
        code_row(drawing, index, row, side)
    })
    .w(width)
    .min_w_frac(1.)
    .live_offset(&core.together.across)
    .selection_group(true)
    .selection_color(drawing.look.color(ColorRole::Selection))
    .virtual_document_copy(drawing.version, move |range| {
        let (start, end) = (range.start(), range.end());
        let start = (start.row_index(), start.byte_offset());
        Some(copied.text_between(side, start, (end.row_index(), end.byte_offset())))
    });
    col()
        .grow(1.)
        .flex_basis(wider)
        .min_w(0.)
        .clip_x()
        .on_layout_any(move |[_, _, column, _], _tx: &mut Tx| {
            // Both sides go to a side together, as far as the narrower one needs.
            if side != Column::Old {
                core.across_most.set((width - column).max(0.));
                core.has_room_for(((column - EDGE) / digit).max(0.) as usize);
            }
            // A wider column has less to hide.
            core.move_across(0.);
        })
        .child(lines)
}

impl Drawing {
    /// How wide the code of the longest line is.
    pub(super) fn width_of_the_code(&self) -> f32 {
        self.code_width
    }

    /// How much more room the code of the old side has.
    fn wider(&self) -> f32 {
        (LANE * self.look.code_line + self.lines_lane() - EDGE - BORDER).max(0.)
    }

    /// The column with the numbers, the lane and the signs.
    fn numbers_width(&self) -> f32 {
        let lane = LANE * self.look.code_line + self.lines_lane();
        match self.split {
            true => 2. * (self.number_width + EDGE) + BORDER + lane + SIGN,
            false if self.is_one => EDGE + self.number_width + lane + SIGN,
            false => EDGE + 2. * self.number_width + lane + SIGN,
        }
    }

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

    pub(super) fn groups(&self) -> &[Group] {
        self.difference.groups()
    }

    /// The text of a selection: from a byte of a row to a byte of another, the lines of the column only. The lines of a
    /// fold are in it, as they are between the ends.
    fn text_between(&self, side: Column, start: (usize, usize), end: (usize, usize)) -> String {
        let mut lines: Vec<String> = Vec::new();
        for index in start.0..=end.0 {
            let Some(row) = self.rows.get(index) else {
                break;
            };
            if let Row::Fold {
                old,
                new,
                lines: counts,
                ..
            } = row
            {
                let (old, first, count) = match side {
                    Column::Old => (true, old, counts.0),
                    Column::New | Column::Both => (false, new, counts.1),
                };
                let text = self.text(old);
                lines.extend((first..first + count).map(|line| text.line(line).to_owned()));
                continue;
            }
            let Some((old, line)) = self.line(row, side) else {
                continue;
            };
            let whole = self.text(old).line(line);
            let line = match self.columns {
                Some(_) => &whole[self.part(index, old, line)],
                None => whole,
            };
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 { end.1 } else { line.len() };
            let part = line.get(from..to.max(from)).unwrap_or(line);
            match lines.last_mut() {
                // A line that goes on below itself is one line.
                Some(last) if self.goes_on(index) => last.push_str(part),
                _ => lines.push(part.to_owned()),
            }
        }
        lines.join("\n")
    }

    /// The bytes of a line that a row has: all of what is drawn, or a part when the line goes on below itself.
    fn part(&self, row: usize, old: bool, line: usize) -> Range<usize> {
        let drawn = self.text(old).drawn(line);
        let Some(columns) = self.columns else {
            return 0..drawn.len();
        };
        let part = cells::parts(drawn, columns)
            .into_iter()
            .nth(self.rows.part(row));
        // The other side is the longer one.
        part.unwrap_or(drawn.len()..drawn.len())
    }

    /// Whether a row goes on with the line above it.
    pub(super) fn goes_on(&self, row: usize) -> bool {
        self.rows.part(row) > 0
    }

    /// The background of a changed line, and of a changed word in it.
    fn changed(&self, old: bool) -> (Color, Color) {
        let color = self.look.color(match old {
            true => ColorRole::Error,
            false => ColorRole::Success,
        });
        (color.alpha(LINE_TINT), color.alpha(WORD_TINT))
    }

    /// Where the other side has a line and this one has none.
    fn nothing(&self) -> Color {
        let muted = self.look.color(ColorRole::MutedBackground);
        muted.alpha(NOTHING_SHARE)
    }

    /// The ground of a side at a row: of a changed line, of a line that only the other side has.
    fn ground(&self, row: Row, old: bool) -> Option<Color> {
        match row {
            Row::Changed { .. } if !self.has_ground => None,
            Row::Changed { old: line, .. } if old => Some(match line {
                Some(_) => self.changed(true).0,
                None => self.nothing(),
            }),
            Row::Changed { new: line, .. } => Some(match line {
                Some(_) => self.changed(false).0,
                None => self.nothing(),
            }),
            // A line that only the other side has.
            Row::Quiet { old: line, .. } if old => line.is_none().then(|| self.nothing()),
            Row::Quiet { new: line, .. } => line.is_none().then(|| self.nothing()),
            Row::Same { .. } | Row::Fold { .. } | Row::Talk { .. } => None,
        }
    }

    /// The sign of a changed line: `−` of one that goes, `+` of one that comes.
    fn sign(&self, index: usize, row: Row, old: bool) -> El {
        let place = row_of_a_sign();
        let is_changed = match row {
            Row::Changed { old: line, .. } if old => line.is_some(),
            Row::Changed { new: line, .. } => line.is_some(),
            Row::Same { .. } | Row::Quiet { .. } | Row::Fold { .. } | Row::Talk { .. } => false,
        };
        if !is_changed || self.goes_on(index) {
            return place;
        }
        let (sign, role) = match old {
            true => ("\u{2212}", ColorRole::Error),
            false => ("+", ColorRole::Success),
        };
        let words = text(sign).font(self.style).color(self.look.color(role));
        place.child(words.key(sign_key(index, old)).a11y_hidden())
    }
}

fn row_of_a_sign() -> El {
    row().w(SIGN).h_full().shrink_by(0.)
}

/// The signs of the old side, at its edge: they stay when the code moves to a side.
fn signs_column(drawing: &Rc<Drawing>) -> El {
    rows_of(drawing, "signs", signs_cell)
        .w(EDGE + SIGN)
        .paint_order(OVER_THE_CODE)
}

fn signs_cell(drawing: &Rc<Drawing>, index: usize, row_: Row) -> El {
    if let Row::Fold { count, .. } = row_ {
        return fold(drawing, index, Some(count));
    }
    let place = row().pl(EDGE).child(drawing.sign(index, row_, true));
    match drawing.ground(row_, true) {
        Some(ground) => place.fill(ground),
        None => place,
    }
}

/// Who last changed the lines of a side; in one column, of the side a line is of.
fn authors_column(drawing: &Rc<Drawing>, old: bool) -> El {
    let name = if old { "authors-old" } else { "authors-new" };
    rows_of(drawing, name, move |drawing, index, row_| {
        authors_cell(drawing, index, row_, old)
    })
    .w(authors::width(drawing.style))
    .shrink_by(0.)
}

fn authors_cell(drawing: &Rc<Drawing>, index: usize, row_: Row, old: bool) -> El {
    if matches!(row_, Row::Fold { .. }) {
        return fold(drawing, index, None);
    }
    if matches!(row_, Row::Talk { .. }) {
        return row();
    }
    let side = |row: Row| match row {
        Row::Changed { old: Some(_), .. } if !drawing.split => true,
        _ => old,
    };
    let old = side(row_);
    // The rows of the same side only: in one column the lines that go are above the ones that come.
    let above = index
        .checked_sub(1)
        .and_then(|above| drawing.rows.get(above));
    let above = above.filter(|above| side(*above) == old);
    let column = authors::Column {
        authors: &drawing.authors,
        given: &drawing.given,
        look: &drawing.look,
        style: drawing.style,
    };
    let cell = authors::cell(&drawing.core, &column, (index, row_), above, old);
    // The key of the row itself is the list's.
    row().child(match drawing.ground(row_, old) {
        Some(ground) => cell.fill(ground),
        None => cell,
    })
}

/// A line of the code, or the band of a fold.
fn code_row(drawing: &Rc<Drawing>, index: usize, row_: Row, side: Column) -> El {
    if matches!(row_, Row::Fold { .. }) {
        return fold(drawing, index, None);
    }
    if matches!(row_, Row::Talk { .. }) {
        return row();
    }
    let Some((old, line)) = drawing.line(row_, side) else {
        return el().fill(drawing.nothing());
    };
    let text_of = drawing.text(old);
    let part = drawing.part(index, old, line);
    let shown = &text_of.line(line)[part.clone()];
    let start = text_of.range(line).start;
    let bytes = start + part.start..start + part.end;
    let place = line_of(row_, old, drawing.groups()).and_then(|(_, place)| place);
    let (background, word) = drawing.changed(old);
    let words = place.map_or(&[][..], |(group, at)| drawing.dress.words(old, group, at));
    let words = words
        .iter()
        .filter(|word| word.start < part.end && word.end > part.start);
    let words: Vec<Range<usize>> = words
        .map(|word| word.start.max(part.start) - part.start..word.end.min(part.end) - part.start)
        .collect();
    let kinds = colors(&drawing.dress, old, bytes, &drawing.palette);
    let code = text(shown.to_owned())
        .font(drawing.style)
        .color(drawing.look.text())
        .nowrap()
        .selectable(true)
        .span_radius(3.)
        .spans(spans(shown.len(), &kinds, &words, word));
    let blanks = drawing.has_blanks.then(|| cells::blanks(shown)).flatten();
    let blanks = blanks.map(|blanks| {
        text(blanks)
            .key(blanks_key(index, old))
            .font(drawing.style)
            .color(drawing.look.muted().alpha(BLANKS_SHARE))
            .nowrap()
            .pin(Some(0.), Some(0.), None, None)
            .a11y_hidden()
    });
    let line = row().child(code).children(blanks);
    match place {
        Some(_) if drawing.has_ground => line.fill(background),
        _ => line,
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
pub(in crate::views) fn spans(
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

/// The band of a fold: a press shows its lines. The band is in every column; the first one, which has the count of the
/// lines, has the words too, from the edge of the tab over the columns after it, and they stay when the code moves to a
/// side. A fold of many lines shows a part of them too, by the arrows before its words.
fn fold(drawing: &Rc<Drawing>, index: usize, count: Option<usize>) -> El {
    let look = &drawing.look;
    let muted = look.color(ColorRole::MutedBackground);
    let opens = |shows: Shows| {
        let core = drawing.core.clone();
        TxHandler::any(move |_tx: &mut Tx| core.open_fold(index, shows))
    };
    let mut band = row().center_y().gap(4.).fill(muted.alpha(FOLD_SHARE));
    if let Some(count) = count {
        let words = Message::new("diff.unchanged-lines").with("count", count.to_string());
        let words = drawing.given.message(&words);
        band = band.pl(EDGE);
        let button = |key: String, label: String| {
            row()
                .key(key)
                .role("button")
                .label(label)
                .h(look.code_line.min(FOLD_BUTTON))
                .px(4.)
                .gap(4.)
                .center_y()
                .shrink_by(0.)
                .radius(4.)
                .hover(look.button_hover())
        };
        let picture = |icon: ActionIcon| match &drawing.given.host {
            Some(host) => {
                let icon = Icon::Action(icon);
                host.icon(&icon, SMALL_PICTURE, look.dark, Some(look.muted()))
            }
            None => el().size(SMALL_PICTURE, SMALL_PICTURE),
        };
        let (below, above) = drawing.rows.parts_of(index);
        let arrows = [
            (
                below,
                true,
                ActionIcon::Next,
                "diff.show-below",
                Shows::Below,
            ),
            (
                above,
                false,
                ActionIcon::Previous,
                "diff.show-above",
                Shows::Above,
            ),
        ];
        for (_, is_below, icon, label, shows) in arrows.into_iter().filter(|arrow| arrow.0) {
            let label = Message::new(label).with("count", PART.to_string());
            let label = drawing.given.message(&label);
            let arrow = button(part_key(index, is_below), label.clone())
                .help(label)
                .child(picture(icon).a11y_hidden())
                .on_press(opens(shows));
            band = band.child(arrow);
        }
        let whole = match (below || above, &drawing.given.host) {
            (true, _) => picture(ActionIcon::ExpandAll),
            (false, Some(host)) => host.glyph(
                Glyph::Expanded,
                SMALL_PICTURE,
                look.dark,
                Some(look.muted()),
            ),
            (false, None) => el().size(SMALL_PICTURE, SMALL_PICTURE),
        };
        let all = button(fold_key(index), words.clone())
            .child(whole.a11y_hidden())
            .child(small(words, look.muted()).nowrap())
            .on_press(opens(Shows::All));
        band = band.child(all);
    } else {
        band = band.a11y_hidden();
    }
    let band = band.on_press(opens(Shows::All));
    // The key of the row itself is the list's. The words go over the edge of the band, the band stays in its column: its
    // ground is thin, and twice over one place it would be seen.
    row().child(band.grow(1.).flex_basis(0.).min_w(0.).h_full())
}

/// The numbers of both sides. Side by side: the old one at the end of its side, the line between the sides, the lane of
/// the flags and the arrows, the new one and its sign. In one column: both numbers, the lane, the sign.
fn numbers_column(drawing: &Rc<Drawing>) -> El {
    let order = match drawing.split {
        true => 0,
        false => OVER_THE_CODE,
    };
    rows_of(drawing, "numbers", numbers_cell)
        .w(drawing.numbers_width())
        .paint_order(order)
}

fn numbers_cell(drawing: &Rc<Drawing>, index: usize, row_: Row) -> El {
    if let Row::Fold { count, .. } = row_ {
        return fold(drawing, index, (!drawing.split).then_some(count));
    }
    if matches!(row_, Row::Talk { .. }) {
        return row();
    }
    let number = |old: bool| {
        // In one column a changed line has the number of its side only.
        let mut place = row()
            .w(drawing.number_width)
            .h_full()
            .pr(AFTER_NUMBER)
            .justify_end();
        let is_numbered = drawing.has_numbers && !drawing.goes_on(index);
        let Some((line, _)) = line_of(row_, old, drawing.groups()).filter(|_| is_numbered) else {
            return place.a11y_hidden();
        };
        let words = text((line + 1).to_string())
            .font(drawing.style)
            .color(drawing.look.muted());
        place = place.child(words.a11y_hidden());
        if !drawing.has_talk {
            return place.a11y_hidden();
        }
        // An unchanged line is one line, whichever of its numbers is pressed.
        let at = match row_ {
            Row::Same { new, .. } => (false, new),
            _ => (old, line),
        };
        let key = (old, line);
        talk::on_a_number(
            &drawing.core,
            place,
            (key, at),
            &drawing.given,
            &drawing.look,
        )
    };
    let group = match row_ {
        Row::Changed { group, .. } if drawing.rows.of_group(group) == Some(index) => Some(group),
        _ => None,
    };
    let mut middle = row().w(LANE * drawing.look.code_line).h_full();
    if let Some(group) = group {
        middle = middle.children(marks(drawing, group));
    }
    let on = |side: El, old: bool| match drawing.ground(row_, old) {
        Some(ground) => side.fill(ground),
        None => side,
    };
    match drawing.split {
        true => row()
            .child(on(row().h_full().child(number(true)).pr(EDGE), true))
            .child(el().w(BORDER).h_full().fill(drawing.look.border()))
            .child(on(
                row()
                    .h_full()
                    .pl(EDGE)
                    .child(middle)
                    .child(drawing.line_flag(index, row_))
                    .child(number(false))
                    .child(drawing.sign(index, row_, false)),
                false,
            )),
        false => {
            let is_old = matches!(row_, Row::Changed { old: Some(_), .. });
            // One version of a file has one number of a line.
            let old = (!drawing.is_one).then(|| number(true));
            let line = row().pl(EDGE).children(old).child(number(false));
            let line = line.child(middle).child(drawing.line_flag(index, row_));
            let line = line.child(drawing.sign(index, row_, is_old));
            on(line, is_old)
        }
    }
}

/// A row of a difference with all its columns, for a list where the rows of several stand one after another (G49): what
/// [`body`] puts into columns is here cell by cell.
pub(super) fn whole_row(drawing: &Rc<Drawing>, index: usize) -> El {
    let Some(row_) = drawing.rows.get(index) else {
        return row();
    };
    let line = drawing.look.code_line;
    let cell = |shown: El, width: f32| shown.w(width).h(line).shrink_by(0.);
    let code = |side: Column| {
        let wider = match side {
            Column::Old => drawing.wider(),
            Column::New | Column::Both => 0.,
        };
        let shown = code_row(drawing, index, row_, side)
            .w(drawing.code_width)
            .min_w_frac(1.)
            .h(line)
            .live_offset(&drawing.core.together.across);
        row()
            .grow(1.)
            .flex_basis(wider)
            .min_w(0.)
            .h(line)
            .clip_x()
            .child(shown)
    };
    let numbers = cell(numbers_cell(drawing, index, row_), drawing.numbers_width());
    match drawing.split {
        true => row()
            .child(cell(signs_cell(drawing, index, row_), EDGE + SIGN).paint_order(OVER_THE_CODE))
            .child(code(Column::Old))
            .child(numbers)
            .child(code(Column::New)),
        false => row()
            .child(numbers.paint_order(OVER_THE_CODE))
            .child(code(Column::Both)),
    }
}

/// What the lane has at the first line of a group (UI-28): the flag of the commit, in a tab of a commit, and the arrow
/// that takes the group back — or where the current one is.
fn marks(drawing: &Rc<Drawing>, group: usize) -> Vec<El> {
    let (look, given) = (&drawing.look, &drawing.given);
    let mut marks = Vec::new();
    if let Some(states) = &drawing.states {
        let check = match states.get(group) {
            Some(Resolved::Out | Resolved::Undecided) => Check::Unchecked,
            Some(Resolved::Part(_)) => Check::Partial,
            Some(Resolved::In) | None => Check::Checked,
        };
        let shown = row()
            .key(choose_key(group))
            .label(given.text("commit.include-change"))
            .grow(1.)
            .flex_basis(0.)
            .h_full()
            .center()
            .child(parts::flag(
                given,
                check,
                drawing.can_choose,
                SMALL_BOX,
                look,
            ));
        let shown = parts::checkbox(shown, check);
        marks.push(match drawing.can_choose {
            true => {
                let core = drawing.core.clone();
                shown.on_press(TxHandler::any(move |tx: &mut Tx| {
                    tx.focus(core.together.root, false);
                    core.choose_group(group, check != Check::Checked);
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
        .grow(1.)
        .flex_basis(0.)
        .h_full()
        .center()
        .radius(4.);
    if is_current {
        arrow = arrow.fill(look.accent().alpha(0.15));
    }
    if drawing.can_revert {
        let title = given.text("diff.revert-marker");
        let picture = match &given.host {
            Some(host) => host.glyph(Glyph::Revert, SMALL_PICTURE, look.dark, Some(color)),
            None => el().size(SMALL_PICTURE, SMALL_PICTURE),
        };
        let (core, given_) = (drawing.core.clone(), given.clone());
        arrow = arrow
            .role("button")
            .help(given.tooltip(&title, REVERT_DIFFERENCE))
            .label(title)
            .hover(look.hover())
            .child(picture.a11y_hidden())
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                // The group is the current one, then the button runs the command, as Find Action does (UI-4).
                core.press(group);
                tx.focus(core.together.root, false);
                given_.run(REVERT_DIFFERENCE);
            }));
        marks.push(arrow);
    } else if is_current {
        marks.push(arrow.child(small("▸", color)));
    }
    marks
}
