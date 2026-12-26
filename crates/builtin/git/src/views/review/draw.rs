//! The drawing of the window Merge Requests (G27, GT-182, docs/decisions/0200): the search, the quick filters, the lists of
//! the filters, a row of two lines for each merge request, and at the bottom the account and what the list is at.
//!
//! Keys in the list: Up and Down, Page Up and Page Down, Home and End; Enter and a double click open the merge request.
//! In the search Enter looks for what is typed, Down goes to the list.

use std::rc::Rc;

use rune::{
    Color, El, Key, KeyEvent, KeyHandler, PointerHandler, TextEdit, TextStyle, Tx, TxHandler, col,
    el, row, text, text_input,
};
use webcyclone_plugin_api::{
    hosting::Kind,
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE, controls};

use super::{
    super::{
        log::write_date,
        parts::{Given, SMALL_TEXT, bar_height, ring, row_height, small},
        rows::{List, PADDING},
    },
    Core, Wants, login,
    model::{Model, Screen},
};
use crate::review::{
    commands::{ACCOUNTS, By, CLEAR, FOCUS_SEARCH, of_mine, of_stage},
    model::{Filter, Label, Mine, Review, Stage, prefix},
    said,
    server::Trouble,
};

/// The key of the whole window.
pub(super) const ROOT: &str = "git-reviews";
/// The field of the search.
pub const SEARCH: &str = "git-reviews-search";
/// The list: it takes the focus.
pub const LIST: &str = "git-reviews-list";
/// Takes all the filters off; there only while something is filtered.
pub const CLEAR_FILTERS: &str = "git-reviews-clear";
/// The words at the bottom, and the button with the name of the person.
pub const STATUS: &str = "git-reviews-status";
pub const ACCOUNT: &str = "git-reviews-account";

/// The key of the row of a merge request, by its number in the project.
pub fn review_key(number: u64) -> String {
    format!("git-reviews-review-{number}")
}

/// The key of a quick filter, of the button of a filter and of its "×".
pub fn mine_key(mine: Mine) -> String {
    format!("git-reviews-mine:{}", of_mine(mine).0)
}
pub fn filter_key(by: By) -> String {
    format!("git-reviews-filter:{}", by.choose())
}
pub fn reset_key(by: By) -> String {
    format!("git-reviews-reset:{}", by.choose())
}

/// The height of a row: a title and a line under it.
pub(super) const ROW: f32 = 46.;
const FIELD_HEIGHT: f32 = 24.;
const BAR: f32 = 32.;
/// The widest the value of a filter gets.
const FILTER: f32 = 200.;
/// The mark of a new one.
const DOT: f32 = 7.;
/// So many rows before the end of the list the next page is asked for.
const AHEAD: usize = 10;
/// How much more of its width the line of the labels gives up than the words before it.
const LABELS_YIELD: f32 = 10_000.;

/// The texts of the fields of the window.
pub(super) struct Fields<'a> {
    pub(super) search: &'a TextEdit,
    pub(super) server: &'a TextEdit,
    pub(super) token: &'a TextEdit,
}

pub(super) fn view(core: &Rc<Core>, fields: &Fields<'_>, look: &Look) -> El {
    let given = &core.given.borrow();
    let window = col()
        .key(ROOT)
        .role("region")
        .label(given.text("tool_windows.merge-requests"))
        .w_full()
        .h_full()
        .min_h(0.)
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text());
    let screen = core.model.borrow().screen();
    let (role, message) = match screen {
        Screen::Login {
            kind, can_leave, ..
        } => return window.child(login::view(core, given, fields, (kind, can_leave), look)),
        Screen::List => {
            return window
                .child(bars(core, given, fields.search, look))
                .child(list(core, given, look))
                .child(bottom(core, given, look));
        }
        Screen::Looking => ("status", Message::new("reviews.looking")),
        Screen::NoRepository => ("status", Message::new("reviews.no-repository")),
        Screen::NoHosting => ("status", Message::new("reviews.no-hosting")),
        Screen::Another(host) => ("status", Message::new("reviews.another").with("host", host)),
        Screen::Failed(reason) => (
            "alert",
            Message::new("reviews.failed").with("reason", reason),
        ),
    };
    window.child(in_place(core, given, role, given.message(&message), look))
}

