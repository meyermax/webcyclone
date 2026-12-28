//! The buttons over what is chosen in a Markdown text (L27, LG-078, ED-147, docs/decisions/0208). They come when the
//! selection rests: while the pointer still chooses, they would run after it.

use std::ops::Range;

use rune::{Align, Cursor, Cx, El, Side, Tx, el, row};
use rust_i18n::t;
use webcyclone_view_api::Says as _;

use super::{
    commands::{self, HEADINGS, TOOLBAR},
    fences::is_in_a_code,
    lists,
    marks::{self, Mark},
};
use crate::{
    editor::{
        Editor,
        code_view::{
            menu::{Act, Item, Line, Menu, Place},
            settings::is_on,
        },
        language::view::{GAP, card},
        markdown::hides_the_text,
        view as editor_view,
    },
    icons,
    tool_windows::shown_keys,
    window::State,
};

/// How long a selection has to stay as it is, in seconds.
const REST: f64 = 0.25;
const BUTTON: f32 = 24.;
const PICTURE: f32 = 16.;

pub const KEY: &str = "markdown-toolbar";
/// The button of the menu of the headings.
pub const HEADING: &str = "markdown-toolbar-heading";

pub fn button_key(command: &str) -> String {
    format!("{KEY}-{command}")
}

/// What the window keeps.
#[derive(Default)]
pub struct Toolbar {
    /// What is chosen, in which tab, and since when.
    chosen: Option<(u64, Range<usize>)>,
    since: f64,
    is_shown: bool,
    /// A button was pressed: the buttons stay over what is chosen after it.
    stays: bool,
}

/// What the buttons would be about; `None`: nothing is chosen in a Markdown text, or they are not wanted.
fn chosen(editor: &Editor) -> Option<(u64, Range<usize>)> {
    let tab = editor.front().filter(|tab| tab.language == "markdown")?;
    let (start, end) = tab.edit.range();
    let is_wanted = start != end
        && tab.edit.focused
        && !tab.edit.has_extra_carets()
        && !tab.is_composing()
        && !hides_the_text(editor);
    if !is_wanted {
        return None;
    }
    let settings = editor.link.as_ref().map(|link| &link.settings)?;
    let has_words = !tab.edit.text[start..end].trim().is_empty();
    (has_words && is_on(settings, TOOLBAR)).then_some((tab.id, start..end))
}

/// The start of a frame: the buttons come over a selection that rests, and go with it. Whether there is something else to
/// draw.
pub fn tick(editor: &mut Editor, now: f64, tx: &mut Tx) -> bool {
    let chosen = chosen(editor);
    let toolbar = &mut editor.parts.markdown.toolbar;
    let stays = std::mem::take(&mut toolbar.stays);
    let was_shown = toolbar.is_shown;
    if chosen != toolbar.chosen {
        toolbar.is_shown = was_shown && stays && chosen.is_some();
        toolbar.chosen = chosen;
        toolbar.since = now;
    }
    if toolbar.chosen.is_some() && !toolbar.is_shown {
        let comes = toolbar.since + REST;
        if now < comes {
            tx.wake_at(comes);
        } else {
            let is_shown = !is_code(editor);
            editor.parts.markdown.toolbar.is_shown = is_shown;
        }
    }
    editor.parts.markdown.toolbar.is_shown != was_shown
}

fn is_code(editor: &Editor) -> bool {
    let toolbar = &editor.parts.markdown.toolbar;
    let place = toolbar.chosen.as_ref();
    let tab = place.and_then(|(id, range)| Some((editor.tab(*id)?, range.start)));
    tab.is_some_and(|(tab, at)| is_in_a_code(&tab.edit.text, at))
}

pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let toolbar = &s.editor.parts.markdown.toolbar;
    let (id, range) = toolbar.chosen.as_ref().filter(|_| toolbar.is_shown)?;
    let tab = s.editor.front().filter(|tab| tab.id == *id)?;
    let boxes = cx.field_selection_rects(&editor_view::text_key(*id));
    let [_, top, _, height] = cx.window_layout(&editor_view::scroll_key(*id))?;
    // Over the first of its lines that is in sight.
    let is_in_sight = |[_, y, _, line]: &[f32; 4]| *y >= top && y + line <= top + height;
    let first = boxes.into_iter().find(is_in_sight)?;

    let text = &tab.edit.text;
    let look = &s.look;
    let keys_of = |command: &str| {
        let keymap = s.project.as_ref()?.keymap.keymap();
        keymap.shortcuts(command).first().map(shown_keys)
    };
    let button = |key: String, name: String, picture: icons::Picture, is_chosen: bool| {
        let button = el()
            .key(key)
            .role("button")
            .label(name.clone())
            .size(BUTTON, BUTTON)
            .center()
            .radius(4.)
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .says_checked(is_chosen)
            .child(picture.element(look.dark, PICTURE, Some(look.text())));
        match is_chosen {
            true => button.fill(look.button_on()),
            false => button,
        }
    };
    let of_a_command = |command: &'static str, name: String, picture, is_chosen| {
        let help = match keys_of(command) {
            Some(keys) => format!("{name} {keys}"),
            None => name.clone(),
        };
        button(button_key(command), name, picture, is_chosen)
            .help(help)
            .on_press(move |s: &mut State, _: &mut Tx| {
                s.editor.parts.markdown.toolbar.stays = true;
                let _ = commands::run(s, command);
            })
    };
    let has = |mark| marks::has(text, range, mark);
    let line = look.line_on(look.popup());
    let edge = || el().w(1.).h(PICTURE).mx(3.).fill(line);
    let heading = button(
        HEADING.into(),
        t!("editor.markdown.buttons.heading").into_owned(),
        icons::markdown_heading(),
        lists::level_of(text, range.start) > 0,
    )
    .on_press(|s: &mut State, _: &mut Tx| headings(s));
    // The words would stay over the menu.
    let heading = match s.editor.parts.code_view.menu.is_some() {
        true => heading,
        false => heading.help(t!("editor.markdown.buttons.heading").into_owned()),
    };
    let bar = card(KEY, look)
        .role("toolbar")
        .label(t!("editor.markdown.buttons.bar").into_owned())
        .padding(3.)
        .child(
            row()
                .gap(2.)
                .center_y()
                .child(heading)
                .child(edge())
                .child(of_a_command(
                    commands::BOLD,
                    t!("editor.markdown.buttons.bold").into_owned(),
                    icons::markdown_bold(),
                    has(Mark::Bold),
                ))
                .child(of_a_command(
                    commands::ITALIC,
                    t!("editor.markdown.buttons.italic").into_owned(),
                    icons::markdown_italic(),
                    has(Mark::Italic),
                ))
                .child(of_a_command(
                    commands::STRUCK,
                    t!("editor.markdown.buttons.strikethrough").into_owned(),
                    icons::markdown_strikethrough(),
                    has(Mark::Struck),
                ))
                .child(of_a_command(
                    commands::CODE,
                    t!("editor.markdown.buttons.code").into_owned(),
                    icons::markdown_code(),
                    has(Mark::Code),
                ))
                .child(of_a_command(
                    commands::LINK,
                    t!("editor.markdown.buttons.link").into_owned(),
                    icons::markdown_link(),
                    false,
                ))
                .child(edge())
                .child(of_a_command(
                    commands::BULLETS,
                    t!("editor.markdown.buttons.bullets").into_owned(),
                    icons::markdown_bullets(),
                    false,
                ))
                .child(of_a_command(
                    commands::NUMBERS,
                    t!("editor.markdown.buttons.numbers").into_owned(),
                    icons::markdown_numbers(),
                    false,
                ))
                .child(of_a_command(
                    commands::TASKS,
                    t!("editor.markdown.buttons.tasks").into_owned(),
                    icons::markdown_tasks(),
                    false,
                )),
        );
    Some(bar.anchored_rect(first, Side::Top, Align::Start, GAP))
}

/// Opens the menu of the headings under its button.
fn headings(s: &mut State) {
    let Some(tab) = s.editor.front() else {
        return;
    };
    let level = lists::level_of(&tab.edit.text, tab.edit.range().0);
    let titles = [
        t!("editor.markdown.levels.paragraph"),
        t!("editor.markdown.levels.heading_1"),
        t!("editor.markdown.levels.heading_2"),
        t!("editor.markdown.levels.heading_3"),
        t!("editor.markdown.levels.heading_4"),
        t!("editor.markdown.levels.heading_5"),
        t!("editor.markdown.levels.heading_6"),
    ];
    let commands = HEADINGS.into_iter().zip(titles).enumerate();
    let lines = commands.map(|(at, ((command, _), title))| {
        Line::Item(Item {
            title: title.into_owned(),
            is_checked: at == level,
            act: Act::Command(command),
        })
    });
    let menu = Menu::new(Place::Below(HEADING.into()), lines.collect());
    s.editor.parts.markdown.toolbar.stays = true;
    s.editor.parts.code_view.menu = Some(menu);
}
