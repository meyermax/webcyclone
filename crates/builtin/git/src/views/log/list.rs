//! The commits of the log (GIT-6, UI-26): the graph, the subject — muted for a merge —, the labels of the references as
//! muted plates, the author and the date, the rows in sight only. In a narrow window the labels give their room up first
//! and are cut, then the subject; the names of the authors are cut in their column; the date goes where there is room
//! for neither, since the panel of the commit has it.
//!
//! Keys: Up and Down, Page Up and Page Down, Home and End move the selection; Right and Enter, and a double click, go to
//! the files of the commit. The right button opens the menu of the commit.

use std::rc::Rc;

use jiff::civil::Date;
use rune::{
    Color, El, Key, KeyEvent, PointerHandler, TextStyle, Tx, TxHandler, col, el, row, text,
};
use webcyclone_plugin_api::{texts::Message, themes::ColorRole};
use webcyclone_view_api::{Look, MenuLine, Says as _, UI_TEXT_SIZE};

use super::{
    super::{
        parts::Given,
        rows::{List, PADDING},
    },
    COMMIT_ROW, LIST_MIN, Log, Spot, graph, write_date,
};
use crate::{
    hosting::{COPY_COMMIT, OPEN_COMMIT},
    log::{LabelKind, commands::COPY_REVISION},
    signatures::{Signature, Standing},
};

/// The key of the list of the commits: it takes the focus of the window.
pub const LIST: &str = "git-log-list";

/// The key of the row of a commit by its place in the list.
pub fn commit_key(index: usize) -> String {
    format!("git-log-commit-{index}")
}
/// The keys of the parts of the row of a commit: its subject, the labels of its references, its author, its date.
pub fn subject_key(index: usize) -> String {
    format!("git-log-subject-{index}")
}
pub fn labels_key(index: usize) -> String {
    format!("git-log-labels-{index}")
}
pub fn author_key(index: usize) -> String {
    format!("git-log-author-{index}")
}
pub fn date_key(index: usize) -> String {
    format!("git-log-date-{index}")
}

pub fn signature_key(index: usize) -> String {
    format!("git-log-signature-{index}")
}

const AUTHOR: f32 = 150.;
const DATE: f32 = 130.;
/// The width of the author while the list is narrow, and how wide the list is when it is not.
const AUTHOR_IN_NARROW: f32 = 90.;
const WIDE: f32 = 480.;
/// How much more of their width the labels of a commit give up than its subject.
const LABELS_YIELD: f32 = 1000.;
const LABEL_SIZE: f32 = UI_TEXT_SIZE * 0.85;

/// What the rows are drawn with.
struct Drawing {
    log: Rc<Log>,
    given: Given,
    look: Look,
    lines: graph::Colors,
    today: Option<Date>,
    is_narrow: bool,
}

/// The list, or the words that are in its place.
pub(super) fn view(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let model = log.model.borrow();
    let count = model.rows.commits.len();
    let list = List {
        key: LIST,
        role: "list",
        label: given.text("log.list-label"),
        contexts: Vec::new(),
        place: &model.list,
    };
    let keys = log.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| on_key(&keys, event, tx);
    let words = match model.problem() {
        Some(_) => Some(("alert", super::bar::status(&model, given))),
        None if count == 0 && model.is_done() => {
            let words = match model.rows.filter.is_empty() {
                true => "log.empty",
                false => "log.nothing-found",
            };
            Some(("status", given.text(words)))
        }
        None => None,
    };
    let list = match words {
        Some((role, words)) => {
            let color = match role {
                "alert" => look.text(),
                _ => look.muted(),
            };
            let words = text(words).key(format!("{LIST}-empty")).role(role);
            list.around(words.color(color).wrap().padding(16.), on_key)
        }
        None => {
            let zone = model.zone.as_ref();
            let drawing = Drawing {
                log: log.clone(),
                given: given.clone(),
                look: look.clone(),
                lines: graph::colors(look),
                today: zone.map(|zone| zone.to_datetime(jiff::Timestamp::now()).date()),
                is_narrow: log.is_narrow.get(),
            };
            // What the rows show beside what the model has; after midnight the words of the dates are other ones.
            let today = drawing.today.map(|today| today.to_string());
            let version = (model.version, today, drawing.is_narrow);
            let version = (version, look.id.clone(), look.dark);
            list.draw(
                count,
                commit_key,
                move |index, _focused| drawing.row(index),
                version,
                on_key,
            )
        }
    };
    let list = given.scroll_bar(list, false, look);
    let measured = log.clone();
    let place = col()
        .key("git-log-commits")
        .grow(1.)
        .min_w(LIST_MIN)
        .h_full()
        .min_h(0.)
        .on_layout_any(move |rect: [f32; 4], tx: &mut Tx| {
            let is_narrow = rect[2] < WIDE;
            match measured.is_narrow.replace(is_narrow) == is_narrow {
                true => tx.live_only(),
                false => tx.instant(),
            }
        })
        .child(list);
    log.watch(Spot::Commits, place)
}

fn on_key(log: &Rc<Log>, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let mut model = log.model.borrow_mut();
    let page = model.list.page();
    match &event.key {
        Key::Up => model.move_by(-1),
        Key::Down => model.move_by(1),
        Key::PageUp => model.move_by(-page),
        Key::PageDown => model.move_by(page),
        Key::Home => model.choose(0),
        Key::End => model.choose(usize::MAX),
        Key::Right | Key::Enter => {
            drop(model);
            log.go_to(Spot::Files, tx);
        }
        _ => return false,
    }
    true
}

