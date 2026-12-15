//! The places of the main window: the tool windows on three sides and the editors between them (UI-2), laid out as
//! the reference lays them out (UI-16, docs/decisions/0142).
//!
//! Two docks of gpui-kit, one in the other. The bottom place is the bottom dock of the outer one, so it takes the
//! whole width between the columns of buttons; the center of the outer dock is the inner one, whose side docks are
//! the left and the right places and whose center is the editor area. A side place so ends where the bottom place
//! begins. gpui-kit lays out its docks in one way only — the side docks the whole height, the bottom one between
//! them — and its copy in `third_party` is not changed for this (docs/decisions/0110).
//!
//! The docks are locked: the tool windows are not dragged, and the editor area has a dock of its own that is not
//! ([`crate::editor_area`]). The skin is the one of gpui-kit, the titles of the places are ours: the tab bar of
//! gpui-kit always has a menu with `Zoom In`, which is not in the registry, and nothing can be run in the
//! interface that is not in Find Action (UI-4, docs/decisions/0016).
//!
//! Above a place is the title of the window in front of it, without tabs (UI-11): the windows of the place are the
//! buttons at the edges of the window, which also show a hidden place again; a hidden place takes no room.
//!
//! Every place and the editor area is a card with rounded corners on the underlay of the window, apart from the
//! others by a gap ([`island`]). The edge of a place is dragged in the gap; it draws no line.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Axis, Context, Div, Empty, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement as _, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Render, Stateful, Styled as _, TestSupportExt as _,
    WeakEntity, Window,
    base::{HandleEdge, LayoutDirection, ResizeHandleContext, ResizeHandleState, resize_handle},
    canvas,
    component::{
        ActiveTheme as _,
        dock::{
            BasePanel, DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin,
            DropIndicator, NodeId, Panel, PanelEvent, TabGroupContext, TabGroupRenderer,
            panel_handle,
        },
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{editor_area::EditorArea, look, tool_windows::ToolWindowPanel};

/// What the window is told when a person dragged the edge of a place until it closed or opened.
pub(crate) type Toggled = Rc<dyn Fn(DockPlacement, &mut Window, &mut App)>;

/// The two docks of the main window.
pub(crate) struct Places {
    /// The bottom place, with [`Upper`] in its center.
    pub(crate) outer: Entity<DockArea>,
    /// The left and the right place, with the editor area in its center.
    pub(crate) upper: Entity<DockArea>,
}

impl Places {
    pub(crate) fn new(
        editors: Entity<EditorArea>,
        toggled: Toggled,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let upper = dock_area("upper", Center::Card, toggled.clone(), window, cx);
        upper.update(cx, |upper, cx| {
            upper.set_locked(true, window, cx);
            let center = panel_handle(editors.clone());
            upper.add_panel_view(center, DockPlacement::Center, None, window, cx);
        });
        let center = cx.new(|_| Upper {
            area: upper.clone(),
            editors,
        });
        let outer = dock_area("main", Center::Inner, toggled, window, cx);
        outer.update(cx, |outer, cx| {
            outer.set_locked(true, window, cx);
            outer.add_panel_view(
                panel_handle(center),
                DockPlacement::Center,
                None,
                window,
                cx,
            );
        });
        Self { outer, upper }
    }

    /// The dock of a place: the outer one for the bottom, the inner one for the sides and the editors.
    pub(crate) fn of(&self, placement: DockPlacement) -> &Entity<DockArea> {
        match placement {
            DockPlacement::Bottom => &self.outer,
            DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => &self.upper,
        }
    }
}

/// What the center of a dock is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Center {
    /// The editors: a card.
    Card,
    /// The inner dock, whose places and editors are the cards.
    Inner,
}

fn dock_area(
    id: &'static str,
    center: Center,
    toggled: Toggled,
    window: &mut Window,
    cx: &mut App,
) -> Entity<DockArea> {
    cx.new(|cx: &mut Context<DockArea>| {
        let renderer = Renderer {
            skin: DockSkin::new(cx),
            center,
            area: cx.weak_entity(),
            resizing: Rc::new(Cell::new(None)),
            toggled,
        };
        DockArea::new(id, None, window, cx).with_renderer(Rc::new(renderer))
    })
}

/// The side places and the editors between them, in the center of the outer dock (UI-16).
pub(crate) struct Upper {
    area: Entity<DockArea>,
    editors: Entity<EditorArea>,
}

impl EventEmitter<PanelEvent> for Upper {}

/// The focus of the center is the one of the editors: a dock that gives the focus to its center gives it to them.
impl Focusable for Upper {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editors.read(cx).focus_handle(cx)
    }
}

impl BasePanel for Upper {
    fn panel_name(&self) -> &'static str {
        "UpperPlaces"
    }
}

impl Panel for Upper {
    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for Upper {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        div()
            .id("upper-places")
            .size_full()
            .child(self.area.clone())
    }
}

