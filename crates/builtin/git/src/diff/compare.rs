//! What a person chooses to compare (U19, docs/decisions/0193): files of the window Project with each other or with an open
//! one, the clipboard with a file or with what is selected in it, two texts that are pasted. No repository is needed, and
//! the tab is the one of every difference. No GPUI.
//!
//! - `git.compare-selected`: the two or three files that are selected in the window Project; of one, a list asks with which
//!   other file;
//! - `git.compare-with`: the file `path` with the file `text`; without `text` a field asks for its path;
//! - `git.compare-with-editor`: the selected file with the one in the active editor;
//! - `git.compare-with-clipboard`: the clipboard with what is selected in the active editor, else with its document;
//! - `git.open-blank-diff`: a tab that two texts are pasted into, `git.diff-paste`, or three (`three.rs`);
//! - `git.diff-swap-sides`: where the focus is in a tab of two (`git-diff-of-two`).

use std::sync::Arc;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    native_views::EditorView,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    positions,
    search::CommandTarget,
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use super::{
    DiffKey,
    commands::argument,
    texts::Given,
    three::{COMPARE_THREE, LEFT, MIDDLE, RIGHT, THREE_SIDES, ThreeKey, VIEW},
};
use crate::Git;

pub const COMPARE_SELECTED: &str = "git.compare-selected";
pub const COMPARE_WITH_EDITOR: &str = "git.compare-with-editor";
pub const COMPARE_WITH_CLIPBOARD: &str = "git.compare-with-clipboard";
pub const OPEN_BLANK: &str = "git.open-blank-diff";
pub const COMPARE_WITH: &str = "git.compare-with";
/// The list of the open files, and the field for the path of another one.
pub const FILES: &str = "git.files-to-compare";
pub const FILE: &str = "git.file-to-compare";
/// In a tab of a difference.
pub const SWAP_SIDES: &str = "git.diff-swap-sides";
pub const PASTE: &str = "git.diff-paste";
/// The keys a tab puts into its key context: its sides are no versions of one file; it takes pasted texts.
pub const OF_TWO: &str = "git-diff-of-two";
pub const BLANK: &str = "git-diff-blank";

const PROJECT: &str = "project-tree.project";
const ON_A_FILE: &str = "tool-window == project-tree.project && project-element == file";
const IN_A_DIFF_OF_TWO: &str = "view == git.diff && git-diff-of-two";
const IN_A_BLANK_DIFF: &str = "view == git.diff && git-diff-blank";
const TAKES_PASTED: &str = "(view == git.diff || view == git.three-sides) && git-diff-blank";

/// The selected row of a tool window, and all of them when there are several (docs/decisions/0147, 0189).
const ELEMENT: &str = "element";
const ELEMENTS: &str = "elements";
const PATH: &str = "path";
/// What a field gives to its command.
const TEXT: &str = "text";

const NO_EDITOR: &str = "git.no-editor-to-compare";
const EMPTY_CLIPBOARD: &str = "git.no-text-in-the-clipboard";
const TOO_MANY: &str = "git.too-many-to-compare";

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters: &[_]| {
        let parameter = |(name, kind, required): &(&str, ValueKind, bool)| Parameter {
            name: (*name).into(),
            kind: *kind,
            required: *required,
        };
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: parameters.iter().map(parameter).collect(),
        })
    };
    let item = |command: &str, menu, group, order| {
        Contribution::from(MenuItem {
            command: command.into(),
            menu,
            group,
            order,
        })
    };
    let notification = |id: &str, text: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text.into(),
            actions: Vec::new(),
        })
    };
    let element = (ELEMENT, ValueKind::Text, false);
    let elements = (ELEMENTS, ValueKind::Texts, false);
    let project = || Menu::ToolWindow(PROJECT.into());
    vec![
        command(
            COMPARE_SELECTED,
            "commands.compare-selected",
            Some(ON_A_FILE),
            &[element, elements],
        ),
        command(
            COMPARE_WITH_EDITOR,
            "commands.compare-with-editor",
            Some(ON_A_FILE),
            &[element],
        ),
        command(
            COMPARE_WITH,
            "commands.compare-with",
            None,
            &[
                (PATH, ValueKind::Text, true),
                (TEXT, ValueKind::Text, false),
            ],
        ),
        command(
            COMPARE_WITH_CLIPBOARD,
            "commands.compare-with-clipboard",
            None,
            &[],
        ),
        command(OPEN_BLANK, "commands.open-blank-diff", None, &[]),
        command(
            SWAP_SIDES,
            "commands.diff-swap-sides",
            Some(IN_A_DIFF_OF_TWO),
            &[],
        ),
        command(PASTE, "commands.diff-paste", Some(TAKES_PASTED), &[]),
        command(
            THREE_SIDES,
            "commands.diff-three-sides",
            Some(IN_A_BLANK_DIFF),
            &[],
        ),
        EditorView { id: VIEW.into() }.into(),
        command(
            COMPARE_THREE,
            "commands.compare-three",
            None,
            &[LEFT, MIDDLE, RIGHT].map(|side| (side, ValueKind::Text, true)),
        ),
        // Before Show Diff of the same group, as the reference has them.
        item(COMPARE_SELECTED, project(), 70, -20),
        item(COMPARE_WITH_EDITOR, project(), 70, -10),
        // A group of its own at the end of the menu of the text.
        item(COMPARE_WITH_CLIPBOARD, Menu::Editor, 70, 10),
        PickList {
            id: FILES.into(),
            title_key: "compare.title".into(),
            placeholder_key: Some("compare.placeholder".into()),
        }
        .into(),
        TextPrompt {
            id: FILE.into(),
            title_key: "compare.title".into(),
            placeholder_key: Some("compare.path".into()),
            command: COMPARE_WITH.into(),
        }
        .into(),
        notification(NO_EDITOR, "notifications.no-editor-to-compare"),
        notification(EMPTY_CLIPBOARD, "notifications.no-text-in-the-clipboard"),
        notification(TOO_MANY, "notifications.too-many-to-compare"),
    ]
}

