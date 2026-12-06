//! The methods of the table that do not answer yet, by the step of stage 5 that makes their handlers: the only list
//! of them. A method here is in no reference, no list of tools and no help: an agent never sees a method that does
//! not answer. A step that adds the handlers of its methods removes its entry, nothing else (full paths, no shared
//! imports: the steps that run at once never change the same lines); a test of the
//! application fails while a method here has a handler or a method elsewhere has none
//! (`crates/app/src/control`). After step 9 the list is empty (docs/decisions/0092).

/// Methods waiting for the handlers of one step.
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    /// The step of stage 5 (`docs/plans/stage-5.md`).
    pub step: u8,
    pub methods: &'static [&'static str],
}

/// Empty since step 9: every method of the table answers. The next method that waits for its handler comes back
/// here with its step, as a full path of its type.
pub const NOT_YET: &[Waiting] = &[];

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
