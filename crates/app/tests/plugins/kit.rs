//! What the tests of the plugins share: the folders they are installed from, and what the window shows of them.

use std::{path::Path, rc::Rc, sync::Arc, time::Duration};

use rune::{Color, PaintCommand};
use webcyclone_plugin_host::lifecycle::{GrantAsked, PluginState, PluginStatus};
use webcyclone_ui::{
    shell::{is_tool_window_open, stripes},
    testing,
    tool_windows::content_key,
};

pub use crate::agents::support::{Profile, Running, Starting};

/// The plugin of the tests with every contribution.
pub const BOARD: &str = "acme.board";
pub const TASKS: &str = "acme.board.tasks";
pub const SIZES: &str = "acme.board.sizes";

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => drop(std::fs::copy(entry.path(), &target).unwrap()),
        }
    }
}

/// Puts a plugin of the tests or an example of the SDK into the folder `plugins`.
pub fn install(plugins: &Path, id: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let of_the_tests = here.join("tests/fixtures/plugins").join(id);
    let from = match of_the_tests.is_dir() {
        true => of_the_tests,
        false => here.join("../../plugins/examples").join(id),
    };
    copy_folder(&from, &plugins.join(id));
}

/// Writes a plugin of one file of code.
pub fn write(plugins: &Path, id: &str, manifest: &str, strings: &str, main: &str) {
    let folder = plugins.join(id);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
    std::fs::write(folder.join("strings/en.toml"), strings).unwrap();
    std::fs::write(folder.join("src/main.ts"), main).unwrap();
}

/// The program over the files of the profile; the plugins have what they ask for, as if a person had allowed it.
pub fn start(profile: &Rc<Profile>) -> Running {
    start_with(profile, |_| {})
}

pub fn start_with(profile: &Rc<Profile>, change: impl FnOnce(&mut Starting)) -> Running {
    let mut startup = profile.startup();
    startup.plugins.decision = Some(Arc::new(GrantAsked));
    change(&mut startup);
    profile.start_with(startup)
}

/// The program with one plugin, registered: its contributions are there, none of its code has run.
pub fn with_plugin(id: &str) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    install(&profile.plugins(), id);
    let running = start(&profile);
    registered(&running, &[id]);
    (profile, running)
}

pub fn registered(running: &Running, ids: &[&str]) {
    running.until("the plugins are registered", |running| {
        ids.iter()
            .all(|id| state(running, id) == Some(PluginState::Registered))
    });
    running.settle();
}

pub fn status(running: &Running, id: &str) -> Option<PluginStatus> {
    let mut statuses = running.app.plugins.statuses().into_iter();
    statuses.rfind(|status| status.id == id)
}

pub fn state(running: &Running, id: &str) -> Option<PluginState> {
    Some(status(running, id)?.state)
}

/// What the notifications said, the first one first.
pub fn said(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.history("en").into_iter();
    shown.map(|shown| shown.text).rev().collect()
}

/// The words of a role in a tool window: `status`, `alert`.
pub fn words(running: &Running, window: &str, role: &str) -> Vec<String> {
    let seen = running.seen();
    let content = seen.under(&content_key(window)).unwrap_or_default();
    let of_the_role = content.iter().filter(|element| element.role == role);
    of_the_role
        .filter_map(|element| element.name.clone().or(element.text.clone()))
        .collect()
}

pub fn has_said(running: &Running, text: &str) -> bool {
    said(running).iter().any(|said| said == text)
}

/// The titles of Find Action.
pub fn actions(running: &Running) -> Vec<String> {
    let catalog = running.app.runner.catalog();
    let actions = catalog.actions(&running.context(), "en").into_iter();
    actions.map(|action| action.title).collect()
}

/// The texts of the items of the status bar.
pub fn status_items(running: &Running) -> Vec<String> {
    let items = running.app.services.status_items.items("en").into_iter();
    items.map(|item| item.text).collect()
}

/// The person presses the button of a tool window at the edge of the window.
pub fn press_button(running: &Running, window: &str) {
    running.click(&stripes::button_key(window));
}

pub fn is_open(running: &Running, window: &str) -> bool {
    is_tool_window_open(&running.rt.borrow().state, window) == Some(true)
}

pub fn has_focus(running: &Running, window: &str) -> bool {
    running.rt.borrow().state.shell.places.has_focus(window)
}

