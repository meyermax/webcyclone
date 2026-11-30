//! The button of the project in the title bar and its list (UI-9, docs/decisions/0046, 0048): the badge and
//! the name of the project of the window; a click, or the command Recent Projects, opens under it the list of
//! projects — Open…, the open projects in the order of the tabs, the recent ones — each with its path and the
//! branch of its repository. The window without a project has no button: the command opens the same list
//! over it, as a dialog. There is one list of projects in the application.

mod badge;
mod branch;
mod list;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, Context, Entity, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Task, TestSupportExt as _, WeakEntity, Window, WindowId,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        popover::Popover,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;

pub use badge::{COLORS as BADGE_COLORS, LETTERS as BADGE_LETTERS};
pub use list::{PROJECT_LIST_ID, PROJECT_LIST_NOTE_ID, ProjectList};

use crate::{project_of, welcome};

/// Element id of the button of the project in the title bar.
pub const PROJECT_BUTTON_ID: &str = "project-button";

/// How long the list looks at the disk for each project: whether its directory is there and its branch. What
/// comes later is not shown; the list never waits for the disk (AR-4).
pub(crate) const LOOK_LIMIT: Duration = Duration::from_secs(1);

/// What the disk says about the directory of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The directory is there.
    pub is_there: bool,
    /// The branch of the repository of the directory, if it has one: its name, or the short hash of a commit.
    pub branch: Option<String>,
}

/// How the list looks at the directory of a project: a task in the background. The tests put another one in
/// ([`look_at_the_disk_with`]).
pub type LookAt = Rc<dyn Fn(PathBuf, &App) -> Task<Look>>;

struct Disk(LookAt);

impl Global for Disk {}

/// From now on the list looks at the disk this way: for the tests, which make the disk slow.
pub fn look_at_the_disk_with(look: LookAt, cx: &mut App) {
    cx.set_global(Disk(look));
}

/// Whether the directory is there and its branch, in the background: nothing of `.git` is kept beyond the
/// list that asked (docs/decisions/0048).
pub(crate) fn look_at(root: PathBuf, cx: &App) -> Task<Look> {
    if let Some(Disk(look)) = cx.try_global::<Disk>() {
        return look(root, cx);
    }
    cx.background_spawn(async move { read_the_disk(&root) })
}

/// What the disk says about a directory, read now: not in the thread that draws (AR-4).
pub fn read_the_disk(root: &Path) -> Look {
    Look {
        is_there: root.is_dir(),
        branch: branch::read(root).map(|branch| branch.text().to_owned()),
    }
}

/// The buttons of the windows of the projects, the ones that wait too.
#[derive(Default)]
struct Buttons(HashMap<WindowId, WeakEntity<ProjectButton>>);

impl Global for Buttons {}

/// The lists that are open, by their windows: the one of the button, or the dialog over the window without a
/// project.
#[derive(Default)]
struct Lists(HashMap<WindowId, WeakEntity<ProjectList>>);

impl Global for Lists {}

/// How a list closes itself where it is open.
pub(crate) type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// The button of the project of a window, in its title bar.
pub struct ProjectButton {
    root: PathBuf,
    /// The name of the directory: the letters and the color of the badge.
    name: SharedString,
    list: Option<Entity<ProjectList>>,
}

/// The button of the project with this root in this window; the window shows it in its title bar.
pub(crate) fn button(root: &Path, window: &mut Window, cx: &mut App) -> Entity<ProjectButton> {
    let here = window.window_handle().window_id();
    let button = cx.new(|_| ProjectButton {
        root: root.to_owned(),
        name: name_of(root).into(),
        list: None,
    });
    let buttons = &mut cx.default_global::<Buttons>().0;
    buttons.retain(|_, button| button.upgrade().is_some());
    buttons.insert(here, button.downgrade());
    button
}

/// The button as a view, for the title bar.
pub(crate) fn title_content(button: &Entity<ProjectButton>) -> AnyView {
    button.clone().into()
}

