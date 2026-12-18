//! The factories of a plugin and what they make.

use std::{
    any::Any,
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, Focusable, Keystroke, Render, SharedString, Window,
};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

use crate::{
    host::ViewHost,
    main_thread::{MainThreadCommands, MainThreadRequests, main_thread_commands},
};

/// What a command of a view does: in the main thread, here and now, with the window at hand. The core
/// checks its condition and counts it before (docs/decisions/0022).
pub type ViewCommand = Rc<dyn Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError>>;

/// What a view that takes the keys does with a keystroke: `true` when it took it. A keystroke it did not
/// take goes on as any other: to the key bindings, then to the element with the focus.
pub type KeyHandler = Rc<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

/// Makes the view of one contribution. `key` is empty for a tool window; for an editor tab it is what the
/// plugin gave `native-views.open`, such as the file of a difference. Called in the main thread while the
/// user waits for the frame (AR-4): it makes the view and starts what takes time in the background.
pub type Factory = Rc<dyn Fn(&str, &Rc<dyn ViewHost>, &mut Window, &mut App) -> NativeView>;

/// The code of the error of a command whose view is not open (`ErrorCode::NativeViewsNotOpen` of the core).
pub const NOT_OPEN: &str = "native-views.not-open";

/// The code of the error of a command whose view panicked: the panic stops in the view (REL-1,
/// docs/decisions/0063). GPUI calls the views from functions of the system that may not unwind, so a panic
/// that left the update of the view would end the application with every project; stopped outside the update,
/// it would leave the view leased for ever.
pub const FAILED: &str = "native-views.failed";

/// The factories of one plugin by the ids of its contributions: a tool window whose content is `native` and
/// an `editor-view`. The plugin makes them together with its record, so that they share its state:
///
/// `pub fn plugin(host: Host) -> (Plugin, NativeViews)`
///
/// The core keeps them for the window of the project, whose plugin they are, and drops them with it. They
/// also carry the commands of the views that another thread runs: the handler of the plugin passes such a
/// command to the window ([`NativeViews::main_thread`]).
pub struct NativeViews {
    factories: BTreeMap<SharedString, Factory>,
    main_thread: MainThreadCommands,
    requests: Option<MainThreadRequests>,
}

impl Default for NativeViews {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeViews {
    pub fn new() -> Self {
        let (main_thread, requests) = main_thread_commands();
        Self {
            factories: BTreeMap::new(),
            main_thread,
            requests: Some(requests),
        }
    }

    /// The factory of the contribution `id`; another one for the same id replaces it.
    pub fn add(
        &mut self,
        id: impl Into<SharedString>,
        factory: impl Fn(&str, &Rc<dyn ViewHost>, &mut Window, &mut App) -> NativeView + 'static,
    ) {
        self.factories.insert(id.into(), Rc::new(factory));
    }

    /// For the handler of the plugin: a command of a view that comes from another thread, such as one that
    /// another plugin runs (`commands.execute`), is done by the window of the view this way.
    pub fn main_thread(&self) -> MainThreadCommands {
        self.main_thread.clone()
    }

    /// For the core: the factory of a contribution.
    pub fn factory(&self, id: &str) -> Option<&Factory> {
        self.factories.get(id)
    }

    /// For the core: the contributions that have a factory.
    pub fn ids(&self) -> impl Iterator<Item = &SharedString> {
        self.factories.keys()
    }

