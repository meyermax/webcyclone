//! A list of choices of a plugin (`pick-lists.wit`): its title, a field that filters it, the items the plugin
//! gave, in their groups. See the module above.

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, TestSupportExt as _, WeakEntity, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath, Sizable as _,
        command::{Command, CommandGroup, CommandItem, CommandState},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    Change, ExtensionPoint, PluginId,
    api::{
        icons::Icon,
        pick_lists::{PickItem, PickList},
        search::CommandTarget,
        texts::Label,
    },
    fuzzy_score,
};

use super::PickServices;
use crate::{MainWindow, icons};

/// Element id of a list.
pub const PICK_LIST_ID: &str = "pick-list";
/// Element id of its title.
pub const PICK_LIST_TITLE_ID: &str = "pick-list-title";
/// Where a list says that it loads, that it could not, or that nothing matches.
pub const PICK_LIST_NOTE_ID: &str = "pick-list-note";

/// How wide a list is in the middle of the window and above a status item.
pub(crate) const CENTER_WIDTH: Pixels = px(560.);
pub(crate) const ANCHORED_WIDTH: Pixels = px(440.);

/// An item as it is shown, its texts in the language of the interface.
#[derive(Clone, Debug)]
struct Shown {
    label: SharedString,
    detail: Option<SharedString>,
    icon: Option<Icon>,
    group: Option<SharedString>,
    pinned: bool,
    target: CommandTarget,
}

impl Shown {
    /// What a screen reader says and a test sees: `main — origin/main ↑1`.
    fn spoken(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} — {detail}", self.label),
            None => self.label.to_string(),
        }
    }
}

enum Items {
    /// The plugin has not answered yet.
    Loading,
    Loaded(Vec<Shown>),
    /// Its answer was an error, or did not come in time: the text of the error.
    Failed(SharedString),
}

/// A part of the list: the items of a group, by their places in the answer.
struct Group {
    heading: Option<SharedString>,
    items: Vec<usize>,
}

pub struct PickListView {
    main_window: WeakEntity<MainWindow>,
    services: PickServices,
    plugin: PluginId,
    list: PickList,
    title: SharedString,
    /// The name of a third-party plugin that shows the list.
    asked_by: Option<SharedString>,
    placeholder: SharedString,
    items: Items,
    palette: Entity<CommandState>,
    query: SharedString,
    groups: Rc<Vec<Group>>,
    /// The entry to highlight after the next frame.
    highlighted: Option<IndexPath>,
    is_open: bool,
    /// The answer of the plugin, and the changes of the registry: they end with the list.
    _tasks: [Task<()>; 2],
}

