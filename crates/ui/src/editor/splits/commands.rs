//! The commands of the splits (E26, UI-3, docs/decisions/0177): the names and what each of them does are the ones of
//! WebStorm. A command that has nothing to do — Unsplit without a split — does nothing, as a grey item of a menu.

use webcyclone_core::api::{commands::Command, errors::ApiError, manifest::Contribution};

use super::{
    layout::{GroupId, Side},
    settings,
    tabs::{in_group, one_tab_each, place, twin},
};
use crate::{
    editor::{Editor, bring_to_front, no_editor, requests::Where},
    plugin,
};

/// The document in front in a split of its own beside the one it is in, which keeps it too.
pub const SPLIT_RIGHT: &str = "editor.split-right";
pub const SPLIT_DOWN: &str = "editor.split-down";
/// The document in front in the group on the other half of the division: too, or instead of here.
pub const OPEN_IN_OPPOSITE_GROUP: &str = "editor.open-in-opposite-group";
pub const MOVE_TO_OPPOSITE_GROUP: &str = "editor.move-to-opposite-group";
/// The other half of the division comes into this group; every group does.
pub const UNSPLIT: &str = "editor.unsplit";
pub const UNSPLIT_ALL: &str = "editor.unsplit-all";
/// The document in front in the split at the right too, which is made when there is none: the item of the menu of the text.
pub const SHOW_IN_RIGHT_SPLIT: &str = "editor.show-in-right-split";
/// Side by side instead of one above the other, and back.
pub const CHANGE_SPLITTER_ORIENTATION: &str = "editor.change-splitter-orientation";
/// The edge at a side of the split goes that way (ED-21). They have no keys, as in WebStorm.
pub const STRETCH_LEFT: &str = "editor.stretch-to-left";
pub const STRETCH_RIGHT: &str = "editor.stretch-to-right";
pub const STRETCH_TOP: &str = "editor.stretch-to-top";
pub const STRETCH_BOTTOM: &str = "editor.stretch-to-bottom";
/// All the room the other splits can leave; a second time the splits are even again, as in WebStorm.
pub const MAXIMIZE: &str = "editor.maximize-editor";
pub const NORMALIZE: &str = "editor.normalize-splits";