    /// For the core: the factories, and the commands that the handler of the plugin asks the window to do.
    /// The requests are there once.
    pub fn into_parts(self) -> (BTreeMap<SharedString, Factory>, Option<MainThreadRequests>) {
        (self.factories, self.requests)
    }
}

/// What a factory makes: the view, where its focus is, its title, its commands, what it does with the keys
/// it takes and, for a tool window, the tabs of its content.
pub struct NativeView {
    view: AnyView,
    focus: FocusHandle,
    /// Where the focus goes when the core gives it to the view; the focus of the view without it.
    focus_in: Option<FocusIn>,
    title: Title,
    commands: Vec<(SharedString, ViewCommand)>,
    keys: Option<KeyHandler>,
    tabs: Option<Tabs>,
}

enum Title {
    Fixed(SharedString),
    Of(Rc<dyn Fn(&App) -> SharedString>),
}

/// One tab of the content of a tool window (UI-25, docs/decisions/0150): the core draws it in the title of the
/// window, after the name of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTab {
    /// The same in every run: the core keeps the selected tab of the window by it, and the conditions of commands
    /// see it as `tool-window-tab`. GPUI cannot parse a value with a dot, so it has none.
    pub id: SharedString,
    /// In the language of the interface: [`ViewHost::text`].
    pub label: SharedString,
}

/// The tabs of the content of a tool window, in their order, and the one the view shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentTabs {
    pub tabs: Vec<ContentTab>,
    pub selected: SharedString,
}

impl ContentTabs {
    /// Where the selected tab is in the order.
    pub fn selected_index(&self) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == self.selected)
    }
}

/// Where the focus goes in a view that holds others; `None` once the view is gone.
type FocusIn = Rc<dyn Fn(&App) -> Option<FocusHandle>>;

/// The tabs of a view now; `None` once the view is gone.
type TabsOf = Rc<dyn Fn(&App) -> Option<ContentTabs>>;

/// Shows the tab of an id.
type SelectTab = Rc<dyn Fn(&str, &mut Window, &mut App) -> Result<(), ApiError>>;

/// The code of the tabs of a view: what they are now, and how one is selected.
struct Tabs {
    of: TabsOf,
    select: SelectTab,
}

impl NativeView {
    /// The view and its focus: the core moves the focus there when the window or the tab is shown with it.
    pub fn new<V: Render + Focusable>(view: &Entity<V>, cx: &App) -> Self {
        Self {
            view: view.clone().into(),
            focus: view.read(cx).focus_handle(cx),
            focus_in: None,
            title: Title::Fixed(SharedString::default()),
            commands: Vec::new(),
            keys: None,
            tabs: None,
        }
    }

