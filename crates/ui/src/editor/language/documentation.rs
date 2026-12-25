//! Quick Documentation beyond the answer of the language (N29, NV-23, NV-24, docs/decisions/0186): what the person asked for
//! with the keys stays while the pointer goes elsewhere, its links open for a press of the person, the popup has a menu
//! and a size.
//!
//! The text is of a package, not of the person: a link does nothing by itself, its address is shown under the pointer
//! before it is pressed, and what an agent presses opens nothing (SEC-1).

/// The tool window.
pub mod window;

use std::time::Duration;

use rune::{
    Align, Color, Cursor, Drag, El, Phase, ScrollSpec, Side, TextStyle, Tx, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        languages::Location,
        settings::Settings as _,
        text::{Position, Range},
        values::Value,
    },
    is_for_agent,
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{Hover, link, prose, put_caret, tools, view};
use crate::{
    editor::{
        Editor,
        code_view::{
            menu::{self, Act, Item, Line, Menu, Place},
            settings::choice,
        },
    },
    scroll_bars,
    window::State,
};

/// The setting: the pointer that rests on a name shows its documentation.
pub const ON_MOUSE_MOVE: &str = "editor.documentation-on-mouse-move";
/// The setting: how many milliseconds the pointer rests before.
pub const DELAY: &str = "editor.documentation-delay";
pub const DELAY_STANDARD: i64 = 500;
/// A longer wait is a mistake in the settings.
const LONGEST: i64 = 10_000;
/// The setting: the buttons under the documentation are shown, not only its menu.
pub const TOOLBAR: &str = "editor.documentation-toolbar";
/// The setting: how large the text of the documentation is.
pub const FONT_SIZE: &str = "editor.documentation-font-size";
pub const NORMAL: &str = "normal";
pub const SMALL: &str = "small";
pub const LARGE: &str = "large";
pub const LARGEST: &str = "largest";

/// The keys of the elements.
pub const MORE: &str = "documentation-menu";
pub const EDIT_SOURCE: &str = "documentation-edit-source";
pub const WIDER: &str = "documentation-wider";
pub const HIGHER: &str = "documentation-higher";
/// The address of the link under the pointer.
pub const ADDRESS: &str = "documentation-address";

/// How wide and high the popup gets by itself; more of the text scrolls.
const WIDTH: f32 = 560.;
const HEIGHT: f32 = 280.;
/// The smallest and the largest size a person gives it.
const SMALLEST: [f32; 2] = [120., 60.];
const GREATEST: [f32; 2] = [1200., 900.];
const FOOTER: f32 = 24.;
const EDGE: f32 = 5.;

/// What the popup keeps between two documentations.
#[derive(Default)]
pub struct Documentation {
    /// The size the person gave it: the project keeps it.
    size: Option<[f32; 2]>,
    is_resized: bool,
    /// The link under the pointer and its place in the window.
    over: Option<(String, [f32; 4])>,
    /// The tool window and its pages.
    pub(super) window: window::Kept,
}

impl Documentation {
    /// The popup went.
    pub(super) fn forget(&mut self) {
        self.is_resized = false;
        self.over = None;
    }

    pub(super) fn is_resized(&self) -> bool {
        self.is_resized
    }
}

/// The size the person gave the popup, for the file of the projects.
pub(crate) fn kept(editor: &Editor) -> Option<[f32; 2]> {
    editor.language.documentation.size
}

/// The popup has the size it had in the project before; a file may say any.
pub(crate) fn put_back(editor: &mut Editor, size: [f32; 2]) {
    editor.language.documentation.size = Some(within(size));
}

fn within([width, height]: [f32; 2]) -> [f32; 2] {
    [
        width.clamp(SMALLEST[0], GREATEST[0]),
        height.clamp(SMALLEST[1], GREATEST[1]),
    ]
}

