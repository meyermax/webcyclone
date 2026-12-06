//! The methods of the table that do not answer yet, by the step of stage 5 that makes their handlers: the only list
//! of them. A method here is in no reference, no list of tools and no help: an agent never sees a method that does
//! not answer. A step that adds the handlers of its methods removes its entry, nothing else (full paths, no shared
//! imports: the steps that run at once never change the same lines); a test of the
//! application fails while a method here has a handler or a method elsewhere has none
//! (`crates/app/src/control`). After step 9 the list is empty (docs/decisions/0092).

use crate::{methods as m, table::Spec};

/// Methods waiting for the handlers of one step.
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    /// The step of stage 5 (`docs/plans/stage-5.md`).
    pub step: u8,
    pub methods: &'static [&'static str],
}

const fn name<M: Spec>() -> &'static str {
    M::METHOD.name
}

pub const NOT_YET: &[Waiting] = &[
    // Step 3: the channel.
    Waiting {
        step: 3,
        methods: &[name::<m::app::AppInfo>()],
    },
    // Step 4: reading (AG-2).
    Waiting {
        step: 4,
        methods: &[
            name::<m::documents::DocumentsList>(),
            name::<m::documents::DocumentsText>(),
            name::<m::diagnostics::DiagnosticsList>(),
            name::<m::plugins::PluginsList>(),
            name::<m::plugins::PluginsLog>(),
        ],
    },
    // Step 5: actions and what is closed (AG-3, AG-5).
    Waiting {
        step: 5,
        methods: &[
            name::<m::commands::CommandsList>(),
            name::<m::commands::CommandsExecute>(),
            name::<m::settings::SettingsList>(),
            name::<m::settings::SettingsSet>(),
            name::<m::settings::SettingsReset>(),
            name::<m::keymap::KeymapBind>(),
            name::<m::keymap::KeymapUnbind>(),
            name::<m::plugins::PluginsCreate>(),
            name::<m::plugins::PluginsReload>(),
            name::<m::plugins::PluginsFreeze>(),
            name::<m::plugins::PluginsUnfreeze>(),
        ],
    },
    // Step 6: the repository of the configuration (AG-4).
    Waiting {
        step: 6,
        methods: &[
            name::<m::changes::ChangesList>(),
            name::<m::changes::ChangesCommit>(),
            name::<m::changes::ChangesRollback>(),
        ],
    },
    // Step 7: the recording (AG-9, AG-10).
    Waiting {
        step: 7,
        methods: &[
            name::<m::recording::RecordingStart>(),
            name::<m::recording::RecordingStop>(),
            name::<m::recording::RecordingList>(),
        ],
    },
    // Step 8: the replay, the tests of a plugin (AG-11).
    Waiting {
        step: 8,
        methods: &[name::<m::plugins::PluginsTest>()],
    },
    // Step 9: the documentation (AG-7, AG-8).
    Waiting {
        step: 9,
        methods: &[
            name::<m::docs::DocsList>(),
            name::<m::docs::DocsGet>(),
            name::<m::contract::ContractList>(),
            name::<m::contract::ContractGet>(),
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
