//! The view of a difference of gpui-kit with the numbers of both sides in the middle and a height of a row from
//! outside (patch 0009, UI-28, docs/decisions/0154): where the numbers, the text and the lane of the markers are drawn,
//! with the setting and without it.

use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, TestAppContext, TestSupportExt as _,
    VisualTestContext, Window,
    component::diff::{
        Diff, DiffFile, DiffGutterMarker, DiffLinePosition, DiffMode, DiffSide, DiffState,
    },
    div, px, size,
    test::{ElementSnapshot, TestWindowExt as _},
};

/// A file of six lines: the second one changed, the fourth one removed.
const PATCH: &str = "\
diff --git a/a.ts b/a.ts
--- a/a.ts
+++ b/a.ts
@@ -1,6 +1,5 @@
 one
-two
+TWO
 three
-four
 five
 six
";

/// How the view is made.
#[derive(Clone, Copy)]
struct Setting {
    middle: bool,
    row_height: Option<Pixels>,
    mode: DiffMode,
}

struct Root {
    state: Entity<DiffState>,
    setting: Setting,
    markers: Vec<DiffGutterMarker>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut diff = Diff::new(&self.state)
            .size_full()
            .header_visible(false)
            .gutter_markers(self.markers.clone())
            .render_gutter_marker(|marker: &DiffGutterMarker, _: &mut Window, _: &mut App| {
                let id = match marker.position().side() {
                    DiffSide::Original => ("marker-original", marker.position().line()),
                    DiffSide::Modified => ("marker-modified", marker.position().line()),
                };
                div().id(id).test_support().size_full()
            });
        if self.setting.middle {
            diff = diff.middle_gutters(true);
        }
        if let Some(height) = self.setting.row_height {
            diff = diff.row_height(height);
        }
        div().size_full().child(diff)
    }
}

/// The view in a window of the test, with a marker at the changed line of each side and at the removed one.
fn open(setting: Setting, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(gpui_kit::init);
    let files = DiffFile::parse(PATCH).expect("the patch is read");
    let markers = vec![
        DiffGutterMarker::new(("changed", 0usize), position(DiffSide::Modified, 2)),
        DiffGutterMarker::new(("removed", 0usize), position(DiffSide::Original, 4)),
        DiffGutterMarker::new(("unchanged", 0usize), position(DiffSide::Original, 3)),
    ];
    let (_, window) = cx.add_window_view(|_, cx| {
        let state = cx.new(|cx| {
            DiffState::new(files, cx)
                .with_mode(setting.mode)
                .with_context_lines(None)
        });
        Root {
            state,
            setting,
            markers,
        }
    });
    window.simulate_resize(size(px(1000.), px(600.)));
    // The first frame measures the width, the next ones lay the columns out.
    for _ in 0..3 {
        window.update(|window, cx| window.render_frame(cx));
        window.run_until_parked();
    }
    window
}

fn position(side: DiffSide, line: usize) -> DiffLinePosition {
    DiffLinePosition::new("a.ts", side, line)
}

/// The number of a line of a side, and its text.
fn line(
    window: &mut VisualTestContext,
    side: &str,
    line: usize,
) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let wanted = format!("{side} line {line}");
    window.update(|window, cx| {
        window.render_frame(cx);
        let of_the_line = |element: &ElementSnapshot| {
            let label = element.label().unwrap_or_default().to_lowercase();
            let description = element.description().unwrap_or_default().to_lowercase();
            label.ends_with(&format!("select {wanted}")) || description.starts_with(&wanted)
        };
        let numbers: Vec<_> = (0..6usize)
            .flat_map(|ix| window.find_all(("line", ix)))
            .filter(of_the_line)
            .collect();
        let texts: Vec<_> = window
            .find_all("source")
            .into_iter()
            .filter(of_the_line)
            .collect();
        assert_eq!(numbers.len(), 1, "the number of {wanted}: {numbers:?}");
        assert_eq!(texts.len(), 1, "the text of {wanted}: {texts:?}");
        (numbers[0].bounds(), texts[0].bounds())
    })
}