/// The commands of the part: the ones that move a tab and the focus are of the plugin `ui` (UI-3).
const COMMANDS: [(&str, &str); 14] = [
    (SPLIT_RIGHT, "editor.splits.commands.split_right"),
    (SPLIT_DOWN, "editor.splits.commands.split_down"),
    (
        OPEN_IN_OPPOSITE_GROUP,
        "editor.splits.commands.open_in_opposite_group",
    ),
    (
        MOVE_TO_OPPOSITE_GROUP,
        "editor.splits.commands.move_to_opposite_group",
    ),
    (
        SHOW_IN_RIGHT_SPLIT,
        "editor.splits.commands.show_in_right_split",
    ),
    (UNSPLIT, "editor.splits.commands.unsplit"),
    (UNSPLIT_ALL, "editor.splits.commands.unsplit_all"),
    (
        CHANGE_SPLITTER_ORIENTATION,
        "editor.splits.commands.change_splitter_orientation",
    ),
    (STRETCH_LEFT, "editor.splits.commands.stretch_left"),
    (STRETCH_RIGHT, "editor.splits.commands.stretch_right"),
    (STRETCH_TOP, "editor.splits.commands.stretch_top"),
    (STRETCH_BOTTOM, "editor.splits.commands.stretch_bottom"),
    (MAXIMIZE, "editor.splits.commands.maximize"),
    (NORMALIZE, "editor.splits.commands.normalize"),
];

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.iter().map(|(id, title_key)| {
        Command {
            id: (*id).into(),
            title_key: (*title_key).into(),
            // In a tab of a document, or of a view such as a difference.
            condition: Some("editor || view".into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let settings = settings::contributions().map(Contribution::from);
    commands.chain(settings).collect()
}

/// Runs a command of the splits; `None`: it is not one of them.
pub(in crate::editor) fn run(editor: &mut Editor, command: &str) -> Option<Result<(), ApiError>> {
    let act: fn(&mut Editor, u64) = match command {
        SPLIT_RIGHT => |editor, front| split(editor, front, Side::Right),
        SPLIT_DOWN => |editor, front| split(editor, front, Side::Down),
        plugin::SPLIT_AND_MOVE_RIGHT => |editor, front| split_and_move(editor, front, Side::Right),
        plugin::SPLIT_AND_MOVE_LEFT => |editor, front| split_and_move(editor, front, Side::Left),
        plugin::SPLIT_AND_MOVE_UP => |editor, front| split_and_move(editor, front, Side::Up),
        plugin::SPLIT_AND_MOVE_DOWN => |editor, front| split_and_move(editor, front, Side::Down),
        plugin::MOVE_TO_NEXT_SPLIT => {
            |editor, front| match editor.parts.splits.layout().neighbor(1) {
                Some(next) => send(editor, front, next),
                None => split_and_move(editor, front, Side::Right),
            }
        }
        plugin::NEXT_SPLIT => |editor, _| go(editor, 1),
        plugin::PREVIOUS_SPLIT => |editor, _| go(editor, -1),
        OPEN_IN_OPPOSITE_GROUP => |editor, front| {
            if let Some(other) = editor.parts.splits.layout().opposite() {
                let there = in_group(editor, other, front);
                bring_to_front(editor, there);
            }
        },
        MOVE_TO_OPPOSITE_GROUP => |editor, front| {
            if let Some(other) = editor.parts.splits.layout().opposite() {
                send(editor, front, other);
            }
        },
        SHOW_IN_RIGHT_SPLIT => |editor, front| {
            let there = place(editor, front, Where::RightSplit, false);
            bring_to_front(editor, there);
        },
        UNSPLIT => |editor, front| {
            editor.parts.splits.layout.unsplit();
            one_tab_each(editor);
            bring_to_front(editor, front);
        },
        UNSPLIT_ALL => |editor, front| {
            editor.parts.splits.layout.unsplit_all();
            one_tab_each(editor);
            bring_to_front(editor, front);
        },
        CHANGE_SPLITTER_ORIENTATION => |editor, front| {
            editor.parts.splits.layout.turn();
            bring_to_front(editor, front);
        },
        STRETCH_LEFT => |editor, front| stretch(editor, front, Side::Left),
        STRETCH_RIGHT => |editor, front| stretch(editor, front, Side::Right),
        STRETCH_TOP => |editor, front| stretch(editor, front, Side::Up),
        STRETCH_BOTTOM => |editor, front| stretch(editor, front, Side::Down),
        MAXIMIZE => |editor, front| {
            let layout = &mut editor.parts.splits.layout;
            if !layout.maximize() {
                layout.normalize();
            }
            bring_to_front(editor, front);
        },
        NORMALIZE => |editor, front| {
            editor.parts.splits.layout.normalize();
            bring_to_front(editor, front);
        },
        _ => return None,
    };
    Some(match editor.front {
        Some(front) => {
            act(editor, front);
            Ok(())
        }
        None => Err(no_editor(command)),
    })
}

/// A new group with the same document. A native view is in one place only: it goes there itself.
fn split(editor: &mut Editor, front: u64, side: Side) {
    let there = twin(editor, front).unwrap_or(front);
    editor.parts.splits.layout.split(there, side);
    bring_to_front(editor, there);
}

fn split_and_move(editor: &mut Editor, front: u64, side: Side) {
    if editor.parts.splits.layout.split(front, side) {
        bring_to_front(editor, front);
    }
}

fn stretch(editor: &mut Editor, front: u64, side: Side) {
    if editor.parts.splits.layout.stretch(side) {
        bring_to_front(editor, front);
    }
}

/// The tab goes to another group with its caret and its scroll; the tab of the same document that was there closes.
fn send(editor: &mut Editor, tab: u64, to: GroupId) {
    if editor.parts.splits.layout.send(tab, to) {
        one_tab_each(editor);
        bring_to_front(editor, tab);
    }
}

/// A tab that is dragged is dropped into a group, into a gap of its bar or on what the group shows (ED-11).
pub(in crate::editor) fn drop_into(editor: &mut Editor, tab: u64, to: GroupId, gap: Option<usize>) {
    if editor.parts.splits.layout.drop_into(tab, to, gap) {
        one_tab_each(editor);
    }
    bring_to_front(editor, tab);
}

fn go(editor: &mut Editor, step: isize) {
    let layout = editor.parts.splits.layout();
    let next = layout.neighbor(step).and_then(|next| layout.group(next));
    if let Some(front) = next.and_then(|group| group.front()) {
        bring_to_front(editor, front);
    }
}
