//! How the merge of a file is drawn: its bar, the three columns in one list of rows, the buttons of the chunks between
//! them, the field for the result of a chunk, and the buttons that end the merge.

use std::{borrow::Cow, ops::Range, rc::Rc};

use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, KeyHandler, ScrollSpec, Span, TextEdit, TextStyle, Tx,
    TxHandler, WheelEvent, col, el, row, text, text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{
    Glyph, Look, UI_TEXT_SIZE,
    controls::{self, Face},
};

use super::{
    Core, Inner, Kinds, Of, Shown, details,
    rows::{Changed, Row, Rows},
};
use crate::{
    diff::Problem,
    merge::{
        Side,
        chunks::{Chunk, Kind},
        commands::{
            APPLY, CANCEL, COMPARE, EDIT, IN_THE_CHUNKS, NEXT, PREVIOUS, RESOLVE_SIMPLE,
            TAKE_CHANGES, TAKE_THEIRS, TAKE_YOURS, WHOLE_THEIRS, WHOLE_YOURS,
        },
        model::{Merge, Text, Waiting},
    },
    views::{
        diff::{
            self,
            words::{Precision, changed},
        },
        parts::{Given, Picture, SMALL_PICTURE, Tool, bar_height, separator, small},
    },
};

/// The key of the tab: it takes the focus.
pub const ROOT: &str = "git-merge";
/// The key of the viewport of the rows.
pub const BODY: &str = "git-merge-body";
/// The key of the field for the result of a chunk.
pub const FIELD: &str = "git-merge-field";
const KEEP: &str = "git-merge-keep";
const FORGET: &str = "git-merge-forget";

/// The key of the button that takes a side of a chunk, and of the one that leaves it out.
pub fn take_key(chunk: usize, side: Side) -> String {
    match side {
        Side::Yours => format!("merge-take-yours-{chunk}"),
        Side::Theirs => format!("merge-take-theirs-{chunk}"),
    }
}

pub fn leave_key(chunk: usize, side: Side) -> String {
    match side {
        Side::Yours => format!("merge-leave-yours-{chunk}"),
        Side::Theirs => format!("merge-leave-theirs-{chunk}"),
    }
}

/// The key of a row.
pub fn row_key(row: usize) -> String {
    format!("merge-row-{row}")
}

const BAR: f32 = 32.;
const HEADER: f32 = 24.;
const LANE: f32 = 44.;
const EDGE: f32 = 8.;
/// The field for a result, and the bar under the columns.
const WRITTEN: f32 = 180.;
const FOOTER: f32 = 44.;
/// How much of its color the ground of a chunk has: one that waits, and one that is done.
const WAITS: f32 = 0.16;
const DONE: f32 = 0.06;
const NOTHING: f32 = 0.3;
const WORD: f32 = 0.3;
/// The most bytes of a line that are drawn.
const LONGEST: usize = 10_000;
/// How far an arrow key moves the texts to a side.
const STEP_ACROSS: f32 = 40.;

pub(super) fn view(core: &Rc<Core>, field: &TextEdit, look: &Look) -> El {
    core.line.set(look.code_line);
    let inner = core.inner.borrow();
    let given = &inner.given;
    let keys = core.clone();
    let title = Message::new("merge.title").with("name", core.path.as_str());
    let root = col()
        .key(ROOT)
        .role("region")
        .label(given.message(&title))
        .focusable(true)
        .no_focus_ring()
        .w_full()
        .h_full()
        .min_h(0.)
        .fill(look.editor_card())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .on_key_any(move |event: &KeyEvent, _: &mut Tx| on_key(&keys, event));
    let of = match &inner.shown {
        Shown::Merge(of) => of,
        Shown::Loading => return root.child(says(given.text("merge.loading"), look)),
        Shown::Problem(problem) => {
            let reason = match problem {
                Problem::Unreadable(reason) => reason.clone(),
                Problem::NoRepository => given.text("diff.problem.no-repository"),
                other => format!("{other:?}"),
            };
            let words = Message::new("merge.problem").with("reason", reason);
            return root.child(says(given.message(&words), look));
        }
    };
    let mut root = root
        .child(bar(core, &inner, of, look))
        .child(headers(&inner, look))
        .children(details::view(core, &inner, look))
        .child(body(core, &inner, of, look).grow(1.).min_h(0.));
    root = match inner.written.is_some() {
        true => root.child(written(core, field, given, look)),
        false => root.key_context(IN_THE_CHUNKS),
    };
    root.child(footer(&inner, of, look))
}

