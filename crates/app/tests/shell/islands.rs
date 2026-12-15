//! UI-16: the bottom place across the width between the columns of buttons, the side places above it; every place
//! and the editors a card with rounded corners, apart by the gap of `webcyclone_ui::look`. UI-19: in a group of a
//! column the windows of the built-in plugins, a line, the ones of third-party plugins; "…" lists every tool window
//! and shows the chosen one; the buttons a column has no room for are not drawn and are in that list
//! (docs/decisions/0142).

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{
    Bounds, Pixels, TestAppContext, VisualTestContext, px, size,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::{
    TrustLevel,
    api::{
        Plugin,
        manifest::Manifest,
        tool_windows::{ContentKind, Dock, ToolWindow},
    },
};
use webcyclone_ui::{
    MORE_TOOL_WINDOWS,
    editor_area::EDITOR_AREA_ID,
    look::{
        ISLAND_CARD_ID, ISLAND_CORNER_IDS, ISLAND_GAP, ISLAND_MARGIN, ISLAND_RADIUS, STRIPE_GAP,
    },
    status_bar::STATUS_BAR_ID,
    stripes::{
        self, LEFT_STRIPE_ID, MORE_TOOL_WINDOWS_ID, RIGHT_STRIPE_ID, STRIPE_SEPARATOR_ID,
        tool_window_button_id,
    },
    tool_window_list::{TOOL_WINDOW_LIST_ID, ToolWindowList},
    tool_window_title_id,
};

use crate::{
    harness::Shell,
    sample::{self, LIST, TEXT, TREE, tool_window},
    tool_windows::open_with_file,
};

/// The card of a tool window: its title and its content.
fn card(shell: &Shell, id: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let title = shell.update(cx, |window, _| {
        window.find(tool_window_title_id(id)).bounds()
    });
    let panel = shell.panel(id, cx).expect("the window is shown").bounds();
    Bounds::from_corners(title.origin, panel.bottom_right())
}

fn bounds(shell: &Shell, id: &'static str, cx: &mut TestAppContext) -> Bounds<Pixels> {
    shell.update(cx, |window, _| window.find(id).bounds())
}

/// The window, the columns, the title bar and the status bar: what the cards lie between.
struct Frame {
    left_stripe: Bounds<Pixels>,
    right_stripe: Bounds<Pixels>,
    status_bar: Bounds<Pixels>,
}

fn frame(shell: &Shell, cx: &mut TestAppContext) -> Frame {
    Frame {
        left_stripe: bounds(shell, LEFT_STRIPE_ID, cx),
        right_stripe: bounds(shell, RIGHT_STRIPE_ID, cx),
        status_bar: bounds(shell, STATUS_BAR_ID, cx),
    }
}

/// Hides the place of a tool window as a person does: the focus in it, Hide Active Tool Window.
fn hide(shell: &Shell, id: &str, cx: &mut TestAppContext) {
    shell.focus(id, cx);
    shell.command(webcyclone_ui::HIDE_ACTIVE_TOOL_WINDOW, cx);
    assert!(shell.panel(id, cx).is_none(), "{id} is hidden");
}

/// UI-16: the bottom place goes from the left column to the right one; the left and the right place and the editors
/// stand above it and end where it begins, apart from it, from each other and from what is around them by the gap of
/// one place. Hidden places give their room to the others, and the bottom one stays across the width.
#[gpui_kit::test]
fn ui16_the_bottom_place_spans_the_width_and_the_side_places_end_above_it(cx: &mut TestAppContext) {
    let shell = open_with_file("islands-layout", cx);
    let frame = frame(&shell, cx);
    let [left, right, bottom] = [TREE, LIST, TEXT].map(|id| card(&shell, id, cx));
    let editors = bounds(&shell, EDITOR_AREA_ID, cx);

    // Across the width, between the columns.
    assert_eq!(bottom.left(), frame.left_stripe.right() + ISLAND_MARGIN);
    assert_eq!(bottom.right(), frame.right_stripe.left() - ISLAND_MARGIN);
    assert_eq!(bottom.bottom(), frame.status_bar.top() - ISLAND_MARGIN);
    // The side places and the editors above it, apart by the gap.
    for upper in [left, editors, right] {
        assert_eq!(
            upper.bottom() + ISLAND_GAP,
            bottom.top(),
            "{upper:?} {bottom:?}"
        );
        assert_eq!(
            upper.top(),
            // The columns begin under the title bar.
            frame.left_stripe.top() + ISLAND_MARGIN,
            "{upper:?}"
        );
    }
    assert_eq!(left.left(), frame.left_stripe.right() + ISLAND_MARGIN);
    assert_eq!(left.right() + ISLAND_GAP, editors.left());
    assert_eq!(editors.right() + ISLAND_GAP, right.left());
    assert_eq!(right.right(), frame.right_stripe.left() - ISLAND_MARGIN);

    // Without the bottom place the sides and the editors go down to the status bar.
    hide(&shell, TEXT, cx);
    let tree = card(&shell, TREE, cx);
    let editors = bounds(&shell, EDITOR_AREA_ID, cx);
    for upper in [tree, editors] {
        assert_eq!(
            upper.bottom(),
            frame.status_bar.top() - ISLAND_MARGIN,
            "{upper:?}"
        );
    }
    // Without the left place the bottom one is still across the width, and the editors begin at the column.
    shell.toggle(TEXT, cx);
    assert!(shell.panel(TEXT, cx).is_some());
    hide(&shell, TREE, cx);
    let bottom = card(&shell, TEXT, cx);
    let editors = bounds(&shell, EDITOR_AREA_ID, cx);
    assert_eq!(bottom.left(), frame.left_stripe.right() + ISLAND_MARGIN);
    assert_eq!(editors.left(), frame.left_stripe.right() + ISLAND_MARGIN);
    assert_eq!(editors.bottom() + ISLAND_GAP, bottom.top());
}

/// UI-16: each card — the three places and the editors — has its four corners rounded by squares of the radius at its
/// corners; the gap is two bands.
#[gpui_kit::test]
fn ui16_every_card_has_its_four_corners_rounded(cx: &mut TestAppContext) {
    assert_eq!(ISLAND_MARGIN * 2., ISLAND_GAP);
    let shell = open_with_file("islands-corners", cx);
    let cards: Vec<ElementSnapshot> = shell.update(cx, |window, _| window.find_all(ISLAND_CARD_ID));
    assert_eq!(cards.len(), 4, "three places and the editors");
    // Each kind of corner once in each card, in the order of the cards.
    let corners: Vec<Vec<Bounds<Pixels>>> = shell.update(cx, |window, _| {
        let of_kind = ISLAND_CORNER_IDS.map(|id| window.find_all(id));
        (0..cards.len())
            .map(|card| of_kind.iter().map(|all| all[card].bounds()).collect())
            .collect()
    });
    for (card, corners) in cards.iter().zip(corners) {
        let card_bounds = card.bounds();
        let expected = [
            card_bounds.origin,
            card_bounds.top_right() - gpui_kit::point(ISLAND_RADIUS, px(0.)),
            card_bounds.bottom_left() - gpui_kit::point(px(0.), ISLAND_RADIUS),
            card_bounds.bottom_right() - gpui_kit::point(ISLAND_RADIUS, ISLAND_RADIUS),
        ];
        for (corner, origin) in corners.iter().zip(expected) {
            assert_eq!(
                corner.size,
                size(ISLAND_RADIUS, ISLAND_RADIUS),
                "{card_bounds:?}"
            );
            assert_eq!(corner.origin, origin, "{card_bounds:?}");
        }
    }
}

/// A third-party plugin with windows on the left and at the bottom.
fn third_party(shell: &Shell, windows: &[(&str, Dock)], cx: &mut TestAppContext) {
    let windows = windows.iter().map(|(id, dock)| {
        let name = id.trim_start_matches("acme.more.");
        let title = match name {
            "left" | "right" | "bottom" => format!("tool_windows.acme-{name}"),
            _ => "tool_windows.second-left".to_owned(),
        };
        let window = ToolWindow {
            toggle_command: format!("acme.more.toggle-{name}"),
            title_key: title,
            ..tool_window(id, *dock, ContentKind::Text)
        };
        window.into()
    });
    let plugin = sample::plugin(shell.sample.clone(), windows.collect());
    let manifest = Manifest {
        id: "acme.more".into(),
        ..plugin.manifest
    };
    let plugin = Plugin { manifest, ..plugin };
    shell
        .registry
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
    shell.settle(cx);
}

/// The ids of the drawn elements of a column from the top: buttons by the id of their window, `|` for a line, `…`.
fn column(
    shell: &Shell,
    stripe: &'static str,
    ids: &[&str],
    cx: &mut TestAppContext,
) -> Vec<String> {
    shell.update(cx, |window, _| {
        let column = window.within(stripe);
        let mut drawn: Vec<(Pixels, String)> = Vec::new();
        for id in ids {
            if let Some(button) = column.try_find(tool_window_button_id(id)) {
                drawn.push((button.bounds().top(), (*id).to_owned()));
            }
        }
        for line in column.find_all(STRIPE_SEPARATOR_ID) {
            drawn.push((line.bounds().top(), "|".into()));
        }
        if let Some(more) = column.try_find(MORE_TOOL_WINDOWS_ID) {
            drawn.push((more.bounds().top(), "…".into()));
        }
        drawn.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a number"));
        drawn.into_iter().map(|(_, id)| id).collect()
    })
}

const ACME_LEFT: &str = "acme.more.left";
const ACME_BOTTOM: &str = "acme.more.bottom";
const ACME_RIGHT: &str = "acme.more.right";

/// UI-19: in each group the windows of the built-in plugins first, a line, the ones of third-party plugins; a group
/// without third-party windows has no line. "…" ends the top group of the left column.
#[gpui_kit::test]
fn ui19_a_line_parts_the_windows_of_built_in_plugins_from_third_party_ones(
    cx: &mut TestAppContext,
) {
    let shell = open_with_file("stripe-groups", cx);
    let all = [TREE, TEXT, LIST, ACME_LEFT, ACME_BOTTOM, ACME_RIGHT];
    assert_eq!(column(&shell, LEFT_STRIPE_ID, &all, cx), [TREE, "…", TEXT]);
    assert_eq!(column(&shell, RIGHT_STRIPE_ID, &all, cx), [LIST]);

    third_party(
        &shell,
        &[
            (ACME_LEFT, Dock::Left),
            (ACME_BOTTOM, Dock::Bottom),
            (ACME_RIGHT, Dock::Right),
        ],
        cx,
    );
    assert_eq!(
        column(&shell, LEFT_STRIPE_ID, &all, cx),
        [TREE, "|", ACME_LEFT, "…", TEXT, "|", ACME_BOTTOM]
    );
    assert_eq!(
        column(&shell, RIGHT_STRIPE_ID, &all, cx),
        [LIST, "|", ACME_RIGHT]
    );
}

fn listed(shell: &Shell, cx: &mut TestAppContext) -> Option<Vec<String>> {
    let main_window = shell
        .main_window
        .read_with(cx, |main_window, _| main_window.palette::<ToolWindowList>())?;
    Some(main_window.read_with(cx, |list, _| list.rows()))
}

/// UI-19: "…" opens the list of every tool window of the project in the order of the columns — the left place, the
/// bottom one, the right one, each with its built-in windows first; typing filters it; the chosen window is shown and
/// gets the focus, also one whose place was hidden.
#[gpui_kit::test]
fn ui19_more_lists_every_tool_window_and_shows_the_chosen_one(cx: &mut TestAppContext) {
    let shell = open_with_file("stripe-more", cx);
    third_party(
        &shell,
        &[(ACME_LEFT, Dock::Left), (ACME_RIGHT, Dock::Right)],
        cx,
    );
    hide(&shell, LIST, cx);
    assert!(shell.panel(ACME_RIGHT, cx).is_none());

    shell.update(cx, |window, cx| window.click(MORE_TOOL_WINDOWS_ID, cx));
    shell.settle(cx);
    assert!(shell.update(cx, |window, _| {
        window.try_find(TOOL_WINDOW_LIST_ID).is_some()
    }));
    assert_eq!(
        listed(&shell, cx).expect("the list is open"),
        [
            "Sample Tree",
            "Acme Left",
            "Sample Text",
            "Sample List",
            "Acme Right"
        ]
    );
    for key in ["r", "i", "g", "h", "t"] {
        shell.press(&[key], cx);
    }
    assert_eq!(listed(&shell, cx).unwrap(), ["Acme Right"]);
    shell.press(&["enter"], cx);
    assert_eq!(listed(&shell, cx), None, "the list is closed");
    assert!(shell.panel(ACME_RIGHT, cx).is_some());
    assert!(shell.is_focused(ACME_RIGHT, cx));
}

/// UI-19: a column draws the buttons it has room for — the last ones of the bottom group go first — and "…"; the
/// other windows are in the list. With room again every button is back.
#[gpui_kit::test]
fn ui19_buttons_a_column_has_no_room_for_are_in_the_list_only(cx: &mut TestAppContext) {
    let shell = open_with_file("stripe-room", cx);
    let windows: Vec<(String, Dock)> = (0..6)
        .map(|n| {
            (
                format!("acme.more.w{n}"),
                if n % 2 == 0 { Dock::Left } else { Dock::Bottom },
            )
        })
        .collect();
    let windows: Vec<(&str, Dock)> = windows
        .iter()
        .map(|(id, dock)| (id.as_str(), *dock))
        .collect();
    third_party(&shell, &windows, cx);
    let mut all: Vec<&str> = vec![TREE, TEXT];
    all.extend(windows.iter().map(|(id, _)| *id));
    let hidden = |cx: &mut TestAppContext| {
        shell
            .main_window
            .read_with(cx, |main_window, _| main_window.hidden_stripe_buttons())
    };
    assert_eq!(hidden(cx), Vec::<String>::new(), "a tall window has room");

    let window = VisualTestContext::from_window(shell.window, cx);
    window.simulate_resize(size(px(1000.), px(320.)));
    shell.settle(cx);
    let hidden_now = hidden(cx);
    let drawn = column(&shell, LEFT_STRIPE_ID, &all, cx);
    assert!(!hidden_now.is_empty(), "{drawn:?}");
    assert!(drawn.contains(&"…".to_owned()), "{drawn:?}");
    // What is drawn is in the column, what is not is hidden, every window is one of the two.
    let stripe = bounds(&shell, LEFT_STRIPE_ID, cx);
    shell.update(cx, |window, _| {
        let column = window.within(LEFT_STRIPE_ID);
        for id in &all {
            match column.try_find(tool_window_button_id(id)) {
                Some(button) => {
                    let button = button.bounds();
                    assert!(
                        button.bottom() + STRIPE_GAP <= stripe.bottom(),
                        "{id}: {button:?} {stripe:?}"
                    );
                    assert!(!hidden_now.contains(&(*id).to_owned()), "{id}");
                }
                None => assert!(hidden_now.contains(&(*id).to_owned()), "{id}"),
            }
        }
    });
    // The last of the bottom group went first: the top group keeps the first window of the left place.
    assert!(
        drawn.first().is_some_and(|first| first == TREE),
        "{drawn:?}"
    );
    assert!(
        hidden_now.contains(&"acme.more.w5".to_owned()),
        "{hidden_now:?}"
    );
    // The list has them all.
    shell.command(MORE_TOOL_WINDOWS, cx);
    // The list on the right too.
    assert_eq!(listed(&shell, cx).expect("open").len(), all.len() + 1);

    window.simulate_resize(size(px(1000.), px(900.)));
    shell.settle(cx);
    assert_eq!(hidden(cx), Vec::<String>::new());
}

/// UI-19: how many buttons a column has room for, by its numbers: the ends and a gap between the groups take three
/// gaps, a button its size, a gap between two items, the line its pixel.
#[test]
fn ui19_a_column_keeps_the_buttons_it_has_room_for() {
    let all = |top, bottom| stripes::fitting(None, top, bottom, true);
    assert_eq!(all((3, 3), (2, 2)), (3, 2), "without a height, all");
    // Top: 3 buttons and "…" — 4 × 32 + 3 × 4 = 140; bottom: 1 button 32; ends and the gap between 12: 184.
    assert_eq!(
        stripes::fitting(Some(px(184.)), (3, 3), (2, 2), true),
        (3, 1)
    );
    assert_eq!(
        stripes::fitting(Some(px(183.)), (3, 3), (2, 2), true),
        (3, 0)
    );
    // A line between two built-in and one third-party button costs its pixel and a gap: 1 + 4.
    assert_eq!(
        stripes::fitting(Some(px(189.)), (3, 2), (1, 1), true),
        (3, 1)
    );
    assert_eq!(
        stripes::fitting(Some(px(188.)), (3, 2), (1, 1), true),
        (3, 0)
    );
    // The top group goes when the bottom one is gone; "…" stays.
    assert_eq!(
        stripes::fitting(Some(px(48.)), (3, 3), (0, 0), true),
        (0, 0)
    );
    assert_eq!(
        stripes::fitting(Some(px(84.)), (3, 3), (0, 0), true),
        (1, 0)
    );
}

/// The height of a line of text of a size with the line height GPUI gives text that sets none: φ times the size.
fn line_of(size: f32) -> Pixels {
    px((size * std::f32::consts::GOLDEN_RATIO).round())
}

/// The width of a line of text of a size: the test platform makes every letter as wide as an `m` of the size.
fn width_of(text: &str, size: f32, window: &gpui_kit::Window) -> Pixels {
    let run = gpui_kit::TextRun {
        len: text.len(),
        font: gpui_kit::font(webcyclone_ui::fonts::UI_FAMILY),
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    line.width
}

/// UI-17: the interface has the font that comes with the product, Inter, at 13, the size of the reference: the title
/// of a tool window, a tab of the editors.
#[gpui_kit::test]
fn ui17_the_interface_has_inter_at_13(cx: &mut TestAppContext) {
    let shell = open_with_file("ui-font", cx);
    let family = shell.update(cx, |_, cx| {
        gpui_kit::component::ActiveTheme::theme(cx)
            .font_family
            .to_string()
    });
    assert_eq!(family, webcyclone_ui::fonts::UI_FAMILY);
    assert_eq!(webcyclone_ui::look::TEXT_SIZE, px(13.));
    // The title: a line of 13.
    let name = shell.update(cx, |window, _| {
        window
            .find(webcyclone_ui::tool_window_name_id(TREE))
            .bounds()
    });
    assert_eq!(name.size.height, line_of(13.), "the title of a tool window");
    // The tab: its line has the height gpui-kit gives it, its name the width of 13.
    let (tab, at_13, at_14) = shell.update(cx, |window, _| {
        let tab = window.within(webcyclone_ui::editor_area::editor_tab_id("a.ts"));
        let title = tab
            .find(webcyclone_ui::editor_area::EDITOR_TAB_TITLE_ID)
            .bounds();
        (
            title.size.width,
            width_of("a.ts", 13., window),
            width_of("a.ts", 14., window),
        )
    });
    // A text is as wide as its line, in whole pixels.
    assert_ne!(at_13.ceil(), at_14.ceil());
    assert_eq!(tab, at_13.ceil(), "a tab of the editors");
}
