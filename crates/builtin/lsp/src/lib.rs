//! Built-in plugin: the client of the TypeScript language server, `tsc --lsp` of TypeScript 7 (NAV-1,
//! NAV-2, REL-1), and of the language servers that plugins describe (PL-11).
//!
//! It sees nothing but the plugin API (AR-3): documents come as events, the server is a process of the
//! core, the package of the server a download of the core. Who does what and why:
//! `docs/decisions/0025-lsp-client.md`; the servers of plugins: `docs/decisions/0077-plugin-languages.md`.
//!
//! - [`conversation`]: the server is found, started, talked to, started again when it fails;
//! - [`sync`]: what the server knows about the documents;
//! - [`tsserver`]: TypeScript 5 and 6 of the project, whose protocol is another one (docs/decisions/0217);
//! - [`features`]: completion, hover and signatures;
//! - [`locate`]: TypeScript of the project or the downloaded one;
//! - [`described`]: a server that a contribution `language-server` describes, one client for each;
//! - [`package_servers`]: Biome and Oxlint, whose packages have a server, clients of the same kind.

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::AtomicU32},
    task::Waker,
};

use serde_json::Value;
use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    document_handler::DocumentHandler,
    documents::DocumentEvent,
    downloads::{Download, DownloadContent},
    errors::ApiError,
    languages::{Feature, LanguageProvider},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    pick_lists::PickList,
    processes::Process,
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchSource},
    settings::{Setting, SettingChoice},
    status_bar::{Side, StatusItem},
    values::{Value as SettingValue, ValueKind},
};

mod checkers;
mod conversation;
mod described;
mod diagnostics;
pub mod eslint;
mod features;
mod framing;
mod glob;
mod hierarchy;
mod imports;
mod insight;
pub mod live;
mod locate;
mod marks;
mod members;
mod navigation;
pub mod own_checks;
mod package_servers;
pub mod prettier;
pub mod project_errors;
mod promises;
mod service;
pub mod services;
mod snippet;
mod status;
pub mod style;
mod sync;
mod tsserver;
mod uri;
mod versions;

pub use described::{Asked, Described, Folder, Permit, described, plugin_id};
use glob::Glob;
pub use package_servers::{BIOME, OXLINT, biome, oxlint};
use versions::{Answering, Place};

const PROVIDER: &str = "lsp.typescript";
/// The formatting of Prettier of the project, asked before the server (ED-6).
const PRETTIER: &str = "lsp.prettier";
/// The same when a person asks for Prettier by its name (L8): it says why it does not format. It has no feature, so nobody
/// asks it who looks for one that formats.
pub const PRETTIER_ASKED: &str = "lsp.prettier-asked";
/// The symbols of the project for Search Everywhere (NAV-6).
const SYMBOLS: &str = "lsp.symbols";
const STATUS: &str = "lsp.status";
const CONVERSATION: &str = "lsp.conversation";
/// The setting that turns the language server of TypeScript off: the server reads the whole project when it
/// starts, and a person may need to keep that from happening (docs/decisions/0120).
pub const SWITCH: &str = "lsp.typescript-server";
/// The setting that names a python the language server of TypeScript is started under, as its child: on a
/// machine where the server that is started directly cannot be used (docs/decisions/0122).
pub const PYTHON: &str = "lsp.typescript-server-python";
/// Which TypeScript answers (L2, docs/decisions/0210): the one of the project, or the one that WebCyclone downloads.
pub const WHICH: &str = "lsp.typescript-version";
pub const OF_THE_PROJECT: &str = "project";
pub const BUNDLED: &str = "bundled";
/// The folder of a package `typescript` that answers instead of both.
pub const PACKAGE_FOLDER: &str = "lsp.typescript-package";
/// Whether what the server suggests, and does not call wrong, is marked (L18, LG-010).
pub const SUGGESTIONS: &str = "lsp.typescript-suggestions";
/// How much memory the server tries to stay in, in megabytes; 0: as much as it takes (L18, LG-011).
pub const MEMORY: &str = "lsp.typescript-memory";
/// What that python runs: it starts the program its arguments name, with the pipes it got itself, waits for it and
/// ends with its code. It stays the parent of the server while the server runs.
pub const UNDER_PYTHON: &str = "import subprocess, sys; sys.exit(subprocess.call(sys.argv[1:]))";
/// After how many seconds without a question TypeScript 5 or 6 ends and gives its memory back; the next question starts it. A
/// test makes it shorter.
pub static RESTS_AFTER: AtomicU32 = AtomicU32::new(20 * 60);
/// The same once no document of it is open.
pub static RESTS_ALONE_AFTER: AtomicU32 = AtomicU32::new(5 * 60);
const INSTALLATION: &str = "lsp.installation";
const SERVER: &str = "lsp.server";
const PACKAGE: &str = "lsp.package";
/// Starts the server again, also after it was stopped for good.
pub const RESTART: &str = "lsp.restart";
/// The application says who answers about TypeScript and JavaScript, as the person chose: `instead`, the name of the language server
/// of a plugin, empty when it is ours, and `beside`, whether the project has such a server at all (docs/decisions/0217).
pub const ANSWERING: &str = "lsp.answering";
pub const INSTEAD: &str = "instead";
pub const BESIDE: &str = "beside";
/// Downloads the pinned version of the server.
pub const DOWNLOAD: &str = "lsp.download";
const MISSING: &str = "lsp.missing";
const UNTRUSTED: &str = "lsp.untrusted";
/// The folder that the person named has no TypeScript 7 for this computer.
const NO_PACKAGE: &str = "lsp.no-typescript-package";
/// TypeScript 5 or 6 of the project needs Node.js, and there is none.
const NO_NODE: &str = "lsp.no-node";
/// The list of the versions of Node.js, of the core.
const CHOOSE_NODE: &str = "runs.choose-runtime";
const CRASHED: &str = "lsp.crashed";
const DOWNLOAD_FAILED: &str = "lsp.download-failed";
const MESSAGE_ERROR: &str = "lsp.message-error";
const MESSAGE_WARNING: &str = "lsp.message-warning";
const MESSAGE_INFO: &str = "lsp.message-info";

