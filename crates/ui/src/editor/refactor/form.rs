//! A dialog of the refactorings of the code (N46, docs/decisions/0187): fields with what may be put into them, ticks, a
//! list of what is found, and what is done with the answer. The dialogs Rename and Move of a file are older and have
//! their own state in [`super::asked`].

use rune::{Key, KeyEvent, TextEdit};

use crate::editor::{Editor, News};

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
    pub key: String,
    pub label: String,
    pub is_on: bool,
}

/// One of several.
pub struct Choice {
    pub label: String,
    pub options: Vec<String>,
    pub chosen: usize,
}

/// Rows of fields that change their places, go and come.
pub struct Table {
    pub label: String,
    pub columns: Vec<String>,
    pub rows: Vec<Line>,
    /// The words of the button that adds a row.
    pub add: String,
}

pub struct Line {
    /// The number of what it stands for; `None`: it is new.
    pub from: Option<usize>,
    pub cells: Vec<TextEdit>,
}

impl Line {
    pub fn new<'a>(from: Option<usize>, cells: impl Iterator<Item = &'a str>) -> Self {
        Self {
            from,
            cells: cells.map(TextEdit::new).collect(),
        }
    }
}

/// What the person answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// What stands in the fields, without the blanks around it.
    pub fields: Vec<String>,
    pub ticks: Vec<bool>,
    pub choices: Vec<usize>,
    /// The rows of the table, each with what it stood for.
    pub rows: Vec<(Option<usize>, Vec<String>)>,
    /// The second button, which shows what would change.
    pub previews: bool,
}

/// What is done after a look at the disk.
type After = Box<dyn FnOnce(&mut Editor) + Send + Sync>;

/// What is done with an answer; an error is shown under the fields and the dialog stays.
type Then = Box<dyn FnMut(&mut Editor, &Answer) -> Result<Next, String> + Send + Sync>;

/// What comes after an answer that is good so far.
pub enum Next {
    /// It is done: the dialog closes.
    Done,
    /// The disk says whether it can be done.
    Look(Look),
}

/// A look at the disk on a thread of the core: what is wrong is said in the dialog, which closes otherwise.
pub struct Look {
    pub at: Box<dyn FnOnce() -> Result<(), String> + Send>,
    pub then: After,
}

pub struct Form {
    pub title: String,
    /// What it says over the fields.
    pub text: String,
    pub fields: Vec<Field>,
    pub ticks: Vec<Tick>,
    pub choices: Vec<Choice>,
    pub table: Option<Table>,
    /// What was found, a line each.
    pub lines: Vec<String>,
    pub error: Option<String>,
    /// The words of the main button.
    pub confirm: String,
    /// The words of the second button; `None`: there is none.
    pub preview: Option<String>,
    then: Then,
    /// The disk is being looked at: the number of the question, and what is done after it.
    looks: Option<(u64, After)>,
}

impl Form {
    pub fn new(
        title: String,
        text: String,
        confirm: String,
        then: impl FnMut(&mut Editor, &Answer) -> Result<Next, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            title,
            text,
            fields: Vec::new(),
            ticks: Vec::new(),
            choices: Vec::new(),
            table: None,
            lines: Vec::new(),
            error: None,
            confirm,
            preview: None,
            then: Box::new(then),
            looks: None,
        }
    }

    /// Whether the person was answered and the dialog is still there: with an error, or until the disk has said.
    pub fn stays(&self) -> bool {
        self.error.is_some() || self.looks.is_some()
    }

    fn answer(&self, previews: bool) -> Answer {
        let fields = self.fields.iter();
        let said = |edit: &TextEdit| edit.text.trim().to_owned();
        let rows = self.table.iter().flat_map(|table| &table.rows);
        Answer {
            fields: fields.map(|it| said(&it.edit)).collect(),
            choices: self.choices.iter().map(|choice| choice.chosen).collect(),
            rows: rows
                .map(|row| (row.from, row.cells.iter().map(said).collect()))
                .collect(),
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
        Ok(Next::Done) => {
            if editor.parts.refactor.form.is_none() {
                crate::editor::take_focus(editor);
            }
        }
        Ok(Next::Look(Look { at, then })) => {
            let question = editor.parts.refactor.questions + 1;
            editor.parts.refactor.questions = question;
            form.error = None;
            form.looks = Some((question, then));
            editor.parts.refactor.form = Some(form);
            if let Some(link) = &editor.link {
                let send = link.send.clone();
                link.runtime.spawn(Box::pin(async move {
                    let result = at();
                    let _ = send.try_send(News::Looked { question, result });
                }));
            }
        }
        Err(error) => {
            form.error = Some(error);
            editor.parts.refactor.form = Some(form);
        }
    }
    editor.dirty = true;
}

/// The disk was looked at for the dialog, unless another answer was given since.
pub(in crate::editor) fn looked(editor: &mut Editor, question: u64, result: Result<(), String>) {
    let Some(form) = &mut editor.parts.refactor.form else {
        return;
    };
    let Some((_, then)) = form.looks.take_if(|(own, _)| *own == question) else {
        return;
    };
    match result {
        Ok(()) => {
            close(editor);
            then(editor);
        }
        Err(error) => form.error = Some(error),
    }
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

/// A press on one of several.
pub fn choose(editor: &mut Editor, choice: usize, option: usize) {
    let form = editor.parts.refactor.form.as_mut();
    if let Some(choice) = form.and_then(|form| form.choices.get_mut(choice)) {
        choice.chosen = option;
    }
}

fn table(editor: &mut Editor) -> Option<&mut Table> {
    editor.parts.refactor.form.as_mut()?.table.as_mut()
}

/// Adds an empty row; its number.
pub fn add_a_row(editor: &mut Editor) -> Option<usize> {
    let table = table(editor)?;
    let cells = table.columns.iter().map(|_| "");
    table.rows.push(Line::new(None, cells));
    Some(table.rows.len() - 1)
}

/// Takes a row out; the number of the one that is in its place, or before it.
pub fn remove_the_row(editor: &mut Editor, at: usize) -> Option<usize> {
    let table = table(editor)?;
    (at < table.rows.len()).then(|| table.rows.remove(at))?;
    table.rows.len().checked_sub(1).map(|last| at.min(last))
}

/// Moves a row by one; its new number.
pub fn move_the_row(editor: &mut Editor, at: usize, down: bool) -> Option<usize> {
    let table = table(editor)?;
    let to = if down { at + 1 } else { at.checked_sub(1)? };
    (to < table.rows.len()).then(|| table.rows.swap(at, to))?;
    Some(to)
}
