//! Where the indentation of a file comes from (U39, NV-186, UI-84): `.editorconfig`, the text of the file, the settings or
//! the person. The item of the status bar says it, its list turns the first two off and on, opens the file
//! `.editorconfig` that says it and the page of the settings. What is turned, and what `.editorconfig` says when it is another
//! one on the disk (ED-4, docs/decisions/0024), holds for the open files at once, but not for one whose indentation the person
//! chose.

use async_channel::{Receiver, Sender};
use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    ProjectChanges,
    api::{commands::Argument, settings::Settings as _, values::Value},
    documents::editorconfig::{DEFAULT_INDENTATION, EditorConfigs, Properties},
};

use crate::{
    bell::Bell,
    editor::{
        Editor, Tab,
        code_view::settings::{self, is_on},
        kinds::{
            indents::{Said, detect},
            settings::{DETECTS, SIZE, WITH_TABS, indentation_of},
        },
        plugin::{OPEN_FILE, PATH},
        source::saving::EDITORCONFIG,
    },
    menus::{Item, Line},
    settings_window::{self, pages::Page},
    window::State,
};

/// The page of the settings with the indentation.
pub const CONFIGURE: &str = "editor.configure-indents";
/// The nearest `.editorconfig` that says the indentation of the file in front.
pub const OPEN: &str = "editor.open-editorconfig";
pub const TOGGLE_EDITORCONFIG: &str = "editor.toggle-editorconfig";
pub const TOGGLE_DETECTION: &str = "editor.toggle-indent-detection";

/// The commands and their titles.
pub(super) const COMMANDS: [(&str, &str); 4] = [
    (CONFIGURE, "editor.status.commands.configure_indents"),
    (OPEN, "editor.status.commands.open_editorconfig"),
    (
        TOGGLE_EDITORCONFIG,
        "editor.status.commands.toggle_editorconfig",
    ),
    (
        TOGGLE_DETECTION,
        "editor.status.commands.toggle_indent_detection",
    ),
];

/// The commands that turn a setting.
pub(crate) const SWITCHES: [(&str, &str); 2] = [
    (TOGGLE_EDITORCONFIG, EDITORCONFIG),
    (TOGGLE_DETECTION, DETECTS),
];

const IN_THE_SETTINGS: Page = Page::Own("code-style");

/// What says the indentation of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    #[default]
    Settings,
    Text,
    EditorConfig,
    Person,
}

impl From {
    /// `from .editorconfig`, beside the indentation of the file in the list.
    pub(crate) fn name(self) -> String {
        let name = match self {
            Self::Settings => t!("editor.status.indents.from_the_settings"),
            Self::Text => t!("editor.status.indents.from_the_text"),
            Self::EditorConfig => t!("editor.status.indents.from_editorconfig"),
            Self::Person => t!("editor.status.indents.chosen"),
        };
        name.into_owned()
    }
}

/// What the window keeps.
pub struct Window {
    /// The settings of the indentation, as the open files follow them.
    followed: Option<[Option<Value>; 4]>,
    /// The last reading of the files `.editorconfig`: what an older one says comes too late.
    reading: u64,
    came: (Sender<Came>, Receiver<Came>),
}

impl Default for Window {
    fn default() -> Self {
        Self {
            followed: None,
            reading: 0,
            came: async_channel::unbounded(),
        }
    }
}

/// What `.editorconfig` says of an open file: the number of the reading, the tab.
type Came = (u64, u64, Properties);

const FILE: &str = ".editorconfig";

/// What says the indentation of a tab, with what it says.
fn said(editor: &Editor, tab: &Tab) -> (From, Said) {
    let properties = tab.parts.source.properties;
    let detects = editor
        .link
        .as_ref()
        .is_none_or(|link| is_on(&link.settings, DETECTS));
    let detected = detect(&tab.snapshot, DEFAULT_INDENTATION.size);
    let is_of_the_file = properties.indent_style.is_some()
        || properties.indent_size.is_some()
        || properties.tab_width.is_some();
    let from = match detected.is_some() && detects {
        _ if is_of_the_file => From::EditorConfig,
        true => From::Text,
        false => From::Settings,
    };
    let said = Said {
        properties,
        detected,
    };
    (from, said)
}

