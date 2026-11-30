//! "The view takes the keys" (`native-content.key-context`, docs/decisions/0051, 0052): while the focus is in
//! the view of a tool window that names a key context, such as the terminal, the view gets every keystroke
//! before the key bindings, so that a shell gets Escape, Ctrl+M, the arrows and the letters that a binding of
//! the IDE would take. The IDE keeps:
//!
//! - the keystrokes with Cmd: no terminal sends them to a program on macOS;
//! - the keystrokes of the bindings whose condition has the key of the window and holds there, the
//!   condition of their command included: `context = "terminal"` is how the user and the plugin keep a key;
//! - a keystroke that goes on with a sequence of keys the user started (such a sequence starts only with
//!   the previous rule);
//! - a double tap of a modifier, such as Shift Shift: it is not a key of the keyboard.
//!
//! GPUI stops a keystroke that an interceptor stops before the elements hear of it, so the core gives it to
//! the view itself. A keystroke the view does not take goes on as any other. The interceptor is the core's:
//! Clippy forbids a plugin `App::intercept_keystrokes` (`crates/builtin/clippy.toml`).

use gpui_kit::{App, KeyBindingContextPredicate as Predicate, KeyContext, Keystroke};

use super::WindowViews;
use crate::{double_tap, per_window};

/// Once for the process, after the interceptor of [`commands`](crate::commands), which binds the keys of the
/// project of the window: the bindings this one looks at are the ones of that project.
pub(crate) fn install(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        let keystroke = &event.keystroke;
        if is_kept_by_the_ide(keystroke) || window.has_pending_keystrokes() {
            return;
        }
        let here = window.window_handle().window_id();
        let taker = per_window::get::<WindowViews>(here, cx).and_then(|views| {
            let mut takers = views.takers.iter();
            let taker = takers.find(|taker| taker.focus.contains_focused(window, cx))?;
            Some((taker.key.clone(), taker.keys.clone()))
        });
        let Some((key, take)) = taker else {
            return;
        };
        if is_bound_with(keystroke, &key, &event.context_stack, cx) {
            return;
        }
        if take(keystroke, window, cx) {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// The keystrokes that never go to a view: with Cmd, of a lone modifier, of a double tap.
fn is_kept_by_the_ide(keystroke: &Keystroke) -> bool {
    let is_double_tap = double_tap::Modifier::ALL
        .into_iter()
        .any(|modifier| double_tap::key(modifier) == keystroke.key);
    keystroke.modifiers.platform || keystroke.is_modifier_key() || is_double_tap
}

/// Whether a binding of the keystroke, or a sequence that starts with it, names the key in its condition and
/// holds where the focus is.
fn is_bound_with(keystroke: &Keystroke, key: &str, stack: &[KeyContext], cx: &App) -> bool {
    let bindings = cx.key_bindings();
    let bindings = bindings.borrow();
    let typed = std::slice::from_ref(keystroke);
    let mut bindings = bindings.bindings();
    bindings.any(|binding| {
        let predicate = binding.predicate();
        binding.match_keystrokes(typed).is_some()
            && predicate.is_some_and(|predicate| {
                names(&predicate, key) && predicate.depth_of(stack).is_some()
            })
    })
}

/// Whether a predicate names a key anywhere in it.
pub(super) fn names(predicate: &Predicate, key: &str) -> bool {
    match predicate {
        Predicate::Identifier(name) => name == key,
        Predicate::Equal(name, _) | Predicate::NotEqual(name, _) => name == key,
        Predicate::Not(inner) => names(inner, key),
        Predicate::Descendant(left, right)
        | Predicate::And(left, right)
        | Predicate::Or(left, right) => names(left, key) || names(right, key),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{KeyBindingContextPredicate as Predicate, Keystroke};
    use webcyclone_core::Condition;

    use super::{is_kept_by_the_ide, names};
    use crate::commands::condition_predicate;

    /// RUN-1: the keys of a condition are found however the core writes it for GPUI.
    #[test]
    fn run1_a_condition_names_the_key_of_the_window() {
        for (condition, named) in [
            ("terminal", true),
            ("main-window && terminal", true),
            ("editor || (tool-window && !terminal)", true),
            ("terminal == x", true),
            ("tool-window == terminal", false),
            ("terminals", false),
            ("main-window", false),
        ] {
            let condition = Condition::parse(condition).unwrap();
            let predicate = condition_predicate(&condition);
            assert_eq!(names(&predicate, "terminal"), named, "{condition}");
        }
        let gpui = Predicate::parse("a > terminal").unwrap();
        assert!(names(&gpui, "terminal"));
    }

    /// RUN-1: Cmd, a lone modifier and a double tap stay with the IDE; the rest may go to the view.
    #[test]
    fn run1_the_keys_with_cmd_and_the_double_taps_stay_with_the_ide() {
        for (keys, kept) in [
            ("cmd-k", true),
            ("cmd-shift-a", true),
            ("shift", true),
            ("doubleshift", true),
            ("doublecmd", true),
            ("ctrl-m", false),
            ("escape", false),
            ("alt-up", false),
            ("f12", false),
            ("ф", false),
            ("a", false),
        ] {
            let keystroke = Keystroke::parse(keys).unwrap();
            assert_eq!(is_kept_by_the_ide(&keystroke), kept, "{keys}");
        }
    }
}
