//! Context keys of the core and key contexts of GPUI.

use gpui_kit::{KeyBindingContextPredicate as Predicate, KeyContext, Window};
use webcyclone_core::{Condition, ContextKeys};

use crate::key_contexts;

/// The context keys where the focus is: what the focused element and the elements around it set with
/// `key_context`. Without focus there are none.
///
/// Take them before a palette opens and moves the focus, to list and to run commands as if it was
/// still where the user left it.
pub fn context_keys(window: &Window) -> ContextKeys {
    flat(&window.context_stack())
}

/// All the keys of a stack of key contexts, and the element selected in the tool window of the deepest one
/// that has it ([`key_contexts::ELEMENT`]).
pub(crate) fn flat(stack: &[KeyContext]) -> ContextKeys {
    let mut keys = ContextKeys::new();
    for context in stack {
        for entry in context.primary().into_iter().chain(context.secondary()) {
            match &entry.value {
                Some(value) if entry.key.as_ref() == key_contexts::ELEMENT => {
                    keys.set_element(value.as_ref());
                }
                Some(value) => keys.set(entry.key.as_ref(), value.as_ref()),
                None => keys.add(entry.key.as_ref()),
            }
        }
    }
    keys
}

/// The GPUI predicate that holds when the condition holds over [`flat`] context keys.
///
/// GPUI evaluates a predicate against one element of the path to the focused one at a time and prefers
/// the binding that matches deeper in the tree. Conditions of the core are about the whole path, and the
/// priority of a binding is its place in the keymap. A negation is the one predicate that GPUI evaluates
/// over the whole path, so a key becomes a double negation: it gives the same at every depth, and all
/// bindings of the keymap match at the greatest one, like those without a predicate.
pub(crate) fn predicate(condition: &Condition) -> Predicate {
    build(condition, true)
}

/// `holds` is false for the opposite of the condition. Negations go down to the keys this way: each one
/// around another costs GPUI as many evaluations as there are elements, and a plugin may write many.
fn build(condition: &Condition, holds: bool) -> Predicate {
    let key = |predicate| {
        let nowhere = not(predicate);
        if holds { not(nowhere) } else { nowhere }
    };
    match condition {
        Condition::Key(name) => key(Predicate::Identifier(name.clone().into())),
        Condition::Equal { key: name, value } => {
            key(Predicate::Equal(name.clone().into(), value.clone().into()))
        }
        Condition::Not(condition) => build(condition, !holds),
        Condition::All(conditions) | Condition::Any(conditions) => {
            let is_all = matches!(condition, Condition::All(_)) == holds;
            let predicates = conditions.iter().map(|condition| build(condition, holds));
            let joined = predicates.reduce(|left, right| {
                let (left, right) = (Box::new(left), Box::new(right));
                if is_all {
                    Predicate::And(left, right)
                } else {
                    Predicate::Or(left, right)
                }
            });
            joined.unwrap_or_else(|| {
                // No element has a key without a name.
                let always = not(Predicate::Identifier("".into()));
                if is_all { always } else { not(always) }
            })
        }
    }
}

fn not(predicate: Predicate) -> Predicate {
    Predicate::Not(Box::new(predicate))
}

#[cfg(test)]
mod tests {
    use gpui_kit::KeyContext;
    use webcyclone_core::Condition;

    use super::{flat, predicate};

    /// Key contexts from the root to the focused element: `["app", "editor mode=full"]`.
    fn stack(contexts: &[&str]) -> Vec<KeyContext> {
        let contexts = contexts.iter();
        contexts
            .map(|context| KeyContext::parse(context).expect("a key context"))
            .collect()
    }

    /// What GPUI and the core say about a condition. GPUI must see the match at the greatest depth.
    fn check(condition: &str, stack: &[KeyContext]) -> bool {
        let condition = Condition::parse(condition).expect("a condition");
        let holds = condition.holds(&flat(stack));
        let depth = holds.then_some(stack.len());
        assert_eq!(
            predicate(&condition).depth_of(stack),
            depth,
            "`{condition}` with {stack:?}"
        );
        holds
    }

