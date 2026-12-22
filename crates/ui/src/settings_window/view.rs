//! How the settings window looks (RS-3): the frosted dialog of the other windows of the program, 960 by 600 as in `main`:
//! the title with the search above, the list of pages at the left, the page at the right. The switches and the lists of
//! choices are the ones of rune-kit in the colors of the theme.

use rune::{
    Color, El, GrowthSpec, KeyEvent, ScrollSpec, TextEdit, TextStyle, Transition, Tx, col, el, row,
    text, text_input,
};
use rune_kit::{ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState, Switch};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, SettingsLayer,
    api::{errors::ApiError, themes::ColorRole, values::Value},
};
use webcyclone_view_api::{Look, Says as _};

use super::{
    KEYMAP_CONFLICTS_ID, KEYMAP_SEARCH_ID, Open, PROBLEMS_ONLY_ID, Page, SETTINGS_PAGES_ID,
    SETTINGS_SEARCH_ID, SETTINGS_WINDOW_ID, SettingRow, close, commit, error_key, field_focused,
    field_key, fields, keymap_page::KeymapRow, keymap_row_key, page_key, pages_key, problem_key,
    reset_key, setting_key, show_page,
};
use crate::{
    palettes::{self, keys::label},
    plugin::{OPEN_KEYMAP_FILE, OPEN_SETTINGS_FILE},
    projects::welcome,
    window::State,
};

const SIZE: (f32, f32) = (960., 600.);
const SIDEBAR_WIDTH: f32 = 220.;
/// The controls of the settings.
const CONTROL_WIDTH: f32 = 240.;
const RESET_WIDTH: f32 = 64.;
/// The columns of the keymap after the action.
const SHORTCUT_WIDTH: f32 = 140.;
const CONTEXT_WIDTH: f32 = 160.;
const SOURCE_WIDTH: f32 = 130.;
/// A row of the keymap, and the line that says what is wrong with it.
const KEYMAP_ROW: f32 = 28.;
const ISSUE_LINE: f32 = 18.;

const BODY: TextStyle = TextStyle::new(13., 420.);
const SMALL: TextStyle = TextStyle::new(11.5, 430.);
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
        true => keymap_page(s, open),
        false => settings_page(s, open, &mut lists),
    };
    let title = t!("settings_window.title").into_owned();
    let head = row()
        .h(48.)
        .px(16.)
        .gap(16.)
        .center_y()
        .child(
            text(title.as_str())
                .w(SIDEBAR_WIDTH - 32.)
                .font(TextStyle::new(14., 600.))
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
    let card = col()
        .key(SETTINGS_WINDOW_ID)
        .role("dialog")
        .label(title)
        .size(SIZE.0, SIZE.1)
        .max_w_frac(0.96)
        .max_h_frac(0.94)
        .radius(12.)
        .continuous_corners()
        .clip_rounded(12.)
        .backdrop_blur(30.)
        .fill(look.popup().alpha(if look.dark { 0.86 } else { 0.92 }))
        .border(1., look.border())
        .shadow(22., 60., Color::BLACK.alpha(0.35))
        .transition(Transition::scale(0.97).combined(Transition::opacity()))
        .modal_tx(true, |s: &mut State, tx: &mut Tx| {
            // A press outside leaves the field as a press elsewhere in the window does.
            let editing = s.settings_window.open.as_ref();
            if let Some(key) = editing.and_then(|open| open.editing.clone()) {
                commit(s, &key);
            }
            close(s, tx);
        })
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
        );
    el().key("settings-layer")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .fill(Color::BLACK.alpha(0.2))
        .child(card)
        .children(lists)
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
    let mut input = text_input(edit, BODY)
        .key(key.to_owned())
        .label(placeholder.as_str())
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.accent())
        .color(look.text())
        .on_edit_opt(move |s: &mut State| s.settings_window.open.as_mut().map(query))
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
    field_box(look, false).w(320.).child(input)
}

/// The box of a field.
fn field_box(look: &Look, is_wrong: bool) -> El {
    let border = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.color(ColorRole::InputBorder),
    };
    row()
        .h(28.)
        .px(8.)
        .center_y()
        .radius(6.)
        .fill(look.editor_card().alpha(0.55))
        .border(1., border)
        .focus_within_ring(2., 0., look.accent().alpha(0.7))
}

