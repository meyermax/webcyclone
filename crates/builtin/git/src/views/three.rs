//! The tab of three texts beside each other (U19, UI-164, docs/decisions/0193): the middle one, and how the left and the
//! right one differ from it. They are only read here: what is taken from where is the window of a merge.
//!
//! As in the tab of two (`views::diff`) nothing here waits: the sides are read, compared and colored on a thread of the
//! view, and only the rows in sight are drawn.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Live, ScrollSpec, TextStyle, Tx, TxHandler, Waker,
    WheelEvent, col, el, row, text,
};
use webcyclone_plugin_api::{
    commands::Argument,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{
    CodeColors, CodeKinds, Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost, not_open,
};

use super::{
    diff::{LINE_TINT, Text, kinds_of, spans},
    parts::{Given, Picture, Tool, separator, small},
    shared::Shared,
};
use crate::diff::{
    Content, Either, Problem,
    commands::{NEXT_DIFFERENCE, PREVIOUS_DIFFERENCE},
    compare::{BLANK, PASTE},
    first_of,
    three::{Row, Three, ThreeKey, ThreeSource, VIEW, Who},
};

/// The key of the tab: it takes the focus.
pub const ROOT: &str = "git-three";
const BODY: &str = "git-three-body";
/// The sides, from the left, in the keys of their elements.
const SIDES: [&str; 3] = ["left", "middle", "right"];

const BAR: f32 = 29.;
const HEADER: f32 = 24.;
const EDGE: f32 = 8.;
const BORDER: f32 = 1.;
/// The numbers have 0.7 of the size of the code for each digit, and room around them.
const DIGIT: f32 = 0.7;
const NUMBER_ROOM: f32 = 16.;
/// How much of the muted background the place of a line has that a side has not.
const NOTHING_SHARE: f32 = 0.3;
/// The most bytes of a line that are drawn.
const LONGEST_DRAWN: usize = 10_000;
const STEP_ACROSS: f32 = 40.;
/// So many lines are above a place the person goes to.
const ABOVE: usize = 2;

/// The key of the header of a side, and of its code.
pub fn header_key(side: usize) -> String {
    format!("three-header-{}", SIDES[side])
}

pub fn code_key(side: usize) -> String {
    format!("three-code-{}", SIDES[side])
}

/// The factory of the tabs of three on `source`: for the plugin and for the tests.
pub fn add_three_with(views: &mut NativeViews, source: Arc<dyn ThreeSource>) {
    NativeViews::add(views, VIEW, move |tab: &str| {
        // A key of another version of the plugin is not one: a tab with nothing in it.
        let key = ThreeKey::decode(tab).unwrap_or(ThreeKey::Pasted(0));
        Box::new(ThreeView::new(key, source.clone())) as Box<dyn NativeView>
    });
}

/// What the thread made of the sides.
struct Read {
    three: Three,
    texts: [Text; 3],
    kinds: [CodeKinds; 3],
}

impl Read {
    fn of(three: Three, colors: Option<CodeColors>) -> Self {
        let sides = [0, 1, 2].map(|side| &three.sides[side]);
        let texts = sides.map(|side| match &side.side.content {
            Content::Bytes(bytes) if !three.is_binary => Text::of_bytes(bytes),
            _ => Text::default(),
        });
        let kinds = [0, 1, 2].map(|side| texts[side].kinds(&sides[side].language, colors));
        Self {
            three,
            texts,
            kinds,
        }
    }

    fn is_empty(&self, side: usize) -> bool {
        self.texts[side].count() == 0
    }
}

/// What the threads tell the main one.
#[derive(Default)]
struct Data {
    read: Option<Result<Read, Problem>>,
    failed: Option<String>,
}

enum Shown {
    Loading,
    Problem(Problem),
    Three(Rc<Read>),
}

struct Inner {
    shown: Shown,
    /// The place the person went to last.
    current: Option<usize>,
    /// The side the person chose for the text they paste next.
    paste_into: Option<usize>,
    /// Why the last text was not pasted.
    note: Option<String>,
    /// Where the rows scroll to in the next frame.
    go: Option<f32>,
    seen: u64,
    /// Grows with every change: the rows in sight are built again.
    version: u64,
    given: Given,
}

struct Core {
    key: ThreeKey,
    source: Arc<dyn ThreeSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    offset: Cell<f32>,
    viewport: Cell<f32>,
    line: Cell<f32>,
    /// How far the code is moved to the left on every side, and how far it may be.
    across: Live<[f32; 2]>,
    across_most: Cell<f32>,
}

pub struct ThreeView(Rc<Core>);

impl ThreeView {
    pub fn new(key: ThreeKey, source: Arc<dyn ThreeSource>) -> Self {
        let inner = Inner {
            shown: Shown::Loading,
            current: None,
            paste_into: None,
            note: None,
            go: None,
            seen: 0,
            version: 0,
            given: Given::default(),
        };
        Self(Rc::new(Core {
            key,
            source,
            shared: Shared::new(Data::default()),
            inner: RefCell::new(inner),
            offset: Cell::new(0.),
            viewport: Cell::new(0.),
            line: Cell::new(0.),
            across: Live::new([0., 0.]),
            across_most: Cell::new(0.),
        }))
    }
}

impl Drop for ThreeView {
    fn drop(&mut self) {
        self.0.shared.close();
        self.0.source.closed(&self.0.key);
    }
}

/// On the thread of the view: reads the sides, and again when one of them changes.
fn read(
    shared: &Shared<Data>,
    source: &dyn ThreeSource,
    key: &ThreeKey,
    colors: Option<CodeColors>,
) {
    let watch = source.changes().watch(key.watched());
    let mut seen = watch.seen();
    while shared.alive() {
        let reading = async {
            let sides = source.read(key).await?;
            Ok(Read::of(Three::new(sides), colors))
        };
        match shared.wait_while(first_of(reading, watch.after(seen))) {
            None => return,
            Some(Either::Second(newer)) => {
                seen = newer;
                continue;
            }
            Some(Either::First(read)) => shared.change(|data| data.read = Some(read)),
        }
        match shared.wait_while(watch.after(seen)) {
            None => return,
            Some(newer) => seen = newer,
        }
    }
}

impl Inner {
    fn read(&self) -> Option<&Rc<Read>> {
        match &self.shown {
            Shown::Three(read) => Some(read),
            Shown::Loading | Shown::Problem(_) => None,
        }
    }

    fn places(&self) -> usize {
        self.read().map_or(0, |read| read.three.places.len())
    }

    /// The side that takes the next pasted text, in a tab that takes them: the one the person pressed, else the first one
    /// that has none, else the left one.
    fn pastes_into(&self, key: &ThreeKey) -> Option<usize> {
        let read = match key {
            ThreeKey::Pasted(_) => self.read()?,
            ThreeKey::Files(_) => return None,
        };
        let first = || (0..SIDES.len()).find(|side| read.is_empty(*side));
        self.paste_into.or_else(first).or(Some(0))
    }
}

impl Core {
    fn title(&self) -> String {
        let inner = self.inner.borrow();
        match &self.key {
            ThreeKey::Pasted(_) => inner.given.text("diff.title-of-pasted"),
            ThreeKey::Files(files) => {
                let mut message = Message::new("diff.title-of-three");
                for (side, file) in SIDES.into_iter().zip(files) {
                    message = message.with(side, file.rsplit('/').next().unwrap_or(file));
                }
                inner.given.message(&message)
            }
        }
    }

    fn take(&self) -> bool {
        let generation = self.shared.generation();
        let mut inner = self.inner.borrow_mut();
        if generation == inner.seen {
            return false;
        }
        inner.seen = generation;
        inner.version += 1;
        let (read, failed) = {
            let mut data = self.shared.data();
            (data.read.take(), data.failed.take())
        };
        if let Some(reason) = failed {
            let message = Message::new("diff.paste-failed").with("reason", reason);
            inner.note = Some(inner.given.message(&message));
        }
        if let Some(read) = read {
            inner.shown = match read {
                Ok(read) => Shown::Three(Rc::new(read)),
                Err(problem) => Shown::Problem(problem),
            };
            let places = inner.places();
            inner.current = inner.current.filter(|current| *current < places);
        }
        true
    }

    /// The next place where the texts differ, or the one before; round.
    fn step(&self, forward: bool) {
        let mut inner = self.inner.borrow_mut();
        let count = inner.places();
        if count == 0 {
            return;
        }
        let next = match (inner.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(current), true) => (current + 1) % count,
            (Some(current), false) => (current + count - 1) % count,
        };
        inner.current = Some(next);
        inner.version += 1;
        let row = inner.read().map(|read| read.three.places[next].row);
        inner.go = row.map(|row| row.saturating_sub(ABOVE) as f32 * self.line.get());
    }

    fn paste(&self) {
        let mut inner = self.inner.borrow_mut();
        let Some(side) = inner.pastes_into(&self.key) else {
            return;
        };
        (inner.note, inner.paste_into) = (None, None);
        inner.version += 1;
        let (shared, pasting) = (self.shared.clone(), self.source.paste(&self.key, side));
        let paste = move || {
            if let Some(Err(error)) = shared.wait_while(pasting) {
                shared.change(|data| data.failed = Some(error.message));
            }
        };
        thread::Builder::new()
            .name("git.view.three-paste".into())
            .spawn(paste)
            .expect("a thread for the text");
    }

    fn scroll_by(&self, points: f32) {
        let mut inner = self.inner.borrow_mut();
        let rows = inner.read().map_or(0, |read| read.three.rows.len());
        let most = (rows as f32 * self.line.get() - self.viewport.get()).max(0.);
        inner.go = Some((self.offset.get() + points).clamp(0., most));
    }

    fn move_across(&self, points: f32) {
        let now = -self.across.get()[0];
        let to = (now + points).clamp(0., self.across_most.get());
        self.across.set([-to, 0.]);
    }

    fn on_key(&self, event: &KeyEvent) -> bool {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt {
            return false;
        }
        let (line, page) = (self.line.get(), self.viewport.get());
        match &event.key {
            Key::Up => self.scroll_by(-line),
            Key::Down => self.scroll_by(line),
            Key::PageUp => self.scroll_by(line - page),
            Key::PageDown => self.scroll_by(page - line),
            Key::Home => self.scroll_by(f32::MIN),
            Key::End => self.scroll_by(f32::MAX),
            Key::Left => self.move_across(-STEP_ACROSS),
            Key::Right => self.move_across(STEP_ACROSS),
            _ => return false,
        }
        true
    }
}

