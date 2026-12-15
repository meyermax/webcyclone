//! Find Action (UI-4): the palette with all actions of the core and of plugins.
//!
//! The list comes from the registry and from the keymap, which answer from memory: nothing here waits
//! for a plugin (AR-4).

use std::rc::Rc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, Keystroke, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, WeakEntity, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, Disableable as _, IndexPath,
        command::{Command, CommandItem, CommandState},
        kbd::Kbd,
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_core::{Change, Changes, ContextKeys, ExtensionPoint, KeymapStore, fuzzy_score};

use crate::{
    commands::{self, CommandRunner},
    main_window::MainWindow,
};

/// Element id of the palette.
pub const FIND_ACTION_ID: &str = "find-action";

/// Element id of the shortcut in the row of an action.
pub const ACTION_SHORTCUT_ID: &str = "action-shortcut";

pub(crate) struct FindAction {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    keymap: KeymapStore,
    /// Where the focus was when the palette opened: there the actions are available or not, and there
    /// they run.
    context: ContextKeys,
    palette: Entity<CommandState>,
    query: SharedString,
    /// The actions that match the query, the best match first.
    shown: Rc<[Action]>,
    /// What has to be highlighted again after the list changed on its own.
    highlighted: Option<SharedString>,
    /// They end together with the palette.
    _followers: [Task<()>; 2],
}

#[derive(Clone)]
pub(crate) struct Action {
    pub(crate) id: SharedString,
    pub(crate) title: SharedString,
    pub(crate) is_available: bool,
    /// The strongest shortcut.
    pub(crate) keys: Vec<Keystroke>,
}

impl FindAction {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        runner: CommandRunner,
        keymap: KeymapStore,
        context: ContextKeys,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Before the first look at them, so that nothing is missed.
        let followers = [
            Self::follow_registry(runner.catalog().registry().subscribe(), cx),
            Self::follow_keymap(&keymap, cx),
        ];
        let mut this = Self {
            main_window,
            runner,
            keymap,
            context,
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            shown: Rc::default(),
            highlighted: None,
            _followers: followers,
        };
        this.find();
        this
    }

    fn follow_registry(mut changes: Changes, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let mut is_ours = concerns_actions(&change);
                // A plugin comes with many contributions.
                while let Some(change) = changes.try_next() {
                    is_ours |= concerns_actions(&change);
                }
                if is_ours {
                    let _ = this.update(cx, Self::refresh);
                }
            }
        })
    }

    fn follow_keymap(keymap: &KeymapStore, cx: &mut Context<Self>) -> Task<()> {
        let mut changes = keymap.subscribe();
        cx.spawn(async move |this, cx| {
            while changes.next().await.is_some() {
                let _ = this.update(cx, Self::refresh);
            }
        })
    }

    /// The actions or their shortcuts changed, the query did not.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        // Until the next frame the palette has the list of the last one.
        if self.highlighted.is_none() {
            let highlighted = self.palette.read(cx).selected_index();
            let highlighted = highlighted.and_then(|index| self.shown.get(index.row));
            self.highlighted = highlighted.map(|action| action.id.clone());
        }
        self.find();
        cx.notify();
    }

    fn find(&mut self) {
        let found = find_actions(&self.query, &self.runner, &self.keymap, &self.context);
        self.shown = found.into();
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.find();
        // The best match that can be run: the list keeps the row it had, which may be another one now.
        let first = self.shown.iter().find(|action| action.is_available);
        self.highlighted = first.map(|action| action.id.clone());
        cx.notify();
    }

    /// The focus goes back first: the action works where the user was.
    fn run(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let (action, context) = (action.to_owned(), self.context.clone());
        // Still in this keystroke, but when no entity is being updated.
        window.defer(cx, move |window, cx| {
            commands::run(&action, &context, window, cx);
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

    /// Highlights the same action as before the list changed.
    fn highlight(&self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.shown.iter().position(|shown| shown.id == action);
        if let Some(row) = row {
            self.palette.update(cx, |palette, cx| {
                palette.set_selected_index(Some(IndexPath::new(row)), window, cx);
            });
        }
    }
}

/// The actions that match a query, the best match first: the list of Find Action and the one of the tab of
/// Search Everywhere.
pub(crate) fn find_actions(
    query: &str,
    runner: &CommandRunner,
    keymap: &KeymapStore,
    context: &ContextKeys,
) -> Vec<Action> {
    let keymap = keymap.keymap();
    let catalog = runner.catalog();
    let actions = catalog.actions(context, &rust_i18n::locale());
    let mut found: Vec<_> = actions
        .into_iter()
        .filter_map(|action| Some((fuzzy_score(query, &action.title)?, action)))
        .collect();
    found.sort_by(|(score, action), (other_score, other)| {
        let by_score = other_score.cmp(score);
        by_score
            .then_with(|| action.title.cmp(&other.title))
            .then_with(|| action.id.cmp(&other.id))
    });
    let shown = found.into_iter().map(|(_, action)| Action {
        keys: match keymap.shortcuts(&action.id).first() {
            Some(keys) => commands::keystrokes(keys),
            None => Vec::new(),
        },
        id: action.id.into(),
        title: action.title.into(),
        is_available: action.is_available,
    });
    shown.collect()
}

pub(crate) fn concerns_actions(change: &Change) -> bool {
    match change {
        Change::Added { point, .. } | Change::Removed { point, .. } => {
            *point == ExtensionPoint::Commands
        }
        Change::PluginRegistered(_) | Change::PluginUnregistered(_) => false,
    }
}

pub(crate) fn item(action: &Action) -> CommandItem {
    let Action { title, keys, .. } = action.clone();
    CommandItem::new()
        .label(title.clone())
        .disabled(!action.is_available)
        .child(move |_, _| {
            div()
                .text_size(crate::look::TEXT_SIZE)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                .when(!keys.is_empty(), |row| row.child(shortcut(&keys)))
        })
}

/// The whole chord: the default row of the palette shows only the start of it.
fn shortcut(keys: &[Keystroke]) -> impl IntoElement + use<> {
    let label: Vec<String> = keys.iter().map(Kbd::format).collect();
    div()
        .id(ACTION_SHORTCUT_ID)
        .test_support()
        .aria_label(label.join(" "))
        .flex()
        .flex_none()
        .gap_1()
        .children(keys.iter().cloned().map(Kbd::new))
}

impl Focusable for FindAction {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for FindAction {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(action) = self.highlighted.take() {
            // The palette knows the new list after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(&action, window, cx);
            });
        }
        let this = cx.weak_entity();
        let shown = self.shown.clone();
        let palette = Command::new(&self.palette)
            .items(shown.iter().map(item))
            // The list is already what matches the query.
            .filterable(false)
            .bordered(false)
            // The corners of the dialog around it.
            .rounded(cx.theme().radius_lg)
            .placeholder(t!("find_action.placeholder"))
            .empty(|_, _, cx| {
                div()
                    .p_4()
                    .text_size(crate::look::TEXT_SIZE)
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(t!("find_action.nothing")))
            })
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            // What is on the screen now, whatever the list is by the time it is confirmed.
            .on_confirm(move |index, window, cx| {
                if let Some(action) = shown.get(index.row) {
                    let _ = this.update(cx, |this, cx| this.run(&action.id, window, cx));
                }
            });
        div()
            .id(FIND_ACTION_ID)
            .test_support()
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(palette)
    }
}
