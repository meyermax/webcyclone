//! How a tool window is drawn (AR-5, UI-11, UI-14, docs/decisions/0138, 0157): the title — the name, the tabs of the
//! content of a native view, the buttons of the plugin and «—» — above the content: a tree or a list whose rows in
//! sight only are built (`El::virtual_rows`, docs/decisions/0017), a text by lines, a table, a form, a native view.
//! A row has the plate of the selected row and of the row under the pointer, an arrow, a check box, the icon or the
//! mark of a busy node, the label with its matches, the color of its status in version control and a gray detail.
//!
//! Every handler finds the panel by the id of its window and the element by its id: the rows may have changed since
//! they were drawn.

use std::borrow::Cow;

use rune::{
    Cx, El, GrowthSpec, Key, KeyEvent, PointerPress, ScrollPos, ScrollSpec, Span, TextStyle, Tx,
    col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    CommandCatalog, Statuses,
    api::{
        commands::Command,
        menus::{Menu, MenuItem},
        themes::ColorRole,
        tool_windows::ContentKind,
    },
    takes_element, takes_elements,
};
use webcyclone_view_api::{Look, PRIVATE, Says as _};

use super::{
    Panel, ToolWindows, allowed,
    elements::{Element, RowView},
    errors, form_view, options,
    panel::{Content, Has, Native, Text},
    speed_search,
    statuses::{self, Outside},
    table_view, trouble,
};
use crate::{
    code_preview::beside,
    editor::{
        menu::marks::{Mark, Marks},
        refactor::dragged,
    },
    icons,
    look::{
        CHEVRON_PLACE, CHEVRON_SIZE, ICON_GAP, ICON_SIZE, PADDING, PLATE_MARGIN, PLATE_RADIUS,
        WITHOUT_FOCUS,
    },
    navigation::signs::Signs,
    plugin::HIDE_ACTIVE_TOOL_WINDOW,
    scopes, scroll_bars,
    shell::title_branch,
    surface::CONTROL_RADIUS,
    theme::TEXT_SIZE,
    whose,
    window::State,
};

/// How much faster than the tabs the name of a window gives up its width in a narrow place (UI-25): the name is cut
/// first, the tabs after it, the buttons never.
const NAME_SHRINKS_FIRST: f32 = 1000.;

/// How much of its color the ground of what is searched by typing has.
const FOUND: f32 = 0.35;

/// How much a row that Cut took is muted (UI-23).
const CUT_OPACITY: f32 = 0.5;

/// The widest a gray detail after a label gets.
const DETAIL_WIDTH: f32 = 320.;

/// How much faster the gray detail of a row gives up its width than the label does.
const DETAIL_SHRINKS_FIRST: f32 = 1_000_000.;

/// The same for what a directory is, such as its branch: after the detail, before the label (G36). Each is a thousand
/// times the next: a part of a point is enough for a text to lose its last letters.
const KIND_SHRINKS: f32 = 1000.;

/// How many rows the list keeps built above and below the ones in sight.
const PAGE_BEFORE_LAYOUT: usize = 10;

/// The parts of a row that the tests and the scenarios find, after the key of the row: `<row>/plate`…
pub const PLATE_ID: &str = "plate";
pub const ROW_ICON_ID: &str = "icon";
pub const BUSY_ID: &str = "busy";
pub const DETAIL_ID: &str = "detail";
/// What a directory is: a library, or as the person marked it (U36).
pub const KIND_ID: &str = "kind";
pub const ACTIONS_ID: &str = "actions";
pub const MINIMIZE_ID: &str = "hide";

/// The key of the content of a tool window with its title: the region that has the focus of the window.
pub fn content_key(window: &str) -> String {
    format!("tool-window-{window}")
}

/// The key of the title of a tool window.
pub fn title_key(window: &str) -> String {
    format!("tool-window-title-{window}")
}

/// The key of the button of a command in the title of a tool window.
pub fn action_key(window: &str, command: &str) -> String {
    format!("tool-window-action-{window}-{command}")
}

/// The key of a tab of the content in the title of a tool window (UI-25).
pub fn content_tab_key(window: &str, tab: &str) -> String {
    format!("tool-window-tab-{window}-{tab}")
}

/// The key of the list of the rows of a window: the viewport that scrolls.
pub fn rows_key(window: &str) -> String {
    format!("tool-window-rows-{window}")
}

/// The key of the row of an element: its id with `/` written `%2F`, since Rune reads `/` in a key as a path.
pub fn row_key(window: &str, element: &str) -> String {
    let element = element.replace('%', "%25").replace('/', "%2F");
    format!("tool-window-row-{window}-{element}")
}

/// The key of the button "⋮" of the title.
pub fn options_key(window: &str) -> String {
    format!("tool-window-options-{window}")
}

/// The key of the button «—» of a window.
pub fn minimize_key(window: &str) -> String {
    format!("tool-window-{MINIMIZE_ID}-{window}")
}

fn name_key(window: &str) -> String {
    format!("tool-window-name-{window}")
}

