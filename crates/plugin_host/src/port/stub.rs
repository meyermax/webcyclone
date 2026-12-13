//! The start of a port: `rust/src/lib.rs` with a function for each handler the contributions of the snapshot reach
//! (AG-12, docs/decisions/0130).
//!
//! The handlers are the ones of the SDK, from the table its generator writes ([`super::handlers`]): the name of the
//! builder, the parameters and the answer of each come from the same WIT as the SDK, so a start never names a method
//! the SDK does not have. Which handlers a contribution reaches is said here, per kind, with no other case: a new kind
//! of contribution in the contract does not compile until it is said.
//!
//! Each function answers `port.not-ported` — an error, not a panic: a panic would end the instance and stop a replay
//! at the first handler it reaches, an error lets the replay go on and name every handler that is not ported, and
//! the instance keeps what the ported handlers hold. The start compiles as it is and passes no gate.

use std::{collections::BTreeMap, fmt::Write as _};

use webcyclone_core::{
    ErrorCode,
    api::{
        languages::Feature,
        manifest::{Contribution, Manifest},
        tool_windows::{ContentKind, ToolWindow},
    },
    contribution_place,
};

use super::handlers::{SDK_HANDLERS, SdkHandler};
use crate::lifecycle::frozen::FROZEN;

/// A handler of the start, and what of the manifest reaches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub handler: &'static SdkHandler,
    /// The contributions that reach it, as the errors of the core name them: `command acme.todo.refresh`.
    pub by: Vec<String>,
    /// A contribution needs it (`plugin.missing-handler` without it): a version in Rust is turned on only when a
    /// recording calls it. An event, and a handler of a feature no contribution asks for, is not needed.
    pub required: bool,
}

/// The handlers of the SDK — as the contract names them, `command-handler.run` — that the core may call for
/// `contribution`. A handler of a feature is reached by that feature only.
fn reaches(contribution: &Contribution) -> Vec<&'static str> {
    match contribution {
        Contribution::Command(_) => vec!["command-handler.run"],
        Contribution::Setting(_) => vec!["settings-handler.changed"],
        Contribution::ToolWindow(ToolWindow { content, .. }) => match content {
            // The elements of a tree, a list and a table are selected, activated and checked: events.
            ContentKind::Tree => vec![
                "tool-window-handler.tree-children",
                "tool-window-handler.event",
            ],
            ContentKind::List => vec![
                "tool-window-handler.list-items",
                "tool-window-handler.event",
            ],
            ContentKind::Table(_) => vec![
                "tool-window-handler.table-rows",
                "tool-window-handler.event",
            ],
            ContentKind::Text => vec!["tool-window-handler.text"],
            ContentKind::Form => vec!["tool-window-handler.form"],
            // A built-in plugin draws it.
            ContentKind::Native(_) => Vec::new(),
        },
        Contribution::DocumentListener(_) => vec!["document-handler.event"],
        Contribution::ProjectListener(_) => vec!["project-handler.event"],
        Contribution::LanguageProvider(provider) => {
            let features = provider.features.iter();
            features
                .flat_map(|feature| of_feature(*feature))
                .copied()
                .collect()
        }
        Contribution::SearchSource(_) => vec!["search-handler.search"],
        Contribution::BackgroundTask(_) => vec!["background-handler.run"],
        Contribution::VcsProvider(_) => vec![
            "vcs-handler.base",
            "vcs-handler.annotations",
            "vcs-handler.event",
        ],
        Contribution::PickList(_) => vec!["pick-list-handler.items"],
        Contribution::TerminalProvider(_) => {
            vec!["terminal-handler.run", "terminal-handler.stop"]
        }
        // Data: the core shows or runs them without the code of the plugin.
        Contribution::KeyBinding(_)
        | Contribution::Theme(_)
        | Contribution::MenuItem(_)
        | Contribution::StatusItem(_)
        | Contribution::Notification(_)
        | Contribution::Process(_)
        | Contribution::Download(_)
        | Contribution::EditorView(_)
        | Contribution::TextPrompt(_)
        | Contribution::Confirmation(_)
        | Contribution::Language(_)
        | Contribution::LanguageServer(_)
        | Contribution::DecorationSource(_) => Vec::new(),
    }
}