/// The menu of a commit: what the registry has for it (the rest is a question to the owner, docs/decisions/0167).
fn menu(log: &Log) -> Vec<MenuLine> {
    let items = [
        (COPY_REVISION, "commands.log-copy-revision"),
        (COPY_COMMIT, "commands.log-copy-link"),
        (OPEN_COMMIT, "commands.log-view-in-browser"),
    ];
    let items = items.map(|(command, title)| MenuLine::Item {
        command: command.to_owned(),
        title: log.given.borrow().text(title),
        available: true,
    });
    items.into()
}

impl Drawing {
    /// What the signature of the commit is worth (G56): a sign with its color, the words over it.
    fn mark(&self, index: usize, signature: &Signature) -> El {
        let (sign, color) = match signature.standing {
            Standing::Verified => ("✓", ColorRole::Success),
            Standing::Unverified => ("?", ColorRole::Warning),
            Standing::Bad => ("✕", ColorRole::Error),
        };
        text(sign)
            .key(signature_key(index))
            .font(TextStyle::new(LABEL_SIZE, 700.))
            .color(self.look.color(color))
            .shrink_by(0.)
            .label(self.given.text(signature.standing.text()))
            .help(self.given.message(&signature.message()))
    }

    fn row(&self, index: usize) -> El {
        let model = self.log.model.borrow();
        let look = &self.look;
        let Some(commit) = model.rows.commits.get(index) else {
            return el().h(COMMIT_ROW);
        };
        let selected = model.selected == Some(index);
        let author = model.rows.author(commit).to_owned();
        let date = write_date(commit.time, model.zone.as_ref(), &self.given, self.today);
        let labels = model.rows.labels(&commit.id);
        let mut spoken = Message::new(match labels.is_empty() {
            true => "log.row",
            false => "log.row-with-labels",
        })
        .with("subject", commit.subject.to_string())
        .with("author", author.as_str())
        .with("date", date.as_str());
        if !labels.is_empty() {
            let names: Vec<&str> = labels.iter().map(|label| label.name.as_str()).collect();
            spoken = spoken.with("labels", names.join(", "));
        }
        let subject = text(commit.subject.to_string())
            .key(subject_key(index))
            .color(match commit.merge {
                true => look.muted(),
                false => look.text(),
            })
            .truncate()
            .min_w(0.)
            .shrink();
        let mut first = row()
            .grow(1.)
            .min_w(0.)
            .pl(4.)
            .gap(4.)
            .center_y()
            .child(subject);
        if !labels.is_empty() {
            let mut plates = row()
                .key(labels_key(index))
                .min_w(0.)
                .shrink_by(LABELS_YIELD)
                .gap(4.)
                .center_y()
                .clip_rounded(4.);
            for label in labels {
                plates = plates.child(plate(label.name.clone(), label.kind, look));
            }
            first = first.child(plates);
        }
        if let Some(signature) = model.signature(commit) {
            first = first.child(self.mark(index, signature));
        }
        let author_width = match self.is_narrow {
            true => AUTHOR_IN_NARROW,
            false => AUTHOR,
        };
        let column = |words: String, key: String, width: f32| {
            let words = text(words).key(key).color(look.muted());
            words.w(width).shrink_by(0.).truncate()
        };
        let gap = || el().w(PADDING).shrink_by(0.);
        let mut line = row().w_full().h(COMMIT_ROW).min_w(0.).center_y();
        if let Some(lines) = &model.rows.graph {
            line = line.child(graph::cell(lines, index, &self.lines));
        }
        // The columns are as wide as in the reference; a name that is cut does not touch the date.
        line = line
            .child(first)
            .child(gap())
            .child(column(author, author_key(index), author_width - PADDING))
            .child(gap());
        if !self.is_narrow {
            line = line.child(column(date, date_key(index), DATE)).child(gap());
        }
        line = match selected {
            true => line.fill(look.selected_row()),
            false => line.hover(look.hover()),
        };
        let (press, menu_log) = (self.log.clone(), self.log.clone());
        line.role("listitem")
            .label(self.given.message(&spoken))
            .says_selected(selected)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                press.model.borrow_mut().choose(index);
                // Twice: on to the files of the commit.
                press.go_to(
                    match tx.press_clicks() {
                        2 => Spot::Files,
                        _ => Spot::Commits,
                    },
                    tx,
                );
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                menu_log.model.borrow_mut().choose(index);
                let at = press.window();
                menu_log.open_menu(Spot::Commits, (at.x, at.y), menu(&menu_log), tx);
            }))
    }
}

/// The label of a reference (UI-26): the color of its kind on a faint ground, the name cut when the room is short.
fn plate(name: String, kind: LabelKind, look: &Look) -> El {
    let color: Color = match kind {
        LabelKind::Current | LabelKind::Head => look.accent(),
        LabelKind::Local => look.color(ColorRole::Success),
        LabelKind::Remote => look.muted(),
        LabelKind::Tag => look.color(ColorRole::Warning),
    };
    let weight = match kind {
        LabelKind::Current => 700.,
        _ => 500.,
    };
    text(name)
        .font(TextStyle::new(LABEL_SIZE, weight))
        .color(color)
        .px(4.)
        .radius(4.)
        .fill(color.alpha(0.12))
        .truncate()
        .min_w(0.)
        .shrink()
}