/// The content of the tool window `id` in its place, with its title.
pub(super) fn content(s: &State, cx: &mut Cx<State>, id: &str) -> El {
    let look = &s.look;
    let Some(panel) = s.tool_windows.panel(id) else {
        // Not made yet: the first poll after it was shown makes it.
        return frame(id, look).child(title_bar(s, id, None, cx));
    };
    let registry = s.project.as_ref().map(|project| &project.registry);
    let trouble = registry
        .filter(|_| panel.has() == Has::Trouble)
        .and_then(|registry| trouble::page(registry, panel, look));
    let body = match &panel.content {
        _ if trouble.is_some() => trouble.unwrap_or_else(el),
        _ if panel.is_restarting() => message(
            t!("tool_windows.loading").into_owned(),
            look.muted(),
            "status",
        ),
        Content::Elements(_) => elements(panel, look),
        Content::Text(load) => match load.content() {
            None => message(
                t!("tool_windows.loading").into_owned(),
                look.muted(),
                "status",
            ),
            Some(Err(reason)) => message(reason.to_string(), look.color(error_role()), "alert"),
            Some(Ok(text)) if text.lines.is_empty() => message(
                t!("tool_windows.empty").into_owned(),
                look.muted(),
                "status",
            ),
            Some(Ok(text)) => text_lines(panel, text, look),
        },
        Content::Table(state) => table_view::table(s, panel, &state.table, look),
        Content::Form(state) => form_view::form(panel, state, look),
        Content::Native(Native::View(view)) => view.view(look).grow(1.).min_h(0.),
        Content::Native(Native::Failed) => message(
            t!("native_views.failed").into_owned(),
            look.color(error_role()),
            "alert",
        ),
        Content::Native(Native::NoFactory) => message(
            t!("tool_windows.no_view").into_owned(),
            look.muted(),
            "status",
        ),
        Content::Native(Native::NotShown) => el(),
    };
    // What a plugin drew for the person out of the secrets or the clipboard an agent does not read (SEC-1): it asks the
    // plugin itself with `tool-windows.content`.
    let private = registry.is_some_and(|it| it.may_show_private(panel.entry.plugin.as_str()));
    let body = match private {
        true => body.test_id(PRIVATE),
        false => body,
    };
    let mut frame = frame(id, look);
    // The menu of the right button lies over the whole window, out of the clip of the island of its place: in the layer
    // of overlays of the window, or in its root layer while the window declares none (`El::portal`).
    for menu in super::menu::overlay(s, id, cx.window_size().1) {
        frame = frame.portal(MENUS, menu);
    }
    frame
        .label(panel.title.clone())
        .focusable(true)
        .on_key({
            let window = id.to_owned();
            move |s: &mut State, event: &KeyEvent, tx: &mut Tx| on_key(s, &window, event, tx)
        })
        .child(title_bar(s, id, Some(panel), cx))
        .children(registry.and_then(|registry| allowed::bar(registry, panel, look)))
        .child(
            crate::editor::debugger::frames::beside(
                s,
                id,
                beside::with_code(s, id, body.grow(1.).min_h(0.)).grow(1.),
            )
            .grow(1.)
            .min_h(0.),
        )
        .children(crate::find_window::view::below(s, id))
        .children(speed_search::plate(panel, look))
}

/// The layer the menus of the tool windows go to (`El::overlay_target`).
pub use webcyclone_view_api::OVERLAYS as MENUS;

/// The region of a window: the whole place, its children in a column.
fn frame(id: &str, look: &Look) -> El {
    col()
        .key(content_key(id))
        .role("region")
        .w_full()
        .h_full()
        .min_h(0.)
        .font(TextStyle::new(TEXT_SIZE, 400.))
        .color(look.panel_text())
}

fn error_role() -> ColorRole {
    ColorRole::Error
}

/// The title of the window above it (UI-11): its name, cut when the place is narrow, the tabs of its content if its
/// view has them (UI-25), the buttons of its actions, the one of its menu and last the button that minimizes it.
fn title_bar(s: &State, id: &str, panel: Option<&Panel>, cx: &mut Cx<State>) -> El {
    let look = &s.look;
    let title = panel.map_or_else(|| id.to_owned(), |panel| panel.title.clone());
    let tabs = panel.and_then(Panel::content_tabs);
    // The name is not said twice: where the first tab has it, the tabs stand alone (UI-27, docs/decisions/0153).
    let repeated = tabs
        .as_ref()
        .is_some_and(|tabs| tabs.tabs.first().is_some_and(|first| first.label == title));
    let searches = crate::find_window::view::tabs(s, id);
    let mut bar = row()
        .key(title_key(id))
        .w_full()
        .h(look.measures().title)
        .pl(PADDING)
        .pr(4.)
        .gap(4.)
        .center_y()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border());
    if !repeated {
        let name = text(title.clone())
            .key(name_key(id))
            .role("heading")
            .label(title.clone())
            .font(TextStyle::new(TEXT_SIZE, 600.))
            .color(look.panel_text())
            .truncate();
        let whose = panel.and_then(|panel| whose_view(s, id, panel, &title));
        // The tooltip of the name says it where there is no room beside it.
        let name = match (panel, s.project.as_ref()) {
            (Some(panel), Some(project)) if whose.is_some() => {
                let plugin = panel.entry.plugin.as_str();
                let full = whose::full(&project.registry, plugin).unwrap_or_default();
                name.help(format!("{title} — {full}"))
            }
            _ => name,
        };
        bar = bar.child(if tabs.is_some() || searches.is_some() {
            name.shrink_by(NAME_SHRINKS_FIRST)
        } else if whose.is_some() {
            name
        } else {
            name.grow(1.)
        });
        bar = bar.children(whose);
    }
    if let Some(tabs) = &tabs {
        bar = bar.child(content_tabs(id, tabs, &title, look));
        bar = bar.child(el().grow(1.).min_w(0.));
    }
    if let Some(searches) = searches {
        bar = bar.child(searches).child(el().grow(1.).min_w(0.));
    }
    if let Some(panel) = panel {
        bar = bar.children(actions(s, panel, cx));
    }
    bar = bar.children(crate::find_window::view::options_button(s, id));
    bar = bar.children(beside::buttons(s, id));
    // The button of the menu is the last one before the one that minimizes the window, whatever stands there.
    bar = bar.children(panel.map(|panel| options(s, panel)));
    crate::shell::moving::source(s, id, bar.child(minimize(s, id)))
}

/// The key of the name of the third-party plugin in the title of its window.
pub fn whose_key(window: &str) -> String {
    format!("tool-window-whose-{window}")
}

/// The key of the words in it: they are seen when there is room for all of them.
fn whose_name_key(window: &str) -> String {
    format!("tool-window-whose-name-{window}")
}