/// The handlers of a feature of a language provider, as the contract says them for each.
fn of_feature(feature: Feature) -> &'static [&'static str] {
    match feature {
        Feature::Completion => &[
            "language-handler.complete",
            "language-handler.resolve-completion",
        ],
        Feature::Hover => &["language-handler.hover"],
        Feature::Signatures => &["language-handler.signatures"],
        Feature::Declaration
        | Feature::Implementation
        | Feature::TypeDefinition
        | Feature::Usages => &["language-handler.locate"],
        Feature::Rename => &["language-handler.prepare-rename", "language-handler.rename"],
        Feature::CodeActions => &[
            "language-handler.code-actions",
            "language-handler.resolve-code-action",
        ],
        Feature::Formatting => &["language-handler.format"],
        Feature::DocumentSymbols => &["language-handler.document-symbols"],
        // A click on a mark asks `locate` with `implementation`.
        Feature::LineMarks => &["language-handler.line-marks", "language-handler.locate"],
    }
}

/// The handler of the SDK of this name. Every name [`reaches`] gives is one: a test checks it for every kind.
#[cfg(test)]
fn sdk_handler(name: &str) -> Option<&'static SdkHandler> {
    SDK_HANDLERS.iter().find(|handler| handler.name == name)
}

/// The handlers the contributions of `manifest` reach, in the order of the SDK, each with the contributions that reach
/// it.
pub fn reached(manifest: &Manifest) -> Vec<Reached> {
    let mut by: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut needed = std::collections::BTreeSet::new();
    for contribution in &manifest.contributions {
        needed.extend(crate::lifecycle::activation_needs(contribution));
        let place = contribution_place(&manifest.id, contribution);
        let place = place
            .strip_prefix(&format!("plugin {}, ", manifest.id))
            .unwrap_or(&place)
            .to_owned();
        for name in reaches(contribution) {
            let places = by.entry(name).or_default();
            if !places.contains(&place) {
                places.push(place.clone());
            }
        }
    }
    SDK_HANDLERS
        .iter()
        .filter_map(|handler| {
            let by = by.remove(handler.name)?;
            let required = needed.contains(handler.method);
            Some(Reached {
                handler,
                by,
                required,
            })
        })
        .collect()
}

/// What the start is written from: the snapshot of the plugin.
#[derive(Clone, Copy, Debug)]
pub struct Of<'a> {
    pub manifest: &'a Manifest,
    /// The modules of the snapshot by their paths without `frozen/`.
    pub modules: &'a BTreeMap<String, String>,
    /// Their paths in the order they run, the entry last.
    pub order: &'a [String],
    /// The entry.
    pub main: Option<&'a str>,
}

/// `rust/src/lib.rs` of the start of the port of the snapshot `of`.
pub fn lib_rs(of: Of) -> String {
    lib_rs_with(of, &reached(of.manifest))
}

