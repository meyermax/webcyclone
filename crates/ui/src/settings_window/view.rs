//! How the settings window looks (RS-3, RS-12, docs/decisions/0173): an opaque dialog of 960 by 600 as in `main`: the
//! title with the search and the cross above, the tree of pages at the left, the page at the right, with a line between
//! any two of them and under every setting. Over a page is the way to it, as in the reference (U45,
//! docs/decisions/0192); a page that has only pages inside lists them. The switches and the lists of choices are the ones of rune-kit in the colors
//! of the theme.

use std::ops::Range;

use rune::{
    Cursor, El, GrowthSpec, KeyEvent, ScrollPos, ScrollSpec, Span, TextEdit, TextStyle, Transition,
    Tx, TxHandler, col, el, rich, row, text, text_input,
};
use rune_kit::{ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState, Switch};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, SettingsLayer,
    api::{
        commands::Command,
        errors::ApiError,
        themes::ColorRole,
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::{Glyph, Look, Says as _};

use super::{
    KEYMAP_CONFLICTS_ID, KEYMAP_SEARCH_ID, KEYMAP_SECTIONS_ID, KeymapLine, Open, PROBLEMS_ONLY_ID,
    Page, PageRow, SCOPES, SETTINGS_BACK_ID, SETTINGS_CLOSE_ID, SETTINGS_FORWARD_ID,
    SETTINGS_PAGES_ID, SETTINGS_SCOPE_ID, SETTINGS_SEARCH_ID, SETTINGS_WINDOW_ID, SettingRow,
    browse, browse_key, chevron_key, choose_scope, close, commit, content_key, error_key, exchange,
    field_focused, field_key, fields, go, keymap_page::KeymapRow, keymap_row_key,
    keymap_section_key, link_key, page_key, pages_key, problem_key, reset_key, setting_key,
    show_page, tested, toggle,
};
use crate::{
    color_schemes,
    editor::kinds::types_page,
    icons,
    palettes::{self, keys::label},
    plugin::{OPEN_KEYMAP_FILE, OPEN_SETTINGS_FILE},
    projects::{trust, welcome},
    scroll_bars,
    surface::{self, CONTROL_RADIUS, Face},
    window::State,
};

const SIZE: (f32, f32) = (960., 600.);
const SIDEBAR_WIDTH: f32 = 240.;
/// A level of the tree, and the place of the mark that shows the inner pages.
const INDENT: f32 = 14.;
const CHEVRON: f32 = 16.;
/// The way to the page over it.
const PATH_HEIGHT: f32 = 36.;
/// How much of the color of a warning is behind a found word, as in Find in Files.
const MATCH_SHARE: f32 = 0.35;
/// The controls of the settings.
const CONTROL_WIDTH: f32 = 240.;
const RESET_WIDTH: f32 = 64.;
const SCOPE_WIDTH: f32 = 150.;
/// A line of a field with an item on each line, and how many of them are shown without scrolling.
const ITEM_LINE: f32 = 18.;
const ITEM_LINES: usize = 6;
/// The columns of the keymap after the action.
const SHORTCUT_WIDTH: f32 = 140.;
const CONTEXT_WIDTH: f32 = 160.;
const SOURCE_WIDTH: f32 = 130.;
/// A row of the keymap, and the line that says what is wrong with it.
const KEYMAP_ROW: f32 = 30.;
const ISSUE_LINE: f32 = 19.;

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);
/// The text of a field.
const FIELD: TextStyle = TextStyle::new(14., 400.);
const HEADING: TextStyle = TextStyle::new(13., 600.);

/// The key of the control of a setting that takes the focus.
pub(super) fn control_key(row: &SettingRow) -> String {
    let key = field_key(&row.key);
    match row.choices.is_empty() {
        true => key,
        false => format!("{key}-trigger"),
    }
}