/// Whose the window is, after its name: a third-party plugin does not pass for the program (docs/decisions/0213). The name
/// is there whole or not at all: a part of one, such as `max.…`, says nothing. The tooltip has all of it in any window.
fn whose_view(s: &State, id: &str, panel: &Panel, title: &str) -> Option<El> {
    let registry = &s.project.as_ref()?.registry;
    let plugin = panel.entry.plugin.as_str();
    let whose = whose::beside(registry, plugin, title)?;
    let full = whose::full(registry, plugin)?;
    // Less than the line under the title: the edge of the bar stays in sight.
    let height = s.look.measures().title - 1.;
    let name = row()
        .key(whose_name_key(id))
        .h(height)
        .center_y()
        .shrink_by(0.)
        .child(text(whose).color(s.look.muted()).a11y_hidden());
    // What does not fit in the row beside nothing goes to the next one, which is cut off.
    let view = row()
        .key(whose_key(id))
        .role("status")
        .label(full.clone())
        .help(full)
        .ml(2.)
        .h(height)
        .grow(1.)
        .min_w(0.)
        .shrink_by(NAME_SHRINKS_FIRST)
        .flex_wrap()
        .clip_y()
        .child(el().w(0.).h(height))
        .child(name);
    Some(view)
}

/// The tabs of the content in the title (UI-25): a tab list with a tab for each, the shown one selected. A click shows
/// the tab and gives the focus to the window.
fn content_tabs(id: &str, tabs: &webcyclone_view_api::ContentTabs, title: &str, look: &Look) -> El {
    let mut list = row()
        .key(format!("tool-window-tabs-{id}"))
        .role("tablist")
        .label(title.to_owned())
        .ml(4.)
        .gap(2.)
        .shrink()
        .min_w(0.)
        .clip_x();
    for tab in &tabs.tabs {
        let shown = tab.id == tabs.selected;
        let window = id.to_owned();
        let tab_id = tab.id.clone();
        let mut item = row()
            .key(content_tab_key(id, &tab.id))
            .role("tab")
            .label(tab.label.clone())
            .says_selected(shown)
            .h(look.measures().title_button)
            .px(8.)
            .center_y()
            .radius(PLATE_RADIUS)
            .child(text(tab.label.clone()).color(match shown {
                true => look.panel_text(),
                false => look.muted(),
            }))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if let Some(panel) = s.tool_windows.panels.get_mut(&window) {
                    panel.select_tab(&tab_id);
                }
                crate::shell::away::focus(s, &window, content_key(&window), tx);
            });
        item = match shown {
            true => item.fill(look.selected_row()),
            false => item.hover(look.hover()),
        };
        list = list.child(item);
    }
    list
}

/// The buttons of the title (`tool-window.actions`), drawn by the core (AR-5). A command that is not in the registry
/// has none; one that is not available in the window, or that takes the selected element when nothing is selected, is
/// inactive: it looks as the others, as in `main`, and a press does nothing. A press runs it as its keys do there, and
/// the focus goes to the window.
fn actions(s: &State, panel: &Panel, _cx: &mut Cx<State>) -> Option<El> {
    let actions = &panel.entry.value.actions;
    let project = s.project.as_ref()?;
    if actions.is_empty() {
        return None;
    }
    let registry = &project.registry;
    let catalog: &CommandCatalog = project.runner.catalog();
    let context = super::context_keys(s, panel.id());
    let locale = rust_i18n::locale();
    let mut bar = row()
        .key(format!("tool-window-{ACTIONS_ID}-{}", panel.id()))
        .role("toolbar")
        .label(panel.title.clone())
        .px(4.)
        .gap(2.)
        .center_y();
    for action in actions {
        if crate::find_window::hides(s, panel.id(), &action.command) {
            continue;
        }
        let Some(command) = registry.find::<Command>(&action.command) else {
            continue;
        };
        let title = registry.text(command.plugin.as_str(), &command.value.title_key, &locale);
        let lacks_element = takes_element(&command.value) && context.element().is_none();
        let available = catalog.check(&action.command, &context).is_ok() && !lacks_element;
        let window = panel.id().to_owned();
        let id = action.command.clone();
        let size = s.look.measures().title_button;
        let mut button = row()
            .key(action_key(panel.id(), &action.command))
            .role("button")
            .label(title.clone())
            .help(tooltip(s, &title, &action.command))
            .disabled(!available)
            .size(size, size)
            .center()
            .radius(CONTROL_RADIUS)
            .child(
                icons::of_plugin(registry, panel.entry.plugin.as_str(), &action.icon).element(
                    s.look.dark,
                    ICON_SIZE,
                    None,
                ),
            );
        if available {
            button =
                button
                    .hover(s.look.button_hover())
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        run_in(s, &window, &id, tx);
                    });
        }
        bar = bar.child(button);
    }
    Some(bar)
}

/// The button "⋮": the menu of what is about the window (docs/decisions/0194), and where it stands (U1).
fn options(s: &State, panel: &Panel) -> El {
    let look = &s.look;
    let size = look.measures().title_button;
    let window = panel.id().to_owned();
    let label = t!("tool_windows.options").into_owned();
    let button = row()
        .key(options_key(&window))
        .role("button")
        .label(label.clone());
    // The tooltip would lie over the menu that the button has just opened.
    let button = match s.tool_windows.has_menu() {
        true => button,
        false => button.help(label),
    };
    button
        .size(size, size)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .child(
            text("⋮")
                .font(TextStyle::new(TEXT_SIZE, 700.))
                .color(look.panel_text()),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            super::menu::open_of_title(s, &window, tx);
        })
}

/// The tooltip of a button of the title: what it does and the keys of its command, as the buttons at the edges have it
/// (UI-13).
fn tooltip(s: &State, title: &str, command: &str) -> String {
    let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
    let keys = keymap.and_then(|keymap| keymap.shortcuts(command).first().cloned());
    crate::shell::stripes::tooltip_text(title, keys.as_ref())
}

