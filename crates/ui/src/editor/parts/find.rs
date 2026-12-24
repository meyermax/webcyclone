//! Find and Replace in the file (E13, E14, E34): what the search in [`crate::editor::find`] adds to the editors.

use webcyclone_core::api::manifest::Contribution;

use super::Part;
use crate::editor::{
    find::{self, Finding, Panel, history, view},
    language::SHOW_USAGES,
    no_editor,
    plugin::language_command,
};

/// What the part keeps for the window.
pub type InWindow = Finding;

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The panel, once it was opened or something was searched for.
    pub panel: Option<Panel>,
}

/// The commands about the name at the caret: without a text in front they are refused by name (AG-6).
const OF_A_NAME: [&str; 3] = [
    SHOW_USAGES,
    crate::find_window::USAGES_SETTINGS,
    crate::find_window::USAGES_IN_FILE,
];

pub(super) const PART: Part = Part {
    name: "find",
    strings: include_str!("../../../locales/editor/find.en.toml"),
    contributions,
    run: |s, command, args, tx| {
        if OF_A_NAME.contains(&command) && s.editor.front().is_none() {
            return Some(Err(no_editor(command)));
        }
        if command == SHOW_USAGES {
            crate::show_usages::run(s, tx);
            return Some(Ok(()));
        }
        if let Some(did) = crate::find_window::run(s, command, tx) {
            return Some(did);
        }
        if let Some(did) = crate::find_in_files::replace::run(s, command, args, tx) {
            return Some(did);
        }
        // The switches and the history are the ones of Find in Files while its window is open.
        let there = crate::find_in_files::took(s, command).then_some(true);
        let did = there.or_else(|| find::run(&mut s.editor, command));
        did.map(|_| Ok(()))
    },
    key: |s, event, _| find::key_in_the_text(&mut s.editor, event),
    poll: |s, now, tx| {
        let mut changed = crate::show_usages::poll(s, now, tx);
        changed |= crate::code_preview::beside::poll(s, now, tx);
        find::poll(s) || changed
    },
    came_to_the_front: find::came_to_the_front,
    edited: |tab, _| find::edited(tab),
    text_changed: |editor, id, _| find::text_changed(editor, id),
    bar: view::bar,
    highlights: view::matches,
    overlay: |s, cx| {
        let lists = [
            history::overlay(s),
            crate::find_window::menu::overlay(s),
            crate::find_window::dialog::overlay(s),
            crate::show_usages::overlay(s, cx),
        ];
        lists.into_iter().flatten().collect()
    },
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = find::COMMANDS.into_iter();
    commands
        .chain(crate::find_window::commands())
        .map(|(id, title, condition)| language_command(id, title, Some(condition)))
        .chain(crate::find_window::setting_contributions())
        .chain(crate::find_in_files::replace::contributions())
        .chain(crate::find_window::menu_items().map(Contribution::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::ErrorCode;

    use super::*;
    use crate::{
        editor::tests::{answer_of, window},
        testing::TestProject,
    };

    /// AG-6, N5, N32: without a text in front there is no name at a caret, and the commands say so.
    #[test]
    fn n32_ag6_the_commands_of_a_name_are_refused_without_a_text() {
        let project = TestProject::new().file("a.ts", "1;\n");
        let mut rt = window(&project);
        let calls = rt.state.project.as_ref().expect("a project").calls.clone();
        for command in OF_A_NAME {
            let call = calls.run_command_by_person(command, Vec::new());
            let answer = answer_of(&mut rt, call.expect("a command"));
            let error = answer.expect_err(command);
            assert_eq!(
                error.code,
                ErrorCode::DocumentsNotOpen.as_str(),
                "{command}"
            );
        }
    }
}
