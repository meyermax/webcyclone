//! Compact Mode (U14, docs/decisions/0188): the measures of the look, and what is drawn by them.

use rune::Runtime;
use webcyclone_core::api::tool_windows::Dock;
use webcyclone_view_api::Measures;

use super::{command, near, opened, with_t};
use crate::{
    look,
    shell::{
        compact::TOGGLE,
        frame::{EDITORS_KEY, place_key},
        status_widgets, stripes,
    },
    testing::{open_file, rect, settle, wait_until},
    tool_windows::title_key,
    window::{self, State},
};

/// What is drawn has the measures.
fn assert_drawn(rt: &Runtime<State>, m: &Measures) {
    let stripe = rect(rt, stripes::LEFT_KEY);
    let status = rect(rt, status_widgets::BAR);
    let button = rect(rt, &stripes::button_key("t.left"));
    assert!(near(stripe[2], m.stripe) && near(status[3], m.status_bar));
    assert!(near(button[2], m.stripe_button) && near(button[3], m.stripe_button));
    assert!(near(rect(rt, &title_key("t.left"))[3], m.title));
    let (left, editors) = (rect(rt, place_key(Dock::Left)), rect(rt, EDITORS_KEY));
    assert!(near(left[0], m.stripe + m.margin()), "{left:?}");
    assert!(near(editors[0] - left[0] - left[2], m.gap), "{editors:?}");
    // Nothing is over anything: the cards end at the status bar.
    let height = window::SIZE.1 - m.status_bar - m.margin();
    assert!(near(editors[1] + editors[3], height), "{editors:?}");
    assert!(near(editors[1], look::TITLE_BAR_HEIGHT + m.margin()));
}

/// U14, UI-101: the command makes the bars, the buttons and the gaps smaller at once, and once more brings them back; the
/// window without it is as it was before the mode was there.
#[test]
fn u14_compact_mode_makes_the_bars_and_the_gaps_smaller() {
    let project = with_t().file("a.ts", "one");
    let mut rt = opened(&project);
    open_file(&mut rt, "a.ts");
    settle(&mut rt, 30);
    assert_drawn(&rt, &Measures::REGULAR);
    command(&mut rt, TOGGLE);
    wait_until(&mut rt, "the mode", |s| s.look.is_compact);
    settle(&mut rt, 40);
    assert_drawn(&rt, &Measures::COMPACT);
    // Another theme keeps it.
    rt.update(|s, _| {
        let look = webcyclone_view_api::Look::standard(true);
        crate::schemes::put(s, look);
    });
    assert!(rt.state.look.is_compact);
    command(&mut rt, TOGGLE);
    wait_until(&mut rt, "no mode", |s| !s.look.is_compact);
    settle(&mut rt, 40);
    assert_drawn(&rt, &Measures::REGULAR);
}

/// U14: every measure of the mode is smaller, and a button fits into its bar.
#[test]
fn u14_every_measure_is_smaller() {
    let (all, less) = (Measures::REGULAR, Measures::COMPACT);
    let of = |m: &Measures| {
        [
            m.row,
            m.indent,
            m.title,
            m.title_button,
            m.tab_padding,
            m.status_bar,
            m.stripe,
            m.stripe_button,
            m.stripe_icon,
            m.stripe_gap,
            m.gap,
        ]
    };
    assert!(
        of(&less)
            .iter()
            .zip(of(&all))
            .all(|(less, all)| *less < all)
    );
    for m in [all, less] {
        assert!(m.stripe_icon < m.stripe_button && m.stripe_button < m.stripe);
        assert!(m.title_button < m.title && look::ICON_SIZE <= m.row);
    }
}
