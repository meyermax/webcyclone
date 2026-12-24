//! The popups at the caret (NAV-2, docs/decisions/0025, 0162): the completion list with the documentation of the chosen
//! item under the line of the caret, the signature over it, the hover over the name. They lie over the whole window
//! (`crate::window::view`), since the card of the editors clips what is in it, and hang on the caret as it was drawn
//! last (`Cx::caret`).
//!
//! The ground is opaque, as the one of every popup (RS-12, docs/decisions/0173): code seen through a list would be read
//! together with its rows. The popups come and go at once: a list that fades in is late by its fade.

use std::ops::Range as Offsets;

use rune::{
    Align, Cx, El, KeyEvent, ScrollSpec, Side, Span, TextStyle, Transition, Tx, el, rich, row,
    text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::{
    icons::Icon,
    languages::{LanguageProvider, SymbolKind},
    themes::ColorRole,
};
use webcyclone_view_api::{Look, PRIVATE, Says as _, UI_TEXT_SIZE};

use super::{super::view as editor_view, completion, prose};
use crate::{
    icons,
    surface::{self, CONTROL_RADIUS},
    window::State,
};

/// The keys of the popups, for the tests and the scenarios.
pub const LIST: &str = "completion-list";
pub const DOCUMENTATION: &str = "completion-documentation";
/// The line under the rows of the list, its button and the menu of it (E20).
pub const HINT: &str = "completion-hint";
pub const OPTIONS: &str = "completion-options";
pub const OPTIONS_MENU: &str = "completion-options-menu";
pub const SIGNATURE: &str = "signature-help";
pub const HOVER: &str = "language-hover";
pub const PICK: &str = "language-pick";
pub const RENAME: &str = "rename";
pub const RENAME_FIELD: &str = "rename-field";
pub const NOTE: &str = "language-note";

pub fn item_key(row: usize) -> String {
    format!("completion-item-{row}")
}

/// The key of the icon of a row: the kind of its item is in it.
pub fn kind_key(row: usize, kind: SymbolKind) -> String {
    format!("completion-item-{row}-{kind:?}")
}

/// The key of a row of the menu of the options: by its setting, `settings` for the last one.
pub fn option_key(name: &str) -> String {
    format!("completion-option-{name}")
}

pub fn pick_key(row: usize) -> String {
    format!("language-pick-row-{row}")
}

/// Between the line of the caret and a popup.
pub const GAP: f32 = 4.;
/// The height of a row of the list.
const ROW: f32 = 22.;
/// The documentation is as high as the list of twelve rows; more scrolls.
const DOCUMENTATION_HEIGHT: f32 = 280.;

/// What lies over the window at the caret of the document in front.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let Some(tab) = s.editor.front() else {
        return Vec::new();
    };
    let language = &s.editor.language;
    let look = &s.look;
    let field = editor_view::text_key(tab.id);
    // The caret is known while its field has the focus: without it the popups at the caret are not shown. A view that
    // reads it is built again when the caret moves, so it is read only for a popup: a key of the text is one build.
    let has_popup = language.list.is_some()
        || language.signature.is_some()
        || language.tools.pick().is_some()
        || language.tools.note().is_some();
    let caret = has_popup.then(|| cx.caret(&field)).flatten();
    let mut popups = Vec::new();
    if let (Some(caret), Some(list)) = (caret, list_view(s)) {
        popups.push(list.anchored_rect(caret, Side::Bottom, Align::Start, GAP));
    }
    // The menu hangs on its button, which the frame before drew.
    if caret.is_some()
        && let Some(menu) = options_view(s)
        && let Some(button) = cx.window_layout(OPTIONS)
    {
        popups.push(menu.anchored_rect(button, Side::Bottom, Align::End, GAP));
    }
    if let (Some(caret), Some(signature)) = (caret, signature_view(s)) {
        popups.push(signature.anchored_rect(caret, Side::Top, Align::Start, GAP));
    }
    if let Some(hover) = &language.hover
        && let Some(name) = place_of(s, cx, hover.range.clone())
    {
        let card = card(HOVER, look)
            .role("tooltip")
            .max_w(560.)
            .max_h(DOCUMENTATION_HEIGHT)
            .px(10.)
            .py(8.)
            .scroll(ScrollSpec::default())
            .on_hover_change(|s: &mut State, over, tx: &mut Tx| {
                super::over_the_hover(&mut s.editor, over, tx);
            })
            .gap(6.)
            .children(hover.problems.iter().map(|problem| said(problem, look)))
            .child(prose::view(&hover.markdown, look));
        popups.push(card.anchored_rect(name, Side::Top, Align::Start, GAP));
    }
    if let (Some(caret), Some(pick)) = (caret, language.tools.pick()) {
        // The titles of a third-party plugin that reads the secrets or the clipboard (SEC-1, docs/decisions/0165).
        let private = |provider: &str| {
            let Some(project) = &s.project else {
                return false;
            };
            // The words of a provider that is gone may still be on the screen.
            let provider = project.registry.find::<LanguageProvider>(provider);
            provider.is_none_or(|it| project.registry.may_show_private(it.plugin.as_str()))
        };
        let list = pick_view(pick, look);
        let list = match pick.providers().any(private) {
            true => list.test_id(PRIVATE),
            false => list,
        };
        popups.push(list.anchored_rect(caret, Side::Bottom, Align::Start, GAP));
    }
    let renaming = language.tools.renaming();
    let name = renaming.and_then(|renaming| place_of(s, cx, renaming.range.clone()));
    if let (Some(renaming), Some(name)) = (renaming, name) {
        let field = rename_view(&renaming.field, look);
        popups.push(field.anchored_rect(name, Side::Bottom, Align::Start, GAP));
    }
    // What a tool says is over the caret, or over the name whose field has the focus.
    if let (Some(note), Some(place)) = (language.tools.note(), caret.or(name)) {
        let note = card(NOTE, look)
            .role("status")
            .label(note.to_owned())
            .max_w(560.)
            .px(8.)
            .py(5.)
            .child(said(note, look));
        popups.push(note.anchored_rect(place, Side::Top, Align::Start, GAP));
    }
    popups
}

