//! What the settings window shows and what its fields do.

use std::collections::HashMap;

use gpui_kit::{
    Anchor, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TestSupportExt as _, Window,
    base::actions::Confirm,
    component::{
        ActiveTheme as _, Selectable as _, Sizable as _, Theme,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState},
        kbd::Kbd,
        menu::{DropdownMenu as _, PopupMenuItem},
        switch::Switch,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    Change, ContextKeys, ExtensionPoint, SettingsLayer, SettingsSeverity, SettingsStore,
    api::{
        errors::ApiError,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::{
    KEYMAP_CONFLICTS_ID, KEYMAP_ROW_ID, KEYMAP_SEARCH_ID, SETTING_FIELD_ID, SETTING_ID,
    SETTING_RESET_ID, SETTINGS_PAGE_ID, SETTINGS_PAGES_ID, SETTINGS_PROBLEM_ID, SETTINGS_SEARCH_ID,
    SETTINGS_WINDOW_ID, SettingsWindowServices,
    fields::{shown, text_of, value_of},
    keymap_page::{self, KeymapRow},
};
use crate::{
    commands::{self, keystrokes},
    plugin::{OPEN_KEYMAP_FILE, OPEN_SETTINGS_FILE},
};

/// The height of the content of the window.
const HEIGHT: f32 = 600.;
const SIDEBAR_WIDTH: f32 = 220.;
/// The columns of the keymap page after the action.
const SHORTCUT_WIDTH: f32 = 140.;
const CONTEXT_WIDTH: f32 = 160.;
const SOURCE_WIDTH: f32 = 130.;

/// A page of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Keymap,
    /// The settings of a plugin, by its id.
    Plugin(String),
}

/// The settings window: a dialog over the main window.
pub struct SettingsView {
    services: SettingsWindowServices,
    page: Page,
    search: Entity<InputState>,
    keymap_search: Entity<InputState>,
    /// The list of pages: Tab goes there, the arrows go through it, Enter goes into the page.
    pages_focus: FocusHandle,
    /// The keymap page shows only the bindings with something wrong.
    problems_only: bool,
    /// The text fields of the settings, by key, made when they are drawn first.
    fields: HashMap<String, Field>,
    /// Why the last change of a setting did not work, by key.
    errors: HashMap<String, String>,
    /// What is wrong with the settings files, as of the last change: a file may be long.
    problems: Vec<ApiError>,
    _followers: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

struct Field {
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// A setting as a row shows it.
#[derive(Clone, Debug)]
pub(super) struct SettingRow {
    pub(super) key: String,
    pub(super) plugin: String,
    /// The name of the plugin.
    pub(super) section: String,
    pub(super) description: String,
    pub(super) kind: ValueKind,
    pub(super) default: Value,
    pub(super) value: Value,
    /// The layer that gives the value; `None` is the default.
    pub(super) origin: Option<SettingsLayer>,
    /// The values it may have, with their names.
    pub(super) choices: Vec<(Value, String)>,
}

impl SettingRow {
    /// Whether the query names it: by the name of its plugin, its description or its key. Every word of
    /// the query, in any order.
    pub(super) fn matches(&self, query: &str) -> bool {
        let text = format!("{} {} {}", self.section, self.description, self.key).to_lowercase();
        let words = query.to_lowercase();
        words.split_whitespace().all(|word| text.contains(word))
    }

    /// The layer a change goes to: the one that gives the value now, so that the change is seen.
    fn layer(&self) -> SettingsLayer {
        self.origin.unwrap_or(SettingsLayer::User)
    }
}

impl SettingsView {
    pub(crate) fn new(
        services: SettingsWindowServices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("settings_window.search_placeholder"))
        });
        let keymap_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("settings_window.keymap.search_placeholder"))
        });
        let refresh_on_change = |cx: &mut Context<Self>, input: &Entity<InputState>| {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let subscriptions = vec![
            refresh_on_change(cx, &search),
            refresh_on_change(cx, &keymap_search),
        ];
        // Before the first look at them, so that nothing is missed.
        let followers = vec![
            Self::follow_registry(&services, window, cx),
            Self::follow_settings(&services, window, cx),
            Self::follow_files(&services, window, cx),
            Self::follow_keymap(&services, window, cx),
        ];
        // The settings of the first plugin, else the keymap.
        let pages = Self::pages_of(&services).into_iter();
        let mut pages = pages.map(|(page, _)| page);
        let page = pages.find(|page| *page != Page::Keymap);
        let page = page.unwrap_or(Page::Keymap);
        let problems = problems_of(&services.settings);
        Self {
            services,
            page,
            search,
            keymap_search,
            pages_focus: cx.focus_handle().tab_stop(true),
            problems_only: false,
            fields: HashMap::new(),
            errors: HashMap::new(),
            problems,
            _followers: followers,
            _subscriptions: subscriptions,
        }
    }

    fn follow_registry(
        services: &SettingsWindowServices,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.registry.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let mut is_ours = concerns_window(&change);
                // A plugin comes with many contributions.
                while let Some(change) = changes.try_next() {
                    is_ours |= concerns_window(&change);
                }
                if is_ours && this.update_in(cx, Self::refresh).is_err() {
                    return;
                }
            }
        })
    }

    fn follow_settings(
        services: &SettingsWindowServices,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.settings.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while changes.next().await.is_some() {
                while changes.try_next().is_some() {}
                if this.update_in(cx, Self::refresh).is_err() {
                    return;
                }
            }
        })
    }

    /// What is wrong with the files may change while no value does.
    fn follow_files(
        services: &SettingsWindowServices,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.settings.subscribe_files();
        cx.spawn_in(window, async move |this, cx| {
            while changes.next().await.is_some() {
                if this.update_in(cx, Self::refresh).is_err() {
                    return;
                }
            }
        })
    }

    fn follow_keymap(
        services: &SettingsWindowServices,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.keymap.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while changes.next().await.is_some() {
                if this.update_in(cx, Self::refresh).is_err() {
                    return;
                }
            }
        })
    }

    /// Something changed outside: the fields that are not being edited show the values again.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.setting_rows();
        for row in &rows {
            let Some(field) = self.fields.get(&row.key) else {
                continue;
            };
            let input = field.input.clone();
            let is_edited = input.read(cx).focus_handle(cx).is_focused(window);
            let text = text_of(&row.value);
            if !is_edited && input.read(cx).value() != text {
                input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
        }
        let known: Vec<_> = rows.iter().map(|row| row.key.clone()).collect();
        self.fields.retain(|key, _| known.contains(key));
        self.problems = problems_of(&self.services.settings);
        cx.notify();
    }

    /// The page that is shown.
    pub fn page(&self) -> &Page {
        &self.page
    }

    /// Shows a page.
    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    /// The page before or after the one that is shown (`step` -1 or 1), at the ends the same one.
    fn show_beside(&mut self, step: isize, cx: &mut Context<Self>) {
        let pages = self.pages();
        let at = pages.iter().position(|(page, _)| *page == self.page);
        let at = at.unwrap_or(0) as isize + step;
        let at = at.clamp(0, pages.len() as isize - 1) as usize;
        if let Some((page, _)) = pages.into_iter().nth(at) {
            self.show(page, cx);
        }
    }

    /// Enter in the list of pages: the focus goes into the page, to the search of the keymap or to the
    /// field of the first setting.
    fn enter_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match &self.page {
            Page::Keymap => Some(self.keymap_search.read(cx).focus_handle(cx)),
            Page::Plugin(plugin) => {
                let rows = self.setting_rows().into_iter();
                let mut keys = rows.filter(|row| row.plugin == *plugin).map(|row| row.key);
                let field = keys.find_map(|key| self.fields.get(&key));
                field.map(|field| field.input.read(cx).focus_handle(cx))
            }
        };
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
    }

    /// The rows of the keymap that the search of the window finds: by the action or by the keys.
    fn keymap_rows_for(&self, query: &str) -> Vec<KeymapRow> {
        let keymap = self.services.keymap.keymap();
        let catalog = self.services.runner.catalog();
        let registry = &self.services.registry;
        let locale = rust_i18n::locale();
        let name = |plugin: &str| {
            registry
                .plugin_name(plugin, &locale)
                .unwrap_or(plugin.into())
        };
        let mut rows = keymap_page::rows(&keymap, catalog, name, &locale);
        rows.retain(|row| row.keys.is_some() && row.matches(query));
        rows
    }

    /// The pages: the keymap, then the plugins with settings in the order they came, with their names.
    pub fn pages(&self) -> Vec<(Page, String)> {
        Self::pages_of(&self.services)
    }

    fn pages_of(services: &SettingsWindowServices) -> Vec<(Page, String)> {
        let locale = rust_i18n::locale();
        let mut pages = Vec::new();
        for entry in services.registry.all::<Setting>() {
            let plugin = entry.plugin.to_string();
            if pages
                .iter()
                .any(|(page, _)| *page == Page::Plugin(plugin.clone()))
            {
                continue;
            }
            let name = services.registry.plugin_name(&plugin, &locale);
            pages.push((Page::Plugin(plugin.clone()), name.unwrap_or(plugin)));
        }
        let keymap = (
            Page::Keymap,
            t!("settings_window.keymap.title").into_owned(),
        );
        std::iter::once(keymap).chain(pages).collect()
    }

    /// All settings, in the order they came.
    pub(super) fn setting_rows(&self) -> Vec<SettingRow> {
        let services = &self.services;
        let registry = &services.registry;
        let locale = rust_i18n::locale();
        let settings = registry.all::<Setting>().into_iter();
        let rows = settings.filter_map(|entry| {
            let plugin = entry.plugin.to_string();
            let setting = &entry.value;
            let value = services.settings.get(setting.key.clone()).ok()?;
            let choices = setting.choices.iter().map(|choice| {
                let title = registry.text(&plugin, &choice.title_key, &locale);
                (choice.value.clone(), title)
            });
            Some(SettingRow {
                key: setting.key.clone(),
                section: registry
                    .plugin_name(&plugin, &locale)
                    .unwrap_or(plugin.clone()),
                description: registry.text(&plugin, &setting.description_key, &locale),
                kind: setting.kind,
                default: setting.default.clone(),
                value,
                origin: services.settings.origin(&setting.key).ok().flatten(),
                choices: choices.collect(),
                plugin,
            })
        });
        rows.collect()
    }

    /// The query of the search of settings.
    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// The rows of the keymap page that are shown.
    pub(super) fn keymap_rows(&self, cx: &App) -> Vec<KeymapRow> {
        let keymap = self.services.keymap.keymap();
        let catalog = self.services.runner.catalog();
        let registry = &self.services.registry;
        let locale = rust_i18n::locale();
        let name = |plugin: &str| {
            registry
                .plugin_name(plugin, &locale)
                .unwrap_or(plugin.into())
        };
        let query = self.keymap_search.read(cx).value();
        let mut rows = keymap_page::rows(&keymap, catalog, name, &locale);
        rows.retain(|row| row.matches(&query) && (!self.problems_only || row.has_issues()));
        rows
    }

    /// Writes a value that the user gave; a value that does not fit is named in the row.
    fn change(&mut self, row: &SettingRow, value: Value, cx: &mut Context<Self>) {
        let call = self.services.settings.set(row.layer(), &row.key, value);
        self.finish(&row.key, call, cx);
    }

    fn reset(&mut self, row: &SettingRow, cx: &mut Context<Self>) {
        let Some(layer) = row.origin else {
            return;
        };
        let call = self.services.settings.reset(layer, &row.key);
        self.finish(&row.key, call, cx);
    }

    /// The value has an effect at once; when it cannot be written, the row says why.
    fn finish(
        &mut self,
        key: &str,
        call: Result<webcyclone_core::Call<()>, ApiError>,
        cx: &mut Context<Self>,
    ) {
        self.errors.remove(key);
        let call = match call {
            Ok(call) => call,
            Err(error) => {
                self.errors.insert(key.to_owned(), error.message);
                cx.notify();
                return;
            }
        };
        let key = key.to_owned();
        cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                let _ = this.update(cx, |this, cx| {
                    this.errors.insert(key, row_error(error));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// The text of a field has been edited: Enter or a move of the focus elsewhere.
    fn commit(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(row) = self.setting_rows().into_iter().find(|row| row.key == key) else {
            return;
        };
        let Some(field) = self.fields.get(key) else {
            return;
        };
        let text = field.input.read(cx).value();
        if text == text_of(&row.value) {
            self.errors.remove(key);
            cx.notify();
            return;
        }
        match value_of(row.kind, &text) {
            Ok(value) => self.change(&row, value, cx),
            Err(error) => {
                self.errors.insert(key.to_owned(), error);
                cx.notify();
            }
        }
    }

    fn field_input(
        &mut self,
        row: &SettingRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(field) = self.fields.get(&row.key) {
            return field.input.clone();
        }
        let text = text_of(&row.value);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        let key = row.key.clone();
        let subscription = cx.subscribe(&input, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit(&key, cx);
            }
        });
        let field = Field {
            input: input.clone(),
            _subscription: subscription,
        };
        self.fields.insert(row.key.clone(), field);
        input
    }

    // Drawing.

    fn render_sidebar(
        &self,
        query: &str,
        rows: &[SettingRow],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let has_focus = self.pages_focus.is_focused(window);
        let conflicts = self.services.keymap.keymap().conflicts().len();
        let pages = self.pages().into_iter().enumerate();
        let entries = pages.map(|(index, (page, name))| {
            let is_selected = page == self.page;
            let matches = match &page {
                Page::Plugin(plugin) if !query.is_empty() => {
                    let rows = rows.iter().filter(|row| row.plugin == *plugin);
                    Some(rows.filter(|row| row.matches(query)).count())
                }
                Page::Keymap if !query.is_empty() => Some(self.keymap_rows_for(query).len()),
                Page::Plugin(_) | Page::Keymap => None,
            };
            // UI-1: a conflict of the keymap is seen without going to its page.
            let conflicts = (page == Page::Keymap && conflicts > 0).then(|| {
                let text = match conflicts {
                    1 => t!("settings_window.keymap.conflicts_one"),
                    count => t!("settings_window.keymap.conflicts_other", count = count),
                };
                let text = SharedString::from(text);
                div()
                    .id(KEYMAP_CONFLICTS_ID)
                    .test_support()
                    .aria_label(text.clone())
                    .text_xs()
                    .when(!is_selected, |badge| badge.text_color(theme.warning))
                    .child(text)
            });
            let label = match matches {
                Some(count) => format!("{name} ({count})"),
                None => name.clone(),
            };
            let this = cx.weak_entity();
            div()
                .id(ElementId::NamedInteger(
                    SETTINGS_PAGE_ID.into(),
                    index as u64,
                ))
                .test_support()
                .role(Role::Tab)
                .aria_label(name)
                // What it says besides its name: how many match the search.
                .when(matches.is_some(), |entry| {
                    entry.aria_description(label.clone())
                })
                .aria_selected(is_selected)
                .px_2()
                .py_1()
                .rounded(theme.radius)
                .text_size(crate::look::TEXT_SIZE)
                .cursor_pointer()
                .when(is_selected, |entry| {
                    entry.bg(theme.accent).text_color(theme.accent_foreground)
                })
                // Where the keyboard is.
                .when(is_selected && has_focus, |entry| {
                    entry.border_1().border_color(theme.ring)
                })
                .when(matches == Some(0), |entry| {
                    entry.text_color(theme.muted_foreground)
                })
                .on_click(move |_: &ClickEvent, _, cx| {
                    let page = page.clone();
                    let _ = this.update(cx, |this, cx| this.show(page, cx));
                })
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(label)
                .children(conflicts)
        });
        let entries: Vec<_> = entries.collect();
        div()
            .id(SETTINGS_PAGES_ID)
            .test_support()
            .role(Role::TabList)
            .track_focus(&self.pages_focus)
            // UI-6: the arrows go through the pages, Enter goes into the one that is shown.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "up" => this.show_beside(-1, cx),
                    "down" => this.show_beside(1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.enter_page(window, cx);
                cx.stop_propagation();
            }))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .border_r_1()
            .border_color(theme.border)
            .children(entries)
    }

    fn render_settings_page(
        &mut self,
        query: &str,
        rows: Vec<SettingRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let problems = self.problems.clone();
        let shown: Vec<SettingRow> = match (&self.page, query.is_empty()) {
            (_, false) => rows.into_iter().filter(|row| row.matches(query)).collect(),
            (Page::Plugin(plugin), true) => rows
                .into_iter()
                .filter(|row| row.plugin == *plugin)
                .collect(),
            (Page::Keymap, true) => Vec::new(),
        };
        // UI-1, UI-6: the search of the window finds the keys too, by the action and by the keys.
        let keymap_rows = match query.is_empty() {
            true => Vec::new(),
            false => self.keymap_rows_for(query),
        };
        let mut content = div().flex().flex_col().gap_2();
        if !problems.is_empty() {
            content = content.child(problem_list(problems, OPEN_SETTINGS_FILE, &theme));
        }
        if shown.is_empty() && keymap_rows.is_empty() {
            content = content.child(
                div()
                    .text_size(crate::look::TEXT_SIZE)
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(t!("settings_window.nothing"))),
            );
        }
        let mut section = None;
        for row in shown {
            if !query.is_empty() && section.as_ref() != Some(&row.section) {
                section = Some(row.section.clone());
                content = content.child(
                    div()
                        .pt_2()
                        .text_size(crate::look::TEXT_SIZE)
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(row.section.clone()),
                );
            }
            let element = self.render_setting(&row, window, cx);
            content = content.child(element);
        }
        if !keymap_rows.is_empty() {
            content = content.child(
                div()
                    .pt_2()
                    .text_size(crate::look::TEXT_SIZE)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(SharedString::from(t!("settings_window.keymap.title"))),
            );
            let rows = keymap_rows.into_iter().enumerate();
            content = content.children(rows.map(|(index, row)| keymap_row(index, row, &theme)));
        }
        content
    }

    fn render_setting(
        &mut self,
        row: &SettingRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let field = self.render_field(row, window, cx);
        let error = self.errors.get(&row.key).cloned();
        let mark = match row.origin {
            Some(SettingsLayer::User) => Some(t!("settings_window.modified")),
            Some(SettingsLayer::Project) => Some(t!("settings_window.set_by_project")),
            None => None,
        };
        let this = cx.weak_entity();
        let reset_row = row.clone();
        let reset = row.origin.is_some().then(|| {
            Button::new(SETTING_RESET_ID)
                .ghost()
                .small()
                .label(t!("settings_window.reset").to_string())
                .on_click(move |_, _, cx| {
                    let row = reset_row.clone();
                    let _ = this.update(cx, |this, cx| this.reset(&row, cx));
                })
        });
        let default = t!("settings_window.default", value = shown(&row.default));
        div()
            .id(ElementId::Name(format!("{SETTING_ID}:{}", row.key).into()))
            .test_support()
            .role(Role::Group)
            .aria_label(row.key.clone())
            .aria_description(row.description.clone())
            .aria_value(text_of(&row.value))
            .flex()
            .flex_col()
            .gap_1()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(crate::look::TEXT_SIZE)
                                    .child(row.description.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(row.key.clone())
                                    .child(SharedString::from(default))
                                    .when_some(mark, |line, mark| {
                                        line.child(
                                            div()
                                                .text_color(theme.accent_foreground)
                                                .bg(theme.accent)
                                                .px_1()
                                                .rounded(theme.radius)
                                                .child(SharedString::from(mark)),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id(SETTING_FIELD_ID)
                            .test_support()
                            .flex_none()
                            .child(field),
                    )
                    .child(div().w(px(64.)).flex_none().children(reset)),
            )
            .when_some(error, |row, error| {
                row.child(
                    div()
                        .id("setting-error")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_xs()
                        .text_color(theme.danger)
                        .child(error),
                )
            })
    }

    fn render_field(
        &mut self,
        row: &SettingRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let this = cx.weak_entity();
        if !row.choices.is_empty() {
            let current = row.choices.iter().find(|(value, _)| *value == row.value);
            let label = current.map_or_else(|| shown(&row.value), |(_, title)| title.clone());
            let choices = row.choices.clone();
            let changed = row.clone();
            return Button::new("choices")
                .outline()
                .small()
                .label(label)
                .dropdown_caret(true)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    choices.iter().fold(menu, |menu, (value, title)| {
                        let (this, row, value) = (this.clone(), changed.clone(), value.clone());
                        let checked = value == row.value;
                        menu.item(PopupMenuItem::new(title.clone()).checked(checked).on_click(
                            move |_, _, cx| {
                                let (row, value) = (row.clone(), value.clone());
                                let _ = this.update(cx, |this, cx| this.change(&row, value, cx));
                            },
                        ))
                    })
                })
                .into_any_element();
        }
        if let Value::Boolean(checked) = row.value {
            let changed = row.clone();
            return Switch::new("switch")
                .checked(checked)
                .on_click(move |checked: &bool, _, cx| {
                    let (row, value) = (changed.clone(), Value::from(*checked));
                    let _ = this.update(cx, |this, cx| this.change(&row, value, cx));
                })
                .into_any_element();
        }
        let input = self.field_input(row, window, cx);
        Input::new(&input).small().w(px(240.)).into_any_element()
    }

    fn render_keymap_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let keymap = self.services.keymap.keymap();
        let problems = keymap.problems().to_vec();
        let rows = self.keymap_rows(cx);
        let this = cx.weak_entity();
        let toolbar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id(KEYMAP_SEARCH_ID)
                    .test_support()
                    .w(px(320.))
                    .child(Input::new(&self.keymap_search).small().cleanable(true)),
            )
            .child(
                Button::new("problems-only")
                    .small()
                    .outline()
                    .selected(self.problems_only)
                    .label(t!("settings_window.keymap.problems_only").to_string())
                    .on_click({
                        let this = this.clone();
                        move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.problems_only = !this.problems_only;
                                cx.notify();
                            });
                        }
                    }),
            )
            .child(div().flex_1())
            .child(open_button(
                OPEN_KEYMAP_FILE,
                t!("settings_window.open_keymap_file").into(),
            ));
        let header = div()
            .flex()
            .gap_3()
            .px_2()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .flex_1()
                    .child(SharedString::from(t!("settings_window.keymap.action"))),
            )
            .child(
                div()
                    .w(px(SHORTCUT_WIDTH))
                    .child(SharedString::from(t!("settings_window.keymap.shortcut"))),
            )
            .child(
                div()
                    .w(px(CONTEXT_WIDTH))
                    .child(SharedString::from(t!("settings_window.keymap.context"))),
            )
            .child(
                div()
                    .w(px(SOURCE_WIDTH))
                    .child(SharedString::from(t!("settings_window.keymap.source"))),
            );
        let rows = rows.into_iter().enumerate();
        let rows: Vec<_> = rows
            .map(|(index, row)| keymap_row(index, row, &theme))
            .collect();
        let problems =
            (!problems.is_empty()).then(|| problem_list(problems, OPEN_KEYMAP_FILE, &theme));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(problems)
            .child(toolbar)
            .child(header)
            .children(rows)
    }
}

