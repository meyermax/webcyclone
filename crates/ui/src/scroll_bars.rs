//! The bars of what scrolls (E18, ED-112, GT-140): where a person is in a text or in a list, how much of it there is, and
//! that a line goes on to the right. They are the ones of rune-kit in the color a theme has for them (`scrollbar`), and
//! follow "Show scroll bars" of the system: always, or while something scrolls and under the pointer, as in the reference
//! on macOS. A strip of buttons has none, as there.
//!
//! What scrolls is given here whole, with its sizes: the bar stands beside it in a place of the same size.

use rune::El;
use rune_kit::{ScrollBar as _, ScrollBarStyle};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::Look;

/// How much of the color of the text the thumb has under the pointer.
const UNDER_THE_POINTER: f32 = 0.35;

fn style(look: &Look) -> ScrollBarStyle {
    let thumb = look.color(ColorRole::Scrollbar);
    ScrollBarStyle::neutral(look.dark)
        .thumb(thumb)
        .thumb_hover(thumb.mix(look.text(), UNDER_THE_POINTER))
}

/// What scrolls up and down.
pub fn down(viewport: El, look: &Look) -> El {
    viewport.scroll_bar_styled(style(look))
}

/// The same with a bar that is there whatever the system says while something does not fit: a person answers a question
/// about all of its list, and has to see that there is more (docs/decisions/0214).
pub fn always(viewport: El, look: &Look) -> El {
    viewport.scroll_bar_styled(style(look).always_visible())
}

/// What scrolls both ways, with so many points at the right edge that are not the bar's.
pub fn both(viewport: El, right: f32, look: &Look) -> El {
    let style = style(look);
    viewport.scroll_bars_xy_styled(style.track_offset(0., right), style)
}
