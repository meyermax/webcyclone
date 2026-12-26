//! How the preview of a Markdown text is drawn: the text, the edge that is dragged, the preview, and the three buttons in
//! the corner (docs/decisions/0208).

use rune::{Cursor, Cx, Drag, El, Phase, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{Markdown, MarkdownStyle};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    BELOW, LONGEST, Layout, Seen, Shown, heard, html, layout_of, put, settings_of, size_of,
};
use crate::{
    color_schemes,
    editor::{
        Tab,
        code_view::{corner, settings::is_on, stripe},
        language::prose,
        splits::view::enter_tab,
    },
    icons, scroll_bars,
    window::State,
};

/// Around the text of the preview.
const PAD: f32 = 24.;
/// The edge between the halves is as wide for the pointer; its line is one point.
const EDGE: f32 = 7.;
/// The least share of the place that a half has.
const LEAST: f32 = 0.1;
const BUTTON: f32 = 22.;
const PICTURE: f32 = 16.;
/// Between the corner and the buttons, and between them and the numbers of the problems.
const MARGIN: f32 = 14.;
const GAP: f32 = 8.;
/// More blocks than this Rune draws only where they are seen (`Markdown::windowed`).
const EVERY: usize = 32;

/// The key of what a tab shows: the text, the preview and the edge.
pub fn sides_key(id: u64) -> String {
    format!("markdown-sides-{id}")
}

/// The key of the viewport of a preview.
pub fn scroll_key(id: u64) -> String {
    format!("markdown-scroll-{id}")
}

/// The key of the blocks of a preview.
pub fn page_key(id: u64) -> String {
    format!("markdown-page-{id}")
}

pub fn edge_key(id: u64) -> String {
    format!("markdown-edge-{id}")
}

pub fn button_key(layout: Layout, id: u64) -> String {
    format!("{}-{id}", layout.command())
}

/// A block of a preview that has `count` of them, by the keys Rune gives them.
pub fn block_path(id: u64, count: usize, block: usize) -> String {
    let page = page_key(id);
    match count > EVERY {
        true => format!("{page}/vblocks/b{block}"),
        false => format!("{page}/b{block}"),
    }
}

/// The text of a tab with its preview and the buttons; `text` alone for a text that has none.
pub(in crate::editor) fn around(s: &State, cx: &Cx<State>, tab: &Tab, text: El) -> El {
    if tab.language != "markdown" {
        return text;
    }
    let id = tab.id;
    let layout = layout_of(settings_of(&s.editor), tab);
    let settings = settings_of(&s.editor);
    let is_below = settings.is_some_and(|settings| is_on(settings, BELOW));
    let is_beside = !is_below;
    let share = match layout {
        Layout::Both => s.editor.parts.markdown.share,
        Layout::Text | Layout::Preview => 1.,
    };
    let half = |half: El, share: f32| {
        let half = half.grow(share).flex_basis(0.).min_w(0.).min_h(0.);
        match is_below {
            true => half.w_full(),
            false => half.h_full(),
        }
    };
    let text = layout.has_text().then(|| half(text, share));
    let edge = (layout == Layout::Both).then(|| edge(s, cx, id, is_beside));
    let preview = layout.has_preview().then(|| {
        let of_the_preview = match layout {
            Layout::Both => 1. - share,
            Layout::Text | Layout::Preview => 1.,
        };
        half(preview(s, cx, tab), of_the_preview)
    });
    // With a key and in one place of the tree whatever is shown: the text keeps its focus and its scroll.
    let sides = if is_below { col() } else { row() };
    let sides = sides
        .key(sides_key(id))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .children(text)
        .children(edge)
        .children(preview);
    match tab.parts.beside.is_open {
        true => sides,
        false => sides.child(buttons(s, cx, tab, layout, is_below)),
    }
}

