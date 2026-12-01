//! The dock of the main window: the tool windows on three sides and the editors in its center (UI-2).
//!
//! It is locked: the tool windows are not dragged, and the editor area in its center has a dock of its own
//! that is not ([`crate::editor_area`]). The skin is the one of gpui-kit, the tab bars are ours: the one of
//! gpui-kit always has a menu with `Zoom In`, which is not in the registry, and nothing can be run in the
//! interface that is not in Find Action (UI-4, docs/decisions/0016).
//!
//! A place that is hidden takes no room: the buttons at the edges of the window show it again.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Div, Empty, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Pixels, ScrollHandle, Stateful, Styled as _, Window,
    base::ResizeHandleContext,
    component::{
        ActiveTheme as _, Selectable as _, Sizable as _,
        dock::{
            DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin, DropIndicator,
            NodeId, PanelHandle, TabGroupContext, TabGroupRenderer,
        },
        tab::{Tab, TabBar},
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::editor_area::EDITOR_AREA;

pub(crate) fn dock_area(window: &mut Window, cx: &mut App) -> Entity<DockArea> {
    cx.new(|cx| {
        let renderer = Renderer {
            skin: DockSkin::new(cx),
        };
        DockArea::new("main", None, window, cx).with_renderer(Rc::new(renderer))
    })
}

struct Renderer {
    skin: Rc<DockSkin>,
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

    /// A hidden place is shown again by its buttons at the edge of the window.
    fn closed_dock_extent(&self, _: DockPlacement) -> Pixels {
        px(0.)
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
            scroll: ScrollHandle::new(),
            in_front: Cell::new(None),
        })
    }
}

/// The tool windows of one place, or the editor area.
struct TabGroup {
    skin: Rc<dyn TabGroupRenderer>,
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

    /// The titles of the tool windows of a place; a click brings one to the front. The editor area has
    /// tab bars of its own.
    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut panels = group.panels().iter();
        if panels.any(|panel| panel.panel_name(cx) == EDITOR_AREA) {
            return Empty.into_any_element();
        }
        let active = group.active_ix();
        if self.in_front.replace(Some(active)) != Some(active) {
            self.scroll.scroll_to_item(active);
        }
        let tabs = group.panels().iter().enumerate().map(|(index, panel)| {
            let title = PanelHandle::of(panel).map(|panel| panel.title(window, cx));
            let group = group.clone();
            Tab::new()
                .small()
                .children(title)
                .selected(index == active)
                .on_click(move |_, window, cx| group.select_tab(index, window, cx))
        });
        let tabs: Vec<_> = tabs.collect();
        // The buttons of the window in front (`tool-window.actions`).
        let actions = group.active_panel();
        let actions = actions.and_then(|panel| PanelHandle::of(panel)?.title_suffix(window, cx));
        TabBar::new("tab-bar")
            .track_scroll(&self.scroll)
            .children(tabs)
            .when_some(actions, |bar, actions| bar.suffix(actions))
            .last_empty_space(div().h_full().flex_grow_1().min_w_16())
            // The line before the first tab is at the edge.
            .ml(px(-1.))
            .into_any_element()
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

    /// Never: the dock is locked.
    fn render_drop_indicator(
        &self,
        _: DropIndicator,
        _: &mut Window,
        _: &mut App,
    ) -> Option<AnyElement> {
        None
    }
}
