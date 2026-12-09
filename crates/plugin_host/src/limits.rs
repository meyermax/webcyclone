//! What a plugin may take: time, memory, stack, the size of what it gives (PL-16).

use std::time::Duration;

/// The limits of the plugins of a host. The times of the handlers are the ones of the core
/// (`webcyclone_core::Limits`; a test of this crate compares them): the core ends a call that takes longer, and
/// the host stops the code of the plugin at the same time instead of letting it run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// An event: a setting changed, a document changed, the user did something in a tool window.
    pub event: Duration,
    /// A command, a request for the content of a tool window, a pick list, the terminal.
    pub command: Duration,
    /// What a language provider is asked while the user types.
    pub suggestion: Duration,
    /// What a language provider is asked when the user waits for the answer.
    pub answer: Duration,
    /// A search.
    pub search: Duration,
    /// Loading a plugin: the top level of its modules runs; and compiling it to bytecode.
    pub load: Duration,
    /// How long a call waits for the code of a plugin to be made — the engine and the converter compiled the first
    /// time, its TypeScript converted, the top level of its modules run —, after the first frame of the window of
    /// its project: not in the limit of its handler, which counts from the start of the code of the handler
    /// (docs/decisions/0104). Past it the call ends with `plugin.loading`; the loading goes on.
    pub waking: Duration,
    /// How long an event of documents, of the project or of a setting waits for the instance of its plugin — it runs
    /// the code of one call at a time — before its code starts: not in the limit of the event, which counts from the
    /// start of its code. Past it the event is given up before its code starts and owed to the instance — `lost`,
    /// `rescan`, the value of the setting —, told once a call of the instance ends (docs/decisions/0109). Shorter than
    /// the time a command waits for the events before it (`webcyclone_core::Limits::start`).
    pub busy: Duration,
    /// How long the code of a call may run after its limit before it is stopped with a trap of WASM, when it did
    /// not stop on the interrupt of QuickJS: a loop inside one operation of QuickJS, code of the engine itself.
    /// The instance is thrown away then. Counted in ticks of the epoch that find the code running, so a busy
    /// machine does not make it shorter.
    pub grace: Duration,
    /// The linear memory of an instance.
    pub memory_bytes: usize,
    /// The allocator of QuickJS: less than the memory, so that a plugin that takes too much gets an exception and
    /// the code of the engine still has memory.
    pub heap_bytes: u64,
    /// The stack of QuickJS: deeper recursion throws `RangeError`.
    pub stack_bytes: u32,
    /// The stack of WASM: more than QuickJS needs for `stack_bytes`, so that QuickJS stops first.
    pub wasm_stack_bytes: usize,
    /// What a handler returns or a service is given at most.
    pub response_bytes: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            event: Duration::from_millis(50),
            command: Duration::from_secs(5),
            suggestion: Duration::from_secs(5),
            answer: Duration::from_secs(30),
            search: Duration::from_secs(60),
            load: Duration::from_secs(5),
            waking: Duration::from_secs(5),
            busy: Duration::from_secs(2),
            grace: Duration::from_millis(20),
            memory_bytes: 128 << 20,
            heap_bytes: 96 << 20,
            stack_bytes: 512 << 10,
            wasm_stack_bytes: 2 << 20,
            response_bytes: 16 << 20,
        }
    }
}

/// Which limit a handler of the world has; `None` for a background task, which the core does not limit either.
/// `crate::generated::HANDLERS` has every handler; a test checks that each is here.
pub(crate) fn limit_of(limits: &Limits, handler: &str) -> Option<Option<Duration>> {
    Some(match handler {
        "command-handler.run" => Some(limits.command),
        "settings-handler.changed" => Some(limits.event),
        "tool-window-handler.tree-children"
        | "tool-window-handler.list-items"
        | "tool-window-handler.text"
        | "tool-window-handler.table-rows"
        | "tool-window-handler.form" => Some(limits.command),
        "tool-window-handler.event" => Some(limits.event),
        "document-handler.event" | "project-handler.event" | "vcs-handler.event" => {
            Some(limits.event)
        }
        "language-handler.complete"
        | "language-handler.resolve-completion"
        | "language-handler.hover"
        | "language-handler.signatures"
        | "language-handler.document-symbols" => Some(limits.suggestion),
        "language-handler.locate"
        | "language-handler.prepare-rename"
        | "language-handler.rename"
        | "language-handler.code-actions"
        | "language-handler.resolve-code-action"
        | "language-handler.format"
        | "language-handler.line-marks" => Some(limits.answer),
        "search-handler.search" => Some(limits.search),
        "background-handler.run" => None,
        // The limits of the core for the bases and the annotations of version control.
        "vcs-handler.base" => Some(Duration::from_secs(5)),
        "vcs-handler.annotations" => Some(Duration::from_secs(30)),
        "pick-list-handler.items" | "terminal-handler.run" | "terminal-handler.stop" => {
            Some(limits.command)
        }
        // The engine itself: compiling a plugin, waiting until it is loaded.
        "engine.compile" => Some(limits.load),
        "engine.activate" => Some(limits.command),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-16: every handler of the world has a limit of its own, not the fallback of an unknown name.
    #[test]
    fn pl16_every_handler_of_the_world_has_a_limit() {
        let limits = Limits::default();
        let unknown: Vec<_> = crate::generated::HANDLERS
            .iter()
            .filter(|handler| limit_of(&limits, handler).is_none())
            .collect();
        assert!(
            unknown.is_empty(),
            "add them to limit_of in crates/plugin_host/src/limits.rs: {unknown:?}"
        );
        assert_eq!(
            limit_of(&limits, "command-handler.run"),
            Some(Some(limits.command))
        );
        assert_eq!(limit_of(&limits, "background-handler.run"), Some(None));
    }
}