/// The words in the place of the list; they take the focus as it does.
fn in_place(core: &Rc<Core>, given: &Given, role: &'static str, words: String, look: &Look) -> El {
    let words = text(words).key(STATUS).role(role).color(look.muted());
    the_list(core, given, look).around(words.wrap().padding(16.), |_, _| false)
}

fn the_list<'a>(core: &'a Core, given: &Given, look: &'a Look) -> List<'a> {
    List {
        key: LIST,
        role: "list",
        label: given.text("tool_windows.merge-requests"),
        contexts: Vec::new(),
        place: &core.list,
        look,
    }
}

// Over the list.

fn bars(core: &Rc<Core>, given: &Given, search: &TextEdit, look: &Look) -> El {
    let filter = core.source.state().filter();
    let mine = Mine::ALL.map(|mine| quick(core, given, mine, filter.mine == Some(mine), look));
    let by = By::ALL.map(|by| chosen(core, given, by, &filter, look));
    let line = || row().w_full().gap(4.).center_y().flex_wrap();
    let mut lists = line().children(by);
    if filter != Filter::default() {
        let title = given.text("commands.reviews-clear-filters");
        let words = small(title.clone(), look.accent()).a11y_hidden();
        lists = lists.child(
            pressed(CLEAR_FILTERS.to_owned(), look)
                .label(title.clone())
                .help(given.tooltip(&title, CLEAR))
                .child(words)
                .on_press(core.command(CLEAR)),
        );
    }
    col()
        .key("git-reviews-bars")
        .role("toolbar")
        .label(given.text("reviews.bar"))
        .w_full()
        .shrink_by(0.)
        .px(PADDING)
        .py(6.)
        .gap(6.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(field(core, given, search, look))
        .child(line().children(mine))
        .child(lists)
}

fn field(core: &Rc<Core>, given: &Given, search: &TextEdit, look: &Look) -> El {
    let title = given.text("reviews.search");
    let input = text_input(search, TextStyle::new(UI_TEXT_SIZE, 400.))
        .key(SEARCH)
        .label(title.clone())
        .placeholder(title.clone(), look.muted())
        .single_line()
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(SEARCH, input),
        None => input,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| {
        match event.key {
            Key::Enter => keys.ask(Wants::Search),
            Key::Down => tx.focus(LIST, false),
            _ => return false,
        }
        true
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    let picture = Icon::Action(ActionIcon::Search);
    let picture = given.icon(&picture, look, Some(look.muted()));
    let mut place = row()
        .key("git-reviews-search-place")
        .help(given.tooltip(&title, FOCUS_SEARCH))
        .w_full()
        .h(FIELD_HEIGHT)
        .px(4.)
        .gap(4.)
        .center_y()
        .radius(controls::RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., ring(look))
        .child(row().shrink_by(0.).child(picture).a11y_hidden())
        .child(row().grow(1.).min_w(0.).child(input.grow(1.).min_w(0.)));
    if !core.source.state().filter().text.is_empty() {
        let clear = core.clone();
        let press = TxHandler::any(move |_tx: &mut Tx| {
            let state = clear.source.state();
            state.set_filter(|filter| filter.text.clear());
        });
        place = place.child(cross(given, look, "git-reviews-search-clear".into(), press));
    }
    place
}

pub(in crate::views) fn pressed(key: String, look: &Look) -> El {
    row()
        .key(key)
        .role("button")
        .h(FIELD_HEIGHT)
        .px(6.)
        .gap(2.)
        .center_y()
        .radius(controls::RADIUS)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .hover(look.hover())
}

/// A small "×" beside what it takes away.
fn cross(given: &Given, look: &Look, key: String, press: TxHandler) -> El {
    let title = given.text("reviews.clear");
    let picture = given.glyph(Glyph::Clear, look, Some(look.muted()));
    row()
        .key(key)
        .role("button")
        .label(title.clone())
        .help(title)
        .size(18., 18.)
        .shrink_by(0.)
        .center()
        .radius(4.)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .hover(look.hover())
        .child(picture.a11y_hidden())
        .on_press(press)
}

/// A quick filter: what the person has to do with a merge request.
fn quick(core: &Rc<Core>, given: &Given, mine: Mine, is_on: bool, look: &Look) -> El {
    let (command, title) = of_mine(mine);
    let title = given.text(title);
    let color = if is_on { look.accent() } else { look.text() };
    let button = pressed(mine_key(mine), look)
        .label(title.clone())
        .help(given.tooltip(&title, command))
        .says_checked(is_on)
        .border(1., look.border())
        .child(small(title, color).a11y_hidden())
        .on_press(core.command(command));
    match is_on {
        true => button.fill(look.selected_row()),
        false => button,
    }
}

/// A filter with a list of its own: "Author" with an arrow, "Author: ivanova" with its "×" while something is chosen.
fn chosen(core: &Rc<Core>, given: &Given, by: By, filter: &Filter, look: &Look) -> El {
    let title = given.text(by.title());
    let value = match by {
        // The open ones are what the list has by itself.
        By::State => Some(given.text(of_stage(filter.stage).0)),
        By::Author => filter.author.clone(),
        By::Assignee => filter.assignee.clone(),
        By::Reviewer => filter.reviewer.clone(),
        By::Label => filter.label.clone(),
    };
    let label = match &value {
        Some(value) => given.message(
            &Message::new("reviews.filtered")
                .with("by", title.as_str())
                .with("value", value.as_str()),
        ),
        None => title,
    };
    let command = by.choose();
    let words = small(label.clone(), look.text()).truncate();
    let arrow = given.glyph_of(Glyph::Expanded, SMALL_TEXT, look, Some(look.muted()));
    let button = pressed(filter_key(by), look)
        .label(label.clone())
        .help(given.tooltip(&label, command))
        .max_w(FILTER)
        .min_w(0.)
        .shrink()
        .child(words.min_w(0.).shrink().a11y_hidden())
        .child(row().shrink_by(0.).child(arrow).a11y_hidden())
        .on_press(core.command(command));
    let is_own = match by {
        By::State => filter.stage == Some(Stage::Open),
        _ => value.is_none(),
    };
    if is_own {
        return button;
    }
    let reset = core.clone();
    let press = TxHandler::any(move |_tx: &mut Tx| {
        reset.source.state().set_filter(|filter| match by {
            By::State => filter.stage = Some(Stage::Open),
            By::Author => filter.author = None,
            By::Assignee => filter.assignee = None,
            By::Reviewer => filter.reviewer = None,
            By::Label => filter.label = None,
        });
    });
    row()
        .min_w(0.)
        .center_y()
        .child(button)
        .child(cross(given, look, reset_key(by), press))
}

// The list.

fn list(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let count = model.reviews.len();
    if count == 0 {
        let (role, message) = match &model.trouble {
            Some(trouble) => ("alert", said(trouble)),
            None if !model.is_read => ("status", Message::new("reviews.reading")),
            None if core.source.state().filter() == Filter::default() => {
                ("status", Message::new("reviews.none-open"))
            }
            None => ("status", Message::new("reviews.none-found")),
        };
        return in_place(core, given, role, given.message(&message), look);
    }
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| key_in_the_list(&keys, event, tx);
    let today = core
        .zone
        .as_ref()
        .map(|zone| zone.to_datetime(jiff::Timestamp::now()).date());
    let numbers: Vec<u64> = model.reviews.iter().map(|review| review.number).collect();
    let (rows, row_given, row_look) = (core.clone(), given.clone(), look.clone());
    let list = the_list(core, given, look).draw(
        count,
        move |index| review_key(numbers.get(index).copied().unwrap_or_default()),
        move |index, focused| {
            let model = rows.model.borrow();
            if index + AHEAD >= model.reviews.len() && model.may_read_more() {
                rows.wants_more.set(true);
                rows.alarm.ring();
            }
            let Some(review) = model.reviews.get(index) else {
                return row();
            };
            let kind = model.project().map(|project| project.account.kind);
            let drawing = Drawing {
                core: &rows,
                given: &row_given,
                look: &row_look,
                today,
                prefix: prefix(kind.unwrap_or(Kind::GitLab)),
            };
            drawing.row(review, index, (model.row() == index, focused))
        },
        (model.version, today, look.id.clone(), look.dark),
        on_key,
    );
    given.scroll_bar(list, false, look)
}

struct Drawing<'a> {
    core: &'a Rc<Core>,
    given: &'a Given,
    look: &'a Look,
    today: Option<jiff::civil::Date>,
    prefix: char,
}

impl Drawing<'_> {
    /// The title with its marks, and under it who, when, how many comments, and the labels.
    fn row(&self, review: &Review, index: usize, (selected, focused): (bool, bool)) -> El {
        let (given, look) = (self.given, self.look);
        let date = write_date(review.updated, self.core.zone.as_ref(), given, self.today);
        let marks = self.marks(review);
        let comments = comments(given, review.comments);
        let number = format!("{}{}", self.prefix, review.number);
        let title = text(review.title.clone())
            .truncate()
            .min_w(0.)
            .shrink()
            .grow(1.);
        let mut first = row().w_full().min_w(0.).gap(6.).center_y();
        if review.is_new {
            first = first.child(
                el().size(DOT, DOT)
                    .radius(DOT / 2.)
                    .fill(look.accent())
                    .shrink_by(0.),
            );
        }
        first = first.child(title);
        for (words, color) in &marks {
            first = first.child(plate(words.clone(), *color).shrink_by(0.));
        }
        let author = review.author.shown().to_owned();
        let mut words = vec![number, author, date];
        words.extend(comments);
        let mut second = row()
            .w_full()
            .min_w(0.)
            .gap(6.)
            .center_y()
            .child(small(words.join("  "), look.muted()).truncate().min_w(0.));
        if !review.labels.is_empty() {
            let labels = review.labels.iter();
            let labels = labels.map(|label| plate(label.name.clone(), of_label(label, look)));
            second = second.child(
                row()
                    .min_w(0.)
                    .shrink_by(LABELS_YIELD)
                    .gap(4.)
                    .center_y()
                    .clip_rounded(4.)
                    .children(labels),
            );
        }
        let ground = match (selected, focused) {
            (true, true) => Some(look.selected_row()),
            (true, false) => Some(look.selected_row().alpha(0.6)),
            _ => None,
        };
        let plate = col()
            .w_full()
            .h_full()
            .min_w(0.)
            .px(PADDING)
            .py(4.)
            .gap(2.)
            .radius(6.)
            .child(first)
            .child(second);
        let plate = match ground {
            Some(ground) => plate.fill(ground),
            None => plate.hover(look.hover()),
        };
        let mut spoken = vec![review.title.clone()];
        spoken.extend(words);
        if review.is_new {
            spoken.push(given.text("reviews.new"));
        }
        spoken.extend(marks.into_iter().map(|(words, _)| words));
        spoken.extend(review.labels.iter().map(|label| label.name.clone()));
        let branches = Message::new("reviews.branches")
            .with("source", review.source.as_str())
            .with("target", review.target.as_str());
        // The list of GitHub does not say them.
        let branches = match review.source.is_empty() {
            true => String::new(),
            false => given.message(&branches),
        };
        let (press, menu) = (self.core.clone(), self.core.clone());
        row()
            .role("listitem")
            .label(spoken.join(", "))
            .description(branches.clone())
            .help(
                format!("{}\n{branches}", review.title)
                    .trim_end()
                    .to_owned(),
            )
            .says_selected(selected)
            .w_full()
            .h(row_height(look, ROW))
            .px(6.)
            .child(plate)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                press.select(index);
                tx.focus(LIST, false);
                if tx.press_clicks() == 2 {
                    press.open(tx);
                }
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                menu.select(index);
                let at = press.window();
                menu.open_menu((at.x, at.y), tx);
            }))
    }

    /// What is unusual about it, in the order of its weight.
    fn marks(&self, review: &Review) -> Vec<(String, Color)> {
        let look = self.look;
        let marks = [
            (
                review.has_conflicts && review.stage == Stage::Open,
                "reviews.conflicts",
                look.color(ColorRole::Error),
            ),
            (review.is_draft, "reviews.draft", look.muted()),
            (
                review.stage == Stage::Merged,
                "reviews.merged",
                look.color(ColorRole::Success),
            ),
            (
                review.stage == Stage::Closed,
                "reviews.closed",
                look.muted(),
            ),
        ];
        let marks = marks.into_iter().filter(|(is_so, ..)| *is_so);
        marks
            .map(|(_, words, color)| (self.given.text(words), color))
            .collect()
    }
}

