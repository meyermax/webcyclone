//! The listeners of a view — of the mouse, of the keys of an element, of an action, of the events of another
//! entity — with their panic stopped inside them (REL-1; review C of stage 3, finding 12; docs/decisions/0064), as
//! the commands and the keys of a view are (`views.rs`). GPUI calls a listener from a function of the system that
//! may not unwind: a panic that left it would end the application with every project, and a panic stopped outside
//! the update of the view would leave the view leased for ever. So the panic is stopped in the listener, in the
//! update of its view; the event is not handled, and the core shows the error ([`ViewFailures`]).
//!
//! A view of a plugin sets its listeners only through these: Clippy forbids the methods of `Context` that take a
//! listener (`crates/builtin/clippy.toml`), and a test of the policy reads every `.on_…(` of the views of the
//! plugins (`crates/app/tests/policy/view_listeners.rs`).

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use gpui_kit::{App, Context, Entity, EventEmitter, Global, Subscription, Window};
use webcyclone_plugin_api::errors::ApiError;

use crate::FAILED;

/// What the core does with the error of a listener that panicked: shows it in the window of the view. Set once
/// by the core; without it the error is not shown, and the panic still stays in the listener.
#[derive(Clone)]
pub struct ViewFailures(Rc<ShowFailure>);

/// How the core shows the error of a listener: in the window of the view.
type ShowFailure = dyn Fn(ApiError, &mut Window, &mut App);

impl ViewFailures {
    pub fn new(show: impl Fn(ApiError, &mut Window, &mut App) + 'static) -> Self {
        Self(Rc::new(show))
    }
}

impl Global for ViewFailures {}

/// A listener of an element of a view (`on_click`, `on_mouse_down`, `on_action`, `on_key_down`…), `place` naming it
/// for the error.
pub fn guarded<E: ?Sized + 'static>(
    place: &'static str,
    listener: impl Fn(&E, &mut Window, &mut App) + 'static,
) -> impl Fn(&E, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let done = catch_unwind(AssertUnwindSafe(|| listener(event, window, cx)));
        if let Err(panic) = done {
            report(place, &*panic, window, cx);
        }
    }
}

/// A listener of an element that updates the view, as `cx.listener` makes it: the panic stops inside the update.
pub fn guarded_listener<V: 'static, E: ?Sized + 'static>(
    cx: &Context<V>,
    place: &'static str,
    listener: impl Fn(&mut V, &E, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(&E, &mut Window, &mut App) + 'static {
    cx.listener(move |view, event, window, cx| {
        let done = catch_unwind(AssertUnwindSafe(|| listener(view, event, window, cx)));
        if let Err(panic) = done {
            report(place, &*panic, window, cx);
        }
    })
}

/// The events of another entity for the view, as `cx.subscribe` gives them: the panic stops inside the update.
pub fn guarded_subscribe<V: 'static, T: EventEmitter<Event> + 'static, Event: 'static>(
    cx: &mut Context<V>,
    entity: &Entity<T>,
    place: &'static str,
    listener: impl FnMut(&mut V, Entity<T>, &Event, &mut Context<V>) + 'static,
) -> Subscription {
    let mut listener = listener;
    cx.subscribe(entity, move |view, emitter, event, cx| {
        let done = catch_unwind(AssertUnwindSafe(|| listener(view, emitter, event, cx)));
        // The panic stays here; with no window at hand the core is not told (the events of entities are the
        // plugin's own).
        let _ = (place, done.is_err());
    })
}

fn failed(place: &str, panic: &(dyn Any + Send)) -> ApiError {
    let why = panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    ApiError {
        code: FAILED.into(),
        place: format!("listener {place}"),
        message: format!("the view panicked: {why}"),
        expected: "a view that handles its events".into(),
        fix: "close the view and open it again; report the error of its plugin".into(),
        source: None,
    }
}

fn report(place: &str, panic: &(dyn Any + Send), window: &mut Window, cx: &mut App) {
    let error = failed(place, panic);
    if let Some(failures) = cx.try_global::<ViewFailures>().cloned() {
        (failures.0)(error, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
        StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div, px,
    };

    use super::*;

    struct Button {
        clicks: usize,
        _focus: FocusHandle,
    }

    impl Render for Button {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .id("button")
                    .debug_selector(|| "button".to_owned())
                    .size(px(50.))
                    .on_click(guarded_listener(
                        cx,
                        "test button",
                        |button: &mut Self, _, _, cx| {
                            button.clicks += 1;
                            cx.notify();
                            assert!(button.clicks != 1, "the first click panics");
                        },
                    )),
            )
        }
    }

    /// REL-1 (review C of stage 3, finding 12): a listener of a view that panics does not end the process and does not
    /// leave the view leased: the error reaches the core, and the next click reaches the view again.
    #[gpui_kit::test]
    fn rel1_a_panic_of_a_listener_stays_in_the_view(cx: &mut TestAppContext) {
        let shown: Rc<std::cell::RefCell<Vec<ApiError>>> = Rc::default();
        let seen = shown.clone();
        cx.update(|cx| {
            cx.set_global(ViewFailures::new(move |error, _, _| {
                seen.borrow_mut().push(error)
            }));
        });
        let (button, cx) = cx.add_window_view(|_, cx| Button {
            clicks: 0,
            _focus: cx.focus_handle(),
        });
        let click = |cx: &mut gpui_kit::VisualTestContext| {
            let bounds = cx.debug_bounds("button").expect("the button is drawn");
            cx.simulate_click(bounds.center(), gpui_kit::Modifiers::none());
        };
        cx.run_until_parked();
        let first = catch_unwind(AssertUnwindSafe(|| click(cx)));
        assert!(
            first.is_ok(),
            "a panic of a listener left it: in the application it ends every project"
        );
        assert_eq!(shown.borrow().len(), 1, "the core is told");
        assert_eq!(shown.borrow()[0].code, FAILED);
        assert!(shown.borrow()[0].message.contains("the first click panics"));
        click(cx);
        assert_eq!(
            button.read_with(cx, |button, _| button.clicks),
            2,
            "the view is not left leased: the next click reaches it"
        );
    }
}