/// The tab of a file was made: its indentation is the one of [`said`].
pub(in crate::editor) fn opened(editor: &mut Editor, id: u64) {
    let Some(from) = editor.tab(id).map(|tab| said(editor, tab).0) else {
        return;
    };
    if let Some(tab) = editor.tab_mut(id) {
        tab.parts.status.from = from;
    }
}

/// The indentation of a tab is what is said of it now, unless the person chose it.
fn follow(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab(id) else {
        return;
    };
    if tab.parts.status.from == From::Person {
        return;
    }
    let (from, said) = said(editor, tab);
    let indentation = indentation_of(editor, said);
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return;
    };
    tab.parts.status.from = from;
    if tab.indentation != indentation {
        tab.indentation = indentation;
        tab.publish(&link.store);
    }
    editor.dirty = true;
}

/// The open files follow the settings of the indentation, and hear what `.editorconfig` says when it counts again.
pub(super) fn poll(editor: &mut Editor, bell: &Bell) -> bool {
    let mut is_new = false;
    while let Ok((reading, id, properties)) = editor.parts.status.indents.came.1.try_recv() {
        if reading != editor.parts.status.indents.reading {
            continue;
        }
        let tab = editor.tab_mut(id);
        let tab = tab.filter(|tab| tab.parts.source.properties != properties);
        if let Some(tab) = tab {
            tab.parts.source.properties = properties;
            follow(editor, id);
            is_new = true;
        }
    }
    let Some(link) = &editor.link else {
        return is_new;
    };
    let now =
        [EDITORCONFIG, DETECTS, SIZE, WITH_TABS].map(|key| link.settings.get(key.into()).ok());
    let before = editor.parts.status.indents.followed.replace(now.clone());
    let Some(before) = before.filter(|before| *before != now) else {
        return is_new;
    };
    if before[0] != now[0] {
        read_again(editor, bell);
    }
    let ids: Vec<u64> = editor.tabs.iter().map(|tab| tab.id).collect();
    for id in ids {
        follow(editor, id);
    }
    true
}

/// The disk is another one: the open files hear what `.editorconfig` says now, also when it came or went, or when nobody knows
/// what changed.
pub(in crate::editor) fn look_at_the_disk(
    editor: &mut Editor,
    changes: &ProjectChanges,
    bell: &Bell,
) {
    let mut files = changes.files.iter();
    let is_said = files.any(|file| file.path.rsplit('/').next() == Some(FILE));
    let may_be = changes.everything || changes.begins.is_some() || !changes.rescan.is_empty();
    if (is_said || may_be) && !editor.tabs.is_empty() {
        read_again(editor, bell);
    }
}

/// Reads what `.editorconfig` says of the open files, or takes it back when it does not count any more.
fn read_again(editor: &mut Editor, bell: &Bell) {
    editor.parts.status.indents.reading += 1;
    let reading = editor.parts.status.indents.reading;
    let Some(link) = &editor.link else {
        return;
    };
    if !is_on(&link.settings, EDITORCONFIG) {
        for tab in &mut editor.tabs {
            tab.parts.source.properties = Properties::default();
        }
        return;
    }
    let files: Vec<_> = editor
        .tabs
        .iter()
        .map(|tab| (tab.id, tab.file.clone()))
        .collect();
    let send = editor.parts.status.indents.came.0.clone();
    let bell = bell.clone();
    link.runtime.spawn(Box::pin(async move {
        let configs = EditorConfigs::new();
        for (id, file) in files {
            // The window may be gone.
            let _ = send.try_send((reading, id, configs.properties(&file)));
        }
        bell.ring();
    }));
}

