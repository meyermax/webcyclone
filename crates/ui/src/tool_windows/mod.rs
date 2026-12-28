//! The tool windows — the station R2 of stage R (RU-4, docs/decisions/0157): the service `tool-windows` that plugins
//! call (`service`, the same as in `main`), the content of a window in its place — tree, list, text, table, form — with
//! its title, the buttons of its plugin and «—», the menu of the right button of a tree (UI-23), and the host of the
//! native views of the built-in plugins (`webcyclone_view_api::NativeView`: the window Git here, the terminal of R5).
//!
//! The models of the content are the ones of `main` without GPUI (`elements`, `table`, `form`, `load`), with their
//! tests; the panel (`panel`) asks the plugin on the tasks of the project and takes the answers in [`poll`]; the views
//! (`view`, `table_view`, `form_view`, `menu`) draw them with Rune, the rows in sight only (`El::virtual_rows`).

mod allowed;
pub mod dropped;
mod elements;
pub(crate) mod errors;
mod form;
mod form_view;
mod host;
mod load;
mod menu;
mod native;
mod occurrences;
pub(crate) mod options;
mod panel;
pub mod sample;
mod service;
pub(crate) mod speed_search;
mod statuses;
mod table;
mod table_view;
mod text;
mod trouble;
mod view;

use std::collections::BTreeMap;

use rune::{Cx, El, KeyEvent, Tx};
use webcyclone_core::{
    ContextKeys,
    api::{
        commands::Argument,
        errors::ApiError,
        notifications::Notifications as _,
        texts::MessageArgument,
        tool_windows::{ContentKind, NativeContent, ToolWindow},
        values::Value,
    },
};
use webcyclone_view_api::NativeViews;

pub use allowed::{REFUSED_ID, REVIEW_ID};
pub use elements::KeptTree;
pub(crate) use elements::UNFOLD_LIMIT;
use errors::Errors;
pub use form_view::{field_key, input_key, problem_key, submit_key};
pub use menu::{
    MOVE_TO, NEW_IN_PROJECT, menu_item_key, menu_item_of_key, menu_key, menu_value_key, shown_keys,
    submenu_key,
};
pub(crate) use menu::{
    contributions as list_of_new, lines as lines_of_the_menu, on_key as key_of_the_menu, open_list,
    overlay as menus_of_a_view,
};
pub use native::check as check_native_views;
pub(crate) use native::{ViewMaker, closes};
pub(crate) use panel::Native;
pub use panel::{KEPT_NODES, TabsOfTree, reading};
pub(crate) use service::Press;
pub use service::{Move, Pending, Presses, Refresh, ToolWindowRequests, tool_windows};
pub use speed_search::{SPEED_SEARCH, search_key};
pub(crate) use statuses::color as status_color;
pub use table_view::{column_key, table_row_key};
pub use trouble::{REMEDY_ID, RESTART_ID, TROUBLE_ID, trouble_key};
pub use view::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID, KIND_ID, MENUS, MINIMIZE_ID, PLATE_ID, ROW_ICON_ID, action_key,
    content_key, content_tab_key, failed_key, minimize_key, options_key, row_key, rows_key,
    title_key, whose_key,
};
pub(crate) use view::{check_box, expand};

use crate::{
    bell::{Bell, Inbox, forward},
    editor::{language::windows::FIND_WINDOW, menu::marks::Marks},
    key_contexts,
    plugin::{
        COLLAPSE_ALL, EXPAND_SELECTED, EXPAND_SELECTED_STOPPED, NEXT_TOOL_WINDOW_TAB,
        PREVIOUS_TOOL_WINDOW_TAB, SHOW_CUT,
    },
    project::Project,
    shell::{Focus, away},
    window::{Done, Scene, State},
};
use panel::{Answer, Has, Panel, Requester};

#[cfg(test)]
mod tests;

