//! The bar of the tabs over the text (UI-3, UI-16, docs/decisions/0142, 0158, 0175, 0176): the tabs of documents and of
//! native views, each with its icon, its name — with a folder where two files are called the same (ED-06) — and the button
//! that closes it. It is given the order of the tabs and the one in front, so a window with several bars draws each one
//! with it.

use rune::{Color, El, Mods, PointerPress, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    Tab,
    closing::close_together,
    parts,
    tabs::{
        drag,
        looks::{self, Cross},
        menu, pins,
        placement::{self, Placement},
        room::{self, Bar, Layout},
        strip::Group,
        titles,
    },
};
use crate::{
    icons, look,
    plugin::HIDE_ALL_TOOL_WINDOWS,
    scopes,
    shell::{self, title_bar::home_relative},
    surface::CONTROL_RADIUS,
    window::State,
};

/// The keys of the elements of a tab, for the tests and the scenarios: by its id, since a key with `/` is a path of keys
/// for Rune. The first tab of a window is 1.
pub fn tab_key(id: u64) -> String {
    format!("tab-{id}")
}

pub fn close_key(id: u64) -> String {
    format!("close-tab-{id}")
}

/// The key of the icon of the file of a tab.
pub fn tab_icon_key(id: u64) -> String {
    format!("tab-icon-{id}")
}

/// The tabs, the first one clear of the rounded corner of the card (UI-16), and the line under the bar, which the tab in
/// front stands on. `bar`: its number, the one of its split; `order`: its tabs; `front`: the one of them that is shown.
pub fn view(s: &State, bar: Bar, order: &[u64], front: Option<u64>) -> El {
    let editor = &s.editor;
    let placement = placement::of(editor);
    // Between the tabs and the text.
    let line = match placement {
        Placement::Top | Placement::Hidden => el().pin(Some(0.), None, Some(0.), Some(0.)).h(1.),
        Placement::Bottom => el().pin(Some(0.), Some(0.), Some(0.), None).h(1.),
        Placement::Left => el().pin(None, Some(0.), Some(0.), Some(0.)).w(1.),
        Placement::Right => el().pin(Some(0.), Some(0.), None, Some(0.)).w(1.),
    };
    let line = line
        .key("editor-tabs-line")
        .fill(s.look.border())
        .a11y_hidden();
    let around = row()
        .key("editor-tabs")
        .role("tablist")
        .label(t!("editor.tabs").into_owned())
        .w_full();
    let group = editor.parts.splits.layout().group(bar);
    let strip = group.map(|group| group.strip());
    // The pinned tabs are the first ones; a row of their own is over the others, not over nothing (ED-08).
    let mut pinned = strip.map_or(0, |strip| {
        order.iter().filter(|id| strip.is_pinned(**id)).count()
    });
    if !pins::have_a_row(editor) || pinned == order.len() {
        pinned = 0;
    }
    let around = match room::layout(editor) {
        Layout::Scroll | Layout::Squeeze if pinned == 0 => around.h(s.look.measures().title),
        _ => around.min_h(s.look.measures().title),
    }
    .center_y()
    .fill(s.look.color(ColorRole::TabBarBackground))
    .clip_x();
    // The files of every bar of the window tell their names apart, not only the ones beside each other.
    let folders = titles::folders(editor.tabs.iter().map(|tab| &*tab.name));
    let preview = strip.and_then(|strip| strip.preview());
    let mut tabs = Vec::new();
    for (at, &id) in order.iter().enumerate() {
        let in_front = front == Some(id);
        if let Some(tab) = editor.tab(id) {
            let folder = folders.get(&*tab.name).map(String::as_str);
            let folder = folder.unwrap_or_default();
            let tab = tab_of(s, tab, folder, in_front, preview == Some(id));
            tabs.push((id, drag::mark(s, bar, at, order.len(), tab)));
        } else if let Some(tab) = editor.views.iter().find(|tab| tab.id == id) {
            let title = tab.title();
            let name = text(title.clone())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(tab_color(&s.look, in_front))
                .truncate();
            // As in `main`, the picture is the one of the name: the key of a view ends with its file.
            let picture = icons::file_picture(&tab.name());
            let tab = tab_element(s, id, picture, &title, title.clone(), name, in_front);
            tabs.push((id, drag::mark(s, bar, at, order.len(), tab)));
        }
    }
    let inset = look::EDITOR_TABS_INSET;
    if placement.is_aside() {
        let around = col()
            .key("editor-tabs")
            .role("tablist")
            .label(t!("editor.tabs").into_owned())
            .w(placement::WIDTH)
            .shrink_by(0.)
            .h_full()
            .fill(s.look.color(ColorRole::TabBarBackground))
            .child(line);
        return drag::bar(bar, around.child(room::column(s, bar, tabs, inset)));
    }
    let around = around.child(line);
    if pinned == 0 {
        return drag::bar(bar, around.children(room::view(s, bar, tabs, inset)));
    }
    let others = row().w_full().center_y();
    let others = match room::layout(editor) {
        Layout::Rows => others,
        _ => others.h(s.look.measures().title),
    }
    .children(room::view(s, bar, tabs.split_off(pinned), inset));
    let rows = col()
        .w_full()
        .child(room::rows(tabs, inset, s.look.measures().title))
        .child(others);
    drag::bar(bar, around.child(rows))
}

