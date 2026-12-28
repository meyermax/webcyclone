//! The tabs of a bar: the menu of a tab, the ones that close together, the names of files that are called the same, the
//! pinned ones, the preview, the limit (E1–E3, E23–E25, E53).

use std::{
    collections::{HashMap, VecDeque},
    path::Path,
};

use rune::Tx;
use webcyclone_core::api::{
    commands::{Argument, Command, Parameter},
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
        code_view::settings,
        front, no_editor, plugin,
        tabs::{
            drag, looks, menu, overlay, pins, placement, preview, room,
            strip::{self, Group, Rules},
        },
    },
    window::State,
};

/// Every tab of the bar, the ones at a side of the tab in front, the ones whose files have no changes, the ones of
/// libraries and of files that may not be written (ED-03, ED-04). They have no keys, as in WebStorm.
pub const CLOSE_ALL_TABS: &str = "editor.close-all-tabs";
pub const CLOSE_TABS_TO_THE_LEFT: &str = "editor.close-tabs-to-the-left";
pub const CLOSE_TABS_TO_THE_RIGHT: &str = "editor.close-tabs-to-the-right";
pub const CLOSE_UNMODIFIED_TABS: &str = "editor.close-unmodified-tabs";
pub const CLOSE_READ_ONLY_TABS: &str = "editor.close-read-only-tabs";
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
    /// The file that is read for the preview.
    pub(in crate::editor) reading: Option<preview::Reading>,
    /// The order of the last command that chose a file, to look at or to open: an earlier one may come after it.
    pub(in crate::editor) chosen: u64,
    /// The tab that was made last, until somebody asks for its file.
    pub(in crate::editor) made_last: Option<u64>,
    /// A new tab whose file somebody opened, while it is in front: the choice of the file may still come.
    pub(in crate::editor) overtook: Option<u64>,
    /// Where a tab that is dragged goes when it is let go now.
    pub(in crate::editor) target: Option<drag::Target>,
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
    poll: |s, _, tx| {
        let rules = rules(&s.editor);
        s.editor.parts.splits.obey(rules);
        let changed = preview::poll(&mut s.editor) | sort(&mut s.editor);
        room::poll(&mut s.editor, tx) | changed
    },
    opened: |editor, id| editor.parts.tabs.made_last = Some(id),
    asked_for: preview::asked_for,
    closed,
    came_to_the_front: |editor, _| editor.parts.tabs.room.reveal.extend(editor.front),
    overlay: |s, cx| overlay::view(s, cx).into_iter().collect(),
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
        (CLOSE_READ_ONLY_TABS, "editor.tab.commands.close_read_only"),
        (SHOW_HIDDEN_TABS, "editor.tab.commands.show_hidden"),
        (preview::KEEP, "editor.tab.commands.keep_open"),
        (pins::PIN, "editor.tab.commands.pin"),
        (
            pins::CLOSE_ALL_BUT_PINNED,
            "editor.tab.commands.close_all_but_pinned",
        ),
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
    // Not in Find Action, since it needs the file.
    let preview_file = Command {
        id: preview::COMMAND.into(),
        title_key: "editor.tab.commands.preview_file".into(),
        condition: None,
        parameters: vec![Parameter {
            name: plugin::PATH.into(),
            kind: ValueKind::Text,
            required: true,
        }],
    };
    // From everywhere, as the setting is of the program.
    let toggle_preview = Command {
        id: preview::TOGGLE.into(),
        title_key: "editor.tab.commands.toggle_preview".into(),
        condition: None,
        parameters: Vec::new(),
    };
    let commands = commands.chain([preview_file.into(), toggle_preview.into()]);
    let choice = |(value, title_key): (&str, &str)| SettingChoice {
        value: value.into(),
        title_key: title_key.into(),
    };
    let layout = Setting {
        key: room::SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(room::CHOICES[0].0.into()),
        description_key: "editor.tab.settings.layout".into(),
        choices: room::CHOICES
            .map(|(value, title_key, _)| choice((value, title_key)))
            .into(),
        program: false,
    };
    let placement = Setting {
        key: placement::SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(placement::CHOICES[0].0.into()),
        description_key: "editor.tab.settings.placement".into(),
        choices: placement::CHOICES
            .map(|(value, title_key, _)| choice((value, title_key)))
            .into(),
        program: false,
    };
    let next = Setting {
        key: strip::NEXT_SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(strip::NEXT_CHOICES[0].0.into()),
        description_key: "editor.tab.settings.after_closing".into(),
        choices: strip::NEXT_CHOICES
            .map(|(value, title_key, _)| choice((value, title_key)))
            .into(),
        program: false,
    };
    let switch = |key: &str, is_on: bool, description_key: &str| Setting {
        key: key.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(is_on),
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    };
    let at_the_end = switch(
        strip::AT_THE_END,
        false,
        "editor.tab.settings.open_at_the_end",
    );
    let double_click = switch(DOUBLE_CLICK_HIDES, true, "editor.tab.settings.double_click");
    let show_chosen = switch(preview::SETTING, false, "editor.tab.settings.preview");
    let pinned_row = switch(pins::ROW_SETTING, false, "editor.tab.settings.pinned_row");
    let limit = Setting {
        key: pins::LIMIT_SETTING.into(),
        kind: ValueKind::Integer,
        default: Value::Integer(pins::LIMIT),
        description_key: "editor.tab.settings.limit".into(),
        choices: Vec::new(),
        program: false,
    };
    let sorted = switch(strip::SORTED, false, "editor.tab.settings.sorted");
    let icons = switch(looks::ICONS, true, "editor.tab.settings.icons");
    let extensions = switch(looks::EXTENSIONS, true, "editor.tab.settings.extensions");
    let mark = switch(
        looks::MARK_MODIFIED,
        true,
        "editor.tab.settings.mark_modified",
    );
    let cross = Setting {
        key: looks::CROSS.into(),
        kind: ValueKind::Text,
        default: Value::Text(looks::CROSSES[0].0.into()),
        description_key: "editor.tab.settings.close_button".into(),
        choices: looks::CROSSES
            .map(|(value, title_key, _)| choice((value, title_key)))
            .into(),
        program: false,
    };
    let settings = [
        placement,
        layout,
        pinned_row,
        icons,
        extensions,
        mark,
        cross,
        next,
        at_the_end,
        sorted,
        show_chosen,
        limit,
        double_click,
    ];
    commands.chain(settings.map(Into::into)).collect()
}