struct Renderer {
    skin: Rc<DockSkin>,
    center: Center,
    area: WeakEntity<DockArea>,
    /// The place whose edge is dragged, and whether it was open when the drag began.
    resizing: Rc<Cell<Option<(DockPlacement, bool)>>>,
    toggled: Toggled,
}

impl DockAreaRenderer for Renderer {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.skin.frame(window, cx)
    }

    /// Without the background of the skin: the root of a place and of the center is such a frame, and the gaps around
    /// the cards in it show the underlay.
    fn split_frame(&self, node: NodeId, _: Axis, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div().id(("dock-split-frame", node.as_u64()))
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

    /// The card of the place, and the edge that is dragged to resize it, in the gap: the skin of gpui-kit would draw
    /// a line there.
    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // An id of its own for each place: the cards of the left and the right place are in one dock.
        let id = match dock.placement() {
            DockPlacement::Left => "place-left",
            DockPlacement::Right => "place-right",
            DockPlacement::Bottom => "place-bottom",
            DockPlacement::Center => "place-center",
        };
        div()
            .id(id)
            .flex()
            .size_full()
            .relative()
            .child(island(content, cx))
            .child(self.resize_handle(dock, cx))
            .child(self.follow_resize(dock))
            .into_any_element()
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(TabGroup {
            skin: self.skin.tab_group_renderer(),
            center: self.center,
        })
    }
}

/// What the edge drags: nothing is drawn while it does.
struct Resizing;

impl Render for Resizing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        Empty
    }
}

impl Renderer {
    /// The edge of a place toward the editors, inside the place at its outermost pixels — in the gap. The ids are the
    /// ones of the skin of gpui-kit.
    fn resize_handle(&self, dock: &DockContext, cx: &App) -> AnyElement {
        let placement = dock.placement();
        let open = dock.is_open();
        let id = match placement {
            DockPlacement::Left => "resize-handle-left",
            DockPlacement::Right => "resize-handle-right",
            DockPlacement::Bottom => "resize-handle-bottom",
            DockPlacement::Center => "resize-handle-center",
        };
        let edge = match placement.physical(LayoutDirection::global(cx)) {
            DockPlacement::Left => HandleEdge::Trailing,
            _ => HandleEdge::Leading,
        };
        let resizing = self.resizing.clone();
        resize_handle(id, placement.axis())
            .inside(edge)
            .with_appearance(Rc::new(|handle, _, cx| Some(edge_look(handle, cx))))
            .on_drag(Resizing, move |_, _, _, cx| {
                cx.stop_propagation();
                resizing.set(Some((placement, open)));
                cx.new(|_| Resizing)
            })
            .into_any_element()
    }