impl NativeView for ThreeView {
    fn title(&self) -> String {
        self.0.title()
    }

    fn view(&self, look: &Look) -> El {
        let core = &self.0;
        core.line.set(look.code_line);
        let keys = core.clone();
        let mut root = col()
            .key(ROOT)
            .role("region")
            .label(core.title())
            .focusable(true)
            .no_focus_ring()
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(look.editor_card())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .on_key_any(move |event: &KeyEvent, _tx: &mut Tx| keys.on_key(event));
        if matches!(core.key, ThreeKey::Pasted(_)) {
            root = root.key_context(BLANK);
        }
        let inner = core.inner.borrow();
        root = root.child(bar(core, &inner, look));
        if let Some(read) = inner.read() {
            root = root.child(headers(core, &inner, read, look));
        }
        root.child(body(core, &inner, look).grow(1.).min_h(0.))
    }

    fn poll(&self, _now: f64) -> bool {
        self.0.take()
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        match command {
            NEXT_DIFFERENCE => self.0.step(true),
            PREVIOUS_DIFFERENCE => self.0.step(false),
            PASTE => self.0.paste(),
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let core = &self.0;
        core.shared.connect(wake);
        let host = core.inner.borrow().given.host.clone();
        let colors = host.map(|host| host.code_colors());
        let (shared, source, key) = (core.shared.clone(), core.source.clone(), core.key.clone());
        thread::Builder::new()
            .name("git.view.three".into())
            .spawn(move || read(&shared, &*source, &key, colors))
            .expect("a thread for the sides");
    }

    fn texts(&self, texts: Texts) {
        self.0.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.0.inner.borrow_mut().given.host = Some(host);
    }

    fn shown(&self) {
        // Where it was when it was in sight.
        self.0.inner.borrow_mut().go = Some(self.0.offset.get());
    }

    fn settle(&self, tx: &mut Tx) {
        // Before the first frame nobody knows how high a line is.
        if self.0.line.get() > 0.
            && let Some(go) = self.0.inner.borrow_mut().go.take()
        {
            self.0.offset.set(go);
            tx.scroll_to_y(BODY, go);
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(ROOT.into())
    }
}

fn bar(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let action = |command: &'static str, title: &str, icon, enabled| {
        let title = given.text(title);
        let tool = Tool {
            key: command,
            command,
            title: &title,
            picture: Picture::Icon(Icon::Action(icon)),
            enabled,
            on: None,
        };
        let runs = given.clone();
        let press = TxHandler::any(move |tx: &mut Tx| {
            tx.focus(ROOT, false);
            runs.run(command);
        });
        tool.in_bar(given, look, press)
    };
    let places = inner.places();
    let mut bar = row()
        .key("three-toolbar")
        .role("toolbar")
        .label(given.text("diff.toolbar"))
        .w_full()
        .h(BAR)
        .px(8.)
        .gap(2.)
        .center_y()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., BORDER, 0.], look.border())
        .child(action(
            PREVIOUS_DIFFERENCE,
            "commands.previous-difference",
            ActionIcon::Previous,
            places > 0,
        ))
        .child(action(
            NEXT_DIFFERENCE,
            "commands.next-difference",
            ActionIcon::Next,
            places > 0,
        ));
    if let Some(side) = inner.pastes_into(&core.key) {
        let paste = action(PASTE, "commands.diff-paste", ActionIcon::Add, true);
        debug_assert!(side < SIDES.len());
        bar = bar.child(separator(look)).child(paste);
    }
    bar = bar.child(el().grow(1.));
    if let Some(note) = &inner.note {
        let note = small(note.clone(), look.color(ColorRole::Error));
        bar = bar.child(note.key("three-note").role("alert").px(8.).truncate());
    }
    let count = match places {
        0 => return bar,
        1 => Message::new("diff.differences_one"),
        places => Message::new("diff.differences").with("count", places.to_string()),
    };
    let count = small(given.message(&count), look.muted());
    bar.child(count.key("three-differences").px(8.))
}