/// The window over the window of the project, which it dims.
pub(super) fn layer(s: &State, open: &Open) -> El {
    let look = &s.look;
    // The lists of choices that are open lie over the dialog.
    let mut lists = Vec::new();
    let page = match open.shows_keymap() {
        true => keymap_page(s, open, &mut lists),
        false => settings_page(s, open, &mut lists),
    };
    let page = col()
        .grow(1.)
        .min_w(0.)
        .items_stretch()
        .child(path(s, open, &mut lists))
        .child(page);
    let title = t!("settings_window.title").into_owned();
    let head = row()
        .h(40.)
        .px(12.)
        .gap(16.)
        .center_y()
        .child(
            text(title.as_str())
                .w(SIDEBAR_WIDTH - 12.)
                .font(HEADING)
                .color(look.text())
                .a11y_hidden(),
        )
        .child(search_field(
            SETTINGS_SEARCH_ID,
            &open.search,
            t!("settings_window.search_placeholder").into_owned(),
            true,
            look,
            |open| &mut open.search,
        ));
    let line = || el().fill(look.border()).a11y_hidden();
    // A press outside and the cross leave the field as a press elsewhere in the window does.
    let leave = |s: &mut State, tx: &mut Tx| {
        let editing = s.settings_window.open.as_ref();
        if let Some(key) = editing.and_then(|open| open.editing.clone()) {
            commit(s, &key);
        }
        close(s, tx);
    };
    let cross = t!("dialog.close").into_owned();
    let cross = surface::cross(SETTINGS_CLOSE_ID, cross, look, TxHandler::new(leave));
    let card = surface::card(look.editor_card(), look);
    let card = surface::springs_in(card, Transition::scale(0.97))
        .key(SETTINGS_WINDOW_ID)
        .role("dialog")
        .label(title)
        .size(SIZE.0, SIZE.1)
        .max_w_frac(0.96)
        .max_h_frac(0.96)
        .shrink()
        .modal_tx(true, leave)
        .child(head)
        .child(line().w_full().h(1.))
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .items_stretch()
                .child(sidebar(open, look))
                .child(line().w(1.))
                .child(page),
        )
        .child(cross);
    surface::over("settings-layer", look, card).children(lists)
}

/// A field that searches; it does not take the query back on Escape: Escape closes the window, as in the palettes.
fn search_field(
    key: &str,
    edit: &TextEdit,
    placeholder: String,
    is_first: bool,
    look: &Look,
    query: fn(&mut Open) -> &mut TextEdit,
) -> El {
    let mut input = text_input(edit, FIELD)
        .key(key.to_owned())
        .label(placeholder.as_str())
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(move |s: &mut State| s.settings_window.open.as_deref_mut().map(query))
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            let is_escape = matches!(event.key, rune::Key::Escape);
            if is_escape {
                close(s, tx);
            }
            is_escape
        });
    if is_first {
        input = input.autofocus();
    }
    // In a narrow window the buttons beside it stay whole.
    small_field(look, false)
        .w(320.)
        .min_w(120.)
        .shrink()
        .child(input)
}

/// The box of a field of a row or of a toolbar.
fn small_field(look: &Look, is_wrong: bool) -> El {
    surface::field_box(is_wrong, look).h(24.).px(8.)
}

/// The tree of the pages.
fn sidebar(open: &Open, look: &Look) -> El {
    let is_searching = !open.query().is_empty();
    let entries = open.tree();
    let viewport = col()
        .key("settings-tree")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .padding(8.)
        .gap(1.)
        .scroll(ScrollSpec::default())
        .children(entries.iter().map(|row| {
            let count = is_searching.then(|| open.count(&row.page));
            entry(open, row, count, look)
        }));
    col()
        .key(SETTINGS_PAGES_ID)
        .role("tree")
        .label(t!("settings_window.title").into_owned())
        .w(SIDEBAR_WIDTH)
        .min_h(0.)
        .focusable(true)
        .focus_ring(1., -1., look.color(ColorRole::FocusBorder))
        .focus_ring_radius(CONTROL_RADIUS)
        // UI-6, U45: the arrows go through the tree, Enter goes into the page that is shown.
        .on_key(pages_key)
        .child(scroll_bars::down(viewport, look))
}

