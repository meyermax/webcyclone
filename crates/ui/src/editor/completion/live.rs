//! The commands of the live templates (E48, docs/decisions/0181): Insert Live Template, Surround with Live Template, Save
//! as Live Template and the file of the person.

use std::{io, ops::Range, path::Path};

use webcyclone_core::{
    ErrorCode, Paths,
    api::{
        commands::Argument, dialogs::Dialogs as _, errors::ApiError, texts::Message, values::Value,
    },
    write_whole, writes,
};

use super::{own, user};
use crate::{
    editor::{
        Editor, language, no_editor,
        templates::{
            file::{NEW_FILE, entry},
            live::{Live, template_of},
        },
    },
    projects,
    window::State,
};

pub const INSERT: &str = "editor.insert-live-template";
pub const SURROUND: &str = "editor.surround-with-live-template";
pub const SAVE_AS: &str = "editor.save-as-live-template";
pub const EDIT_FILE: &str = "editor.edit-live-templates";
/// The field where the abbreviation of a new template is typed, and the argument of [`SAVE_AS`] it gives.
pub const NAME: &str = "editor.live-template-name";
pub const TEXT: &str = "text";

/// Cmd+J: the list of the live templates of the language for the word before the caret.
pub fn insert(editor: &mut Editor) {
    super::super::follow_the_front(editor);
    let items = own::live_items(editor, None);
    language::show_templates(editor, items, false);
}

/// Alt+Cmd+J: the list of the ones that go around the selection, or around the line of the caret.
pub fn surround(editor: &mut Editor) {
    super::super::follow_the_front(editor);
    let Some(range) = selected(editor) else {
        return;
    };
    let items = own::live_items(editor, Some(&range));
    language::show_templates(editor, items, true);
}

/// The selection, or the line of the caret, without the blanks around it.
fn selected(editor: &Editor) -> Option<Range<usize>> {
    let tab = editor.front()?;
    let text: &str = &tab.snapshot;
    let (anchor, focus) = (tab.edit.anchor, tab.edit.focus);
    let mut range = anchor.min(focus)..anchor.max(focus);
    if range.is_empty() {
        let end = text.get(range.end..)?.find('\n');
        range.end = end.map_or(text.len(), |at| range.end + at);
        range.start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    }
    let selected = text.get(range.clone())?;
    let start = range.start + selected.len() - selected.trim_start().len();
    let end = range.start + selected.trim_end().len();
    Some(start.min(end)..end)
}

/// Save as Live Template…: asks for the abbreviation, then puts the selection into the file of the person.
pub fn save_as(s: &mut State, args: &[Argument]) -> Result<(), ApiError> {
    super::super::follow_the_front(&mut s.editor);
    let Some(tab) = s.editor.front() else {
        return Err(no_editor(SAVE_AS));
    };
    let code = selected(&s.editor).map(|range| &tab.snapshot[range]);
    let Some(code) = code.filter(|code| !code.is_empty()) else {
        return Err(ErrorCode::CommandsUnavailable.error(
            format!("command {SAVE_AS}"),
            "there is no code to save as a template",
            "a selection, or a line with code",
            "select the code and run the command again",
        ));
    };
    let typed = args.iter().find(|argument| argument.name == TEXT);
    let Some(Value::Text(typed)) = typed.map(|argument| &argument.value) else {
        return ask(s, "", None);
    };
    let name = typed.trim();
    let own = &s.editor.parts.completion.user.templates.live;
    let wrong = if name.is_empty() || name.contains(char::is_whitespace) {
        Some("editor.completion.save.not_a_name")
    } else if own.iter().any(|live| live.name == name) {
        Some("editor.completion.save.taken")
    } else {
        None
    };
    if wrong.is_some() {
        return ask(s, typed, wrong);
    }
    let live = Live {
        name: name.to_owned(),
        // A template of a file with JSX is good without it too.
        languages: vec![tab.language.trim_end_matches("react").to_owned()],
        template: template_of(code, &own::unit_of(tab)),
        is_own: true,
        ..Live::default()
    };
    write(s, Some(live))
}

/// The field for the abbreviation, with why the last one was not taken.
fn ask(s: &State, typed: &str, wrong: Option<&str>) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let host = project.registry.host_of(&project.host, "editor");
    let error = wrong.map(|key| Message {
        key: key.to_owned(),
        arguments: Vec::new(),
    });
    let dialogs = &host.dialogs;
    dialogs.ask_text(NAME.into(), typed.to_owned(), error, Vec::new())
}

/// Edit Live Templates: the file of the person opens as their settings do, made with an example when there is none.
pub fn edit_file(s: &State) -> Result<(), ApiError> {
    write(s, None)
}

/// Puts the template at the end of the file, on a thread of the core; without one the file opens.
fn write(s: &State, new: Option<Live>) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let path = project.user.as_ref().map(Paths::config_dir);
    let Some(path) = path.map(user::path) else {
        return Err(ErrorCode::SettingsNoFile.error(
            "the files of the user",
            "there is no place for the files of the user",
            "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
            "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
        ));
    };
    let (messages, root) = (project.messages.clone(), project.root.clone());
    let open = s.settings_window.open_file.clone();
    let opens = new.is_none();
    project.runtime.spawn(Box::pin(async move {
        let file = path.clone();
        let written = writes::write(
            &path,
            writes::Place::Data,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || write_now(&file, new.as_ref()),
        );
        match written.await {
            Ok(()) if opens => projects::aside(move || open(&path, Some(&root))),
            Ok(()) => {}
            Err(error) => messages.command_failed(not_written(&path, &error)),
        }
    }));
    Ok(())
}

fn not_written(path: &Path, error: &io::Error) -> ApiError {
    let fix = match writes::Failure::found_in(error) {
        Some(writes::Failure::RefusedToProcess) => writes::refused_once_fix(
            "run the command again in a minute",
            "quit WebCyclone, start it again and run the command again",
        ),
        _ => {
            "allow to write the file and its directory, or put the template into it yourself".into()
        }
    };
    ErrorCode::SettingsUnwritableFile.error(
        format!("file {}", path.display()),
        format!("cannot write the file: {error}"),
        "a file that can be written",
        fix,
    )
}

/// One try. What the person wrote in the file stays as it is: the entry goes after it.
fn write_now(path: &Path, new: Option<&Live>) -> io::Result<()> {
    let mut text = match std::fs::read_to_string(path) {
        Ok(_) if new.is_none() => return Ok(()),
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => NEW_FILE.to_owned(),
        Err(error) => return Err(error),
    };
    if let Some(live) = new {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text += &entry(live);
    }
    write_whole(path, &path.with_extension("toml.partial"), text.as_bytes())
}