/// How long the pointer rests on a name before its documentation comes.
pub(super) fn delay(editor: &Editor) -> Duration {
    let settings = editor.link.as_ref().map(|link| &link.settings);
    let delay = match settings.map(|settings| settings.get(DELAY.into())) {
        Some(Ok(Value::Integer(delay))) => delay.clamp(0, LONGEST),
        _ => DELAY_STANDARD,
    };
    Duration::from_millis(delay as u64)
}

/// The size of the text of the documentation.
pub(super) fn text_size(settings: Option<&SettingsStore>) -> f32 {
    match settings
        .map(|settings| choice(settings, FONT_SIZE))
        .as_deref()
    {
        Some(SMALL) => UI_TEXT_SIZE - 2.,
        Some(LARGE) => UI_TEXT_SIZE + 2.,
        Some(LARGEST) => UI_TEXT_SIZE + 5.,
        _ => UI_TEXT_SIZE,
    }
}

/// Edit Source: to the declaration of the name the documentation is about. Whether one is shown.
pub(super) fn edit_source(editor: &mut Editor) -> bool {
    let Some(at) = editor
        .language
        .hover
        .as_ref()
        .map(|hover| hover.range.start)
    else {
        return false;
    };
    crate::editor::take_focus(editor);
    put_caret(editor, at);
    editor.language.close_hover();
    link::go(editor);
    true
}

/// A person pressed a link of the documentation: a page opens in the browser, the place of a file in the editor.
pub(super) fn follow(s: &mut State, address: &str, tx: &mut Tx) {
    if is_for_agent() {
        return;
    }
    if is_a_page(address) {
        return link::open_address(s, address, tx);
    }
    let paths = s.editor.link.as_ref().map(|link| link.paths.clone());
    let place = paths.and_then(|paths| {
        let mut place = place_of(address)?;
        place.path = paths.name(&place.path).ok()?;
        Some(place)
    });
    match place {
        Some(place) => {
            s.editor.language.close_hover();
            crate::editor::take_focus(&mut s.editor);
            link::open_place(&mut s.editor, &place);
        }
        None => {
            let said = t!("editor.code_view.documentation.no_place", link = address);
            tools::say(&mut s.editor, said.into_owned());
        }
    }
}

pub(in crate::editor) fn is_a_page(address: &str) -> bool {
    let lower = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The place of a `file:` address, as a language server writes the target of `{@link}`: `file:///a/b.ts#L12,5`, lines and
/// columns from one. An address with a host is of another computer: `None`.
fn place_of(address: &str) -> Option<Location> {
    let rest = address.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let (path, part) = rest.split_once('#').unwrap_or((rest, ""));
    if !path.starts_with('/') || path.starts_with("//") {
        return None;
    }
    let path = decoded(path)?;
    // `/C:/a.ts` on Windows.
    let is_drive = cfg!(windows) && path.as_bytes().get(2) == Some(&b':');
    let path = if is_drive { path[1..].to_owned() } else { path };
    let mut numbers = part.trim_start_matches('L').split([',', ':', '-']);
    let mut next = || numbers.next()?.trim_start_matches('L').parse::<u32>().ok();
    let line = next().unwrap_or(1).saturating_sub(1);
    let character = next().unwrap_or(1).saturating_sub(1);
    let at = Position::new(line, character);
    Some(Location {
        path,
        range: Range::new(at, at),
    })
}

/// The characters behind `%20` and the like; `None` when they are none.
pub(in crate::editor) fn decoded(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let digits = [rest.next()?, rest.next()?];
        let digits = std::str::from_utf8(&digits).ok()?;
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
    }
    let path = String::from_utf8(bytes).ok()?;
    (!path.contains('\0')).then_some(path)
}

/// What a button of the documentation does, and an item of its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    EditSource,
    /// Into the tool window.
    InWindow,
}

pub(in crate::editor) fn press(s: &mut State, button: Button) {
    match button {
        Button::EditSource => {
            edit_source(&mut s.editor);
        }
        Button::InWindow => {
            window::take_the_popup(s, true);
        }
    }
}

