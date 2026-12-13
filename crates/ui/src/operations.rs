//! The indicator of operations at the right of the status bar and the list of the operations above it (UI-10,
//! docs/decisions/0115): what the application does that a person waits for, or that goes on behind their back. The
//! core says what runs and when it is shown (`webcyclone_core::Operations`); here it is drawn.
//!
//! The indicator shows the operation shown longest — it does not jump while short ones come and go —, how many there
//! are, and the bar of its progress: filled to the fraction when it is known, else a segment that goes to and fro.
//! The segment moves in the scene of the window, not by drawing the window again: an operation that goes on costs no
//! frames of the views (`TimedTransformation` of GPUI), at most [`GOING_ON_FPS`] presents a second.

use std::{rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, Easing, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    TimedTransformation, Transformation, Window,
    component::{
        ActiveTheme as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        progress::Progress,
        tooltip::Tooltip,
        v_flex,
    },
    div, point,
    prelude::FluentBuilder as _,
    px, svg,
};
use rust_i18n::t;
use webcyclone_core::{CoreText, ShownOperation, ShownText};

/// Element id of the indicator in the status bar.
pub const INDICATOR_ID: &str = "status:operations";
/// Element id of the list of operations above it.
pub const LIST_ID: &str = "operations-list";
/// Element id of the bar of the indicator.
pub const INDICATOR_BAR_ID: &str = "status:operations-bar";
/// Element id of the number of the other operations in the indicator.
pub const MORE_ID: &str = "status:operations-more";

/// Element id of an operation in the list.
pub fn operation_id(id: u64) -> SharedString {
    format!("operation:{id}").into()
}

/// Element id of the bar of an operation in the list.
pub fn operation_bar_id(id: u64) -> SharedString {
    format!("operation-bar:{id}").into()
}

/// Element id of what an operation does now, in the list.
pub fn detail_id(id: u64) -> SharedString {
    format!("operation-detail:{id}").into()
}

/// Element id of the button that stops an operation.
pub fn stop_id(id: u64) -> SharedString {
    format!("operation-stop:{id}").into()
}

/// Element id of the segment that says that an operation goes on, without a known fraction.
pub const GOING_ON_ID: &str = "operation-going-on";

/// How many frames a second the segment of an operation that goes on asks for at most.
pub const GOING_ON_FPS: f32 = 30.;

/// How long the segment takes from one end of the bar to the other.
const GOING_ON_PERIOD: Duration = Duration::from_millis(1200);

const INDICATOR_BAR_WIDTH: f32 = 96.;
const LIST_BAR_WIDTH: f32 = 320.;
const SEGMENT_SHARE: f32 = 0.3;
/// The widest title of the indicator: one line, cut at its end.
const INDICATOR_TITLE_WIDTH: f32 = 260.;
const LIST_WIDTH: f32 = 380.;

/// A pill the scene moves.
const SEGMENT: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="4" viewBox="0 0 40 4"><rect width="40" height="4" rx="2"/></svg>"#;

