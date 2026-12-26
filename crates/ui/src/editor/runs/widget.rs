//! The runs at the right of the title bar (R1, RN-01, UI-15, docs/decisions/0201): the selected one, Run and Debug for it, Stop
//! while something runs, and what else can be done with it. The menus are the ones of the title bar.

use rune::{El, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::icons::{ActionIcon, Icon},
    run_configurations::{Configuration, Kind},
};
use webcyclone_view_api::UI_TEXT_SIZE;

use super::{
    desk,
    launch::{Launch, Phase},
    plugin::{self, Parts},
    start,
};
use crate::{
    editor::test_runs::runs::How,
    icons::{self, Picture},
    menus::{Item, Line},
    palettes,
    shell::title_menu,
    surface::CONTROL_RADIUS,
    window::State,
};

/// The keys of the widget, for the tests and the scenarios.
pub const WIDGET: &str = "runs";
pub const SELECTED: &str = "runs-selected";
pub const RUN: &str = "runs-run";
pub const DEBUG: &str = "runs-debug";
pub const STOP: &str = "runs-stop";
pub const MORE: &str = "runs-more";

/// The names of the items of the menus; a name of a run stands behind the ones that end with a colon.
const CURRENT_FILE: &str = "runs-current-file";
const SELECT: &str = "runs-select:";
const FOLDER: &str = "runs-folder:";
const COVER: &str = "runs-cover";
const SAVE: &str = "runs-save";
const DELETE: &str = "runs-delete";
const END: &str = "runs-end:";
const END_ALL: &str = "runs-end-all";

const HEIGHT: f32 = 26.;
const ICON: f32 = 16.;
/// A longer name is cut.
const LONGEST_NAME: f32 = 200.;

/// The picture of a run by its kind.
pub fn icon_of(kind: &Kind) -> Icon {
    match kind {
        Kind::Node { file, .. } => Icon::File(file.clone()),
        Kind::Npm { .. } => Icon::Action(ActionIcon::Package),
        Kind::Tests(_) => Icon::Action(ActionIcon::Run),
        Kind::Command { .. } => Icon::Action(ActionIcon::Terminal),
        Kind::Compound { .. } => Icon::File(icons::OF_A_COMPOUND.into()),
    }
}

pub fn picture_of(kind: &Kind) -> Picture {
    icons::picture(&icon_of(kind))
}

/// What the program of a run does now, beside its name.
fn state_of(launch: Option<&Launch>) -> Option<String> {
    let words = match launch?.phase {
        Phase::Starting => t!("editor.runs.states.starting"),
        Phase::Running => t!("editor.runs.states.running"),
        Phase::Over(_) => return None,
    };
    Some(words.into_owned())
}

