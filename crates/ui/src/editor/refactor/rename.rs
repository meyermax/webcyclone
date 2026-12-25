//! What Rename of a name asks besides the new one (N46, NV-139, NV-140, NV-141, docs/decisions/0187): the key of Rename
//! pressed again over the field in the text opens the dialog with the names that are suggested and with what else is
//! looked for; a new name that meets another one is asked about, and so is the file that has the name of its class. What
//! is renamed is found by [`super::symbol`].

use std::sync::Arc;

use rune::{KeyEvent, TextStyle, Tx, el};
use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths,
    api::{
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
    },
    documents::DocumentService,
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{
    asked::{self, DO_REFACTOR},
    code::Code,
    file_names::has_the_name,
    form::{self, Answer, Field, Form, Next, Tick},
    moving::Wanted,
    paths::{Move, last},
    preview::Pending,
    symbol::{Besides, RENAME_SYMBOL, Rename, Renamed, suggestions},
};
use crate::{
    editor::{
        Editor,
        language::{RENAME, tools},
        syntax::{Kind, is_reserved},
        text,
    },
    palettes::keys::chord,
    window::State,
};

/// The keys of the check boxes.
pub const MENTIONS_ID: &str = "refactor-rename-mentions";
pub const TEXTS_ID: &str = "refactor-rename-texts";
pub const DYNAMIC_ID: &str = "refactor-rename-dynamic";
pub const FILE_ID: &str = "refactor-rename-file";
/// The button that opens the dialog, in the field over the text.
pub const MORE_ID: &str = "refactor-rename-more";

/// A key over the field in the text: the one of Rename opens the dialog. Rune gives F6 to the panes before a field hears
/// of it, so the key is looked at on its way down.
pub(in crate::editor) fn more_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let keymap = project.keymap.keymap();
    let shortcuts = keymap.shortcuts(RENAME);
    let is_it = shortcuts.iter().any(|keys| match keys.keystrokes() {
        [only] => chord(only).is_some_and(|chord| chord.matches_tx(event, tx)),
        _ => false,
    });
    if is_it {
        more(&mut s.editor);
    }
    is_it
}

/// The button of the field in the text.
pub(in crate::editor) fn more_button(look: &Look) -> rune::El {
    let label = t!("editor.refactor.symbol.more").into_owned();
    el().key(MORE_ID)
        .role("button")
        .label(label)
        .px(4.)
        .child(
            rune::text("…")
                .font(TextStyle::new(UI_TEXT_SIZE, 600.))
                .color(look.muted())
                .a11y_hidden(),
        )
        .on_press(|s: &mut State, _: &mut Tx| more(&mut s.editor))
}

/// Whether a text is a name of the code: `a`, `$b`, `#c`.
pub(super) fn is_a_name(name: &str) -> bool {
    let name = name.strip_prefix('#').unwrap_or(name);
    let is_of_it = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    !name.starts_with(|letter: char| letter.is_numeric())
        && !name.is_empty()
        && name.chars().all(is_of_it)
}

/// The dialog in place of the field over the text, with what was typed there.
fn more(editor: &mut Editor) {
    let (Some(renaming), Some(tab)) = (editor.language.tools.renaming(), editor.front()) else {
        return;
    };
    let (typed, range) = (renaming.field.text.clone(), renaming.range.clone());
    let content = tab.snapshot.clone();
    let Some(old) = content.get(range.clone()).map(str::to_owned) else {
        return;
    };
    let path = tab.name.clone();
    let position = text::position(&content, range.start);
    let code = Code::read(&tab.language, content);
    let is_code = code.is_some();
    // A member may have the name of a word of the language.
    let is_a_member = code
        .as_ref()
        .is_some_and(|code| code.syntax.kind(code.syntax.at(&range)) == Kind::Word);
    let mut field = Field::new(t!("editor.refactor.symbol.name").into_owned(), &typed);
    field.offers = code.map_or_else(Vec::new, |code| suggestions(&code, &range));
    // The file is asked about when it may have the name: a class is used in other files too.
    let has_a_file =
        is_code && (old.starts_with(char::is_uppercase) || has_the_name(last(&path), &old));
    let besides = editor.parts.refactor.besides;
    let tick = |key: &str, label: std::borrow::Cow<str>, is_on| Tick {
        key: key.to_owned(),
        label: label.into_owned(),
        is_on,
    };
    let mut ticks = vec![
        tick(
            MENTIONS_ID,
            t!("editor.refactor.dialog.mentions"),
            besides.mentions,
        ),
        tick(TEXTS_ID, t!("editor.refactor.symbol.texts"), besides.texts),
    ];
    if is_code {
        ticks.push(tick(
            DYNAMIC_ID,
            t!("editor.refactor.symbol.dynamic"),
            besides.dynamic,
        ));
    }
    if has_a_file {
        ticks.push(tick(
            FILE_ID,
            t!("editor.refactor.symbol.file"),
            !besides.leaves_the_file,
        ));
    }
    let title = t!("editor.refactor.dialog.rename").into_owned();
    let words = t!("editor.refactor.symbol.text", name = old).into_owned();
    let confirm = t!("editor.refactor.dialog.refactor").into_owned();
    let keys: Vec<String> = ticks.iter().map(|tick| tick.key.clone()).collect();
    let mut form = Form::new(title, words, confirm, move |editor, answer: &Answer| {
        let new = answer.fields.first().cloned().unwrap_or_default();
        if new.is_empty() {
            return Err(t!("editor.refactor.dialog.no_name").into_owned());
        }
        if is_code && (!is_a_name(&new) || !is_a_member && is_reserved(&new)) {
            return Err(t!("editor.refactor.symbol.not_a_name").into_owned());
        }
        let is_on = |key: &str| {
            let at = keys.iter().position(|own| *own == key);
            at.and_then(|at| answer.ticks.get(at)).copied()
        };
        let besides = Besides {
            mentions: is_on(MENTIONS_ID).unwrap_or_default(),
            texts: is_on(TEXTS_ID).unwrap_or_default(),
            dynamic: is_on(DYNAMIC_ID).unwrap_or(besides.dynamic),
            leaves_the_file: is_on(FILE_ID).map_or(besides.leaves_the_file, |is_on| !is_on),
        };
        editor.parts.refactor.besides = besides;
        if new != old {
            let rename = Rename {
                path: path.clone(),
                position,
                new,
                besides,
                previews: answer.previews,
            };
            asked::run(editor, RENAME_SYMBOL, rename.arguments());
        }
        Ok(Next::Done)
    });
    form.fields.push(field);
    form.ticks = ticks;
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    tools::close_rename(editor);
    form::open(editor, form);
}