/// The state of the tool windows of the window.
#[derive(Default)]
pub struct ToolWindows {
    /// The windows of the plugins by their ids, made when they are shown or asked something the first time.
    panels: BTreeMap<String, Panel>,
    requester: Option<Requester>,
    answers: Option<async_channel::Receiver<Answer>>,
    /// The factories of the views the built-in plugins draw themselves, by plugin (docs/decisions/0052).
    pub native_views: Vec<NativeViews>,
    /// The commands the handlers of the plugins pass to their views.
    view_requests: Vec<native::ViewRequests>,
    /// The news of the plugins about the buttons of their windows.
    button_changes: Vec<Inbox<()>>,
    /// Rings the window: the waker the native views get.
    bell: Bell,
    /// What the window does for the native views (docs/decisions/0163).
    host: Option<std::rc::Rc<host::Host>>,
    /// The files and the directories that Cut of the window Project took, a path on a line, until Paste moves them or Copy
    /// takes others (UI-23, U10, `ui.show-cut`): the rows of the trees with these paths are muted.
    cut: Option<String>,
    /// How the levels of the trees look (U7).
    levels: options::Levels,
    /// What the directories are marked as (U36).
    marks: std::sync::Arc<Marks>,
    /// The files with errors (U37), and the news of them.
    errors: Errors,
    diagnosed: Option<Inbox<std::collections::BTreeSet<String>>>,
    /// The menu of the right button while it is open (UI-23).
    menu: Option<menu::OpenMenu>,
    /// The plugins that may do less now, and the ones that may do more: a bar in their windows says what they may not.
    allowed: Vec<Inbox<webcyclone_core::PluginId>>,
    /// The commands of windows that ended with an error, until it is known whether the window itself shows it.
    failed: Vec<(String, ApiError)>,
    /// Whether the project was trusted when the window looked last.
    was_trusted: bool,
    /// The news of version control: the trees are drawn again with the new statuses (GIT-1).
    statuses: Option<Inbox<std::collections::BTreeSet<webcyclone_core::VcsUpdate>>>,
}

impl ToolWindows {
    pub fn of(project: &Project, mut native_views: Vec<NativeViews>, bell: &Bell) -> Self {
        let (requester, answers) =
            Requester::new(project.calls.clone(), project.runtime.clone(), bell.clone());
        Self {
            view_requests: native::requests(&mut native_views, project, bell),
            button_changes: native::button_changes(&mut native_views, project, bell),
            statuses: Some(forward(
                &*project.runtime,
                bell,
                project.services.vcs.subscribe(),
                |updates| Box::pin(updates.next()),
            )),
            diagnosed: Some(forward(
                &*project.runtime,
                bell,
                project.services.diagnostics.subscribe(),
                |paths| Box::pin(paths.next()),
            )),
            allowed: [
                project.registry.subscribe_narrowed(),
                project.registry.subscribe_widened(),
            ]
            .map(|plugins| {
                forward(&*project.runtime, bell, plugins, |plugins| {
                    Box::pin(async move { plugins.recv().await.ok() })
                })
            })
            .into(),
            errors: Errors::of(&project.services.diagnostics.files()),
            native_views,
            bell: bell.clone(),
            host: Some(host::Host::of(project, bell)),
            requester: Some(requester),
            answers: Some(answers),
            ..Self::default()
        }
    }

    /// Whether the window `id` has a button at the edge of the window: its plugin may say that it has none now.
    pub fn has_button(&self, id: &str) -> bool {
        self.native_views
            .iter()
            .all(|views| views.buttons().has(id))
    }

    /// Whether a file has errors, or a file below a directory (U37).
    pub fn has_errors(&self, path: &str) -> bool {
        self.errors.are_in(path)
    }

    /// The rows are drawn again with what is known of their paths now.
    fn draw_the_rows_anew(&mut self) {
        for panel in self.panels.values_mut() {
            panel.version = panel.version.wrapping_add(1);
        }
    }

    /// What the directories are marked as (U36).
    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    /// The path that Cut of the window Project took and Paste has not moved yet (UI-23).
    pub fn cut(&self) -> Option<&str> {
        self.cut.as_deref()
    }

    /// The path of the directory that is selected in the window `id`, empty for the root of the project (UI-68).
    pub fn selected_directory(&self, id: &str) -> Option<String> {
        self.panel(id)?.selected_directory()
    }

