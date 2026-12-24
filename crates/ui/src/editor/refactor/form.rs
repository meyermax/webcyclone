//! A dialog of the refactorings of the code (N46, docs/decisions/0187): fields with what may be put into them, ticks, a
//! list of what is found, and what is done with the answer. The dialogs Rename and Move of a file are older and have
//! their own state in [`super::asked`].

use rune::{Key, KeyEvent, TextEdit};

use crate::editor::Editor;

/// A field of a dialog.
pub struct Field {
    pub label: String,
    pub edit: TextEdit,
    /// What may stand in it: chosen by the keys or by a press.
    pub offers: Vec<String>,
    pub chosen: Option<usize>,
}

impl Field {
    /// With a text that is selected: typing replaces it.
    pub fn new(label: String, text: &str) -> Self {
        let mut edit = TextEdit::new(text);
        edit.set_selection(0, text.len());
        Self {
            label,
            edit,
            offers: Vec::new(),
            chosen: None,
        }
    }

    fn take(&mut self, offer: usize) {
        if let Some(offer) = self.offers.get(offer) {
            self.edit = TextEdit::new(offer.as_str());
            self.edit.set_selection(offer.len(), offer.len());
        }
        self.chosen = None;
    }
}

/// A check box.
pub struct Tick {
    /// The key of its element, for the tests.
    pub key: &'static str,
    pub label: String,
    pub is_on: bool,
}

/// What the person answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// What stands in the fields, without the blanks around it.
    pub fields: Vec<String>,
    pub ticks: Vec<bool>,
    /// The second button, which shows what would change.
    pub previews: bool,
}

/// What is done with an answer; an error is shown under the fields and the dialog stays.
type Then = Box<dyn FnMut(&mut Editor, &Answer) -> Result<(), String> + Send + Sync>;

pub struct Form {
    pub title: String,
    /// What it says over the fields.
    pub text: String,
    pub fields: Vec<Field>,
    pub ticks: Vec<Tick>,
    /// What was found, a line each.
    pub lines: Vec<String>,
    pub error: Option<String>,
    /// The words of the main button.
    pub confirm: String,
    /// The words of the second button; `None`: there is none.
    pub preview: Option<String>,
    then: Then,
}

impl Form {
    pub fn new(
        title: String,
        text: String,
        confirm: String,
        then: impl FnMut(&mut Editor, &Answer) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            title,
            text,
            fields: Vec::new(),
            ticks: Vec::new(),
            lines: Vec::new(),
            error: None,
            confirm,
            preview: None,
            then: Box::new(then),
        }
    }

    fn answer(&self, previews: bool) -> Answer {
        let fields = self.fields.iter();
        Answer {
            fields: fields.map(|it| it.edit.text.trim().to_owned()).collect(),
            ticks: self.ticks.iter().map(|tick| tick.is_on).collect(),
            previews,
        }
    }
}

/// Opens a dialog; one that was open goes.
pub fn open(editor: &mut Editor, form: Form) {
    editor.language.close();
    editor.parts.refactor.form = Some(form);
    editor.dirty = true;
}

/// Closes the dialog and gives the focus back to the text.
pub fn close(editor: &mut Editor) {
    if editor.parts.refactor.form.take().is_some() {
        crate::editor::take_focus(editor);
        editor.dirty = true;
    }
}

/// A button: the answer is done, or the dialog says why not.
pub fn answer(editor: &mut Editor, previews: bool) {
    // What is done may open another dialog.
    let Some(mut form) = editor.parts.refactor.form.take() else {
        return;
    };
    let answer = form.answer(previews);
    match (form.then)(editor, &answer) {
        Ok(()) => {
            if editor.parts.refactor.form.is_none() {
                crate::editor::take_focus(editor);
            }
        }
        Err(error) => {
            form.error = Some(error);
            editor.parts.refactor.form = Some(form);
        }
    }
    editor.dirty = true;
}

/// A key in the field `at`. Whether it was taken.
pub fn key(editor: &mut Editor, at: usize, event: &KeyEvent) -> bool {
    let form = editor.parts.refactor.form.as_mut();
    let Some(field) = form.and_then(|form| form.fields.get_mut(at)) else {
        return false;
    };
    match event.key {
        Key::Enter => match field.chosen {
            Some(chosen) => field.take(chosen),
            None => answer(editor, false),
        },
        Key::Down | Key::Up if !field.offers.is_empty() => {
            let last = field.offers.len() - 1;
            field.chosen = match (field.chosen, &event.key) {
                (None, Key::Down) => Some(0),
                (None, _) => Some(last),
                (Some(at), Key::Down) => (at < last).then_some(at + 1),
                (Some(at), _) => at.checked_sub(1),
            };
        }
        _ => return false,
    }
    true
}

/// A press on something that may stand in a field.
pub fn take_the_offer(editor: &mut Editor, field: usize, offer: usize) {
    let form = editor.parts.refactor.form.as_mut();
    if let Some(field) = form.and_then(|form| form.fields.get_mut(field)) {
        field.take(offer);
    }
}

/// A press on a check box.
pub fn turn(editor: &mut Editor, tick: usize) {
    let form = editor.parts.refactor.form.as_mut();
    if let Some(tick) = form.and_then(|form| form.ticks.get_mut(tick)) {
        tick.is_on = !tick.is_on;
    }
}
