//! What the host has to agree with: the core, the SDK, the sources of the engine module.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use webcyclone_core::{ExtensionPoint, TrustLevel};
use webcyclone_plugin_host::ENGINE_MODULE;

use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The interfaces of the handlers and the extension points that call them.
const HANDLERS: [(&str, ExtensionPoint); 11] = [
    ("CommandHandler", ExtensionPoint::Commands),
    ("SettingsHandler", ExtensionPoint::Settings),
    ("ToolWindowHandler", ExtensionPoint::ToolWindows),
    ("DocumentHandler", ExtensionPoint::DocumentListeners),
    ("ProjectHandler", ExtensionPoint::ProjectListeners),
    ("LanguageHandler", ExtensionPoint::LanguageProviders),
    ("SearchHandler", ExtensionPoint::SearchSources),
    ("BackgroundHandler", ExtensionPoint::BackgroundTasks),
    ("VcsHandler", ExtensionPoint::VcsProviders),
    ("PickListHandler", ExtensionPoint::PickLists),
    ("TerminalHandler", ExtensionPoint::TerminalProviders),
];

/// The services and the point they serve; `None`: a service of no point, which every plugin may call.
const SERVICES: [(&str, Option<ExtensionPoint>); 26] = [
    ("commands", Some(ExtensionPoint::Commands)),
    ("settings", Some(ExtensionPoint::Settings)),
    ("toolWindows", Some(ExtensionPoint::ToolWindows)),
    ("search", Some(ExtensionPoint::SearchSources)),
    ("statusBar", Some(ExtensionPoint::StatusItems)),
    ("notifications", Some(ExtensionPoint::Notifications)),
    ("diagnostics", Some(ExtensionPoint::LanguageProviders)),
    ("background", Some(ExtensionPoint::BackgroundTasks)),
    ("processes", Some(ExtensionPoint::Processes)),
    ("downloads", Some(ExtensionPoint::Downloads)),
    ("nativeViews", Some(ExtensionPoint::EditorViews)),
    ("vcs", Some(ExtensionPoint::VcsProviders)),
    ("pickLists", Some(ExtensionPoint::PickLists)),
    ("dialogs", Some(ExtensionPoint::TextPrompts)),
    ("decorations", Some(ExtensionPoint::DecorationSources)),
    // The provider is built-in; `run`, `wait` and `stop` are open (`terminals.wit`).
    ("terminals", None),
    ("documents", None),
    ("project", None),
    ("system", None),
    ("storage", None),
    ("clipboard", None),
    ("secrets", None),
    ("leaving", None),
    // Types only: no namespace whatever the trust.
    ("languages", Some(ExtensionPoint::LanguageProviders)),
    ("errors", None),
    ("values", None),
];

