//! Parameter Info beyond the answer of the language (N29, NV-29, docs/decisions/0186): the person goes through the overloads
//! with Alt+Down and Alt+Up and the choice stays while they type the arguments, only the parameters are shown or the
//! whole signature, and what opens by itself may wait.

use std::{
    ops::Range as Offsets,
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_core::api::{
    languages::{Signature, SignatureHelp, SignatureReason},
    positions,
    settings::Settings as _,
    text::Position,
    values::Value,
};

use super::{Language, is_on};
use crate::editor::Editor;

/// The setting: the whole signature is shown, with the name of the function and its result.
pub const FULL: &str = "editor.parameter-info-full";
/// The setting: the parameters are shown when a call is typed, not only when the person asks.
pub const WHILE_TYPING: &str = "editor.parameter-info-while-typing";
/// The setting: how many milliseconds they wait then.
pub const DELAY: &str = "editor.parameter-info-delay";
pub const DELAY_STANDARD: i64 = 0;
/// A longer wait is a mistake in the settings.
const LONGEST: i64 = 10_000;

/// What the person chose, and until when the parameters of a call that is typed wait.
#[derive(Default)]
pub struct Parameters {
    turned: Option<u32>,
    due: Option<Instant>,
}

/// The next overload, or the previous one, round. Whether there are several.
pub(super) fn turn(language: &mut Language, forward: bool) -> bool {
    let Some(help) = language.signature.as_mut() else {
        return false;
    };
    let count = help.signatures.len() as u32;
    if count < 2 {
        return false;
    }
    let step = if forward { 1 } else { count - 1 };
    help.active_signature = (help.active_signature + step) % count;
    language.parameters.turned = Some(help.active_signature);
    true
}

/// A new answer about the same function shows the overload the person turned to; one about another function shows its own.
pub(super) fn keep_the_choice(language: &mut Language, help: &mut Option<SignatureHelp>) {
    let labels = |help: &SignatureHelp| -> Vec<String> {
        let signatures = help.signatures.iter();
        signatures.map(|of| of.label.clone()).collect()
    };
    let shown = language.signature.as_ref().map(labels);
    let is_the_same = shown.is_some() && shown == help.as_ref().map(labels);
    match (language.parameters.turned, help) {
        (Some(turned), Some(help)) if is_the_same => help.active_signature = turned,
        _ => language.parameters.turned = None,
    }
}

/// How long the answer to a question waits before it is shown; `None`: nobody asks. What the person asked for and what is
/// shown already never waits.
pub(super) fn wait(
    editor: &mut Editor,
    reason: &SignatureReason,
    now: Instant,
) -> Option<Duration> {
    let is_shown = editor.language.signature.is_some();
    if is_shown || *reason == SignatureReason::Asked {
        editor.language.parameters.due = None;
        return Some(Duration::ZERO);
    }
    if matches!(reason, SignatureReason::Typed(_)) {
        if !is_on(editor, WHILE_TYPING) {
            return None;
        }
        let settings = editor.link.as_ref().map(|link| &link.settings);
        let delay = match settings.map(|settings| settings.get(DELAY.into())) {
            Some(Ok(Value::Integer(delay))) => delay.clamp(0, LONGEST),
            _ => DELAY_STANDARD,
        };
        editor.language.parameters.due = Some(now + Duration::from_millis(delay as u64));
    }
    let due = editor.language.parameters.due;
    Some(due.map_or(Duration::ZERO, |due| due.saturating_duration_since(now)))
}

/// What is shown of a signature, with the part of it that is the active parameter: its parameters, or all of it.
pub(super) fn shown(
    signature: &Signature,
    active: Option<Offsets<usize>>,
    is_full: bool,
) -> (String, Option<Offsets<usize>>) {
    let label = &signature.label;
    if is_full {
        return (label.clone(), active);
    }
    let offset = |unit| positions::offset(label, Position::new(0, unit));
    let (Some(first), Some(last)) = (signature.parameters.first(), signature.parameters.last())
    else {
        return (t!("editor.code_view.parameters.none").into_owned(), None);
    };
    let (start, end) = (offset(first.label.start), offset(last.label.end));
    match label.get(start..end).filter(|part| !part.is_empty()) {
        Some(part) => {
            let active = active.filter(|active| start <= active.start && active.end <= end);
            let active = active.map(|active| active.start - start..active.end - start);
            (part.to_owned(), active)
        }
        // The provider does not say where its parameters are.
        None => (label.clone(), active),
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{languages::SignatureParameter, text::Span};

    use super::*;

    fn signature(label: &str, parameters: &[&str]) -> Signature {
        let parameters = parameters.iter().map(|part| {
            let units = |text: &str| text.encode_utf16().count() as u32;
            let start = units(&label[..label.find(part).unwrap()]);
            SignatureParameter {
                label: Span {
                    start,
                    end: start + units(part),
                },
                documentation: None,
            }
        });
        Signature {
            label: label.into(),
            documentation: None,
            parameters: parameters.collect(),
        }
    }

    /// N29, NV-29: without the setting only the parameters are shown, and the active one is found in them.
    #[test]
    fn n29_the_parameters_or_the_whole_signature() {
        let of = signature(
            "имя(a: string, b?: number): void",
            &["a: string", "b?: number"],
        );
        let active = of.label.find("b?").map(|at| at..at + "b?: number".len());
        let (label, marked) = shown(&of, active.clone(), false);
        assert_eq!(label, "a: string, b?: number");
        assert_eq!(&label[marked.unwrap()], "b?: number");
        let (label, marked) = shown(&of, active, true);
        assert_eq!(label, of.label);
        assert_eq!(&label[marked.unwrap()], "b?: number");
        let nothing = signature("f(): void", &[]);
        assert_eq!(shown(&nothing, None, false).0, "<no parameters>");
        let mut unknown = signature("f(a): void", &["a"]);
        unknown.parameters[0].label = Span { start: 0, end: 0 };
        assert_eq!(shown(&unknown, None, false).0, "f(a): void");
    }
}
