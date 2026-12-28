//! The application core: the extension point registry, commands, keymap and settings.
//!
//! This crate does not depend on GPUI, so the core works and is tested without a user interface.
//! `crates/app/tests/policy/architecture.rs` checks that (AR-1).
//!
//! - [`Registry`] holds the plugins and what they contribute to the extension points.
//! - [`Calls`] is the only way to call a handler of a plugin: asynchronous, with a limit, guarded
//!   against panics and counted (AR-4, REL-1). It runs on a [`Runtime`] that the application provides.
//! - [`CoreServices`] are the services of the host that need neither an interface nor a disk: the
//!   diagnostics, the searches, the status items, the notifications, the background tasks.
//! - [`SettingsStore`] has the current values of the settings, [`Paths`] knows where their files are.
//! - [`api`] is the contract itself; `ui` and `editor` take its types from here.

/// The plugin API (`webcyclone-plugin-api`).
pub use webcyclone_plugin_api as api;

mod background;
mod call;
mod callers;
mod clipboard;
mod commands;
mod condition;
pub mod data_files;
pub mod debugger;
pub mod decorations;
mod diagnostics;
pub mod docker;
pub mod documents;
mod downloads;
mod error;
mod file_types;
mod fuzzy;
mod guard;
pub mod http;
mod id;
mod keymap;
mod labels;
mod languages;
mod leaving;
pub mod line_changes;
pub mod local_history;
pub mod nearest;
mod notifications;
pub mod offers;
mod operations;
mod own;
pub mod package_registry;
pub mod package_versions;
mod paths;
mod permissions;
mod pick_lists;
pub mod pictures;
mod point;
mod processes;
pub mod program_log;
mod project;
mod project_paths;
pub mod project_templates;
mod registry;
pub mod routes;
pub mod run_configurations;
mod runtime;
pub mod rust_build;
pub mod rust_toolchain;
mod search;
mod secrets;
mod seen;
mod services;
mod settings;
pub mod shell_scripts;
mod shown;
pub mod spelling;
mod status_items;
mod storage;
mod strings;
pub mod suggestions;
mod syntax;
mod system;
mod system_programs;
mod terminals;
pub mod test_runs;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod trust;
mod turns;
mod updates;
mod user_path;
mod vcs;
mod vcs_watcher;
mod version_control;
mod watchdog;
mod watcher;
pub mod writes;