/// Opens the menu of the documentation under its button.
fn open_menu(s: &mut State) {
    let mut lines = vec![Line::Title(
        t!("editor.code_view.documentation.font_size").into_owned(),
    )];
    let sizes = [
        (t!("editor.code_view.choices.small"), SMALL),
        (t!("editor.code_view.choices.normal"), NORMAL),
        (t!("editor.code_view.choices.large"), LARGE),
        (t!("editor.code_view.choices.largest"), LARGEST),
    ];
    let sizes = sizes.map(|(title, size)| menu::choice(s, title.into_owned(), FONT_SIZE, size));
    lines.extend(sizes);
    lines.extend([
        Line::Separator,
        menu::switch(
            s,
            t!("editor.code_view.documentation.toolbar").into_owned(),
            TOOLBAR,
        ),
        menu::switch(
            s,
            t!("editor.code_view.documentation.on_mouse_move").into_owned(),
            ON_MOUSE_MOVE,
        ),
        Line::Separator,
        Line::Item(Item {
            title: t!("editor.code_view.documentation.edit_source").into_owned(),
            is_checked: false,
            act: Act::Documentation(Button::EditSource),
        }),
        Line::Item(Item {
            title: t!("editor.code_view.documentation.in_window").into_owned(),
            is_checked: false,
            act: Act::Documentation(Button::InWindow),
        }),
    ]);
    let menu = Menu::new(Place::Under(MORE.into()), lines);
    s.editor.parts.code_view.menu = Some(menu);
}

/// The popup of the documentation over the name at `name`; `drawn` is where it was in the frame before.
pub(super) fn popup(s: &State, hover: &Hover, name: [f32; 4], drawn: Option<[f32; 4]>) -> El {
    let look = &s.look;
    let kept = &s.editor.language.documentation;
    let settings = s.editor.link.as_ref().map(|link| &link.settings);
    let problems = hover.problems.iter();
    let body = col()
        .w_full()
        .px(10.)
        .py(8.)
        .gap(6.)
        .scroll(ScrollSpec::default())
        .children(problems.map(|problem| view::said(problem, look)))
        .children(crate::editor::problems::fixes::of_the_hint(s, look))
        .child(prose::with_links(
            &hover.markdown,
            text_size(settings),
            look,
        ));
    let body = match kept.size {
        Some(_) => body.grow(1.).min_h(0.),
        None => body.max_h(HEIGHT),
    };
    let card = view::card(view::HOVER, look)
        .role("tooltip")
        .on_hover_change(|s: &mut State, over, tx: &mut Tx| {
            super::over_the_hover(&mut s.editor, over, tx);
        })
        .child(scroll_bars::down(body, look))
        .child(footer(s, look));
    let card = match kept.size {
        Some([width, height]) => card.w(width).h(height),
        None => card.max_w(WIDTH),
    };
    let card = match drawn {
        Some(drawn) => card.children(edges(drawn, name)),
        None => card,
    };
    card.anchored_rect(name, Side::Top, Align::Start, view::GAP)
}

fn button(key: &'static str, label: String, look: &Look) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .h(20.)
        .px(6.)
        .center()
        .radius(4.)
        .hover(look.hover())
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
}

fn words(what: impl Into<String>, color: Color) -> El {
    text(what.into())
        .font(TextStyle::new(UI_TEXT_SIZE, 420.))
        .color(color)
}

/// The buttons under the documentation, when the setting shows them, and its menu.
fn footer(s: &State, look: &Look) -> El {
    let mut footer = row().w_full().h(FOOTER).px(4.).gap(4.).center_y();
    if super::is_on(&s.editor, TOOLBAR) {
        let title = t!("editor.code_view.documentation.edit_source").into_owned();
        let source = button(EDIT_SOURCE, title.clone(), look)
            .on_press(|s: &mut State, _: &mut Tx| press(s, Button::EditSource))
            .child(words(title, look.popup_text()));
        footer = footer.child(source);
    }
    let more = t!("editor.code_view.documentation.more").into_owned();
    let more = button(MORE, more, look)
        .on_press(|s: &mut State, _: &mut Tx| open_menu(s))
        .child(words("⋮", look.muted()));
    footer.child(el().grow(1.)).child(more)
}

