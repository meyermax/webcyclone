//! The code of a place beside a list of places (N7, N9, docs/decisions/0182): a view of its own that any list takes —
//! Find in Files, the tool window Find, Problems. The list says which place is chosen ([`Preview::show`]); the preview
//! reads the file on a thread of the core, shows it with its colors and the numbers of its lines, marks what was found
//! and puts its line in the middle.
//!
//! It is no tab: a file that is only looked at gets no document in the editor, and the plugins hear nothing of it. The
//! text is the one of the document when the file is open, with what is not saved. A preview that is made
//! [`editable`](Preview::editable) changes the file ([`editing`]).
//!
//! A list keeps a [`Preview`] in its state, made with the key of its element and with the way from the state of the
//! window to it, gives it to [`poll`] in each frame, an editable one to [`follow`] too, and puts [`view`] where it wants
//! the code. A list of a tool window has all of that from [`beside`]: it only says the place of its selected row.

pub mod beside;
mod editing;
mod view;

use std::{cell::Cell, ops::Range, rc::Rc, sync::Arc};

use rune::{TextEdit, Tx};
use rust_i18n::t;
use webcyclone_core::api::{
    documents::Documents as _, errors::ApiError, languages::Location, positions::Lines,
};

pub use editing::{Shift, follow};
pub use view::view;

use crate::{
    bell::Bell,
    editor::{data::language_of, kinds::lock},
    project::Project,
    window::State,
};

#[cfg(test)]
mod tests;

/// The way from the state of the window to a preview of a list; `None` when the list is gone.
pub type Mine = fn(&mut State) -> Option<&mut Preview>;

/// The code of the chosen place of a list.
pub struct Preview {
    /// The key of its element: the keys of its parts begin with it.
    key: &'static str,
    mine: Mine,
    /// The place that is to be shown.
    wanted: Option<Location>,
    shown: Shown,
    reading: Option<Reading>,
    /// The place is to come to the middle; the number of these jumps so far.
    jump: Option<Jump>,
    jumps: u64,
    /// The place comes to the top, not to the middle.
    is_top: bool,
    /// Where the text is scrolled to and how high its viewport is, as its last frame drew it.
    sight: Rc<Sight>,
    /// `None`: the code is only shown.
    editing: Option<editing::Editing>,
}

/// A file on its way.
struct Reading {
    path: String,
    text: async_channel::Receiver<Result<OnDisk, ApiError>>,
}

/// The text of a file, and whether it has the read-only attribute.
struct OnDisk {
    text: String,
    is_read_only: bool,
}

/// A jump to a place: the frame after it knows the size of the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    Asked,
    /// The view has the element of the place, and the window was asked to go there.
    Going,
}

#[derive(Default)]
struct Sight {
    scroll: Cell<f32>,
    height: Cell<f32>,
}

/// What the preview shows.
enum Shown {
    Nothing,
    Reading,
    /// Why the file cannot be shown.
    Failed(String),
    File(Box<File>),
}

/// The file that is shown.
struct File {
    path: String,
    language: &'static str,
    edit: TextEdit,
    text: Arc<str>,
    lines: Lines,
    /// What was found, as byte ranges of the text; the first one is the chosen place.
    marks: Vec<Range<usize>>,
    /// The line of the chosen place.
    line: usize,
    /// The text the disk has, as far as an editable preview knows; `None` while the file is open in a tab.
    on_disk: Option<Arc<str>>,
    /// The text of the tab of the file that was seen last.
    of_tab: Option<Arc<str>>,
    is_read_only: bool,
    /// Nothing can be typed in it.
    is_locked: bool,
}

impl Preview {
    pub fn new(key: &'static str, mine: Mine) -> Self {
        Self {
            key,
            mine,
            wanted: None,
            shown: Shown::Nothing,
            reading: None,
            jump: None,
            jumps: 0,
            is_top: false,
            sight: Rc::default(),
            editing: None,
        }
    }

    /// A preview whose place comes to the top of it: a declaration is read from its first line (N4, docs/decisions/0186).
    pub fn from_the_top(self) -> Self {
        Self {
            is_top: true,
            ..self
        }
    }

    /// Shows a place; `None`: nothing is chosen. A file that is not shown yet is read on a thread of the core (AR-4),
    /// and the one that is shown stays until then.
    pub fn show(&mut self, place: Option<&Location>, project: &Project, bell: &Bell) {
        if self.wanted.as_ref() == place {
            return;
        }
        self.wanted = place.cloned();
        let is_shown =
            |place: &Location| matches!(&self.shown, Shown::File(file) if file.path == place.path);
        if !place.is_some_and(is_shown) {
            self.flush(project, bell);
        }
        let Some(place) = place else {
            self.reading = None;
            self.shown = Shown::Nothing;
            return;
        };
        if matches!(&self.shown, Shown::File(file) if file.path == place.path) {
            self.reading = None;
            self.mark();
            return;
        }
        if matches!(&self.reading, Some(reading) if reading.path == place.path) {
            return;
        }
        if !matches!(self.shown, Shown::File(_)) {
            self.shown = Shown::Reading;
        }
        let (sender, text) = async_channel::bounded(1);
        let (documents, bell, path) = (project.documents.clone(), bell.clone(), place.path.clone());
        let file = project.paths.absolute(&path);
        let written = self.written();
        project.runtime.spawn(Box::pin(async move {
            if let Some(written) = written {
                // It is never sent to: this is the end of the last write, maybe of this file.
                let _ = written.recv().await;
            }
            let read = documents.read(path).await.map(|text| OnDisk {
                text,
                is_read_only: file.is_ok_and(|file| lock::is_read_only(&file).unwrap_or(false)),
            });
            if sender.send(read).await.is_ok() {
                bell.ring();
            }
        }));
        self.reading = Some(Reading {
            path: place.path.clone(),
            text,
        });
    }