/// A page in the tree; `count` is how much a search found on it.
fn entry(open: &Open, found: &PageRow, count: Option<usize>, look: &Look) -> El {
    let PageRow { page, name, depth } = found;
    let id = page.id();
    let is_on = *page == open.pages.page;
    let color = match count {
        Some(0) => look.muted(),
        _ if is_on => look.popup_text(),
        _ => look.text(),
    };
    // While a search has a query, the pages with something found are shown whatever is expanded.
    let is_open = count.is_some() || open.pages.expanded.contains(page);
    let has_inside = open.inside(page).next().is_some();
    let chevron = has_inside.then(|| {
        let page = page.clone();
        icons::chevron(is_open)
            .element(look.dark, CHEVRON, None)
            .key(chevron_key(&id))
            .on_press(move |s: &mut State, _tx: &mut Tx| {
                if let Some(open) = &mut s.settings_window.open {
                    toggle(open, &page);
                }
            })
    });
    // UI-1: a conflict of the keymap is seen without going to its page.
    let conflicts = (*page == Page::KEYMAP && open.model.conflicts > 0).then(|| {
        let line = match open.model.conflicts {
            1 => t!("settings_window.keymap.conflicts_one").into_owned(),
            count => t!("settings_window.keymap.conflicts_other", count = count).into_owned(),
        };
        text(line)
            .key(KEYMAP_CONFLICTS_ID)
            .font(SMALL)
            .color(look.color(ColorRole::Warning))
    });
    let mut entry = row()
        .key(page_key(&id))
        .role("treeitem")
        .label(name.as_str())
        .says_selected(is_on)
        .focusable(false)
        .h(24.)
        .pl(4. + INDENT * *depth as f32)
        .pr(8.)
        .gap(4.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(surface::row_ground(is_on, look))
        .on_press({
            let page = page.clone();
            move |s: &mut State, _tx: &mut Tx| show_page(s, page.clone())
        })
        .child(row().w(CHEVRON).center_y().children(chevron))
        .child(
            marked(name, open.query(), look)
                .shrink()
                .truncate()
                .font(BODY)
                .color(color)
                .a11y_hidden(),
        )
        .child(el().grow(1.))
        .children(conflicts);
    if let Some(count) = count.filter(|count| *count > 0) {
        let words = text(count.to_string());
        let words = words.font(SMALL).color(look.muted()).a11y_hidden();
        // How many match, which the name does not say.
        entry = entry.child(words).description(format!("{name} ({count})"));
    }
    entry
}

/// The way to the page: the pages it is inside of lead to them, and the buttons go through the pages that were shown.
fn path(s: &State, open: &Open, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let name_of = |page: &Page| {
        let mut pages = open.model.pages.iter();
        let found = pages.find(|row| row.page == *page);
        found.map(|row| row.name.clone()).unwrap_or_default()
    };
    let mut line = row()
        .key("settings-path")
        .h(PATH_HEIGHT)
        .pl(12.)
        .pr(8.)
        .gap(6.)
        .center_y();
    let page = &open.pages.page;
    for parent in page.parents() {
        let link = link(&format!("path-{}", parent.id()), &parent, name_of(&parent));
        line = line
            .child(link.font(HEADING).color(look.muted()))
            .child(text("›").font(BODY).color(look.muted()).a11y_hidden());
    }
    let title = text(name_of(page))
        .key("settings-page-title")
        .role("heading")
        .truncate()
        .shrink()
        .font(HEADING)
        .color(look.text());
    let button = |key: &str, label: String, forward: bool, is_on: bool| {
        let glyph = if forward { Glyph::Forward } else { Glyph::Back };
        let color = if is_on { look.text() } else { look.muted() };
        let button = row()
            .key(key.to_owned())
            .role("button")
            .label(label.clone())
            .help(label)
            .disabled(!is_on)
            .size(24., 24.)
            .center()
            .radius(CONTROL_RADIUS)
            .child(
                icons::glyph(glyph)
                    .element(look.dark, 16., Some(color))
                    .a11y_hidden(),
            );
        match is_on {
            true => button
                .hover(look.button_hover())
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut State, _tx: &mut Tx| go(s, forward)),
            false => button,
        }
    };
    let (back, forward) = (
        t!("settings_window.back").into_owned(),
        t!("settings_window.forward").into_owned(),
    );
    let (past, next) = (&open.pages.past, &open.pages.next);
    line.child(title)
        .child(el().grow(1.))
        .children((!open.shows_keymap()).then(|| scope(s, open, lists)))
        .child(button(SETTINGS_BACK_ID, back, false, !past.is_empty()))
        .child(button(SETTINGS_FORWARD_ID, forward, true, !next.is_empty()))
}

/// Whose settings the window changes: the ones of the person count in every project, the ones of the project are in its
/// file and come with its repository (UI-125).
fn scope(s: &State, open: &Open, lists: &mut Vec<El>) -> El {
    let names = [
        t!("settings_window.for_all_projects"),
        t!("settings_window.for_this_project"),
    ];
    let names = names.iter().enumerate();
    let options = names.map(|(at, name)| SelectOption::new(at.to_string(), name.as_ref()));
    let current = SCOPES.iter().position(|scope| *scope == open.scope);
    let current = current.map(|at| at.to_string());
    let closed = SelectState::default();
    let pickers = &s.settings_window.pickers;
    let state = pickers.get(SETTINGS_SCOPE_ID).unwrap_or(&closed);
    Select::options(SETTINGS_SCOPE_ID.to_owned(), options)
        .current(current.as_deref())
        .label(t!("settings_window.scope").into_owned())
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Regular)
        .width(SCOPE_WIDTH)
        .press_on_return(true)
        .open_state(state, |s: &mut State| {
            let pickers = &mut s.settings_window.pickers;
            pickers.entry(SETTINGS_SCOPE_ID.to_owned()).or_default()
        })
        .on_choose(|s: &mut State, choice, _tx: &mut Tx| choose_scope(s, choice))
        .build(&surface::kit(&s.look), lists)
}