fn comments(given: &Given, count: u32) -> Option<String> {
    let key = match count {
        0 => return None,
        1 => "reviews.comments-one",
        _ => "reviews.comments-many",
    };
    Some(given.message(&Message::new(key).with("count", count.to_string())))
}

/// The color of a label as the server has it; one without a color is muted.
fn of_label(label: &Label, look: &Look) -> Color {
    match label.color {
        Some([red, green, blue]) => Color::srgb_u8(red, green, blue),
        None => look.muted(),
    }
}

/// A word on a faint ground of its color.
pub(in crate::views) fn plate(words: String, color: Color) -> El {
    row()
        .px(4.)
        .radius(4.)
        .min_w(0.)
        .border(1., color.alpha(0.5))
        .fill(color.alpha(0.12))
        .child(small(words, color).truncate().min_w(0.))
}

fn key_in_the_list(core: &Core, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let page = core.list.page();
    let row = core.model.borrow().row();
    match &event.key {
        Key::Up => core.select(row.saturating_sub(1)),
        Key::Down => core.select(row + 1),
        Key::PageUp => core.select(row.saturating_add_signed(-page)),
        Key::PageDown => core.select(row.saturating_add_signed(page)),
        Key::Home => core.select(0),
        Key::End => core.select(usize::MAX),
        Key::Enter => core.open(tx),
        _ => return false,
    }
    true
}