fn sidebar(open: &Open, look: &Look) -> El {
    let query = open.query();
    let mut pages = col()
        .key(SETTINGS_PAGES_ID)
        .role("tablist")
        .label(t!("settings_window.title").into_owned())
        .w(SIDEBAR_WIDTH)
        .padding(8.)
        .gap(2.)
        .focusable(true)
        .focus_ring(2., -2., look.accent().alpha(0.7))
        .focus_ring_radius(8.)
        // UI-6: the arrows go through the pages, Enter goes into the one that is shown.
        .on_key(pages_key);
    for (index, (page, name)) in open.model.pages.iter().enumerate() {
        let is_on = *page == open.page;
        let found = (!query.is_empty()).then(|| match page {
            Page::Plugin(plugin) => {
                let rows = open.model.rows.iter();
                let rows = rows.filter(|row| row.plugin == *plugin);
                rows.filter(|row| row.matches(query)).count()
            }
            Page::Keymap => open.bindings().len(),
        });
        let color = match found {
            Some(0) => look.muted(),
            _ => look.text(),
        };
        // UI-1: a conflict of the keymap is seen without going to its page.
        let conflicts = (*page == Page::Keymap && open.model.conflicts > 0).then(|| {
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
            .key(page_key(index))
            .role("tab")
            .label(name.as_str())
            .says_selected(is_on)
            .focusable(false)
            .h(26.)
            .px(8.)
            .gap(5.)
            .center_y()
            .radius(6.)
            .fill(match is_on {
                true => look.selected_row(),
                false => Color::TRANSPARENT,
            })
            .hover(look.hover())
            .on_press({
                let page = page.clone();
                move |s: &mut State, _tx: &mut Tx| show_page(s, page.clone())
            })
            .child(
                text(name.as_str())
                    .shrink()
                    .truncate()
                    .font(BODY)
                    .color(color)
                    .a11y_hidden(),
            )
            .children(found.map(|count| {
                let count = text(format!("({count})"));
                count.font(BODY).color(color).a11y_hidden()
            }))
            .child(el().grow(1.))
            .children(conflicts);
        if let Some(count) = found {
            // How many match, which the name does not say.
            entry = entry.description(format!("{name} ({count})"));
        }
        pages = pages.child(entry);
    }
    pages
}

/// The part with the page: a scroll of its own for every page, so that a page begins at its top.
fn scrolled(open: &Open, content: El) -> El {
    let page = match (&open.page, open.query().is_empty()) {
        (_, false) => "search",
        (Page::Keymap, true) => "keymap",
        (Page::Plugin(plugin), true) => plugin,
    };
    col()
        .key(format!("settings-content-{page}"))
        .grow(1.)
        .min_w(0.)
        .scroll(ScrollSpec::default())
        .child(content.w_full().px(20.).py(12.))
}

/// The settings of a page, or what the search found: settings by their plugins, then the keys.
fn settings_page(s: &State, open: &Open, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let kit = Kit::neutral(look.dark);
    let is_searching = !open.query().is_empty();
    let rows = open.settings();
    let bindings = open.bindings();
    let mut content = col().gap(0.);
    if !open.model.problems.is_empty() {
        let title = t!("settings_window.open_settings_file").into_owned();
        let problems = problem_list(s, &open.model.problems, OPEN_SETTINGS_FILE, title);
        content = content.child(problems);
    }
    if rows.is_empty() && bindings.is_empty() {
        content = content.child(
            text(t!("settings_window.nothing").into_owned())
                .key("settings-nothing")
                .role("status")
                .font(BODY)
                .color(look.muted()),
        );
    }
    let mut section = None;
    for found in rows {
        if is_searching && section != Some(&found.section) {
            section = Some(&found.section);
            let key = format!("settings-section-{}", found.plugin);
            content = content.child(heading(key, &found.section, look));
        }
        content = content.child(setting(s, open, found, &kit, lists));
    }
    if !bindings.is_empty() {
        let title = t!("settings_window.keymap.title");
        content = content
            .child(heading("settings-section-keymap".into(), &title, look))
            .child(keymap_rows(bindings));
    }
    scrolled(open, content)
}

fn heading(key: String, title: &str, look: &Look) -> El {
    text(title)
        .key(key)
        .role("heading")
        .pt(12.)
        .pb(4.)
        .font(HEADING)
        .color(look.text())
}

/// A setting: what it does, its key and its standard value, the control, and Reset when a file has it.
fn setting(s: &State, open: &Open, found: &SettingRow, kit: &Kit, lists: &mut Vec<El>) -> El {
    let look = &s.look;
    let key = found.key.as_str();
    let small = |line: String| text(line).font(SMALL).color(look.muted());
    let mark = match found.origin {
        Some(SettingsLayer::User) => Some(t!("settings_window.modified")),
        Some(SettingsLayer::Project) => Some(t!("settings_window.set_by_project")),
        None => None,
    };
    let mark = mark.map(|mark| {
        text(mark.into_owned())
            .key(format!("setting-mark-{key}"))
            .px(5.)
            .radius(4.)
            .fill(look.accent().alpha(0.18))
            .font(SMALL)
            .color(look.text())
    });
    let default = t!("settings_window.default", value = found.default);
    let words = col()
        .grow(1.)
        .min_w(0.)
        .gap(3.)
        .child(
            text(found.description.as_str())
                .wrap()
                .font(BODY)
                .color(look.text())
                .a11y_hidden(),
        )
        .child(
            row()
                .gap(10.)
                .center_y()
                .child(small(found.key.clone()).truncate().shrink())
                .child(small(default.into_owned()).truncate().shrink())
                .children(mark),
        );
    let reset = found.origin.is_some().then(|| {
        let label = t!("settings_window.reset").into_owned();
        let setting = found.key.clone();
        welcome::small_button(s, &reset_key(key), label, move |s, _| {
            super::reset(s, &setting);
        })
        .description(found.key.as_str())
    });
    let error = open.errors.get(key);
    let line = row()
        .gap(16.)
        .center_y()
        .child(words)
        .child(control(s, open, found, kit, lists))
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
        .py(10.)
        .gap(6.)
        .border_sides([0., 0., 1., 0.], look.border().alpha(0.6))
        .child(line)
        .children(error)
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
            .control_size(ControlSize::Large)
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
    let input = text_input(edit, BODY)
        .key(key)
        .label(found.description.as_str())
        .single_line()
        .grow(1.)
        .caret_color(look.accent())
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
    field_box(look, is_wrong).w(CONTROL_WIDTH).child(input)
}

/// The page of the keymap: the search, only what is wrong, the button of the file, the bindings.
fn keymap_page(s: &State, open: &Open) -> El {
    let look = &s.look;
    let problems_only = t!("settings_window.keymap.problems_only").into_owned();
    let mut only = welcome::small_button(s, PROBLEMS_ONLY_ID, problems_only, |s, _| {
        if let Some(open) = &mut s.settings_window.open {
            open.problems_only = !open.problems_only;
        }
    })
    .role("checkbox")
    .says_checked(open.problems_only);
    if open.problems_only {
        only = only.fill(look.selected_row());
    }
    let title = t!("settings_window.open_keymap_file").into_owned();
    let toolbar = row()
        .gap(8.)
        .center_y()
        .pb(10.)
        .child(search_field(
            KEYMAP_SEARCH_ID,
            &open.keymap_search,
            t!("settings_window.keymap.search_placeholder").into_owned(),
            false,
            look,
            |open| &mut open.keymap_search,
        ))
        .child(only)
        .child(el().grow(1.))
        .child(command_button(s, OPEN_KEYMAP_FILE, title.clone()));
    let column = |title: String| {
        text(title)
            .font(TextStyle::new(11.5, 600.))
            .color(look.muted())
    };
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
        .child(toolbar)
        .child(titles)
        .child(keymap_rows(open.bindings()));
    scrolled(open, content)
}

/// The rows of the keymap with these numbers: only the ones in sight are built.
fn keymap_rows(shown: Vec<usize>) -> El {
    let count = shown.len();
    let shown = std::rc::Rc::new(shown);
    let of_height = shown.clone();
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
            |_: &State, index| keymap_row_key(index).into(),
            move |s: &State, index| {
                let found = shown.get(index).and_then(|at| row_at(s, *at));
                found.map_or_else(el, |found| keymap_row(index, &found, &s.look))
            },
        )
        .virtual_row_heights(move |s: &State, index| {
            let found = of_height.get(index).and_then(|at| row_at(s, *at));
            let lines = found.map_or(0, |found| found.issues.len());
            KEYMAP_ROW + lines as f32 * ISSUE_LINE
        })
        .virtual_rows_version(count)
}

/// A binding: the action, the keys, where they work, where they come from; what is wrong with them below, a line each.
fn keymap_row(index: usize, found: &KeymapRow, look: &Look) -> El {
    let small = |line: String| text(line).truncate().font(SMALL).color(look.muted());
    let shortcut = match &found.keys {
        Some(keys) => text(label(keys)).font(BODY).color(look.text()),
        None => small(t!("settings_window.keymap.no_shortcut").into_owned()),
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
        .px(8.)
        .border_sides([0., 0., 1., 0.], look.border().alpha(0.4))
        .child(line.a11y_hidden())
        .children(issues.map(El::a11y_hidden))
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
                .font(TextStyle::new(13., 500.))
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
        .mb(12.)
        .padding(10.)
        .gap(4.)
        .radius(8.)
        .border(1., error.alpha(0.6))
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

/// A button that runs a command of the registry, as Find Action would.
fn command_button(s: &State, command: &'static str, title: String) -> El {
    welcome::small_button(s, &format!("button-{command}"), title, move |s, tx| {
        palettes::run_bound(s, command, &ContextKeys::default(), tx);
    })
}