pub use background::BackgroundTasks;
pub use call::{
    ACTIONS_PATIENCE, ANNOTATIONS_LIMIT, ASKED_BY_PERSON_WITHIN, Answer, BASE_LIMIT, Call,
    CallOrigin, Calls, ClockWait, ForAgent, HandlerClock, Limits, MAX_CALL_DEPTH,
    MAX_COMMANDS_IN_FLIGHT, PREPARING_LIMIT, Request, TOO_MANY_COMMANDS_FIX, call_origin,
    command_order, for_agent, handler_clock, is_for_agent, set_next_call_origin, with_call_origin,
    with_command_order,
};
pub use clipboard::{
    ClipboardRequest, ClipboardRequests, ClipboardService, TEXT_LIMIT as CLIPBOARD_TEXT_LIMIT,
    clipboard,
};
pub use commands::{
    CommandCatalog, CommandInfo, ELEMENT, ELEMENTS, MenuEntry, is_action, is_available,
    takes_element, takes_elements,
};
pub use condition::{Condition, ContextKeys};
pub use decorations::{
    DecorationsStore, MAX_FILES_OF_A_SOURCE, MAX_OF_A_SOURCE, SourceDecorations,
};
pub use diagnostics::{
    DiagnosticsStore, MAX_FILES_OF_A_PROVIDER, MAX_TEXT_OF_A_PROVIDER, Published,
};
pub use downloads::{Curl, Fetch, NetworkDownloads};
pub use error::ErrorCode;
pub use file_types::{Associations, name_fits};
pub use fuzzy::fuzzy_score;
pub use id::{CLIENT_PREFIX, ContributionId, PluginId, RESERVED as RESERVED_IDS, client_of_server};
pub use keymap::{
    Binding, Clash, Conflict, DOUBLE_TAP_INTERVAL_DEFAULT, DOUBLE_TAP_INTERVAL_SETTING,
    DOUBLE_TAP_INTERVALS, DOUBLE_TAP_MODIFIERS, KEYMAP_SETTING, Keymap, KeymapChanges, KeymapStore,
    Keys, Keystroke, Modifiers, NewBinding, Reason, Reload, Reserved, Scheme as KeymapScheme,
    Source, SystemShortcut, Trial, current_platform, double_tap_interval, platform_name,
    system_shortcuts, typing_context_keys,
};
pub use languages::{EXTENSIONS, LANGUAGES, check_grammar_files, language_of, language_of_plugins};
pub use leaving::{LeavingMarks, PluginLeaving, SHOWN_DOING, ShownMark};
pub use notifications::{
    AskedFirst, HIDES_AFTER, HISTORY, NotificationStore, PastNotification, SHOWN_OF_A_PLUGIN,
    ShownAction, ShownNotification,
};
pub use operations::{
    CallOperation, CoreText, EndedOperation, HearsEnds, Operation, OperationText, Operations,
    SHOWN_AFTER, SHOWN_AT_LEAST, ShownEnd, ShownOperation, ShownText, Stop, TOLD_EVERY,
    call_operation, report_for, show_waiting_writes,
};
pub use own::{NoCaller, OwnServices};
pub use paths::{CONFIG_DIR_VARIABLE, MOVED_DATA, Paths, lock_for_writing, write_whole};
pub use permissions::{
    AGENT_MARKS_FILE, AgentMark, AgentMarksFile, Answer as PermissionAnswer, EXTERNAL_TOOL,
    GRANTS_FILE, Grant, GrantPlace, GrantsFile, Need, PERSON_ONLY_COMMANDS, PERSONAL_SETTINGS,
    Permission, QUICK_LIST, RULES as PERMISSION_RULES, SHOWING_COMMANDS, Scope, allows_command,
    allows_host, allows_program, decide as decide_permissions, fingerprint, granted_of, host_of,
    is_for_a_person, line_of, need_of, not_granted,
};
pub use pick_lists::{PickListService, PickRequest, PickRequests, pick_lists};
pub use point::{ExtensionPoint, TrustLevel, contribution_trust};
pub use processes::{
    CORE_VARIABLES, FORBIDDEN_VARIABLES, Finishing, KEPT_VARIABLES, SystemProcesses,
    clean_environment, is_core_variable, is_forbidden_variable, untrusted_program,
};
pub use project::LocalProject;
pub use project_paths::{EncodingOf, ProjectPaths};
pub use registry::{
    AgentRule, Allowed, Change, Changes, Contested, Contributed, DrawsPicture, Entry, OfAPlugin,
    Pictures, PluginCode, PluginInfo, PluginStats, REQUESTED_DEPTH_HOLDS, Registry,
    contribution_place, third_party_plugin_id, third_party_plugin_name,
};
pub use runtime::Runtime;
pub use search::{PluginSearch, SearchResults, SearchRun, SearchUpdate};
pub use secrets::{
    CALL_LIMIT as SECRETS_CALL_LIMIT, PluginSecrets, SecretService, keychain_service,
};
pub use seen::Seen;
pub use services::{CoreServices, NotConnected};
pub use settings::{
    FileChanges, SettingChange, SettingChanges, SettingsDiagnostic, SettingsFiles, SettingsLayer,
    SettingsSeverity, SettingsStore, ValueCheck, ValueRefusal, WATCH_INTERVAL,
};
pub use shown::{
    SHOWN_TEXT, SHOWN_TITLE, cut, is_named, is_shown_text, shown_line, shown_text_problem,
};
pub use status_items::{ShownStatusItem, StatusItems};
pub use storage::{
    DataStores, KEY_LIMIT as STORAGE_KEY_LIMIT, PluginStorage, STORE_LIMIT, StorageService,
    VALUE_LIMIT as STORAGE_VALUE_LIMIT, WRITE_DELAY,
};
pub use syntax::SyntaxError;
pub use system::SystemService;
pub use system_programs::{
    find_system_program, open_url_with_the_system, open_with_the_system, reveal_with_the_system,
};
pub use terminals::{Known as KnownProgram, TerminalService};
pub use trust::{ProjectTrust, TrustChange, Trusted, TrustedProjects};
pub use turns::{ProjectTurns, TURN_LIMIT, Turn, Turns};
pub use updates::Updates;
pub use user_path::{FoundPath, READ_LIMIT as USER_PATH_READ_LIMIT, UserPath, user_shell};
pub use vcs_watcher::{VcsWatcher, WatchingVcs};
pub use version_control::{Statuses, VcsStore, VcsUpdate};
pub use watcher::{ChangedFile, ProjectChanges, ProjectWatcher, WatchedChanges};

/// Identifier of the application in the operating system.
pub const APP_ID: &str = "dev.webcyclone.app";

// REL-1: a panic of a handler is caught, which needs unwinding.
#[cfg(not(panic = "unwind"))]
compile_error!("webcyclone-core must be built with panic = \"unwind\"");

/// A lock that a panic of another thread does not make unusable. The critical sections of the core
/// do not call code of plugins and do not leave a value half-changed. Some of them wake or spawn tasks:
/// that is code of the [`Runtime`], which only puts them into a queue.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    #[test]
    fn rel1_a_panic_under_a_lock_does_not_make_it_unusable() {
        let value = Arc::new(Mutex::new(1));
        let poisoning = value.clone();
        let panicked = std::thread::spawn(move || {
            let _guard = super::lock(&poisoning);
            panic!("under the lock");
        });
        assert!(panicked.join().is_err());
        assert!(value.is_poisoned());
        assert_eq!(*super::lock(&value), 1);
    }
}
