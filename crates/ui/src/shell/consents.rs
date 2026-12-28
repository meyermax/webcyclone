//! The card of a question of WebCyclone itself ([`crate::consents`]): who asks, each thing with its check box, what
//! follows, and the answers. It looks like the question of an agent and stands under it.

use std::time::Instant;

use rune::{El, ScrollPos, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::{diagnostics::Severity, icons::Icon, themes::ColorRole};
use webcyclone_view_api::Says as _;

use super::cards::{Closing, body_text, close_button, frame};
use crate::{
    consents::{Answer, Choice, Risk, Shown, Sight},
    icons, scroll_bars,
    surface::{self, Face},
    theme::{self, Look},
    tool_windows::check_box,
    window::State,
};

/// The card, and its buttons; [`MORE_KEY`] goes on in a list that does not fit.
pub const CONSENT_KEY: &str = "consent";
pub const MORE_KEY: &str = "consent-more";
pub const ALLOW_KEY: &str = "consent-allow";
pub const REFUSE_KEY: &str = "consent-refuse";
pub const KEEPS_KEY: &str = "consent-keeps";
/// What the bar of the list takes at its right.
const BAR: f32 = 10.;

/// The key of the check box of a choice.
pub fn choice_key(at: usize) -> String {
    format!("consent-choice-{at}")
}

/// The key of the list of a question. Each has a list of its own: it begins at its top, and says again what is in sight.
pub fn list_key(number: u64) -> String {
    format!("consent-list-{number}")
}

/// The card, not higher than `highest`: its list scrolls then.
pub(super) fn card(s: &State, shown: &Shown, highest: f32) -> El {
    // Whatever theme a plugin gave the window: the person sees what they allow, and to whom.
    let look = &theme::of_questions(s);
    let consent = &shown.front.question;
    let small = |words: &str| {
        text(words.to_owned())
            .wrap_anywhere()
            .font(TextStyle::new(12., 400.))
            .color(look.muted())
            .a11y_hidden()
    };
    let mark = icons::element(&Icon::Severity(Severity::Warning), look.dark, 14.);
    let number = shown.front.number;
    let close: Closing = Box::new(move |s| {
        if let Some(project) = &s.project {
            project.consents.0.close(number);
        }
        read_again(s);
    });
    let title = row()
        .w_full()
        .gap(8.)
        .child(el().pt(2.).child(mark.a11y_hidden()))
        .child(
            body_text(look, "consent-title", &consent.title, 600.)
                .grow(1.)
                .min_w(0.),
        )
        .child(close_button(look, CONSENT_KEY, close));
    let who = consent.who.iter().map(|line| small(line));
    let mut card = frame(look, CONSENT_KEY, "alertdialog", consent.label())
        .max_h(highest)
        .child(title)
        .child(col().w_full().gap(2.).items_start().children(who));
    let choices = consent.choices.iter().enumerate();
    let choices = choices.map(|(at, choice)| choice_row(look, shown, at, choice));
    let lines = consent.lines.iter().map(|line| small(line));
    let rows: Vec<El> = choices.chain(lines).collect();
    if !rows.is_empty() {
        let gap = if consent.choices.is_empty() { 3. } else { 8. };
        card = card.child(list(look, number, gap, rows));
    }
    if !consent.note.is_empty() {
        card = card.child(small(&consent.note));
    }
    if let Some((words, _)) = &consent.keeps {
        let turn = |shown: &mut Shown| shown.turn_keeps(Instant::now());
        let keeps = tick(
            look,
            KEEPS_KEY.into(),
            words,
            shown.keeps(),
            Risk::Ordinary,
            turn,
        );
        card = card.child(keeps);
    }
    let button = |key: &str, title: &str, face, answer: fn(&Shown) -> Option<Answer>| {
        let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| said(s, number, answer));
        surface::small(surface::button(key, title.to_owned(), face, look, pressed))
            .keyboard_focus_only()
    };
    let agree = |shown: &Shown| shown.agreed(Instant::now());
    let allow = match shown.may_agree() {
        true => button(ALLOW_KEY, &consent.allow, Face::Main, agree),
        // Nothing is ticked, or a part of the list was not shown yet: it looks as a button that does nothing.
        false => {
            let words = consent.allow.clone();
            surface::small(surface::idle_button(ALLOW_KEY, words, Face::Main, look))
        }
    };
    let refuse = button(REFUSE_KEY, &consent.refuse, Face::Plain, |_| {
        Some(Answer::Refused)
    });
    let more = more_button(look, number, &shown.sight);
    let buttons = row().w_full().gap(8.).child(allow).child(refuse);
    card.child(buttons.child(el().grow(1.)).children(more))
}