fn says(words: String, look: &Look) -> El {
    text(words)
        .key("git-merge-says")
        .role("status")
        .color(look.muted())
        .wrap()
        .padding(16.)
}

fn on_key(core: &Rc<Core>, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    match &event.key {
        Key::Left => core.move_across(-STEP_ACROSS),
        Key::Right => core.move_across(STEP_ACROSS),
        _ => return false,
    }
    true
}

/// A button runs its command in the tab, as its keys do.
pub(super) fn command(given: &Given, command: &'static str) -> TxHandler {
    let given = given.clone();
    TxHandler::any(move |tx: &mut Tx| {
        tx.focus(ROOT, false);
        given.run(command);
    })
}

fn text_button(
    given: &Given,
    look: &Look,
    (id, title): (&'static str, &str),
    face: Face,
    enabled: bool,
) -> El {
    let label = given.text(title);
    let help = given.tooltip(&given.text(title_of(id)), id);
    let button = match enabled {
        true => controls::button(id, label, face, look, command(given, id))
            .keyboard_focus_only()
            .preserve_focus_on_press(true),
        false => controls::idle_button(id, label, face, look),
    };
    controls::small(button).help(help).shrink_by(0.)
}

/// The key of the title of a command of the bars: the whole words, for the tooltip.
fn title_of(command: &str) -> &'static str {
    match command {
        TAKE_CHANGES => "commands.merge-take-changes",
        TAKE_YOURS => "commands.merge-take-changes-of-yours",
        TAKE_THEIRS => "commands.merge-take-changes-of-theirs",
        RESOLVE_SIMPLE => "commands.merge-resolve-simple",
        COMPARE => "commands.merge-compare",
        WHOLE_YOURS => "commands.merge-accept-yours",
        WHOLE_THEIRS => "commands.merge-accept-theirs",
        APPLY => "commands.merge-apply",
        _ => "commands.merge-cancel",
    }
}

fn bar(core: &Rc<Core>, inner: &Inner, of: &Of, look: &Look) -> El {
    let given = &inner.given;
    let merge = &of.merge;
    let Waiting { changes, conflicts } = merge.waiting();
    let has_chunks = !merge.chunks().is_empty();
    let icon = |command_id: &'static str, title: &str, icon: ActionIcon| {
        let title = given.text(title);
        let tool = Tool {
            key: command_id,
            command: command_id,
            title: &title,
            picture: Picture::Icon(Icon::Action(icon)),
            enabled: has_chunks,
            on: None,
        };
        tool.in_bar(given, look, command(given, command_id))
    };
    let simple = merge.count_simple(inner.settings.resolves_imports);
    let button = |id, title, enabled| text_button(given, look, (id, title), Face::Plain, enabled);
    let compare = {
        let core = core.clone();
        button(COMPARE, "merge.compare-contents", true).on_layout_any(move |place, tx: &mut Tx| {
            core.compare_at.set(place);
            tx.live_only();
        })
    };
    let count = Message::new("merge.count")
        .with("changes", changes.to_string())
        .with("conflicts", conflicts.to_string());
    let count = match changes + conflicts {
        0 => given.text("merge.all-done"),
        _ => given.message(&count),
    };
    row()
        .key("git-merge-bar")
        .role("toolbar")
        .label(given.text("merge.bar"))
        .w_full()
        .h(bar_height(look, BAR))
        .px(8.)
        .gap(4.)
        .center_y()
        .clip_x()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border())
        .child(icon(
            PREVIOUS,
            "commands.merge-previous",
            ActionIcon::Previous,
        ))
        .child(icon(NEXT, "commands.merge-next", ActionIcon::Next))
        .child(separator(look))
        .child(small(given.text("merge.non-conflicting"), look.muted()).nowrap())
        .child(button(TAKE_YOURS, "merge.of-yours", changes > 0))
        .child(button(TAKE_CHANGES, "merge.of-all", changes > 0))
        .child(button(TAKE_THEIRS, "merge.of-theirs", changes > 0))
        .child(separator(look))
        .child(button(RESOLVE_SIMPLE, "merge.resolve-simple", simple > 0))
        .child(compare)
        .child(el().grow(1.))
        .child(
            small(count, look.muted())
                .key("git-merge-count")
                .role("status")
                .nowrap(),
        )
}