fn text_of<'a>(args: &'a [Argument], name: &str) -> Option<&'a str> {
    match argument(args, name)? {
        Value::Text(text) => Some(text),
        _ => None,
    }
}

/// The files that are selected in the window Project, in its order.
fn selected(args: &[Argument]) -> Vec<String> {
    match argument(args, ELEMENTS) {
        Some(Value::Texts(files)) if !files.is_empty() => files.clone(),
        _ => text_of(args, ELEMENT)
            .map(str::to_owned)
            .into_iter()
            .collect(),
    }
}

impl Git {
    /// Does a command of this file; `None` for another one.
    pub(crate) async fn compare_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            COMPARE_SELECTED => match selected(args).as_slice() {
                [] => Ok(()),
                [file] => {
                    self.host
                        .pick_lists
                        .show(FILES.into(), Some(file.clone()), PickAnchor::Center)
                }
                [old, new] => self.open_diff(&DiffKey::files(old, new), true),
                [left, middle, right] => {
                    let files = [left, middle, right].map(String::clone);
                    self.open_three(&ThreeKey::Files(files))
                }
                _ => self.say(TOO_MANY),
            },
            COMPARE_THREE => {
                let mut files = [LEFT, MIDDLE, RIGHT]
                    .map(|side| text_of(args, side).unwrap_or_default().to_owned());
                for file in &mut files {
                    *file = self.in_project(file).await;
                }
                self.open_three(&ThreeKey::Files(files))
            }
            COMPARE_WITH_EDITOR => {
                let active = self.host.documents.active().map(|active| active.path);
                match (text_of(args, ELEMENT), active) {
                    (Some(file), Some(active)) if file != active => {
                        self.open_diff(&DiffKey::files(file, active), true)
                    }
                    _ => self.say(NO_EDITOR),
                }
            }
            COMPARE_WITH => self.compare_with(args).await,
            COMPARE_WITH_CLIPBOARD => self.compare_with_clipboard().await,
            OPEN_BLANK => {
                let mut keys = (1..).map(DiffKey::blank);
                let key = keys
                    .find(|key| !self.diff_tabs.shows(key))
                    .expect("a number");
                self.show_given(key, Given::blank())
            }
            _ => return None,
        })
    }

    /// The file `path` with the one the person typed; a path that is no file is asked for again.
    async fn compare_with(&self, args: &[Argument]) -> Result<(), ApiError> {
        let path = text_of(args, PATH).unwrap_or_default();
        let ask = |typed: &str, error| {
            let arguments = vec![Argument::new(PATH, path)];
            let dialogs = &self.host.dialogs;
            dialogs.ask_text(FILE.into(), typed.into(), error, arguments)
        };
        let Some(typed) = text_of(args, TEXT) else {
            return ask(path, None);
        };
        let other = self.in_project(typed.trim()).await;
        let documents = &self.host.documents;
        // A binary file is one: the tab says that it is.
        let there = other != path
            && match documents.read(other.clone()).await {
                Ok(_) => true,
                Err(error) => error.code == "documents.not-text",
            };
        match there {
            true => self.open_diff(&DiffKey::files(path, other), true),
            false => ask(typed, Some(Message::new("compare.no-such-file"))),
        }
    }

    /// The clipboard at the left; at the right what is selected in the active editor, else its document, which can be
    /// edited.
    async fn compare_with_clipboard(&self) -> Result<(), ApiError> {
        let documents = &self.host.documents;
        // Before the clipboard is asked: the person goes on in the meantime.
        let active = documents.active().and_then(|active| {
            let text = documents.text(active.path.clone())?;
            (text.version == active.version).then_some((active, text.text))
        });
        let Some((active, text)) = active else {
            return self.say(NO_EDITOR);
        };
        let Some(clipboard) = self.clipboard_to_compare().await? else {
            return Ok(());
        };
        let lines = positions::Lines::new(&text);
        let selected = &text[lines.offsets(&text, active.selection)];
        let (key, new) = match selected {
            "" => (DiffKey::clipboard(active.path.clone()), None),
            selected => (
                DiffKey::selection(active.path.clone()),
                Some(selected.into()),
            ),
        };
        let given = Given {
            old: Some(clipboard),
            new,
            language: documents.language_of(active.path),
        };
        self.show_given(key, given)
    }

    /// Opens the tab of texts that came with a command, or shows the new ones in the one there is.
    pub(crate) fn show_given(&self, key: DiffKey, given: Given) -> Result<(), ApiError> {
        self.texts.keep(key.clone(), given, &self.diff_tabs);
        // A tab that is open reads the new text.
        self.changes.file(&key.path);
        self.open_diff(&key, true)
    }

    /// Swap Sides: the key of the comparison the other way round, with its texts.
    pub(crate) fn swap_sides(&self, key: &DiffKey) -> Option<DiffKey> {
        let swapped = key.swapped()?;
        self.texts.swap(key, swapped.clone(), &self.diff_tabs);
        // A tab of pasted texts keeps its key.
        self.changes.file(&swapped.path);
        Some(swapped)
    }

    pub(crate) async fn paste_into(&self, key: &DiffKey, old: bool) -> Result<(), ApiError> {
        if let Some(text) = self.clipboard_to_compare().await? {
            self.texts.paste(key, old, text, &self.diff_tabs);
            self.changes.file(&key.path);
        }
        Ok(())
    }

    /// The text of the clipboard; the person is told when there is none.
    pub(super) async fn clipboard_to_compare(&self) -> Result<Option<Arc<str>>, ApiError> {
        let clipboard = self.host.clipboard.read_text().await?;
        let text = clipboard.filter(|text| !text.is_empty());
        if text.is_none() {
            self.say(EMPTY_CLIPBOARD)?;
        }
        Ok(text.as_deref().map(in_lines))
    }

    /// The files the selected one can be compared with: the one in the active editor, the other open ones, and a field
    /// for the path of any other.
    pub(crate) fn compare_items(&self, list: &str, context: Option<&str>) -> Option<Vec<PickItem>> {
        if list != FILES {
            return None;
        }
        let path = context.unwrap_or_default();
        let documents = &self.host.documents;
        let active = documents.active().map(|active| active.path);
        let mut open: Vec<String> = Vec::new();
        let all = documents.open_documents().into_iter();
        for file in active.into_iter().chain(all.map(|document| document.path)) {
            if file != path && !open.contains(&file) {
                open.push(file);
            }
        }
        let item = |label, detail, arguments| PickItem {
            label,
            detail,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: COMPARE_WITH.into(),
                arguments,
            },
        };
        let mut items: Vec<PickItem> = Vec::new();
        for file in open {
            let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
            let arguments = vec![
                Argument::new(PATH, path),
                Argument::new(TEXT, file.as_str()),
            ];
            items.push(item(Label::Data(name), Some(file), arguments));
        }
        items.push(item(
            Label::Message(Message::new("compare.another-file")),
            None,
            vec![Argument::new(PATH, path)],
        ));
        Some(items)
    }
}

/// The text with the line breaks of a document, `\n`: a clipboard of another program has its own.
fn in_lines(text: &str) -> Arc<str> {
    match text.contains('\r') {
        true => text.replace("\r\n", "\n").replace('\r', "\n").into(),
        false => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U19: the files are the selected ones in the order of the window, or the one row there is.
    #[test]
    fn u19_the_files_to_compare_are_the_selected_ones() {
        let one = || Argument::new(ELEMENT, "b.ts");
        let several = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
            Argument::new(ELEMENTS, files)
        };
        assert_eq!(selected(&[]), [""; 0]);
        assert_eq!(selected(&[one()]), ["b.ts"]);
        assert_eq!(selected(&[one(), several(&[])]), ["b.ts"]);
        let both = [one(), several(&["a.ts", "b.ts"])];
        assert_eq!(selected(&both), ["a.ts", "b.ts"]);
    }

    /// ED-55: the line breaks of the clipboard are no difference.
    #[test]
    fn u19_ed55_the_line_breaks_of_the_clipboard_are_the_ones_of_a_document() {
        assert_eq!(&*in_lines("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(&*in_lines("a\nb"), "a\nb");
    }
}
