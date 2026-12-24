//! The corner over the text (E17, ED-109, docs/decisions/0180): how many errors and warnings the file has, or a check when
//! it has none; the arrows go from one to the next, a press opens the window Problems, the menu says how much is shown.

use std::borrow::Cow;

use rune::{Cursor, El, PointerPress, TextStyle, Tx, TxHandler, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Severity},
    icons::{ActionIcon, Icon},
    languages::Feature,
};
use webcyclone_view_api::{Glyph, UI_TEXT_SIZE};

use super::{
    menu::{Act, Item, Line, Menu, Place, choice, switch},
    settings::is_on,
    stripe,
};
use crate::{
    editor::{
        Editor, Tab,
        language::{problems, windows::TOGGLE_PROBLEMS},
    },
    icons::{self, Tone},
    window::State,
};

/// One picture instead of the numbers and the arrows.
pub const COMPACT: &str = "editor.compact-problems-widget";
/// What Next and Previous Highlighted Error go through.
pub const NEXT_PROBLEM: &str = "editor.next-problem";
pub const BY_SEVERITY: &str = "most-severe";
pub const BY_POSITION: &str = "all";
/// Opens the menu of the corner.
pub const CHANGE_LEVEL: &str = "editor.change-highlighting-level";

pub const WIDGET: &str = "problems-widget";
pub const COUNTS: &str = "problems-widget-counts";
pub const NEXT: &str = "problems-widget-next";
pub const PREVIOUS: &str = "problems-widget-previous";
pub const MORE: &str = "problems-widget-menu";

const HEIGHT: f32 = 22.;
const PICTURE: f32 = 14.;
/// Between the corner and what is at the right edge.
const MARGIN: f32 = 14.;

/// How many of the problems a file shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    None,
    /// Only what is no code of the language.
    Syntax,
    #[default]
    All,
}

impl Level {
    pub fn shows(self, found: &Diagnostic) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Syntax => {
                // TypeScript has its errors of the syntax under these numbers. The others do not say which ones are.
                let is_of_typescript = found.source.as_deref() == Some("ts");
                let code = found.code.as_deref().and_then(|code| code.parse().ok());
                let is_of_syntax = |code: u32| (1000..2000).contains(&code);
                found.severity == Severity::Error
                    && (!is_of_typescript || code.is_none_or(is_of_syntax))
            }
        }
    }
}

/// The file in front shows more or fewer of its problems.
pub fn set_level(editor: &mut Editor, level: Level) {
    let Some(tab) = editor.front_mut() else {
        return;
    };
    tab.parts.code_view.level = level;
    problems::mark(editor);
}

/// The lines of the menu.
fn lines(s: &State, tab: &Tab) -> Vec<Line> {
    let level = |level: Level, title: Cow<'_, str>| {
        Line::Item(Item {
            title: title.into_owned(),
            is_checked: tab.parts.code_view.level == level,
            act: Act::Highlight(level),
        })
    };
    vec![
        Line::Title(t!("editor.code_view.corner.highlight").into_owned()),
        level(Level::None, t!("editor.code_view.corner.none")),
        level(Level::Syntax, t!("editor.code_view.corner.syntax")),
        level(Level::All, t!("editor.code_view.corner.all")),
        Line::Separator,
        switch(
            s,
            t!("editor.code_view.corner.compact").into_owned(),
            COMPACT,
        ),
        Line::Separator,
        Line::Title(t!("editor.code_view.corner.next_goes").into_owned()),
        choice(
            s,
            t!("editor.code_view.corner.most_severe").into_owned(),
            NEXT_PROBLEM,
            BY_SEVERITY,
        ),
        choice(
            s,
            t!("editor.code_view.corner.all_of_them").into_owned(),
            NEXT_PROBLEM,
            BY_POSITION,
        ),
    ]
}

/// Opens the menu, under the corner or at a point.
pub fn open_menu(s: &mut State, at: Option<PointerPress>) {
    let Some(tab) = s.editor.front() else {
        return;
    };
    let place = match at {
        Some(at) => Place::At(at.x, at.y),
        None => Place::Under(WIDGET),
    };
    let menu = Menu::new(place, lines(s, tab));
    s.editor.parts.code_view.menu = Some(menu);
}

/// Whether anybody looks for problems in a file.
fn is_checked(s: &State, tab: &Tab) -> bool {
    let calls = s.editor.link.as_ref().map(|link| &link.calls);
    calls.is_some_and(|calls| calls.has_feature(&tab.language, Feature::Declaration))
}