fn headers(inner: &Inner, look: &Look) -> El {
    let cell = |key: &str, side: Option<Side>| {
        let title = small(inner.given.text(key), look.muted()).truncate();
        row()
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .px(EDGE)
            .gap(8.)
            .center_y()
            .child(title.min_w(0.).shrink())
            .children(side.and_then(|side| details::link(inner, side, look)))
    };
    row()
        .w_full()
        .h(HEADER)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(cell("merge.yours-read-only", Some(Side::Yours)))
        .child(el().w(LANE).shrink_by(0.))
        .child(cell("merge.result", None))
        .child(el().w(LANE).shrink_by(0.))
        .child(cell("merge.theirs-read-only", Some(Side::Theirs)))
}

/// Which text a line is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Base,
    Side(Side),
}

/// What the rows are drawn with.
struct Drawing {
    core: Rc<Core>,
    rows: Rc<Rows>,
    merge: Merge,
    /// The text of each chunk in the result.
    results: Vec<Text>,
    kinds: Rc<Kinds>,
    palette: Vec<Color>,
    current: Option<usize>,
    given: Given,
    look: Look,
    style: TextStyle,
    number: f32,
}

fn body(core: &Rc<Core>, inner: &Inner, of: &Of, look: &Look) -> El {
    if of.merge.chunks().is_empty() {
        return col()
            .w_full()
            .child(says(inner.given.text("merge.identical"), look));
    }
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let digit = rune::text::advance("0", style);
    let texts = [&of.merge.base, &of.merge.yours, &of.merge.theirs];
    let longest = texts.map(|text| text.all().split('\n').map(str::len).max().unwrap_or(0));
    let longest = longest.into_iter().max().unwrap_or(0).min(LONGEST);
    let digits = inner.rows.count().max(1).ilog10() + 1;
    let drawing = Rc::new(Drawing {
        core: core.clone(),
        rows: inner.rows.clone(),
        results: (0..of.merge.chunks().len())
            .map(|chunk| Text::new(&of.merge.lines_of(chunk)))
            .collect(),
        merge: of.merge.clone(),
        kinds: inner.kinds.clone(),
        palette: match &inner.given.host {
            Some(host) => (host.code_colors().palette)(look),
            None => Vec::new(),
        },
        current: inner.current,
        given: inner.given.clone(),
        look: look.clone(),
        style,
        number: digits as f32 * digit + 2. * EDGE,
    });
    let version = (
        inner.version,
        (look.id.clone(), look.dark),
        [look.code_size.to_bits(), look.code_line.to_bits()],
    );
    let (count, line) = (inner.rows.count(), look.code_line);
    let build = drawing.clone();
    let rows = col()
        .key("git-merge-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows_erased(
            count,
            line,
            |_, at| Cow::Owned(row_key(at)),
            move |_, at| match build.rows.get(at) {
                Some(of) => build.row(of).h(line).w_full(),
                None => el().h(line),
            },
        )
        .virtual_rows_version(version);
    let (scrolled, wheel, measured) = (core.clone(), core.clone(), core.clone());
    let width = longest as f32 * digit + drawing.number + EDGE;
    let viewport = col()
        .key(BODY)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| scrolled.viewport.set(at.viewport[1]))
        .on_wheel_any(move |event: WheelEvent, tx: &mut Tx| {
            if event.dx.abs() <= event.dy.abs() {
                return false;
            }
            wheel.move_across(-event.dx);
            tx.live_only();
            true
        })
        .on_layout_any(move |[_, _, all, _], _: &mut Tx| {
            let column = (all - 2. * LANE) / 3.;
            measured.across_most.set((width - column).max(0.));
            measured.move_across(0.);
        })
        .child(rows);
    col()
        .w_full()
        .child(inner.given.scroll_bar(viewport, false, look))
}