/// Runs a command as its keys do in the window `window`, wherever the focus is, and gives the focus to the window.
pub(super) fn run_in(s: &mut State, window: &str, command: &str, tx: &mut Tx) {
    let context = super::context_keys(s, window);
    super::take_focus(s, window, tx);
    if let Some(project) = &s.project {
        project.runner.run(command, &context);
    }
}

/// The button that minimizes the window: it makes the window the active one and runs `ui.hide-active-tool-window`, as
/// its keys would there (UI-4).
fn minimize(s: &State, id: &str) -> El {
    let look = &s.look;
    let size = look.measures().title_button;
    let label = t!("tool_windows.hide").into_owned();
    let tooltip = tooltip(s, &label, HIDE_ACTIVE_TOOL_WINDOW);
    let window = id.to_owned();
    row()
        .key(minimize_key(id))
        .role("button")
        .label(label)
        .help(tooltip)
        .size(size, size)
        .center()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .child(icons::hide().element(look.dark, ICON_SIZE, None))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            run_in(s, &window, HIDE_ACTIVE_TOOL_WINDOW, tx);
        })
}

/// A text instead of the content: loading, empty, failed.
pub(super) fn message(words: String, color: rune::Color, role: &'static str) -> El {
    col().w_full().padding(PADDING).child(
        text(words.clone())
            .role(role)
            .label(words)
            .color(color)
            .wrap(),
    )
}

/// The rows of a tree or a list.
fn elements(panel: &Panel, look: &Look) -> El {
    let Content::Elements(elements) = &panel.content else {
        return el();
    };
    match (elements.row_count(), elements.row(0)) {
        (1, Some(RowView::Loading { .. })) => {
            return message(
                t!("tool_windows.loading").into_owned(),
                look.muted(),
                "status",
            );
        }
        (1, Some(RowView::Failed { reason, .. })) => {
            return message(reason.to_string(), look.color(error_role()), "alert");
        }
        (1, Some(RowView::Empty)) => {
            return message(
                t!("tool_windows.empty").into_owned(),
                look.muted(),
                "status",
            );
        }
        _ => {}
    }
    let window = panel.id().to_owned();
    let is_tree = panel.is_tree();
    let count = elements.row_count();
    let keys_of = window.clone();
    let rows_of = window.clone();
    let rows = col()
        .key(format!("{}-list", rows_key(&window)))
        .role(if is_tree { "tree" } else { "list" })
        .label(panel.title.clone())
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            look.measures().row,
            move |s: &State, index| row_key_at(s, &keys_of, index),
            move |s: &State, index| row_at(s, &rows_of, index),
        )
        .virtual_rows_version(elements.rows_version());
    let below = window.clone();
    let viewport = col()
        .key(rows_key(&window))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(move |s: &mut State, position: ScrollPos, _tx: &mut Tx| {
            if let Some(panel) = s.tool_windows.panels.get_mut(&below) {
                panel.viewport = Some(position);
            }
        })
        // Below the rows: the menu of the root of the project, if the tree has it (UI-23).
        .on_secondary_press({
            let window = window.clone();
            move |s: &mut State, press: PointerPress, tx: &mut Tx| {
                super::menu::open(s, &window, None, (press.x, press.y), tx);
            }
        })
        .child(rows);
    scroll_bars::down(dragged::below(&window, viewport), look)
}

/// The key of a row: of its element by its id, else of its place.
fn row_key_at<'a>(s: &'a State, window: &str, index: usize) -> Cow<'a, str> {
    let Some(Content::Elements(elements)) =
        s.tool_windows.panel(window).map(|panel| &panel.content)
    else {
        return Cow::Owned(format!("tool-window-row-{window}-{index}"));
    };
    match elements.element_at(index) {
        Some(element) => Cow::Owned(row_key(window, &element.id)),
        None => Cow::Owned(format!("tool-window-row-{window}-#{index}")),
    }
}

/// What a row draws, by its place in the rows.
fn row_at(s: &State, window: &str, index: usize) -> El {
    let look = &s.look;
    let measures = look.measures();
    let Some(panel) = s.tool_windows.panel(window) else {
        return el().h(measures.row);
    };
    let Content::Elements(elements) = &panel.content else {
        return el().h(measures.row);
    };
    let levels = s.tool_windows.levels.within(measures);
    let base = || row().w_full().h(measures.row).px(PLATE_MARGIN);
    let plate = |depth: usize| {
        row()
            .w_full()
            .h_full()
            .min_w(0.)
            .center_y()
            .radius(PLATE_RADIUS)
            .pl(PADDING + levels.indent * depth as f32)
            .pr(PADDING)
    };
    match elements.row(index) {
        Some(RowView::Element {
            element,
            depth,
            expanded,
            selected,
        }) => {
            let statuses = s
                .project
                .as_ref()
                .map(|project| project.services.vcs.statuses());
            let has_focus = s.shell.places.has_focus(window);
            let cut = s.tool_windows.cut.as_deref();
            let is_excluded = crate::find_window::is_excluded(s, window, &element.id);
            let signs = crate::navigation::signs::of_row(s, window, &element.id);
            let is_root = window == options::PROJECT && element.path.as_deref() == Some("");
            // The branch at the root of the project (G36, docs/decisions/0195).
            let branch = title_branch::words(s).filter(|_| is_root);
            let project = s.project.as_ref();
            let icon = element.icon.as_ref().zip(project).map(|(icon, project)| {
                icons::of_plugin(&project.registry, panel.entry.plugin.as_str(), icon)
            });
            let row = element_row(
                window,
                panel.is_tree(),
                element,
                icon.as_ref(),
                depth,
                expanded,
                selected,
                has_focus,
                statuses.as_deref(),
                cut,
                is_excluded,
                signs.as_ref(),
                branch,
                panel.searched().unwrap_or_default(),
                levels,
                &s.tool_windows.marks,
                window == options::PROJECT
                    && element
                        .path
                        .as_deref()
                        .is_some_and(|path| s.tool_windows.has_errors(path)),
                look,
            );
            // A file is moved by dragging it (N17, docs/decisions/0187).
            let path = element.path.as_deref();
            // The color of its scope (U50), but not over what is outside of the project.
            let outside = statuses::outside(statuses.as_deref(), path, element.is_directory());
            let color = path.filter(|_| outside.is_none());
            let color = color.and_then(|path| scopes::background(s, path, element.is_directory()));
            let row = match color {
                Some(color) => row.fill(color),
                None => row,
            };
            let of = dragged::Row {
                window,
                id: &element.id,
                path,
                is_directory: element.is_directory(),
                count: elements.count_with(index),
            };
            dragged::row(s, &of, row)
        }
        Some(RowView::Loading { depth }) => {
            let words = t!("tool_windows.loading").into_owned();
            base().role("status").label(words.clone()).child(
                plate(depth)
                    .pl(PADDING + levels.indent * depth as f32 + CHEVRON_PLACE)
                    .child(text(words).color(look.muted())),
            )
        }
        Some(RowView::Failed { depth, reason }) => {
            base().role("alert").label(reason.to_string()).child(
                plate(depth)
                    .pl(PADDING + levels.indent * depth as f32 + CHEVRON_PLACE)
                    .child(
                        text(reason.to_string())
                            .key(failed_key(window, index))
                            .help_when_truncated(reason.to_string())
                            .color(look.color(error_role()))
                            .truncate(),
                    ),
            )
        }
        Some(RowView::Empty) | None => base(),
    }
}