    /// For a view that holds other views, such as the tabs of its content: where the focus goes when the core gives
    /// it to the view — when the window is shown with the focus, by its button at the edge, after a click on a tab.
    /// The focus of [`NativeView::new`] stays the one the core asks whether the focus is in the view: the element of
    /// the view tracks it, and the views inside are its children.
    pub fn focus_in<V: 'static>(
        mut self,
        view: &Entity<V>,
        focus: impl Fn(&V, &App) -> FocusHandle + 'static,
    ) -> Self {
        let view = view.downgrade();
        self.focus_in = Some(Rc::new(move |cx| {
            let view = view.upgrade()?;
            Some(focus(view.read(cx), cx))
        }));
        self
    }

    /// For a tool window: the tabs of its content, which the core draws in the title of the window after its name
    /// (UI-25, docs/decisions/0150). `tabs` says what they are now, asked whenever the title is drawn; `select` shows
    /// the tab of an id the view has — a click on it, the commands of the next and the previous tab of the window,
    /// the tab kept from the last run — and moves the focus into it if the focus was in the view.
    pub fn tabs<V: 'static>(
        mut self,
        view: &Entity<V>,
        tabs: impl Fn(&V, &App) -> ContentTabs + 'static,
        select: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let of = {
            let view = view.downgrade();
            Rc::new(move |cx: &App| {
                let view = view.upgrade()?;
                Some(tabs(view.read(cx), cx))
            })
        };
        let view = view.downgrade();
        let select = Rc::new(move |id: &str, window: &mut Window, cx: &mut App| {
            let done = view.update(cx, |view, cx| {
                catch_unwind(AssertUnwindSafe(|| select(view, id, window, cx)))
                    .map_err(|panic| failed(format!("tab {id} of the content"), &*panic))
            });
            done.unwrap_or_else(|_| Err(not_open(format!("tab {id} of the content"))))
        });
        self.tabs = Some(Tabs { of, select });
        self
    }

    /// The title of an editor tab, such as the name of the file of a difference. A tool window has its
    /// title in its contribution.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Title::Fixed(title.into());
        self
    }

    /// A title that changes with the view: asked for whenever the tab is drawn.
    pub fn title_with<V: 'static>(
        mut self,
        view: &Entity<V>,
        title: impl Fn(&V, &App) -> SharedString + 'static,
    ) -> Self {
        let view = view.downgrade();
        self.title = Title::Of(Rc::new(move |cx| {
            let view = view.upgrade();
            view.map(|view| title(view.read(cx), cx))
                .unwrap_or_default()
        }));
        self
    }

    /// What the command `id` does in this view. Its contribution — the title, the condition, the keys —
    /// is in the manifest of the plugin; the condition says where the focus must be, such as
    /// `tool-window == git.commit` or `view == git.diff`. Several views may do the same command: the core
    /// runs the one with the focus, else the one made last.
    pub fn command<V: 'static>(
        mut self,
        id: impl Into<SharedString>,
        view: &Entity<V>,
        act: impl Fn(&mut V, Vec<Argument>, &mut Window, &mut Context<V>) -> Result<(), ApiError>
        + 'static,
    ) -> Self {
        let id = id.into();
        let (view, command) = (view.downgrade(), id.clone());
        let code: ViewCommand = Rc::new(move |args, window, cx| {
            let done = view.update(cx, |view, cx| {
                catch_unwind(AssertUnwindSafe(|| act(view, args, window, cx)))
                    .unwrap_or_else(|panic| Err(failed(format!("command {command}"), &*panic)))
            });
            done.unwrap_or_else(|_| Err(not_open(format!("command {command}"))))
        });
        self.commands.push((id, code));
        self
    }

    /// The same with a closure that is not about one entity.
    pub fn command_fn(
        mut self,
        id: impl Into<SharedString>,
        command: impl Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError> + 'static,
    ) -> Self {
        self.commands.push((id.into(), Rc::new(command)));
        self
    }

    /// For a tool window that takes the keys (`native-content.key-context`): while the focus is in the view,
    /// the core gives it every keystroke before the key bindings, except the ones with Cmd and the ones of
    /// the bindings whose condition has the key of the window. Text comes as keystrokes too:
    /// `keystroke.key_char` is what was typed, in any layout.
    pub fn keys<V: 'static>(
        mut self,
        view: &Entity<V>,
        take: impl Fn(&mut V, &Keystroke, &mut Window, &mut Context<V>) -> bool + 'static,
    ) -> Self {
        let view = view.downgrade();
        self.keys = Some(Rc::new(move |keystroke, window, cx| {
            // A panic gives the keystroke back to the bindings: the view did not take it.
            let taken = view.update(cx, |view, cx| {
                catch_unwind(AssertUnwindSafe(|| take(view, keystroke, window, cx)))
                    .unwrap_or(false)
            });
            taken.unwrap_or(false)
        }));
        self
    }

    pub fn view(&self) -> &AnyView {
        &self.view
    }

    /// The focus of the view: the core asks it whether the focus is in the view.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Where the focus goes when the core gives it to the view ([`NativeView::focus_in`]).
    pub fn focus_target(&self, cx: &App) -> FocusHandle {
        let inside = self.focus_in.as_ref().and_then(|focus_in| focus_in(cx));
        inside.unwrap_or_else(|| self.focus.clone())
    }

    /// The tabs of the content now; `None` for a view without them ([`NativeView::tabs`]).
    pub fn content_tabs(&self, cx: &App) -> Option<ContentTabs> {
        self.tabs.as_ref().and_then(|tabs| (tabs.of)(cx))
    }

    /// Shows the tab `id` of the content. A view without tabs does nothing; a view that is gone or panicked is an
    /// error, as its commands are.
    pub fn select_tab(&self, id: &str, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
        match &self.tabs {
            Some(tabs) => (tabs.select)(id, window, cx),
            None => Ok(()),
        }
    }

    /// The title of the tab now.
    pub fn title_text(&self, cx: &App) -> SharedString {
        match &self.title {
            Title::Fixed(title) => title.clone(),
            Title::Of(title) => title(cx),
        }
    }

    pub fn commands(&self) -> &[(SharedString, ViewCommand)] {
        &self.commands
    }

    pub fn key_handler(&self) -> Option<&KeyHandler> {
        self.keys.as_ref()
    }
}