/// The color of the name of a tab whose file has none of its own.
fn tab_color(look: &Look, in_front: bool) -> Color {
    look.color(match in_front {
        true => ColorRole::TabActiveForeground,
        false => ColorRole::Foreground,
    })
}

/// The element of a tab: its icon and its name, what a reader of the screen hears and the button that closes it.
fn tab_element(
    s: &State,
    id: u64,
    picture: icons::Picture,
    title: &str,
    label: String,
    name: El,
    in_front: bool,
) -> El {
    let look = &s.look;
    let looks = looks::of(&s.editor);
    let is_aside = placement::of(&s.editor).is_aside();
    // A pinned tab has its pin in the place of the cross (ED-08).
    let is_pinned = s.editor.parts.splits.is_pinned(id);
    let (does, tooltip, icon) = match is_pinned {
        true => (
            t!("editor.tab.unpin", name = title),
            t!("editor.tab.unpin_tooltip"),
            icons::pin(),
        ),
        false => (
            t!("editor.close", name = title),
            t!("editor.close_tooltip"),
            icons::close(),
        ),
    };
    let close = row()
        .key(close_key(id))
        .role("button")
        .label(does.into_owned())
        .help(tooltip.into_owned())
        .size(look::TAB_CLOSE, look::TAB_CLOSE)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .on_press(move |s: &mut State, _tx: &mut Tx| match is_pinned {
            true => pins::turn(&mut s.editor, id),
            false => super::ask_to_close(&mut s.editor, id),
        })
        // The other tabs of the bar close, this one stays (ED-05).
        .on_press_with(Mods::ALT, move |s: &mut State, _tx: &mut Tx| {
            close_together(&mut s.editor, Group::Others, Some(id));
        })
        .child(
            icon.element(look.dark, look::TAB_ICON, Some(look.text()))
                .a11y_hidden(),
        );
    let (ground, border) = match in_front {
        true => (look.color(ColorRole::TabActiveBackground), look.border()),
        false => (Color::TRANSPARENT, Color::TRANSPARENT),
    };
    // The button has some room around it, the other end of the tab has its padding.
    let padding = look.measures().tab_padding;
    let (left, right, before, after) = match looks.cross {
        // A pin says that the tab is pinned.
        Cross::Hidden if !is_pinned => (padding, padding, None, None),
        Cross::Right | Cross::Hidden => (padding, 0., None, Some(close.ml(padding))),
        Cross::Left => (0., padding, Some(close), None),
    };
    let icon = looks.icon.then(|| {
        let icon = picture.element(look.dark, look::TAB_ICON, None);
        icon.key(tab_icon_key(id)).a11y_hidden()
    });
    let tab = row()
        .key(tab_key(id))
        .role("tab")
        .label(label)
        .says_selected(in_front)
        .h_full()
        // The lines at the sides have room of their own.
        .pl(1. + left)
        .pr(1. + right)
        .gap(look::TAB_GAP)
        .center_y()
        .fill(ground)
        .border_sides(
            match is_aside {
                true => [1., 0., 1., 0.],
                false => [0., 1., 0., 1.],
            },
            border,
        )
        .on_press(move |s: &mut State, _tx: &mut Tx| super::bring_to_front(&mut s.editor, id))
        // Both presses have brought it to the front. The one of the preview stays (ED-07), any other hides the tool
        // windows (ED-16, UI-36).
        .on_double_press(move |s: &mut State, tx: &mut Tx| {
            let was_preview = s.editor.parts.splits.keep(id);
            if !was_preview && parts::tabs::double_click_hides(&s.editor) {
                shell::run(s, HIDE_ALL_TOOL_WINDOWS, Vec::new(), tx);
            }
        })
        .on_middle_press(move |s: &mut State, _tx: &mut Tx| super::ask_to_close(&mut s.editor, id))
        .on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
            menu::open(s, id, (press.x, press.y), tx);
        })
        .children(before)
        .children(icon)
        // In a squeezed row the name gives its room up first.
        .child(name.shrink())
        // One under another the tabs are as wide as the bar, and their crosses stand at its side.
        .children(is_aside.then(|| el().grow(1.)))
        .children(after);
    drag::source(s, id, tab)
}