/// The name of a directory, as the title of its window has it when there is no namesake.
pub(crate) fn name_of(root: &Path) -> String {
    let name = root.file_name().unwrap_or(root.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The command Recent Projects (UI-9): the list under the button of the project of the window; over the window
/// without a project, as a dialog. Open, it stays open.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let button = cx
        .try_global::<Buttons>()
        .and_then(|buttons| buttons.0.get(&here))
        .and_then(WeakEntity::upgrade);
    if let Some(button) = button {
        // One thing over the window at a time: the palette that is open goes.
        if let Some(app) = project_of(here, cx) {
            app.main_window
                .update(cx, |main_window, cx| main_window.close_palette(window, cx));
        }
        button.update(cx, |button, cx| button.open_list(window, cx));
        return;
    }
    welcome::open_palette(window, cx, |close, window, cx| {
        let list = cx.new(|cx| ProjectList::new(here, close, window, cx));
        remember(here, &list, cx);
        (list, list::WIDTH)
    });
}

fn remember(window: WindowId, list: &Entity<ProjectList>, cx: &mut App) {
    let lists = &mut cx.default_global::<Lists>().0;
    lists.retain(|_, list| list.upgrade().is_some());
    lists.insert(window, list.downgrade());
}

/// The list of projects open over a window, if there is one: for the tests and the pictures.
pub fn project_list(window: WindowId, cx: &App) -> Option<Entity<ProjectList>> {
    let list = cx.try_global::<Lists>()?.0.get(&window)?.upgrade()?;
    list.read(cx).is_open().then_some(list)
}

/// The button of the project of a window, if it has one: for the tests.
pub fn project_button(window: WindowId, cx: &App) -> Option<Entity<ProjectButton>> {
    cx.try_global::<Buttons>()?.0.get(&window)?.upgrade()
}

/// Opens the list of projects of a window, as a click on its button does: for the tests and the pictures.
pub fn click_project_button(window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, window, cx| open(window, cx));
}

impl ProjectButton {
    fn open_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.is_some() {
            return;
        }
        let here = window.window_handle().window_id();
        let this = cx.weak_entity();
        // The list says it is closed itself: it calls this in its own update.
        let close: Close = Rc::new(move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.list = None;
                cx.notify();
            });
        });
        let list = cx.new(|cx| ProjectList::new(here, close, window, cx));
        remember(here, &list, cx);
        // The field of the query takes what is typed: a click gives the popover its own focus first.
        window.focus(&list.read(cx).focus(cx), cx);
        self.list = Some(list);
        cx.notify();
    }

    /// Closed from outside the list: a click elsewhere, Escape of the popover.
    fn close_list(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = self.list.take() {
            list.update(cx, |list, _| list.closed());
        }
        cx.notify();
    }

    /// The root of the project, as it was opened.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl Render for ProjectButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The title of the window and of its tab, which tells namesakes apart.
        let here = window.window_handle().window_id();
        let title = crate::tabs::title_of(here, cx).map(SharedString::from);
        let title = title.unwrap_or_else(|| self.name.clone());
        let muted = cx.theme().muted_foreground;
        let arrow = webcyclone_ui::icons::project_arrow().element(cx);
        let is_open = self.list.is_some();
        let trigger = Button::new(PROJECT_BUTTON_ID)
            .ghost()
            .small()
            .tooltip(self.root.display().to_string())
            .accessibility_label(t!("project_button.label", name = title.clone()).into_owned())
            .aria_expanded(is_open)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(badge::badge(&self.name, badge::Size::Button, cx))
                    .child(
                        div()
                            .max_w(px(320.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_sm()
                            .child(title),
                    )
                    .child(arrow.size(px(14.)).text_color(muted)),
            );
        let this = cx.weak_entity();
        let list = self.list.clone();
        // The tab bar of the system lies over everything the window draws, the list too: the list opens below
        // it while it is shown under the title bar (UI-9).
        let under_the_tab_bar = webcyclone_ui::title_bar::draws_the_title_bar(cx)
            && window.tab_bar_visible()
            && !window.is_fullscreen();
        let offset = match under_the_tab_bar {
            true => webcyclone_ui::title_bar::TAB_BAR_HEIGHT + px(4.),
            false => px(4.),
        };
        let popover = Popover::new("project-list-popover")
            .p_0()
            .offset(offset)
            .trigger(trigger)
            .open(is_open)
            .on_open_change(move |open, window, cx| {
                let _ = this.update(cx, |this, cx| match *open {
                    true => this.open_list(window, cx),
                    false => this.close_list(cx),
                });
            })
            .when_some(list, |popover, list| {
                let focus = list.read(cx).focus(cx);
                popover
                    .track_focus(&focus)
                    .content(move |_, _, _| list.clone())
            });
        div()
            .id("project-button-place")
            .test_support()
            .flex()
            .items_center()
            .child(popover)
    }
}
