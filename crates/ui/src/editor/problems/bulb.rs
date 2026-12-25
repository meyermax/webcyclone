//! The bulb beside the line of the caret (N14, NV-129, ED-102, docs/decisions/0184): something can be done there; a red one
//! fixes an error. A press opens the list of Show Context Actions. The providers are asked once the caret rested, so
//! typing asks nobody.

use std::{ops::Range as Offsets, time::Duration};

use rune::{Cursor, El, Tx, WakeKey, el};
use rust_i18n::t;
use webcyclone_core::api::{
    diagnostics::Severity, languages::CodeActionKind, text::Range, themes::ColorRole,
};

use crate::{
    bell::Bell,
    editor::{
        Editor, Tab,
        body::PAD_Y,
        code_view::rows::Rows,
        language::{
            self,
            ask::{Question, Questions},
            tools,
        },
        splits::view::enter_tab,
        take_focus, text,
    },
    icons,
    window::State,
};

/// Whether the bulb is shown (Show intention bulb).
pub const SETTING: &str = "editor.intention-bulb";
pub const BULB: &str = "intention-bulb";

/// How long the caret rests before the providers are asked, in seconds.
const RESTS: f64 = 0.4;
const WAKE: WakeKey = WakeKey::new(0x4e31_0002);

/// How big the picture is, in the lane of the arrows that fold.
const PICTURE: f32 = 14.;

/// Where the caret is, and what is known to be wrong there: the problems come later than the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    tab: u64,
    version: u32,
    selection: Offsets<usize>,
    problems: usize,
    has_error: bool,
}

/// What can be done where the caret is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Can {
    Do,
    /// An error has a fix.
    Fix,
}

pub struct Bulb {
    place: Place,
    /// When the providers are asked; `None` once they were.
    due: Option<f64>,
    asking: Option<Question>,
    can: Option<Can>,
}

/// The start of a frame. Whether the bulb came or went.
pub fn poll(editor: &mut Editor, now: f64, bell: &Bell, tx: &mut Tx) -> bool {
    let is_wanted = language::is_on(editor, SETTING);
    let place = editor.front().filter(|_| is_wanted).map(|tab| {
        let (start, end) = tab.edit.range();
        let found = editor.language.problems.found().iter();
        let here = found.filter(|(_, place)| place.start <= end && start <= place.end);
        let here: Vec<_> = here.map(|(problem, _)| problem.severity).collect();
        Place {
            tab: tab.id,
            version: tab.version,
            selection: start..end,
            problems: here.len(),
            has_error: here.contains(&Severity::Error),
        }
    });
    let Some(place) = place else {
        return was_shown(editor.parts.problems.bulb.take());
    };
    let bulb = &mut editor.parts.problems.bulb;
    if bulb.as_ref().is_none_or(|bulb| bulb.place != place) {
        tx.wake_after_key(WAKE, Duration::from_secs_f64(RESTS));
        return was_shown(bulb.replace(Bulb {
            place,
            due: Some(now + RESTS),
            asking: None,
            can: None,
        }));
    }
    let changed = hear(editor);
    ask(editor, now, bell);
    changed
}

fn was_shown(bulb: Option<Bulb>) -> bool {
    bulb.is_some_and(|bulb| bulb.can.is_some())
}

fn hear(editor: &mut Editor) -> bool {
    let part = &mut editor.parts.problems;
    let (Some(questions), Some(bulb)) = (&part.bulbs, part.bulb.as_mut()) else {
        return false;
    };
    let before = bulb.can;
    for (id, can) in questions.drain() {
        if bulb.asking.take_if(|asking| asking.is(id)).is_some() {
            bulb.can = can;
        }
    }
    bulb.can != before
}

fn ask(editor: &mut Editor, now: f64, bell: &Bell) {
    let is_due = |bulb: &Bulb| bulb.due.is_some_and(|due| now + 1e-6 >= due);
    if !editor.parts.problems.bulb.as_ref().is_some_and(is_due) {
        return;
    }
    // The provider keeps the actions of its last answer only: a list that is open, or a tool on its way, needs its own.
    // The bulb comes when they are done.
    let tools = &editor.language.tools;
    if tools.pick().is_some() || tools.is_asking() {
        return;
    }
    let (Some(tab), Some(link)) = (editor.front(), &editor.link) else {
        return;
    };
    let (start, end) = tab.edit.range();
    let position = |at| text::position(&tab.snapshot, at);
    let range = Range::new(position(start), position(end));
    let request = link.calls.code_actions(&tab.record(), range, None);
    let runtime = link.runtime.clone();
    let part = &mut editor.parts.problems;
    let Some(bulb) = part.bulb.as_mut() else {
        return;
    };
    bulb.due = None;
    let is_wrong = bulb.place.has_error;
    // Nobody does anything in this language.
    let Ok(request) = request else {
        return;
    };
    let questions = part
        .bulbs
        .get_or_insert_with(|| Questions::new(runtime, bell));
    bulb.asking = Some(questions.ask(|_| async move {
        let actions = request.await.unwrap_or_default();
        let is_fix = |kind: CodeActionKind| kind == CodeActionKind::QuickFix;
        match actions.iter().any(|action| is_fix(action.value.kind)) {
            true if is_wrong => Some(Can::Fix),
            _ => (!actions.is_empty()).then_some(Can::Do),
        }
    }));
}

/// What the bulb of a tab says, for the tests.
#[cfg(test)]
pub fn shown(editor: &Editor) -> Option<Can> {
    editor.parts.problems.bulb.as_ref()?.can
}

/// The bulb in the margin of a tab: in the lane of the arrows that fold, which begins at `lane`; where the line has an
/// arrow, before it, over the number.
pub fn view(s: &State, tab: &Tab, rows: &Rows, lane: f32, width: f32, line: f32) -> Option<El> {
    let bulb = s.editor.parts.problems.bulb.as_ref()?;
    let can = bulb.can.filter(|_| bulb.place.tab == tab.id)?;
    let at = rows.shown(tab.caret_line);
    let has_arrow = tab.parts.code_view.folding.arrow_of(at).is_some();
    let left = if has_arrow { lane - width } else { lane };
    let color = match can {
        Can::Do => ColorRole::Warning,
        Can::Fix => ColorRole::Error,
    };
    let label = match can {
        Can::Do => t!("editor.problems.bulb"),
        Can::Fix => t!("editor.problems.bulb_fix"),
    };
    let look = &s.look;
    let id = tab.id;
    let picture = icons::bulb().element(look.dark, PICTURE, Some(look.color(color)));
    let bulb = el()
        .key(BULB)
        .pin(
            Some(left),
            Some(PAD_Y + rows.of(at) as f32 * line),
            None,
            None,
        )
        .w(width)
        .h(line)
        .center()
        .fill(look.editor_card())
        .role("button")
        .label(label.to_string())
        .help(label.into_owned())
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| {
            enter_tab(&mut s.editor, id);
            take_focus(&mut s.editor);
            tools::show_actions(&mut s.editor);
        })
        .child(picture);
    Some(bulb)
}