/// A name of a page that leads to it.
fn link(id: &str, page: &Page, name: String) -> El {
    let page = page.clone();
    text(name)
        .key(link_key(id))
        .role("link")
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State, _tx: &mut Tx| show_page(s, page.clone()))
}

/// A text with the words of the query marked in it (UI-118).
fn marked(line: &str, query: &str, look: &Look) -> El {
    let ground = look.color(ColorRole::Warning).alpha(MATCH_SHARE);
    let found = found_in(line, query).into_iter();
    let spans = found.map(|at| Span::new(at.start, at.end).bg(ground, 0.));
    rich(line, spans.collect())
}

/// Where the words of a query are in a text, in any case, one after another.
fn found_in(line: &str, query: &str) -> Vec<Range<usize>> {
    // The places in the text and in its lower case are the same only while no character changes its length.
    let lower = line.to_lowercase();
    if lower.len() != line.len() {
        return Vec::new();
    }
    let query = query.to_lowercase();
    let mut found: Vec<Range<usize>> = Vec::new();
    for word in query.split_whitespace() {
        found.extend(
            lower
                .match_indices(word)
                .map(|(at, word)| at..at + word.len()),
        );
    }
    found.sort_by_key(|at| (at.start, at.end));
    let mut apart: Vec<Range<usize>> = Vec::new();
    for at in found {
        match apart.last_mut() {
            Some(last) if at.start <= last.end => last.end = last.end.max(at.end),
            _ => apart.push(at),
        }
    }
    apart.retain(|at| line.is_char_boundary(at.start) && line.is_char_boundary(at.end));
    apart
}

/// The part with the page: a scroll of its own for every page, so that a page begins at its top.
fn scrolled(open: &Open, content: El, look: &Look) -> El {
    let page = open.pages.page.clone();
    let key = content_key(&page.id());
    let viewport = col()
        .key(key.clone())
        .grow(1.)
        .min_w(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |s: &mut State, position: ScrollPos, tx: &mut Tx| {
            let Some(open) = &mut s.settings_window.open else {
                return;
            };
            match open.pages.scrolled_to(&page, position.offset[1]) {
                Some(before) => tx.scroll_to_instant(key.clone(), 0., before),
                // The view does not show it.
                None => tx.live_only(),
            }
        })
        .child(content.w_full().px(12.).pb(12.));
    scroll_bars::down(viewport, look)
}

/// The settings of a page under their headings; a page without its own has links to the ones inside of it.
fn settings_page(s: &State, open: &Open, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let kit = surface::kit(look);
    let mut content = col().gap(0.);
    if !open.model.problems.is_empty() {
        let title = t!("settings_window.open_settings_file").into_owned();
        let problems = problem_list(s, &open.model.problems, OPEN_SETTINGS_FILE, title);
        content = content.child(problems);
    }
    // The page stays as it was when the search finds nothing at all.
    if !open.query().is_empty() && open.tree().is_empty() {
        content = content.child(
            text(t!("settings_window.nothing").into_owned())
                .key("settings-nothing")
                .role("status")
                .font(BODY)
                .color(look.muted()),
        );
        return scrolled(open, content, look);
    }
    if open.pages.page == Page::TRUSTED {
        return scrolled(open, content.child(trust::page::view(s)), look);
    }
    if open.pages.page == Page::BACKUP {
        return scrolled(open, content.child(exchange::view(s)), look);
    }
    let rows = open.settings();
    if rows.is_empty() {
        let links = open.inside(&open.pages.page).map(|inside| {
            let id = inside.page.id();
            let link = link(&id, &inside.page, inside.name.clone());
            row()
                .h(26.)
                .center_y()
                .child(link.font(BODY).color(look.accent()))
        });
        return scrolled(open, content.children(links), look);
    }
    let mut group = None;
    for (at, found) in rows.into_iter().enumerate() {
        if group != found.group.as_ref() {
            group = found.group.as_ref();
            if let Some(title) = group {
                content = content.child(heading(format!("settings-group-{at}"), title, look));
            }
        }
        content = content.child(setting(s, open, found, &kit, lists));
    }
    if open.pages.page == Page::COLOR_SCHEME {
        content = content.child(color_schemes::page::view(s, &kit, lists));
    }
    if open.pages.page == Page::FILE_TYPES {
        content = content.child(types_page::view(s, &kit, lists));
    }
    if open.pages.page == Page::GIT && has_command(s, GPG_KEY) {
        let title = t!("settings_window.gpg_key").into_owned();
        content = content.child(row().py(8.).child(command_button(s, GPG_KEY, title)));
    }
    scrolled(open, content, look)
}