    /// Whether the person works in the code.
    pub fn is_focused(&self) -> bool {
        matches!(&self.shown, Shown::File(file) if file.edit.focused)
    }

    /// The file is another one now: it is read again, for the same place.
    fn read_again(&mut self, project: &Project, bell: &Bell) {
        let Some(wanted) = self.wanted.clone() else {
            return;
        };
        self.forget(&wanted.path);
        self.wanted = None;
        self.show(Some(&wanted), project, bell);
    }

    /// The file was changed: it is read again with the next place. The text before stays until then.
    pub fn forget(&mut self, path: &str) {
        if let Shown::File(file) = &mut self.shown
            && file.path == path
        {
            file.path.clear();
            // Nothing of it is written any more.
            file.on_disk = None;
            self.wanted = None;
        }
        if matches!(&self.reading, Some(reading) if reading.path == path) {
            self.reading = None;
            self.wanted = None;
        }
    }

    /// Takes the file that was read. Whether there is something new to draw.
    pub fn poll(&mut self) -> bool {
        let Some(reading) = &self.reading else {
            return false;
        };
        let Ok(read) = reading.text.try_recv() else {
            return false;
        };
        let path = self.reading.take().map(|reading| reading.path);
        let path = path.unwrap_or_default();
        self.shown = match read {
            Ok(read) => Shown::File(Box::new(File::new(path, read))),
            Err(error) => {
                Shown::Failed(t!("code_preview.unreadable", reason = error.message).into_owned())
            }
        };
        self.mark();
        true
    }

    /// Marks the wanted place in the file that is shown and goes to it.
    fn mark(&mut self) {
        let (Shown::File(file), Some(wanted)) = (&mut self.shown, &self.wanted) else {
            return;
        };
        let range = file.lines.offsets(&file.text, wanted.range);
        file.line = wanted.range.start.line as usize;
        file.edit.set_selection(range.start, range.start);
        file.marks = vec![range];
        self.jump = Some(Jump::Asked);
    }

    /// Asks the window to put the place in the middle, a frame after the text is there. Whether the view has to be built
    /// again.
    pub fn tick(&mut self, tx: &mut Tx) -> bool {
        match self.jump {
            None => false,
            Some(Jump::Asked) => {
                self.jumps += 1;
                self.jump = Some(Jump::Going);
                match self.is_top {
                    true => tx.scroll_key_to(self.place_key(), 0.),
                    false => tx.scroll_center_unless_visible_in_instant(
                        self.scroll_key(),
                        self.place_key(),
                    ),
                }
                true
            }
            Some(Jump::Going) => {
                self.jump = None;
                true
            }
        }
    }

    /// The place that is to be shown, whether its file was read or not.
    pub fn wanted(&self) -> Option<&Location> {
        self.wanted.as_ref()
    }

    /// The path of the file that is shown and the line of the chosen place, from 0.
    pub fn place(&self) -> Option<(&str, usize)> {
        match &self.shown {
            Shown::File(file) => Some((&file.path, file.line)),
            _ => None,
        }
    }

    /// The text of the file that is shown.
    pub fn text(&self) -> Option<&str> {
        match &self.shown {
            Shown::File(file) => Some(&file.edit.text),
            _ => None,
        }
    }

    /// The parts of the text that are marked as found.
    pub fn marked(&self) -> Vec<&str> {
        match &self.shown {
            Shown::File(file) => {
                let marks = file.marks.iter();
                marks.filter_map(|at| file.text.get(at.clone())).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The key of the viewport of the text, of the text itself, of the title with the name of the file.
    pub fn scroll_key(&self) -> String {
        format!("{}-scroll", self.key)
    }

    pub fn text_key(&self) -> String {
        format!("{}-text", self.key)
    }

    pub fn title_key(&self) -> String {
        format!("{}-title", self.key)
    }

    /// The element of the place in the text: another one for each jump, since Rune moves an element that stays by a
    /// spring, and the scroll would stop on the way.
    fn place_key(&self) -> String {
        format!("{}-place-{}", self.key, self.jumps)
    }
}

impl File {
    fn new(path: String, read: OnDisk) -> Self {
        let language = language_of(&path);
        let text: Arc<str> = read.text.into();
        Self {
            language,
            lines: Lines::new(&text),
            edit: TextEdit::new(&*text),
            on_disk: Some(text.clone()),
            of_tab: None,
            is_read_only: read.is_read_only,
            is_locked: read.is_read_only,
            text,
            marks: Vec::new(),
            line: 0,
            path,
        }
    }
}

/// What the preview of a list has to do in each frame. Whether it changed.
pub fn poll(preview: &mut Preview, tx: &mut Tx) -> bool {
    let changed = preview.poll();
    preview.tick(tx) || changed
}