/// The key of the words of a level that did not come, by the place of their row.
pub fn failed_key(window: &str, index: usize) -> String {
    format!("tool-window-failed-{window}-{index}")
}

/// The row of an element: across the window, the plate in it with a margin on each side (UI-14).
#[allow(clippy::too_many_arguments)]
fn element_row(
    window: &str,
    is_tree: bool,
    element: &Element,
    icon: Option<&icons::Shown>,
    depth: usize,
    expanded: bool,
    selected: bool,
    has_focus: bool,
    statuses: Option<&Statuses>,
    cut: Option<&str>,
    is_excluded: bool,
    signs: Option<&Signs>,
    branch: Option<&str>,
    searched: &str,
    levels: options::Levels,
    marks: &Marks,
    has_errors: bool,
    look: &Look,
) -> El {
    let key = row_key(window, &element.id);
    let measures = look.measures();
    let path = element.path.as_deref();
    let state = statuses::state(statuses, path).or(signs.and_then(|signs| signs.change));
    let outside = statuses::outside(statuses, path, element.is_directory());
    let is_left_out = |path: &str| marks.is_excluded(path, element.is_directory());
    let outside = outside.or_else(|| path.is_some_and(is_left_out).then_some(Outside::Excluded));
    let mark = path.filter(|_| element.is_directory());
    let mark = mark.and_then(|path| marks.of(path)).map(Mark::words);
    let is_cut = cut.is_some_and(|cut| cut.lines().any(|cut| path == Some(cut)));
    let mut plate = row()
        .key(format!("{key}/{PLATE_ID}"))
        .w_full()
        .h_full()
        .min_w(0.)
        .center_y()
        .radius(PLATE_RADIUS)
        .pl(PADDING + levels.indent * depth as f32)
        .pr(PADDING);
    plate = match selected {
        true if has_focus => plate.fill(look.selected_row()),
        true => plate.fill(look.selected_row().alpha(WITHOUT_FOCUS)),
        false => plate.hover(look.hover()),
    };
    if is_tree {
        // From under the arrow of each directory above it (U7).
        let above = if levels.has_guides { depth } else { 0 };
        let guides = (0..above).map(|level| {
            let x = PADDING + levels.indent * level as f32 + CHEVRON_PLACE / 2.;
            let guide = el().absolute(x, 0.).w(1.).h(measures.row);
            guide
                .fill(look.border())
                .key(format!("{key}/guide-{level}"))
        });
        plate = plate.children(guides);
        let mut place = row().w(CHEVRON_PLACE).h_full().center_y();
        if element.expandable {
            let window = window.to_owned();
            let id = element.id.to_string();
            place = place.child(
                icons::chevron(expanded)
                    .element(look.dark, CHEVRON_SIZE, None)
                    .key(format!("{key}/chevron"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        on_chevron(s, &window, &id, tx);
                    }),
            );
        }
        plate = plate.child(place);
    }
    // A check box before the icon (`tree-node.check`).
    if let Some(checked) = element.check {
        let window = window.to_owned();
        let id = element.id.to_string();
        plate = plate.child(
            check_box(checked, look)
                .key(format!("{key}/check"))
                .label(element.label.to_string())
                .mr(ICON_GAP)
                .on_press(move |s: &mut State, tx: &mut Tx| on_check(s, &window, &id, tx)),
        );
    }
    // Busy: the mark in place of the icon (`tree-node.busy`).
    if element.busy {
        plate = plate.child(busy_mark(look).key(format!("{key}/{BUSY_ID}")).mr(ICON_GAP));
    } else if let Some(icon) = icon {
        plate = plate.child(
            icon.element(look.dark, ICON_SIZE, None)
                .key(format!("{key}/{ROW_ICON_ID}"))
                .mr(ICON_GAP),
        );
    }
    if let Some(signs) = signs {
        let lock = signs.lock(look, format!("{key}/lock"));
        plate = plate.children(lock.map(|lock| lock.mr(ICON_GAP)));
    }
    // The label keeps its width up to the whole row, the gray text gets what is left.
    let mut label = label_of(element, searched, look)
        .key(format!("{key}/label"))
        // Under the pointer a text that is cut off is whole.
        .help_when_truncated(element.label.to_string())
        .truncate()
        .max_w_full();
    if let Some(state) = state {
        label = label.color(statuses::color(state, look));
    }
    // Nothing is done with it (N33).
    if is_excluded {
        label = label.strike(0, element.label.len(), None);
    }
    if has_errors {
        label = errors::marked(label, element.label.len(), look);
    }
    // The node of the root of the project (UI-13): its path is the empty one.
    if path == Some("") {
        label = label.font(TextStyle::new(TEXT_SIZE, 700.));
    }
    plate = plate.child(label);
    let library = (outside == Some(Outside::LibraryRoot))
        .then(|| t!("tool_windows.library_root").into_owned());
    // What the directory is, after its name.
    let kind = library.or(mark).or_else(|| branch.map(str::to_owned));
    if let Some(words) = &kind {
        plate = plate.child(
            text(words.clone())
                .key(format!("{key}/{KIND_ID}"))
                .help_when_truncated(words.clone())
                .color(look.muted())
                .ml(8.)
                .truncate()
                .shrink_by(KIND_SHRINKS),
        );
    }
    if let Some(detail) = &element.detail {
        plate = plate.child(
            text(detail.to_string())
                .key(format!("{key}/{DETAIL_ID}"))
                .help_when_truncated(detail.to_string())
                .color(look.muted())
                .ml(8.)
                .max_w(DETAIL_WIDTH)
                .truncate()
                // It gives up its width before the label does (`NAME_SHRINKS_FIRST` of `main`).
                .shrink_by(DETAIL_SHRINKS_FIRST),
        );
    }
    let mut row = row()
        .key(key)
        .role(if is_tree { "treeitem" } else { "listitem" })
        .label(element.label.to_string())
        .says_selected(selected)
        .w_full()
        .h(measures.row)
        .px(PLATE_MARGIN);
    if is_tree {
        row = row.level(depth as u32 + 1);
    }
    if element.expandable {
        row = row.expanded(expanded);
    }
    // What the color and the mark say, for whoever does not see them (GIT-1).
    let excluded = is_excluded.then(|| t!("find_window.is_excluded").into_owned());
    let description = description(state, has_errors, element.busy, kind, is_cut);
    if let Some(description) = description.or(excluded) {
        row = row.description(description);
    }
    // Cut and not pasted yet (UI-23): muted until Paste moves it.
    if is_cut || is_excluded {
        row = row.opacity(CUT_OPACITY);
    }
    // Under the plate, across the row (UI-19).
    if outside.is_some() {
        row = row.fill(statuses::outside_background(look));
    }
    if let Some(signs) = signs {
        row = signs.told(row);
    }
    let press_window = window.to_owned();
    let press_id = element.id.to_string();
    let menu_window = window.to_owned();
    let menu_id = element.id.to_string();
    row.child(plate)
        .on_press(move |s: &mut State, tx: &mut Tx| on_press(s, &press_window, &press_id, tx))
        // The menu of the window for this row (UI-23).
        .on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
            super::menu::open(s, &menu_window, Some(&menu_id), (press.x, press.y), tx);
        })
}