    #[test]
    fn ui1_the_keys_of_all_elements_around_the_focus_count() {
        let stack = stack(&["app", "dock side=left", "editor mode=full"]);
        for (condition, holds) in [
            ("app", true),
            ("app && editor", true),
            ("dock && mode == full", true),
            ("side == left", true),
            ("side == right", false),
            ("side != left", false),
            ("side != right", true),
            ("!app", false),
            ("!terminal", true),
            ("app && !editor", false),
            ("!(app && editor)", false),
            ("!(app && terminal)", true),
            ("terminal || editor", true),
        ] {
            assert_eq!(check(condition, &stack), holds, "{condition}");
        }
    }

    #[test]
    fn ui1_an_empty_list_of_conditions_is_the_same_for_gpui() {
        let stack = stack(&["app", "editor"]);
        for (condition, depth) in [
            (Condition::All(Vec::new()), Some(2)),
            (Condition::Any(Vec::new()), None),
        ] {
            assert_eq!(predicate(&condition).depth_of(&stack), depth);
        }
    }

    /// REL-1: GPUI evaluates a negation once per element, so nested ones would multiply. This test ends
    /// only if they do not.
    #[test]
    fn rel1_nested_negations_do_not_slow_the_keys_down() {
        let deep = format!("{}editor", "!".repeat(Condition::MAX_DEPTH));
        let contexts = ["element"; 12];
        assert!(!check(&deep, &stack(&contexts)));
        let nested = (0..Condition::MAX_DEPTH / 2)
            .fold("a".to_owned(), |inner, _| format!("!({inner} && b)"));
        assert!(check(&nested, &stack(&contexts)));
    }

    /// GPUI and the core agree on conditions and contexts nobody chose.
    #[test]
    fn ui1_gpui_and_the_core_evaluate_conditions_alike() {
        let mut random = Random(1);
        let mut held = 0;
        let mut checked = 0;
        for _ in 0..20_000 {
            let condition = random.condition(3);
            let contexts = random.contexts();
            let contexts: Vec<_> = contexts.iter().map(String::as_str).collect();
            checked += 1;
            held += usize::from(check(&condition, &stack(&contexts)));
        }
        // Both answers are common, so the check means something.
        assert!((checked / 4..checked * 3 / 4).contains(&held), "{held}");
    }

    /// The same numbers every time.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 33) % limit
        }

        fn pick<'a>(&mut self, words: &[&'a str]) -> &'a str {
            let count = words.len() as u64;
            words[self.below(count) as usize]
        }

        fn condition(&mut self, depth: u32) -> String {
            let key = self.pick(&["a", "b", "c"]);
            let value = self.pick(&["x", "y"]);
            match self.below(if depth == 0 { 3 } else { 6 }) {
                0 => key.to_owned(),
                1 => format!("{key} == {value}"),
                2 => format!("{key} != {value}"),
                3 => format!("!({})", self.condition(depth - 1)),
                4 => format!(
                    "({}) && ({})",
                    self.condition(depth - 1),
                    self.condition(depth - 1)
                ),
                _ => format!(
                    "({}) || ({})",
                    self.condition(depth - 1),
                    self.condition(depth - 1)
                ),
            }
        }

        fn contexts(&mut self) -> Vec<String> {
            let count = 1 + self.below(3);
            let mut contexts = Vec::new();
            for _ in 0..count {
                let mut context = String::from("element");
                for key in ["a", "b", "c"] {
                    match self.below(5) {
                        0 => context += &format!(" {key}"),
                        1 => context += &format!(" {key}=x"),
                        2 => context += &format!(" {key}=y"),
                        _ => {}
                    }
                }
                contexts.push(context);
            }
            contexts
        }
    }
}