/// The rows after the sizes in the list of the item of the status bar.
pub(in crate::editor) fn rows(s: &State) -> Vec<Line> {
    let (Some(link), Some(tab)) = (&s.editor.link, s.editor.front()) else {
        return Vec::new();
    };
    let row = |command: &str, title: std::borrow::Cow<'_, str>| {
        Line::Item(Item::new(command, title.into_owned()))
    };
    let from = tab.parts.status.from;
    let mut rows = vec![Line::Separator];
    if from == From::EditorConfig {
        rows.push(row(OPEN, t!("editor.status.commands.open_editorconfig")));
        rows.push(row(
            TOGGLE_EDITORCONFIG,
            t!("editor.status.indents.disable_editorconfig"),
        ));
    } else if !is_on(&link.settings, EDITORCONFIG) {
        rows.push(row(
            TOGGLE_EDITORCONFIG,
            t!("editor.status.indents.enable_editorconfig"),
        ));
    }
    if !is_on(&link.settings, DETECTS) {
        rows.push(row(
            TOGGLE_DETECTION,
            t!("editor.status.indents.enable_detection"),
        ));
    } else if from == From::Text {
        rows.push(row(
            TOGGLE_DETECTION,
            t!("editor.status.indents.disable_detection"),
        ));
    }
    rows.push(row(
        CONFIGURE,
        t!("editor.status.commands.configure_indents"),
    ));
    rows
}

/// Runs a command of the indentation. `None`: it is not one of them; `Some(false)`: there is no text in front.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<bool> {
    match command {
        CONFIGURE => settings_window::open_at(s, IN_THE_SETTINGS, tx),
        OPEN => return Some(open(s)),
        command => {
            let (_, key) = SWITCHES.iter().find(|(id, _)| *id == command)?;
            let link = s.editor.link.as_ref();
            let is_on = link.is_some_and(|link| is_on(&link.settings, key));
            settings::set(s, key, Value::Boolean(!is_on));
        }
    }
    Some(true)
}

/// Opens the file `.editorconfig` that says the indentation of the file in front; without one the nearest that says
/// anything of it.
fn open(s: &mut State) -> bool {
    let (Some(project), Some(link), Some(tab)) = (&s.project, &s.editor.link, s.editor.front())
    else {
        return false;
    };
    let (file, paths, runner) = (tab.file.clone(), link.paths.clone(), project.runner.clone());
    let messages = project.messages.clone();
    link.runtime.spawn(Box::pin(async move {
        let Some(config) = EditorConfigs::new().file_of_the_indents(&file) else {
            messages.command_failed(super::no_editor(OPEN));
            return;
        };
        let config = config.to_string_lossy();
        let name = paths.name(&config).unwrap_or_else(|_| config.into_owned());
        runner.run_with(OPEN_FILE, vec![Argument::new(PATH, name)]);
    }));
    true
}

#[cfg(test)]
mod tests {
    use webcyclone_core::documents::editorconfig::IndentSize;

    use super::*;
    use crate::{
        editor::tests::{open as open_file, window},
        testing::{TestProject, settle},
    };

    /// U39, NV-186: what an older reading of `.editorconfig` says comes too late: the setting may be off since, or the file
    /// another one. The last reading counts.
    #[test]
    fn u39_an_older_reading_of_editorconfig_does_not_count() {
        let project = TestProject::new()
            .settings("[editor]\nautosave = false\n")
            .file("a.ts", "one\n");
        let mut rt = window(&project);
        open_file(&mut rt, "a.ts");
        for (is_last, size, from) in [(false, 4, From::Settings), (true, 3, From::EditorConfig)] {
            rt.update(|s, _| {
                let id = s.editor.front.expect("a tab");
                let indents = &mut s.editor.parts.status.indents;
                indents.reading += 1;
                let reading = if is_last {
                    indents.reading
                } else {
                    indents.reading - 1
                };
                let said = Properties {
                    indent_size: Some(IndentSize::Columns(3)),
                    ..Properties::default()
                };
                indents
                    .came
                    .0
                    .try_send((reading, id, said))
                    .expect("a channel");
                s.bell.ring();
            });
            settle(&mut rt, 5);
            let tab = rt.state.editor.front().expect("a tab");
            let found = (tab.indentation.size, tab.parts.status.from);
            assert_eq!(found, (size, from));
            assert!(
                rt.state.editor.parts.status.indents.came.1.is_empty(),
                "it was heard"
            );
        }
    }
}
