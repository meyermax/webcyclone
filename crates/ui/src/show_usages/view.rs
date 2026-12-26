//! How Show Usages looks: the name with how many usages there are and where; the scope, Open in Find Tool Window; what is
//! typed; the rows, each with its file, the number of its line and its code.

use rune::{
    Align, Cx, El, GrowthSpec, ScrollSpec, Side, Span, TextStyle, Transition, Tx, TxHandler, col,
    el, rich, row, text,
};
use rust_i18n::t;
use webcyclone_core::api::{
    icons::{ActionIcon, Icon},
    themes::ColorRole,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    CONTEXT, ShowUsages,
    rows::{Row, Scope},
};
use crate::{
    editor::{
        code,
        data::language_of,
        find::{
            history,
            view::{keys_of, picture_button},
        },
        language::{
            self,
            view::{GAP, place_of},
        },
    },
    find_window, icons,
    look::ICON_SIZE,
    scroll_bars,
    surface::{self, CONTROL_RADIUS, LIST_PADDING, ROW_PADDING, ROW_RADIUS},
    window::State,
};

/// The keys of the list and of its parts.
pub const LIST: &str = "show-usages";
pub const STATUS: &str = "show-usages-status";
pub const SCOPE: &str = "show-usages-scope";
pub const TO_FIND_WINDOW: &str = "show-usages-open-in-find-window";
pub const SETTINGS: &str = "show-usages-settings";
const ROWS: &str = "show-usages-rows";

pub fn row_key(index: usize) -> String {
    format!("{LIST}-row-{index}")
}

const WIDTH: f32 = 720.;
const TOP: f32 = 34.;
const ROW: f32 = 24.;
/// So many rows are in sight at most.
const SEEN: usize = 14;
const FILE_WIDTH: f32 = 170.;
const LINE_WIDTH: f32 = 44.;
/// How much of the ground of what was found is seen.
const MATCH_SHARE: f32 = 0.35;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// How many usages are shown, with the scope: `3 usages`.
fn counted(count: usize) -> String {
    match count {
        1 => t!("find_window.usages_one").into_owned(),
        count => t!("find_window.usages_other", count = count).into_owned(),
    }
}

/// What the list says of itself.
pub(super) fn status(list: &ShowUsages) -> String {
    match (&list.found, list.shown.is_empty()) {
        (None, _) => t!("show_usages.searching").into_owned(),
        (Some(_), true) => t!("show_usages.nothing").into_owned(),
        (Some(_), false) => counted(list.shown.len()),
    }
}

pub(super) fn view(s: &State, list: &ShowUsages, cx: &mut Cx<State>) -> El {
    let look = &s.look;
    let title = t!("editor.commands.show_usages").into_owned();
    let mut card = surface::card(look.popup(), look)
        .key(LIST)
        .role("dialog")
        .label(title)
        .key_context(CONTEXT)
        .radius(CONTROL_RADIUS)
        .clip_rounded(CONTROL_RADIUS)
        .transition(Transition::none())
        .w(WIDTH)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .modal_tx(true, super::close)
        .on_key(super::key)
        .child(top(s, list));
    if !list.typed.is_empty() {
        let typed = text(list.typed.clone()).font(TEXT).color(look.popup_text());
        let typed = row()
            .key("show-usages-typed")
            .role("status")
            .label(list.typed.clone())
            .h(ROW)
            .px(ROW_PADDING + LIST_PADDING)
            .gap(6.)
            .center_y()
            .child(icons::search().element(look.dark, 14., Some(look.muted())))
            .child(typed);
        card = card.child(typed);
    }
    card = match list.shown.is_empty() {
        false => card.child(rows(list, look)),
        true => card.child(nothing(s, list)),
    };
    // The name may be out of sight: then the list is in the middle, over the text.
    let name = place_of(s, cx, list.range.clone());
    let placed = match name {
        Some(name) => card
            .anchored_rect(name, Side::Bottom, Align::Start, GAP)
            .anchored_margin(8.),
        None => surface::over("show-usages-layer", look, card),
    };
    let Some(at) = list.choosing else {
        return placed;
    };
    let scopes = Scope::ALL.map(Scope::title);
    let take = |s: &mut State, at: usize| super::look_in(s, Scope::ALL[at]);
    el().child(placed)
        .child(history::list(look, &scopes, at, SCOPE.into(), take))
}

