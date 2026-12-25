//! What Search Everywhere has besides its list (N34, docs/decisions/0185): the checkbox that lets the files of the
//! libraries in (NV-59), the button that hands the search over to the tool window Find (NV-60), and the code of the
//! highlighted row under the list (NV-61), which a person shows and hides; the setting keeps it.

use rune::{Color, El, TextStyle, Tx, TxHandler, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer,
    api::{
        languages::Location,
        search::SearchTarget,
        settings::Settings as _,
        text::{Position, Range},
        values::Value,
    },
};
use webcyclone_view_api::{Look, Says as _};

use super::{Kind, Palette, Tab, Target, close, filter, refresh, text_options};
use crate::{
    code_preview::{self, Preview},
    find_in_files::live::Asked,
    find_window,
    plugin::PREVIEW_SETTING,
    project::Project,
    surface,
    window::State,
};

/// The keys of the elements.
pub const OUTSIDE_ID: &str = "search-everywhere-outside";
pub const FIND_WINDOW_ID: &str = "search-everywhere-find-window";
pub const PREVIEW_ID: &str = "search-everywhere-preview";
pub const CODE_ID: &str = "search-everywhere-code";

/// How high the code is, and the list above it at most.
const CODE_HEIGHT: f32 = 240.;
pub(super) const LIST_HEIGHT: f32 = 280.;

const SMALL: TextStyle = TextStyle::new(12., 400.);

/// The code under the list.
pub(super) struct Code(Preview);

impl Default for Code {
    fn default() -> Self {
        Self(Preview::new(CODE_ID, |s| Some(&mut s.palettes.code.0)))
    }
}

/// Whether the code is shown.
pub(super) fn has_code(project: &Project) -> bool {
    project.settings.get(PREVIEW_SETTING.to_owned()) == Ok(Value::Boolean(true))
}

/// Whether the tab looks for files or symbols, among which the ones of the libraries can be.
fn has_libraries(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Files | Tab::Classes | Tab::Symbols)
}

/// The keys that opened the palette, pressed again: the files and the symbols of the libraries come in or go. `false`: there is no such
/// list.
pub(super) fn again(s: &mut State) -> bool {
    let open = s.palettes.open.as_ref();
    let is_there =
        open.is_some_and(|it| matches!(it.kind, Kind::Everywhere(tab) if has_libraries(tab)));
    if is_there {
        turn_outside(s);
    }
    is_there
}

fn turn_outside(s: &mut State) {
    if let Some(palette) = &mut s.palettes.open {
        palette.with_outside = !palette.with_outside;
        refresh(s, true);
    }
}

fn turn_code(s: &mut State) {
    let Some(project) = &s.project else {
        return;
    };
    let is_on = has_code(project);
    let settings = &project.settings;
    // Where the value is now, so that the change is seen, as in the window of the settings.
    let layer = settings.origin(PREVIEW_SETTING).ok().flatten();
    let layer = layer.unwrap_or(SettingsLayer::User);
    match settings.set(layer, PREVIEW_SETTING, Value::Boolean(!is_on)) {
        Ok(call) => call.detach(),
        Err(error) => project.messages.command_refused(error),
    }
}

/// The text of the query goes to the tool window Find, which looks for it from the beginning, by files.
fn open_in_find_window(s: &mut State, tx: &mut Tx) {
    let Some(palette) = &mut s.palettes.open else {
        return;
    };
    let query = palette.query.text.clone();
    if query.trim().is_empty() {
        return;
    }
    let options = match palette.kind {
        Kind::Everywhere(Tab::Text) => s.palettes.text.options(),
        _ => text_options::plain(),
    };
    // The tool window takes the focus.
    palette.return_to = None;
    find_window::show_lines(s, Asked::of(query, options), None);
    close(s, tx);
}

/// The place a row opens; `None`: it is no place in a file. A symbol is shown at its start: its range may be the whole
/// of it.
fn place_of(target: &Target, tab: Tab) -> Option<Location> {
    let start = Position::new(0, 0);
    let at = |path: &str, range: Range| Location {
        path: path.to_owned(),
        range,
    };
    match target {
        Target::Recent(file) => Some(at(&file.path, Range::at(file.place.unwrap_or(start)))),
        Target::Found(SearchTarget::File(path)) => Some(at(path, Range::at(start))),
        Target::Found(SearchTarget::Location(found)) if tab == Tab::Text => Some(found.clone()),
        Target::Found(SearchTarget::Location(found)) => {
            Some(at(&found.path, Range::at(found.range.start)))
        }
        _ => None,
    }
}