impl Drawing {
    fn row(&self, of: Row) -> El {
        let place = || row().w_full().items_start();
        match of {
            Row::Same {
                base,
                yours,
                theirs,
                result,
            } => {
                let code = |whose, line, number| self.code(whose, line, number, None, None);
                place()
                    .child(code(Whose::Side(Side::Yours), yours, None))
                    .child(self.lane(None))
                    .child(code(Whose::Base, base, Some(result)))
                    .child(self.lane(None))
                    .child(code(Whose::Side(Side::Theirs), theirs, None))
            }
            Row::Of(of) => {
                let ground = self.ground(of.chunk);
                let side = |side: Side, line: Option<usize>| match line {
                    Some(line) => {
                        self.code(Whose::Side(side), line, None, Some(of.chunk), ground(side))
                    }
                    None => self.nothing(ground(side).is_some()),
                };
                place()
                    .child(side(Side::Yours, of.yours))
                    .child(self.lane(of.is_first.then_some((of.chunk, Side::Yours))))
                    .child(self.result(of))
                    .child(self.lane(of.is_first.then_some((of.chunk, Side::Theirs))))
                    .child(side(Side::Theirs, of.theirs))
            }
        }
    }

    /// The color of a chunk: of a conflict, of a change by what it did.
    fn color(&self, chunk: &Chunk) -> Color {
        let changed = match chunk.kind {
            Kind::Theirs => &chunk.theirs,
            _ => &chunk.yours,
        };
        self.look.color(match (chunk.kind, chunk.base.is_empty()) {
            (Kind::Conflict, _) => ColorRole::Error,
            (_, true) => ColorRole::VcsAdded,
            _ if changed.is_empty() => ColorRole::VcsDeleted,
            _ => ColorRole::VcsModified,
        })
    }

    /// The ground of a chunk on a side: none on the one that changed nothing.
    fn ground(&self, chunk: usize) -> impl Fn(Side) -> Option<Color> {
        let of = &self.merge.chunks()[chunk];
        let share = match self.merge.is_done(chunk) {
            true => DONE,
            false => WAITS,
        };
        let color = self.color(of).alpha(share);
        move |side| of.is_changed_by(side).then_some(color)
    }

    fn cell(&self) -> El {
        row().grow(1.).flex_basis(0.).min_w(0.).h_full().clip_x()
    }

    /// Where the others have a line and this one has none.
    fn nothing(&self, is_marked: bool) -> El {
        let muted = self.look.color(ColorRole::MutedBackground);
        match is_marked {
            true => self.cell().fill(muted.alpha(NOTHING)),
            false => self.cell(),
        }
    }

    /// A line of one of the texts.
    fn code(
        &self,
        whose: Whose,
        line: usize,
        number: Option<usize>,
        chunk: Option<usize>,
        ground: Option<Color>,
    ) -> El {
        let (text_of, kinds) = match whose {
            Whose::Base => (&self.merge.base, &self.kinds[0]),
            Whose::Side(Side::Yours) => (&self.merge.yours, &self.kinds[1]),
            Whose::Side(Side::Theirs) => (&self.merge.theirs, &self.kinds[2]),
        };
        let shown = text_of.lines(line..line + 1);
        let start = shown.as_ptr() as usize - text_of.all().as_ptr() as usize;
        let shown = shown.trim_end_matches(['\n', '\r']);
        let shown = &shown[..shown.floor_char_boundary(LONGEST)];
        let kinds = colors(kinds, start..start + shown.len(), &self.palette);
        let words = match (whose, chunk) {
            (Whose::Side(side), Some(chunk)) => self.words(chunk, side, line),
            _ => Vec::new(),
        };
        let word = chunk.map_or(Color::TRANSPARENT, |chunk| {
            self.color(&self.merge.chunks()[chunk]).alpha(WORD)
        });
        let spans = diff::spans(shown.len(), &kinds, &words, word);
        self.line(shown, number, spans, ground)
    }

    /// The words of a line of a side that the base does not have.
    fn words(&self, chunk: usize, side: Side, line: usize) -> Vec<Range<usize>> {
        let of = &self.merge.chunks()[chunk];
        let lines = of.of(side);
        let cut = |text: &Text, lines: Range<usize>| -> Vec<String> {
            let lines = text.lines(lines).lines();
            lines.map(str::to_owned).collect()
        };
        let base = cut(&self.merge.base, of.base.clone());
        let now = cut(self.merge.side(side), lines.clone());
        let base: Vec<&str> = base.iter().map(String::as_str).collect();
        let now: Vec<&str> = now.iter().map(String::as_str).collect();
        let precision = Precision {
            signs: false,
            spaces: true,
        };
        let words = changed(&base, &now, precision);
        let of_the_line = words.and_then(|words| words.new.get(line - lines.start).cloned());
        of_the_line.unwrap_or_default()
    }