fn heading(key: String, title: &str, look: &Look) -> El {
    text(title)
        .key(key)
        .role("heading")
        .pt(8.)
        .font(HEADING)
        .color(look.text())
}

/// A setting: its name and what it does, its key and its standard value, the control, and Reset when a file has it.
fn setting(s: &State, open: &Open, found: &SettingRow, kit: &Kit, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let key = found.key.as_str();
    let small = |line: String| text(line).font(SMALL).color(look.muted());
    // What a file of a project cannot say is seen and stays as it is while the person changes the ones of the project.
    let is_out = open.scope == SettingsLayer::Project && !found.may_be_of_a_project();
    let mark = match found.origin {
        _ if is_out => Some(t!("settings_window.only_yours")),
        Some(SettingsLayer::User) => Some(t!("settings_window.modified")),
        Some(SettingsLayer::Project) => Some(t!("settings_window.set_by_project")),
        None => None,
    };
    let mark = mark.map(|mark| {
        text(mark.into_owned())
            .key(format!("setting-mark-{key}"))
            .px(4.)
            .radius(CONTROL_RADIUS / 2.)
            .fill(look.selected_row())
            .font(SMALL)
            .color(look.popup_text())
    });
    let default = t!("settings_window.default", value = found.default);
    let words = col()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .child(
            marked(&found.name, open.query(), look)
                .wrap()
                .font(BODY)
                .color(look.text())
                .a11y_hidden(),
        )
        .children(found.comment.as_ref().map(|comment| {
            let comment = marked(comment, open.query(), look).wrap().font(SMALL);
            comment.color(look.muted()).a11y_hidden()
        }))
        .child(
            // A value that is too long to stand beside the name goes under it: the name is whole.
            row()
                .w_full()
                .flex_wrap()
                .gap(8.)
                .center_y()
                .child(
                    marked(key, open.query(), look)
                        .font(SMALL)
                        .color(look.muted())
                        .truncate()
                        .shrink(),
                )
                .child(small(default.into_owned()).truncate().shrink())
                .children(mark),
        );
    let from = found.reset_from(open.scope).filter(|_| !is_out);
    let reset = from.map(|_| {
        let label = t!("settings_window.reset").into_owned();
        let setting = found.key.clone();
        welcome::small_button(s, &reset_key(key), label, Face::Ghost, move |s, _| {
            super::reset(s, &setting);
        })
        .description(found.key.as_str())
    });
    let error = open.errors.get(key);
    let line = row()
        .gap(16.)
        .center_y()
        .child(words)
        .child(control(s, open, found, kit, lists).disabled(is_out))
        .child(row().w(RESET_WIDTH).justify_end().children(reset));
    let error = error.map(|error| {
        text(error.as_str())
            .key(error_key(key))
            .role("alert")
            .wrap()
            .font(SMALL)
            .color(look.color(ColorRole::Error))
    });
    col()
        .key(setting_key(key))
        .role("group")
        .label(key)
        .description(found.description.as_str())
        .w_full()
        .py(8.)
        .gap(4.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(line)
        .children(error)
        .children(tested::line(open, found, look))
}

/// The control of a setting by its kind: a list of its choices, a switch, a field.
fn control(s: &State, open: &Open, found: &SettingRow, kit: &Kit, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let is_wrong = open.errors.contains_key(&found.key);
    let setting = found.key.clone();
    let key = field_key(&found.key);
    if !found.choices.is_empty() {
        let choices = found.choices.iter().enumerate();
        let options = choices.map(|(at, (_, title))| SelectOption::new(at.to_string(), title));
        let current = found
            .choices
            .iter()
            .position(|(value, _)| *value == found.value)
            .map(|at| at.to_string());
        let closed = SelectState::default();
        let pickers = &s.settings_window.pickers;
        let state = pickers.get(&found.key).unwrap_or(&closed);
        let list = setting.clone();
        return Select::options(key, options)
            .current(current.as_deref())
            .placeholder(fields::shown(&found.value))
            .label(found.description.as_str())
            .appearance(SelectAppearance::Field)
            .control_size(ControlSize::Regular)
            .width(CONTROL_WIDTH)
            .max_height(320.)
            .invalid(is_wrong)
            .press_on_return(true)
            .open_state(state, move |s: &mut State| {
                let pickers = &mut s.settings_window.pickers;
                pickers.entry(list.clone()).or_default()
            })
            .on_choose(move |s: &mut State, choice, _tx: &mut Tx| {
                super::choose(s, &setting, choice);
            })
            .build(kit, lists);
    }
    if let Value::Boolean(is_on) = found.value {
        return Switch::new(is_on)
            .key(key)
            .label(found.description.as_str())
            .hide_label()
            .track_on_color(look.accent())
            .on_toggle(move |s: &mut State| super::change(s, &setting, (!is_on).into()))
            .build(kit)
            .press_on_return();
    }
    let empty = TextEdit::new("");
    let edit = open.fields.get(&found.key).unwrap_or(&empty);
    let (edited, entered, focused, left) = (
        setting.clone(),
        setting.clone(),
        setting.clone(),
        setting.clone(),
    );
    let is_a_list = found.kind == ValueKind::Texts;
    let input = text_input(edit, FIELD)
        .key(key)
        .label(found.description.as_str());
    let input = match is_a_list {
        // Return begins the next item; the list is written when the focus leaves.
        true => input.nowrap().return_inserts_newline(true),
        false => input.single_line(),
    };
    let input = input
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(move |s: &mut State| {
            let open = s.settings_window.open.as_mut()?;
            open.fields.get_mut(&edited)
        })
        .on_submit(move |s: &mut State, _tx: &mut Tx| commit(s, &entered))
        .on_focus_change(move |s: &mut State, has_focus, _tx: &mut Tx| {
            field_focused(s, &focused, has_focus);
        })
        // Escape closes the window at once and leaves the value as it was, as in `main`.
        .on_input_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            let is_escape = matches!(event.key, rune::Key::Escape);
            if is_escape {
                if let Some(open) = &mut s.settings_window.open {
                    open.fields.remove(&left);
                }
                close(s, tx);
            }
            is_escape
        });
    if is_a_list {
        let lines = edit.text.matches('\n').count() + 1;
        let height = lines.min(ITEM_LINES) as f32 * ITEM_LINE + 6.;
        let list = t!("settings_window.an_item_on_a_line").into_owned();
        let input = input.placeholder(list, look.muted());
        // A longer list and a longer item scroll inside of the field.
        let place = col()
            .key(format!("{}-lines", field_key(&found.key)))
            .w_full()
            .h_full()
            .px(8.)
            .py(3.)
            .scroll_xy()
            .child(input);
        // Not over the border.
        let field = small_field(look, is_wrong).h(height).px(1.).py(1.);
        return field
            .w(CONTROL_WIDTH)
            .child(scroll_bars::both(place, 0., look));
    }
    let input = match tested::found_by_itself(open, found) {
        Some(program) => input.placeholder(program, look.muted()),
        None => input,
    };
    let field = small_field(look, is_wrong);
    if !found.is_a_path() {
        return field.w(CONTROL_WIDTH).child(input);
    }
    row()
        .w(CONTROL_WIDTH)
        .gap(4.)
        .center_y()
        .child(field.grow(1.).min_w(0.).child(input))
        .child(browse_button(found, look))
        .children(tested::button(s, found))
}

