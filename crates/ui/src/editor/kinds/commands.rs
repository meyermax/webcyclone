//! The commands about the kind of the file (docs/decisions/0177): the ones of the viewer of pictures and Open in External
//! Editor (E49), the ones of the indentation and of the type of the file (E52), the highlighting level and the
//! read-only attribute (E57).

use std::path::PathBuf;

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Command,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    native_views::EditorView,
};

use super::{level, lists, lock, of_plugins, own_types, picture, servers, settings, types, viewer};
use crate::{
    editor::{Editor, language::tools, menu::items::OPENING, no_editor, requests::Where},
    tool_windows::Native,
    window::State,
};

/// The picture of an SVG, whose tab has its text, in the split at the right.
pub const SHOW_PICTURE: &str = "editor.show-picture";
/// The file in the application the system has for it.
pub const OPEN_IN_EXTERNAL_EDITOR: &str = "editor.open-in-external-editor";

/// The commands of the viewer are for its tab only.
const IN_THE_VIEWER: &str = "view == editor.picture";
const IN_A_TEXT: &str = "editor";
const IN_A_TAB: &str = "editor || view == editor.picture";

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let of_the_viewer = viewer::COMMANDS
        .iter()
        .map(|(id, title_key)| (*id, *title_key, Some(IN_THE_VIEWER)));
    let others = [
        (
            SHOW_PICTURE,
            "editor.kinds.commands.show_picture",
            Some(IN_A_TEXT),
        ),
        (
            OPEN_IN_EXTERNAL_EDITOR,
            "editor.kinds.commands.open_in_external_editor",
            Some(IN_A_TAB),
        ),
        // The status bar runs it wherever the focus is.
        (
            lists::CHOOSE_INDENTATION,
            "editor.kinds.commands.choose_indentation",
            None,
        ),
        (
            lists::CONVERT_TO_SPACES,
            "editor.kinds.commands.convert_to_spaces",
            Some(IN_A_TEXT),
        ),
        (
            lists::CONVERT_TO_TABS,
            "editor.kinds.commands.convert_to_tabs",
            Some(IN_A_TEXT),
        ),
        (
            lists::AUTO_INDENT_LINES,
            "editor.kinds.commands.auto_indent_lines",
            Some(IN_A_TEXT),
        ),
        (
            lists::OVERRIDE_FILE_TYPE,
            "editor.kinds.commands.override_file_type",
            Some(IN_A_TEXT),
        ),
        (
            lists::ASSOCIATE_WITH_FILE_TYPE,
            "editor.kinds.commands.associate_with_file_type",
            Some(IN_A_TEXT),
        ),
        (
            own_types::EDIT,
            "editor.kinds.commands.edit_file_types",
            None,
        ),
        (
            level::HIGHLIGHTING_LEVEL,
            "editor.kinds.commands.highlighting_level",
            Some(IN_A_TEXT),
        ),
        // The status bar runs these two wherever the focus is.
        (
            servers::CHOOSE,
            "editor.kinds.commands.choose_typescript_server",
            None,
        ),
        (
            lock::TOGGLE_READ_ONLY,
            "editor.kinds.commands.toggle_read_only",
            None,
        ),
    ];
    let commands = of_the_viewer.chain(others);
    let commands = commands.map(|(id, title_key, condition)| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(Into::into),
            parameters: Vec::new(),
        }
        .into()
    });
    let view = EditorView {
        id: viewer::VIEW.into(),
    };
    let item = MenuItem {
        command: SHOW_PICTURE.into(),
        menu: Menu::Editor,
        group: OPENING,
        order: 20,
    };
    let others = [
        view.into(),
        item.into(),
        types::contribution().into(),
        of_plugins::contribution().into(),
        servers::contribution().into(),
    ];
    let settings = settings::contributions().map(Contribution::from);
    commands.chain(others).chain(settings).collect()
}

/// Runs a command of the kinds; `None`: it is not one of them.
pub(in crate::editor) fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    let is_of_the_viewer = viewer::COMMANDS.iter().any(|(id, _)| *id == command);
    if is_of_the_viewer {
        let front = s.editor.front_view();
        return Some(match front.map(|tab| (tab.view.as_str(), &tab.native)) {
            Some((viewer::VIEW, Native::View(view))) => view.run(command, Vec::new()),
            _ => Err(no_editor(command)),
        });
    }
    let is_done = match command {
        lists::CHOOSE_INDENTATION => Some(lists::choose_indentation(s)),
        lists::CONVERT_TO_SPACES => Some(lists::convert(&mut s.editor, false)),
        lists::CONVERT_TO_TABS => Some(lists::convert(&mut s.editor, true)),
        lists::AUTO_INDENT_LINES => Some(lists::auto_indent(&mut s.editor)),
        lists::OVERRIDE_FILE_TYPE => Some(lists::choose_type(s, false)),
        lists::ASSOCIATE_WITH_FILE_TYPE => Some(lists::choose_type(s, true)),
        level::HIGHLIGHTING_LEVEL => Some(level::choose(s)),
        lock::TOGGLE_READ_ONLY => Some(lock::toggle(&mut s.editor)),
        _ => None,
    };
    if let Some(is_done) = is_done {
        return Some(is_done.then_some(()).ok_or_else(|| no_editor(command)));
    }
    match command {
        own_types::EDIT => return Some(own_types::edit(s)),
        servers::CHOOSE => {
            if !servers::choose(s) {
                let words = t!("editor.kinds.servers.none").into_owned();
                tools::say(&mut s.editor, words);
            }
        }
        SHOW_PICTURE => {
            let Some(tab) = s.editor.front() else {
                return Some(Err(no_editor(command)));
            };
            if picture::is_picture(&tab.name) {
                let opened = viewer::Opened {
                    name: tab.name.clone(),
                    file: tab.file.clone(),
                    read: None,
                };
                viewer::open(s, opened, Where::RightSplit);
            }
        }
        OPEN_IN_EXTERNAL_EDITOR => {
            let Some(file) = file_in_front(&s.editor) else {
                return Some(Err(no_editor(command)));
            };
            open_outside(&s.editor, file);
        }
        _ => return None,
    }
    Some(Ok(()))
}

/// The file of the document or of the picture in front.
pub(in crate::editor) fn file_in_front(editor: &Editor) -> Option<PathBuf> {
    if let Some(tab) = editor.front() {
        return Some(tab.file.clone());
    }
    let view = editor.front_view().filter(|tab| tab.view == viewer::VIEW)?;
    editor.link.as_ref()?.paths.absolute(&view.key).ok()
}

/// The system starts the application: it may take a while, so a thread of the core waits for it.
pub(in crate::editor) fn open_outside(editor: &Editor, file: PathBuf) {
    let Some(link) = &editor.link else {
        return;
    };
    let open = editor.parts.kinds.open_outside.clone();
    let root = link.paths.root().to_owned();
    link.runtime.spawn(Box::pin(async move {
        open(&file, Some(&root));
    }));
}