/// The edges a person drags: the right one, and the one that is away from the name.
fn edges(drawn: [f32; 4], name: [f32; 4]) -> [El; 2] {
    let [_, y, width, height] = drawn;
    let is_above = y < name[1];
    let edge = |key: &'static str, cursor| {
        el().key(key)
            .role("separator")
            .label(t!("shell.resize").into_owned())
            .cursor(cursor)
            .preserve_focus_on_press(true)
    };
    let wider = edge(WIDER, Cursor::ResizeColumn)
        .absolute(width - EDGE, 0.)
        .w(EDGE)
        .h_full()
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            resize(s, drag, [width, height], |drag| [drag.dx, 0.], tx);
        });
    let top = if is_above { 0. } else { height - EDGE };
    let higher = edge(HIGHER, Cursor::ResizeRow)
        .absolute(0., top)
        .h(EDGE)
        .w_full()
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            let way = if is_above { -1. } else { 1. };
            resize(s, drag, [width, height], |drag| [0., way * drag.dy], tx);
        });
    [wider, higher]
}

/// A move of the drag of an edge: the popup is as large as it was at the press and as far as the pointer went.
fn resize(
    s: &mut State,
    drag: &mut Drag,
    drawn: [f32; 2],
    travel: impl Fn(&Drag) -> [f32; 2],
    tx: &mut Tx,
) {
    let kept = &mut s.editor.language.documentation;
    if drag.phase == Phase::Down {
        [drag.data_xy[0], drag.data_xy[1]] = drawn;
        kept.is_resized = true;
        return;
    }
    let by = travel(drag);
    kept.size = Some(within([drag.data_xy[0] + by[0], drag.data_xy[1] + by[1]]));
    kept.is_resized = drag.phase != Phase::Up;
    tx.instant();
}

/// The pointer came to a link of the documentation, or left it.
pub(super) fn over_a_link(s: &mut State, address: Option<&str>, place: Option<[f32; 4]>) {
    let over = address.map(str::to_owned).zip(place);
    s.editor.language.documentation.over = over;
}

/// Where the link under the pointer leads, under it: the words of a link may say another address.
pub(super) fn address(s: &State) -> Option<El> {
    let look = &s.look;
    let (address, place) = s.editor.language.documentation.over.as_ref()?;
    let card = view::card(ADDRESS, look)
        .role("tooltip")
        .label(address.clone())
        .max_w(WIDTH)
        .px(8.)
        .py(4.)
        .child(words(address.as_str(), look.muted()).truncate());
    Some(card.anchored_rect(*place, Side::Bottom, Align::Start, view::GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N29, NV-24: the address of `{@link}` is a place of a file; one of another computer or without a path is none.
    #[test]
    fn n29_nv24_the_place_a_link_leads_to() {
        let place = |address: &str| {
            let Location { path, range } = place_of(address)?;
            Some((path, range.start.line, range.start.character))
        };
        let at = |path: &str, line, character| Some((path.to_owned(), line, character));
        assert_eq!(place("file:///w/a.ts#L12,5"), at("/w/a.ts", 11, 4));
        assert_eq!(place("file:///w/a.ts#12"), at("/w/a.ts", 11, 0));
        assert_eq!(place("file://localhost/w/a.ts"), at("/w/a.ts", 0, 0));
        assert_eq!(place("file:///w/%D1%8F%20b.ts"), at("/w/я b.ts", 0, 0));
        for address in [
            "file://server/share/a.ts",
            "file:////server/share/a.ts",
            "file:///a%ZZ",
            "file:///a%00b",
            "command:open?a",
            "a.ts",
        ] {
            assert_eq!(place(address), None, "{address}");
        }
        assert!(is_a_page("https://example.com") && is_a_page("HTTP://example.com"));
        assert!(!is_a_page("javascript:alert(1)") && !is_a_page("я") && !is_a_page("file:///a"));
    }
}