/// Conflicts Detected: the rename goes on, is looked at in the window Find, or is not made.
pub(super) fn ask_about_conflicts(editor: &mut Editor, pending: Pending) {
    let conflicts = pending.conflicts.iter();
    let lines = conflicts.map(|conflict| format!("{}: {}", conflict.place(), conflict.what));
    let lines = lines.collect();
    let mut pending = Some(pending);
    let mut form = Form::new(
        t!("editor.refactor.conflicts.title").into_owned(),
        t!("editor.refactor.conflicts.text").into_owned(),
        t!("editor.refactor.conflicts.go_on").into_owned(),
        move |editor, answer| {
            let shared = editor.link.as_ref().and_then(|link| link.windows.shared());
            let Some((shared, pending)) = shared.zip(pending.take()) else {
                return Ok(Next::Done);
            };
            if answer.previews {
                shared.show_preview(pending);
            } else {
                shared.hold(pending);
                asked::run(editor, DO_REFACTOR, Vec::new());
            }
            Ok(Next::Done)
        },
    );
    form.lines = lines;
    form.preview = Some(t!("editor.refactor.conflicts.show").into_owned());
    form::open(editor, form);
}

/// The file has the name of what was renamed in it: whether it gets the new one.
fn ask_about_the_file(editor: &mut Editor, change: Move) {
    let (from, to) = (last(&change.from), last(&change.to));
    let mut form = Form::new(
        t!("editor.refactor.file.title").into_owned(),
        t!("editor.refactor.file.text", from = from, to = to).into_owned(),
        t!("editor.refactor.file.rename").into_owned(),
        move |editor, answer| {
            let wanted = Wanted {
                references: true,
                mentions: false,
            };
            let names = [change.from.clone()];
            asked::move_files(editor, &names, &change.to, wanted, answer.previews);
            Ok(Next::Done)
        },
    );
    form.preview = Some(t!("editor.refactor.dialog.preview").into_owned());
    form::open(editor, form);
}

/// A rename by the field in the text.
pub(in crate::editor) struct InPlace {
    paths: Arc<ProjectPaths>,
    old: String,
    new: String,
}

/// What comes after the edits of the server are there.
#[derive(Debug)]
pub(in crate::editor) enum After {
    Made,
    /// Nothing is changed yet: the new name meets another one.
    Conflicts(Box<Pending>),
    /// The names are changed; the file has the old one.
    File(Move),
}

impl InPlace {
    /// The rename whose field is open.
    pub fn of(editor: &Editor) -> Option<Self> {
        let renaming = editor.language.tools.renaming()?;
        let old = editor.front()?.snapshot.get(renaming.range.clone())?;
        Some(Self {
            paths: editor.link.as_ref()?.paths.clone(),
            old: old.to_owned(),
            new: renaming.field.text.clone(),
        })
    }

    /// Makes the edits of the server, unless the person is to be asked first.
    pub async fn apply(
        self,
        documents: &DocumentService,
        edits: Vec<DocumentEdits>,
    ) -> Result<After, ApiError> {
        let renamed = Renamed::read(documents, &edits, &self.old, &self.new).await?;
        let conflicts = renamed.conflicts(documents);
        if !conflicts.is_empty() {
            return Ok(After::Conflicts(Box::new(renamed.pending(conflicts))));
        }
        let file = renamed.file(documents, &self.paths);
        documents.apply(edits).await?;
        Ok(file.map_or(After::Made, After::File))
    }
}

/// The edits of a rename by the field came: what is left to ask.
pub(in crate::editor) fn after(editor: &mut Editor, after: After) {
    match after {
        After::Made => {}
        After::Conflicts(pending) => ask_about_conflicts(editor, *pending),
        After::File(change) => ask_about_the_file(editor, change),
    }
}

#[cfg(test)]
mod tests {
    use super::is_a_name;

    #[test]
    fn n46_what_is_a_name_of_the_code() {
        for name in ["a", "$b1", "_", "#c", "имя"] {
            assert!(is_a_name(name), "{name}");
        }
        for name in ["", "#", "1a", "a b", "a-b", "a.b"] {
            assert!(!is_a_name(name), "{name}");
        }
    }
}
