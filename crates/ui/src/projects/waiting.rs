//! The window of a project of the last run that waits for the person to look at it (REL-3): its name and its path. When
//! the window comes to the front, its directory is looked at in the background and, if it is there, the project is put
//! together in the window. A directory that cannot be reached, such as one on a disk that is away, is said with a button
//! that looks again (docs/decisions/0044).

use std::path::{Path, PathBuf};

use rune::{El, TextStyle, Tx, col, text};
use rust_i18n::t;

use super::{here, titles::name_of};
use crate::{dialog::button, window::State};

/// The line about a project that waits, and the button that looks for its directory again.
pub const WAITING_ID: &str = "project-waiting";
pub const WAITING_RETRY_ID: &str = "project-waiting-retry";

#[derive(Debug, PartialEq)]
pub(crate) struct Waiting {
    root: PathBuf,
    how: How,
}

#[derive(Debug, PartialEq)]
enum How {
    /// The person did not look at it yet.
    Waits,
    /// Its directory is being looked for, or the project put together: the window is in front.
    Opens,
    /// Why the directory could not be reached the last time it was looked for.
    Unreachable(String),
}

impl Waiting {
    pub(super) fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            how: How::Waits,
        }
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    /// Whether nobody looked for its directory yet.
    pub(super) fn is_waiting(&self) -> bool {
        self.how == How::Waits
    }

    pub(super) fn opens(&mut self) {
        self.how = How::Opens;
    }

    pub(super) fn unreachable(&mut self, reason: String) {
        self.how = How::Unreachable(reason);
    }

    /// The person asked to look again.
    pub(super) fn again(&mut self) {
        self.how = How::Waits;
    }
}

pub(super) fn view(s: &State, waits: &Waiting) -> El {
    let look = &s.look;
    let line = match &waits.how {
        How::Waits => t!("session.waiting"),
        How::Opens => t!("session.opening"),
        How::Unreachable(reason) => t!("session.unreachable", reason = reason),
    }
    .into_owned();
    let quiet = |line: String| {
        text(line)
            .wrap()
            .font(TextStyle::new(13., 420.))
            .color(look.muted())
    };
    let mut content = col()
        .key("waiting")
        .grow(1.)
        .min_h(0.)
        .w_full()
        .center()
        .gap(8.)
        .px(64.)
        .child(
            text(name_of(&waits.root))
                .font(TextStyle::new(20., 500.))
                .color(look.text()),
        )
        // The path of the person is on the screen only: a screen reader has the name and the line.
        .child(quiet(crate::shell::title_bar::home_relative(&waits.root)).a11y_hidden())
        .child(
            quiet(line.clone())
                .key(WAITING_ID)
                .role("status")
                .label(line),
        );
    if matches!(waits.how, How::Unreachable(_)) {
        let retry = button(
            &s.look,
            WAITING_RETRY_ID,
            t!("session.try_again").into_owned(),
            true,
            |s: &mut State, tx: &mut Tx| here::try_again(s, tx),
        );
        content = content.child(retry);
    }
    content
}