/// The code follows the highlighted row. Whether it changed.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let palette = s.palettes.open.as_ref().filter(|_| has_code(project));
    let place = palette.and_then(|palette| {
        let Kind::Everywhere(tab) = palette.kind else {
            return None;
        };
        place_of(&palette.rows.get(palette.selected?)?.target, tab)
    });
    let code = &mut s.palettes.code.0;
    code.show(place.as_ref(), project, &s.bell);
    code_preview::poll(code, tx)
}

/// The end of the row of the query.
pub(super) fn buttons(s: &State, palette: &Palette, tab: Tab) -> El {
    let look = &s.look;
    let buttons = row().gap(4.).center_y();
    let outside = has_libraries(tab).then(|| {
        let turn = TxHandler::new(|s: &mut State, _: &mut Tx| turn_outside(s));
        let title = t!("search_everywhere.outside").into_owned();
        checkbox(OUTSIDE_ID, title, palette.with_outside, look, turn)
    });
    let find_window = matches!(tab, Tab::All | Tab::Text).then(|| {
        let title = t!("commands.open_in_find_window").into_owned();
        let open = TxHandler::new(open_in_find_window);
        button(FIND_WINDOW_ID, title, Color::TRANSPARENT, look, open)
            .role("button")
            .hover(look.button_hover())
    });
    let code = may_have_code(tab).then(|| {
        let turn = TxHandler::new(|s: &mut State, _: &mut Tx| turn_code(s));
        let title = t!("search_everywhere.preview").into_owned();
        let is_on = s.project.as_ref().is_some_and(has_code);
        checkbox(PREVIEW_ID, title, is_on, look, turn)
    });
    buttons
        .children(outside)
        .children(find_window)
        .children(code)
        .children(filter::is_there(tab).then(|| filter::button(s, tab)))
}

/// Whether the rows of a tab are places in files.
fn may_have_code(tab: Tab) -> bool {
    !matches!(tab, Tab::Actions | Tab::Git)
}

/// A checkbox at the end of the row of the query.
pub(super) fn checkbox(
    key: impl Into<String>,
    title: String,
    is_on: bool,
    look: &Look,
    turn: TxHandler,
) -> El {
    let ground = match is_on {
        true => look.selected_row(),
        false => Color::TRANSPARENT,
    };
    button(key, title, ground, look, turn)
        .role("checkbox")
        .says_checked(is_on)
        .hover(look.button_hover())
}

pub(super) fn button(
    key: impl Into<String>,
    title: String,
    ground: Color,
    look: &Look,
    pressed: TxHandler,
) -> El {
    row()
        .key(key.into())
        .label(title.clone())
        .h(24.)
        .px(8.)
        .center()
        .radius(surface::CONTROL_RADIUS)
        .fill(ground)
        .keyboard_focus_only()
        .on_press(pressed)
        .child(text(title).font(SMALL).color(look.muted()).a11y_hidden())
}

/// The code under the list, when the person wants it.
pub(super) fn code(s: &State, tab: Tab) -> Option<El> {
    let is_shown = may_have_code(tab) && s.project.as_ref().is_some_and(has_code);
    is_shown.then(|| {
        el().w_full()
            .h(CODE_HEIGHT)
            .border_sides([1., 0., 0., 0.], s.look.border())
            .child(code_preview::view(s, &s.palettes.code.0).h(CODE_HEIGHT))
    })
}

/// For the tests: the file whose code is shown, with the line of the place.
pub fn shown_code(s: &State) -> Option<(&str, usize)> {
    s.palettes.code.0.place()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N34, NV-61: a line of the text is shown with what was found, a symbol at its start, a command has no code.
    #[test]
    fn n34_nv61_the_place_of_a_row() {
        let range = Range::new(Position::new(4, 2), Position::new(9, 1));
        let found = Location {
            path: "a.ts".into(),
            range,
        };
        let target = Target::Found(SearchTarget::Location(found.clone()));
        assert_eq!(place_of(&target, Tab::Text), Some(found));
        let of_a_symbol = place_of(&target, Tab::Symbols).unwrap();
        assert_eq!(of_a_symbol.range, Range::at(Position::new(4, 2)));
        let file = place_of(
            &Target::Found(SearchTarget::File("b.ts".into())),
            Tab::Files,
        );
        assert_eq!(file.unwrap().path, "b.ts");
        assert_eq!(place_of(&Target::Action("ui.x".into()), Tab::All), None);
    }
}