/// A check box of a row or of a cell of a table: a square with the mark when it is checked.
pub(crate) fn check_box(checked: bool, look: &Look) -> El {
    let mut square = row()
        .role("checkbox")
        .says_checked(checked)
        .size(14., 14.)
        .radius(3.)
        .center()
        .border(
            1.,
            if checked {
                look.accent()
            } else {
                // The line between two parts of a window is too faint for an empty box.
                look.field_border()
            },
        );
    if checked {
        square = square.fill(look.accent()).child(
            text("✓")
                .font(TextStyle::new(10., 700.))
                .color(look.on_accent()),
        );
    }
    square
}

/// The mark of a node that is busy, in place of its icon: a ring that turns.
fn busy_mark(look: &Look) -> El {
    el().size(ICON_SIZE - 4., ICON_SIZE - 4.)
        .mx(2.)
        .my(2.)
        .radius(ICON_SIZE)
        .border(2., look.accent())
        .role("status")
        .label(t!("tool_windows.busy").into_owned())
}

/// The label of an element with its matches in bold, in the color of links, and with what is searched by typing on the
/// ground of the matches of the editor (U6).
fn label_of(element: &Element, searched: &str, look: &Look) -> El {
    let label = text(element.label.to_string()).color(look.panel_text());
    let found = speed_search::found(searched, &element.label).unwrap_or_default();
    if element.matches.is_empty() && found.is_empty() {
        return label;
    }
    let link = look.color(ColorRole::Link);
    let matches = element.matches.iter();
    let matches = matches.map(|range| Span::new(range.start, range.end).bold().color(link));
    let ground = look.color(ColorRole::Warning).alpha(FOUND);
    let found = found.iter();
    let found = found.map(|range| Span::new(range.start, range.end).bg(ground, 0.));
    label.spans(matches.chain(found).collect::<Vec<Span>>())
}

/// What a screen reader says after the label of a row: its status in version control, that it is busy.
fn description(
    state: Option<webcyclone_core::api::vcs::FileState>,
    has_errors: bool,
    busy: bool,
    kind: Option<String>,
    is_cut: bool,
) -> Option<String> {
    let status = state.map(statuses::name);
    let errors = has_errors.then(|| t!("tool_windows.has_errors").into_owned());
    let busy = busy.then(|| t!("tool_windows.busy").into_owned());
    let cut = is_cut.then(|| t!("tool_windows.cut").into_owned());
    let parts: Vec<String> = status
        .into_iter()
        .chain(errors)
        .chain(kind)
        .chain(busy)
        .chain(cut)
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The lines of a text: only the ones in sight are built.
fn text_lines(panel: &Panel, text_of: &Text, look: &Look) -> El {
    let window = panel.id().to_owned();
    let keys_of = window.clone();
    let lines_of = window.clone();
    let mono = TextStyle::new(TEXT_SIZE, 400.).mono();
    let color = look.panel_text();
    let viewport = col()
        .key(rows_key(&window))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .py(PADDING / 2.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key(format!("{}-lines", rows_key(&window)))
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    text_of.lines.len(),
                    look.measures().row * 0.75,
                    move |_: &State, index| Cow::Owned(format!("{keys_of}-line-{index}")),
                    move |s: &State, index| {
                        let line = s
                            .tool_windows
                            .panel(&lines_of)
                            .and_then(|panel| match &panel.content {
                                Content::Text(load) => load.ready()?.lines.get(index).cloned(),
                                _ => None,
                            })
                            .unwrap_or_default();
                        text(line.to_string())
                            .role("paragraph")
                            .label(line.to_string())
                            .font(mono)
                            .color(color)
                            .px(PADDING)
                    },
                )
                // The keys are the places of the lines: the same for as many lines.
                .virtual_rows_version(text_of.lines.len()),
        );
    scroll_bars::down(viewport, look)
}

