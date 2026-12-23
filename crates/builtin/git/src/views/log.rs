//! The tab Log of the window Git (GIT-6, UI-24, UI-26, docs/decisions/0059, 0157): the tree of the branches at the left
//! — a press shows the commits of a branch, a press on the shown one every branch again —, the commits of the log in the
//! middle with their labels, authors and dates, the rows in sight only (`El::virtual_rows_erased`), and the panel of the
//! selected commit at the right: its message, its author and the files it changed. The filters of the field "Text or
//! hash", of the user, the date and the paths (UI-26) and the menus of the rows are of the next stage.

use std::{borrow::Cow, cell::RefCell, rc::Rc, sync::Arc};

use rune::{
    El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text,
};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE};

use super::{
    GitWindow,
    window::{Inner, Shared, Status},
    with,
};
use crate::{
    branch_tree::{Group, RowKind},
    log::{ChangeKind, Commit, LabelKind, LogSource, Zone},
};

/// The key of the list of the commits: it takes the focus of the window.
pub const LIST: &str = "git-log-list";
/// The key of the row of a commit by its place in the list.
pub fn commit_key(index: usize) -> String {
    format!("git-log-commit-{index}")
}
/// The keys of the parts of the row of a commit: its subject, the labels of its references, its author.
pub fn subject_key(index: usize) -> String {
    format!("git-log-subject-{index}")
}
pub fn labels_key(index: usize) -> String {
    format!("git-log-labels-{index}")
}
pub fn author_key(index: usize) -> String {
    format!("git-log-author-{index}")
}
/// The key of a row of the tree of the branches by its id (`refs/heads/main`, `HEAD`), `/` written `%2F`.
pub fn branch_key(id: &str) -> String {
    format!(
        "git-log-branch-{}",
        id.replace('%', "%25").replace('/', "%2F")
    )
}
/// The key of the arrow of a node of the tree, open or closed.
pub fn arrow_key(id: &str, open: bool) -> String {
    let state = if open { "open" } else { "closed" };
    format!("{}-{state}", branch_key(id))
}
/// The key of the panel of the selected commit.
pub const PANEL: &str = "git-log-panel";
/// The key of the line that says how many commits there are.
pub const STATUS: &str = "git-log-status";

const ROW: f32 = 24.;
const BRANCHES_WIDTH: f32 = 200.;
const PANEL_WIDTH: f32 = 300.;
const AUTHOR_WIDTH: f32 = 120.;
const DATE_WIDTH: f32 = 116.;
/// The place of the arrow of a node of the tree, and its size.
const ARROW_PLACE: f32 = 16.;
const ARROW: f32 = 14.;
/// How much more of their width the labels of a commit give up than its subject, as in `main`.
const LABELS_YIELD: f32 = 1000.;

pub(super) fn view(window: &GitWindow, look: &Look) -> El {
    row()
        .key("git-log")
        .w_full()
        .h_full()
        .min_h(0.)
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text())
        .child(branches(window, look))
        .child(el().w(1.).h_full().fill(look.border()))
        .child(commits(window, look))
        .child(el().w(1.).h_full().fill(look.border()))
        .child(panel(window, look))
}