impl PickListView {
    /// "Asked by the plugin …" when a third-party plugin shows the list.
    pub fn asked_by(&self) -> Option<&str> {
        self.asked_by.as_deref()
    }

    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        services: PickServices,
        plugin: PluginId,
        list: PickList,
        context: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let locale = rust_i18n::locale();
        let registry = &services.registry;
        let title = registry.text(plugin.as_str(), &list.title_key, &locale);
        let placeholder = list.placeholder_key.as_ref().map_or(String::new(), |key| {
            registry.text(plugin.as_str(), key, &locale)
        });
        let follower = Self::follow_registry(&services, window, cx);
        let asking = Self::ask(&services, &list.id, context, cx);
        let asked_by = super::confirm::asked_by(&services, &plugin);
        let mut this = Self {
            main_window,
            services,
            plugin,
            list,
            asked_by,
            title: title.into(),
            placeholder: placeholder.into(),
            items: Items::Loading,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            groups: Rc::default(),
            highlighted: None,
            is_open: true,
            _tasks: [asking, follower],
        };
        this.find();
        this
    }

    /// Asks the plugin for the items; the list is open and takes what is typed meanwhile.
    fn ask(
        services: &PickServices,
        list: &str,
        context: Option<String>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let call = services.calls.pick_list_items(list, context);
        cx.spawn(async move |this, cx| {
            let answer = match call {
                Ok(call) => call.await,
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| this.answered(answer, cx));
        })
    }

    /// The list goes with its contribution, or with its plugin.
    fn follow_registry(
        services: &PickServices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.registry.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let concerns = |change: &Change| match change {
                    Change::Removed { point, .. } => *point == ExtensionPoint::PickLists,
                    Change::PluginUnregistered(_) => true,
                    Change::Added { .. } | Change::PluginRegistered(_) => false,
                };
                let mut gone = concerns(&change);
                while let Some(change) = changes.try_next() {
                    gone |= concerns(&change);
                }
                let checked = this.update_in(cx, |this, window, cx| {
                    if gone {
                        this.check_contribution(window, cx);
                    }
                });
                if checked.is_err() {
                    return;
                }
            }
        })
    }

    fn check_contribution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.services.registry.find::<PickList>(&self.list.id);
        if self.is_open && !entry.is_some_and(|entry| entry.plugin == self.plugin) {
            self.close(window, cx);
        }
    }

    fn answered(
        &mut self,
        answer: Result<Vec<PickItem>, webcyclone_core::api::errors::ApiError>,
        cx: &mut Context<Self>,
    ) {
        self.items = match answer {
            Ok(items) => Items::Loaded(self.shown(items)),
            Err(error) => {
                let text = t!("pick_list.failed", reason = error.message);
                Items::Failed(text.into_owned().into())
            }
        };
        self.find();
        cx.notify();
    }

    fn shown(&self, items: Vec<PickItem>) -> Vec<Shown> {
        let locale = rust_i18n::locale();
        let registry = &self.services.registry;
        let plugin = self.plugin.as_str();
        let shown = items.into_iter().map(|item| Shown {
            label: match &item.label {
                Label::Message(message) => registry.message(plugin, message, &locale),
                Label::Data(data) => data.clone(),
            }
            .into(),
            detail: item.detail.map(Into::into),
            icon: item.icon,
            group: item
                .group_key
                .map(|key| registry.text(plugin, &key, &locale).into()),
            pinned: item.pinned,
            target: item.command,
        });
        shown.collect()
    }

    /// The groups for the query: the pinned items first, whatever is typed; then the groups in the order of
    /// their first items, each with what matches, the best match first.
    fn find(&mut self) {
        let Items::Loaded(items) = &self.items else {
            self.groups = Rc::default();
            return;
        };
        let query = self.query.trim().to_owned();
        let mut pinned = Vec::new();
        // The heading of a group, and its items with their scores.
        type Scored = (Option<SharedString>, Vec<(i64, usize)>);
        let mut groups: Vec<Scored> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if item.pinned {
                pinned.push(index);
                continue;
            }
            let score = match query.is_empty() {
                true => 0,
                false => match fuzzy_score(&query, &item.label) {
                    Some(score) => i64::from(score),
                    None => continue,
                },
            };
            let group = match groups.iter_mut().find(|(group, _)| *group == item.group) {
                Some((_, members)) => members,
                None => {
                    groups.push((item.group.clone(), Vec::new()));
                    &mut groups.last_mut().expect("just pushed").1
                }
            };
            group.push((score, index));
        }
        let mut shown = Vec::new();
        if !pinned.is_empty() {
            shown.push(Group {
                heading: None,
                items: pinned,
            });
        }
        for (heading, mut members) in groups {
            // Stable: equal ones keep the order of the plugin.
            members.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            let items = members.into_iter().map(|(_, index)| index).collect();
            shown.push(Group { heading, items });
        }
        self.groups = Rc::new(shown);
        self.highlighted = self.first_to_highlight(query.is_empty());
    }

    /// Without a query the first item; with one, the best match that is not pinned.
    fn first_to_highlight(&self, everything: bool) -> Option<IndexPath> {
        let Items::Loaded(items) = &self.items else {
            return None;
        };
        let mut entries = self.groups.iter().enumerate().flat_map(|(section, group)| {
            let rows = group.items.iter().enumerate();
            rows.map(move |(row, index)| (section, row, *index))
        });
        let found = match everything {
            true => entries.next(),
            false => entries
                .clone()
                .find(|(_, _, index)| !items[*index].pinned)
                .or_else(|| entries.next()),
        };
        found.map(|(section, row, _)| IndexPath::new(row).section(section))
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.find();
        cx.notify();
    }

    fn item_at(&self, index: IndexPath) -> Option<&Shown> {
        let Items::Loaded(items) = &self.items else {
            return None;
        };
        let group = self.groups.get(index.section)?;
        items.get(*group.items.get(index.row)?)
    }

    /// Closes the list, then runs the command of the item: the command may show another list.
    fn choose(&mut self, index: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.item_at(index) else {
            return;
        };
        let CommandTarget { command, arguments } = item.target.clone();
        self.close(window, cx);
        // Its error is shown to the user by the runner.
        let _ = self.services.commands.execute_by_person(command, arguments);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = false;
        let main_window = self.main_window.clone();
        let this = cx.entity_id();
        window.defer(cx, move |window, cx| {
            if let Some(main_window) = main_window.upgrade() {
                main_window.update(cx, |main_window, cx| {
                    main_window.close_shown(this, window, cx);
                });
            }
        });
    }

    fn highlight(&self, index: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(index), window, cx);
        });
    }

    /// What the list says instead of items, if anything.
    fn note(&self) -> Option<SharedString> {
        match &self.items {
            Items::Loading => Some(t!("pick_list.loading").into_owned().into()),
            Items::Failed(text) => Some(text.clone()),
            Items::Loaded(items) if items.is_empty() => {
                Some(t!("pick_list.empty").into_owned().into())
            }
            Items::Loaded(items) if !self.query.trim().is_empty() => {
                // The pinned items are shown whatever is typed: they do not match.
                let mut shown = self.groups.iter().flat_map(|group| group.items.iter());
                let matches = shown.any(|index| !items[*index].pinned);
                (!matches).then(|| t!("pick_list.nothing").into_owned().into())
            }
            Items::Loaded(_) => None,
        }
    }

    /// The id of the list.
    pub fn list(&self) -> &str {
        &self.list.id
    }

    /// The title, as the user sees it.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The entries that are shown, as a screen reader says them, a heading as `# Heading`, and the note of
    /// the list as `(note)`: for the tests.
    pub fn rows(&self) -> Vec<String> {
        let mut rows = Vec::new();
        if let Items::Loaded(items) = &self.items {
            for group in self.groups.iter() {
                if let Some(heading) = &group.heading {
                    rows.push(format!("# {heading}"));
                }
                rows.extend(group.items.iter().map(|index| items[*index].spoken()));
            }
        }
        rows.extend(self.note().map(|note| format!("({note})")));
        rows
    }

    /// The entry that Enter chooses now, as [`rows`](Self::rows) has it: for the tests.
    pub fn highlighted(&self, cx: &App) -> Option<String> {
        let index = self.palette.read(cx).selected_index()?;
        Some(self.item_at(index)?.spoken())
    }

    /// Whether the list is still open where it was opened.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The list was closed where it was open.
    pub(crate) fn closed(&mut self) {
        self.is_open = false;
    }

    fn item(item: &Shown) -> CommandItem {
        let label = item.label.clone();
        let detail = item.detail.clone();
        let icon = item.icon.clone();
        CommandItem::new()
            .label(SharedString::from(item.spoken()))
            .child(move |_, cx| {
                let muted = cx.theme().muted_foreground;
                div()
                    .text_size(crate::look::TEXT_SIZE)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .children(icon.as_ref().map(|icon| icons::icon(icon, cx).small()))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(300.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label.clone()),
                    )
                    .child(div().flex_1())
                    .children(detail.clone().map(|detail| {
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_xs()
                            .text_color(muted)
                            .child(detail)
                    }))
            })
    }
}

