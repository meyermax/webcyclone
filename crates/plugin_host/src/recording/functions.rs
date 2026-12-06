//! What a recording keeps of each function of the contract (AG-10): data next to the WIT files
//! (`crates/plugin_api/recording-classes.txt`), generated into [`FUNCTIONS`] with the functions of the world.

use std::{collections::HashMap, sync::OnceLock};

pub(crate) use super::generated::FUNCTIONS;

/// What a recording keeps of the values of a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// Everything.
    Whole,
    /// The length and a keyed fingerprint instead of the value, at its parts, when its kind applies.
    Marked,
    /// Nothing of the value: a placeholder, at its parts, when its kind applies.
    Withheld,
}

/// What is kept out, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The content of a file outside of the project: when the call names a path outside of it.
    Outside,
    /// A secret of the plugin: always.
    Secret,
    /// The clipboard of the system: always.
    Clipboard,
    /// What a person typed into a window of the plugin: when the command is the one of a text prompt of the plugin
    /// or of the button of its form.
    Typed,
}

impl Kind {
    /// The word of its placeholders: `⟨secret 1⟩`.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Secret => "secret",
            Self::Clipboard => "clipboard",
            Self::Typed => "typed",
        }
    }
}

/// A function of the contract.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Function {
    /// `<interface>.<function>`.
    pub(crate) name: &'static str,
    /// A handler of the plugin, which the core calls; else a service, which the plugin calls.
    #[allow(
        dead_code,
        reason = "what the replay of step 8 calls and what it answers"
    )]
    pub(crate) handler: bool,
    /// The plugin may do other things while it waits for the answer.
    pub(crate) is_async: bool,
    /// The names of its parameters in the TypeScript of the SDK.
    #[allow(
        dead_code,
        reason = "the order of the arguments, which the replay of step 8 reads"
    )]
    pub(crate) params: &'static [&'static str],
    pub(crate) class: Class,
    pub(crate) kind: Option<Kind>,
    /// Where in the recorded call: `answer.ok`, `args.value`, `args.args.*[typed].value.val`.
    pub(crate) parts: &'static [&'static str],
}

/// A function of the contract by its name.
pub(crate) fn function(name: &str) -> Option<&'static Function> {
    static TABLE: OnceLock<HashMap<&'static str, &'static Function>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        FUNCTIONS
            .iter()
            .map(|function| (function.name, function))
            .collect()
    });
    table.get(name).copied()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// AG-9, AG-10: the functions with a class are the functions of the bridge — every service with its check and
    /// every handler with its limit — and no other.
    #[test]
    fn ag9_ag10_every_function_of_the_bridge_has_a_class() {
        let classified: BTreeSet<&str> = FUNCTIONS.iter().map(|function| function.name).collect();
        let services = crate::generated::SERVICES.iter().copied();
        let bridge: BTreeSet<&str> = services
            .chain(crate::generated::HANDLERS.iter().copied())
            .collect();
        assert_eq!(classified, bridge);
        assert_eq!(classified.len(), FUNCTIONS.len(), "a function twice");
        let handlers = FUNCTIONS.iter().filter(|function| function.handler);
        let handlers: BTreeSet<&str> = handlers.map(|function| function.name).collect();
        let expected: BTreeSet<&str> = crate::generated::HANDLERS.iter().copied().collect();
        assert_eq!(handlers, expected);
        for function in FUNCTIONS {
            let keeps_out = function.class != Class::Whole;
            assert_eq!(keeps_out, function.kind.is_some(), "{}", function.name);
            assert_eq!(keeps_out, !function.parts.is_empty(), "{}", function.name);
        }
    }
}