/// What each side is, above it; in a tab of pasted texts a press chooses the side for the next one.
fn headers(core: &Rc<Core>, inner: &Inner, read: &Rc<Read>, look: &Look) -> El {
    let given = &inner.given;
    let next = inner.pastes_into(&core.key);
    let headers = (0..SIDES.len()).map(|side| {
        let of = &read.three.sides[side].side;
        let title = given.message(&of.label);
        let after = match &core.key {
            ThreeKey::Files(_) => Some(of.path.clone()),
            ThreeKey::Pasted(_) if next == Some(side) => Some(given.text("diff.paste-here")),
            ThreeKey::Pasted(_) => None,
        };
        let label = match &after {
            Some(after) => format!("{title}, {after}"),
            None => title.clone(),
        };
        let mut header = row()
            .key(header_key(side))
            .role("heading")
            .label(label)
            .h_full()
            .px(EDGE)
            .gap(6.)
            .center_y()
            .clip_x()
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .child(small(title, look.text()))
            .children(after.map(|after| small(after, look.muted()).truncate().shrink()));
        if side + 1 < SIDES.len() {
            header = header.border_sides([0., BORDER, 0., 0.], look.border());
        }
        if next.is_some() {
            let core = core.clone();
            header = header.on_press(TxHandler::any(move |tx: &mut Tx| {
                tx.focus(ROOT, false);
                let mut inner = core.inner.borrow_mut();
                inner.paste_into = Some(side);
                inner.version += 1;
            }));
        }
        header
    });
    row()
        .key("three-headers")
        .w_full()
        .h(HEADER)
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., BORDER, 0.], look.border())
        .children(headers)
}