    /// Starts the read of what the window `id` shows, as its panel has it (docs/decisions/0107): the calls of the
    /// plugin start now, the future makes their answers into what the panel draws. `None`: there is no such window.
    pub fn read(
        &mut self,
        project: &Project,
        id: &str,
        request: &reading::ReadRequest,
    ) -> Option<Result<(reading::Reading, reading::Read), reading::ReadRefusal>> {
        let requester = self.requester.clone()?;
        let panel = panel_of(self, project, id)?;
        Some(panel.read(request, &requester))
    }

    /// Whether the menu of the right button is open: it goes to the layer [`MENUS`] of the root of the window.
    pub fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    fn panel(&self, id: &str) -> Option<&Panel> {
        self.panels.get(id)
    }

    /// Whether a selected path of a window is a directory; `None`: it is not selected there.
    pub(crate) fn is_a_directory(&self, window: &str, path: &str) -> Option<bool> {
        let selected = self.panel(window)?.selected_paths();
        let mut selected = selected.into_iter();
        selected.find_map(|(own, is_directory)| (own == path).then_some(is_directory))
    }
}

/// The scenes of the tool windows, for `--scene` (`docs/plans/stage-r/evidence/r2-…`, `scripts/benchmark/r2.txt`).
pub const SCENES: &[Scene] = &[
    ("r2-project", |s| scene_project(s, false)),
    ("r2-project-dark", |s| scene_project(s, true)),
    ("r2-kinds", |s| scene_kinds(s, false)),
    ("r2-kinds-dark", |s| scene_kinds(s, true)),
    ("r2-git", |s| scene_git(s, false)),
    ("r2-git-dark", |s| scene_git(s, true)),
    ("s2-commit", |s| scene_commit(s, false)),
    ("s2-commit-dark", |s| scene_commit(s, true)),
    ("s2-shelf", |s| scene_shelf(s, false)),
    ("s2-shelf-dark", |s| scene_shelf(s, true)),
    // On a repository with a log of 50 thousand commits (scripts/benchmark/log-repository.sh).
    ("s5-project", |s| scene_project(s, false)),
    ("s5-log", |s| scene_log(s, false)),
    ("s5-log-dark", |s| scene_log(s, true)),
    ("s5-console", |s| scene_console(s, false)),
    ("s5-console-dark", |s| scene_console(s, true)),
    ("r2-tree-100k", |s| scene_big(s, sample::TREE)),
    ("r2-table-100k", |s| scene_big(s, sample::TABLE)),
];

/// The window of the project tree as the project opens it, in a theme: its root, a file of the top of the project
/// selected (the plugin selects it as `tool-windows.select` does).
fn scene_project(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let _ = project
            .host
            .tool_windows
            .select(PROJECT.into(), "package.json".into());
    }
}

/// The window Git of the built-in plugin `git` in a theme: the log of the repository the project is in.
fn scene_git(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let _ = project.host.tool_windows.show(GIT.into(), false);
    }
}

/// The window Git with the focus in its log, or with its console in front (RS-5, UI-25).
fn scene_log(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let _ = project.host.tool_windows.show(GIT.into(), true);
    }
}

fn scene_console(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        project.runner.run_with("git.show-console", Vec::new());
    }
}

/// The window Commit of the built-in plugin `git` in a theme: its tab Commit, or its tab Shelf (RS-2, UI-27).
fn scene_commit(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        let _ = project.host.tool_windows.show(COMMIT.into(), true);
    }
}

fn scene_shelf(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    if let Some(project) = &s.project {
        project.runner.run_with("git.show-shelf", Vec::new());
    }
}

/// The window Commit of the built-in plugin `git`.
const COMMIT: &str = "git.commit-window";

/// The window Git of the built-in plugin `git`.
const GIT: &str = "git.log";

/// The window Project of the built-in plugin `project-tree`.
const PROJECT: &str = "project-tree.project";

/// A window of each kind of the sample plugin, in a theme: the tree at the left, the form at the right, the table at
/// the bottom.
fn scene_kinds(s: &mut State, dark: bool) {
    crate::window::set_dark(s, dark);
    let size = sample::Size::default();
    show_sample(s, size, &[sample::TREE, sample::FORM, sample::TABLE]);
    if let Some(project) = &s.project {
        let _ = project
            .host
            .tool_windows
            .select(sample::TREE.into(), "dir-2".into());
    }
}

