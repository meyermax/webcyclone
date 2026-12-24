//! The tab of the preview (ED-07, UI-42, E23, docs/decisions/0176): a file that the person only looks at, as the one they
//! chose in the window Project, takes the place of the one before it, and the focus stays where it was. An edit, a double
//! click on the tab, Keep Tab Open, a drag, or opening the file in the usual way keep the tab.
//!
//! Which tab it is each bar knows ([`super::strip::Strip::preview`]).

use super::pins;
use webcyclone_core::{
    ErrorCode,
    api::{commands::Argument, errors::ApiError, values::Value},
    command_order,
    documents::editorconfig::EditorConfigs,
    for_agent, is_for_agent,
};

use crate::{
    bell::{Inbox, forward},
    editor::{
        Editor, ask_to_close, bring_to_front, follow_the_front, no_editor, open,
        plugin::{self, PATH},
        requests::Opened,
        splits,
    },
    window::State,
};

/// Shows a file in the tab of the preview: with the path, as `editor.open-file`. The one who asks looks at [`SETTING`].
pub const COMMAND: &str = "editor.preview-file";

/// Whether a file that is chosen in the window Project is shown at once.
pub const SETTING: &str = "editor.tabs-preview";

/// Turns [`SETTING`]: an item of the menu "⋮" of the window Project, as in the reference (docs/decisions/0194).
pub const TOGGLE: &str = "editor.toggle-tabs-preview";

/// The tab in front is not a preview any more.
pub const KEEP: &str = "editor.keep-tab-open";

/// The file that is read for the preview.
pub(in crate::editor) struct Reading {
    name: String,
    read: Inbox<Opened>,
    /// The plugins hear of the document as of a part of the call that asked for it (docs/decisions/0102).
    by_agent: bool,
}

/// Does [`COMMAND`]: a file with a tab is shown at once, another one when it is read, in a task of the project (AR-4). The
/// person may choose the next file before that: then this one does not come any more. The choices come in any order, as
/// every command is a task of its own: the one that was made last counts (docs/decisions/0184).
pub(in crate::editor) fn run(s: &mut State, args: &[Argument]) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Err(no_editor(COMMAND));
    };
    let path = args.iter().find_map(|arg| match &arg.value {
        Value::Text(path) if arg.name == PATH => Some(path),
        _ => None,
    });
    let Some(path) = path else {
        return Err(no_path());
    };
    let name = project.paths.name(path)?;
    let tab = s.editor.named(&name).map(|tab| tab.id);
    let order = command_order();
    let part = &mut s.editor.parts.tabs;
    // The window Project tells of the two presses of a double click in two tasks: the file was opened first.
    let was_opened = tab.is_some() && part.overtook.take_if(|made| Some(*made) == tab).is_some();
    if order < part.chosen {
        if was_opened {
            close_the_preview(&mut s.editor);
        }
        return Ok(());
    }
    part.chosen = order;
    part.reading = None;
    part.overtook = None;
    if let Some(id) = tab {
        show(&mut s.editor, id, false);
        if was_opened {
            close_the_preview(&mut s.editor);
        }
        return Ok(());
    }
    let (sent, read) = async_channel::bounded(1);
    let paths = project.paths.clone();
    let asked = name.clone();
    project.runtime.spawn(Box::pin(async move {
        // The person only went past a file that cannot be read: opening it says what is wrong.
        if let Ok(opened) = plugin::read(&paths, &EditorConfigs::new(), &name) {
            let _ = sent.send(opened).await;
        }
    }));
    let read = forward(&*project.runtime, &s.bell, read, |read| {
        Box::pin(async move { read.recv().await.ok() })
    });
    s.editor.parts.tabs.reading = Some(Reading {
        name: asked,
        read,
        by_agent: is_for_agent(),
    });
    Ok(())
}

fn no_path() -> ApiError {
    ErrorCode::CommandsInvalidArguments.error(
        format!("command {COMMAND}"),
        "there is no file to show",
        "the argument `path`",
        "give the path of a file of the project",
    )
}

/// The tab of a document comes to the front of the group the person works in, as the preview when it is made for this
/// (`is_new`). The focus stays where it was: in the window Project, or in the text in front, if the person is there —
/// without a text to be in it would go to another split, and they would work in that one.
fn show(editor: &mut Editor, id: u64, is_new: bool) {
    let is_in_the_text = editor.front().is_some_and(|tab| tab.edit.focused);
    let (id, replaced) = splits::tabs::preview(editor, id, is_new);
    bring_to_front(editor, id);
    if let Some(tab) = editor.tab_mut(id) {
        tab.edit.focused = is_in_the_text;
    }
    if let Some(replaced) = replaced {
        ask_to_close(editor, replaced);
    }
    pins::keep_the_limit(editor);
}

/// Somebody opened the file of a tab: it is not a preview any more, and the file that is still read does not come over
/// it.
pub(in crate::editor) fn asked_for(editor: &mut Editor, id: u64) {
    let order = command_order();
    let part = &mut editor.parts.tabs;
    // A file that was chosen after this one is still to come.
    let reading = part.reading.take_if(|_| part.chosen <= order);
    part.chosen = part.chosen.max(order);
    part.overtook = part.made_last.take().filter(|made| *made == id);
    editor.parts.splits.keep(id);
    let name = editor.tab(id).map(|tab| &tab.name);
    if reading.is_some_and(|reading| Some(&reading.name) == name) {
        // The first press of a double click selects the file and the second one opens it, maybe before it was read for
        // the preview: the one before it goes all the same.
        close_the_preview(editor);
    }
    pins::keep_the_limit(editor);
}

/// The preview of the group the person works in goes, unless they edited it.
fn close_the_preview(editor: &mut Editor) {
    keep_the_edited(editor);
    let strip = editor.parts.splits.layout().current().strip();
    if let Some(preview) = strip.preview() {
        ask_to_close(editor, preview);
    }
}

/// The start of a frame: the file that was read is shown, and a preview with an edit is a tab as any other. Whether
/// something changed.
pub(in crate::editor) fn poll(editor: &mut Editor) -> bool {
    let front = editor.front;
    let part = &mut editor.parts.tabs;
    part.overtook = part.overtook.filter(|tab| Some(*tab) == front);
    let reading = editor.parts.tabs.reading.as_ref();
    let came = reading.and_then(|it| Some((it.read.drain().pop()?, it.by_agent)));
    let has_come = came.is_some();
    if let Some((opened, by_agent)) = came {
        editor.parts.tabs.reading = None;
        let shows = |editor: &mut Editor| {
            let is_new = editor.named(&opened.name).is_none();
            let id = open(editor, opened);
            show(editor, id, is_new);
        };
        match by_agent {
            false => shows(editor),
            true => {
                // What the person did before it is told as theirs.
                if editor.dirty {
                    follow_the_front(editor);
                }
                for_agent(|| {
                    shows(editor);
                    follow_the_front(editor);
                });
            }
        }
    }
    has_come | keep_the_edited(editor)
}

/// Whether there was a preview with an edit.
fn keep_the_edited(editor: &mut Editor) -> bool {
    let groups = editor.parts.splits.layout().groups().into_iter();
    let previews = groups.filter_map(|group| group.strip().preview());
    let is_modified = |id: &u64| editor.tab(*id).is_some_and(|tab| tab.is_modified());
    let edited: Vec<u64> = previews.filter(is_modified).collect();
    for id in &edited {
        editor.parts.splits.keep(*id);
    }
    !edited.is_empty()
}
