//! The tabs of a bar: the menu of a tab, the ones that close together, the names of files that are called the same, the
//! pinned ones, the preview, the limit (E1–E3, E23–E25, E53).

use std::{collections::VecDeque, path::Path};

use rune::Tx;
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice, Settings as _},
    values::{Value, ValueKind},
};

use super::Part;
use crate::{
    editor::{
        Editor,
        closing::{ask_to_close, close_together},
        front, no_editor, plugin,
        tabs::{menu, overlay, room, strip::Group},
    },
    window::State,
};

/// Every tab of the bar, the ones at a side of the tab in front, the ones whose files have no changes (ED-03, ED-04). They
/// have no keys, as in WebStorm.
pub const CLOSE_ALL_TABS: &str = "editor.close-all-tabs";
pub const CLOSE_TABS_TO_THE_LEFT: &str = "editor.close-tabs-to-the-left";
pub const CLOSE_TABS_TO_THE_RIGHT: &str = "editor.close-tabs-to-the-right";
pub const CLOSE_UNMODIFIED_TABS: &str = "editor.close-unmodified-tabs";
/// The list of the tabs of the bar that are out of sight (ED-01).
pub const SHOW_HIDDEN_TABS: &str = "editor.show-hidden-tabs";

/// Whether a double click on a tab hides the tool windows, or shows them again (ED-16, UI-36).
pub const DOUBLE_CLICK_HIDES: &str = "editor.tabs-double-click-hides-tool-windows";

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The menu of a tab or the list of the tabs out of sight, while it is open.
    pub open: Option<menu::Open>,
    /// What is known of the room of the bars.
    pub room: room::Room,
    /// The tabs of the ones that close together that the person is not asked about yet.
    pub(in crate::editor) to_ask: VecDeque<u64>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "tabs",
    strings: include_str!("../../../locales/editor/tabs.en.toml"),
    contributions,
    run,
    poll: |s, _, tx| room::poll(&mut s.editor, tx),
    closed,
    came_to_the_front: |editor, _| editor.parts.tabs.room.reveal.extend(editor.front),
    overlay: |s, _| overlay::view(s).into_iter().collect(),
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = [
        (CLOSE_ALL_TABS, "editor.tab.commands.close_all"),
        (
            CLOSE_TABS_TO_THE_LEFT,
            "editor.tab.commands.close_to_the_left",
        ),
        (
            CLOSE_TABS_TO_THE_RIGHT,
            "editor.tab.commands.close_to_the_right",
        ),
        (
            CLOSE_UNMODIFIED_TABS,
            "editor.tab.commands.close_unmodified",
        ),
        (SHOW_HIDDEN_TABS, "editor.tab.commands.show_hidden"),
    ];
    let commands = commands.into_iter().map(|(id, title_key)| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            // In a tab of a document, or of a view such as a difference. The menu of the program runs the list from
            // everywhere; without a tab that is hidden it does nothing.
            condition: (id != SHOW_HIDDEN_TABS).then(|| "editor || view".into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let choice = |(value, title_key, _): (&str, &str, _)| SettingChoice {
        value: value.into(),
        title_key: title_key.into(),
    };
    let layout = Setting {
        key: room::SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(room::CHOICES[0].0.into()),
        description_key: "editor.tab.settings.layout".into(),
        choices: room::CHOICES.map(choice).into(),
        program: false,
    };
    let double_click = Setting {
        key: DOUBLE_CLICK_HIDES.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(true),
        description_key: "editor.tab.settings.double_click".into(),
        choices: Vec::new(),
        program: false,
    };
    commands
        .chain([layout.into(), double_click.into()])
        .collect()
}

/// What the person chose for a double click on a tab.
pub fn double_click_hides(editor: &Editor) -> bool {
    let link = editor.link.as_ref();
    let value = link.and_then(|link| link.settings.get(DOUBLE_CLICK_HIDES.into()).ok());
    value != Some(Value::Boolean(false))
}

/// The menu of a tab goes with it.
fn closed(editor: &mut Editor, id: u64) {
    let part = &mut editor.parts.tabs;
    part.room.forget(id);
    let about = part.open.as_ref().map(|open| open.about);
    // A list of tabs may have it: nobody chooses a tab that is not there.
    let is_told_of = match about {
        Some(menu::About::Tab { id: of, .. }) => of == id,
        Some(menu::About::Bar(_)) => true,
        None => false,
    };
    if is_told_of {
        part.open = None;
    }
}

fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if command == SHOW_HIDDEN_TABS {
        // The bar of the split where the person works.
        let bar = s.editor.parts.splits.layout().current().id;
        room::open(s, bar, tx);
        return Some(Ok(()));
    }
    let editor = &mut s.editor;
    match command {
        crate::plugin::NEXT_TAB => front::step(editor, 1),
        crate::plugin::PREVIOUS_TAB => front::step(editor, -1),
        plugin::CLOSE_TAB => match named(editor, args) {
            Some(id) => ask_to_close(editor, id),
            None => return Some(Err(no_editor(command))),
        },
        plugin::CLOSE_OTHER_TABS => close_together(editor, Group::Others, editor.front),
        CLOSE_ALL_TABS => close_together(editor, Group::All, editor.front),
        CLOSE_TABS_TO_THE_LEFT => close_together(editor, Group::ToTheLeft, editor.front),
        CLOSE_TABS_TO_THE_RIGHT => close_together(editor, Group::ToTheRight, editor.front),
        CLOSE_UNMODIFIED_TABS => close_together(editor, Group::Unmodified, editor.front),
        _ => return None,
    }
    Some(Ok(()))
}

/// The tab that the argument `path` names, of a document or of a view; the one in front without it.
fn named(editor: &Editor, args: &[Argument]) -> Option<u64> {
    let path = args
        .iter()
        .find_map(|argument| match (&*argument.name, &argument.value) {
            (plugin::PATH, Value::Text(path)) => Some(path),
            _ => None,
        });
    let Some(path) = path else {
        return editor.front;
    };
    let document = editor
        .tabs
        .iter()
        .find(|tab| tab.name == *path || tab.file == Path::new(path))
        .map(|tab| tab.id);
    let mut views = editor.views.iter();
    document.or_else(|| views.find(|tab| tab.name() == *path).map(|tab| tab.id))
}
