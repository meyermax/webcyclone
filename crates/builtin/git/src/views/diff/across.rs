//! The bars under the code of a difference (E18, GT-140): each side has one, as in the reference, and both move together,
//! since the sides do. The code is no viewport of Rune — its columns are moved by the wheel (`Core::move_across`) —, so
//! the bars of the window do not know it. They are there while a line goes on to the right, and only then.

use std::{cell::Cell, rc::Rc};

use rune::{El, Live, Phase, Tx, WheelEvent, col, el, row};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::Look;

use super::{Core, draw::BODY};

/// The height of the place that takes a press, and of the thumb in it; the shortest thumb.
const STRIP: f32 = 12.;
const THUMB: f32 = 6.;
const SHORTEST: f32 = 24.;

/// The bar of a side.
pub(super) struct Bar {
    width: Cell<f32>,
    strip: Live<[f32; 4]>,
    thumb: Live<[f32; 4]>,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            width: Cell::new(0.),
            strip: Live::new([0.; 4]),
            thumb: Live::new([0.; 4]),
        }
    }
}

impl Bar {
    /// Where the thumb begins and how long it is, when `at` of `most` points are to the left of the place.
    fn thumb(&self, at: f32, most: f32) -> (f32, f32) {
        let width = self.width.get();
        let length = (width * width / (width + most)).max(SHORTEST).min(width);
        (at / most * (width - length), length)
    }
}

/// The key of the bar of a side: of the old one, of the new one or of the only one.
pub(super) fn bar_key(old: bool) -> &'static str {
    match old {
        true => "diff-across-old",
        false => "diff-across-new",
    }
}

impl Core {
    /// Puts the thumbs where the code is.
    pub(super) fn place_the_bars(&self) {
        let (at, most) = (-self.together.across.get()[0], self.across_most.get());
        for bar in &self.bars {
            let width = bar.width.get();
            if most <= 0. || width <= 0. {
                bar.strip.set([0.; 4]);
                bar.thumb.set([0.; 4]);
                continue;
            }
            let (start, length) = bar.thumb(at, most);
            bar.strip.set([0., 0., width, STRIP]);
            bar.thumb.set([start, (STRIP - THUMB) / 2., length, THUMB]);
        }
    }
}

/// The wheel to a side moves the code; up and down it is the viewport's.
pub(super) fn wheel(core: &Rc<Core>) -> impl Fn(WheelEvent, &mut Tx) -> bool + 'static {
    let core = core.clone();
    move |event: WheelEvent, tx: &mut Tx| {
        if event.dx.abs() <= event.dy.abs() {
            return false;
        }
        core.move_across(-event.dx);
        tx.live_only();
        true
    }
}

/// The bar of a side, over the lower edge of its code.
fn bar(core: &Rc<Core>, old: bool, look: &Look) -> El {
    let (measured, dragged) = (core.clone(), core.clone());
    let of = &core.bars[usize::from(!old)];
    let strip = el()
        .key(bar_key(old))
        .absolute(0., 0.)
        .live_rect(&of.strip)
        .a11y_hidden()
        .wheel_scrolls(BODY)
        .on_wheel_any(wheel(core))
        .on_drag_any(move |drag, tx: &mut Tx| {
            tx.live_only();
            let bar = &dragged.bars[usize::from(!old)];
            let most = dragged.across_most.get();
            let (_, length) = bar.thumb(0., most.max(1.));
            // How far the code moves with a point of the thumb.
            let step = most / (bar.width.get() - length).max(1.);
            let now = || -dragged.together.across.get()[0];
            if drag.phase == Phase::Down {
                let [start, _, length, _] = bar.thumb.get();
                // A press beside the thumb brings its middle there.
                if !(start..start + length).contains(&drag.x) {
                    dragged.move_across((drag.x - length / 2.) * step - now());
                }
                drag.data = now();
            } else {
                dragged.move_across(drag.data + drag.dx * step - now());
            }
        })
        .child(
            el().key("thumb")
                .absolute(0., 0.)
                .live_rect(&of.thumb)
                .radius(THUMB / 2.)
                .fill(look.color(ColorRole::Scrollbar)),
        );
    col()
        .grow(1.)
        .min_w(0.)
        .h(STRIP)
        .on_layout_any(move |[_, _, width, _], tx: &mut Tx| {
            tx.live_only();
            measured.bars[usize::from(!old)].width.set(width);
            measured.place_the_bars();
        })
        .child(strip)
}

/// The bars of both sides, or of the only column, over the lower edge of the lines: `before`, `between` — the widths of the
/// columns that do not move —, `wider`, how much more room the old side has.
pub(super) fn bars(core: &Rc<Core>, split: bool, widths: [f32; 3], look: &Look) -> El {
    let [before, between, wider] = widths;
    let place = row()
        .key("diff-across")
        .pin(Some(0.), None, Some(0.), Some(0.))
        .h(STRIP)
        .child(el().w(before).shrink_by(0.));
    let place = match split {
        true => place
            .child(bar(core, true, look).flex_basis(wider))
            .child(el().w(between).shrink_by(0.)),
        false => place,
    };
    place.child(bar(core, false, look).flex_basis(0.))
}