/// What is wrong with the settings files; a key without a setting is only a note.
fn problems_of(settings: &SettingsStore) -> Vec<ApiError> {
    let diagnostics = settings.diagnostics().into_iter();
    let errors = diagnostics.filter(|found| found.severity == SettingsSeverity::Error);
    errors.map(|found| found.error).collect()
}

fn concerns_window(change: &Change) -> bool {
    match change {
        Change::Added { point, .. } | Change::Removed { point, .. } => matches!(
            point,
            ExtensionPoint::Settings | ExtensionPoint::Commands | ExtensionPoint::KeyBindings
        ),
        Change::PluginRegistered(_) | Change::PluginUnregistered(_) => true,
    }
}

/// What is wrong with a file, and the action that opens it.
fn problem_list(problems: Vec<ApiError>, open: &'static str, theme: &Theme) -> gpui_kit::Div {
    let lines = problems.into_iter().map(|error| {
        let ApiError {
            place,
            message,
            fix,
            ..
        } = error;
        let text = t!(
            "messages.error",
            place = place,
            message = message,
            fix = fix
        );
        div()
            .id(SETTINGS_PROBLEM_ID)
            .test_support()
            .role(Role::Alert)
            .aria_label(SharedString::from(text.clone()))
            .text_xs()
            .child(SharedString::from(text))
    });
    let title = match open {
        OPEN_KEYMAP_FILE => t!("settings_window.open_keymap_file"),
        _ => t!("settings_window.open_settings_file"),
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.danger)
        .text_color(theme.danger)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_size(crate::look::TEXT_SIZE)
                        .child(SharedString::from(t!("settings_window.not_used"))),
                )
                .child(open_button(open, title.into())),
        )
        .children(lines)
}