// Under the list.

/// Who the person is there, and what the list is at.
fn bottom(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let (role, message) = status(&model);
    let color = match role {
        "alert" => look.color(ColorRole::Error),
        _ => look.muted(),
    };
    let words = given.message(&message);
    let words = small(words.clone(), color)
        .key(STATUS)
        .role(role)
        .help(words)
        .truncate()
        .min_w(0.)
        .shrink();
    let mut line = row()
        .key("git-reviews-bottom")
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .px(PADDING)
        .gap(PADDING)
        .center_y()
        .border_sides([1., 0., 0., 0.], look.border())
        .child(words)
        .child(el().grow(1.));
    if let Some(project) = model.project() {
        let person = project.account.person.shown().to_owned();
        let host = project.account.address.split_once("://");
        let host = host.map_or("", |(_, host)| host);
        let title = given.message(
            &Message::new("reviews.account")
                .with("person", person.as_str())
                .with("server", host),
        );
        line = line.child(
            pressed(ACCOUNT.to_owned(), look)
                .label(title.clone())
                .help(given.tooltip(&title, ACCOUNTS))
                .min_w(0.)
                .shrink()
                .child(
                    small(person, look.text())
                        .truncate()
                        .min_w(0.)
                        .a11y_hidden(),
                )
                .on_press(core.command(ACCOUNTS)),
        );
    }
    line
}

fn status(model: &Model) -> (&'static str, Message) {
    if model.is_reading() || !model.is_read {
        return ("status", Message::new("reviews.reading"));
    }
    // An empty list says the trouble in its place.
    let trouble: Option<&Trouble> = model.trouble.as_ref();
    if let Some(trouble) = trouble.filter(|_| !model.reviews.is_empty()) {
        return ("alert", said(trouble));
    }
    let more = if model.has_more() { "+" } else { "" };
    let count = format!("{}{more}", model.reviews.len());
    ("status", Message::new("reviews.count").with("count", count))
}