/// The three buttons, over the right upper corner: of the preview, or of the text at the left of its problems.
fn buttons(s: &State, cx: &Cx<State>, tab: &Tab, layout: Layout, is_below: bool) -> El {
    let id = tab.id;
    let look = &s.look;
    let is_over_the_text = !layout.has_preview() || layout.has_text() && is_below;
    let of_the_problems = is_over_the_text
        .then(|| cx.layout_size(&corner::widget_key(id)))
        .flatten()
        .map_or(0., |[width, _]| width + GAP);
    let button = |of: Layout| {
        let (name, picture) = match of {
            Layout::Text => (t!("editor.markdown.buttons.text"), icons::layout_text()),
            Layout::Both => (t!("editor.markdown.buttons.both"), icons::layout_both()),
            Layout::Preview => (
                t!("editor.markdown.buttons.preview"),
                icons::layout_preview(),
            ),
        };
        let is_chosen = of == layout;
        let color = if is_chosen { look.text() } else { look.muted() };
        let button = el()
            .key(button_key(of, id))
            .role("radio")
            .label(name.clone().into_owned())
            .help(name.into_owned())
            .says_checked(is_chosen)
            .size(BUTTON, BUTTON)
            .center()
            .radius(4.)
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .keyboard_focus_only()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                enter_tab(&mut s.editor, id);
                put(s, id, of, tx);
            })
            .child(picture.element(look.dark, PICTURE, Some(color)));
        match is_chosen {
            true => button.fill(look.button_on()),
            false => button,
        }
    };
    let look_of_the_code = color_schemes::on_code(look);
    row()
        .key(format!("markdown-layouts-{id}"))
        .role("radiogroup")
        .label(t!("editor.markdown.bar").into_owned())
        .pin(
            None,
            Some(2.),
            Some(stripe::WIDTH + MARGIN + of_the_problems),
            None,
        )
        .gap(2.)
        .radius(4.)
        // The words of a page are under them.
        .fill(look_of_the_code.editor_card())
        .children(Layout::ALL.map(button))
}

/// The edge between the text and the preview; dragged, it gives more to one of them.
fn edge(s: &State, cx: &Cx<State>, id: u64, is_beside: bool) -> El {
    let [width, height] = cx.layout_size(&sides_key(id)).unwrap_or_default();
    let whole = if is_beside { width } else { height };
    let mark = el().fill(s.look.border()).a11y_hidden();
    let edge = el()
        .key(edge_key(id))
        .role("separator")
        .label(t!("editor.markdown.edge").into_owned())
        .center()
        .shrink_by(0.)
        .preserve_focus_on_press(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            let share = &mut s.editor.parts.markdown.share;
            let travel = if is_beside { drag.dx } else { drag.dy };
            match drag.phase {
                Phase::Down => drag.data = *share,
                Phase::Move if whole > 0. => {
                    *share = (drag.data + travel / whole).clamp(LEAST, 1. - LEAST);
                    tx.instant();
                }
                Phase::Up if drag.escaped => *share = drag.data,
                _ => {}
            }
        });
    match is_beside {
        true => edge
            .w(EDGE)
            .h_full()
            .cursor(Cursor::ResizeColumn)
            .child(mark.w(1.).h_full()),
        false => edge
            .h(EDGE)
            .w_full()
            .cursor(Cursor::ResizeRow)
            .child(mark.h(1.).w_full()),
    }
}

fn preview(s: &State, cx: &Cx<State>, tab: &Tab) -> El {
    let look = color_schemes::on_code(&s.look);
    let look: &Look = &look;
    let id = tab.id;
    let place = col()
        .role("region")
        .label(t!("editor.markdown.preview", name = tab.title()).into_owned())
        .fill(look.editor_card());
    let Some(shown) = &tab.parts.markdown.shown else {
        return place;
    };
    if shown.is_too_long() {
        let size = (shown.text.len() as f32 / LONGEST as f32).ceil();
        let words = t!("editor.markdown.too_long", size = size).into_owned();
        let words = text(words)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.muted());
        return place.child(words.padding(PAD));
    }
    read_places(cx, tab, shown);
    // As wide as the column was in the last frame.
    let column = cx
        .layout(&scroll_key(id))
        .map(|[_, _, width, _]| width - 2. * PAD);
    let size = settings_of(&s.editor).map_or(UI_TEXT_SIZE, size_of);
    let viewport = col()
        .key(scroll_key(id))
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .focusable(true)
        .no_focus_ring()
        .on_scroll_offset(heard(tab, &s.bell))
        .child(
            col()
                .w_full()
                .padding(PAD)
                .child(page(tab, shown, size, column, look)),
        );
    place.child(scroll_bars::down(viewport, look))
}