/// A sentence in a popup.
fn said(what: &str, look: &Look) -> El {
    text(what)
        .font(TextStyle::new(UI_TEXT_SIZE, 420.))
        .color(look.popup_text())
        .wrap()
}

/// The list of places or of actions, with its title.
fn pick_view(pick: &super::tools::Pick, look: &Look) -> El {
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let mut list = card(PICK, look)
        .role("listbox")
        .label(pick.title.clone())
        .min_w(200.)
        .max_w(640.)
        .max_h(ROW * 16.)
        .px(4.)
        .py(4.)
        .scroll(ScrollSpec::default())
        .child(
            text(pick.title.as_str())
                .role("heading")
                .px(8.)
                .pb(4.)
                .font(style)
                .color(look.muted()),
        );
    for (at, (label, detail)) in pick.rows.iter().enumerate() {
        let on = at == pick.selected;
        let mut line = line_of(pick_key(at), label, on, look)
            .on_press(move |s: &mut State, _tx: &mut Tx| {
                super::tools::press_row(&mut s.editor, at);
            })
            .child(text(label.as_str()).font(style).color(look.popup_text()));
        if let Some(detail) = detail {
            line = line.child(
                text(detail.as_str())
                    .font(style)
                    .color(look.muted())
                    .truncate()
                    .shrink(),
            );
        }
        list = list.child(line);
    }
    list
}

/// A row of a list at the caret.
fn line_of(key: String, label: &str, on: bool, look: &Look) -> El {
    row()
        .key(key)
        .role("option")
        .label(label)
        .says_selected(on)
        .h(ROW)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(surface::row_ground(on, look))
}

/// The field for the new name, under the name.
fn rename_view(field: &rune::TextEdit, look: &Look) -> El {
    let title = t!("editor.tools.rename_title").into_owned();
    let input = text_input(field, TextStyle::new(UI_TEXT_SIZE, 420.))
        .key(RENAME_FIELD)
        .label(title.clone())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| {
            let renaming = s.editor.language.tools.renaming_mut();
            renaming.map(|renaming| &mut renaming.field)
        })
        .on_input_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            super::tools::rename_key(&mut s.editor, event)
        });
    card(RENAME, look)
        .role("group")
        .label(title.clone())
        .w(280.)
        .px(6.)
        .py(6.)
        .gap(4.)
        .child(
            text(title)
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.muted())
                .a11y_hidden(),
        )
        .child(
            row()
                .h(26.)
                .px(8.)
                .center_y()
                .radius(CONTROL_RADIUS)
                .fill(look.field())
                .border(1., look.color(ColorRole::InputBorder))
                .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
                .child(input),
        )
}