/// The button that finds a program in a dialog of the system.
fn browse_button(found: &SettingRow, look: &Look) -> El {
    let setting = found.key.clone();
    let label = t!("settings_window.browse").into_owned();
    row()
        .key(browse_key(&found.key))
        .role("button")
        .label(label.clone())
        .help(label)
        .description(found.name.as_str())
        .size(24., 24.)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .cursor(Cursor::Pointer)
        .child(
            icons::glyph(Glyph::Directories)
                .element(look.dark, 16., Some(look.text()))
                .a11y_hidden(),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| browse(s, &setting, tx))
}

/// The page of the keymap: which one it is (UI-134), the search, only what is wrong, by the menus or in one list, the button
/// of the file, the bindings.
fn keymap_page(s: &State, open: &Open, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let kit = surface::kit(look);
    let settings = open.settings().into_iter();
    let settings: Vec<El> = settings
        .map(|found| setting(s, open, found, &kit, lists))
        .collect();
    let problems_only = t!("settings_window.keymap.problems_only").into_owned();
    let mut only =
        welcome::small_button(s, PROBLEMS_ONLY_ID, problems_only, Face::Plain, |s, _| {
            if let Some(open) = &mut s.settings_window.open {
                open.problems_only = !open.problems_only;
            }
        })
        .role("checkbox")
        .says_checked(open.problems_only);
    if open.problems_only {
        only = only
            .fill(look.selected_row())
            .hover_fill(look.selected_row());
    }
    let by_menus = t!("settings_window.keymap.by_menus").into_owned();
    let mut sections =
        welcome::small_button(s, KEYMAP_SECTIONS_ID, by_menus, Face::Plain, |s, _| {
            if let Some(open) = &mut s.settings_window.open {
                open.is_one_list = !open.is_one_list;
            }
        })
        .role("checkbox")
        .says_checked(!open.is_one_list);
    if !open.is_one_list {
        sections = sections
            .fill(look.selected_row())
            .hover_fill(look.selected_row());
    }
    let title = t!("settings_window.open_keymap_file").into_owned();
    let toolbar = row()
        .gap(8.)
        .center_y()
        .pt(if settings.is_empty() { 0. } else { 12. })
        .pb(8.)
        .child(search_field(
            KEYMAP_SEARCH_ID,
            &open.keymap_search,
            t!("settings_window.keymap.search_placeholder").into_owned(),
            false,
            look,
            |open| &mut open.keymap_search,
        ))
        .child(only)
        .child(sections)
        .child(el().grow(1.))
        .child(command_button(s, OPEN_KEYMAP_FILE, title.clone()));
    let column = |title: String| text(title).font(SMALL).color(look.muted());
    let titles = row()
        .h(24.)
        .px(8.)
        .gap(12.)
        .center_y()
        .child(column(t!("settings_window.keymap.action").into_owned()).grow(1.))
        .child(column(t!("settings_window.keymap.shortcut").into_owned()).w(SHORTCUT_WIDTH))
        .child(column(t!("settings_window.keymap.context").into_owned()).w(CONTEXT_WIDTH))
        .child(column(t!("settings_window.keymap.source").into_owned()).w(SOURCE_WIDTH));
    let mut content = col();
    if !open.model.keymap_problems.is_empty() {
        let problems = &open.model.keymap_problems;
        content = content.child(problem_list(s, problems, OPEN_KEYMAP_FILE, title));
    }
    let content = content
        .children(settings)
        .child(toolbar)
        .child(titles)
        .child(keymap_rows(open.keymap_lines()));
    scrolled(open, content, look)
}