fn marker(window: &mut VisualTestContext, id: (&'static str, usize)) -> Bounds<Pixels> {
    window.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

const MIDDLE: Setting = Setting {
    middle: true,
    row_height: None,
    mode: DiffMode::Split,
};

const AS_IT_WAS: Setting = Setting {
    middle: false,
    row_height: None,
    mode: DiffMode::Split,
};

/// UI-28, patch 0009: with the numbers in the middle the original side is mirrored — its text, then its numbers at the
/// end of its column — and the lane of the markers stands between the numbers of the two sides, two rows wide, with the
/// markers of either side: of a changed line and of a removed one, which has no line on the modified side.
#[gpui_kit::test]
fn ui28_the_numbers_of_both_sides_are_in_the_middle(cx: &mut TestAppContext) {
    let window = open(MIDDLE, cx);
    let (old_number, old_text) = line(window, "original", 2);
    let (new_number, new_text) = line(window, "modified", 2);
    assert!(
        old_number.left() >= old_text.left(),
        "{old_number:?} {old_text:?}"
    );
    assert!(
        new_number.right() <= new_text.left(),
        "{new_number:?} {new_text:?}"
    );
    assert!(old_number.right() < new_number.left());
    let changed = marker(window, ("marker-modified", 2));
    assert!(
        old_number.right() <= changed.left(),
        "{old_number:?} {changed:?}"
    );
    assert!(
        changed.right() <= new_number.left(),
        "{changed:?} {new_number:?}"
    );
    let row = old_number.size.height;
    assert!(
        (f32::from(changed.size.width) - 2. * f32::from(row)).abs() < 1.,
        "two rows wide: {changed:?}, a row {row:?}"
    );
    let (removed_number, _) = line(window, "original", 4);
    let removed = marker(window, ("marker-original", 4));
    assert!(
        removed_number.right() <= removed.left(),
        "{removed_number:?} {removed:?}"
    );
    assert!(
        (removed.left() - changed.left()).abs() < px(1.),
        "the same lane"
    );
    // A marker of the original side of a row whose modified side has a line too.
    let unchanged = marker(window, ("marker-original", 3));
    assert!(
        (unchanged.left() - changed.left()).abs() < px(1.),
        "in the same lane"
    );
}

/// UI-28, patch 0009: without the setting the view is as it was: the numbers of each side at the left of its text,
/// a lane one row wide in each column after the numbers of its side.
#[gpui_kit::test]
fn ui28_without_the_setting_the_numbers_are_at_the_left_of_each_side(cx: &mut TestAppContext) {
    let window = open(AS_IT_WAS, cx);
    let (old_number, old_text) = line(window, "original", 2);
    let (new_number, new_text) = line(window, "modified", 2);
    assert!(
        old_number.right() <= old_text.left(),
        "{old_number:?} {old_text:?}"
    );
    assert!(
        new_number.right() <= new_text.left(),
        "{new_number:?} {new_text:?}"
    );
    let changed = marker(window, ("marker-modified", 2));
    assert!(
        new_number.right() <= changed.left(),
        "after the numbers of its side"
    );
    assert!(changed.right() <= new_text.left());
    let removed = marker(window, ("marker-original", 4));
    let (removed_number, removed_text) = line(window, "original", 4);
    assert!(removed_number.right() <= removed.left() && removed.right() <= removed_text.left());
    let row = old_number.size.height;
    assert!((changed.size.width - row).abs() < px(1.), "one row wide");
}

/// UI-28, patch 0009: the height of a row given from outside, such as the line of the editor; without it 1.6 times the
/// size of the font, as before.
#[gpui_kit::test]
fn ui28_the_height_of_a_row_is_given_from_outside(cx: &mut TestAppContext) {
    let given = Setting {
        row_height: Some(px(31.)),
        ..AS_IT_WAS
    };
    let window = open(given, cx);
    let (number, _) = line(window, "original", 3);
    assert_eq!(number.size.height, px(31.));
    let (below, _) = line(window, "original", 5);
    assert_eq!(below.top() - number.top(), px(62.), "two rows below");

    let window = open(AS_IT_WAS, cx);
    let (number, _) = line(window, "original", 3);
    let font = window.update(|window, cx| {
        let rem = window.rem_size();
        rem * (f32::from(gpui_kit::component::ActiveTheme::theme(cx).mono_font_size) / 16.)
    });
    assert!(
        (number.size.height - font * 1.6).abs() < px(0.5),
        "{number:?}"
    );
}

/// UI-28, patch 0009: in one column the numbers of both sides stay at the left, as the reference has them there too;
/// the lane after them is two rows wide with the setting.
#[gpui_kit::test]
fn ui28_one_column_keeps_its_numbers_at_the_left(cx: &mut TestAppContext) {
    let unified = Setting {
        mode: DiffMode::Unified,
        ..MIDDLE
    };
    let window = open(unified, cx);
    let (number, text) = line(window, "modified", 2);
    assert!(number.right() <= text.left(), "{number:?} {text:?}");
    let changed = marker(window, ("marker-modified", 2));
    assert!(number.right() <= changed.left() && changed.right() <= text.left());
    let row = number.size.height;
    assert!(
        (changed.size.width - row * 2.).abs() < px(1.),
        "two rows wide"
    );
}