/// A button that runs a command of the registry, as Find Action would.
fn open_button(command: &'static str, title: SharedString) -> Button {
    Button::new(command)
        .small()
        .outline()
        .label(title)
        .on_click(move |_, window, cx| {
            commands::run(command, &ContextKeys::default(), window, cx);
        })
}

fn keymap_row(index: usize, row: KeymapRow, theme: &Theme) -> impl IntoElement + use<> {
    let issues = row.issue_text();
    let keys = row.keys.as_ref().map(keystrokes).unwrap_or_default();
    let shortcut = match keys.is_empty() {
        true => div()
            .text_color(theme.muted_foreground)
            .child(SharedString::from(t!("settings_window.keymap.no_shortcut"))),
        false => div()
            .flex()
            .gap_1()
            .children(keys.into_iter().map(Kbd::new)),
    };
    div()
        .id(ElementId::NamedInteger(KEYMAP_ROW_ID.into(), index as u64))
        .test_support()
        .role(Role::Row)
        .aria_label(row.title.clone())
        .aria_value(row.keys_text())
        .aria_description(issues.clone())
        .flex()
        .flex_col()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_size(crate::look::TEXT_SIZE)
                .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
                .child(div().w(px(SHORTCUT_WIDTH)).child(shortcut))
                .child(
                    div()
                        .w(px(CONTEXT_WIDTH))
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(row.context.clone().unwrap_or_default()),
                )
                .child(
                    div()
                        .w(px(SOURCE_WIDTH))
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(row.source_text.clone()),
                ),
        )
        .when(!issues.is_empty(), |line| {
            line.child(div().text_xs().text_color(theme.warning).child(issues))
        })
}