    /// The moves of the pointer anywhere in the window resize the place whose edge is dragged; when the button is
    /// let go, a place that the drag opened or closed is told to the window.
    fn follow_resize(&self, dock: &DockContext) -> AnyElement {
        let (dock, resizing) = (dock.clone(), self.resizing.clone());
        let (area, toggled) = (self.area.clone(), self.toggled.clone());
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let placement = dock.placement();
                let is_resizing = {
                    let resizing = resizing.clone();
                    move || resizing.get().map(|(of, _)| of) == Some(placement)
                };
                window.on_mouse_event({
                    let (dock, is_resizing, resizing) =
                        (dock.clone(), is_resizing.clone(), resizing.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() || !is_resizing() {
                            return;
                        }
                        // Escape let go of the drag (`give_up_a_drag`): there is no button to let go of.
                        if !cx.has_active_drag() {
                            resizing.set(None);
                            dock.end_resize(window, cx);
                            return;
                        }
                        dock.resize_to(event.position, window, cx);
                    }
                });
                window.on_mouse_event({
                    let (dock, area, toggled) = (dock.clone(), area.clone(), toggled.clone());
                    move |_: &MouseUpEvent, phase, window, cx| {
                        if !phase.bubble() || !is_resizing() {
                            return;
                        }
                        let Some((_, was_open)) = resizing.take() else {
                            return;
                        };
                        dock.end_resize(window, cx);
                        let Some(area) = area.upgrade() else {
                            return;
                        };
                        if area.read(cx).is_dock_open(placement) != was_open {
                            toggled(placement, window, cx);
                        }
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }
}

/// The edge draws nothing at rest; under the pointer and while it is dragged, a pill across the gap, as the skin of
/// gpui-kit draws it on its line.
fn edge_look(handle: &ResizeHandleContext, cx: &App) -> AnyElement {
    let (length, opacity) = match handle.state() {
        ResizeHandleState::Idle => (px(0.), 0.),
        ResizeHandleState::Hovered => (px(20.), 0.35),
        ResizeHandleState::Pressed => (px(28.), 0.6),
        ResizeHandleState::Dragging => (px(44.), 0.9),
    };
    let thickness = px(3.);
    let axis = handle.axis();
    div()
        .flex_none()
        .flex()
        .map(|line| match axis {
            Axis::Horizontal => line.w(px(1.)).h_full().items_center(),
            Axis::Vertical => line.h(px(1.)).w_full().items_start().justify_center(),
        })
        .when(length > px(0.), |line| {
            let pill = div()
                .flex_none()
                .rounded(cx.theme().radius_full())
                .bg(cx.theme().muted_foreground)
                .opacity(opacity)
                .map(|pill| match axis {
                    Axis::Horizontal => pill.w(thickness).h(length).ml((thickness - px(1.)) * -0.5),
                    Axis::Vertical => pill.h(thickness).w(length).mt((thickness - px(1.)) * -0.5),
                });
            line.child(deferred(pill))
        })
        .into_any_element()
}

/// A card on the underlay (UI-16): `content` with the band of half the gap around it, and its corners rounded. The
/// background of the card is the one of its content; the corners are rounded over it, after it is drawn, as the
/// reference does: a quarter of a ring the color of the underlay covers each corner outside the curve, so nothing
/// the content draws stands out of it. What the content shows keeps off the corners by its own paddings.
pub(crate) fn island(content: AnyElement, cx: &App) -> AnyElement {
    let underlay = look::underlay(cx);
    div()
        .id(look::ISLAND_ID)
        .test_support()
        .flex()
        .flex_1()
        .size_full()
        .min_w_0()
        .min_h_0()
        .p(look::ISLAND_MARGIN)
        .child(
            div()
                .id(look::ISLAND_CARD_ID)
                .test_support()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(content)
                .children(Corner::ALL.map(|corner| corner.cover(underlay))),
        )
        .into_any_element()
}

#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub(crate) const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    fn id(self) -> &'static str {
        look::ISLAND_CORNER_IDS[self as usize]
    }

    /// A square of the radius at the corner, which shows only the corner of a ring whose inner edge is the curve of
    /// the card: GPUI makes the inner radius of a border its radius less its width.
    fn cover(self, color: gpui_kit::Hsla) -> impl gpui_kit::IntoElement {
        let radius = look::ISLAND_RADIUS;
        // Wide enough that the ring covers the very corner, √2 radii from the center of the curve.
        let width = radius;
        let ring = div()
            .absolute()
            .size((radius + width) * 2.)
            .rounded(radius + width)
            .border(width)
            .border_color(color);
        let square = div()
            .id(self.id())
            .test_support()
            .absolute()
            .size(radius)
            .overflow_hidden();
        let (square, ring) = match self {
            Self::TopLeft => (square.top_0().left_0(), ring.top(-width).left(-width)),
            Self::TopRight => (square.top_0().right_0(), ring.top(-width).right(-width)),
            Self::BottomLeft => (square.bottom_0().left_0(), ring.bottom(-width).left(-width)),
            Self::BottomRight => (
                square.bottom_0().right_0(),
                ring.bottom(-width).right(-width),
            ),
        };
        square.child(ring)
    }
}

/// The tool windows of one place, the editor area, or the inner dock.
struct TabGroup {
    skin: Rc<dyn TabGroupRenderer>,
    center: Center,
}

/// The tool window in front of a group, if it is a place.
fn tool_window(group: &TabGroupContext) -> Option<Entity<ToolWindowPanel>> {
    let in_front = group.active_panel().map(|panel| panel.view());
    in_front.and_then(|view| view.downcast::<ToolWindowPanel>().ok())
}

impl TabGroupRenderer for TabGroup {
    /// The frame of the skin would also handle the actions of its menu. A place is a card with the background of its
    /// windows; the editor area draws its own, and the inner dock is no card.
    fn frame(&self, group: &TabGroupContext, _: &mut Window, cx: &mut App) -> Stateful<Div> {
        let frame = div().id("tab-group");
        match tool_window(group) {
            Some(_) => frame
                .rounded(look::ISLAND_RADIUS)
                .bg(look::tool_window_card(cx)),
            None => frame,
        }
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
        match tool_window(group) {
            Some(panel) => panel.update(cx, |panel, cx| panel.render_title(window, cx)),
            None => Empty.into_any_element(),
        }
    }

    /// The editors are a card in the center of the inner dock.
    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let content = self.skin.render_active_panel(panel, group, window, cx);
        match (self.center, tool_window(group)) {
            (Center::Card, None) => {
                let card = div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .rounded(look::ISLAND_RADIUS)
                    .bg(cx.theme().background)
                    .child(content);
                island(card.into_any_element(), cx)
            }
            _ => content,
        }
    }

    /// Never: the docks are locked.
    fn render_drop_indicator(
        &self,
        _: DropIndicator,
        _: &mut Window,
        _: &mut App,
    ) -> Option<AnyElement> {
        None
    }
}