fn message(inner: &Inner, message: &Message, look: &Look) -> El {
    let words = text(inner.given.message(message))
        .key("three-message")
        .role("status")
        .color(look.muted())
        .wrap()
        .padding(16.);
    col().w_full().child(words)
}

/// What the rows are drawn with.
struct Drawing {
    read: Rc<Read>,
    look: Look,
    palette: Vec<Color>,
    style: TextStyle,
    current: Option<usize>,
    number_width: f32,
    code_width: f32,
    version: u64,
}

fn body(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let read = match &inner.shown {
        Shown::Loading => return message(inner, &Message::new("diff.loading"), look),
        Shown::Problem(problem) => return message(inner, &problem.message(), look),
        Shown::Three(read) => read,
    };
    if read.three.is_binary {
        return message(inner, &Message::new("diff.binary"), look);
    }
    if read.three.places.is_empty() {
        let is_blank = matches!(core.key, ThreeKey::Pasted(_)) && read.is_empty(0);
        let words = match is_blank {
            true => "diff.nothing-pasted",
            false => "diff.identical",
        };
        return message(inner, &Message::new(words), look);
    }
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let texts = read.texts.iter();
    let lines = texts.clone().map(Text::count).max().unwrap_or_default();
    let longest = texts.map(|text| text.longest).max().unwrap_or_default();
    let digits = lines.max(1).ilog10() as usize + 1;
    let digit = rune::text::advance("0", style);
    let drawing = Rc::new(Drawing {
        read: read.clone(),
        look: look.clone(),
        palette: match &inner.given.host {
            Some(host) => (host.code_colors().palette)(look),
            None => Vec::new(),
        },
        style,
        current: inner.current,
        number_width: look.code_size * DIGIT * digits as f32 + NUMBER_ROOM,
        code_width: (longest.min(LONGEST_DRAWN) as f32 * digit).ceil() + EDGE,
        version: inner.version,
    });
    let sides = (0..SIDES.len()).map(|side| {
        let place = row().grow(1.).flex_basis(0.).min_w(0.);
        let place = place
            .child(numbers(&drawing, side))
            .child(code(core, &drawing, side));
        match side + 1 < SIDES.len() {
            true => place.border_sides([0., BORDER, 0., 0.], look.border()),
            false => place,
        }
    });
    let (scrolled, moved) = (core.clone(), core.clone());
    let viewport = col()
        .key(BODY)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| {
            scrolled.offset.set(at.offset[1]);
            scrolled.viewport.set(at.viewport[1]);
        })
        .on_wheel_any(move |event: WheelEvent, tx: &mut Tx| {
            if event.dx.abs() <= event.dy.abs() {
                return false;
            }
            moved.move_across(-event.dx);
            tx.live_only();
            true
        })
        .child(row().w_full().items_start().children(sides));
    col()
        .w_full()
        .child(inner.given.scroll_bar(viewport, false, look))
}