/// The widget; `None`: the project has none.
pub fn view(s: &State) -> Option<El> {
    let parts = &s.project.as_ref()?.runs;
    let look = &s.look;
    let held = parts.runs.lock();
    let selected = held.list.selected();
    let launches = parts.launches.lock();
    let running = launches.running().count();
    let name = match selected {
        Some(run) => run.name.clone(),
        None => t!("editor.runs.current_file").into_owned(),
    };
    let state = selected.and_then(|run| state_of(launches.of(&run.name)));
    // A temporary run is paler (RN-07).
    let color = match selected.is_some_and(|run| run.is_temporary) {
        true => look.muted(),
        false => look.text(),
    };
    let picture = match selected {
        Some(run) => picture_of(&run.kind),
        None => icons::picture(&Icon::Action(ActionIcon::Script)),
    };
    let label = match &state {
        Some(state) => format!("{name}, {state}"),
        None => name.clone(),
    };
    let chosen = row()
        .key(SELECTED)
        .role("button")
        .label(label)
        .help(t!("editor.runs.select").into_owned())
        .h(HEIGHT)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .child(picture.element(look.dark, ICON, None).a11y_hidden())
        .child(
            text(name)
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(color)
                .max_w(LONGEST_NAME)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            icons::chevron(true)
                .element(look.dark, 12., Some(look.muted()))
                .a11y_hidden(),
        )
        .on_press(|s: &mut State, tx: &mut Tx| {
            let lines = of_the_runs(s);
            title_menu::open_under(s, lines, SELECTED, tx);
        });
    let run = icons::picture(&Icon::Action(ActionIcon::Run));
    let stop = icons::picture(&Icon::Action(ActionIcon::Stop));
    let mut widget = row()
        .key(WIDGET)
        .role("group")
        .label(t!("editor.runs.title").into_owned())
        .gap(2.)
        .center_y()
        .child(chosen)
        .child(button(s, RUN, run, plugin::RUN))
        .child(button(s, DEBUG, icons::debug(), plugin::DEBUG));
    if running > 0 {
        let title = t!("editor.runs.stop", count = running).into_owned();
        let stop = plain(s, STOP, stop, title.clone()).help(title);
        widget = widget.child(stop.on_press(|s: &mut State, tx: &mut Tx| {
            let lines = of_the_running(s);
            // With one there is nothing to choose.
            match lines.len() {
                0 | 1 => run_command(s, plugin::STOP, tx),
                _ => title_menu::open_under(s, lines, STOP, tx),
            }
        }));
    }
    let title = t!("editor.runs.more").into_owned();
    let more = icons::more();
    let more = plain(s, MORE, more, title.clone()).help(title);
    Some(widget.child(more.on_press(|s: &mut State, tx: &mut Tx| {
        let lines = of_the_selected(s);
        title_menu::open_under(s, lines, MORE, tx);
    })))
}

fn plain(s: &State, key: &'static str, picture: Picture, title: String) -> El {
    el().key(key)
        .size(HEIGHT, HEIGHT)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(s.look.button_hover())
        .role("button")
        .label(title)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .child(picture.element(s.look.dark, ICON, None).a11y_hidden())
}

/// A button of a command, with its keys in the words over it.
fn button(s: &State, key: &'static str, picture: Picture, command: &'static str) -> El {
    let title = match command {
        plugin::DEBUG => t!("editor.runs.commands.debug"),
        _ => t!("editor.runs.commands.run"),
    }
    .into_owned();
    let keys = s.project.as_ref().and_then(|project| {
        let keymap = project.keymap.keymap();
        keymap.shortcuts(command).first().cloned()
    });
    let help = crate::shell::stripes::tooltip_text(&title, keys.as_ref());
    plain(s, key, picture, title)
        .help(help)
        .on_press(move |s: &mut State, tx: &mut Tx| run_command(s, command, tx))
}

fn run_command(s: &mut State, command: &str, tx: &mut Tx) {
    let context = palettes::place_keys(s, tx);
    palettes::run_bound(s, command, &context, tx);
}

fn parts(s: &State) -> Option<Parts> {
    s.project.as_ref().map(|project| project.runs.clone())
}

/// The runs to choose from: the file in front, the ones of no folder, the folders, the temporary ones.
fn of_the_runs(s: &State) -> Vec<Line> {
    let Some(parts) = parts(s) else {
        return Vec::new();
    };
    let held = parts.runs.lock();
    let launches = parts.launches.lock();
    let list = &held.list;
    let line = |run: &Configuration| {
        Line::Item(Item {
            is_checked: Some(list.selected.as_deref() == Some(run.name.as_str())),
            detail: state_of(launches.of(&run.name)),
            ..Item::new(format!("{SELECT}{}", run.name), run.name.clone())
        })
    };
    let mut lines = vec![Line::Item(Item {
        is_checked: Some(list.selected().is_none()),
        ..Item::new(CURRENT_FILE, t!("editor.runs.current_file"))
    })];
    let own = list.all.iter().filter(|run| !run.is_temporary);
    let own: Vec<&Configuration> = own.collect();
    let mut folders: Vec<&str> = own.iter().map(|run| run.folder.as_str()).collect();
    folders.retain(|folder| !folder.is_empty());
    folders.sort_unstable();
    folders.dedup();
    if !own.is_empty() {
        lines.push(Line::Separator);
    }
    let without = own.iter().filter(|run| run.folder.is_empty());
    lines.extend(without.map(|run| line(run)));
    lines.extend(folders.into_iter().map(|folder| {
        Line::Submenu {
            name: format!("{FOLDER}{folder}"),
            title: folder.to_owned(),
            lines: own
                .iter()
                .filter(|run| run.folder == folder)
                .map(|run| line(run))
                .collect(),
        }
    }));
    let temporary: Vec<Line> = list
        .all
        .iter()
        .filter(|run| run.is_temporary)
        .map(line)
        .collect();
    if !temporary.is_empty() {
        lines.push(Line::Separator);
        lines.extend(temporary);
    }
    lines.push(Line::Separator);
    lines.push(Line::Item(Item::new(
        plugin::EDIT,
        t!("editor.runs.commands.edit"),
    )));
    lines
}