/// The tree or the table of the sample plugin with 100 thousand rows, for the benchmark of its scrolling.
fn scene_big(s: &mut State, window: &str) {
    let size = sample::Size {
        top: 100_000,
        children: 3,
        rows: 100_000,
        vcs: false,
    };
    show_sample(s, size, &[window]);
}

fn show_sample(s: &mut State, size: sample::Size, windows: &[&str]) {
    let Some(project) = &s.project else {
        return;
    };
    let errors = sample::register(
        &project.registry,
        &project.host,
        size,
        sample::SampleLog::default(),
    );
    project.messages.not_used(errors);
    for window in windows {
        let _ = project.host.tool_windows.show((*window).into(), false);
    }
}

/// The content of the tool window `id` in its place, with its title.
pub fn content(s: &State, cx: &mut Cx<State>, id: &str) -> El {
    view::content(s, cx, id)
}

/// What plugins asked of the content of their windows: refreshes and selections (the moves are the shell's).
pub fn requests(s: &mut State, pending: Pending, _tx: &mut Tx) -> bool {
    let Some(project) = s.project.clone() else {
        return false;
    };
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return false;
    };
    let mut changed = false;
    for (window, refresh) in &pending.refreshes {
        if let Some(panel) = panel_of(tool_windows, &project, window) {
            panel.refresh(refresh, &requester);
            changed = true;
        }
    }
    for (window, node) in &pending.selections {
        if let Some(panel) = panel_of(tool_windows, &project, window) {
            panel.select(node, &requester);
            changed = true;
        }
    }
    changed
}

/// The panel of a window of the registry, made the first time it is needed; another one when the plugin of the window
/// registered it again.
fn panel_of<'a>(
    tool_windows: &'a mut ToolWindows,
    project: &Project,
    id: &str,
) -> Option<&'a mut Panel> {
    let entry = project.registry.find::<ToolWindow>(id)?;
    let current = tool_windows
        .panels
        .get(id)
        .is_some_and(|panel| std::sync::Arc::ptr_eq(&panel.entry, &entry));
    if !current {
        let mut panel = Panel::new(entry, &project.registry);
        panel.tabs = project.tabs_of_tree(id);
        tool_windows.panels.insert(id.to_owned(), panel);
    }
    tool_windows.panels.get_mut(id)
}

/// The marks of the directories as the settings have them now (U36). The window Project is asked for its rows again when
/// what is excluded is hidden from now on or shown, and when it is hidden and something else is excluded (U7). Whether
/// anything changed.
fn follow_the_marks(tool_windows: &mut ToolWindows, project: &Project) -> bool {
    let marks = tool_windows.marks.read(project);
    let are_new = marks.is_some();
    if let Some(marks) = marks {
        tool_windows.marks = std::sync::Arc::new(marks);
        tool_windows.draw_the_rows_anew();
    }
    let hides = options::hides_excluded(project);
    let Some(requester) = &mut tool_windows.requester else {
        return are_new;
    };
    if hides == requester.hidden.is_some() && !(hides && are_new) {
        return are_new;
    }
    requester.hidden = hides.then(|| tool_windows.marks.clone());
    if let Some(panel) = tool_windows.panels.get_mut(options::PROJECT) {
        panel.refresh(&Refresh::Window, requester);
    }
    true
}

/// The window asks for its content, and a native one makes its view. Returns whether anything changed.
fn display(
    tool_windows: &mut ToolWindows,
    project: &Project,
    id: &str,
    requester: &Requester,
) -> bool {
    if panel_of(tool_windows, project, id).is_none() {
        return false;
    }
    let ToolWindows {
        panels,
        native_views,
        bell,
        host,
        ..
    } = tool_windows;
    let (Some(panel), Some(host)) = (panels.get_mut(id), host) else {
        return false;
    };
    let maker = ViewMaker {
        views: native_views,
        host: host.clone(),
        bell,
        registry: &project.registry,
    };
    let plugin = panel.entry.plugin.to_string();
    panel.display(true, requester, |id| maker.make(id, "", &plugin))
}