/// The languages of the server: the `languageId` of the protocol is the same name.
pub const LANGUAGES: [&str; 4] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
];

/// The version that is downloaded when the project has none (docs/decisions/0025: why this one).
pub const PINNED: &str = "7.0.2";

/// The name of the platform in the names of the packages of TypeScript (`process.platform` and
/// `process.arch` of Node) and the `dist.integrity` of the package of [`PINNED`] for it, as
/// registry.npmjs.org gave them on 2026-11-26.
const NATIVE: Option<(&str, &str)> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some((
        "darwin-arm64",
        "gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA==",
    ))
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some((
        "darwin-x64",
        "SZ9xZInqApNlNGc9s0W1VSsktYSOe9cFqNOIqmN1Gs8SmkjKZYFt017G4VwPxASInODuAdbTW7sXiFUf893RgA==",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some((
        "linux-x64",
        "EYdf2cNg7rgCWJnxCdJ+F3V39O8ihb37eHAu1LK8oAFizgTQbPOK7zHHXbPt8rX24COqODXeI3sIf0fCXG7H/A==",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some((
        "linux-arm64",
        "Qh4eU4/y3yDjnfjjyPYihMj5/ODIlmt+Bzu17OI+fiSRDW57QmU5SiN63exPRNJPKUzcc1INa1NXdrJ+MqHjUQ==",
    ))
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some((
        "win32-x64",
        "0BQ3HkAHHlKLSp1qRvf3SUhGpGsDuhB/jgFw75guyqbxJqEaS0Cw/VFO8i2nHglJUzQCRtMMR/IBAKE3ETMC4g==",
    ))
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some((
        "win32-arm64",
        "Gyl1Vy6OsWesLzmq+EP0Fb7b4Nid5232AvcA2SFcdYreldpNtYFFofPjnt62y9hQy7VTaZp65ICJjuAQRaVcIQ==",
    ))
} else {
    None
};

/// The name of the platform in the names of the packages of TypeScript, `darwin-arm64`; `None` where there
/// is no package.
pub fn platform() -> Option<&'static str> {
    NATIVE.map(|(platform, _)| platform)
}

/// The program of the server in its package.
pub const EXECUTABLE: &str = if cfg!(windows) { "tsc.exe" } else { "tsc" };

/// The address of the package of the pinned version for this platform.
pub fn package_url() -> Option<String> {
    NATIVE.map(|(platform, _)| {
        format!(
            "https://registry.npmjs.org/@typescript/typescript-{platform}/-/typescript-{platform}-{PINNED}.tgz"
        )
    })
}

/// Its `dist.integrity` without `sha512-`.
pub fn package_sha512() -> Option<&'static str> {
    NATIVE.map(|(_, sha512)| sha512)
}

pub fn plugin(host: Host) -> Plugin {
    let versions = Arc::<Mutex<versions::Versions>>::default();
    let second = Lsp {
        place: Place::Second,
        versions: versions.clone(),
        ..Lsp::new(host.clone(), Ids::of_the_second(), Kind::TypeScript)
    };
    let lsp = Arc::new(Lsp {
        versions,
        second: Some(Arc::new(second)),
        ..Lsp::new(host, Ids::of("lsp", PROVIDER), Kind::TypeScript)
    });
    Plugin {
        manifest: Manifest {
            id: "lsp".into(),
            name_key: "plugin.name".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../locales/en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(lsp.clone()),
            document_handler: Some(lsp.clone()),
            project_handler: Some(lsp.clone()),
            language_handler: Some(lsp.clone()),
            code_insight_handler: Some(lsp.clone()),
            search_handler: Some(lsp.clone()),
            pick_list_handler: Some(lsp.clone()),
            settings_handler: Some(lsp.clone()),
            background_handler: Some(lsp),
            ..Handlers::default()
        },
    }
}

/// The setting of a check of the plugin.
fn own_check(key: &str, description_key: &str) -> Contribution {
    Setting {
        key: key.into(),
        kind: ValueKind::Boolean,
        default: SettingValue::Boolean(true),
        description_key: description_key.into(),
        choices: Vec::new(),
        program: false,
    }
    .into()
}

fn choice((value, title): (&str, &str)) -> SettingChoice {
    SettingChoice {
        value: SettingValue::Text(value.into()),
        title_key: title.into(),
    }
}

/// Whether a checker of the project runs.
fn on_or_off() -> Vec<SettingChoice> {
    let choices = [
        (live::AUTOMATIC, "choices.eslint.automatic"),
        (live::OFF, "choices.eslint.off"),
    ];
    choices.map(choice).into()
}

/// A setting that names a program, or a file with code: only a person says it (docs/decisions/0102).
fn own_program(key: &str, description_key: &str) -> Contribution {
    Setting {
        key: key.into(),
        kind: ValueKind::Text,
        default: SettingValue::Text(String::new()),
        description_key: description_key.into(),
        choices: Vec::new(),
        program: true,
    }
    .into()
}

fn contributions() -> Vec<Contribution> {
    let languages = || LANGUAGES.map(str::to_owned).to_vec();
    // The ones of TypeScript and the style sheets, which have a checker too (L46).
    let checked = || -> Vec<String> {
        let all = LANGUAGES.iter().chain(&checkers::STYLES);
        all.map(|language| (*language).to_owned()).collect()
    };
    let mut contributions: Vec<Contribution> = vec![
        DocumentListener {
            languages: checked(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        // Asked first: Prettier of a trusted project formats, otherwise the server (docs/decisions/0033).
        LanguageProvider {
            id: PRETTIER.into(),
            // Of every language: which ones it knows Prettier says itself.
            languages: Vec::new(),
            features: vec![Feature::Formatting],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        LanguageProvider {
            id: PRETTIER_ASKED.into(),
            languages: Vec::new(),
            features: Vec::new(),
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        // The problems of an inspection and their fixes.
        LanguageProvider {
            id: eslint::PROVIDER.into(),
            languages: checked(),
            features: vec![Feature::CodeActions, Feature::CodeActionPreviews],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        BackgroundTask {
            id: eslint::TASK.into(),
            at_start: false,
        }
        .into(),
        // ESLint while a person types, and the process that it and Prettier run in.
        BackgroundTask {
            id: live::TASK.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: service::TASK.into(),
            at_start: false,
        }
        .into(),
        Process {
            id: service::PROCESS.into(),
        }
        .into(),
        Setting {
            key: live::ESLINT.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(live::AUTOMATIC.into()),
            description_key: "settings.eslint".into(),
            choices: on_or_off(),
            // Whether a program of the project runs: only a person says it (docs/decisions/0102, 0209).
            program: true,
        }
        .into(),
        own_program(live::PACKAGE, "settings.eslint-package"),
        own_program(live::CONFIG, "settings.eslint-config"),
        Setting {
            key: live::FILES.into(),
            kind: ValueKind::Texts,
            default: SettingValue::Texts(Vec::new()),
            description_key: "settings.eslint-files".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: live::SEVERITY.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(live::OF_THE_RULE.into()),
            description_key: "settings.eslint-severity".into(),
            choices: [
                (live::OF_THE_RULE, "choices.eslint.of-the-rule"),
                (live::ALWAYS_WARNING, "choices.eslint.warning"),
            ]
            .map(choice)
            .into(),
            program: false,
        }
        .into(),
        Setting {
            key: live::STYLELINT.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(live::AUTOMATIC.into()),
            description_key: "settings.stylelint".into(),
            choices: on_or_off(),
            program: true,
        }
        .into(),
        own_program(live::STYLELINT_PACKAGE, "settings.stylelint-package"),
        own_program(live::STYLELINT_CONFIG, "settings.stylelint-config"),
        Setting {
            key: live::STYLELINT_FILES.into(),
            kind: ValueKind::Texts,
            default: SettingValue::Texts(Vec::new()),
            description_key: "settings.stylelint-files".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: live::OLD_LINTERS.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(live::AUTOMATIC.into()),
            description_key: "settings.old-linters".into(),
            choices: on_or_off(),
            program: true,
        }
        .into(),
        Setting {
            key: prettier::WHEN.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(prettier::AUTOMATIC.into()),
            description_key: "settings.prettier".into(),
            choices: [
                (prettier::AUTOMATIC, "choices.prettier.automatic"),
                (prettier::ON_REQUEST, "choices.prettier.on-request"),
                (prettier::OFF, "choices.prettier.off"),
            ]
            .map(choice)
            .into(),
            // Whether a program of the project runs: only a person says it (docs/decisions/0102, 0209).
            program: true,
        }
        .into(),
        own_program(prettier::PACKAGE, "settings.prettier-package"),
        Setting {
            key: prettier::FILES.into(),
            kind: ValueKind::Texts,
            default: SettingValue::Texts(Vec::new()),
            description_key: "settings.prettier-files".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Process {
            id: eslint::PROCESS.into(),
        }
        .into(),
        Command {
            id: eslint::INSPECT.into(),
            title_key: "commands.inspect-code".into(),
            condition: None,
            parameters: vec![
                // Required, so Find Action has only Inspect Code… of the window, which shows what is found.
                Parameter {
                    name: eslint::PATHS.into(),
                    kind: ValueKind::Text,
                    required: true,
                },
                Parameter {
                    name: eslint::AGAIN.into(),
                    kind: ValueKind::Boolean,
                    required: false,
                },
            ],
        }
        .into(),
        SearchSource {
            id: SYMBOLS.into(),
            kind: SearchKind::Symbols,
        }
        .into(),
        BackgroundTask {
            id: "lsp.diagnostics".into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: project_errors::TASK.into(),
            at_start: false,
        }
        .into(),
        Process {
            id: project_errors::PROCESS.into(),
        }
        .into(),
        BackgroundTask {
            id: "lsp.own-checks".into(),
            at_start: false,
        }
        .into(),
        own_check(own_checks::UNUSED, "settings.unused-exports"),
        own_check(own_checks::PROMISES, "settings.forgotten-promises"),
        Command {
            id: project_errors::CHECK.into(),
            title_key: "commands.check-project".into(),
            condition: None,
            parameters: vec![Parameter {
                name: project_errors::ONLY_STALE.into(),
                kind: ValueKind::Boolean,
                required: false,
            }],
        }
        .into(),
        Setting {
            key: project_errors::SETTING.into(),
            kind: ValueKind::Boolean,
            default: SettingValue::Boolean(true),
            description_key: "settings.project-errors".into(),
            choices: Vec::new(),
            // Whether a program runs: only a person says it (docs/decisions/0102, 0120).
            program: true,
        }
        .into(),
        Setting {
            key: SWITCH.into(),
            kind: ValueKind::Boolean,
            default: SettingValue::Boolean(true),
            description_key: "settings.server".into(),
            choices: Vec::new(),
            // Whether a program runs: only a person says it (docs/decisions/0102, 0120).
            program: true,
        }
        .into(),
        Setting {
            key: WHICH.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(OF_THE_PROJECT.into()),
            description_key: "settings.which".into(),
            choices: [
                (OF_THE_PROJECT, "choices.which.project"),
                (BUNDLED, "choices.which.bundled"),
            ]
            .map(|(value, title)| SettingChoice {
                value: SettingValue::Text(value.into()),
                title_key: title.into(),
            })
            .into(),
            // Which program runs: only a person says it (docs/decisions/0102, 0210).
            program: true,
        }
        .into(),
        Setting {
            key: SUGGESTIONS.into(),
            kind: ValueKind::Boolean,
            default: SettingValue::Boolean(true),
            description_key: "settings.suggestions".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: MEMORY.into(),
            kind: ValueKind::Integer,
            default: SettingValue::Integer(0),
            description_key: "settings.memory".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: PACKAGE_FOLDER.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(String::new()),
            description_key: "settings.package-folder".into(),
            choices: Vec::new(),
            // The program that runs: only a person names it (docs/decisions/0102, 0210).
            program: true,
        }
        .into(),
        Setting {
            key: PYTHON.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(String::new()),
            description_key: "settings.python".into(),
            choices: Vec::new(),
            // The program that runs: only a person names it (docs/decisions/0102, 0122).
            program: true,
        }
        .into(),
        Setting {
            key: prettier::NODE.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(String::new()),
            description_key: "settings.node".into(),
            choices: Vec::new(),
            // The program that runs: only a person names it (docs/decisions/0102).
            program: true,
        }
        .into(),
        LanguageProvider {
            id: PROVIDER.into(),
            languages: languages(),
            features: vec![
                Feature::Completion,
                Feature::Hover,
                Feature::Signatures,
                Feature::Declaration,
                Feature::Implementation,
                Feature::TypeDefinition,
                Feature::Usages,
                Feature::Rename,
                Feature::CodeActions,
                Feature::Formatting,
                Feature::DocumentSymbols,
                Feature::LineMarks,
                Feature::DocumentHighlights,
                Feature::CompletionStops,
                Feature::InlayHints,
                Feature::CallHierarchy,
                Feature::TypeHierarchy,
                Feature::CodeActionPreviews,
                Feature::Members,
                Feature::SourceDefinitions,
            ],
            // The ones of the server without the space and `*`: those would ask after every space and in
            // every product (docs/decisions/0025).
            completion_triggers: [".", "\"", "'", "`", "/", "@", "<", "#"]
                .map(str::to_owned)
                .to_vec(),
            signature_triggers: ["(", ",", "<"].map(str::to_owned).to_vec(),
        }
        .into(),
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
            initial: None,
        }
        .into(),
        command(RESTART, "commands.restart"),
        command(services::SERVICES, "commands.services"),
        command(services::RESTART_CHECKS, "commands.restart-checks"),
        Command {
            id: ANSWERING.into(),
            title_key: "commands.answering".into(),
            condition: None,
            // Required, so only a program runs it.
            parameters: [(INSTEAD, ValueKind::Text), (BESIDE, ValueKind::Boolean)]
                .map(|(name, kind)| Parameter {
                    name: name.into(),
                    kind,
                    required: true,
                })
                .into(),
        }
        .into(),
        PickList {
            id: services::SERVICES.into(),
            title_key: "services.title".into(),
            placeholder_key: Some("services.placeholder".into()),
        }
        .into(),
        command(DOWNLOAD, "commands.download"),
        notification(
            MISSING,
            Severity::Warning,
            "notifications.missing",
            &[("actions.download", DOWNLOAD)],
        ),
        notification(
            UNTRUSTED,
            Severity::Warning,
            "notifications.untrusted",
            &[
                ("actions.trust", "app.trust-project"),
                ("actions.download", DOWNLOAD),
            ],
        ),
        notification(
            NO_PACKAGE,
            Severity::Warning,
            "notifications.no-typescript-package",
            &[],
        ),
        notification(
            NO_NODE,
            Severity::Warning,
            "notifications.no-node",
            &[("actions.choose-node", CHOOSE_NODE)],
        ),
        notification(
            CRASHED,
            Severity::Error,
            "notifications.crashed",
            &[("actions.start", RESTART)],
        ),
        notification(
            DOWNLOAD_FAILED,
            Severity::Error,
            "notifications.download-failed",
            &[("actions.retry", DOWNLOAD)],
        ),
        notification(MESSAGE_ERROR, Severity::Error, "notifications.message", &[]),
        notification(
            MESSAGE_WARNING,
            Severity::Warning,
            "notifications.message",
            &[],
        ),
        notification(
            MESSAGE_INFO,
            Severity::Information,
            "notifications.message",
            &[],
        ),
        command(style::TAKE, "commands.take-code-style"),
        notification(
            style::TAKEN,
            Severity::Information,
            "notifications.code-style-taken",
            &[],
        ),
        notification(
            style::NOTHING_SAID,
            Severity::Warning,
            "notifications.no-code-style",
            &[],
        ),
        notification(
            style::NO_ESLINT,
            Severity::Warning,
            "notifications.no-eslint",
            &[],
        ),
        BackgroundTask {
            id: CONVERSATION.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: INSTALLATION.into(),
            at_start: false,
        }
        .into(),
        Process { id: SERVER.into() }.into(),
    ];
    let second = Ids::of_the_second();
    let tasks = [second.conversation, second.diagnostics, second.own_checks];
    contributions.extend(tasks.map(|id| {
        BackgroundTask {
            id,
            at_start: false,
        }
        .into()
    }));
    contributions.push(Process { id: second.server }.into());
    contributions.push(
        StatusItem {
            id: second.status,
            side: Side::Right,
            order: 16,
            initial: None,
        }
        .into(),
    );
    if let (Some(url), Some(sha512)) = (package_url(), package_sha512()) {
        let download = Download {
            id: PACKAGE.into(),
            url,
            sha512: sha512.into(),
            content: DownloadContent::TarGz,
        };
        contributions.push(download.into());
    }
    contributions.extend(imports::contributions());
    contributions.extend(style::contributions());
    contributions
}

fn command(id: &str, title_key: &str) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

fn notification(
    id: &str,
    severity: Severity,
    text_key: &str,
    actions: &[(&str, &str)],
) -> Contribution {
    let actions = actions
        .iter()
        .map(|(title_key, command)| NotificationAction {
            title_key: (*title_key).into(),
            command: (*command).into(),
        });
    Notification {
        id: id.into(),
        severity,
        text_key: text_key.into(),
        actions: actions.collect(),
    }
    .into()
}

pub(crate) struct Lsp {
    host: Host,
    state: Mutex<State>,
    /// The ids of the contributions of this client.
    ids: Ids,
    kind: Kind,
    /// Whether this is the second TypeScript of the project ([`versions`]).
    place: Place,
    versions: Arc<Mutex<versions::Versions>>,
    /// Of the first TypeScript: the client of another version.
    second: Option<Arc<Lsp>>,
}

/// Which server the client talks to.
pub(crate) enum Kind {
    /// TypeScript 7 of the project or the pinned one, with Prettier and the marks of the lines.
    TypeScript,
    /// One that a plugin describes (PL-11).
    Described(Box<described::Server>),
}

/// The ids of the contributions of a client: `<plugin>.<what>`, the ones of TypeScript as they always were.
pub(crate) struct Ids {
    plugin: String,
    provider: String,
    status: String,
    conversation: String,
    installation: String,
    /// The process of the server.
    server: String,
    /// The download of the server.
    package: String,
    restart: String,
    download: String,
    missing: String,
    untrusted: String,
    crashed: String,
    download_failed: String,
    message_error: String,
    message_warning: String,
    message_info: String,
    /// The task that asks for the diagnostics.
    diagnostics: String,
    /// The task that looks for what the plugin itself finds.
    own_checks: String,
    /// Of a described server: its program cannot start, and the step of permissions refused it.
    cannot_start: String,
    refused: String,
}

impl Ids {
    fn of(plugin: &str, provider: &str) -> Self {
        let id = |what: &str| format!("{plugin}.{what}");
        Self {
            plugin: plugin.to_owned(),
            provider: provider.to_owned(),
            status: id("status"),
            conversation: id("conversation"),
            installation: id("installation"),
            server: id("server"),
            package: id("package"),
            restart: id("restart"),
            download: id("download"),
            missing: id("missing"),
            untrusted: id("untrusted"),
            crashed: id("crashed"),
            download_failed: id("download-failed"),
            message_error: id("message-error"),
            message_warning: id("message-warning"),
            message_info: id("message-info"),
            diagnostics: id("diagnostics"),
            own_checks: id("own-checks"),
            cannot_start: id("cannot-start"),
            refused: id("refused"),
        }
    }
}

/// What the server says of a work it does (`$/progress`, `WorkDoneProgress` of the protocol): the indicator of
/// operations shows it (UI-10).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ServerWork {
    pub(crate) title: String,
    pub(crate) message: Option<String>,
    /// From 0 to 100, as the server says.
    pub(crate) percentage: Option<f64>,
}

/// Everything that the handlers share. The lock is never held across an `await`.
#[derive(Default)]
pub(crate) struct State {
    /// The task of the conversation runs.
    is_talking: bool,
    /// The conversation holds the turn of the starts of the process: its server is starting (docs/decisions/0119).
    holds_turn: bool,
    /// How long the steps of the last start of the server took: the tooltip of the item says them.
    timing: Timing,
    /// The process of the server once it is started.
    process: Option<u32>,
    /// The real root of the project and its URI, from the start of the conversation.
    root: Option<Root>,
    /// The server answered `initialize`: documents and requests go to it.
    ready: Option<Ready>,
    /// The id of `initialize`.
    hello: Option<i64>,
    /// Which TypeScript the settings asked for when the program was looked for: another choice starts another one.
    wanted: locate::Wanted,
    /// How much memory the server was started with.
    memory: Option<u32>,
    /// Whether the project was trusted when the program was looked for.
    was_trusted: Option<bool>,
    /// The suggestions are left out of what the editors hear.
    without_suggestions: bool,
    /// The program that was started, until it answers `initialize`.
    pending: Option<locate::Program>,
    /// The Node.js that TypeScript 5 or 6 of the project was started with, and whether there was none of that name.
    node: Option<(String, bool)>,
    /// What waits to be written to the server, in order.
    outgoing: VecDeque<Outgoing>,
    /// The conversation, when it waits for something to write.
    writer: Option<Waker>,
    /// The version of each document that the server has.
    sent: BTreeMap<String, u32>,
    /// How the server was told that files are indented and imports are written, and where it looks for symbols.
    told: Option<conversation::Told>,
    last_id: i64,
    waiting: HashMap<i64, Waiting>,
    /// The file watchers of the server, by the id of the registration.
    watchers: Vec<(String, Vec<Watcher>)>,
    /// The work the server says it does, by its token.
    progress: BTreeMap<String, ServerWork>,
    /// The last lines of the error output and of the log of the server.
    log: VecDeque<String>,
    /// The last completion list: whether the next request goes on with it.
    completion: Option<LastCompletion>,
    /// The signature help that is shown, by the path of its document.
    signature: Option<(String, Value)>,
    /// The process is stopped on purpose: its end is not a failure.
    restart: bool,
    /// It ended because nobody asked anything for a while.
    is_asleep: bool,
    /// Somebody asked meanwhile: it starts again.
    is_woken: bool,
    /// The failures one after another.
    failures: u32,
    /// What the user is told about the server.
    shown: status::Shown,
    /// Who waits for the server to answer `initialize`.
    ready_wakers: Vec<Waker>,
    /// The configurations of the project and a source file of each, once looked for (step 7).
    projects: Option<navigation::Projects>,
    /// The files the plugin gave the server for a question, until it is answered.
    held: std::collections::BTreeSet<String>,
    /// What the server said is wrong with each open document, as it said it, with the version.
    diagnostics: BTreeMap<String, (u32, Vec<Value>)>,
    /// A search for the symbols of the project has its turn, and who waits for theirs (N34).
    looks_for_symbols: bool,
    symbol_wakers: Vec<Waker>,
    /// The code actions of the last answers, with the versions the server had then.
    actions: navigation::Actions,
    /// The errors of the whole project (N12).
    errors: project_errors::Known,
    /// The pull of the diagnostics (NAV-5).
    pull: diagnostics::Pull,
    /// What was asked for the marks of the lines (NAV-8).
    marks: marks::Memory,
    /// What the plugin itself finds in the document on the screen (N42, N43).
    own_checks: own_checks::OwnChecks,
    /// What ESLint said of the files a person inspected (N44).
    inspection: eslint::Inspection,
    /// The open files that ESLint looks at while a person types (L6).
    live: live::Live,
    /// The process with ESLint and Prettier (L6, L8).
    service: service::Service,
    /// What the two said last, for the status bar and the list of the services (L17).
    tools: services::Tools,
    /// Of a server that comes with a package of the project (L46).
    package: package_servers::Kept,
}

#[derive(Clone)]
pub(crate) struct Root {
    path: String,
    uri: String,
    name: String,
}

/// The start of a server, counted from the moment its process was asked for (NAV-1): a person who waits for the
/// server sees which step took the time.
#[derive(Clone, Copy, Default)]
pub(crate) struct Timing {
    began: Option<std::time::Instant>,
    /// The process runs.
    process: Option<std::time::Duration>,
    /// The server answered `initialize`.
    answer: Option<std::time::Duration>,
    /// The server said its first diagnostics: it has loaded its project.
    diagnostics: Option<std::time::Duration>,
}

#[derive(Clone)]
pub(crate) struct Ready {
    version: String,
    /// The version of the project, when this one answers in its place.
    instead_of: Option<String>,
    origin: locate::Origin,
    /// The server wants `didSave`.
    save: bool,
    /// The server answers `textDocument/diagnostic`; otherwise it says them when it wants
    /// (`textDocument/publishDiagnostics`). TypeScript 7 is always asked.
    pull: bool,
    /// What the server said it can, from `initialize`: a described server is asked only that (PL-11).
    capabilities: Value,
    since: std::time::Instant,
}

/// A message for the server; a big one is put together by the conversation, not by the handler that has
/// 50 ms (AR-4).
pub(crate) enum Outgoing {
    Body(Vec<u8>),
    Later(Box<dyn FnOnce() -> Vec<u8> + Send>),
}

#[derive(Default)]
pub(crate) struct Waiting {
    answer: Option<Result<Value, ApiError>>,
    waker: Option<Waker>,
}

#[derive(Clone, Debug)]
pub(crate) struct Watcher {
    glob: Glob,
    /// 1 created, 2 changed, 4 deleted.
    kinds: u8,
}

pub(crate) struct LastCompletion {
    path: String,
    line: u32,
    start: u32,
    incomplete: bool,
}

impl Lsp {
    pub(crate) fn new(host: Host, ids: Ids, kind: Kind) -> Self {
        Self {
            host,
            state: Mutex::default(),
            ids,
            kind,
            place: Place::First,
            versions: Arc::default(),
            second: None,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn versions(&self) -> MutexGuard<'_, versions::Versions> {
        self.versions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The person turned the language server of TypeScript off (docs/decisions/0120): nothing starts it.
    pub(crate) fn is_off(&self) -> bool {
        if let Some(own) = self.own() {
            return self.text_setting(own.setting()).as_deref() == Some(live::OFF);
        }
        // Only the server of TypeScript has the setting: a described server is turned off with its plugin.
        if !matches!(self.kind, Kind::TypeScript) {
            return false;
        }
        let switch = self.host.settings.get(SWITCH.into());
        matches!(switch, Ok(SettingValue::Boolean(false)))
    }

    /// The python the person named for the language server of TypeScript to be started under (docs/decisions/0122).
    pub(crate) fn python(&self) -> Option<String> {
        // Only the server of TypeScript has the setting: a described server says its own program.
        if !matches!(self.kind, Kind::TypeScript) {
            return None;
        }
        match self.host.settings.get(PYTHON.into()) {
            Ok(SettingValue::Text(python)) if !python.trim().is_empty() => {
                Some(python.trim().to_owned())
            }
            _ => None,
        }
    }

    /// Starts the conversation unless there is one: a task that is started while it runs runs once more.
    fn talk(&self) -> Result<(), ApiError> {
        let was_talking = {
            let mut state = self.state();
            state.is_woken = state.is_asleep;
            std::mem::replace(&mut state.is_talking, true)
        };
        match was_talking {
            true => Ok(()),
            false => self.host.background.start(self.ids.conversation.clone()),
        }
    }

    /// Whether documents of the language go to the server.
    pub(crate) fn serves(&self, language: &str) -> bool {
        match &self.kind {
            Kind::TypeScript => LANGUAGES.contains(&language),
            Kind::Described(server) => server.serves(language),
        }
    }

    /// The server a plugin describes; `None` for TypeScript.
    pub(crate) fn described(&self) -> Option<&described::Server> {
        match &self.kind {
            Kind::TypeScript => None,
            Kind::Described(server) => Some(server),
        }
    }

    /// What the errors call the server.
    fn server_name(&self) -> &str {
        match &self.kind {
            Kind::TypeScript => "the TypeScript language server",
            Kind::Described(server) => &server.description,
        }
    }

    /// The positions belong to a text that is gone.
    fn stale(&self, path: &str) -> ApiError {
        ApiError {
            code: "documents.stale".into(),
            place: format!("plugin {}, document {path}", self.ids.plugin),
            message: "the server has another version of the text".into(),
            expected: "the version the question is about".into(),
            fix: "ask again".into(),
            source: None,
        }
    }

    fn not_running(&self) -> ApiError {
        let fix = match &self.kind {
            Kind::TypeScript => {
                "open a TypeScript or JavaScript file; if the server is stopped, run `lsp.restart`"
                    .to_owned()
            }
            Kind::Described(_) => format!(
                "open a file of its languages; if the server is stopped, run `{}`",
                self.ids.restart
            ),
        };
        ApiError {
            code: "lsp.not-running".into(),
            place: format!("plugin {}", self.ids.plugin),
            message: format!("{} is not running", self.server_name()),
            expected: "a server that runs".into(),
            fix,
            source: None,
        }
    }

    /// The core calls only what the manifest contributes, so this is a defect of the plugin.
    fn unexpected(&self, id: &str) -> ApiError {
        ApiError {
            code: "lsp.unexpected-call".into(),
            place: format!("plugin {}, {id}", self.ids.plugin),
            message: "the plugin has nothing for this call".into(),
            expected: "a call for a contribution of the manifest".into(),
            fix: "make the manifest and the handlers agree".into(),
            source: None,
        }
    }
}

impl State {
    /// Puts a message into the queue of the server, if there is a process.
    fn push(&mut self, message: Outgoing) {
        if self.process.is_none() {
            return;
        }
        self.outgoing.push_back(message);
        if let Some(writer) = self.writer.take() {
            writer.wake();
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let body = serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.push(Outgoing::Body(body.to_string().into_bytes()));
    }

    /// The URI of a path of the API: relative to the real root, or absolute.
    fn uri(&self, path: &str) -> Option<String> {
        let root = self.root.as_ref()?;
        let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
        Some(match is_absolute {
            true => uri::from_path(path),
            false => uri::from_path(&format!("{}/{path}", root.path)),
        })
    }
}

// The handlers: thin, the work is in the modules.

impl DocumentHandler for Lsp {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if self.takes(&event) || self.is_idle(&event) || self.leaves_out(&event)? {
                return Ok(());
            }
            // The types below and above may be other ones now (NAV-8).
            let changed = match &event {
                DocumentEvent::Opened(document) => Some(document.path.clone()),
                DocumentEvent::Changed(change) => Some(change.path.clone()),
                DocumentEvent::Closed(path) => Some(path.clone()),
                DocumentEvent::IndentationChanged(_)
                | DocumentEvent::Saved(_)
                | DocumentEvent::SelectionChanged(_) => None,
                DocumentEvent::Lost => None,
            };
            for server in self.servers() {
                match (&event, &changed) {
                    (_, Some(path)) => {
                        let path = std::slice::from_ref(path);
                        server.state().marks.forget(Some(path));
                    }
                    (DocumentEvent::Lost, None) => server.state().marks.forget(None),
                    _ => {}
                }
            }
            match event {
                DocumentEvent::Opened(document) => {
                    self.place_document(&document.path).await?;
                    let server = self.server_with(&document.path);
                    server.opened(&document);
                    server.pull_diagnostics();
                    server.look_at(&document.path);
                    self.check_soon([document.path.clone()]);
                    // The first document starts the server.
                    server.talk()
                }
                DocumentEvent::Changed(change) => {
                    let server = self.server_with(&change.path);
                    self.text_changed(&change.path);
                    self.lose_problems(&change.path);
                    server.look_at(&change.path);
                    if !self.saves_power() {
                        self.check_soon([change.path.clone()]);
                    }
                    server.changed(change);
                    server.pull_diagnostics();
                    Ok(())
                }
                // The listener does not ask for the selection.
                DocumentEvent::IndentationChanged(_) | DocumentEvent::SelectionChanged(_) => Ok(()),
                DocumentEvent::Saved(document) => {
                    self.text_saved(&document.path);
                    self.server_with(&document.path).saved(&document.path);
                    if self.saves_power() {
                        self.check_soon([document.path.clone()]);
                    }
                    Ok(())
                }
                DocumentEvent::Closed(path) => {
                    let server = self.server_with(&path);
                    server.closed(&path);
                    self.forget_the_check(&path);
                    server.forget_diagnostics(&path, self);
                    self.forget_the_place(&path);
                    Ok(())
                }
                DocumentEvent::Lost => {
                    for server in self.servers() {
                        server.send_everything(&mut server.state());
                    }
                    self.check_everything();
                    Ok(())
                }
            }
        })
    }
}

impl ProjectHandler for Lsp {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                // Of the programs of third-party plugins, which hear it themselves.
                ProjectEvent::ProgramEnded(_) => Ok(()),
                ProjectEvent::TrustChanged(is_trusted) => {
                    self.count_a_change();
                    self.check_everything();
                    self.place_everything().await?;
                    self.trust_changed(is_trusted)
                }
                ProjectEvent::FilesChanged(changes) => {
                    let paths: Vec<String> =
                        changes.iter().map(|change| change.path.clone()).collect();
                    for server in self.servers() {
                        server.state().marks.forget(Some(&paths));
                        server.forget_projects(&changes);
                    }
                    self.errors_are_old(&changes);
                    self.inspect_changed(&changes);
                    self.checks_changed(&changes);
                    let of_the_package = self.package_changed(&changes);
                    if let Some(second) = &self.second {
                        second.files_changed(changes.clone());
                    }
                    self.files_changed(changes);
                    of_the_package
                }
                // The protocol has no «look again»: a new server does.
                ProjectEvent::Rescan(_) => {
                    self.count_a_change();
                    self.restart_the_service();
                    self.check_everything();
                    for server in self.servers() {
                        server.state().marks.forget(None);
                        server.restart()?;
                    }
                    Ok(())
                }
            }
        })
    }
}

impl BackgroundHandler for Lsp {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let ids = &self.ids;
            for server in self.servers() {
                let ids = &server.ids;
                match task.as_str() {
                    task if task == ids.conversation => return server.conversation().await,
                    task if task == ids.diagnostics => return server.pull().await,
                    task if task == ids.own_checks => return server.run_own_checks().await,
                    _ => {}
                }
            }
            match task.as_str() {
                task if task == ids.installation => self.install().await,
                project_errors::TASK => self.check_until_fresh().await,
                eslint::TASK => self.run_inspections().await,
                live::TASK => self.check_while_typing().await,
                service::TASK => self.run_the_service().await,
                task if task == described::look_id(&ids.plugin) => self.look(),
                _ => Err(self.unexpected(&task)),
            }
        })
    }
}