/// The lines of the keymap: only the ones in sight are built.
fn keymap_rows(shown: Vec<KeymapLine>) -> El {
    let count = shown.len();
    let shown = std::rc::Rc::new(shown);
    let (of_height, of_key) = (shown.clone(), shown.clone());
    let row_at = |s: &State, at: usize| {
        let open = s.settings_window.open.as_ref()?;
        open.model.keymap.get(at).cloned()
    };
    col()
        .key("keymap-rows")
        .role("table")
        .label(t!("settings_window.keymap.title").into_owned())
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            KEYMAP_ROW,
            move |_: &State, index| match of_key.get(index) {
                Some(KeymapLine::Section { number, .. }) => keymap_section_key(*number).into(),
                Some(KeymapLine::Binding { number, .. }) => keymap_row_key(*number).into(),
                None => keymap_row_key(index).into(),
            },
            move |s: &State, index| match shown.get(index) {
                Some(KeymapLine::Section {
                    number,
                    title,
                    is_folded,
                }) => keymap_section(*number, title, *is_folded, &s.look),
                Some(KeymapLine::Binding { number, at }) => {
                    let found = row_at(s, *at);
                    found.map_or_else(el, |found| keymap_row(*number, &found, &s.look))
                }
                None => el(),
            },
        )
        .virtual_row_heights(move |s: &State, index| {
            let found = match of_height.get(index) {
                Some(KeymapLine::Binding { at, .. }) => row_at(s, *at),
                _ => None,
            };
            let lines = found.map_or(0, |found| found.issues.len());
            KEYMAP_ROW + lines as f32 * ISSUE_LINE
        })
        .virtual_rows_version(count)
}

/// The heading of a menu, or of a plugin (UI-135); a press folds what is under it.
fn keymap_section(number: usize, title: &str, is_folded: bool, look: &Look) -> El {
    let folded = title.to_owned();
    row()
        .key(keymap_section_key(number))
        .role("button")
        .label(title.to_owned())
        .expanded(!is_folded)
        .w_full()
        .h(KEYMAP_ROW)
        .px(4.)
        .gap(4.)
        .center_y()
        .hover(look.hover())
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some(open) = &mut s.settings_window.open
                && !open.folded.remove(&folded)
            {
                open.folded.insert(folded.clone());
            }
        })
        .child(icons::chevron(!is_folded).element(look.dark, CHEVRON, None))
        .child(
            text(title.to_owned())
                .truncate()
                .font(HEADING)
                .color(look.text())
                .a11y_hidden(),
        )
}

