//! A popup next to the caret: built in the prepaint of its frame from the geometry of the caret of that
//! frame, so that it never lags behind the caret by a frame. The same way as the popovers of gpui-kit.

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, Size, Style, WeakEntity, Window,
    component::input::{EditorState, PrepaintCaretGeometry},
    px,
};

/// Between the caret and the popup.
const GAP: Pixels = px(4.);

/// Where the popup goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    /// Under the line of the caret, or over it when there is no room: the completion list.
    Below,
    /// Over the line of the caret, or under it: the signature, which leaves the list its place.
    Above,
}

/// Builds what the popup shows, in its prepaint.
type Build = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub(crate) struct CaretPopup {
    editor: WeakEntity<EditorState>,
    side: Side,
    build: Build,
    content: Option<AnyElement>,
}

impl CaretPopup {
    pub(crate) fn new(
        editor: WeakEntity<EditorState>,
        side: Side,
        build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            editor,
            side,
            build: Box::new(build),
            content: None,
        }
    }
}

/// The top of the line of the caret in the window, and the place of the popup.
fn origin(
    geometry: PrepaintCaretGeometry,
    side: Side,
    height: Pixels,
    viewport: Pixels,
) -> Point<Pixels> {
    let top = geometry.cursor_bounds().origin.y + geometry.scroll_offset().y;
    let x = geometry.cursor_bounds().origin.x - GAP;
    let below = top + geometry.line_height() + GAP;
    let above = top - GAP - height;
    let fits_below = below + height <= viewport;
    let fits_above = above >= px(0.);
    let y = match side {
        Side::Below if fits_below || !fits_above => below,
        Side::Below => above,
        Side::Above if fits_above || !fits_below => above.max(px(0.)),
        Side::Above => below,
    };
    Point::new(x.max(px(0.)), y)
}

impl Element for CaretPopup {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (window.request_layout(Style::default(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let Some(geometry) = editor.read(cx).prepaint_caret_geometry() else {
            return;
        };
        let mut content = (self.build)(window, cx);
        let viewport = window.viewport_size();
        let available = Size {
            width: AvailableSpace::Definite(viewport.width),
            height: AvailableSpace::Definite(viewport.height),
        };
        let size = content.layout_as_root(available, window, cx);
        let origin = origin(geometry, self.side, size.height, viewport.height);
        content.prepaint_at(origin, window, cx);
        self.content = Some(content);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(content) = self.content.as_mut() {
            content.paint(window, cx);
        }
    }
}