/// What the person chose for the order of the tabs.
fn rules(editor: &Editor) -> Rules {
    let link = editor.link.as_ref();
    let value = |key: &str| link.and_then(|link| link.settings.get(key.into()).ok());
    let next = value(strip::NEXT_SETTING);
    let mut choices = strip::NEXT_CHOICES.into_iter();
    let next = choices.find(|(name, ..)| next == Some(Value::Text((*name).into())));
    Rules {
        next: next.map(|(.., next)| next).unwrap_or_default(),
        at_the_end: value(strip::AT_THE_END) == Some(Value::Boolean(true)),
    }
}

/// The bars in the order of the alphabet, when the person wants it. Whether an order changed.
fn sort(editor: &mut Editor) -> bool {
    let link = editor.link.as_ref();
    let is_sorted = link.and_then(|link| link.settings.get(strip::SORTED.into()).ok());
    if is_sorted != Some(Value::Boolean(true)) {
        return false;
    }
    let groups = editor.parts.splits.layout().groups().into_iter();
    let tabs = groups.flat_map(|group| group.tabs().iter().copied());
    let name = |id: u64| {
        let of_a_view = || editor.views.iter().find(|tab| tab.id == id);
        let document = editor.tab(id).map(|tab| tab.title().to_owned());
        let name = document.or_else(|| Some(of_a_view()?.title()));
        name.unwrap_or_default().to_lowercase()
    };
    let names: HashMap<u64, String> = tabs.map(|id| (id, name(id))).collect();
    let splits = &mut editor.parts.splits;
    splits.sort(|id| names.get(&id).cloned().unwrap_or_default())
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
    if command == preview::COMMAND {
        return Some(preview::run(s, args));
    }
    if command == preview::TOGGLE {
        settings::toggle(s, preview::SETTING);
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
        pins::PIN => {
            if let Some(front) = editor.front {
                pins::turn(editor, front);
            }
        }
        pins::CLOSE_ALL_BUT_PINNED => close_together(editor, Group::AllButPinned, editor.front),
        preview::KEEP => {
            if let Some(front) = editor.front {
                editor.parts.splits.keep(front);
            }
        }
        CLOSE_UNMODIFIED_TABS => close_together(editor, Group::Unmodified, editor.front),
        CLOSE_READ_ONLY_TABS => close_together(editor, Group::ReadOnly, editor.front),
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