fn top(s: &State, list: &ShowUsages) -> El {
    let look = &s.look;
    let status = status(list);
    let name = text(list.name.clone())
        .role("heading")
        .label(list.name.clone())
        .font(TextStyle::new(UI_TEXT_SIZE, 600.))
        .color(look.popup_text())
        .truncate()
        .shrink();
    let says = text(status.clone())
        .key(STATUS)
        .role("status")
        .label(status)
        .font(TEXT)
        .color(look.muted());
    let scope = list.scope.title();
    let chooser = row()
        .key(SCOPE)
        .role("button")
        .label(scope.clone())
        .help(t!("show_usages.scope").into_owned())
        .h(24.)
        .px(8.)
        .gap(4.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .keyboard_focus_only()
        .on_press(|s: &mut State, _: &mut Tx| super::choose_the_scope(s))
        .child(text(scope).font(TEXT).color(look.popup_text()))
        .child(icons::chevron(true).element(look.dark, 12., Some(look.muted())));
    let to_window = picture_button(
        TO_FIND_WINDOW,
        t!("show_usages.open_in_find_window").into_owned(),
        keys_of(s, language::FIND_USAGES).as_ref(),
        icons::search(),
        look,
        TxHandler::new(super::to_find_window),
    );
    let settings = picture_button(
        SETTINGS,
        t!("find_usages.settings").into_owned(),
        keys_of(s, find_window::USAGES_SETTINGS).as_ref(),
        icons::picture(&Icon::Action(ActionIcon::Settings)),
        look,
        TxHandler::new(super::open_settings),
    );
    row()
        .w_full()
        .h(TOP)
        .pl(ROW_PADDING + LIST_PADDING)
        .pr(6.)
        .gap(8.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.line_on(look.popup()))
        .child(name)
        .child(says)
        .child(el().grow(1.))
        .child(chooser)
        .child(settings)
        .child(to_window)
}

/// Instead of the rows: that there are none here, and the keys that look further.
fn nothing(s: &State, list: &ShowUsages) -> El {
    let look = &s.look;
    let is_all = list.scope == Scope::Everything || !list.typed.is_empty();
    let keys = keys_of(s, language::SHOW_USAGES).filter(|_| list.found.is_some() && !is_all);
    let says = keys.map_or_else(
        || status(list),
        |keys| {
            let keys = crate::palettes::keys::label(&keys);
            let scope = list.scope.wider().title();
            t!("show_usages.wider", keys = keys, scope = scope).into_owned()
        },
    );
    row()
        .h(2. * ROW)
        .center()
        .child(text(says).font(TEXT).color(look.muted()))
}

fn rows(list: &ShowUsages, look: &Look) -> El {
    let count = list.shown.len();
    let content = col()
        .key("show-usages-rows-content")
        .padding(LIST_PADDING)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW,
            |_: &State, index| row_key(index).into(),
            |s: &State, index| {
                let list = s.find_window.show_usages.as_ref();
                let found = list.and_then(|list| {
                    let row = list.rows.get(*list.shown.get(index)?)?;
                    Some(usage(s, index, row, list.selected == index))
                });
                found.unwrap_or_else(|| el().h(ROW))
            },
        )
        .virtual_rows_version(list.drawn);
    let seen = count.min(SEEN) as f32 * ROW + 2. * LIST_PADDING;
    let viewport = col()
        .key(ROWS)
        .role("listbox")
        .label(t!("find_window.usages_title", name = list.name).into_owned())
        .w_full()
        .h(seen)
        .preserve_focus_on_press(true)
        .scroll(ScrollSpec::default())
        .child(content);
    scroll_bars::down(viewport, look)
}

fn usage(s: &State, index: usize, usage: &Row, is_on: bool) -> El {
    let look = &s.look;
    let ground = look.color(ColorRole::Warning).alpha(MATCH_SHARE);
    let mut spans = code::spans_of(&language_of(&usage.path), &usage.code, look);
    let mark = usage.mark.clone();
    if !mark.is_empty() && mark.end <= usage.code.len() {
        spans.push(Span::new(mark.start, mark.end).bg(ground, 0.));
    }
    let number = (usage.line + 1).to_string();
    let label = format!("{}:{number} {}", usage.path, usage.code);
    let icon = icons::file_picture(usage.name()).element(look.dark, ICON_SIZE, None);
    row()
        .key(row_key(index))
        .role("option")
        .label(label)
        .says_selected(is_on)
        .w_full()
        .h(ROW)
        .px(ROW_PADDING)
        .gap(8.)
        .center_y()
        .radius(ROW_RADIUS)
        .fill(surface::row_ground(is_on, look))
        .on_press(move |s: &mut State, tx: &mut Tx| super::open_row(s, index, tx))
        .child(icon.a11y_hidden())
        .child(
            text(usage.name().to_owned())
                .font(TEXT)
                .color(look.popup_text())
                .truncate()
                .w(FILE_WIDTH)
                .help(usage.path.clone()),
        )
        .child(
            row()
                .w(LINE_WIDTH)
                .child(el().grow(1.))
                .child(text(number).font(TEXT).color(look.muted())),
        )
        .child(
            rich(usage.code.clone(), spans)
                .key(format!("{}-code", row_key(index)))
                .font(s.code_font.style())
                .color(look.popup_text())
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
}