/// A binding: the action, the keys, where they work, where they come from; what is wrong with them below, a line each.
fn keymap_row(index: usize, found: &KeymapRow, look: &Look) -> El {
    let small = |line: String| text(line).truncate().font(SMALL).color(look.muted());
    let shortcut = match &found.keys {
        Some(keys) => surface::key_plates(&label(keys), look),
        None => text(t!("settings_window.keymap.no_shortcut").into_owned())
            .truncate()
            .font(BODY)
            .color(look.muted()),
    };
    let line = row()
        .h(KEYMAP_ROW)
        .gap(12.)
        .center_y()
        .child(
            text(found.title.as_str())
                .grow(1.)
                .min_w(0.)
                .truncate()
                .font(BODY)
                .color(look.text()),
        )
        .child(shortcut.w(SHORTCUT_WIDTH))
        .child(small(found.context.clone().unwrap_or_default()).w(CONTEXT_WIDTH))
        .child(small(found.source_text.clone()).w(SOURCE_WIDTH));
    let (command, clicked) = (found.command.clone(), found.command.clone());
    let issues = found.issues.iter().map(|issue| {
        text(issue.text())
            .h(ISSUE_LINE)
            .truncate()
            .font(SMALL)
            .color(look.color(ColorRole::Warning))
    });
    col()
        .key(keymap_row_key(index))
        .role("row")
        .label(found.title.as_str())
        .a11y_value(found.keys_text())
        .description(found.issue_text())
        .w_full()
        .on_double_press(move |s: &mut State, tx: &mut Tx| give_keys(s, &command, tx))
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| give_keys(s, &clicked, tx))
        .px(8.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(line.a11y_hidden())
        .children(issues.map(El::a11y_hidden))
}

/// Opens the window that gives a command its keys (U15).
fn give_keys(s: &mut State, command: &str, tx: &mut Tx) {
    let back = Some(KEYMAP_SEARCH_ID.to_owned());
    crate::assign_keys::open(s, command, back, tx);
}

/// What is wrong with a file, and the button that opens it.
fn problem_list(s: &State, problems: &[ApiError], open: &'static str, title: String) -> El {
    let look = &s.look;
    let error = look.color(ColorRole::Error);
    let head = row()
        .gap(8.)
        .center_y()
        .child(
            text(t!("settings_window.not_used").into_owned())
                .grow(1.)
                .font(BODY)
                .color(error),
        )
        .child(command_button(s, open, title));
    let lines = problems.iter().enumerate().map(|(index, problem)| {
        text(problem_text(problem))
            .key(problem_key(index))
            .role("alert")
            .wrap()
            .font(SMALL)
            .color(error)
    });
    col()
        .w_full()
        .mb(8.)
        .padding(8.)
        .gap(4.)
        .radius(CONTROL_RADIUS)
        .border(1., error)
        .child(head)
        .children(lines)
}

pub(super) fn problem_text(error: &ApiError) -> String {
    let (place, message, fix) = (&error.place, &error.message, &error.fix);
    t!(
        "messages.error",
        place = place,
        message = message,
        fix = fix
    )
    .into_owned()
}

/// The keys that sign the commits, of the plugin git (G56, GT-174).
const GPG_KEY: &str = "git.configure-gpg-key";

fn has_command(s: &State, command: &str) -> bool {
    let project = s.project.as_ref();
    project.is_some_and(|project| project.registry.find::<Command>(command).is_some())
}

/// A button that runs a command of the registry, as Find Action would.
fn command_button(s: &State, command: &'static str, title: String) -> El {
    let key = format!("button-{command}");
    welcome::small_button(s, &key, title, Face::Plain, move |s, tx| {
        palettes::run_bound(s, command, &ContextKeys::default(), tx);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U45, UI-118: every place of every word of the query is marked, in any case; places that touch are one.
    #[test]
    fn u45_ui118_the_words_of_the_query_are_found_in_a_text() {
        let line = "Font size of the editor font";
        assert_eq!(found_in(line, "font"), [0..4, 24..28]);
        assert_eq!(found_in(line, "SIZE font"), [0..4, 5..9, 24..28]);
        let one = |line, query| found_in(line, query).pop();
        assert_eq!(found_in(line, "edit editor").len(), 1);
        assert_eq!(one(line, "edit editor"), Some(17..23));
        assert_eq!(found_in(line, "fo nt"), [0..4, 24..28]);
        assert!(found_in(line, "").is_empty());
        assert_eq!(one("Шрифт", "шриф"), Some(0..8));
        assert!(found_in(line, "nothing").is_empty());
    }
}
