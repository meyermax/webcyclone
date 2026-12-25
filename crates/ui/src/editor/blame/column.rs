//! The column before the numbers of the lines (G16, GT-126, GT-128): the date and the author of the commit that last
//! changed each line, on a ground the stronger the newer the commit is among the ones of the file.

use std::rc::Rc;

use rune::{Color, Cursor, El, GrowthSpec, PointerPress, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys,
    api::{commands::Argument, themes::ColorRole},
};
use webcyclone_view_api::Look;

use super::{
    ANNOTATE, Blame, show_the_commit,
    shows::{self, Colors},
};
use crate::editor::{
    Tab,
    code_view::{
        menu::{Act, Item, Line, Menu, Place},
        rows::Rows,
    },
    splits::view::enter_tab,
    view::PAD_Y,
};
use crate::window::State;

/// Before and after the words of the column.
const PAD: f32 = 8.;
/// The ground of the oldest commit and of the newest one.
const OLDEST: f32 = 0.04;
const NEWEST: f32 = 0.30;
/// The ground of a line in the color of its author.
const OF_AN_AUTHOR: f32 = 0.18;
const LANES: [ColorRole; 6] = [
    ColorRole::Graph1,
    ColorRole::Graph2,
    ColorRole::Graph3,
    ColorRole::Graph4,
    ColorRole::Graph5,
    ColorRole::Graph6,
];

/// The commands of the plugin git that go further from a line of the column (GT-128, GT-131, GT-132): the contract has no
/// name for them, and a provider without them has a shorter menu.
pub const DIFF: &str = "git.show-diff-of-revision";
pub const PREVIOUS: &str = "git.annotate-previous-revision";
pub const HIDE: &str = "git.hide-revision";
pub const RESTORE: &str = "git.restore-hidden-revisions";
/// The task that the message of the commit names (G13), and the page of the commit on the server (G31).
pub const OPEN_ISSUE: &str = "git.open-issue-of-revision";
pub const OPEN_PAGE: &str = "git.open-revision-in-browser";

/// The column of a tab, for the tests.
pub fn column_key(id: u64) -> String {
    format!("editor-blame-{id}")
}

/// The words before a line of the document, from zero.
pub fn line_key(line: usize) -> String {
    format!("editor-blame-line-{line}")
}

/// How wide the column is; nothing while the answer is not there.
pub(in crate::editor) fn width(blame: &Blame, style: TextStyle) -> f32 {
    match blame.blamed() {
        Some(blamed) if blame.is_open => {
            let letters = blamed.widest(blame.shows) as f32 * rune::text::advance("0", style);
            letters.ceil() + 2. * PAD
        }
        _ => 0.,
    }
}

/// The column, `left` from the edge of the margin.
pub(in crate::editor) fn view(
    tab: &Tab,
    rows: &Rc<Rows>,
    look: &Look,
    style: TextStyle,
    left: f32,
) -> Option<El> {
    let blame = &tab.parts.blame;
    let blamed = blame.blamed().filter(|_| blame.is_open)?.clone();
    let (id, line, width) = (tab.id, style.line_px(), width(blame, style));
    let base_lines = tab.changes.base_lines();
    let (shown, count) = (rows.clone(), rows.count());
    let (ground, color, shows) = (look.accent(), look.muted(), blame.shows);
    // The lanes of the log have colors that are apart in every theme.
    let of_authors = LANES.map(|role| look.color(role));
    // The rows are made again when the lines of the base are others.
    let version = (
        (count, tab.version, base_lines.version()),
        (shows.has_revision, shows.has_date),
        (shows.name as u8, shows.colors as u8, look.dark),
    );
    let words = move |_: &State, at: usize| {
        let (at, part) = shown.line_at(at);
        let of = base_lines.at(at).filter(|_| part == 0);
        let Some(commit) = of.and_then(|line| blamed.at(line)) else {
            return el().w(width).h(line).a11y_hidden();
        };
        let revision = commit.revision.clone();
        let of_the_menu = revision.clone();
        let style = TextStyle {
            weight: if commit.newness >= 1. {
                700.
            } else {
                style.weight
            },
            ..style
        };
        let shown = row()
            .key(line_key(at))
            .w(width)
            .h(line)
            .px(PAD)
            .center_y()
            .fill(match shows.colors {
                Colors::Order => ground.alpha(OLDEST + (NEWEST - OLDEST) * commit.newness),
                Colors::Author => of_authors[commit.by % of_authors.len()].alpha(OF_AN_AUTHOR),
                Colors::Nothing => Color::TRANSPARENT,
            })
            .role("button")
            .label(t!("editor.blame.line", line = at + 1, by = commit.inline()).into_owned())
            .help(commit.tooltip())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| show_the_commit(s, id, &revision))
            .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                enter_tab(&mut s.editor, id);
                let lines = lines(s, id, &of_the_menu);
                s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
            })
            .child(text(commit.short(shows)).font(style).color(color).nowrap());
        // The key of the row itself is the list's.
        row().w(width).h(line).child(shown)
    };
    let lines = rune::col()
        .key(format!("editor-blame-lines-{id}"))
        .w(width)
        .pt(PAD_Y)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            |_: &State, at| format!("blame-{at}").into(),
            words,
        )
        .virtual_rows_version(&version);
    let column = el()
        .key(column_key(id))
        .pin(Some(left), Some(0.), None, None)
        .w(width)
        .h(2. * PAD_Y + count as f32 * line)
        .child(lines);
    Some(column)
}