/// The rows of a column, the ones in sight only.
fn rows_of(
    drawing: &Rc<Drawing>,
    key: String,
    build: impl Fn(&Drawing, Row) -> El + 'static,
) -> El {
    let look = &drawing.look;
    let version = (
        drawing.version,
        (look.id.clone(), look.dark),
        [look.code_size.to_bits(), look.code_line.to_bits()],
    );
    let (count, line, drawing) = (
        drawing.read.three.rows.len(),
        look.code_line,
        drawing.clone(),
    );
    col()
        .key(key)
        .growth(GrowthSpec::default())
        .virtual_rows_erased(
            count,
            line,
            |_, index| Cow::Owned(format!("line-{index}")),
            move |_, index| match drawing.read.three.rows.get(index) {
                Some(row) => build(&drawing, *row).h(line).w_full(),
                None => el().h(line),
            },
        )
        .virtual_rows_version(version)
}

impl Drawing {
    /// The ground of a side at a row: of a line that differs, or that the side has not. A side that is as the middle one
    /// has none, and where both differ, each in its own way, the ground says that too.
    fn ground(&self, row: Row, side: usize) -> Option<Color> {
        let place = row.place?;
        let who = self.read.three.places[place].who;
        if row.lines[side].is_none() {
            let muted = self.look.color(ColorRole::MutedBackground);
            return Some(muted.alpha(NOTHING_SHARE));
        }
        let differs = match (side, who) {
            (0, Who::Right) | (2, Who::Left) => false,
            _ => true,
        };
        let role = match who {
            Who::Each => ColorRole::Error,
            Who::Left | Who::Right | Who::Same => ColorRole::Info,
        };
        differs.then(|| self.look.color(role).alpha(LINE_TINT))
    }
}

