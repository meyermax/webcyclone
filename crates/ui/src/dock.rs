//! The dock of the main window: the skin of gpui-kit with tab bars of our own.
//!
//! The tab bar of gpui-kit always has a menu with `Zoom In`, which is not in the registry, and nothing
//! can be run in the interface that is not in Find Action (UI-4, docs/decisions/0016). Ours has the tabs
//! and the buttons that hide and show the places around the editor.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Div, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Pixels, ScrollHandle, SharedString, Stateful,
    Styled as _, WeakEntity, Window,
    base::ResizeHandleContext,
    component::{
        ActiveTheme as _, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        dock::{
            DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin, NodeId, PaneNode,
            PaneRef, PanelHandle, TabGroupContext, TabGroupRenderer,
        },
        h_flex,
        tab::{Tab, TabBar},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;

use crate::main_window::MainWindow;

/// Element id of the button that hides and shows a place around the editor.
fn toggle_id(placement: DockPlacement) -> SharedString {
    format!("toggle-dock:{placement:?}").into()
}

pub(crate) fn dock_area(
    main_window: WeakEntity<MainWindow>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<DockArea> {
    cx.new(|cx| {
        let renderer = Renderer {
            skin: DockSkin::new(cx),
            buttons: ToggleButtons {
                dock: cx.weak_entity(),
                main_window,
            },
        };
        DockArea::new("main", None, window, cx).with_renderer(Rc::new(renderer))
    })
}

struct Renderer {
    skin: Rc<DockSkin>,
    buttons: ToggleButtons,
}

impl DockAreaRenderer for Renderer {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.skin.frame(window, cx)
    }

    fn split_frame(
        &self,
        node: NodeId,
        axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.skin.split_frame(node, axis, window, cx)
    }

    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.skin.center_frame(window, cx)
    }

    fn render_split_handle(
        &self,
        handle: &ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.skin.render_split_handle(handle, window, cx)
    }

    fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
        self.skin.closed_dock_extent(placement)
    }

    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.skin.render_dock(dock, content, window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(TabGroup {
            skin: self.skin.tab_group_renderer(),
            buttons: self.buttons.clone(),
            scroll: ScrollHandle::new(),
            in_front: Cell::new(None),
        })
    }
}

/// One group of tabs.
struct TabGroup {
    skin: Rc<dyn TabGroupRenderer>,
    buttons: ToggleButtons,
    scroll: ScrollHandle,
    /// The tab in front in the last frame: another one is scrolled into view.
    in_front: Cell<Option<usize>>,
}

impl TabGroupRenderer for TabGroup {
    /// The frame of the skin would also handle the actions of its menu.
    fn frame(&self, _: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        div().id("tab-group").bg(cx.theme().background)
    }

    fn content_frame(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.skin.content_frame(group, window, cx)
    }

    /// The panels are neither dragged nor closed: the dock is locked.
    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let is_collapsed = group.is_collapsed();
        let active = group.active_ix();
        if self.in_front.replace(Some(active)) != Some(active) {
            self.scroll.scroll_to_item(active);
        }
        let tabs = group.panels().iter().enumerate().map(|(index, panel)| {
            let title = PanelHandle::of(panel).map(|panel| panel.title(window, cx));
            let (group, buttons) = (group.clone(), self.buttons.clone());
            Tab::new()
                .children(title)
                // The tabs of a hidden place are a way to show it again.
                .selected(index == active && !is_collapsed)
                .on_click(move |_, window, cx| {
                    group.select_tab(index, window, cx);
                    if is_collapsed {
                        // The other places have no tabs when they are hidden.
                        buttons.toggle(DockPlacement::Bottom, window, cx);
                    }
                })
        });
        let tabs: Vec<_> = tabs.collect();

        let buttons = [DockPlacement::Left, DockPlacement::Bottom];
        let buttons = buttons.map(|placement| self.buttons.button(placement, group, cx));
        let leading: Vec<_> = buttons.into_iter().flatten().collect();
        let trailing = match is_collapsed {
            true => None,
            false => self.buttons.button(DockPlacement::Right, group, cx),
        };
        let has_leading = !leading.is_empty();
        let bar = TabBar::new("tab-bar")
            .track_scroll(&self.scroll)
            .when(has_leading, |bar| {
                // One line between the buttons and the first tab, not two.
                let end = bar_end(cx).border_r_1().right(px(-1.));
                bar.prefix(end.children(leading))
            })
            .children(tabs)
            .last_empty_space(div().h_full().flex_grow_1().min_w_16())
            .when_some(trailing, |bar, button| {
                bar.suffix(bar_end(cx).border_l_1().child(button))
            });
        // Without the buttons the first tab is at the edge, the line before it is cut off.
        let edge = if has_leading { px(0.) } else { px(-1.) };
        bar.ml(edge).into_any_element()
    }

    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.skin.render_active_panel(panel, group, window, cx)
    }
}

/// A part of a tab bar that is not a tab.
fn bar_end(cx: &App) -> Div {
    h_flex()
        .h_full()
        .px_2()
        .gap_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().tab_bar)
}

/// The buttons that hide and show the places around the editor: the ones at the sides are next to the
/// editor, the one of the bottom is in the bottom itself.
#[derive(Clone)]
struct ToggleButtons {
    dock: WeakEntity<DockArea>,
    main_window: WeakEntity<MainWindow>,
}

impl ToggleButtons {
    /// The button of a place, if it belongs into the tab bar of this group.
    fn button(
        &self,
        placement: DockPlacement,
        group: &TabGroupContext,
        cx: &App,
    ) -> Option<Button> {
        let dock = self.dock.upgrade()?;
        let dock = dock.read(cx);
        if !dock.is_dock_collapsible(placement) {
            return None;
        }
        let is_open = dock.is_dock_open(placement);
        let (home, icon) = match (placement, is_open) {
            (DockPlacement::Left, true) => (DockPlacement::Center, IconName::PanelLeft),
            (DockPlacement::Left, false) => (DockPlacement::Center, IconName::PanelLeftOpen),
            (DockPlacement::Right, true) => (DockPlacement::Center, IconName::PanelRight),
            (DockPlacement::Right, false) => (DockPlacement::Center, IconName::PanelRightOpen),
            (DockPlacement::Bottom, true) => (DockPlacement::Bottom, IconName::PanelBottom),
            (DockPlacement::Bottom, false) => (DockPlacement::Bottom, IconName::PanelBottomOpen),
            (DockPlacement::Center, _) => return None,
        };
        if first_group(dock.layout(home)?.root()) != Some(group.node()) {
            return None;
        }
        let text = match is_open {
            true => t!("dock.collapse"),
            false => t!("dock.expand"),
        };
        let buttons = self.clone();
        let button = Button::new(toggle_id(placement))
            .icon(icon)
            .xsmall()
            .ghost()
            .tab_stop(false)
            .tooltip(text)
            .on_click(move |_, window, cx| buttons.toggle(placement, window, cx));
        Some(button)
    }

    fn toggle(&self, placement: DockPlacement, window: &mut Window, cx: &mut App) {
        // The buttons go with the window.
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.toggle_dock(placement, window, cx);
        });
    }
}

/// Nothing is split, so there is one group of tabs in a place.
fn first_group(node: &PaneNode) -> Option<NodeId> {
    match node.kind() {
        PaneRef::Tabs { .. } => Some(node.id()),
        PaneRef::Split { children, .. } => children.first().and_then(first_group),
    }
}