/// The rows of the question. Its bar does not wait for the pointer: who sees a part of a list knows that it is one.
fn list(look: &Look, number: u64, gap: f32, rows: Vec<El>) -> El {
    let rows = rows.into_iter().enumerate().map(|(at, shown)| {
        let end = el()
            .key(format!("consent-end-{number}-{at}"))
            .w_full()
            .h(1.)
            .a11y_hidden()
            .on_visible(move |s: &mut State, is_in_sight, _: &mut Tx| {
                if let Some(sight) = sight_of(s, number) {
                    sight.saw(at, is_in_sight);
                }
            });
        col().w_full().items_start().child(shown).child(end)
    });
    let list = col()
        .key(list_key(number))
        .role("group")
        .w_full()
        // It gives way in a card that is as high as it may be; everything else in the card stays.
        .min_h(0.)
        .shrink()
        .gap(gap)
        .pr(BAR)
        .items_start()
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |s: &mut State, at: ScrollPos, tx: &mut Tx| {
            let sight = sight_of(s, number);
            let (offset, farthest, height) = (at.offset[1], at.max[1], at.viewport[1]);
            if !sight.is_some_and(|sight| sight.scrolled(offset, farthest, height)) {
                tx.live_only();
            }
        })
        .children(rows);
    scroll_bars::always(list, look)
}

/// How many rows are below, as a button that shows the next ones. It is the one to press until the end of the list was
/// there.
fn more_button(look: &Look, number: u64, sight: &Sight) -> Option<El> {
    let count = Some(sight.below()).filter(|count| *count > 0)?;
    let face = match sight.was_at_the_end() {
        true => Face::Plain,
        false => Face::Main,
    };
    let pressed = TxHandler::new(move |s: &mut State, tx: &mut Tx| {
        if let Some(sight) = sight_of(s, number) {
            tx.scroll_to_y(list_key(number), sight.next_page());
        }
    });
    let words = t!("consents.below", count = count).into_owned();
    let button = surface::small(surface::button(MORE_KEY, words, face, look, pressed));
    Some(button.keyboard_focus_only())
}

/// What the window shows of the list of this question, while it is in front.
fn sight_of(s: &mut State, number: u64) -> Option<&mut Sight> {
    let shown = s.shell.cards.consent.as_mut();
    let shown = shown.filter(|shown| shown.front.number == number);
    shown.map(|shown| &mut shown.sight)
}

/// A choice: its check box, its words, its marks, and under them what the plugin says.
fn choice_row(look: &Look, shown: &Shown, at: usize, choice: &Choice) -> El {
    let mut words = choice.text().to_owned();
    if !choice.marks.is_empty() {
        words = format!("{words} ({})", choice.marks.join(", "));
    }
    let turn = move |shown: &mut Shown| shown.turn(at, Instant::now());
    let is_on = shown.is_given(at);
    let mut choice_row = col().w_full().gap(2.).items_start().child(tick(
        look,
        choice_key(at),
        &words,
        is_on,
        choice.risk,
        turn,
    ));
    if let Some(words) = choice.words() {
        let words = t!("consents.of_the_plugin", words = words).into_owned();
        choice_row = choice_row.child(
            text(words.clone())
                .role("note")
                .label(words)
                .wrap_anywhere()
                .font(TextStyle::new(12., 400.))
                .color(look.muted())
                .pl(22.),
        );
    }
    choice_row.disabled(shown.is_held(at))
}

/// A check box with its words. The card does not take the keyboard by a press, and Space and Return work on it.
fn tick(
    look: &Look,
    key: String,
    words: &str,
    is_on: bool,
    risk: Risk,
    turn: impl Fn(&mut Shown) + 'static,
) -> El {
    let color = match risk {
        Risk::High => look.color(ColorRole::Error),
        Risk::Caution => look.color(ColorRole::Warning),
        Risk::Ordinary => look.popup_text(),
    };
    let words = words.to_owned();
    row()
        .key(key)
        .role("checkbox")
        .label(words.clone())
        .says_checked(is_on)
        .w_full()
        .gap(8.)
        .focusable(true)
        .press_on_return()
        .keyboard_focus_only()
        .child(el().pt(1.).child(check_box(is_on, look).a11y_hidden()))
        .child(
            text(words)
                .wrap_anywhere()
                .font(TextStyle::new(12., 400.))
                .color(color)
                .grow(1.)
                .min_w(0.)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some(shown) = &mut s.shell.cards.consent {
                turn(shown);
            }
        })
}

/// The answer of a button: only to the question that it stands under.
fn said(s: &mut State, number: u64, answer: fn(&Shown) -> Option<Answer>) {
    let shown = s.shell.cards.consent.as_ref();
    let shown = shown.filter(|shown| shown.front.number == number);
    let Some(answer) = shown.and_then(answer) else {
        return;
    };
    if let Some(project) = &s.project {
        project.consents.0.answer(number, answer);
    }
    read_again(s);
}

fn read_again(s: &mut State) {
    if let Some(project) = &s.project {
        s.shell.cards.read_consent(project);
    }
}
