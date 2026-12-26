//! The last message at the left of the status bar (U57, UI-92, docs/decisions/0192): what the latest card said and how long
//! ago, for a card that is gone. A press opens the window Notifications, which has all of them.

use rune::{Cx, El, TextStyle, Tx, row, text};
use webcyclone_core::api::{diagnostics::Severity, icons::Icon};
use webcyclone_view_api::Look;

use super::{
    history::{Entry, WINDOW},
    status_widgets::{self, Hidden},
};
use crate::{icons, window::State};

/// The key of the message.
pub const KEY: &str = "status-message";
/// Of its time, beside it.
pub const AGE_KEY: &str = "status-message-age";
/// Of the room between the two sides of the bar.
pub const ROOM_KEY: &str = "status-middle";
/// The least room for the message: its icon, its time and a few words. In a narrower one only Notifications has it.
pub const LEAST: f32 = 180.;
const TEXT: TextStyle = TextStyle::new(12., 400.);
const ICON: f32 = 14.;

/// What an entry says in one line: its title, then the first line of its text.
fn line(entry: &Entry) -> String {
    let text = entry.text.lines().map(str::trim);
    let text = text.into_iter().find(|line| !line.is_empty());
    let parts = [entry.title.as_deref().map(str::trim), text];
    let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(": ")
}

/// Whether the bar tells the message, if there is one: its time goes on then.
pub(super) fn is_seen(s: &State) -> bool {
    !Hidden::of(s).has(KEY)
}

/// The room between the two sides of the bar, with the message at its left.
pub(super) fn view(s: &State, cx: &Cx<State>, hidden: &Hidden) -> El {
    let room = row().key(ROOM_KEY).grow(1.).min_w(0.).h_full();
    if hidden.has(KEY) {
        return room.child(status_widgets::place_of(KEY.to_owned()));
    }
    // The room is what the two sides leave, whatever stands in it, so the message does not come and go by itself.
    let is_narrow = |[_, _, width, _]: [f32; 4]| width < LEAST;
    if cx.layout_with(ROOM_KEY, is_narrow) == Some(true) {
        return room;
    }
    let history = s.shell.history.borrow();
    room.children(
        history
            .latest()
            .map(|(entry, age)| message(entry, age, &s.look)),
    )
}

fn message(entry: &Entry, age: String, look: &Look) -> El {
    let line = line(entry);
    let words = |words: String| text(words).font(TEXT).color(look.muted()).a11y_hidden();
    let whole = match &entry.title {
        Some(title) => format!("{title}\n{}\n{age}", entry.text),
        None => format!("{}\n{age}", entry.text),
    };
    let is_bad = matches!(entry.severity, Severity::Error | Severity::Warning);
    let icon = is_bad.then(|| {
        let icon = icons::element(&Icon::Severity(entry.severity), look.dark, ICON);
        icon.a11y_hidden()
    });
    row()
        .key(KEY)
        .role("button")
        .label(format!("{line}, {age}"))
        .h_full()
        .min_w(0.)
        .shrink()
        .px(8.)
        .gap(6.)
        .center_y()
        .hover(look.hover())
        .help(whole)
        .keyboard_focus_only()
        .on_press(|s: &mut State, tx: &mut Tx| {
            let moved = s.shell.places.show(WINDOW, true);
            super::move_focus(s, moved, tx);
            s.shell.sync_shown();
            tx.animated();
        })
        .children(icon)
        .child(words(line).truncate().min_w(0.).shrink())
        .child(words(age).key(AGE_KEY))
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::shell::history::Source;

    /// UI-92: one line of what may be many.
    #[test]
    fn u57_ui92_an_entry_is_said_in_one_line() {
        let said = |title: Option<&str>, text: &str| {
            line(&Entry {
                source: Source::Message(1),
                severity: Severity::Error,
                title: title.map(str::to_owned),
                text: text.to_owned(),
                from: None,
                actions: Vec::new(),
                is_suggestion: false,
                is_read: false,
                at: SystemTime::UNIX_EPOCH,
            })
        };
        assert_eq!(said(None, "Pushed main\nto origin"), "Pushed main");
        assert_eq!(
            said(Some("Not used"), "\n  the size is 5\nx"),
            "Not used: the size is 5"
        );
        assert_eq!(said(Some("Not used"), " \n"), "Not used");
        assert_eq!(said(None, ""), "");
    }
}