/// The tree of the branches: HEAD, the groups Local, Remote and Tags, their folders and references.
fn branches(window: &GitWindow, look: &Look) -> El {
    let inner = window.inner.borrow();
    let mut list = col()
        .key("git-log-branches")
        .role("tree")
        .label(inner.text("branches-panel.tree"))
        .w(BRANCHES_WIDTH)
        .h_full()
        .min_h(0.)
        .py(4.)
        .scroll(ScrollSpec::default());
    for tree_row in inner.tree.rows() {
        let label = match tree_row.kind {
            RowKind::Head => inner.text("branches-panel.head"),
            RowKind::Group(Group::Local) => inner.text("branches.local"),
            RowKind::Group(Group::Remote) => inner.text("branches.remote"),
            RowKind::Group(Group::Tags) => inner.text("branches-panel.tags"),
            RowKind::Remote | RowKind::Folder | RowKind::Ref(_) => tree_row.label.clone(),
        };
        let shown = tree_row.is_ref() && inner.branch.as_deref() == Some(tree_row.id.as_str());
        let mut arrow = row().size(ARROW_PLACE, ROW).shrink_by(0.).center_y();
        if let (Some(open), Some(host)) = (tree_row.expanded, &inner.host) {
            let glyph = match open {
                true => Glyph::Expanded,
                false => Glyph::Collapsed,
            };
            let picture = host.glyph(glyph, ARROW, look.dark, Some(look.muted()));
            arrow = arrow
                .key(arrow_key(&tree_row.id, open))
                .child(picture.a11y_hidden());
        }
        let mut item = row()
            .key(branch_key(&tree_row.id))
            .role("treeitem")
            .label(label.clone())
            .level(tree_row.depth as u32 + 1)
            .says_selected(shown)
            .h(ROW)
            .mx(6.)
            .pl(4. + 14. * tree_row.depth as f32)
            .pr(8.)
            .gap(2.)
            .center_y()
            .radius(6.)
            .child(arrow)
            .child(text(label).color(look.text()).truncate().shrink());
        if let Some(open) = tree_row.expanded {
            item = item.expanded(open);
        }
        item = match shown {
            true => item.fill(look.selected_row()),
            false => item.hover(look.hover()),
        };
        let (id, is_ref, open) = (tree_row.id.clone(), tree_row.is_ref(), tree_row.expanded);
        let (inner_of, source) = (window.inner.clone(), window.source.clone());
        item = item.on_press(TxHandler::any(move |_tx: &mut Tx| {
            if is_ref {
                let branch = {
                    let inner = inner_of.borrow();
                    (inner.branch.as_deref() != Some(id.as_str())).then(|| id.clone())
                };
                let mut inner = inner_of.borrow_mut();
                inner.branch = branch.clone();
                inner.selected = None;
                inner.version += 1;
                drop(inner);
                source.state().set_branch(branch);
            } else if let Some(open) = open {
                let mut inner = inner_of.borrow_mut();
                inner.tree.set_open(&id, !open);
                inner.version += 1;
            }
        }));
        list = list.child(item);
    }
    list
}

