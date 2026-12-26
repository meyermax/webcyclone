//! What an arrow before a line starts (R2, R4, RN-25, docs/decisions/0201), a test (`test_runs::margin`) or a script of a
//! `package.json`, whose arrows are here, or a whole script of the shell, with one before its first line (L25): a press runs
//! it, the right button has the rest.

use std::{ops::RangeInclusive, rc::Rc};

use rune::{Cursor, El, PointerPress, TextStyle, Tx, el, text};
use rust_i18n::t;
use webcyclone_core::{
    api::icons::{ActionIcon, Icon},
    run_configurations::{Configuration, Kind},
    test_runs::State as Went,
};
use webcyclone_view_api::Look;

use super::{
    code,
    launch::{Launch, Phase},
};
use crate::{
    editor::{
        Tab,
        code_view::{
            menu::{Act, Item, Line, Menu, Place},
            rows::Rows,
        },
        run_marks::lines_of,
        shell::plugin as shell,
        splits::view::enter_tab,
        test_runs::{
            margin::{look_of, said},
            runs::How,
        },
        view::PAD_Y,
        words,
    },
    icons,
    window::State,
};

/// The width of the place of the arrows.
pub(in crate::editor) const LANE: f32 = 16.;
const PICTURE: f32 = 14.;
const SIGN: TextStyle = TextStyle::new(9., 700.);

/// The key of the arrow of a line.
pub fn mark_key(line: usize) -> String {
    format!("run-arrow-{}", line + 1)
}

/// What the window keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The scripts of a `package.json`, each with its line from zero, or the file itself.
    scripts: Rc<Vec<(usize, String)>>,
    /// The version of the text that they are of.
    version: Option<u32>,
}

impl InTab {
    /// Whether the text has a place for the arrows.
    pub(in crate::editor) fn has_marks(&self) -> bool {
        !self.scripts.is_empty()
    }
}

/// What a press on an arrow or on an item of its menu does with the run of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub tab: u64,
    /// From zero.
    pub line: usize,
    pub does: Does,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Start(How),
    /// Opens it in Run/Debug Configurations.
    Modify,
}

impl Does {
    /// Whether it can be done with such a run: only tests are measured, and nothing debugs a script of the shell.
    pub fn fits(self, kind: &Kind) -> bool {
        match self {
            Self::Start(How::Cover) => matches!(kind, Kind::Tests(_)),
            Self::Start(How::Debug) => !matches!(kind, Kind::Command { .. }),
            Self::Start(How::Run) | Self::Modify => true,
        }
    }

    /// What an item that does it with a run says.
    pub fn title(self, name: &str) -> String {
        match self {
            Self::Start(How::Run) => t!("editor.runs.menu.run", name = name),
            Self::Start(How::Debug) => t!("editor.runs.menu.debug", name = name),
            Self::Start(How::Cover) => t!("editor.runs.menu.cover", name = name),
            Self::Modify => t!("editor.runs.commands.modify"),
        }
        .into_owned()
    }
}

fn run_of(s: &State, tab: u64, line: usize) -> Option<Configuration> {
    let tab = s.editor.tab(tab)?;
    code::at_a_line(tab, line, false)
}

pub fn press(s: &mut State, button: Button) {
    if let Some(run) = run_of(s, button.tab, button.line) {
        super::does(s, run, button.does);
    }
}

/// Finds the scripts of the texts that changed. Whether there is something new.
pub(super) fn follow(tabs: &mut [Tab]) -> bool {
    let mut is_news = false;
    for tab in tabs {
        let own = &mut tab.parts.runs;
        let is_of_the_shell = tab.language == shell::LANGUAGE;
        let has_scripts = code::is_a_manifest(&tab.name) || is_of_the_shell;
        if !has_scripts || own.version == Some(tab.version) {
            continue;
        }
        own.version = Some(tab.version);
        let scripts: Vec<_> = match is_of_the_shell {
            // The settings of a shell, such as `.bashrc`, are no file that runs.
            true => {
                let run = code::of_a_file(&tab.name).into_iter();
                run.map(|run| (0, run.name)).collect()
            }
            false => {
                let scripts = code::scripts(&tab.snapshot);
                let lines = lines_of(&tab.snapshot, scripts.iter().map(|script| script.at.start));
                let names = scripts.into_iter().map(|script| script.name);
                lines.into_iter().zip(names).collect()
            }
        };
        is_news |= *own.scripts != scripts;
        own.scripts = Rc::new(scripts);
    }
    is_news
}