/// What goes on, the last start first, when there is more than one.
fn of_the_running(s: &State) -> Vec<Line> {
    let Some(parts) = parts(s) else {
        return Vec::new();
    };
    let launches = parts.launches.lock();
    let mut lines: Vec<Line> = launches
        .running()
        .map(|launch| {
            Line::Item(Item::new(
                format!("{END}{}", launch.id),
                launch.name.clone(),
            ))
        })
        .collect();
    if lines.len() > 1 {
        lines.push(Line::Separator);
        lines.push(Line::Item(Item::new(END_ALL, t!("editor.runs.stop_all"))));
    }
    lines
}

/// What else is done with the selected run.
fn of_the_selected(s: &State) -> Vec<Line> {
    let Some(parts) = parts(s) else {
        return Vec::new();
    };
    let held = parts.runs.lock();
    let selected = held.list.selected();
    let item = |name: &str, title: std::borrow::Cow<'_, str>, is_available: bool| {
        Line::Item(Item {
            is_available,
            ..Item::new(name, title)
        })
    };
    let has_tests = selected.is_some_and(|run| matches!(run.kind, Kind::Tests(_)));
    let is_temporary = selected.is_some_and(|run| run.is_temporary);
    // A file of WebStorm would bring it back.
    let is_ours = selected.is_some_and(|run| !run.is_of_webstorm);
    vec![
        item(COVER, t!("editor.runs.cover"), has_tests),
        Line::Separator,
        item(plugin::EDIT, t!("editor.runs.commands.edit"), true),
        item(SAVE, t!("editor.runs.save"), is_temporary),
        item(DELETE, t!("editor.runs.delete"), is_ours),
    ]
}

/// An item of one of the menus was chosen. Whether it is one of them.
pub fn chose(s: &mut State, item: &str) -> bool {
    let Some(parts) = parts(s) else {
        return false;
    };
    let selected = parts
        .runs
        .lock()
        .list
        .selected()
        .map(|run| run.name.clone());
    if let Some(name) = item.strip_prefix(SELECT) {
        let name = name.to_owned();
        parts.runs.change(|list| list.selected = Some(name));
        return true;
    }
    if let Some(id) = item.strip_prefix(END) {
        if let (Ok(id), Some(desk)) = (id.parse(), desk(s)) {
            desk.stop(id);
        }
        return true;
    }
    match (item, selected) {
        (CURRENT_FILE, _) => parts.runs.change(|list| list.selected = None),
        (END_ALL, _) => {
            // The list is free again before the first one is stopped.
            let running: Vec<u64> = {
                let launches = parts.launches.lock();
                launches.running().map(|launch| launch.id).collect()
            };
            if let Some(desk) = desk(s) {
                running.into_iter().for_each(|id| desk.stop(id));
            }
        }
        (COVER, Some(name)) => start(s, &name, How::Cover),
        (SAVE, Some(name)) => parts.runs.change(|list| {
            let run = list.all.iter_mut().find(|run| run.name == name);
            run.into_iter().for_each(|run| run.is_temporary = false);
        }),
        (DELETE, Some(name)) => parts.runs.change(|list| list.remove(&name)),
        _ => return false,
    }
    true
}