impl Focusable for SettingsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let query = self.query(cx);
        let rows = self.setting_rows();
        let sidebar = self
            .render_sidebar(&query, &rows, window, cx)
            .into_any_element();
        let content = match (&self.page, query.is_empty()) {
            (Page::Keymap, true) => self.render_keymap_page(cx).into_any_element(),
            _ => self
                .render_settings_page(&query, rows, window, cx)
                .into_any_element(),
        };
        div()
            .id(SETTINGS_WINDOW_ID)
            .test_support()
            // The text of the interface (UI-17).
            .text_size(crate::look::TEXT_SIZE)
            // Enter in a field commits it; the dialog would take it for its OK and close.
            .on_action(|_: &Confirm, _, _| {})
            .aria_label(SharedString::from(t!("settings_window.title")))
            .flex()
            .flex_col()
            .w_full()
            .h(px(HEIGHT))
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .w(px(SIDEBAR_WIDTH - 12.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(SharedString::from(t!("settings_window.title"))),
                    )
                    .child(
                        div()
                            .id(SETTINGS_SEARCH_ID)
                            .test_support()
                            .w(px(SIDEBAR_WIDTH + 100.))
                            .child(Input::new(&self.search).small().cleanable(true)),
                    ),
            )
            .child(
                div().flex().flex_1().min_h_0().child(sidebar).child(
                    div()
                        .id("settings-content")
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .p_3()
                        .child(content),
                ),
            )
    }
}

/// What the row of a setting says when its value was not written: the value is taken back, and what to do
/// follows from why (docs/decisions/0047).
fn row_error(error: webcyclone_core::api::errors::ApiError) -> String {
    match error.code == webcyclone_core::ErrorCode::SettingsUnwritableFile.as_str() {
        true => t!(
            "settings_window.unwritable",
            reason = error.message,
            fix = error.fix
        )
        .into_owned(),
        false => error.message,
    }
}