    fn line(
        &self,
        shown: &str,
        number: Option<usize>,
        spans: Vec<Span>,
        ground: Option<Color>,
    ) -> El {
        let code = text(shown.to_owned())
            .font(self.style)
            .color(self.look.text())
            .nowrap()
            .selectable(true)
            .spans(spans);
        let number = number.map(|number| {
            let number = text((number + 1).to_string())
                .font(self.style)
                .color(self.look.muted());
            row()
                .w(self.number)
                .pr(EDGE)
                .justify_end()
                .shrink_by(0.)
                .child(number)
                .a11y_hidden()
        });
        let code = row()
            .pl(if number.is_some() { 0. } else { EDGE })
            .live_offset(&self.core.across)
            .child(code);
        let cell = self
            .cell()
            .children(number)
            .child(row().grow(1.).min_w(0.).h_full().clip_x().child(code));
        match ground {
            Some(ground) => cell.fill(ground),
            None => cell,
        }
    }

    /// A row of the result of a chunk; two presses write it by hand.
    fn result(&self, of: Changed) -> El {
        let chunk = &self.merge.chunks()[of.chunk];
        let share = match self.merge.is_done(of.chunk) {
            true => DONE,
            false => WAITS,
        };
        let ground = self.color(chunk).alpha(share);
        let cell = match of.result {
            Some((at, number)) => {
                let shown = self.results[of.chunk].lines(at..at + 1);
                let shown = shown.trim_end_matches(['\n', '\r']);
                let shown = &shown[..shown.floor_char_boundary(LONGEST)];
                self.line(shown, Some(number), Vec::new(), Some(ground))
            }
            None => self.cell().fill(ground),
        };
        let is_current = self.current == Some(of.chunk);
        let cell = match is_current {
            true => cell.border_sides([0., 0., 0., 2.], self.look.accent()),
            false => cell,
        };
        let (core, given, chunk) = (self.core.clone(), self.given.clone(), of.chunk);
        cell.on_press(TxHandler::any(move |tx: &mut Tx| {
            {
                let mut inner = core.inner.borrow_mut();
                inner.current = Some(chunk);
                inner.version += 1;
            }
            tx.focus(ROOT, false);
            if tx.press_clicks() == 2 {
                given.run(EDIT);
            }
        }))
    }

    /// The buttons of a chunk beside the result: what a side did goes into it, or is left out.
    fn lane(&self, of: Option<(usize, Side)>) -> El {
        let lane = row().w(LANE).h_full().shrink_by(0.).center();
        let Some((chunk, side)) = of.filter(|(chunk, side)| self.merge.waits(*chunk, *side)) else {
            return lane;
        };
        let look = &self.look;
        let button = |key: String, title: &str, picture: Glyph| {
            let label = self.given.text(title);
            row()
                .key(key)
                .role("button")
                .label(label.clone())
                .help(label)
                .grow(1.)
                .flex_basis(0.)
                .h_full()
                .center()
                .radius(4.)
                .hover(look.hover())
                .child(
                    self.given
                        .glyph_of(picture, SMALL_PICTURE, look, Some(look.text()))
                        .a11y_hidden(),
                )
        };
        let (taken, left) = (self.core.clone(), self.core.clone());
        let (title, arrow) = match side {
            Side::Yours => ("merge.take-yours", Glyph::Forward),
            Side::Theirs => ("merge.take-theirs", Glyph::Back),
        };
        let take = button(take_key(chunk, side), title, arrow).on_press(TxHandler::any(
            move |tx: &mut Tx| {
                tx.focus(ROOT, false);
                taken.word(chunk, |merge| merge.take(chunk, side));
            },
        ));
        let leave = button(leave_key(chunk, side), "merge.leave-out", Glyph::Clear).on_press(
            TxHandler::any(move |tx: &mut Tx| {
                tx.focus(ROOT, false);
                left.word(chunk, |merge| merge.leave(chunk, side));
            }),
        );
        match side {
            Side::Yours => lane.child(leave).child(take),
            Side::Theirs => lane.child(take).child(leave),
        }
    }
}

