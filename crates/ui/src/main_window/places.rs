//! The places around the editors as the user left them, and putting them back in the next run (REL-3,
//! docs/decisions/0041): which place is shown, how big it is, which tool window is in front of it.

use gpui_kit::{App, Context, Window, component::dock::DockPlacement, px};
use webcyclone_core::api::tool_windows::Location;

use super::{EDITORS_AT_LEAST, MainWindow, placement};

/// A place around the editors that has tool windows.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceState {
    pub location: Location,
    /// Whether the place is shown.
    pub is_open: bool,
    /// Its width, or its height at the bottom, in pixels.
    pub size: f32,
    /// The id of the tool window in front of it.
    pub front: Option<String>,
}

const LOCATIONS: [Location; 3] = [Location::Left, Location::Right, Location::Bottom];

impl MainWindow {
    /// The places that have tool windows now, on the left, on the right and at the bottom.
    pub fn place_states(&self, cx: &App) -> Vec<PlaceState> {
        let dock = self.dock.read(cx);
        let places = LOCATIONS.into_iter().filter_map(|location| {
            let placement = placement(location);
            if !dock.has_dock(placement) {
                return None;
            }
            let front = self.front_panel(placement, cx).and_then(|front| {
                let mut shown = self.tool_windows.iter();
                let shown = shown.find(|shown| shown.panel_id() == front)?;
                Some(shown.panel.read(cx).tool_window().id.clone())
            });
            Some(PlaceState {
                location,
                is_open: dock.is_dock_open(placement),
                size: dock.dock_size(placement).unwrap_or_default().into(),
                front,
            })
        });
        places.collect()
    }

    /// Puts the places back as `places` says, as far as the tool windows of the plugins are there: a tool
    /// window that is gone, or that is in another place now, is not brought to the front, and a place that
    /// has no tool windows stays without them. A size that does not leave the editors their room is made
    /// smaller; one that is not a size is not taken.
    pub fn restore_places(
        &mut self,
        places: &[PlaceState],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = window.viewport_size();
        for state in places {
            let placement = placement(state.location);
            if !self.dock.read(cx).has_dock(placement) {
                continue;
            }
            let front = state.front.as_deref().and_then(|id| {
                let shown = self.find_tool_window(id, cx)?;
                (shown.placement == placement).then(|| shown.panel_id())
            });
            let most = match placement {
                DockPlacement::Bottom => room.height,
                DockPlacement::Left | DockPlacement::Right | DockPlacement::Center => room.width,
            } - EDITORS_AT_LEAST;
            let size = (state.size.is_finite() && state.size > 0.)
                .then(|| px(state.size).min(most.max(px(0.))));
            self.dock.update(cx, |dock, cx| {
                if let Some(front) = front {
                    dock.select_panel(front, window, cx);
                }
                if let Some(size) = size {
                    dock.set_dock_size(placement, size, window, cx);
                }
                if dock.is_dock_open(placement) != state.is_open {
                    dock.toggle_dock(placement, window, cx);
                }
            });
            self.leave_hidden_dock(placement, window, cx);
        }
        cx.notify();
    }
}