/// What an item of the menu of a line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// Shows the commit of a tab, as a press on the line does.
    Show(u64, String),
    Copy(String),
    /// Runs a command of the provider about the file of a tab, and about a revision when the command is about one.
    Run(u64, &'static str, Option<String>),
}

/// The menu of a line of the column (GT-128).
fn lines(s: &State, id: u64, revision: &str) -> Vec<Line> {
    let item = |title: String, act: Act| {
        Line::Item(Item {
            title,
            is_checked: false,
            act,
        })
    };
    let mut lines = vec![
        item(
            t!("editor.blame.show_commit").into_owned(),
            Act::Blame(Button::Show(id, revision.to_owned())),
        ),
        item(
            t!("editor.blame.copy_revision").into_owned(),
            Act::Blame(Button::Copy(revision.to_owned())),
        ),
    ];
    // What only a provider that has these commands can do.
    let of_the_provider = [
        (DIFF, t!("editor.blame.diff"), true),
        (OPEN_ISSUE, t!("editor.blame.open_issue"), true),
        (OPEN_PAGE, t!("editor.blame.view_in_browser"), true),
        (PREVIOUS, t!("editor.blame.previous"), true),
        (HIDE, t!("editor.blame.hide"), true),
        (RESTORE, t!("editor.blame.restore"), false),
    ];
    let has = |command: &str| {
        let project = s.project.as_ref();
        project.is_some_and(|project| {
            let catalog = project.runner.catalog();
            catalog.check(command, &ContextKeys::default()).is_ok()
        })
    };
    for (command, title, is_of_the_line) in of_the_provider {
        if has(command) {
            let revision = is_of_the_line.then(|| revision.to_owned());
            let act = Act::Blame(Button::Run(id, command, revision));
            lines.push(item(title.into_owned(), act));
        }
    }
    lines.push(Line::Separator);
    lines.extend(shows::lines(s));
    lines.push(Line::Separator);
    lines.push(item(
        t!("editor.blame.close").into_owned(),
        Act::Command(ANNOTATE),
    ));
    lines
}

pub(in crate::editor) fn press(s: &mut State, button: Button, tx: &mut Tx) {
    match button {
        Button::Show(id, revision) => show_the_commit(s, id, &revision),
        Button::Copy(revision) => tx.copy(revision),
        Button::Run(id, command, revision) => {
            let (Some(project), Some(tab)) = (&s.project, s.editor.tab(id)) else {
                return;
            };
            let args = revision.map_or_else(Vec::new, |revision| {
                vec![
                    Argument::new("path", tab.name.as_str()),
                    Argument::new("revision", revision),
                ]
            });
            project.runner.run_with(command, args);
        }
    }
}
