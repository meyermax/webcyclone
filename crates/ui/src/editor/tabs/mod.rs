//! The tabs of a bar of the editors (the station E1 of stage E, docs/decisions/0176): their order, the pinned ones, the
//! one of the preview, which of them close together and which one comes to the front after that ([`strip`]), the
//! folders beside the names of files that are called the same ([`titles`]), and the lists over the bar: the menu of a tab
//! and the tabs that did not fit ([`popup`]; what the menu does is in [`menu`], how it looks in [`overlay`]). The room the
//! tabs have and the ones out of sight are in [`room`], what a dragged tab does in [`drag`], the
//! tab of the preview in [`preview`], the pinned ones and the limit in [`pins`], what of a tab is shown in [`looks`], the
//! side of the text the bar is at in [`placement`].

pub mod drag;
pub mod looks;
pub mod menu;
pub mod overlay;
pub mod pins;
pub mod placement;
pub mod popup;
pub mod preview;
pub mod room;
pub mod strip;
pub mod titles;

#[cfg(test)]
mod tests;