/// The blocks of the text.
fn page(tab: &Tab, shown: &Shown, size: f32, column: Option<f32>, look: &Look) -> El {
    let id = tab.id;
    let pictures = shown.pictures.clone();
    Markdown::new(shown.body())
        .key(page_key(id))
        .input_transform(html::transform())
        .windowed(true)
        .wrap_anywhere(true)
        .selectable(true)
        .images(move |address| pictures.of(address))
        // A drawing in lines has twice the pixels of its own size.
        .image_frame(|picture, frame| {
            let picture = picture.cursor(Cursor::Default);
            match frame.image.intrinsic_size() {
                Some([width, _]) => picture.max_w(width),
                None => picture,
            }
        })
        .renderers(tab.parts.markdown.diagrams.renderers(look, size))
        .link_menu(false)
        .on_link_tx(move |s: &mut State, address, tx| super::press(s, id, address, tx))
        .on_link_key(id)
        .link_help(|address| Some(address.to_owned()))
        .on_task_tx(move |s: &mut State, _, at, is_checked, _: &mut Tx| {
            super::check(s, id, at, is_checked);
        })
        .render(&style(look, size, column))
}

/// How wide the diagrams are at most in a column so wide. A wider one is drawn smaller, however small, as in the reference:
/// all of it is seen. In steps: a diagram is laid out again for another width, and the edge of the preview is dragged.
fn width_of_a_diagram(column: Option<f32>) -> f32 {
    const MOST: f32 = 900.;
    const STEP: f32 = 20.;
    let column = column.unwrap_or(MOST).min(MOST);
    (column / STEP).floor() * STEP
}

/// The letters and the gaps of a page: the ones of the documentation, with the headings bigger.
fn style(look: &Look, size: f32, column: Option<f32>) -> MarkdownStyle {
    /// How much bigger the letters of a heading are, from the first level.
    const HEADINGS: [f32; 6] = [2., 1.5, 1.25, 1.1, 1., 0.9];
    let gap = (size * 0.8).round();
    let ground = look.color(ColorRole::MutedBackground);
    let border = look.color(ColorRole::Border);
    // The border of the windows cannot be seen on this ground in a dark theme.
    let edge = look.muted().alpha(0.5);
    let mut style = prose::style(look, size)
        .diagram(look.editor_card(), edge, look.muted())
        .diagram_surface(ground, border, look.editor_card())
        .diagram_note(ground, edge)
        .diagram_font(TextStyle::new(size - 1., 400.))
        .diagram_max_width(width_of_a_diagram(column))
        .diagram_min_scale(0.)
        .paragraph_margin(gap, gap)
        .image_margin(gap, gap)
        .code_margin(gap, gap)
        .code_block_padding(12., 10.)
        .table_margin(gap, gap)
        .list_margin(gap, gap)
        .list(size * 1.8, (size * 0.3).round())
        .quote_margin(gap, gap)
        .rule_margin(size * 1.5, size * 1.5);
    for (level, scale) in (1..).zip(HEADINGS) {
        let above = if level < 3 { size * 1.7 } else { size * 1.4 };
        style = style
            .heading_font(level, TextStyle::new((size * scale).round(), 650.))
            .heading_margin(level, above.round(), gap);
    }
    style
}

/// Asks the last frame where the blocks were that it drew: the text is scrolled by them. The places do not change when the
/// preview is scrolled.
fn read_places(cx: &Cx<State>, tab: &Tab, shown: &Shown) {
    /// More blocks than this are not in sight.
    const MOST: usize = 400;
    let scrolls = &tab.parts.markdown.scrolls;
    let count = shown.pieces.count();
    let Some([_, start, _, _]) = cx.layout(&scroll_key(tab.id)) else {
        return;
    };
    let place = |block: usize| -> Option<[f32; 2]> {
        let [_, top, _, height] = cx.layout(&block_path(tab.id, count, block))?;
        Some([top - start, height])
    };
    let near = scrolls.near.get().min(count.saturating_sub(1));
    let around = (0..count).flat_map(|far| [near.checked_sub(far), Some(near + far)]);
    let mut around = around.flatten().filter(|block| *block < count);
    let found = around.find_map(|block| Some((block, place(block)?)));
    let Some((found, at)) = found else {
        return;
    };
    let before = (0..found).rev().map_while(&place).take(MOST);
    let mut places: Vec<[f32; 2]> = before.collect();
    let first = found - places.len();
    places.reverse();
    places.push(at);
    places.extend((found + 1..count).map_while(place).take(MOST));
    scrolls.near.set(first + places.len() / 2);
    scrolls.seen.replace(Seen { first, places });
}