/// The list of the commits, with the line that says how many there are.
fn commits(window: &GitWindow, look: &Look) -> El {
    let inner = window.inner.borrow();
    let data = window.shared.data();
    let count = data.commits.len();
    let status = match &data.status {
        None | Some(Status::Waiting) => inner.text("log.loading").replace("%{count}", "0"),
        Some(Status::Reading) => with(inner.text("log.loading"), &[("count", count.to_string())]),
        Some(Status::Done) if count == 0 => inner.text("log.empty"),
        Some(Status::Done) => with(inner.text("log.count"), &[("count", count.to_string())]),
        Some(Status::NoRepository) => inner.text("log.no-repository"),
        Some(Status::Failed(reason)) => {
            with(inner.text("log.failed"), &[("reason", reason.clone())])
        }
    };
    let failed = matches!(
        data.status,
        Some(Status::Failed(_)) | Some(Status::NoRepository)
    );
    drop(data);
    let (shared, inner_of, source) = (
        window.shared.clone(),
        window.inner.clone(),
        window.source.clone(),
    );
    let colors = Colors::of(look);
    let list = col()
        .key(format!("{LIST}-rows"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows_erased(
            count,
            ROW,
            |_, index| Cow::Owned(commit_key(index)),
            move |_, index| commit_row(&shared, &inner_of, &source, index, &colors),
        )
        // The rows read what the threads of the view wrote, which the state of the window does not show: they are
        // built again with every news (the keys are the places of the commits).
        .virtual_rows_version((inner.version, count));
    let (keys_inner, keys_shared, keys_source) = (
        window.inner.clone(),
        window.shared.clone(),
        window.source.clone(),
    );
    col()
        .key("git-log-commits")
        .grow(1.)
        .min_w(0.)
        .h_full()
        .min_h(0.)
        .child(
            col()
                .key(LIST)
                .role("list")
                .label(inner.text("log.list-label"))
                .focusable(true)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .on_key_any(move |event: &KeyEvent, _tx: &mut Tx| {
                    on_key(&keys_inner, &keys_shared, &keys_source, event)
                })
                .child(list),
        )
        .child(
            text(status.clone())
                .key(STATUS)
                .role("status")
                .label(status)
                .color(if failed {
                    look.color(ColorRole::Error)
                } else {
                    look.muted()
                })
                .px(8.)
                .py(4.),
        )
}

/// The colors of the rows, taken once for all of them.
#[derive(Clone, Copy)]
struct Colors {
    text: rune::Color,
    muted: rune::Color,
    selected: rune::Color,
    hover: rune::Color,
    current: rune::Color,
    local: rune::Color,
    tag: rune::Color,
}

impl Colors {
    fn of(look: &Look) -> Self {
        Self {
            text: look.text(),
            muted: look.muted(),
            selected: look.selected_row(),
            hover: look.hover(),
            current: look.accent(),
            local: look.color(ColorRole::Success),
            tag: look.color(ColorRole::Warning),
        }
    }
}

/// The row of the commit at `index`: its subject, the labels of the references at it, its author and its date.
fn commit_row(
    shared: &Arc<Shared>,
    inner: &Rc<RefCell<Inner>>,
    source: &Arc<dyn LogSource>,
    index: usize,
    colors: &Colors,
) -> El {
    let data = shared.data();
    let Some(commit) = data.commits.get(index) else {
        return el().h(ROW);
    };
    let state = inner.borrow();
    let selected = state.selected == Some(index);
    let author = data
        .authors
        .get(commit.author as usize)
        .cloned()
        .unwrap_or_default();
    let date = data
        .zone
        .as_ref()
        .map(|zone| date(&state, commit, zone))
        .unwrap_or_default();
    let labels = data
        .refs
        .as_ref()
        .and_then(|refs| refs.labels.get(&commit.id))
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = labels.iter().map(|label| label.name.clone()).collect();
    let spoken = match names.is_empty() {
        true => with(
            state.text("log.row"),
            &[
                ("subject", commit.subject.to_string()),
                ("author", author.clone()),
                ("date", date.clone()),
            ],
        ),
        false => with(
            state.text("log.row-with-labels"),
            &[
                ("subject", commit.subject.to_string()),
                ("labels", names.join(", ")),
                ("author", author.clone()),
                ("date", date.clone()),
            ],
        ),
    };
    let subject = text(commit.subject.to_string())
        .key(subject_key(index))
        .color(if commit.merge {
            colors.muted
        } else {
            colors.text
        })
        .truncate()
        .min_w(0.)
        .shrink();
    let mut first = row().grow(1.).min_w(0.).gap(6.).center_y().child(subject);
    if !labels.is_empty() {
        // Muted plates (UI-26): the color of the kind on a faint ground. In a narrow window they give their room up
        // before the subject does and are cut, never drawn over the author.
        let mut plates = row()
            .key(labels_key(index))
            .min_w(0.)
            .shrink_by(LABELS_YIELD)
            .gap(4.)
            .center_y()
            .clip_rounded(4.);
        for label in &labels {
            let color = match label.kind {
                LabelKind::Current | LabelKind::Head => colors.current,
                LabelKind::Local => colors.local,
                LabelKind::Remote => colors.muted,
                LabelKind::Tag => colors.tag,
            };
            let weight = match label.kind {
                LabelKind::Current => 700.,
                _ => 500.,
            };
            plates = plates.child(
                text(label.name.clone())
                    .font(TextStyle::new(UI_TEXT_SIZE * 0.85, weight))
                    .color(color)
                    .px(4.)
                    .radius(4.)
                    .fill(color.alpha(0.12))
                    .truncate()
                    .min_w(0.)
                    .shrink(),
            );
        }
        first = first.child(plates);
    }
    let mut item = row()
        .key(commit_key(index))
        .role("list-item")
        .label(spoken)
        .says_selected(selected)
        .w_full()
        .h(ROW)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .child(first)
        .child(
            text(author)
                .key(author_key(index))
                .color(colors.muted)
                .w(AUTHOR_WIDTH)
                .shrink_by(0.)
                .truncate(),
        )
        .child(
            text(date)
                .color(colors.muted)
                .w(DATE_WIDTH)
                .shrink_by(0.)
                .truncate(),
        );
    item = match selected {
        true => item.fill(colors.selected),
        false => item.hover(colors.hover),
    };
    drop(state);
    drop(data);
    let (shared, inner, source) = (shared.clone(), inner.clone(), source.clone());
    item.on_press(TxHandler::any(move |tx: &mut Tx| {
        GitWindow::select(&inner, &shared, &source, index);
        tx.focus(LIST, false);
    }))
}

/// The date of a commit in the time zone of the person: today and yesterday in words (UI-26).
fn date(inner: &Inner, commit: &Commit, zone: &Zone) -> String {
    let Ok(at) = jiff::Timestamp::from_second(commit.time) else {
        return String::new();
    };
    let at = zone.to_datetime(at);
    let today = zone.to_datetime(jiff::Timestamp::now()).date();
    let two = |number: i8| format!("{number:02}");
    let (hour, minute) = (two(at.hour()), two(at.minute()));
    if at.date() == today {
        return with(
            inner.text("log.date-today"),
            &[("hour", hour), ("minute", minute)],
        );
    }
    if today.yesterday().ok() == Some(at.date()) {
        return with(
            inner.text("log.date-yesterday"),
            &[("hour", hour), ("minute", minute)],
        );
    }
    with(
        inner.text("log.date"),
        &[
            ("year", at.year().to_string()),
            ("month", two(at.month())),
            ("day", two(at.day())),
            ("hour", hour),
            ("minute", minute),
        ],
    )
}

/// Up and Down move the selection over the commits, Home and End go to the ends.
fn on_key(
    inner: &Rc<RefCell<Inner>>,
    shared: &Arc<Shared>,
    source: &Arc<dyn LogSource>,
    event: &KeyEvent,
) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let count = shared.data().commits.len();
    if count == 0 {
        return false;
    }
    let now = inner.borrow().selected;
    let next = match (&event.key, now) {
        (Key::Down, None) | (Key::Home, _) => 0,
        (Key::Down, Some(now)) => (now + 1).min(count - 1),
        (Key::Up, None) => 0,
        (Key::Up, Some(now)) => now.saturating_sub(1),
        (Key::End, _) => count - 1,
        _ => return false,
    };
    GitWindow::select(inner, shared, source, next);
    true
}

/// The panel of the selected commit: its message, its author and date, the files it changed.
fn panel(window: &GitWindow, look: &Look) -> El {
    let inner = window.inner.borrow();
    let data = window.shared.data();
    let mut panel = col()
        .key(PANEL)
        .role("region")
        .label(inner.text("log.panel-label"))
        .w(PANEL_WIDTH)
        .h_full()
        .min_h(0.)
        .padding(8.)
        .gap(6.)
        .scroll(ScrollSpec::default());
    let commit = inner.selected.and_then(|index| data.commits.get(index));
    let Some(commit) = commit else {
        return panel.child(
            text(inner.text("log.no-selection"))
                .color(look.muted())
                .wrap(),
        );
    };
    let details = data
        .details
        .as_ref()
        .filter(|(id, _)| *id == commit.id)
        .map(|(_, details)| details);
    let details = match details {
        None => return panel.child(text(inner.text("log.loading-commit")).color(look.muted())),
        Some(Err(reason)) => {
            let words = with(
                inner.text("log.commit-failed"),
                &[("reason", reason.clone())],
            );
            return panel.child(text(words).color(look.color(ColorRole::Error)).wrap());
        }
        Some(Ok(details)) => details,
    };
    let when = data
        .zone
        .as_ref()
        .map(|zone| date(&inner, commit, zone))
        .unwrap_or_default();
    panel = panel
        .child(
            text(details.message.trim_end().to_owned())
                .color(look.text())
                .wrap()
                .selectable(true),
        )
        .child(
            text(with(
                inner.text("log.author"),
                &[
                    ("author", details.author.clone()),
                    ("email", details.email.clone()),
                    ("date", when),
                ],
            ))
            .color(look.muted())
            .wrap(),
        )
        .child(
            text(details.id.to_string())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.).mono())
                .color(look.muted()),
        );
    if let Some(committer) = &details.committer {
        let words = with(
            inner.text("log.committer"),
            &[("committer", committer.clone())],
        );
        panel = panel.child(text(words).color(look.muted()));
    }
    let files = match details.files.len() {
        1 => inner.text("log.files-one"),
        count => with(
            inner.text("log.files-many"),
            &[("count", count.to_string())],
        ),
    };
    let mut list = col()
        .key("git-log-files")
        .role("list")
        .label(inner.text("log.files-label"))
        .gap(2.)
        .child(
            text(files)
                .font(TextStyle::new(UI_TEXT_SIZE, 600.))
                .color(look.text()),
        );
    for file in &details.files {
        let (mark, role) = match file.kind {
            ChangeKind::Added => ("A", ColorRole::VcsAdded),
            ChangeKind::Modified => ("M", ColorRole::VcsModified),
            ChangeKind::Deleted => ("D", ColorRole::VcsDeleted),
            ChangeKind::Renamed => ("R", ColorRole::VcsRenamed),
            ChangeKind::Copied => ("C", ColorRole::VcsRenamed),
        };
        list = list.child(
            row()
                .role("list-item")
                .label(file.path.clone())
                .gap(6.)
                .child(text(mark).w(12.).color(look.color(role)))
                .child(
                    text(file.path.clone())
                        .color(look.color(role))
                        .truncate()
                        .shrink(),
                ),
        );
    }
    panel.child(list)
}