/// Whether a person can select several rows of the window (U10): something in its menu is for all of them.
fn selects_several(s: &State, window: &str) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let registry = project.runner.catalog().registry();
    let menu = Menu::ToolWindow(window.to_owned());
    let mut items = registry.all::<MenuItem>().into_iter();
    items.any(|item| {
        let command = registry.find::<Command>(&item.value.command);
        item.value.menu == menu && command.is_some_and(|command| takes_elements(&command.value))
    })
}

/// A press on a row: the row is selected, the focus comes into the window; the second press of a double click activates
/// it. With ⌘ (Ctrl on Windows and Linux) the row joins the selected ones or leaves them, with ⇧ everything up to it is
/// selected (U10). The rows may have changed since they were drawn, so the element is found by its id.
fn on_press(s: &mut State, window: &str, id: &str, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let clicks = tx.press_clicks();
    let mods = tx.mods();
    let is_also = match cfg!(target_os = "macos") {
        true => mods.cmd,
        false => mods.ctrl,
    };
    let is_several = (is_also || mods.shift) && selects_several(s, window);
    let at_once = |is_directory| options::opens_on_click(s, window, is_directory);
    let at_once = (at_once(true), at_once(false));
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    let Some(panel) = tool_windows.panels.get_mut(window) else {
        return;
    };
    let Content::Elements(elements) = &panel.content else {
        return;
    };
    let Some(row) = elements.row_of(id) else {
        return;
    };
    let is_directory = elements.element_at(row).is_some_and(|it| it.is_directory());
    let opens_at = match is_directory {
        true if at_once.0 => 1,
        false if at_once.1 => 1,
        _ => 2,
    };
    panel.close_search();
    panel.act(&requester, |elements| match is_several {
        true if mods.shift => elements.select_up_to(row),
        true => elements.select_also(row),
        false => elements.select(row),
    });
    panel.reveal = false;
    // The second press of a double click does not do again what the first one did (U7).
    if clicks == opens_at && !is_several {
        panel.activate(row, &requester);
    }
}

fn on_chevron(s: &mut State, window: &str, id: &str, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    if let Some(panel) = tool_windows.panels.get_mut(window) {
        panel.act(&requester, |elements| {
            let row = elements.row_of(id)?;
            elements.toggle(row)
        });
        panel.reveal = false;
    }
}

/// Expands a directory that something is dragged over (U11); `false`: it is expanded already.
pub(crate) fn expand(s: &mut State, window: &str, id: &str) -> bool {
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return false;
    };
    let Some(panel) = tool_windows.panels.get_mut(window) else {
        return false;
    };
    let Content::Elements(elements) = &panel.content else {
        return false;
    };
    let row = elements.row_of(id).filter(|row| {
        let shown = elements.row(*row);
        matches!(
            shown,
            Some(RowView::Element {
                expanded: false,
                ..
            })
        )
    });
    let Some(row) = row else {
        return false;
    };
    panel.act(&requester, |elements| elements.expand(row));
    // The row under the pointer stays there.
    panel.reveal = false;
    true
}

/// A press on a check box selects its element, as a press on the element does, and checks or clears it.
fn on_check(s: &mut State, window: &str, id: &str, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    if let Some(panel) = tool_windows.panels.get_mut(window) {
        panel.act(&requester, |elements| elements.select(elements.row_of(id)?));
        panel.act(&requester, |elements| {
            elements.toggle_check(elements.row_of(id)?)
        });
    }
}

/// The keys of a window with the focus: the arrows move the selection, Left and Right collapse and expand, Enter
/// activates, Page Up, Page Down, Home and End go by pages and to the ends, Space checks (UI-2); ⇧↑ and ⇧↓ select several
/// rows (U10); what is typed is looked for in the rows (U6). A native view and a form take their keys themselves; a key
/// with a modifier goes on to the keymap (R4), Shift+Enter too: Open in Right Split of the window Project (E26).
fn on_key(s: &mut State, window: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo {
        return false;
    }
    if super::menu::on_key(s, window, event, tx) {
        return true;
    }
    // Behind an open menu nothing is typed.
    if s.tool_windows.menu.is_some() && matches!(event.key, Key::Text(_)) {
        return true;
    }
    if event.mods.shift && matches!(event.key, Key::Enter) {
        return false;
    }
    // Not of what is inside the window, such as the code beside the list.
    let is_here = tx.focused() == Some(content_key(window).as_str());
    let is_several =
        event.mods.shift && matches!(event.key, Key::Up | Key::Down) && selects_several(s, window);
    let in_sight = s
        .tool_windows
        .panel(window)
        .map_or(PAGE_BEFORE_LAYOUT, |panel| {
            rows_in_sight(panel, s.look.measures().row)
        }) as isize;
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return false;
    };
    let Some(panel) = tool_windows.panels.get_mut(window) else {
        return false;
    };
    let key = &event.key;
    if is_here && !is_several && panel.search_key(key, &requester) {
        return true;
    }
    if matches!(key, Key::Text(text) if text == " ") {
        return panel.toggle_check(&requester);
    }
    match &panel.content {
        Content::Elements(_) => {
            let act: fn(&mut super::elements::Elements, isize) -> _ = match key {
                Key::Up if is_several => |elements, _| elements.select_up_to_next(false),
                Key::Down if is_several => |elements, _| elements.select_up_to_next(true),
                Key::Up => |elements, _| elements.select_previous(),
                Key::Down => |elements, _| elements.select_next(),
                Key::Left => |elements, _| elements.collapse_selected(),
                Key::Right => |elements, _| elements.expand_selected(),
                Key::PageUp => |elements, rows| elements.select_by(-rows),
                Key::PageDown => |elements, rows| elements.select_by(rows),
                Key::Home => |elements, _| elements.select_first(),
                Key::End => |elements, _| elements.select_last(),
                Key::Enter => return panel.confirm(&requester),
                _ => return false,
            };
            panel.act(&requester, |elements| act(elements, in_sight));
            true
        }
        Content::Table(_) => {
            let rows = in_sight as i64;
            let act: fn(&mut super::table::Table, i64) -> _ = match key {
                Key::Up => |table, _| table.select_by(-1),
                Key::Down => |table, _| table.select_by(1),
                Key::PageUp => |table, rows| table.select_by(-rows),
                Key::PageDown => |table, rows| table.select_by(rows),
                Key::Home => |table, _| table.select_first(),
                Key::End => |table, _| table.select_last(),
                Key::Enter => return panel.confirm(&requester),
                _ => return false,
            };
            panel.act_table(&requester, |table| act(table, rows));
            true
        }
        Content::Text(_) | Content::Form(_) | Content::Native(_) => false,
    }
}