/// The same with `handlers` in place of the ones the manifest reaches: for a test of a start with every handler of the
/// SDK.
#[doc(hidden)]
pub fn lib_rs_with(of: Of, handlers: &[Reached]) -> String {
    let manifest = of.manifest;
    let name = type_name(&manifest.id);
    let mut source = String::new();
    let order: Vec<String> = of
        .order
        .iter()
        .map(|path| format!("`{FROZEN}/{path}`"))
        .collect();
    let _ = writeln!(
        source,
        "//! The version in Rust of the plugin `{id}`, ported from the snapshot of its TypeScript in `{FROZEN}/`.\n\
         //!\n\
         //! WebCyclone wrote this start when the port began: a function for each handler the contributions of\n\
         //! `{FROZEN}/plugin.toml` reach, each answering `{not_ported}` until it does what the TypeScript does. The \
         task is\n\
         //! `rust/TASK.md`. Write only files `.rs` into `rust/src/`: WebCyclone writes the rest of the build.\n",
        id = manifest.id,
        not_ported = ErrorCode::PortNotPorted.as_str(),
    );
    let uses_api = handlers.iter().any(|reached| {
        let handler = reached.handler;
        handler.ok.contains("api::") || handler.params.iter().any(|(_, ty)| ty.contains("api::"))
    });
    let _ = writeln!(
        source,
        "use webcyclone_plugin_sdk::{{Handlers, Plugin, {}api::errors::ApiError}};\n",
        if uses_api { "api, " } else { "" }
    );
    let _ = writeln!(source, "struct {name};\n");
    let top = match order.is_empty() {
        true => "The plugin has no code in TypeScript: nothing runs at its top level.".to_owned(),
        false => format!(
            "The top level of the modules of the TypeScript, in the order they run: {}. It gives the handlers the \
             host may call.",
            order.join(", ")
        ),
    };
    let _ = writeln!(source, "impl Plugin for {name} {{");
    for line in wrap(&top, 120 - 8) {
        let _ = writeln!(source, "    /// {line}");
    }
    let _ = write!(
        source,
        "    async fn activate() -> Result<Handlers, ApiError> {{\n        Ok(Handlers::new()"
    );
    for reached in handlers {
        let builder = reached.handler.builder;
        let _ = write!(source, "\n            .{builder}({builder})");
    }
    let _ = writeln!(
        source,
        ")\n    }}\n}}\n\nwebcyclone_plugin_sdk::export!({name});"
    );
    for reached in handlers {
        source.push('\n');
        write_handler(&mut source, reached, &of);
    }
    if !handlers.is_empty() {
        let _ = writeln!(
            source,
            "\n/// What a handler answers until it is ported: `{code}`. Remove this function when none calls it.\n\
             fn not_ported(handler: &str) -> ApiError {{\n    \
             webcyclone_plugin_sdk::error(\n        \"{code}\",\n        \
             format!(\"the handler {{handler}} of the version in Rust is not ported yet\"),\n        \
             \"port it from the snapshot of the TypeScript, as its comment in rust/src/lib.rs says\",\n    )\n}}",
            code = ErrorCode::PortNotPorted.as_str(),
        );
    }
    source
}

/// One function of the start.
fn write_handler(source: &mut String, reached: &Reached, of: &Of) {
    let handler = reached.handler;
    let what = format!("{} Reached by {}.", handler.summary, reached.by.join(", "));
    let entry = of.main.map(|main| format!("`{FROZEN}/{main}`"));
    let at = of
        .main
        .and_then(|main| Some((main, line_of(of.modules.get(main)?, handler.method)?)));
    let mut from = match (&entry, at) {
        (_, Some((main, line))) => format!(
            "Port it from `{}` of the default export of `{FROZEN}/{main}`, at line {line}.",
            handler.method
        ),
        (Some(entry), None) => format!(
            "Port it from `{}` of the default export of the entry module {entry}.",
            handler.method
        ),
        (None, None) => format!(
            "The TypeScript has no code: `{}` is not there.",
            handler.method
        ),
    };
    if handler.is_event {
        from.push_str(
            " An event: when the default export of the TypeScript has no such method, the plugin did not listen — \
             remove this function and its line in `activate`.",
        );
    }
    for (index, paragraph) in [what, from].iter().enumerate() {
        if index > 0 {
            let _ = writeln!(source, "///");
        }
        for line in wrap(paragraph, 120 - 4) {
            let _ = writeln!(source, "/// {line}");
        }
    }
    let params: Vec<String> = handler
        .params
        .iter()
        .map(|(name, ty)| format!("_{name}: {ty}"))
        .collect();
    let _ = writeln!(
        source,
        "async fn {}({}) -> Result<{}, ApiError> {{\n    Err(not_ported(\"{}\"))\n}}",
        handler.builder,
        params.join(", "),
        handler.ok,
        handler.name
    );
}

/// The line, from 1, of the method `object.function` (`commandHandler.run`) of an object literal in `text`: the
/// line of the function inside the block of the key `object`, else the line of the key. None when the key is not
/// there: the default export may name an object made elsewhere.
pub(crate) fn line_of(text: &str, method: &str) -> Option<u32> {
    let (object, function) = method.split_once('.')?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| is_key(line.trim_start(), object))?;
    let mut depth: i64 = 0;
    let mut opened = false;
    for (at, line) in lines.iter().enumerate().skip(start) {
        if at > start && opened && depth == 1 && is_key(line.trim_start(), function) {
            return u32::try_from(at + 1).ok();
        }
        for c in line.chars() {
            match c {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if opened && depth <= 0 {
            break;
        }
    }
    u32::try_from(start + 1).ok()
}

/// Whether `line` begins a key or a method `name` of an object literal: `name: …`, `name(…`, `async name(…`,
/// `"name": …`.
fn is_key(line: &str, name: &str) -> bool {
    let line = line.strip_prefix("async ").unwrap_or(line).trim_start();
    let line = line.strip_prefix('*').unwrap_or(line).trim_start();
    let rest = line
        .strip_prefix(name)
        .or_else(|| line.strip_prefix(&format!("\"{name}\"")))
        .or_else(|| line.strip_prefix(&format!("'{name}'")));
    rest.is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.starts_with(':') || rest.starts_with('(') || rest.starts_with('<')
    })
}

