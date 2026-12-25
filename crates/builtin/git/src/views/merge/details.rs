//! Show Details (GT-153): between the headers and the columns, the commits of each side that changed the file, with their
//! whole messages.

use std::rc::Rc;

use rune::{El, ScrollSpec, Tx, TxHandler, col, el, row, text};
use webcyclone_view_api::Look;

use super::{Core, Inner, draw::command};
use crate::{
    merge::{Side, SideCommit, commands::SHOW_DETAILS},
    views::parts::{Given, small},
};

pub(super) const PANEL: &str = "git-merge-details";
const HEIGHT: f32 = 160.;
const EDGE: f32 = 8.;

/// The key of the link of a side.
pub fn link_key(side: Side) -> String {
    match side {
        Side::Yours => "merge-details-of-yours".into(),
        Side::Theirs => "merge-details-of-theirs".into(),
    }
}

/// The key of a commit of a side.
pub fn commit_key(side: Side, revision: &str) -> String {
    match side {
        Side::Yours => format!("merge-commit-of-yours-{revision}"),
        Side::Theirs => format!("merge-commit-of-theirs-{revision}"),
    }
}

fn commits(inner: &Inner, side: Side) -> &[SideCommit] {
    let [yours, theirs] = &inner.commits;
    match side {
        Side::Yours => yours,
        Side::Theirs => theirs,
    }
}

/// The link in the header of a side that has commits: it shows the ones of both sides, or hides them.
pub(super) fn link(inner: &Inner, side: Side, look: &Look) -> Option<El> {
    if commits(inner, side).is_empty() {
        return None;
    }
    let given = &inner.given;
    let title = given.text(match inner.has_details {
        true => "merge.hide-details",
        false => "merge.show-details",
    });
    let whole = given.text("commands.merge-show-details");
    let link = row()
        .key(link_key(side))
        .role("button")
        .label(title.clone())
        .help(given.tooltip(&whole, SHOW_DETAILS))
        .px(4.)
        .radius(4.)
        .center_y()
        .shrink_by(0.)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .hover(look.hover())
        .child(small(title, look.accent()).nowrap().a11y_hidden())
        .on_press(command(given, SHOW_DETAILS));
    Some(link)
}

/// The commits of both sides beside each other, each side under its column.
pub(super) fn view(core: &Rc<Core>, inner: &Inner, look: &Look) -> Option<El> {
    let has_none = inner.commits.iter().all(Vec::is_empty);
    if !inner.has_details || has_none {
        return None;
    }
    let side = |side: Side| {
        let key = match side {
            Side::Yours => "merge.commits-of-yours",
            Side::Theirs => "merge.commits-of-theirs",
        };
        let own = commits(inner, side).iter();
        let commits = own.map(|commit| of_commit(core, &inner.given, side, commit, look));
        let list = col()
            .key(key)
            .role("list")
            .label(inner.given.text(key))
            .w_full()
            .h_full()
            .scroll(ScrollSpec::default())
            .children(commits);
        col()
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .h_full()
            .child(inner.given.scroll_bar(list, false, look))
    };
    let panel = row()
        .key(PANEL)
        .w_full()
        .h(HEIGHT)
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(side(Side::Yours))
        .child(el().w(1.).h_full().shrink_by(0.).fill(look.border()))
        .child(side(Side::Theirs));
    Some(panel)
}

fn of_commit(core: &Rc<Core>, given: &Given, side: Side, commit: &SideCommit, look: &Look) -> El {
    let time = jiff::Timestamp::from_second(commit.time).unwrap_or_default();
    let time = jiff::tz::TimeZone::system().to_datetime(time);
    let time = time.strftime("%Y-%m-%d %H:%M");
    let short: String = commit.revision.chars().take(8).collect();
    let about = format!("{short}  {}, {time}", commit.author);
    let (core, revision) = (core.clone(), commit.revision.clone());
    let press = TxHandler::any(move |_: &mut Tx| {
        if let Err(error) = core.source.show(&revision) {
            core.inner.borrow_mut().note = Some(error.message);
        }
    });
    col()
        .key(commit_key(side, &commit.revision))
        .role("button")
        .label(format!("{about}: {}", commit.message))
        .help(given.text("commands.show-commit"))
        .w_full()
        .shrink_by(0.)
        .px(EDGE)
        .py(4.)
        .gap(2.)
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .hover(look.hover())
        .child(small(about, look.muted()).truncate())
        .child(text(commit.message.clone()).color(look.text()).wrap())
        .on_press(press)
}
