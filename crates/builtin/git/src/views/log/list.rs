//! The commits of the log (GIT-6, UI-26): the graph, the subject — muted for a merge —, the labels of the references as
//! muted plates, the author and the date, the rows in sight only. In a narrow window the labels give their room up first
//! and are cut, then the subject; the names of the authors are cut in their column; the date goes where there is room
//! for neither, since the panel of the commit has it.
//!
//! Keys: Up and Down, Page Up and Page Down, Home and End move the selection; Left goes to the parent of the commit and
//! Right to a child of it (G45); Enter and a double click go to the files of the commit. The right button opens the menu
//! of the commit.

use std::{rc::Rc, sync::Arc};

use jiff::civil::Date;
use rune::{
    Color, El, Key, KeyEvent, PointerHandler, TextStyle, Tx, TxHandler, col, el, row, text,
};
use webcyclone_plugin_api::{texts::Message, themes::ColorRole};
use webcyclone_view_api::{Look, MenuLine, Says as _, UI_TEXT_SIZE};

use super::{
    super::{
        parts::{Given, row_height},
        rows::{List, PADDING},
    },
    COMMIT_ROW, LIST_MIN, Log, Spot, branches, graph, links, panel, write_date,
};
use crate::{
    history::menu,
    log::{
        LabelKind,
        commands::FILE_SELECTED,
        issues::Issues,
        look::{Look as Parts, Part},
    },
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

/// The key of the stripe with the color of the repository of a commit (G51).
pub fn root_key(index: usize) -> String {
    format!("git-log-root-{index}")
}

/// The colors of the repositories, in the order of the project, and how wide the stripe is.
const ROOTS: [ColorRole; 6] = [
    ColorRole::Graph5,
    ColorRole::Graph3,
    ColorRole::Graph6,
    ColorRole::Graph2,
    ColorRole::Graph4,
    ColorRole::Graph1,
];
const ROOT: f32 = 4.;
/// The key of the hash of a commit (G45).
pub fn hash_key(index: usize) -> String {
    format!("git-log-hash-{index}")
}

/// How much of the accent the ground of a commit of the current branch has.
const OF_THE_BRANCH: f32 = 0.07;
/// The weight of the subject of a commit of the person.
const MINE: f32 = 600.;
const HASH: f32 = 70.;
const HASH_SIGNS: usize = 8;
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
    /// What is a link in a subject (G13).
    issues: Arc<Issues>,
    /// What the person wants to see (G45), and their name.
    parts: Parts,
    me: Option<String>,
}