/// Makes the view of a window that stays hidden: what its plugin passes to it does not wait until someone looks at it.
pub fn make_behind(s: &mut State, id: &str) {
    if let (Some(project), Some(requester)) = (&s.project, s.tool_windows.requester.clone()) {
        display(&mut s.tool_windows, project, id, &requester);
    }
}

/// The command that shows and hides the window ended with an error. The window opened without waiting for it: when the
/// code of the plugin is only being loaded there is nothing to say, and when the window itself says what is wrong, the
/// person does not read it twice (docs/decisions/0213).
pub(crate) fn command_failed(s: &mut State, window: &str, error: ApiError) {
    if !panel::is_loading(&error) {
        s.tool_windows.failed.push((window.to_owned(), error));
    }
}

/// Says the errors of the commands of the windows that do not show them themselves.
fn say_what_failed(tool_windows: &mut ToolWindows, project: &Project, shown: &[String]) {
    for (window, error) in std::mem::take(&mut tool_windows.failed) {
        let panel = tool_windows.panels.get(&window);
        let has = panel.filter(|_| shown.contains(&window)).map(Panel::has);
        match has {
            Some(Has::NothingYet) => tool_windows.failed.push((window, error)),
            Some(Has::Trouble) => {}
            Some(Has::Content) | None => project.messages.command_failed(error),
        }
    }
}

/// The person has trusted the project: the windows whose plugins wanted that are asked for their content again.
fn ask_after_the_trust(tool_windows: &mut ToolWindows, project: &Project) {
    let is_trusted = project.trust.is_trusted();
    if !std::mem::replace(&mut tool_windows.was_trusted, is_trusted) && is_trusted {
        let waited = tool_windows.panels.values().filter(|panel| {
            let trouble = panel.trouble();
            trouble.is_some_and(crate::remedy::waits_for_trust)
        });
        for panel in waited {
            let windows = &project.host.tool_windows;
            let _ = windows.refresh(panel.id().to_owned(), None);
        }
    }
}

pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(project) = s.project.clone() else {
        return false;
    };
    let shown = s.shell.shown.clone();
    let row_height = s.look.measures().row;
    let tool_windows = &mut s.tool_windows;
    let mut changed = follow_the_marks(tool_windows, &project);
    for changes in &tool_windows.button_changes {
        changed |= !changes.drain().is_empty();
    }
    let Some(requester) = tool_windows.requester.clone() else {
        return false;
    };
    // The windows in front of their places ask for their content; the others stop asking.
    for id in &shown {
        changed |= display(tool_windows, &project, id, &requester);
    }
    for (id, panel) in &mut tool_windows.panels {
        if !shown.contains(id) {
            panel.displayed = false;
        }
    }
    // What the plugins answered.
    if let Some(answers) = &tool_windows.answers {
        let answers: Vec<Answer> = std::iter::from_fn(|| answers.try_recv().ok()).collect();
        for answer in answers {
            let window = match &answer {
                Answer::Level { window, .. }
                | Answer::Text { window, .. }
                | Answer::Page { window, .. }
                | Answer::Form { window, .. } => window.clone(),
            };
            if let Some(panel) = tool_windows.panels.get_mut(&window) {
                panel.answered(answer, &requester);
                changed = true;
            }
        }
    }
    say_what_failed(tool_windows, &project, &shown);
    for plugins in &tool_windows.allowed {
        changed |= !plugins.drain().is_empty();
    }
    ask_after_the_trust(tool_windows, &project);
    // New statuses of version control: the rows of the trees are built again with their colors.
    let news = tool_windows
        .statuses
        .as_ref()
        .map(Inbox::drain)
        .unwrap_or_default();
    let statuses = news.iter().flatten().any(|update| {
        matches!(
            update,
            webcyclone_core::VcsUpdate::Statuses | webcyclone_core::VcsUpdate::Provider
        )
    });
    let diagnosed = tool_windows.diagnosed.as_ref().map(Inbox::drain);
    let diagnosed: Vec<String> = diagnosed.into_iter().flatten().flatten().collect();
    let mut errors = false;
    for path in diagnosed {
        let published = project.services.diagnostics.of(&path);
        errors |= tool_windows.errors.said(&path, &published);
    }
    if statuses || errors {
        tool_windows.draw_the_rows_anew();
        changed = true;
    }
    // The tables in sight ask for the pages around the rows in sight.
    for panel in tool_windows.panels.values_mut() {
        changed |= table_view::follow_scroll(panel, &requester, row_height);
    }
    // The commands the handlers of the plugins pass to their views, and what the views learnt on their threads.
    let places = &s.shell.places;
    changed |= native::poll(tool_windows, &s.editor, places.focus(), places.last(), now);
    // Expand Selected that stopped at its limit is said as a notification of the core (UI-13).
    let stopped = tool_windows
        .panels
        .values_mut()
        .any(|panel| std::mem::take(&mut panel.unfold_stopped));
    if stopped {
        let limit = MessageArgument {
            name: "limit".into(),
            value: UNFOLD_LIMIT.to_string(),
        };
        let notifications = &project.services.notifications;
        let _ = notifications.show(EXPAND_SELECTED_STOPPED.into(), vec![limit]);
    }
    let levels = options::Levels::of(&project);
    if std::mem::replace(&mut s.tool_windows.levels, levels) != levels {
        s.tool_windows.draw_the_rows_anew();
        changed = true;
    }
    // Who went elsewhere looks for nothing any more (U6).
    let places = &s.shell.places;
    for (id, panel) in &mut s.tool_windows.panels {
        changed |= !places.has_focus(id) && panel.close_search();
    }
    let in_place: Vec<String> = shown.into_iter().filter(|id| !places.is_away(id)).collect();
    let away: Vec<String> = places.away().map(|it| it.id.clone()).collect();
    changed |= in_window(s, &in_place, |id| !away.iter().any(|it| it == id), tx);
    changed
}