fn failed(place: String, panic: &(dyn Any + Send)) -> ApiError {
    let why = panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    ApiError {
        code: FAILED.into(),
        place,
        message: format!("the view panicked: {why}"),
        expected: "a view that does its command".into(),
        fix: "close the view and open it again; report the error of its plugin".into(),
        source: None,
    }
}

fn not_open(place: String) -> ApiError {
    ApiError {
        code: NOT_OPEN.into(),
        place,
        message: "the view is closed".into(),
        expected: "an open view of the command".into(),
        fix: "open the tool window or the tab of the view first".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AppContext as _, Context, FocusHandle, Focusable, IntoElement, Render, TestAppContext,
        Window, div,
    };

    use super::*;

    struct Counter {
        focus: FocusHandle,
        count: usize,
    }

    impl Render for Counter {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl Focusable for Counter {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    /// AR-3: what a factory makes carries the commands and the title of the view, and a command of a view
    /// that is gone says so instead of doing nothing.
    #[gpui_kit::test]
    fn ar3_a_command_of_a_closed_view_is_an_error(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();
        let command = window.update(|window, cx| {
            let counter = cx.new(|cx| Counter {
                focus: cx.focus_handle(),
                count: 0,
            });
            let view = NativeView::new(&counter, cx)
                .title_with(&counter, |counter, _| {
                    format!("{} counted", counter.count).into()
                })
                .command("sample.count", &counter, |counter, _, _, cx| {
                    counter.count += 1;
                    cx.notify();
                    Ok(())
                });
            let (id, command) = view.commands()[0].clone();
            assert_eq!(id, "sample.count");
            command(Vec::new(), window, cx).unwrap();
            assert_eq!(view.title_text(cx), "1 counted");
            assert!(view.focus_handle() == &counter.read(cx).focus);
            command
        });
        // The view and the counter were dropped: GPUI lets the entity go when the update ends.
        let error = window
            .update(|window, cx| command(Vec::new(), window, cx))
            .unwrap_err();
        assert_eq!(error.code, NOT_OPEN);
        assert_eq!(error.place, "command sample.count");
    }

    /// REL-1 (finding 1 of the review B): a command or a keystroke whose view panics is an error and a key
    /// not taken; the view is not left leased, so the next command and the next key reach it again.
    #[gpui_kit::test]
    fn rel1_a_panic_of_a_view_stays_in_the_view(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let counter = cx.new(|cx| Counter {
                focus: cx.focus_handle(),
                count: 0,
            });
            let view = NativeView::new(&counter, cx)
                .command("sample.count", &counter, |counter, _, _, _| {
                    counter.count += 1;
                    assert!(counter.count != 1, "the first count panics");
                    Ok(())
                })
                .keys(&counter, |counter, keystroke, _, _| {
                    counter.count += 1;
                    assert!(keystroke.key != "x", "x panics");
                    true
                });
            let (_, command) = view.commands()[0].clone();
            let done = catch_unwind(AssertUnwindSafe(|| command(Vec::new(), window, cx)));
            let error = done
                .expect("a panic of the view left its command: in the application it ends every project")
                .unwrap_err();
            assert_eq!(error.code, FAILED, "{error:?}");
            assert!(error.message.contains("the first count panics"), "{error:?}");
            command(Vec::new(), window, cx).expect("the view is there for the next command");
            let keys = view.key_handler().unwrap().clone();
            let x = Keystroke::parse("x").unwrap();
            let taken = catch_unwind(AssertUnwindSafe(|| keys(&x, window, cx)));
            assert_eq!(taken.ok(), Some(false), "a panic of the view left its key handler");
            let y = Keystroke::parse("y").unwrap();
            assert!(keys(&y, window, cx), "the next key reaches the view");
            assert_eq!(counter.read(cx).count, 4);
        });
    }

    /// Two counters as the tabs of one view, as a window with tabs in its title holds them.
    struct Sheets {
        focus: FocusHandle,
        sheets: [Entity<Counter>; 2],
        shown: usize,
    }

    impl Render for Sheets {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl Focusable for Sheets {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    /// UI-25: the core asks a view with tabs what they are and which one is shown, selects one by its id, and gives
    /// the focus to the tab that is shown; a panic of the view while it selects is an error of the view, and the
    /// view is there for the next tab; a view without tabs has none and selects nothing.
    #[gpui_kit::test]
    fn ui25_the_tabs_of_a_view_are_asked_selected_and_focused(cx: &mut TestAppContext) {
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let counter = || {
                move |cx: &mut Context<Counter>| Counter {
                    focus: cx.focus_handle(),
                    count: 0,
                }
            };
            let sheets = [cx.new(counter()), cx.new(counter())];
            let view = cx.new(|cx| Sheets {
                focus: cx.focus_handle(),
                sheets,
                shown: 0,
            });
            let ids = ["first", "second"];
            let made = NativeView::new(&view, cx)
                .focus_in(&view, |view, cx| {
                    view.sheets[view.shown].read(cx).focus.clone()
                })
                .tabs(
                    &view,
                    move |view, _| ContentTabs {
                        tabs: ids
                            .map(|id| ContentTab {
                                id: id.into(),
                                label: id.to_uppercase().into(),
                            })
                            .to_vec(),
                        selected: ids[view.shown].into(),
                    },
                    move |view, id, _, cx| {
                        assert!(id != "broken", "a broken tab panics");
                        if let Some(index) = ids.iter().position(|known| *known == id) {
                            view.shown = index;
                            cx.notify();
                        }
                    },
                );
            let tabs = made.content_tabs(cx).expect("the view has tabs");
            assert_eq!(tabs.tabs.len(), 2);
            assert_eq!(tabs.tabs[1].label, "SECOND");
            assert_eq!(tabs.selected_index(), Some(0));
            let first = view.read(cx).sheets[0].read(cx).focus.clone();
            assert!(made.focus_target(cx) == first);
            assert!(
                made.focus_handle() == &view.read(cx).focus,
                "the view is asked for the focus"
            );

            made.select_tab("second", window, cx).unwrap();
            assert_eq!(made.content_tabs(cx).unwrap().selected, "second");
            let second = view.read(cx).sheets[1].read(cx).focus.clone();
            assert!(made.focus_target(cx) == second);

            let done = catch_unwind(AssertUnwindSafe(|| made.select_tab("broken", window, cx)));
            let error = done.expect("a panic of the view left it").unwrap_err();
            assert_eq!(error.code, FAILED);
            assert!(error.message.contains("a broken tab panics"), "{error:?}");
            made.select_tab("first", window, cx)
                .expect("the view is there");
            assert_eq!(made.content_tabs(cx).unwrap().selected_index(), Some(0));

            let plain = cx.new(counter());
            let plain = NativeView::new(&plain, cx);
            assert_eq!(plain.content_tabs(cx), None);
            assert!(plain.select_tab("first", window, cx).is_ok());
            assert!(plain.focus_target(cx) == *plain.focus_handle());
        });
    }

    /// The factories are found by the ids of the contributions, and the requests of the main thread are
    /// given away once.
    #[test]
    fn ar3_factories_are_found_by_their_contributions() {
        let mut views = NativeViews::new();
        views.add("sample.board", |_, _, _, _| unreachable!());
        views.add("sample.page", |_, _, _, _| unreachable!());
        let ids: Vec<_> = views.ids().map(SharedString::as_ref).collect();
        assert_eq!(ids, ["sample.board", "sample.page"]);
        assert!(views.factory("sample.page").is_some());
        assert!(views.factory("sample.other").is_none());
        let (factories, requests) = views.into_parts();
        assert_eq!(factories.len(), 2);
        assert!(requests.is_some());
    }
}