/// The corner over the text of the tab in front; nothing for a file nobody checks.
pub(in crate::editor) fn widget(s: &State, tab: &Tab) -> Option<El> {
    if s.editor.front != Some(tab.id) {
        return None;
    }
    let settings = &s.editor.link.as_ref()?.settings;
    let problems = &s.editor.language.problems;
    let level = tab.parts.code_view.level;
    if problems.is_empty() && level == Level::All && !is_checked(s, tab) {
        return None;
    }
    let look = &s.look;
    let counts = problems.counts();
    let [errors, warnings, weak] = counts;
    let said = match (level, counts) {
        (Level::None, _) => t!("editor.code_view.corner.off").into_owned(),
        (_, [0, 0, 0]) => t!("editor.code_view.corner.no_problems").into_owned(),
        _ => t!(
            "editor.code_view.corner.counts",
            errors = errors,
            warnings = warnings,
            weak = weak
        )
        .into_owned(),
    };
    let is_compact = is_on(settings, COMPACT);
    let severities = [Severity::Error, Severity::Warning, Severity::Information];
    let some = severities
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0);
    let picture = |severity: Severity| {
        let icon = Icon::Severity(severity);
        icons::element(&icon, look.dark, PICTURE).a11y_hidden()
    };
    let number = |count: usize| {
        text(count.to_string())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
    };
    let mut shown: Vec<El> = match is_compact {
        true => some.take(1).map(|(of, _)| picture(*of)).collect(),
        false => some
            .flat_map(|(of, count)| [picture(*of), number(count)])
            .collect(),
    };
    if shown.is_empty() {
        let (glyph, tone) = match level {
            Level::None => (Glyph::Minus, Tone::Plain),
            _ => (Glyph::Check, Tone::Green),
        };
        let color = Some(tone.color(look.dark));
        shown.push(icons::glyph(glyph).element(look.dark, PICTURE, color));
    }
    let button = |key: &'static str, label: String, press: TxHandler| {
        el().key(key)
            .role("button")
            .label(label)
            .h(HEIGHT)
            .px(4.)
            .center()
            .radius(4.)
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(press)
    };
    let counts = button(
        COUNTS,
        said,
        TxHandler::new(|s: &mut State, _: &mut Tx| {
            if let Some(link) = &s.editor.link {
                // It is a command of the window, and it cannot fail while the window is there.
                let _ = link.windows.toggle(TOGGLE_PROBLEMS);
            }
        }),
    )
    .child(row().gap(4.).center_y().children(shown));
    let arrow = |key, name: Cow<'_, str>, icon: ActionIcon, forward: bool| {
        button(
            key,
            name.into_owned(),
            TxHandler::new(move |s: &mut State, _: &mut Tx| {
                crate::editor::take_focus(&mut s.editor);
                problems::next(&mut s.editor, forward);
            }),
        )
        .child(icons::element(&Icon::Action(icon), look.dark, PICTURE))
    };
    let has_arrows = !is_compact && errors + warnings > 0;
    let arrows = has_arrows.then(|| {
        [
            arrow(
                PREVIOUS,
                t!("editor.commands.previous_error"),
                ActionIcon::Previous,
                false,
            ),
            arrow(
                NEXT,
                t!("editor.commands.next_error"),
                ActionIcon::Next,
                true,
            ),
        ]
    });
    let more = button(
        MORE,
        t!("editor.code_view.corner.menu").into_owned(),
        TxHandler::new(|s: &mut State, _: &mut Tx| open_menu(s, None)),
    )
    .group_opacity(0., 1.)
    .child(
        text("⋮")
            .font(TextStyle::new(UI_TEXT_SIZE, 700.))
            .color(look.muted()),
    );
    let widget = row()
        .key(WIDGET)
        .pin(None, Some(2.), Some(stripe::WIDTH + MARGIN), None)
        .h(HEIGHT)
        .center_y()
        .radius(4.)
        .fill(look.editor_card().alpha(0.9))
        .hover_group_pointer()
        .on_secondary_press(|s: &mut State, at: PointerPress, _: &mut Tx| open_menu(s, Some(at)))
        .child(more)
        .child(counts)
        .children(arrows.into_iter().flatten());
    Some(widget)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    /// E17, ED-109: the level Syntax shows the errors of the syntax, of a provider that has no numbers for them all of its
    /// errors.
    #[test]
    fn e17_ed109_the_levels_show_more_or_fewer_problems() {
        let found = |severity, source: &str, code: &str| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            severity,
            message: String::new(),
            code: Some(code.into()),
            source: Some(source.into()),
            tags: Vec::new(),
            related: Vec::new(),
        };
        let all = [
            found(Severity::Error, "ts", "1005"),
            found(Severity::Error, "ts", "2322"),
            found(Severity::Error, "json", "513"),
            found(Severity::Warning, "eslint", "semi"),
        ];
        let shown = |level: Level| all.each_ref().map(|found| level.shows(found));
        assert_eq!(shown(Level::All), [true; 4]);
        assert_eq!(shown(Level::Syntax), [true, false, true, false]);
        assert_eq!(shown(Level::None), [false; 4]);
    }
}