/// What a window of the system does for the tool windows `shown` in it, with the elements it has: the scrolling and the
/// focus of one window do not reach another (U25). `is_of` says which views' wishes it does.
fn in_window(s: &mut State, shown: &[String], is_of: impl Fn(&str) -> bool, tx: &mut Tx) -> bool {
    for id in shown {
        if let Some(view) = s.tool_windows.panel(id).and_then(Panel::native_view) {
            let settle = std::panic::AssertUnwindSafe(|| view.settle(tx));
            let _ = std::panic::catch_unwind(settle);
        }
    }
    let mut changed = view::reveal(s, shown, tx);
    if let Some(host) = s.tool_windows.host.clone() {
        for wanted in host.take_commands(&is_of) {
            native::run_wanted(s, &host, wanted, tx);
            changed = true;
        }
        for wanted in host.take_menus(&is_of) {
            native::open_wanted_menu(s, &host, wanted, tx);
            changed = true;
        }
    }
    native::focus_inside(s, shown, tx);
    changed
}

/// The frame of the window of the system that a tool window has of its own (U25).
pub(crate) fn poll_away(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    in_window(s, &[id.to_owned()], |view| view == id, tx)
}

/// The keys of a tree, a list or a table that has the focus are handled by its element (`view`); here the keys that
/// reach the window with the focus elsewhere: none.
pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// Whether the content of the window handles the keys itself: the rows of a tree, a list or a table, a text, a form. Not
/// a native view, which has a focus of its own.
pub fn hears_keys(s: &State, window: &str) -> bool {
    let entry = s
        .project
        .as_ref()
        .and_then(|project| project.registry.find::<ToolWindow>(window));
    entry.is_some_and(|entry| !matches!(entry.value.content, ContentKind::Native(_)))
}

/// What the input method composed (`App::on_ime`): the native view with the focus takes it, such as the terminal, which
/// draws its own caret (`El::ime_cursor`, station R5). Returns whether a view took it.
pub fn ime(s: &mut State, ime: &rune::Ime, _tx: &mut Tx) -> bool {
    let id = match s.shell.places.focus() {
        Focus::ToolWindow(id) => id,
        // The tab of a view in the editors (U28).
        Focus::Editors => {
            let front = s.editor.front_view().map(|tab| &tab.native);
            return matches!(front, Some(Native::View(view)) if view.ime(ime));
        }
        Focus::Elsewhere => return false,
    };
    let Some(panel) = s.tool_windows.panels.get_mut(id) else {
        return false;
    };
    let took = panel.native_view().is_some_and(|view| view.ime(ime));
    if took {
        panel.version = panel.version.wrapping_add(1);
    }
    took
}