/// The colors of the tokens of some bytes of a text, from their start.
fn colors(
    kinds: &[(Range<usize>, u8)],
    bytes: Range<usize>,
    palette: &[Color],
) -> Vec<(Range<usize>, Color)> {
    let first = kinds.partition_point(|(range, _)| range.end <= bytes.start);
    let there = kinds[first..].iter();
    let there = there.take_while(|(range, _)| range.start < bytes.end);
    let colors = there.filter_map(|(range, kind)| {
        let color = *palette.get(*kind as usize)?;
        let start = range.start.max(bytes.start) - bytes.start;
        Some((start..range.end.min(bytes.end) - bytes.start, color))
    });
    colors.collect()
}

/// The writing of the result of a chunk ends: what is written stays, or is forgotten.
fn end(core: &Core, is_kept: bool, tx: &mut Tx) {
    core.written(is_kept);
    tx.focus(ROOT, false);
}

/// The field for the result of a chunk: Cmd+Enter keeps what is written, Escape forgets it.
fn written(core: &Rc<Core>, field: &TextEdit, given: &Given, look: &Look) -> El {
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let label = given.text("merge.written");
    let input = text_input(field, style)
        .key(FIELD)
        .label(label.clone())
        .return_inserts_newline(true)
        .w_full()
        .px(EDGE)
        .py(4.)
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(FIELD, input),
        None => input,
    };
    // Before the field: Rune's takes both of these keys.
    let keys = core.clone();
    let input =
        input.on_input_key_handler(KeyHandler::any(move |event: &KeyEvent, tx: &mut Tx| {
            let is_kept = match event.key {
                Key::Enter if event.mods.cmd || event.mods.ctrl => true,
                Key::Escape => false,
                _ => return false,
            };
            end(&keys, is_kept, tx);
            true
        }));
    let button = |key, title: &str, face, is_kept: bool| {
        let core = core.clone();
        let press = TxHandler::any(move |tx: &mut Tx| end(&core, is_kept, tx));
        controls::small(controls::button(key, given.text(title), face, look, press))
    };
    col()
        .key("git-merge-written")
        .w_full()
        .h(WRITTEN)
        .shrink_by(0.)
        .border_sides([1., 0., 0., 0.], look.border())
        .child(
            row()
                .w_full()
                .h(FOOTER)
                .px(EDGE)
                .gap(8.)
                .center_y()
                .child(small(label, look.muted()).grow(1.))
                .child(button(FORGET, "merge.forget", Face::Plain, false))
                .child(button(KEEP, "merge.keep", Face::Main, true)),
        )
        .child(
            col()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .fill(look.field())
                .child(input),
        )
}

fn footer(inner: &Inner, of: &Of, look: &Look) -> El {
    let given = &inner.given;
    let is_free = !inner.is_applied && inner.written.is_none();
    let button = |id, title, face, enabled| text_button(given, look, (id, title), face, enabled);
    let note = inner.note.as_ref().map(|note| {
        small(note.clone(), look.color(ColorRole::Warning))
            .key("git-merge-note")
            .role("alert")
            .truncate()
            .min_w(0.)
            .shrink()
    });
    let waits = of.merge.waiting() != Waiting::default();
    row()
        .key("git-merge-footer")
        .w_full()
        .h(FOOTER)
        .shrink_by(0.)
        .px(12.)
        .gap(8.)
        .center_y()
        .border_sides([1., 0., 0., 0.], look.border())
        .child(button(
            WHOLE_YOURS,
            "merge.accept-yours",
            Face::Plain,
            is_free,
        ))
        .child(button(
            WHOLE_THEIRS,
            "merge.accept-theirs",
            Face::Plain,
            is_free,
        ))
        .children(note)
        .child(el().grow(1.))
        .child(button(CANCEL, "merge.cancel", Face::Plain, true))
        .child(button(
            APPLY,
            "merge.apply",
            if waits && !inner.armed {
                Face::Plain
            } else {
                Face::Main
            },
            is_free,
        ))
}
