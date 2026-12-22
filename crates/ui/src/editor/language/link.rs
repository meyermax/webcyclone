//! The name under the pointer while Cmd is held (Ctrl elsewhere): underlined when its declaration is known, so the
//! person sees that a click goes there (docs/decisions/0033). A name is asked about once: the question is dropped when
//! the pointer goes to another name and when the text changes. Not when the pointer leaves the text: Rune says so for the
//! time of a press too.

use std::ops::Range as Offsets;

use rune::{Mods, TextDecoration};
use webcyclone_core::{
    Answer,
    api::{
        errors::ApiError,
        languages::{Location, Target},
    },
};
use webcyclone_view_api::Look;

use super::{Said, ask::Question, completion::is_part_of_a_name, here, word_end, word_start};
use crate::editor::{Editor, text};

/// A name of a version of the text, in its bytes.
type Name = (u32, Offsets<usize>);

/// What the pointer and the key say, and the name that is underlined.
#[derive(Default)]
pub struct Link {
    held: bool,
    pointer: Option<usize>,
    asking: Option<(Name, Question)>,
    /// What the provider said of the name asked about last: whether it has a declaration.
    known: Option<(Name, bool)>,
}

impl Link {
    /// The name that a click goes from: the one under the pointer, while the key is held.
    pub fn name(&self) -> Option<Offsets<usize>> {
        let pointer = self.pointer.filter(|_| self.held)?;
        let ((_, name), leads) = self.known.as_ref()?;
        (*leads && name.contains(&pointer)).then(|| name.clone())
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The text is another one, or another document is in front: what the pointer is over is not known.
    pub(super) fn forget(&mut self) {
        self.pointer = None;
        self.asking = None;
        self.known = None;
    }

    pub fn decoration(&self, look: &Look) -> Option<TextDecoration> {
        Some(TextDecoration::underline(self.name()?).color(look.accent()))
    }
}

/// Whether these keys make a click a jump: Cmd without Shift, Ctrl where there is no Cmd; Alt chooses where to.
pub(super) fn is_a_jump(mods: Mods) -> bool {
    mods.cmd && !mods.shift && mods.ctrl == cfg!(not(target_os = "macos"))
}

/// The modifier keys changed (`App::on_modifiers`).
pub fn modifiers(editor: &mut Editor, mods: Mods) {
    let held = is_a_jump(mods);
    if std::mem::replace(&mut editor.language.link.held, held) != held {
        look_at_the_name(editor);
    }
}

pub(super) fn pointer_at(editor: &mut Editor, at: Option<usize>) {
    editor.language.link.pointer = at;
    look_at_the_name(editor);
}

/// Asks about the name under the pointer when the key is held, once for a name.
fn look_at_the_name(editor: &mut Editor) {
    let link = &editor.language.link;
    let name = here(editor).filter(|_| link.held).and_then(|here| {
        let at = here.text.floor_char_boundary(link.pointer?);
        let after = here.text[at..].chars().next();
        after.filter(|character| is_part_of_a_name(*character))?;
        let range = word_start(&here.text, at)..word_end(&here.text, at);
        Some((here, range))
    });
    let Some((here, range)) = name else {
        return;
    };
    let name: Name = (here.record.version, range);
    let asked = link.asking.as_ref().map(|(name, _)| name);
    let known = link.known.as_ref().map(|(name, _)| name);
    if asked == Some(&name) || known == Some(&name) {
        return;
    }
    let position = text::position(&here.text, name.1.start);
    let request = here
        .calls
        .locate(&here.record, position, Target::Declaration);
    let language = &mut editor.language;
    language.link.known = None;
    language.link.asking = match (request, language.questions.as_mut()) {
        (Ok(request), Some(questions)) => {
            let question = questions.ask(|_| async move { Said::Declared(request.await) });
            Some((name, question))
        }
        _ => None, // no provider for the language
    };
}

/// The answer to the question `id`. Whether what is shown changed.
pub(super) fn heard(
    editor: &mut Editor,
    id: u64,
    answer: &Result<Option<Answer<Vec<Location>>>, ApiError>,
) -> bool {
    let link = &mut editor.language.link;
    let Some((name, _)) = link.asking.take_if(|(_, question)| question.is(id)) else {
        return false;
    };
    // The core says an answer without places as none.
    let leads = matches!(answer, Ok(Some(_)));
    link.known = Some((name, leads));
    link.name().is_some()
}