impl Focusable for PickListView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for PickListView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(index) = self.highlighted.take() {
            // The palette knows the new entries after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(index, window, cx)
            });
        }
        let this = cx.weak_entity();
        let groups = self.groups.clone();
        let mut palette = Command::new(&self.palette)
            .filterable(false)
            .bordered(false)
            .placeholder(self.placeholder.clone())
            .empty(|_, _, _| div());
        if let Items::Loaded(items) = &self.items {
            for group in groups.iter() {
                let shown = group.items.iter().map(|index| Self::item(&items[*index]));
                let mut shown = CommandGroup::new().items(shown.collect::<Vec<_>>());
                if let Some(heading) = &group.heading {
                    shown = shown.label(heading.clone());
                }
                palette = palette.group(shown);
            }
        }
        let room = window.viewport_size().height * 0.6;
        let palette = palette
            .max_h(room.clamp(px(160.), px(560.)))
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            .on_confirm(move |index, window, cx| {
                let _ = this.update(cx, |this, cx| this.choose(index, window, cx));
            });
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let note = self.note();
        div()
            .id(PICK_LIST_ID)
            .test_support()
            .aria_label(self.title.clone())
            .w_full()
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(
                div()
                    .id(PICK_LIST_TITLE_ID)
                    .test_support()
                    .px_3()
                    .pt_2()
                    .text_xs()
                    .text_color(muted)
                    .child(self.title.clone()),
            )
            .when_some(self.asked_by.clone(), |list, line| {
                list.child(
                    div()
                        .id(super::ASKED_BY_ID)
                        .test_support()
                        .aria_label(line.clone())
                        .px_3()
                        .text_xs()
                        .text_color(muted)
                        .child(line),
                )
            })
            .child(palette)
            .when_some(note, |list, note| {
                list.child(
                    div()
                        .id(PICK_LIST_NOTE_ID)
                        .test_support()
                        .aria_label(note.clone())
                        .px_4()
                        .py_3()
                        .text_size(crate::look::TEXT_SIZE)
                        .text_color(muted)
                        .child(note),
                )
            })
    }
}