/// How a start went, in the words of the tests.
fn how_it_went(launch: &Launch) -> Went {
    match launch.phase {
        Phase::Starting | Phase::Running => Went::Running,
        Phase::Over(_) if launch.is_stopped => Went::Stopped,
        Phase::Over(Some(0)) => Went::Passed,
        Phase::Over(_) => Went::Failed,
    }
}

/// Where the arrows go: the left edge of their place, the height of a line and of the viewport.
pub(in crate::editor) struct Lane {
    pub left: f32,
    pub line: f32,
    pub height: f32,
}

/// The lines in sight, from the first to the last one.
pub(in crate::editor) fn in_sight(tab: &Tab, rows: &Rows, lane: &Lane) -> RangeInclusive<usize> {
    let in_sight = words::rows_in_sight(tab, rows, lane.line, lane.height);
    rows.line_at(in_sight.start).0..=rows.line_at(in_sight.end).0
}

/// The arrow before a line of a tab, with the color and the sign of how `name` went the last time.
pub(in crate::editor) fn arrow(
    tab: u64,
    rows: &Rows,
    look: &Look,
    lane: &Lane,
    line: usize,
    state: Option<Went>,
    name: &str,
) -> El {
    let (color, sign) = look_of(state, look);
    let says = match state {
        Some(state) => t!("editor.runs.marks.again", name = name, state = said(state)),
        None => t!("editor.runs.menu.run", name = name),
    }
    .into_owned();
    let top = PAD_Y + rows.of(line) as f32 * lane.line + (lane.line - LANE) / 2.;
    let picture = icons::picture(&Icon::Action(ActionIcon::Run));
    let sign = text(sign).font(SIGN).color(color);
    el().key(mark_key(line))
        .pin(Some(lane.left), Some(top), None, None)
        .size(LANE, LANE)
        .role("button")
        .label(says.clone())
        .help(says)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| {
            enter_tab(&mut s.editor, tab);
            let does = Does::Start(How::Run);
            press(s, Button { tab, line, does });
        })
        .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
            enter_tab(&mut s.editor, tab);
            open_the_menu(s, at, tab, line);
        })
        .child(
            picture
                .element(look.dark, PICTURE, Some(color))
                .a11y_hidden(),
        )
        .child(
            el().pin(None, None, Some(0.), Some(-2.))
                .child(sign)
                .a11y_hidden(),
        )
}

/// The arrows of the scripts in sight.
pub(in crate::editor) fn view(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    lane: &Lane,
) -> Vec<El> {
    let own = &tab.parts.runs;
    let Some(project) = s.project.as_ref().filter(|_| own.has_marks()) else {
        return Vec::new();
    };
    let in_sight = in_sight(tab, rows, lane);
    let launches = project.runs.launches.lock();
    let mut before = None;
    let seen = own.scripts.iter().filter(|(line, _)| {
        // Two scripts of one line have one arrow: the one of the first of them.
        in_sight.contains(line) && !rows.is_hidden(*line) && before.replace(*line) != Some(*line)
    });
    let marks = seen.map(|(line, name)| {
        let run = match code::is_a_manifest(&tab.name) {
            true => Some(code::of_a_script(&tab.name, name)),
            false => code::of_a_file(&tab.name),
        };
        let last = launches.all().iter().rev().find(|launch| {
            run.as_ref().is_some_and(|run| {
                // Whatever the person added to it, it is this script.
                let own = code::script_of(&launch.run.kind);
                launch.run.kind == run.kind || own.is_some() && own == code::script_of(&run.kind)
            })
        });
        let state = last.map(how_it_went);
        arrow(tab.id, rows, look, lane, *line, state, name)
    });
    marks.collect()
}

/// Opens the menu of the arrow of a line at the pointer.
fn open_the_menu(s: &mut State, at: PointerPress, tab: u64, line: usize) {
    let Some(run) = run_of(s, tab, line) else {
        return;
    };
    let item = |does: Does| {
        Line::Item(Item {
            title: does.title(&run.name),
            is_checked: false,
            act: Act::Runs(Button { tab, line, does }),
        })
    };
    let ways = [How::Run, How::Debug, How::Cover].map(Does::Start);
    let ways = ways.into_iter().filter(|does| does.fits(&run.kind));
    let mut lines: Vec<Line> = ways.map(item).collect();
    lines.extend([Line::Separator, item(Does::Modify)]);
    s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
}