/// PL-1, SEC-1: the SDK declares the handlers of exactly the points `ExtensionPoint::required_trust` opens to a
/// third-party plugin, and the services of those points and of no point (the list of the generator, `THIRD_PARTY`
/// in `crates/plugin_api/bindgen/tests/bindings/typescript.rs`).
#[test]
fn pl1_sec1_the_sdk_declares_what_the_core_opens_to_third_party_plugins() {
    let path = root().join("plugin-sdk/webcyclone.d.ts");
    let declarations = std::fs::read_to_string(&path).expect("the declarations of the SDK");
    let declared = |prefix: &str, name: &str| {
        declarations
            .lines()
            .any(|line| line.trim_start().starts_with(&format!("{prefix} {name} ")))
    };
    let mut wrong = Vec::new();
    for (handler, point) in HANDLERS {
        let open = point.required_trust() == TrustLevel::ThirdParty;
        if declared("export interface", handler) != open {
            wrong.push(format!(
                "{handler}: the point {point} is open to third-party plugins: {open}"
            ));
        }
    }
    let types_only = ["languages", "errors", "values"];
    for (service, point) in SERVICES {
        let open = !types_only.contains(&service)
            && point.is_none_or(|point| point.required_trust() == TrustLevel::ThirdParty);
        if declared("export const", &format!("{service}:")) != open {
            wrong.push(format!("namespace {service}: expected declared = {open}"));
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", path.display());
    let points: BTreeSet<_> = HANDLERS.iter().map(|(_, point)| *point).collect();
    assert_eq!(points.len(), HANDLERS.len(), "a handler per point");
}

/// PL-16: the limits of the handlers of the host are the ones of the core, which ends a call at its limit.
#[test]
fn pl16_the_limits_of_the_host_are_the_ones_of_the_core() {
    let host = Limits::default();
    let core = webcyclone_core::Limits::default();
    assert_eq!(
        (
            host.event,
            host.command,
            host.suggestion,
            host.answer,
            host.search
        ),
        (
            core.event,
            core.command,
            core.suggestion,
            core.answer,
            core.search
        )
    );
    assert_eq!(
        (Duration::from_secs(5), Duration::from_secs(30)),
        (
            webcyclone_core::BASE_LIMIT,
            webcyclone_core::ANNOTATIONS_LIMIT
        ),
        "the limits of `vcs-handler.base` and `annotations` in crates/plugin_host/src/limits.rs"
    );
}

use std::time::Duration;

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The inputs of the engine module in the order of `scripts/build-plugin-engine.sh`.
fn inputs() -> Vec<String> {
    fn walk(root: &Path, directory: &str, files: &mut Vec<String>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(root.join(directory))
            .unwrap_or_else(|error| panic!("{directory}: {error}"))
            .map(|entry| entry.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("a name")
                .to_owned();
            let relative = format!("{directory}/{name}");
            if path.is_dir() {
                walk(root, &relative, files);
            } else if name.ends_with(".rs") || name.ends_with(".wit") {
                files.push(relative);
            }
        }
    }
    let root = root();
    let mut files = Vec::new();
    for directory in [
        "crates/plugin_engine/src",
        "crates/plugin_engine/wit",
        "crates/plugin_api/wit",
    ] {
        walk(&root, directory, &mut files);
    }
    files.sort();
    files.extend(
        [
            "crates/plugin_engine/Cargo.toml",
            "crates/plugin_engine/Cargo.lock",
            "rust-toolchain.toml",
            "scripts/build-plugin-engine.sh",
        ]
        .map(str::to_owned),
    );
    files
}

/// PL-17, QA-3: the engine module in the repository is the one its sources build: the fingerprints of the inputs
/// written next to it by `scripts/build-plugin-engine.sh` are the ones of the files now, and the last one is of the
/// module the host has. Rebuilding and comparing the bytes needs wasi-sdk: `sh scripts/build-plugin-engine.sh
/// --check`.
#[test]
fn pl17_qa3_the_engine_module_is_built_from_the_current_sources() {
    let root = root();
    let recorded =
        std::fs::read_to_string(root.join("crates/plugin_host/engine/plugin-engine.inputs"))
            .expect("the fingerprints of the inputs");
    let mut expected = String::new();
    for path in inputs() {
        let bytes =
            std::fs::read(root.join(&path)).unwrap_or_else(|error| panic!("{path}: {error}"));
        expected.push_str(&format!("{}  {path}\n", sha256(&bytes)));
    }
    expected.push_str(&format!(
        "{}  crates/plugin_host/engine/plugin-engine.wasm\n",
        sha256(ENGINE_MODULE)
    ));
    let differences: Vec<_> = expected
        .lines()
        .zip(recorded.lines().chain(std::iter::repeat("")))
        .filter(|(expected, recorded)| expected != recorded)
        .map(|(expected, recorded)| format!("now:      {expected}\nrecorded: {recorded}"))
        .collect();
    assert!(
        differences.is_empty() && expected.lines().count() == recorded.lines().count(),
        "the engine module is not built from the current sources: run sh scripts/build-plugin-engine.sh\n{}",
        differences.join("\n")
    );
}