/// How many rows a page goes: the rows the list shows, less one, at least one.
fn rows_in_sight(panel: &Panel, row_height: f32) -> usize {
    let shown = panel
        .viewport
        .map(|position| (position.viewport[1] / row_height).floor() as usize);
    shown.unwrap_or(PAGE_BEFORE_LAYOUT).saturating_sub(1).max(1)
}

/// The selected row of a window that moved is scrolled into sight (a key, a selection of the plugin, a row that came).
/// `shown` are the tool windows of the window of `tx`.
pub(super) fn reveal(s: &mut State, shown: &[String], tx: &mut Tx) -> bool {
    let row_height = s.look.measures().row;
    let tool_windows = &mut s.tool_windows;
    let mut changed = false;
    for (id, panel) in &mut tool_windows.panels {
        if !panel.reveal || !panel.displayed || !shown.contains(id) {
            continue;
        }
        let row = match &mut panel.content {
            Content::Elements(elements) => elements.selected_row(),
            Content::Table(state) => {
                let row = state.table.take_reveal().map(|row| row as usize);
                table_view::show_rows_in_sight(state, panel.viewport, row_height);
                row
            }
            _ => None,
        };
        let Some(row) = row else {
            continue;
        };
        // The row may move when the levels above come again, and a row that has just come is not laid out yet: the window
        // goes on until the row is there and in sight. A window lower than a row shows what it can.
        let is_fresh = match &panel.content {
            Content::Elements(elements) => elements.is_selection_fresh(),
            _ => true,
        };
        let mut is_in_sight = matches!(panel.content, Content::Table(_));
        if let Some(position) = panel.viewport {
            let top = row as f32 * row_height;
            let bottom = top + row_height;
            let (offset, height) = (position.offset[1], position.viewport[1]);
            if top < offset - 0.5 {
                tx.scroll_to_y(rows_key(id), top);
            } else if bottom > offset + height + 0.5 && height >= row_height {
                tx.scroll_to_y(rows_key(id), bottom - height);
            } else {
                is_in_sight = true;
            }
        }
        panel.reveal = !(is_fresh && is_in_sight);
        changed = true;
    }
    changed
}

impl ToolWindows {
    /// The row of the selection in a window, for the tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn selected_row(&self, window: &str) -> Option<usize> {
        let panel = self.panel(window)?;
        match &panel.content {
            Content::Elements(elements) => elements.selected_row(),
            Content::Table(state) => Some(state.table.selected()? as usize),
            _ => None,
        }
    }

    /// The rows of a tree or a list as their labels, for the tests: indented by their depth, loading and failed rows
    /// as what they say.
    #[cfg(any(test, feature = "testing"))]
    pub fn rows(&self, window: &str) -> Vec<String> {
        let Some(Content::Elements(elements)) = self.panel(window).map(|panel| &panel.content)
        else {
            return Vec::new();
        };
        (0..elements.row_count())
            .filter_map(|index| {
                Some(match elements.row(index)? {
                    RowView::Element { element, depth, .. } => {
                        format!("{}{}", "  ".repeat(depth), element.label)
                    }
                    RowView::Loading { depth } => format!("{}…", "  ".repeat(depth)),
                    RowView::Failed { depth, reason } => {
                        format!("{}! {reason}", "  ".repeat(depth))
                    }
                    RowView::Empty => String::new(),
                })
            })
            .collect()
    }

    /// The id of the selected element of a window, for the tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn selected_element(&self, window: &str) -> Option<String> {
        self.panel(window)?.selected_element()
    }

    /// What is typed to find a row of a window, while it is (U6).
    pub fn searched(&self, window: &str) -> Option<&str> {
        self.panel(window)?.searched()
    }

    /// The paths of a row of a window, and of the others when it is one of several selected (U11).
    pub(crate) fn dragged_with(&self, window: &str, id: &str) -> Vec<(String, bool)> {
        let panel = self.panel(window);
        let content = panel.map(|panel| &panel.content);
        let Some(Content::Elements(elements)) = content else {
            return Vec::new();
        };
        let row = elements.row_of(id);
        row.map(|row| elements.paths_with(row)).unwrap_or_default()
    }

    /// The ids of the selected nodes of a window when there are several (U10).
    pub fn several_selected(&self, window: &str) -> Vec<String> {
        let panel = self.panel(window);
        panel.map(Panel::several_selected).unwrap_or_default()
    }

    /// Whether a window has the content of its plugin, for the tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn has_content(&self, window: &str) -> bool {
        self.panel(window).is_some_and(Panel::has_content)
    }
}

/// The plate of a row with a content of `ContentKind::Tree`, for `--tree` dumps of the scenes.
#[allow(dead_code)]
fn is_tree(kind: &ContentKind) -> bool {
    *kind == ContentKind::Tree
}