/// The list, or the words that are in its place.
pub(super) fn view(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let model = log.model.borrow();
    let count = model.rows.commits.len();
    let list = List {
        key: LIST,
        role: "list",
        label: given.text("log.list-label"),
        contexts: match log.is_of_a_file() && model.selected_file().is_some() {
            true => vec![FILE_SELECTED],
            false => Vec::new(),
        },
        place: &model.list,
        look,
    };
    let keys = log.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| on_key(&keys, event, tx);
    let words = match model.problem() {
        Some(_) => Some(("alert", super::bar::status(&model, given))),
        None if count == 0 && model.is_done() => {
            let words = match (log.is_of_a_file(), model.rows.filter.is_empty()) {
                (true, _) => "history.file.empty",
                (false, true) => "log.empty",
                (false, false) => "log.nothing-found",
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
                issues: log.source.issues(),
                parts: log.source.state().look(),
                me: model.me.clone(),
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
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let mut model = log.model.borrow_mut();
    let page = model.list.page();
    let from = model.selected.unwrap_or(0);
    let row = match &event.key {
        Key::Up => from.saturating_sub(1),
        Key::Down => from + 1,
        Key::PageUp => from.saturating_add_signed(-page),
        Key::PageDown => from.saturating_add_signed(page),
        Key::Home => 0,
        Key::End => usize::MAX,
        // The history of a file has its difference beside it (G15).
        Key::Enter if !event.mods.shift && log.is_of_a_file() => {
            model.show_diff();
            return true;
        }
        // To the parent and to a child (G45).
        Key::Left | Key::Right if !event.mods.shift => {
            model.go_along_the_graph(event.key == Key::Left);
            return true;
        }
        Key::Enter if !event.mods.shift => {
            drop(model);
            log.go_to(Spot::Files, tx);
            return true;
        }
        _ => return false,
    };
    match event.mods.shift {
        true => model.choose_up_to(row),
        false => model.choose(row),
    }
    true
}

/// A press on a commit: with Cmd (Ctrl on Windows and Linux) it joins the selected ones or leaves them, with Shift
/// everything up to it is selected (G10).
fn on_press(log: &Log, index: usize, tx: &mut Tx) {
    let mods = tx.mods();
    let is_also = match cfg!(target_os = "macos") {
        true => mods.cmd,
        false => mods.ctrl,
    };
    let mut model = log.model.borrow_mut();
    match (mods.shift, is_also) {
        (true, _) => model.choose_up_to(index),
        (false, true) => model.choose_also(index),
        (false, false) => model.choose(index),
    }
    drop(model);
    // Twice: on to the files of the commit, or its difference of the only file.
    let is_twice = tx.press_clicks() == 2 && !mods.shift && !is_also;
    if is_twice && log.is_of_a_file() {
        log.model.borrow().show_diff();
        log.go_to(Spot::Commits, tx);
        return;
    }
    log.go_to(
        match is_twice {
            true => Spot::Files,
            false => Spot::Commits,
        },
        tx,
    );
}

/// The menu of the selected commit (G8, docs/decisions/0197), or of the selected ones (G10).
fn menu(log: &Log) -> Vec<MenuLine> {
    if log.is_of_a_file() {
        return panel::menu_of_the_history(log);
    }
    let model = log.model.borrow();
    let count = model.count_selected();
    if count > 1 {
        let lines = menu::menu_of_several(count, model.has_merge());
        return in_words(lines, &log.given.borrow());
    }
    let Some(id) = model.selected_commit() else {
        return Vec::new();
    };
    let refs = log.refs.borrow();
    // The branch of the repository of the commit, which the commands go on with (G51).
    let root = model.selected.and_then(|row| model.rows.commits.get(row));
    let root = root.and_then(|commit| model.rows.root_of(commit));
    let lines = menu::menu(&menu::Place {
        commit: &id.to_string(),
        labels: model.rows.labels(&id),
        current: root.map_or_else(|| refs.current(), |root| root.current.as_deref()),
        is_head: model.rows.is_head(&id),
        is_merge: model.has_merge(),
    });
    in_words(lines, &log.given.borrow())
}

fn in_words(lines: Vec<menu::Line>, given: &Given) -> Vec<MenuLine> {
    let lines = lines.into_iter().map(|line| match line {
        menu::Line::Separator => MenuLine::Separator,
        menu::Line::Item {
            command,
            message,
            available,
        } => MenuLine::Item {
            command: command.to_owned(),
            title: given.message(&message),
            available,
        },
        menu::Line::ItemOf {
            command,
            message,
            available,
            element,
        } => MenuLine::ItemOf {
            command: command.to_owned(),
            title: given.message(&message),
            available,
            element,
            context: branches::CONTEXT.to_owned(),
        },
        menu::Line::Submenu {
            name,
            message,
            lines,
        } => MenuLine::Submenu {
            name,
            title: given.message(&message),
            lines: in_words(lines, given),
        },
    });
    lines.collect()
}

impl Drawing {
    /// What the signature of the commit is worth (G56): a sign with its color, the words over it.
    fn mark(&self, index: usize, signature: &Signature) -> El {
        let signer = self.given.message(&signature.message());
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
            .description(signer.clone())
            .help(signer)
    }

    fn row(&self, index: usize) -> El {
        let model = self.log.model.borrow();
        let look = &self.look;
        let Some(commit) = model.rows.commits.get(index) else {
            return el().h(row_height(look, COMMIT_ROW));
        };
        let selected = model.is_selected(index);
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
        let has = |part: Part| self.parts.has(part);
        let is_mine = has(Part::MyCommits) && self.me.as_deref() == Some(author.as_str());
        let subject = text(commit.subject.to_string())
            .key(subject_key(index))
            .color(match commit.merge {
                true => look.muted(),
                false => look.text(),
            })
            .truncate()
            .min_w(0.)
            .shrink()
            // Tab goes on to the next place, not over the links of every row.
            .focusable(false);
        let subject = match is_mine {
            true => subject.font(TextStyle::new(UI_TEXT_SIZE, MINE)),
            false => subject,
        };
        let links = self.issues.links(&commit.subject);
        let subject = links::linked(subject, links, &self.log, look);
        let mut first = row().grow(1.).min_w(0.).pl(4.).gap(4.).center_y();
        let mut subject = Some(subject);
        if !has(Part::ReferencesOnTheLeft) {
            first = first.children(subject.take());
        }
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
        first = first.children(subject);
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
        let height = row_height(look, COMMIT_ROW);
        let mut line = row().w_full().h(height).min_w(0.).center_y();
        let root = model.rows.root_of(commit).map(|root| root.name.clone());
        if let Some(name) = &root {
            let color = ROOTS[usize::from(commit.root) % ROOTS.len()];
            let stripe = el()
                .key(root_key(index))
                .w(ROOT)
                .h(height)
                .shrink_by(0.)
                .fill(look.color(color));
            line = line.child(stripe.role("img").label(name.clone()).help(name.clone()));
        }
        if let Some(lines) = &model.rows.graph {
            line = line.child(graph::cell(lines, index, &self.lines, height));
        }
        // The columns are as wide as in the reference; a name that is cut does not touch the date.
        line = line.child(first).child(gap());
        if has(Part::Hash) {
            let hash = commit.id.to_hex_with_len(HASH_SIGNS).to_string();
            line = line.child(column(hash, hash_key(index), HASH)).child(gap());
        }
        if has(Part::Author) {
            let author = column(author, author_key(index), author_width - PADDING);
            line = line.child(author).child(gap());
        }
        if has(Part::Date) && !self.is_narrow {
            line = line.child(column(date, date_key(index), DATE)).child(gap());
        }
        let is_on_the_branch = commit.is_current && has(Part::CurrentBranch);
        line = match (selected, is_on_the_branch) {
            (true, _) => line.fill(look.selected_row()),
            (false, true) => {
                let ground = look.accent().alpha(OF_THE_BRANCH);
                line.fill(ground).hover(look.hover())
            }
            (false, false) => line.hover(look.hover()),
        };
        let mut spoken = self.given.message(&spoken);
        if let Some(root) = root {
            let of_a_root = Message::new("log.row-of-a-root").with("root", root);
            spoken = self.given.message(&of_a_root.with("row", spoken));
        }
        let (press, menu_log) = (self.log.clone(), self.log.clone());
        line.role("listitem")
            .label(spoken)
            .says_selected(selected)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                on_press(&press, index, tx);
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                // On one of several selected commits the menu is about all of them.
                let mut model = menu_log.model.borrow_mut();
                if model.count_selected() < 2 || !model.is_selected(index) {
                    model.choose(index);
                }
                drop(model);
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
