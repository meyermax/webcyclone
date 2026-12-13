//! The methods of the table that do not answer yet, by the step of the plan of the stage that makes their handlers: the
//! only list of them. A method here is in no reference, no list of tools and no help, and no text an agent reads names
//! it: an agent never sees a method that does not answer. A step that adds the handlers of its methods removes its
//! entry, nothing else (full paths, no shared imports: the steps that run at once never change the same lines); a
//! test of the application fails while a method here has a handler or a method elsewhere has none
//! (`crates/app/src/control`). Stage 5 emptied the list at its step 9 (docs/decisions/0092); stage 6 fills it with
//! the methods of the port to Rust (docs/decisions/0125), and its step 6 empties it again.

/// Methods waiting for the handlers of one step.
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    /// The step of stage 6 (`docs/plans/stage-6.md`).
    pub step: u8,
    pub methods: &'static [&'static str],
}

/// The name of the method of a type: a name that is no method is an error of the compiler, not of a test.
const fn name<M: crate::table::Spec>() -> &'static str {
    M::METHOD.name
}

/// The methods of the port to Rust (stage 6) by the steps that make their handlers.
pub const NOT_YET: &[Waiting] = &[
    // Step 3: the project of the port and the task of an agent (AG-12).
    Waiting {
        step: 3,
        methods: &[name::<crate::methods::plugins::PluginsPort>()],
    },
    // Step 4: the compiler, the sandbox and the build (AG-13).
    Waiting {
        step: 4,
        methods: &[name::<crate::methods::plugins::PluginsPortCheck>()],
    },
    // Step 6: the gate of the recordings and the mark of what it checked (AG-14).
    Waiting {
        step: 6,
        methods: &[
            name::<crate::methods::plugins::PluginsPortActivate>(),
            name::<crate::methods::plugins::PluginsPortInfo>(),
        ],
    },
];

/// Whether `method` waits for its handler.
pub fn is_waiting(method: &str) -> bool {
    NOT_YET
        .iter()
        .any(|waiting| waiting.methods.contains(&method))
}

/// The step that makes the handler of `method`, while it waits.
pub fn step_of(method: &str) -> Option<u8> {
    NOT_YET
        .iter()
        .find(|waiting| waiting.methods.contains(&method))
        .map(|waiting| waiting.step)
}