/// Every node that the plugin of a tree wants expanded is expanded (NV-84).
pub(crate) fn expand_all(s: &mut State, window: &str) {
    let tool_windows = &mut s.tool_windows;
    if let Some(requester) = tool_windows.requester.clone()
        && let Some(panel) = tool_windows.panels.get_mut(window)
    {
        panel.expand_all(&requester);
    }
}

/// The commands of the plugin of the editor about the rows: the search in them, New ▸ and the menu "⋮" of the window
/// Project. A key and a menu run them alike, so the part `menu` of the editor hands them on. `false`: it is another one.
pub(crate) fn run_for_the_rows(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        NEW_IN_PROJECT => menu::open_new(s, tx),
        SPEED_SEARCH => {
            let last = s.shell.places.last().map(str::to_owned);
            if let Some(id) = last
                && let Some(panel) = s.tool_windows.panels.get_mut(&id)
            {
                panel.open_search();
                take_focus(s, &id, tx);
            }
        }
        command => return options::run(s, command, tx),
    }
    true
}

/// The commands of the plugin `ui` of the tool windows (`ui.expand-selected`, `ui.collapse-all`, `ui.show-cut`, the
/// tabs of the content).
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    if [NEXT_TOOL_WINDOW_TAB, PREVIOUS_TOOL_WINDOW_TAB].contains(&command)
        && s.shell.places.last() == Some(FIND_WINDOW)
    {
        // The core draws the tabs of the tool window Find itself (N6).
        let by = if command == NEXT_TOOL_WINDOW_TAB {
            1
        } else {
            -1
        };
        crate::find_window::step_tab(s, by, tx);
        return Done::Did(Ok(()));
    }
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return Done::NotMine(args);
    };
    // The tool window that has the focus, or had it last: the shell keeps it, for its own commands too.
    let focused = s
        .shell
        .places
        .last()
        .and_then(|id| tool_windows.panels.get_mut(id));
    match command {
        EXPAND_SELECTED => {
            if let Some(panel) = focused {
                panel.unfold_selected(&requester);
            }
            Done::Did(Ok(()))
        }
        COLLAPSE_ALL => {
            if let Some(panel) = focused {
                panel.collapse_all(&requester);
            }
            Done::Did(Ok(()))
        }
        NEXT_TOOL_WINDOW_TAB | PREVIOUS_TOOL_WINDOW_TAB => {
            let by = if command == NEXT_TOOL_WINDOW_TAB {
                1
            } else {
                -1
            };
            // The element that had the focus went with its tab: the window keeps the focus (UI-25).
            if focused.is_some_and(|panel| panel.step_tab(by))
                && let Some(id) = s.shell.places.last().map(str::to_owned)
            {
                take_focus(s, &id, tx);
            }
            Done::Did(Ok(()))
        }
        SHOW_CUT => {
            let path = args.iter().find(|arg| arg.name == "path");
            let path = match path.map(|arg| &arg.value) {
                Some(Value::Text(path)) => path.clone(),
                _ => String::new(),
            };
            tool_windows.cut = (!path.is_empty()).then_some(path);
            for panel in tool_windows.panels.values_mut() {
                panel.version = panel.version.wrapping_add(1);
            }
            Done::Did(Ok(()))
        }
        _ => Done::NotMine(args),
    }
}