/// What a text is in the language of the interface (QA-4).
pub fn text(text: &ShownText) -> String {
    match text {
        ShownText::Text(text) | ShownText::Core(CoreText::Data(text)) => text.clone(),
        ShownText::Core(CoreText::LoadingPlugin { name }) => {
            t!("operations.loading_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::PreparingPlugins) => {
            t!("operations.preparing_plugins").into_owned()
        }
        ShownText::Core(CoreText::CompilingPlugin { name }) => {
            t!("operations.compiling_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::Downloading { download }) => {
            t!("operations.downloading", download = download).into_owned()
        }
        ShownText::Core(CoreText::Searching { text }) => {
            t!("operations.searching", text = text).into_owned()
        }
        ShownText::Core(CoreText::TestingPlugin { name }) => {
            t!("operations.testing_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::WaitingToWrite { file }) => {
            t!("operations.waiting_to_write", file = file).into_owned()
        }
        ShownText::Core(CoreText::Tries { count }) => match count {
            1 => t!("operations.tried_once").into_owned(),
            count => t!("operations.tried", count = count).into_owned(),
        },
        ShownText::Core(CoreText::InstallingRust { version }) => {
            t!("operations.installing_rust", version = version).into_owned()
        }
        ShownText::Core(CoreText::BuildingPort { name }) => {
            t!("operations.building_port", name = name).into_owned()
        }
        ShownText::Core(CoreText::CheckingPort { name }) => {
            t!("operations.checking_port", name = name).into_owned()
        }
    }
}

/// The bar of an operation: filled to its fraction, or a segment that goes to and fro.
fn bar(id: SharedString, fraction: Option<f32>, width: f32, cx: &App) -> AnyElement {
    let label: SharedString = match fraction {
        Some(fraction) => {
            let percent = (fraction * 100.).round() as u32;
            t!("operations.done", percent = percent).into()
        }
        None => t!("operations.going_on").into(),
    };
    let progress = Progress::new(id)
        .xsmall()
        .value(fraction.unwrap_or(0.) * 100.)
        .accessibility_label(label);
    let segment = fraction.is_none().then(|| {
        let length = width * SEGMENT_SHARE;
        let from = Transformation::translate(point(px(0.), px(0.)));
        let to = Transformation::translate(point(px(width - length), px(0.)));
        let moving = TimedTransformation::new(GOING_ON_PERIOD)
            .from(from)
            .to(to)
            .alternate()
            .with_easing(Easing::EaseInOut)
            .with_max_fps(GOING_ON_FPS);
        div()
            .id(GOING_ON_ID)
            .test_support()
            .absolute()
            .top_0()
            .left_0()
            .child(
                svg()
                    .data(SEGMENT)
                    .w(px(length))
                    .h(px(4.))
                    .text_color(cx.theme().progress_bar)
                    .with_timed_transformation(moving),
            )
    });
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(4.))
        .overflow_hidden()
        .child(progress)
        .children(segment)
        .into_any_element()
}

/// The indicator: nothing without operations. Pressing it opens the list; `open` — it is open, and the popover that
/// wraps it closes it.
pub(crate) fn indicator(shown: &[ShownOperation], open: bool, cx: &App) -> Option<AnyElement> {
    let first = shown.first()?;
    let theme = cx.theme();
    let title: SharedString = text(&first.title).into();
    let others = shown.len() - 1;
    let more = (others > 0).then(|| {
        let more = SharedString::from(t!("operations.more", count = others));
        div()
            .id(MORE_ID)
            .test_support()
            .role(Role::Status)
            .aria_label(more.clone())
            .flex_none()
            .text_color(theme.muted_foreground)
            .child(more)
    });
    let tooltip: SharedString = match shown.len() {
        1 => title.clone(),
        count => t!("operations.count", count = count).into(),
    };
    let hover = theme.list_hover;
    let indicator = h_flex()
        .id(INDICATOR_ID)
        .test_support()
        .role(Role::Button)
        .aria_label(title.clone())
        .h_full()
        .px_2()
        .gap_2()
        .text_color(theme.muted_foreground)
        .child(
            div()
                .max_w(px(INDICATOR_TITLE_WIDTH))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(title),
        )
        .children(more)
        .child(bar(
            INDICATOR_BAR_ID.into(),
            first.fraction,
            INDICATOR_BAR_WIDTH,
            cx,
        ))
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .when(!open, |indicator| {
            indicator
                .cursor_pointer()
                .hover(move |indicator| indicator.bg(hover))
                .on_click(|_, window, cx| {
                    use gpui_kit::Action as _;
                    let action =
                        crate::commands::RunCommand::new(crate::plugin::SHOW_BACKGROUND_OPERATIONS);
                    window.dispatch_action(action.boxed_clone(), cx);
                })
        });
    Some(indicator.into_any_element())
}

/// Stops an operation by its id: a person pressed its button.
pub(crate) type StopOperation = Rc<dyn Fn(u64, &mut Window, &mut App)>;

/// The list of every operation that runs: its title, what it does now, its bar, and the button that stops it when the
/// core can.
pub(crate) fn list(shown: &[ShownOperation], stop: StopOperation, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let rows: Vec<_> = shown
        .iter()
        .map(|operation| {
            let title: SharedString = text(&operation.title).into();
            let detail = operation
                .detail
                .as_ref()
                .map(text)
                .or_else(|| operation.ended.then(|| t!("operations.ended").into_owned()));
            let from = operation.from.clone();
            let button = operation.can_stop.then(|| {
                let (id, stop) = (operation.id, stop.clone());
                Button::new(stop_id(operation.id))
                    .icon(IconName::CircleX)
                    .xsmall()
                    .ghost()
                    .accessibility_label(
                        t!("operations.stop_named", title = title.clone()).into_owned(),
                    )
                    .tooltip(t!("operations.stop").into_owned())
                    .on_click(move |_, window, cx| stop(id, window, cx))
            });
            let line = |text: String| {
                div()
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(SharedString::from(text))
            };
            let detail = detail.map(|detail| {
                div()
                    .id(detail_id(operation.id))
                    .test_support()
                    .role(Role::Status)
                    .aria_label(SharedString::from(detail.clone()))
                    .child(line(detail).text_color(theme.muted_foreground))
            });
            h_flex()
                .id(operation_id(operation.id))
                .test_support()
                .role(Role::Status)
                .aria_label(title.clone())
                .w_full()
                .gap_2()
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(line(title.to_string()).text_color(theme.popover_foreground))
                        .children(from.map(|from| line(from).text_color(theme.muted_foreground)))
                        .children(detail)
                        .child(bar(
                            operation_bar_id(operation.id),
                            operation.fraction,
                            LIST_BAR_WIDTH,
                            cx,
                        )),
                )
                .children(button)
        })
        .collect();
    let nothing = rows.is_empty().then(|| {
        div()
            .text_color(theme.muted_foreground)
            .child(SharedString::from(t!("operations.nothing")))
    });
    v_flex()
        .id(LIST_ID)
        .test_support()
        .role(Role::List)
        .aria_label(SharedString::from(t!("operations.title")))
        .w(px(LIST_WIDTH))
        .p_2()
        .gap_3()
        .text_xs()
        .children(rows)
        .children(nothing)
        .into_any_element()
}
