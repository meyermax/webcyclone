//! The corner over the text (E17, ED-109, docs/decisions/0180): how many errors and warnings the file has, a check when
//! it has none, an eye while nobody has looked at its text; each half of a split has its own. The arrows go from one to the
//! next, a press opens the window Problems, the menu says how much is shown.

use std::borrow::Cow;

use rune::{Color, Cursor, El, PointerPress, TextStyle, Tx, TxHandler, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::{
    diagnostics::Severity,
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
        Tab,
        kinds::level::{LEVELS, Level},
        language::{problems, windows::TOGGLE_PROBLEMS},
        splits::{tabs::problems_of, view::enter_tab},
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

pub const COUNTS: &str = "problems-widget-counts";
pub const NEXT: &str = "problems-widget-next";
pub const PREVIOUS: &str = "problems-widget-previous";
pub const MORE: &str = "problems-widget-menu";

const HEIGHT: f32 = 22.;
const PICTURE: f32 = 14.;
/// Between the corner and what is at the right edge.
const MARGIN: f32 = 14.;

/// The key of the corner of a tab.
pub fn widget_key(id: u64) -> String {
    format!("problems-widget-{id}")
}

/// The lines of the menu.
fn lines(s: &State, tab: &Tab) -> Vec<Line> {
    let now = s.editor.parts.kinds.levels.of(&tab.name);
    let levels = LEVELS.map(|(level, _)| {
        Line::Item(Item {
            title: level.title(),
            is_checked: level == now,
            act: Act::Highlight(level),
        })
    });
    let mut lines = vec![Line::Title(
        t!("editor.code_view.corner.highlight").into_owned(),
    )];
    lines.extend(levels);
    lines.extend([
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
    ]);
    lines
}

/// Opens the menu of the corner of a tab, under it or at a point. What it changes is of the tab in front.
fn open_menu(s: &mut State, id: u64, at: Option<PointerPress>) {
    enter_tab(&mut s.editor, id);
    let Some(tab) = s.editor.front() else {
        return;
    };
    let place = match at {
        Some(at) => Place::At(at.x, at.y),
        None => Place::Under(widget_key(id)),
    };
    let menu = Menu::new(place, lines(s, tab));
    s.editor.parts.code_view.menu = Some(menu);
}

/// Whether there is somebody to look for problems in a file; it may not have done it yet.
fn has_a_checker(s: &State, tab: &Tab) -> bool {
    let calls = s.editor.link.as_ref().map(|link| &link.calls);
    // One that only leads somewhere, as from a variable of the environment to its `.env` (L24), checks nothing.
    let knows_it = [Feature::Declaration, Feature::Completion];
    calls.is_some_and(|calls| {
        let has = |feature| calls.has_feature(&tab.language, feature);
        knows_it.into_iter().all(has)
    })
}

/// The corner over the text of a tab; nothing for a file nobody checks. It has no ground until the pointer is over it: under
/// it are the line of the caret and the sticky lines, with grounds of their own.
pub(in crate::editor) fn widget(s: &State, tab: &Tab) -> Option<El> {
    let id = tab.id;
    let settings = &s.editor.link.as_ref()?.settings;
    let problems = problems_of(&s.editor, tab);
    let level = s.editor.parts.kinds.levels.of(&tab.name);
    let is_hidden = matches!(level, Level::None | Level::Syntax);
    if problems.is_empty() && level == Level::All && !has_a_checker(s, tab) {
        return None;
    }
    let look = &s.look;
    let counts = problems.counts();
    let [errors, warnings, weak] = counts;
    let is_analyzed = problems.are_of(tab);
    let said = match (is_hidden, counts) {
        (true, _) => t!("editor.code_view.corner.off").into_owned(),
        (_, [0, 0, 0]) if !is_analyzed => t!("editor.code_view.corner.not_analyzed").into_owned(),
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
        let (picture, tone) = match (is_hidden, is_analyzed) {
            (true, _) => (icons::glyph(Glyph::Minus), Tone::Plain),
            (_, false) => (icons::eye(), Tone::Plain),
            (_, true) => (icons::glyph(Glyph::Check), Tone::Green),
        };
        let color = Some(tone.color(look.dark));
        shown.push(picture.element(look.dark, PICTURE, color));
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
        TxHandler::new(move |s: &mut State, _: &mut Tx| {
            enter_tab(&mut s.editor, id);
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
                enter_tab(&mut s.editor, id);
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
        TxHandler::new(move |s: &mut State, _: &mut Tx| open_menu(s, id, None)),
    )
    .group_opacity(0., 1.)
    .child(
        text("⋮")
            .font(TextStyle::new(UI_TEXT_SIZE, 700.))
            .color(look.muted()),
    );
    let widget = row()
        .key(widget_key(id))
        .pin(None, Some(2.), Some(stripe::WIDTH + MARGIN), None)
        .h(HEIGHT)
        .center_y()
        .radius(4.)
        .fill(Color::TRANSPARENT)
        .hover_fill(look.editor_card())
        .hover_group_pointer()
        .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
            open_menu(s, id, Some(at));
        })
        .child(more)
        .child(counts)
        .children(arrows.into_iter().flatten());
    Some(widget)
}