/// What the conditions of commands see in the tool window `id` as if the focus was in it: a button of its title runs
/// its command so, wherever the focus is, and the keymap (R4) asks it for the window with the focus.
pub fn context_keys(s: &State, id: &str) -> ContextKeys {
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    let Some(panel) = s.tool_windows.panel(id) else {
        keys.set(key_contexts::TOOL_WINDOW, id);
        return keys;
    };
    let window = &panel.entry.value;
    let content = match window.content {
        ContentKind::Tree => "tree",
        ContentKind::List => "list",
        ContentKind::Text => "text",
        ContentKind::Native(_) => "native",
        ContentKind::Table(_) => "table",
        ContentKind::Form => "form",
    };
    keys.set(key_contexts::TOOL_WINDOW, window.id.clone());
    keys.set(key_contexts::TOOL_WINDOW_CONTENT, content);
    // The key of a window that takes the keys (`native-content.key-context`).
    if let ContentKind::Native(NativeContent {
        key_context: Some(key),
    }) = &window.content
    {
        keys.add(key.clone());
    }
    if let Some(element) = panel.selected_element() {
        keys.set_element(element);
    }
    crate::editor::debugger::add_the_row(id, panel.selected_element().as_deref(), &mut keys);
    let several = panel.several_selected();
    if !several.is_empty() {
        keys.add(key_contexts::SEVERAL_ELEMENTS);
        keys.set_elements(several);
    }
    for kind in panel.selected_kinds() {
        keys.set(key_contexts::PROJECT_ELEMENT, kind.as_str());
    }
    // The core draws the tabs of the tool window Find itself (N6).
    match crate::find_window::front_tab(s).filter(|_| window.id == FIND_WINDOW) {
        Some(tab) => keys.set(key_contexts::TOOL_WINDOW_TAB, tab),
        None => {
            if let Some(tab) = panel.shown_tab() {
                keys.set(key_contexts::TOOL_WINDOW_TAB, tab);
            }
        }
    }
    if id == crate::editor::language::windows::FIND_WINDOW
        && crate::editor::refactor::preview::is_shown(s)
    {
        keys.add(key_contexts::REFACTORING_PREVIEW);
    }
    let front = s
        .editor
        .front()
        .filter(|_| id == crate::navigation::STRUCTURE);
    if front.is_some_and(|tab| tab.parts.test_runs.has_marks()) {
        keys.add(key_contexts::TESTS);
    }
    keys
}

/// The context keys of the tool window with the focus, if the focus is in one: for the keymap and Find Action (R4).
pub fn focused_context_keys(s: &State) -> Option<ContextKeys> {
    match s.shell.places.focus() {
        Focus::ToolWindow(id) => Some(context_keys(s, id)),
        Focus::Editors | Focus::Elsewhere => None,
    }
}

/// The person acts in the tool window: it is the one with the focus from now on, before Rune says so. The places of the
/// shell keep the only record of the focus and of the tool window that had it last: «—», Expand Selected, the keymap and
/// the rows drawn as focused read the same one.
fn acts_in(s: &mut State, window: &str) {
    let focus = Focus::ToolWindow(window.to_owned());
    s.shell.places.focus_moved(focus);
}

/// [`acts_in`] with the focus of Rune in the window.
fn take_focus(s: &mut State, window: &str, tx: &mut Tx) {
    acts_in(s, window);
    away::focus(s, window, content_key(window), tx);
}

/// How the trees of the windows are now, for the next run (REL-3), by window.
pub fn kept_trees(s: &State) -> BTreeMap<String, KeptTree> {
    let panels = s.tool_windows.panels.iter();
    let kept = panels.filter_map(|(id, panel)| Some((id.clone(), panel.kept_tree()?)));
    kept.collect()
}

/// The tabs of the content that the windows show, for the next run (REL-3), by window: not the first one, which a window
/// shows by itself.
pub(crate) fn kept_content_tabs(s: &State) -> Vec<(String, String)> {
    let panels = s.tool_windows.panels.iter();
    let kept = panels.filter_map(|(id, panel)| Some((id.clone(), panel.tab_to_keep()?)));
    kept.collect()
}

/// Shows the tab of the content of a window as it was left (REL-3); a view that is not made yet shows it when it is.
pub(crate) fn restore_content_tab(s: &mut State, id: &str, tab: &str) {
    let Some(project) = s.project.clone() else {
        return;
    };
    if let Some(panel) = panel_of(&mut s.tool_windows, &project, id) {
        panel.select_tab(tab);
    }
}

/// Puts the tree of a window back as it was left (REL-3).
pub fn restore_tree(s: &mut State, id: &str, kept: &KeptTree) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    if let Some(panel) = panel_of(tool_windows, &project, id) {
        panel.restore_tree(kept, &requester);
    }
}