/// The name of the type of the plugin: the last part of its id in upper camel case, `acme.no-console` —
/// `NoConsole`; one that is no name of a type of its own, `ThePlugin`.
pub(crate) fn type_name(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let name: String = last
        .split(['-', '_'])
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
                .collect::<String>()
        })
        .collect();
    let taken = [
        "Handlers", "Plugin", "ApiError", "Result", "Ok", "Err", "Self",
    ];
    let starts = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_uppercase());
    match starts
        && name.chars().all(|c| c.is_ascii_alphanumeric())
        && !taken.contains(&name.as_str())
    {
        true => name,
        false => "ThePlugin".to_owned(),
    }
}

/// `text` in lines of at most `width` characters, broken between words.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every handler a kind of contribution reaches is one of the SDK.
    #[test]
    fn ag12_every_handler_a_contribution_reaches_is_one_of_the_sdk() {
        let features = [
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
        ];
        for feature in features {
            for name in of_feature(feature) {
                assert!(sdk_handler(name).is_some(), "{feature:?}: {name}");
            }
        }
        for name in [
            "command-handler.run",
            "settings-handler.changed",
            "tool-window-handler.tree-children",
            "tool-window-handler.list-items",
            "tool-window-handler.table-rows",
            "tool-window-handler.text",
            "tool-window-handler.form",
            "tool-window-handler.event",
            "document-handler.event",
            "project-handler.event",
            "search-handler.search",
            "background-handler.run",
            "vcs-handler.base",
            "vcs-handler.annotations",
            "vcs-handler.event",
            "pick-list-handler.items",
            "terminal-handler.run",
            "terminal-handler.stop",
        ] {
            assert!(sdk_handler(name).is_some(), "{name}");
        }
    }

    #[test]
    fn ag12_the_line_of_a_method_is_the_one_of_its_function_in_its_object() {
        let text = "const a = 1;\nexport default {\n  commandHandler: {\n    async run(command) {\n      if (x) { y(); }\n    },\n  },\n  toolWindowHandler: {\n    listItems(): ListItem[] {\n      return [];\n    },\n    event(_w, e) {},\n  },\n  documentHandler: { event },\n};\n";
        assert_eq!(line_of(text, "commandHandler.run"), Some(4));
        assert_eq!(line_of(text, "toolWindowHandler.listItems"), Some(9));
        assert_eq!(line_of(text, "toolWindowHandler.event"), Some(12));
        // The function is not a key of its own line: the line of the object.
        assert_eq!(line_of(text, "documentHandler.event"), Some(14));
        assert_eq!(line_of(text, "searchHandler.search"), None);
        // A call of the same name inside a method of the object is not the method.
        let text = "export default {\n  toolWindowHandler: {\n    listItems() {\n      event(1);\n      return [];\n    },\n    event(_w, e) {},\n  },\n};\n";
        assert_eq!(line_of(text, "toolWindowHandler.event"), Some(7));
        // `event` of another object is not this one's.
        let text = "export default {\n  projectHandler: {\n    other() {},\n  },\n  documentHandler: {\n    event() {},\n  },\n};\n";
        assert_eq!(line_of(text, "projectHandler.event"), Some(2));
    }

    #[test]
    fn ag12_the_type_of_a_plugin_is_named_after_its_id() {
        assert_eq!(type_name("acme.todo"), "Todo");
        assert_eq!(type_name("acme.no-console"), "NoConsole");
        assert_eq!(type_name("acme.2fa"), "ThePlugin");
        assert_eq!(type_name("acme.plugin"), "ThePlugin");
        assert_eq!(type_name("acme.handlers"), "ThePlugin");
    }
}