impl CommandHandler for Lsp {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let ids = &self.ids;
            match command.as_str() {
                // The user asks: it starts also when no document needs it.
                // A person or an agent waits for it: it starts also off the screen (docs/decisions/0119).
                command if command == ids.restart => {
                    if self.ask_the_person()? {
                        return Ok(());
                    }
                    for server in self.servers() {
                        let is_running = {
                            let mut state = server.state();
                            state.failures = 0;
                            // It may have come meanwhile.
                            state.node = None;
                            state.process.is_some()
                        };
                        match is_running {
                            true => server.restart()?,
                            // The second one is there only for documents of its own.
                            false if server.is_second() && !server.wants_server() => continue,
                            false => server.talk()?,
                        }
                        server.wanted();
                    }
                    Ok(())
                }
                // A download takes longer than a command may.
                command if command == ids.download => {
                    self.host.background.start(ids.installation.clone())
                }
                ANSWERING => {
                    let value = |name: &str| {
                        let arg = args.iter().find(|arg| arg.name == name);
                        arg.map(|arg| arg.value.clone())
                    };
                    let instead = match value(INSTEAD) {
                        Some(SettingValue::Text(name)) if !name.trim().is_empty() => Some(name),
                        _ => None,
                    };
                    self.hear_who_answers(Answering {
                        instead,
                        beside: value(BESIDE) == Some(SettingValue::Boolean(true)),
                    })
                }
                services::SERVICES => self.show_the_services(),
                services::RESTART_CHECKS => self.restart_the_checks(),
                style::TAKE => self.take_the_style().await,
                project_errors::CHECK => {
                    let only_stale = args.iter().any(|arg| {
                        arg.name == project_errors::ONLY_STALE
                            && arg.value == SettingValue::Boolean(true)
                    });
                    self.check_project(only_stale).await
                }
                eslint::INSPECT => {
                    let value = |name: &str| {
                        let arg = args.iter().find(|arg| arg.name == name);
                        arg.map(|arg| arg.value.clone())
                    };
                    let paths = match value(eslint::PATHS) {
                        Some(SettingValue::Text(paths)) => paths,
                        _ => String::new(),
                    };
                    let again = value(eslint::AGAIN) == Some(SettingValue::Boolean(true));
                    self.inspect(&paths, again)
                }
                _ => Err(self.unexpected(&command)),
            }
        })
    }
}