fn numbers(drawing: &Rc<Drawing>, side: usize) -> El {
    let width = drawing.number_width;
    let rows = rows_of(
        drawing,
        format!("three-numbers-{}", SIDES[side]),
        move |drawing, line| {
            let is_current = line.place.is_some() && line.place == drawing.current;
            let color = match is_current {
                true => drawing.look.accent(),
                false => drawing.look.muted(),
            };
            let number = line.lines[side].map(|line| {
                text((line + 1).to_string())
                    .font(drawing.style)
                    .color(color)
                    .a11y_hidden()
            });
            let place = row().pr(EDGE).justify_end().children(number);
            match drawing.ground(line, side) {
                Some(ground) => place.fill(ground),
                None => place,
            }
        },
    );
    rows.w(width).shrink_by(0.)
}

fn code(core: &Rc<Core>, drawing: &Rc<Drawing>, side: usize) -> El {
    let (core, width) = (core.clone(), drawing.code_width);
    let copied = drawing.read.clone();
    let lines = rows_of(drawing, code_key(side), move |drawing, line| {
        let ground = drawing.ground(line, side);
        let place = match line.lines[side] {
            Some(line) => row().child(line_of(drawing, side, line)),
            None => el(),
        };
        match ground {
            Some(ground) => place.fill(ground),
            None => place,
        }
    })
    .w(width)
    .min_w_frac(1.)
    .live_offset(&core.across)
    .selection_group(true)
    .selection_color(drawing.look.color(ColorRole::Selection))
    .virtual_document_copy(drawing.version, move |range| {
        let (start, end) = (range.start(), range.end());
        let start = (start.row_index(), start.byte_offset());
        let end = (end.row_index(), end.byte_offset());
        Some(text_between(&copied, side, start, end))
    });
    col()
        .grow(1.)
        .flex_basis(0.)
        .min_w(0.)
        .clip_x()
        .on_layout_any(move |[_, _, column, _], _tx: &mut Tx| {
            core.across_most.set((width - column).max(0.));
            core.move_across(0.);
        })
        .child(lines)
}

fn line_of(drawing: &Drawing, side: usize, line: usize) -> El {
    let of = &drawing.read.texts[side];
    let mut shown = of.line(line);
    if shown.len() > LONGEST_DRAWN {
        let mut ends = (0..=LONGEST_DRAWN).rev();
        let end = ends.find(|at| shown.is_char_boundary(*at));
        shown = &shown[..end.unwrap_or(0)];
    }
    let kinds = kinds_of(&drawing.read.kinds[side], of.range(line));
    let colors: Vec<_> = kinds
        .filter_map(|(range, kind)| Some((range, *drawing.palette.get(kind as usize)?)))
        .collect();
    text(shown.to_owned())
        .font(drawing.style)
        .color(drawing.look.text())
        .nowrap()
        .selectable(true)
        .spans(spans(shown.len(), &colors, &[], Color::TRANSPARENT))
}

/// The text of a selection of a side: from a byte of a row to a byte of another, the lines the side has.
fn text_between(read: &Read, side: usize, start: (usize, usize), end: (usize, usize)) -> String {
    let rows = read.three.rows.iter().enumerate();
    let rows = rows.take(end.0 + 1).skip(start.0);
    let lines = rows.filter_map(|(index, row)| {
        let line = read.texts[side].line(row.lines[side]?);
        let from = if index == start.0 { start.1 } else { 0 };
        let to = if index == end.0 { end.1 } else { line.len() };
        Some(line.get(from..to.max(from)).unwrap_or(line))
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