/// The tab of a document. `folder`: what its name has in front of it to tell it from another file, with a `/`. The name of
/// the preview is italic.
fn tab_of(s: &State, tab: &Tab, folder: &str, in_front: bool, is_preview: bool) -> El {
    let look = &s.look;
    let looks = looks::of(&s.editor);
    let file = match looks.extension {
        true => tab.title(),
        false => looks::without_extension(tab.title()),
    };
    let shown = format!("{folder}{file}");
    // The button of the tab names the file in full.
    let whole = format!("{folder}{}", tab.title());
    // The mark of a file with changes that are not saved, as the other editors have it; a text that cannot be written
    // says so in front of the name too (docs/decisions/0047).
    let mut title = String::new();
    if tab.is_modified() && looks.mark {
        title.push('*');
    }
    if tab.unwritten.is_some() {
        title.push('!');
    }
    title.push_str(&shown);
    let weight = if tab.conflict.is_some() || tab.unwritten.is_some() {
        700.
    } else {
        400.
    };
    // The color of a file of version control (GIT-1), as in the tree.
    let status = s.editor.status_of(tab);
    let color = if tab.unwritten.is_some() {
        look.color(ColorRole::Error)
    } else if let Some(status) = status {
        crate::tool_windows::status_color(status, look)
    } else {
        tab_color(look, in_front)
    };
    let mut name = text(title.clone())
        .font(TextStyle {
            italic: is_preview,
            ..TextStyle::new(UI_TEXT_SIZE, weight)
        })
        .color(color)
        .truncate();
    if tab.is_deleted() {
        name = name.strike(0, title.len(), None);
    }
    // As in the tree (U37).
    let has_errors = s.tool_windows.has_errors(&tab.name);
    if has_errors {
        name = crate::tool_windows::errors::marked(name, title.len(), look);
    }
    let picture = icons::file_picture(tab.title());
    let element = tab_element(s, tab.id, picture, &whole, tab.name.clone(), name, in_front)
        .help(home_relative(&tab.file));
    // The color of its scope (U50); the tab in front has the ground of the text.
    let ground = scopes::background(s, &tab.name, false).filter(|_| !in_front);
    let element = match ground {
        Some(color) => element.fill(color),
        None => element,
    };
    let state = match tab.is_modified() {
        true => Some(t!("editor.modified")),
        false => is_preview.then(|| t!("editor.tab.preview")),
    };
    let errors = has_errors.then(|| t!("tool_windows.has_errors"));
    let said: Vec<_> = state.into_iter().chain(errors).collect();
    match said.is_empty() {
        true => element,
        false => element.a11y_value(said.join(", ")),
    }
}