/// The rows of a tree or a list as the window draws them.
pub fn rows(running: &Running, window: &str) -> Vec<String> {
    match is_open(running, window) {
        true => ["treeitem", "listitem"]
            .into_iter()
            .flat_map(|role| running.drawn(window, role))
            // The selected one has a mark there.
            .map(|row| row.trim_end_matches('*').to_owned())
            .collect(),
        false => Vec::new(),
    }
}

pub fn until_rows(running: &Running, window: &str, expected: &[&str]) {
    running.until(&format!("the rows {expected:?}"), |running| {
        rows(running, window) == expected
    });
}

/// The icons that are painted in the element with a key: what each is, its side and its color.
pub fn icons(running: &Running, key: &str) -> Vec<(String, f32, Option<Color>)> {
    let mut rt = running.rt.borrow_mut();
    let painted = rt.frame_snapshot(0.);
    let elements = rt.elements();
    let is_it = |at: &usize| elements[*at].key.as_deref() == Some(key) && !elements[*at].exiting;
    let Some(of) = (0..elements.len()).find(is_it) else {
        return Vec::new();
    };
    let (own, inside) = (&elements[of].path, format!("{}/", elements[of].path));
    let commands = painted.snapshot.commands.into_iter();
    let icons = commands.filter_map(|command| match command {
        PaintCommand::Icon {
            element_index: Some(at),
            rect,
            name,
            tint,
            ..
        } if elements[at].path == *own || elements[at].path.starts_with(&inside) => {
            Some((name.into_owned(), rect[2], tint))
        }
        _ => None,
    });
    icons.collect()
}

/// What a screen reader says of the element.
pub fn name_of(running: &Running, key: &str) -> Option<String> {
    let rt = running.rt.borrow();
    let mut elements = rt.elements().into_iter();
    let element = elements.find(|element| element.key.as_deref() == Some(key))?;
    element.accessible_name
}

/// Whether the tooltip of the element is `tooltip` once the pointer rests on it.
pub fn has_tooltip(running: &Running, key: &str, tooltip: &str) -> bool {
    let words = testing::words_under_pointer(&mut running.rt.borrow_mut(), key);
    words.iter().any(|words| words == tooltip)
}

/// The rows of the palette that is open, each with what stands beside its name.
pub fn found(running: &Running) -> Vec<(String, Option<String>)> {
    let rt = running.rt.borrow();
    let rows = rt.state.palettes.open.iter().flat_map(|it| &it.rows);
    rows.map(|row| (row.label.clone(), row.detail.clone()))
        .collect()
}

/// The person types into Find Action and runs the action of exactly this name.
pub fn run_from_find_action(running: &Running, title: &str) {
    running.execute_by_person(webcyclone_ui::plugin::FIND_ACTION, Vec::new());
    running.type_text(title);
    running.until("the action is found", |running| {
        found(running).iter().any(|(label, _)| label == title)
    });
    let index = found(running).iter().position(|(label, _)| label == title);
    choose(running, index.unwrap());
}

/// The person presses a row of the palette that is open.
pub fn choose(running: &Running, index: usize) {
    running.click(&format!("palette-row-{index}"));
}

/// Opens the menu of the right button on an element.
pub fn right_click(running: &Running, key: &str) {
    let mut rt = running.rt.borrow_mut();
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    drop(rt);
    running.settle();
}

/// Presses keys as a keymap writes them, Space and Tab among them.
pub fn press(running: &Running, keys: &str) {
    testing::press_keys(&mut running.rt.borrow_mut(), keys);
    running.settle();
}

/// What comes in with a movement is in its place: a press lands where the element is.
pub fn until_still(running: &Running, key: &str) {
    running.until(&format!("{key} stands still"), |running| {
        let rt = running.rt.borrow();
        let mut elements = rt.elements().into_iter();
        let element = elements.find(|it| it.key.as_deref() == Some(key) && !it.exiting);
        element.is_some_and(|it| {
            let mut sides = it.rect.iter().zip(it.target);
            it.opacity > 0.99 && sides.all(|(now, then)| (now - then).abs() < 0.5)
        })
    });
}

/// Lets real time pass with the window alive: for what must not happen.
pub fn wait(running: &Running, time: Duration) {
    let end = std::time::Instant::now() + time;
    while std::time::Instant::now() < end {
        running.settle();
    }
}