/// Where a part of a line of the document in front is drawn in the window: `[x, y, w, h]`.
fn place_of(s: &State, cx: &Cx<State>, range: Offsets<usize>) -> Option<[f32; 4]> {
    let tab = s.editor.front()?;
    let [x, y, _, _] = cx.window_layout(&editor_view::text_key(tab.id))?;
    let style = s.code_font.style();
    let content = &*tab.snapshot;
    let start = content.floor_char_boundary(range.start.min(content.len()));
    let line = content[..start].rfind('\n').map_or(0, |at| at + 1);
    let number = super::text::count_line_feeds(&content.as_bytes()[..line]);
    let end = content[start..]
        .find('\n')
        .map_or(content.len(), |at| start + at)
        .min(range.end.max(start));
    let end = content.floor_char_boundary(end);
    let advance = |part: &str| {
        // A tab goes to the next stop, as the field draws it.
        let size = tab.indentation.size.max(1) as usize;
        let mut cells = String::new();
        for character in part.chars() {
            match character {
                '\t' => {
                    let count = cells.chars().count();
                    cells.extend(std::iter::repeat_n(' ', size - count % size));
                }
                other => cells.push(other),
            }
        }
        rune::text::advance(&cells, style)
    };
    let left = advance(&content[line..start]);
    let right = advance(&content[line..end]);
    Some([
        x + editor_view::PAD_X + left,
        y + editor_view::PAD_Y + number as f32 * style.line_px(),
        right - left,
        style.line_px(),
    ])
}

/// The ground of a popup.
pub(super) fn card(key: &'static str, look: &Look) -> El {
    surface::card(look.popup(), look)
        .key(key)
        .radius(CONTROL_RADIUS)
        .clip_rounded(CONTROL_RADIUS)
        .transition(Transition::none())
        // A press on a popup leaves the caret in the text.
        .preserve_focus_on_press(true)
}

/// The rows in sight and, beside them, what the provider said about the chosen item.
fn list_view(s: &State) -> Option<El> {
    let look = &s.look;
    let language = &s.editor.language;
    let list = language.list.as_ref()?;
    let rows = list.rows();
    let mut items = card(LIST, look)
        .role("listbox")
        .label(t!("editor.assist.completion").into_owned())
        .min_w(260.)
        .max_w(480.)
        .px(4.)
        .py(4.);
    for (at, index) in rows.clone().zip(&list.visible[rows]) {
        items = items.child(item_view(
            at,
            &list.items[*index].item,
            &list.query,
            at == list.selected,
            look,
        ));
    }
    items = items.child(hint_view(list.options, look));
    let details = language.chosen_details();
    let details = details.filter(|_| super::is_on(&s.editor, super::SHOW_DOCUMENTATION));
    let detail = details.and_then(|details| details.detail.clone());
    let documentation = details.and_then(|details| details.documentation.clone());
    let mut both = row().key("completion").items_start().gap(4.).child(items);
    if detail.is_some() || documentation.is_some() {
        let mut beside = card(DOCUMENTATION, look)
            .w(360.)
            .max_h(DOCUMENTATION_HEIGHT)
            .px(8.)
            .py(8.)
            .gap(6.)
            .scroll(ScrollSpec::default());
        if let Some(detail) = detail {
            beside = beside.child(
                text(detail)
                    .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                    .color(look.muted())
                    .wrap(),
            );
        }
        if let Some(documentation) = documentation {
            beside = beside.child(prose::view(&documentation, look));
        }
        both = both.child(beside);
    }
    Some(both)
}

/// The line under the rows: what the keys do with the chosen item, and the button of the options (E20).
fn hint_view(is_open: bool, look: &Look) -> El {
    let hint = t!("editor.completion.hint", insert = "↩", replace = "⇥").into_owned();
    let title = t!("editor.completion.options").into_owned();
    let dot = || el().size(3., 3.).radius(1.5).fill(look.muted());
    let button = row()
        .key(OPTIONS)
        .role("button")
        .label(title)
        .expanded(is_open)
        .size(20., 18.)
        .gap(2.)
        .center()
        .radius(CONTROL_RADIUS / 2.)
        .fill(surface::row_ground(is_open, look))
        .hover_fill(look.selected_row())
        .on_press(|s: &mut State, _tx: &mut Tx| super::toggle_options(&mut s.editor))
        .children([dot(), dot(), dot()]);
    row()
        .key(HINT)
        .h(ROW)
        .mt(4.)
        .pl(8.)
        .gap(8.)
        .center_y()
        .border_sides([1., 0., 0., 0.], look.border())
        .child(
            text(hint)
                .font(TextStyle::new(11., 420.))
                .color(look.muted())
                .truncate()
                .grow(1.),
        )
        .child(button)
}

