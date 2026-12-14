//! The dock of the main window: the tool windows on three sides and the editors in its center (UI-2).
//!
//! It is locked: the tool windows are not dragged, and the editor area in its center has a dock of its own
//! that is not ([`crate::editor_area`]). The skin is the one of gpui-kit, the titles of the places are ours:
//! the tab bar of gpui-kit always has a menu with `Zoom In`, which is not in the registry, and nothing can be
//! run in the interface that is not in Find Action (UI-4, docs/decisions/0016).
//!
//! Above a place is the title of the window in front of it, without tabs (UI-11): the windows of the place
//! are the buttons at the edges of the window, which also show a hidden place again; a hidden place takes no
//! room.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Div, Empty, Entity, InteractiveElement as _,
    IntoElement as _, Pixels, Stateful, Styled as _, Window,
    base::ResizeHandleContext,
    component::{
        ActiveTheme as _,
        dock::{
            DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin, DropIndicator,
            NodeId, TabGroupContext, TabGroupRenderer,
        },
    },
    div, px,
};

use crate::tool_windows::ToolWindowPanel;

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
        })
    }
}

/// The tool windows of one place, or the editor area.
struct TabGroup {
    skin: Rc<dyn TabGroupRenderer>,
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

    /// The title of the tool window in front of a place (UI-11). The editor area has tab bars of its own.
    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let in_front = group.active_panel().map(|panel| panel.view());
        let in_front = in_front.and_then(|view| view.downcast::<ToolWindowPanel>().ok());
        match in_front {
            Some(panel) => panel.update(cx, |panel, cx| panel.render_title(window, cx)),
            None => Empty.into_any_element(),
        }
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