/// The menu of the options while it is open: what the list shows and in what order, and the settings.
fn options_view(s: &State) -> Option<El> {
    let look = &s.look;
    s.editor
        .language
        .list
        .as_ref()
        .filter(|list| list.options)?;
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let line = |key: &str, title: &str, mark: Option<bool>| {
        let mark = mark.filter(|on| *on).map(|_| {
            icons::glyph(webcyclone_view_api::Glyph::Check)
                .element(look.dark, 14., Some(look.popup_text()))
                .a11y_hidden()
        });
        row()
            .key(option_key(key))
            .label(title.to_owned())
            .h(ROW)
            .px(8.)
            .gap(6.)
            .center_y()
            .radius(CONTROL_RADIUS)
            .hover_fill(look.selected_row())
            .child(row().w(14.).children(mark))
            .child(text(title).font(style).color(look.popup_text()))
    };
    let choices = [
        (super::SORT_BY_NAME, t!("editor.completion.sort_by_name")),
        (
            super::SHOW_DOCUMENTATION,
            t!("editor.completion.show_documentation"),
        ),
    ];
    let choices = choices.map(|(setting, title)| {
        let is_on = super::is_on(&s.editor, setting);
        line(setting, &title, Some(is_on))
            .role("menuitemcheckbox")
            .says_checked(is_on)
            .on_press(move |s: &mut State, _tx: &mut Tx| {
                super::toggle_option(s, setting);
            })
    });
    let settings = line("settings", &t!("editor.completion.settings_window"), None)
        .role("menuitem")
        .on_press(|s: &mut State, _tx: &mut Tx| {
            s.editor.language.close();
            crate::shell::run_command(s, crate::plugin::OPEN_SETTINGS);
        });
    let menu = card(OPTIONS_MENU, look)
        .role("menu")
        .label(t!("editor.completion.options").into_owned())
        .px(4.)
        .py(4.)
        .children(choices)
        .child(settings);
    Some(menu)
}

fn item_view(
    at: usize,
    item: &webcyclone_core::api::languages::CompletionItem,
    query: &str,
    on: bool,
    look: &Look,
) -> El {
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let spans = completion::matched(&item.label, query)
        .into_iter()
        .map(|range| Span::new(range.start, range.end).color(surface::match_color(look)))
        .collect();
    // What it is: a method, a field, a class (E20). A screen reader hears the name first.
    let icon = icons::picture(&Icon::Symbol(item.kind))
        .element(look.dark, 16., None)
        .key(kind_key(at, item.kind))
        .a11y_hidden();
    let mut label = rich(item.label.clone(), spans)
        .font(style)
        .color(look.popup_text())
        .truncate()
        .grow(1.);
    if item.deprecated {
        label = label.strike(0, item.label.len(), None);
    }
    let mut line = line_of(item_key(at), &item.label, on, look)
        .on_press(move |s: &mut State, _tx: &mut Tx| {
            super::press_item(&mut s.editor, at);
        })
        .child(icon)
        .child(label);
    for beside in [&item.detail, &item.origin].into_iter().flatten() {
        line = line.child(
            text(beside.as_str())
                .font(style)
                .color(look.muted())
                .truncate(),
        );
    }
    line
}

/// The signature of the call around the caret: which of several, its parameters with the active one marked.
fn signature_view(s: &State) -> Option<El> {
    let look = &s.look;
    let language = &s.editor.language;
    let (label, active) = language.signature()?;
    let help = language.signature.as_ref()?;
    let (count, chosen) = (help.signatures.len(), help.active_signature as usize);
    let documentation = help.signatures.get(chosen)?.documentation.clone();
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let spans = active
        .into_iter()
        .map(|range| {
            Span::new(range.start, range.end)
                .weight(700.)
                .color(look.accent())
        })
        .collect();
    let mut line = row().gap(8.).items_start();
    if count > 1 {
        line = line.child(
            text(t!("editor.assist.overload", number = chosen + 1, count = count).into_owned())
                .font(style)
                .color(look.muted()),
        );
    }
    let line = line.child(
        rich(label.clone(), spans)
            .font(style)
            .color(look.popup_text())
            .wrap()
            .shrink(),
    );
    let mut card = card(SIGNATURE, look)
        .role("status")
        .label(label)
        .max_w(640.)
        .px(8.)
        .py(5.)
        .gap(4.)
        .child(line);
    if let Some(documentation) = documentation {
        card = card.child(prose::view(&documentation, look));
    }
    Some(card)
}
