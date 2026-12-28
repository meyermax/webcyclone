//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/manifest.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The reader of `plugin.toml`: a function per record, variant and enum of the record `manifest` (PL-2).

use webcyclone_plugin_api as api;

use super::read::{self, Fields, Value, Wrong};
/// The case of each contribution, which is the name of its array of tables.
pub(super) const CONTRIBUTIONS: &[&str] = &[
    "command",
    "key-binding",
    "setting",
    "tool-window",
    "theme",
    "menu-item",
    "document-listener",
    "project-listener",
    "language-provider",
    "search-source",
    "status-item",
    "notification",
    "background-task",
    "process",
    "download",
    "editor-view",
    "vcs-provider",
    "pick-list",
    "text-prompt",
    "terminal-provider",
    "confirmation",
    "language",
    "language-server",
    "decoration-source",
];

/// The whole file; `strings` are left empty: the files `strings/<locale>.toml` fill them. With the contributions,
/// in the order of the file, where the table of each one starts.
pub(super) fn manifest(value: &Value<'_>) -> Result<(api::manifest::Manifest, Vec<usize>), Wrong> {
    let mut fields = read::table(value)?;
    let mut manifest = api::manifest::Manifest {
        id: fields.required("id", read::string)?,
        name_key: fields.required("name-key", read::string)?,
        author: fields.optional("author", read::string)?,
        version: fields.required("version", read::string)?,
        api_version: fields.required("api-version", read::string)?,
        contributions: Vec::new(),
        strings: Vec::new(),
        implementation: fields.optional("implementation", manifest_implementation)?,
        main: fields.optional("main", read::string)?,
        activation: fields.list("activation", manifest_activation_event)?,
        permissions: fields.optional("permissions", manifest_permissions)?,
    };
    let mut contributions = Vec::new();
    contributions.extend(fields.tables("command", |value| {
        commands_command(value).map(api::manifest::Contribution::Command)
    })?);
    contributions.extend(fields.tables("key-binding", |value| {
        keymap_key_binding(value).map(api::manifest::Contribution::KeyBinding)
    })?);
    contributions.extend(fields.tables("setting", |value| {
        settings_setting(value).map(api::manifest::Contribution::Setting)
    })?);
    contributions.extend(fields.tables("tool-window", |value| {
        tool_windows_tool_window(value).map(api::manifest::Contribution::ToolWindow)
    })?);
    contributions.extend(fields.tables("theme", |value| {
        themes_theme(value).map(api::manifest::Contribution::Theme)
    })?);
    contributions.extend(fields.tables("menu-item", |value| {
        menus_menu_item(value).map(api::manifest::Contribution::MenuItem)
    })?);
    contributions.extend(fields.tables("document-listener", |value| {
        listeners_document_listener(value).map(api::manifest::Contribution::DocumentListener)
    })?);
    contributions.extend(fields.tables("project-listener", |value| {
        listeners_project_listener(value).map(api::manifest::Contribution::ProjectListener)
    })?);
    contributions.extend(fields.tables("language-provider", |value| {
        languages_language_provider(value).map(api::manifest::Contribution::LanguageProvider)
    })?);
    contributions.extend(fields.tables("search-source", |value| {
        search_search_source(value).map(api::manifest::Contribution::SearchSource)
    })?);
    contributions.extend(fields.tables("status-item", |value| {
        status_bar_status_item(value).map(api::manifest::Contribution::StatusItem)
    })?);
    contributions.extend(fields.tables("notification", |value| {
        notifications_notification(value).map(api::manifest::Contribution::Notification)
    })?);
    contributions.extend(fields.tables("background-task", |value| {
        background_background_task(value).map(api::manifest::Contribution::BackgroundTask)
    })?);
    contributions.extend(fields.tables("process", |value| {
        processes_process(value).map(api::manifest::Contribution::Process)
    })?);
    contributions.extend(fields.tables("download", |value| {
        downloads_download(value).map(api::manifest::Contribution::Download)
    })?);
    contributions.extend(fields.tables("editor-view", |value| {
        native_views_editor_view(value).map(api::manifest::Contribution::EditorView)
    })?);
    contributions.extend(fields.tables("vcs-provider", |value| {
        vcs_vcs_provider(value).map(api::manifest::Contribution::VcsProvider)
    })?);
    contributions.extend(fields.tables("pick-list", |value| {
        pick_lists_pick_list(value).map(api::manifest::Contribution::PickList)
    })?);
    contributions.extend(fields.tables("text-prompt", |value| {
        dialogs_text_prompt(value).map(api::manifest::Contribution::TextPrompt)
    })?);
    contributions.extend(fields.tables("terminal-provider", |value| {
        terminals_terminal_provider(value).map(api::manifest::Contribution::TerminalProvider)
    })?);
    contributions.extend(fields.tables("confirmation", |value| {
        dialogs_confirmation(value).map(api::manifest::Contribution::Confirmation)
    })?);
    contributions.extend(fields.tables("language", |value| {
        languages_language(value).map(api::manifest::Contribution::Language)
    })?);
    contributions.extend(fields.tables("language-server", |value| {
        language_servers_language_server(value).map(api::manifest::Contribution::LanguageServer)
    })?);
    contributions.extend(fields.tables("decoration-source", |value| {
        decorations_decoration_source(value).map(api::manifest::Contribution::DecorationSource)
    })?);
    fields.end()?;
    contributions.sort_by_key(|(start, _)| *start);
    let (starts, contributions) = contributions.into_iter().unzip();
    manifest.contributions = contributions;
    Ok((manifest, starts))
}

pub(super) fn background_background_task(
    value: &Value<'_>,
) -> Result<api::background::BackgroundTask, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::background::BackgroundTask {
        id: fields.required("id", read::string)?,
        at_start: fields.flag("at-start")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn commands_command(value: &Value<'_>) -> Result<api::commands::Command, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::commands::Command {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        condition: fields.optional("condition", read::string)?,
        parameters: fields.list("parameters", commands_parameter)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn commands_parameter(value: &Value<'_>) -> Result<api::commands::Parameter, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::commands::Parameter {
        name: fields.required("name", read::string)?,
        kind: fields.required("kind", values_value_kind)?,
        required: fields.flag("required")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn decorations_decoration_source(
    value: &Value<'_>,
) -> Result<api::decorations::DecorationSource, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::decorations::DecorationSource {
        id: fields.required("id", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn diagnostics_severity(value: &Value<'_>) -> Result<api::diagnostics::Severity, Wrong> {
    const CASES: [api::diagnostics::Severity; 4] = [
        api::diagnostics::Severity::Error,
        api::diagnostics::Severity::Warning,
        api::diagnostics::Severity::Information,
        api::diagnostics::Severity::Hint,
    ];
    let case = read::enumeration(value, &["error", "warning", "information", "hint"])?;
    Ok(CASES[case])
}

pub(super) fn dialogs_confirmation(value: &Value<'_>) -> Result<api::dialogs::Confirmation, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::dialogs::Confirmation {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        text_key: fields.required("text-key", read::string)?,
        confirm_key: fields.required("confirm-key", read::string)?,
        command: fields.required("command", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn dialogs_text_prompt(value: &Value<'_>) -> Result<api::dialogs::TextPrompt, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::dialogs::TextPrompt {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        placeholder_key: fields.optional("placeholder-key", read::string)?,
        command: fields.required("command", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn downloads_download(value: &Value<'_>) -> Result<api::downloads::Download, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::downloads::Download {
        id: fields.required("id", read::string)?,
        url: fields.required("url", read::string)?,
        sha512: fields.required("sha512", read::string)?,
        content: fields.required("content", downloads_download_content)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn downloads_download_content(
    value: &Value<'_>,
) -> Result<api::downloads::DownloadContent, Wrong> {
    const CASES: [api::downloads::DownloadContent; 2] = [
        api::downloads::DownloadContent::File,
        api::downloads::DownloadContent::TarGz,
    ];
    let case = read::enumeration(value, &["file", "tar-gz"])?;
    Ok(CASES[case])
}

pub(super) fn icons_action_icon(value: &Value<'_>) -> Result<api::icons::ActionIcon, Wrong> {
    const CASES: [api::icons::ActionIcon; 30] = [
        api::icons::ActionIcon::Project,
        api::icons::ActionIcon::Structure,
        api::icons::ActionIcon::Problems,
        api::icons::ActionIcon::Find,
        api::icons::ActionIcon::Search,
        api::icons::ActionIcon::Settings,
        api::icons::ActionIcon::Refresh,
        api::icons::ActionIcon::ExpandAll,
        api::icons::ActionIcon::CollapseAll,
        api::icons::ActionIcon::Previous,
        api::icons::ActionIcon::Next,
        api::icons::ActionIcon::Close,
        api::icons::ActionIcon::Run,
        api::icons::ActionIcon::Stop,
        api::icons::ActionIcon::Branch,
        api::icons::ActionIcon::Tag,
        api::icons::ActionIcon::Stash,
        api::icons::ActionIcon::Package,
        api::icons::ActionIcon::Script,
        api::icons::ActionIcon::Terminal,
        api::icons::ActionIcon::Commit,
        api::icons::ActionIcon::History,
        api::icons::ActionIcon::Plugin,
        api::icons::ActionIcon::Sleeping,
        api::icons::ActionIcon::Disabled,
        api::icons::ActionIcon::Locked,
        api::icons::ActionIcon::Draft,
        api::icons::ActionIcon::Frozen,
        api::icons::ActionIcon::Add,
        api::icons::ActionIcon::Locate,
    ];
    let case = read::enumeration(
        value,
        &[
            "project",
            "structure",
            "problems",
            "find",
            "search",
            "settings",
            "refresh",
            "expand-all",
            "collapse-all",
            "previous",
            "next",
            "close",
            "run",
            "stop",
            "branch",
            "tag",
            "stash",
            "package",
            "script",
            "terminal",
            "commit",
            "history",
            "plugin",
            "sleeping",
            "disabled",
            "locked",
            "draft",
            "frozen",
            "add",
            "locate",
        ],
    )?;
    Ok(CASES[case])
}

pub(super) fn icons_icon(value: &Value<'_>) -> Result<api::icons::Icon, Wrong> {
    let (case, payload) = read::variant(
        value,
        &[
            ("file", true),
            ("directory", false),
            ("symbol", true),
            ("severity", true),
            ("action", true),
            ("picture", true),
        ],
    )?;
    match case {
        0 => Ok(api::icons::Icon::File(read::within(
            read::payload(value, payload)?,
            "file",
            read::string,
        )?)),
        1 => Ok(api::icons::Icon::Directory),
        2 => Ok(api::icons::Icon::Symbol(read::within(
            read::payload(value, payload)?,
            "symbol",
            languages_symbol_kind,
        )?)),
        3 => Ok(api::icons::Icon::Severity(read::within(
            read::payload(value, payload)?,
            "severity",
            diagnostics_severity,
        )?)),
        4 => Ok(api::icons::Icon::Action(read::within(
            read::payload(value, payload)?,
            "action",
            icons_action_icon,
        )?)),
        5 => Ok(api::icons::Icon::Picture(read::within(
            read::payload(value, payload)?,
            "picture",
            read::string,
        )?)),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn keymap_key_binding(value: &Value<'_>) -> Result<api::keymap::KeyBinding, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::keymap::KeyBinding {
        command: fields.required("command", read::string)?,
        keys: fields.required("keys", read::string)?,
        platforms: fields.list("platforms", keymap_platform)?,
        context: fields.optional("context", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn keymap_platform(value: &Value<'_>) -> Result<api::keymap::Platform, Wrong> {
    const CASES: [api::keymap::Platform; 3] = [
        api::keymap::Platform::Macos,
        api::keymap::Platform::Windows,
        api::keymap::Platform::Linux,
    ];
    let case = read::enumeration(value, &["macos", "windows", "linux"])?;
    Ok(CASES[case])
}

pub(super) fn language_servers_language_server(
    value: &Value<'_>,
) -> Result<api::language_servers::LanguageServer, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::language_servers::LanguageServer {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        languages: fields.list("languages", read::string)?,
        program: fields.required("program", language_servers_server_program)?,
        initialization: fields.optional("initialization", read::string)?,
        settings: fields.optional("settings", read::string)?,
        features: fields.list("features", languages_feature)?,
        completion_triggers: fields.list("completion-triggers", read::string)?,
        signature_triggers: fields.list("signature-triggers", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn language_servers_program_place(
    value: &Value<'_>,
) -> Result<api::language_servers::ProgramPlace, Wrong> {
    const CASES: [api::language_servers::ProgramPlace; 3] = [
        api::language_servers::ProgramPlace::System,
        api::language_servers::ProgramPlace::Plugin,
        api::language_servers::ProgramPlace::Project,
    ];
    let case = read::enumeration(value, &["system", "plugin", "project"])?;
    Ok(CASES[case])
}

pub(super) fn language_servers_server_command(
    value: &Value<'_>,
) -> Result<api::language_servers::ServerCommand, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::language_servers::ServerCommand {
        program: fields.required("program", read::string)?,
        place: fields.required("place", language_servers_program_place)?,
        arguments: fields.list("arguments", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn language_servers_server_download(
    value: &Value<'_>,
) -> Result<api::language_servers::ServerDownload, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::language_servers::ServerDownload {
        url: fields.required("url", read::string)?,
        sha512: fields.required("sha512", read::string)?,
        content: fields.required("content", downloads_download_content)?,
        file: fields.required("file", read::string)?,
        runner: fields.optional("runner", read::string)?,
        arguments: fields.list("arguments", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn language_servers_server_program(
    value: &Value<'_>,
) -> Result<api::language_servers::ServerProgram, Wrong> {
    let (case, payload) = read::variant(value, &[("command", true), ("download", true)])?;
    match case {
        0 => Ok(api::language_servers::ServerProgram::Command(read::within(
            read::payload(value, payload)?,
            "command",
            language_servers_server_command,
        )?)),
        1 => Ok(api::language_servers::ServerProgram::Download(
            read::within(
                read::payload(value, payload)?,
                "download",
                language_servers_server_download,
            )?,
        )),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn languages_delimiters(value: &Value<'_>) -> Result<api::languages::Delimiters, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::languages::Delimiters {
        open: fields.required("open", read::string)?,
        close: fields.required("close", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn languages_feature(value: &Value<'_>) -> Result<api::languages::Feature, Wrong> {
    const CASES: [api::languages::Feature; 20] = [
        api::languages::Feature::Completion,
        api::languages::Feature::Hover,
        api::languages::Feature::Signatures,
        api::languages::Feature::Declaration,
        api::languages::Feature::Implementation,
        api::languages::Feature::TypeDefinition,
        api::languages::Feature::Usages,
        api::languages::Feature::Rename,
        api::languages::Feature::CodeActions,
        api::languages::Feature::Formatting,
        api::languages::Feature::DocumentSymbols,
        api::languages::Feature::LineMarks,
        api::languages::Feature::DocumentHighlights,
        api::languages::Feature::CompletionStops,
        api::languages::Feature::InlayHints,
        api::languages::Feature::CallHierarchy,
        api::languages::Feature::TypeHierarchy,
        api::languages::Feature::CodeActionPreviews,
        api::languages::Feature::Members,
        api::languages::Feature::SourceDefinitions,
    ];
    let case = read::enumeration(
        value,
        &[
            "completion",
            "hover",
            "signatures",
            "declaration",
            "implementation",
            "type-definition",
            "usages",
            "rename",
            "code-actions",
            "formatting",
            "document-symbols",
            "line-marks",
            "document-highlights",
            "completion-stops",
            "inlay-hints",
            "call-hierarchy",
            "type-hierarchy",
            "code-action-previews",
            "members",
            "source-definitions",
        ],
    )?;
    Ok(CASES[case])
}

pub(super) fn languages_grammar(value: &Value<'_>) -> Result<api::languages::Grammar, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::languages::Grammar {
        module: fields.required("module", read::string)?,
        highlights: fields.required("highlights", read::string)?,
        folds: fields.optional("folds", read::string)?,
        structure: fields.optional("structure", read::string)?,
        injections: fields.optional("injections", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn languages_language(value: &Value<'_>) -> Result<api::languages::Language, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::languages::Language {
        id: fields.required("id", read::string)?,
        name_key: fields.required("name-key", read::string)?,
        extensions: fields.list("extensions", read::string)?,
        file_names: fields.list("file-names", read::string)?,
        comment: fields.optional("comment", read::string)?,
        block_comment: fields.optional("block-comment", languages_delimiters)?,
        brackets: fields.list("brackets", languages_delimiters)?,
        auto_closing: fields.list("auto-closing", languages_delimiters)?,
        grammar: fields.optional("grammar", languages_grammar)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn languages_language_provider(
    value: &Value<'_>,
) -> Result<api::languages::LanguageProvider, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::languages::LanguageProvider {
        id: fields.required("id", read::string)?,
        languages: fields.list("languages", read::string)?,
        features: fields.list("features", languages_feature)?,
        completion_triggers: fields.list("completion-triggers", read::string)?,
        signature_triggers: fields.list("signature-triggers", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn languages_symbol_kind(
    value: &Value<'_>,
) -> Result<api::languages::SymbolKind, Wrong> {
    const CASES: [api::languages::SymbolKind; 17] = [
        api::languages::SymbolKind::File,
        api::languages::SymbolKind::Directory,
        api::languages::SymbolKind::Module,
        api::languages::SymbolKind::Class,
        api::languages::SymbolKind::Interface,
        api::languages::SymbolKind::TypeAlias,
        api::languages::SymbolKind::Enum,
        api::languages::SymbolKind::EnumMember,
        api::languages::SymbolKind::Function,
        api::languages::SymbolKind::Method,
        api::languages::SymbolKind::Constructor,
        api::languages::SymbolKind::Property,
        api::languages::SymbolKind::Variable,
        api::languages::SymbolKind::Constant,
        api::languages::SymbolKind::TypeParameter,
        api::languages::SymbolKind::Keyword,
        api::languages::SymbolKind::Text,
    ];
    let case = read::enumeration(
        value,
        &[
            "file",
            "directory",
            "module",
            "class",
            "interface",
            "type-alias",
            "enum",
            "enum-member",
            "function",
            "method",
            "constructor",
            "property",
            "variable",
            "constant",
            "type-parameter",
            "keyword",
            "text",
        ],
    )?;
    Ok(CASES[case])
}

pub(super) fn listeners_document_listener(
    value: &Value<'_>,
) -> Result<api::listeners::DocumentListener, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::listeners::DocumentListener {
        languages: fields.list("languages", read::string)?,
        selections: fields.flag("selections")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn listeners_project_listener(
    value: &Value<'_>,
) -> Result<api::listeners::ProjectListener, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::listeners::ProjectListener {
        file_changes: fields.flag("file-changes")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn manifest_activation_event(
    value: &Value<'_>,
) -> Result<api::manifest::ActivationEvent, Wrong> {
    let (case, payload) = read::variant(value, &[("language", true), ("project-file", true)])?;
    match case {
        0 => Ok(api::manifest::ActivationEvent::Language(read::within(
            read::payload(value, payload)?,
            "language",
            read::string,
        )?)),
        1 => Ok(api::manifest::ActivationEvent::ProjectFile(read::within(
            read::payload(value, payload)?,
            "project-file",
            read::string,
        )?)),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn manifest_clipboard_access(
    value: &Value<'_>,
) -> Result<api::manifest::ClipboardAccess, Wrong> {
    const CASES: [api::manifest::ClipboardAccess; 2] = [
        api::manifest::ClipboardAccess::Read,
        api::manifest::ClipboardAccess::Write,
    ];
    let case = read::enumeration(value, &["read", "write"])?;
    Ok(CASES[case])
}

pub(super) fn manifest_file_permissions(
    value: &Value<'_>,
) -> Result<api::manifest::FilePermissions, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::manifest::FilePermissions {
        read: fields.list("read", manifest_file_scope)?,
        write: fields.list("write", manifest_file_scope)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn manifest_file_scope(value: &Value<'_>) -> Result<api::manifest::FileScope, Wrong> {
    let (case, payload) = read::variant(value, &[("project", false), ("path", true)])?;
    match case {
        0 => Ok(api::manifest::FileScope::Project),
        1 => Ok(api::manifest::FileScope::Path(read::within(
            read::payload(value, payload)?,
            "path",
            read::string,
        )?)),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn manifest_implementation(
    value: &Value<'_>,
) -> Result<api::manifest::Implementation, Wrong> {
    const CASES: [api::manifest::Implementation; 2] = [
        api::manifest::Implementation::Ts,
        api::manifest::Implementation::Rust,
    ];
    let case = read::enumeration(value, &["ts", "rust"])?;
    Ok(CASES[case])
}

pub(super) fn manifest_permissions(value: &Value<'_>) -> Result<api::manifest::Permissions, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::manifest::Permissions {
        files: fields.table_or_empty("files", manifest_file_permissions)?,
        network: fields.list("network", read::string)?,
        processes: fields.list("processes", read::string)?,
        clipboard: fields.list("clipboard", manifest_clipboard_access)?,
        secrets: fields.flag("secrets")?,
        commands: fields.list("commands", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn menus_menu(value: &Value<'_>) -> Result<api::menus::Menu, Wrong> {
    let (case, payload) = read::variant(
        value,
        &[
            ("editor", false),
            ("tool-window", true),
            ("tool-window-title", true),
        ],
    )?;
    match case {
        0 => Ok(api::menus::Menu::Editor),
        1 => Ok(api::menus::Menu::ToolWindow(read::within(
            read::payload(value, payload)?,
            "tool-window",
            read::string,
        )?)),
        2 => Ok(api::menus::Menu::ToolWindowTitle(read::within(
            read::payload(value, payload)?,
            "tool-window-title",
            menus_title_item,
        )?)),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn menus_menu_item(value: &Value<'_>) -> Result<api::menus::MenuItem, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::menus::MenuItem {
        command: fields.required("command", read::string)?,
        menu: fields.required("menu", menus_menu)?,
        group: fields.required("group", read::s32)?,
        order: fields.required("order", read::s32)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn menus_title_item(value: &Value<'_>) -> Result<api::menus::TitleItem, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::menus::TitleItem {
        window: fields.required("window", read::string)?,
        setting: fields.optional("setting", read::string)?,
        value: fields.optional("value", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn native_views_editor_view(
    value: &Value<'_>,
) -> Result<api::native_views::EditorView, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::native_views::EditorView {
        id: fields.required("id", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn notifications_notification(
    value: &Value<'_>,
) -> Result<api::notifications::Notification, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::notifications::Notification {
        id: fields.required("id", read::string)?,
        severity: fields.required("severity", diagnostics_severity)?,
        text_key: fields.required("text-key", read::string)?,
        actions: fields.list("actions", notifications_notification_action)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn notifications_notification_action(
    value: &Value<'_>,
) -> Result<api::notifications::NotificationAction, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::notifications::NotificationAction {
        title_key: fields.required("title-key", read::string)?,
        command: fields.required("command", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn pick_lists_pick_list(value: &Value<'_>) -> Result<api::pick_lists::PickList, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::pick_lists::PickList {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        placeholder_key: fields.optional("placeholder-key", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn processes_process(value: &Value<'_>) -> Result<api::processes::Process, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::processes::Process {
        id: fields.required("id", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn search_search_kind(value: &Value<'_>) -> Result<api::search::SearchKind, Wrong> {
    const CASES: [api::search::SearchKind; 4] = [
        api::search::SearchKind::Files,
        api::search::SearchKind::Symbols,
        api::search::SearchKind::Actions,
        api::search::SearchKind::Text,
    ];
    let case = read::enumeration(value, &["files", "symbols", "actions", "text"])?;
    Ok(CASES[case])
}

pub(super) fn search_search_source(value: &Value<'_>) -> Result<api::search::SearchSource, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::search::SearchSource {
        id: fields.required("id", read::string)?,
        kind: fields.required("kind", search_search_kind)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn settings_setting(value: &Value<'_>) -> Result<api::settings::Setting, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::settings::Setting {
        key: fields.required("key", read::string)?,
        kind: fields.required("kind", values_value_kind)?,
        default: fields.required("default", read::value)?,
        description_key: fields.required("description-key", read::string)?,
        choices: fields.list("choices", settings_setting_choice)?,
        program: fields.flag("program")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn settings_setting_choice(
    value: &Value<'_>,
) -> Result<api::settings::SettingChoice, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::settings::SettingChoice {
        value: fields.required("value", read::value)?,
        title_key: fields.required("title-key", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn status_bar_side(value: &Value<'_>) -> Result<api::status_bar::Side, Wrong> {
    const CASES: [api::status_bar::Side; 2] =
        [api::status_bar::Side::Left, api::status_bar::Side::Right];
    let case = read::enumeration(value, &["left", "right"])?;
    Ok(CASES[case])
}

pub(super) fn status_bar_status(value: &Value<'_>) -> Result<api::status_bar::Status, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::status_bar::Status {
        text: fields.required("text", texts_message)?,
        tooltip: fields.optional("tooltip", texts_message)?,
        level: fields.required("level", status_bar_status_level)?,
        command: fields.optional("command", read::string)?,
        icon: fields.optional("icon", icons_icon)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn status_bar_status_item(
    value: &Value<'_>,
) -> Result<api::status_bar::StatusItem, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::status_bar::StatusItem {
        id: fields.required("id", read::string)?,
        side: fields.required("side", status_bar_side)?,
        order: fields.required("order", read::s32)?,
        initial: fields.optional("initial", status_bar_status)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn status_bar_status_level(
    value: &Value<'_>,
) -> Result<api::status_bar::StatusLevel, Wrong> {
    const CASES: [api::status_bar::StatusLevel; 4] = [
        api::status_bar::StatusLevel::Normal,
        api::status_bar::StatusLevel::Busy,
        api::status_bar::StatusLevel::Warning,
        api::status_bar::StatusLevel::Error,
    ];
    let case = read::enumeration(value, &["normal", "busy", "warning", "error"])?;
    Ok(CASES[case])
}

pub(super) fn terminals_terminal_provider(
    value: &Value<'_>,
) -> Result<api::terminals::TerminalProvider, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::terminals::TerminalProvider {
        id: fields.required("id", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn texts_message(value: &Value<'_>) -> Result<api::texts::Message, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::texts::Message {
        key: fields.required("key", read::string)?,
        arguments: fields.list("arguments", texts_message_argument)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn texts_message_argument(
    value: &Value<'_>,
) -> Result<api::texts::MessageArgument, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::texts::MessageArgument {
        name: fields.required("name", read::string)?,
        value: fields.required("value", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn themes_appearance(value: &Value<'_>) -> Result<api::themes::Appearance, Wrong> {
    const CASES: [api::themes::Appearance; 2] = [
        api::themes::Appearance::Light,
        api::themes::Appearance::Dark,
    ];
    let case = read::enumeration(value, &["light", "dark"])?;
    Ok(CASES[case])
}

pub(super) fn themes_color(value: &Value<'_>) -> Result<api::themes::Color, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::themes::Color {
        red: fields.required("red", read::u8)?,
        green: fields.required("green", read::u8)?,
        blue: fields.required("blue", read::u8)?,
        alpha: fields.required("alpha", read::u8)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn themes_color_role(value: &Value<'_>) -> Result<api::themes::ColorRole, Wrong> {
    const CASES: [api::themes::ColorRole; 63] = [
        api::themes::ColorRole::Background,
        api::themes::ColorRole::Foreground,
        api::themes::ColorRole::MutedForeground,
        api::themes::ColorRole::Border,
        api::themes::ColorRole::Accent,
        api::themes::ColorRole::AccentForeground,
        api::themes::ColorRole::FocusBorder,
        api::themes::ColorRole::Selection,
        api::themes::ColorRole::Caret,
        api::themes::ColorRole::Link,
        api::themes::ColorRole::PanelBackground,
        api::themes::ColorRole::PanelForeground,
        api::themes::ColorRole::TitleBarBackground,
        api::themes::ColorRole::StatusBarBackground,
        api::themes::ColorRole::TabBarBackground,
        api::themes::ColorRole::TabActiveBackground,
        api::themes::ColorRole::TabActiveForeground,
        api::themes::ColorRole::RowHoverBackground,
        api::themes::ColorRole::RowSelectedBackground,
        api::themes::ColorRole::PopupBackground,
        api::themes::ColorRole::PopupForeground,
        api::themes::ColorRole::InputBorder,
        api::themes::ColorRole::Scrollbar,
        api::themes::ColorRole::Error,
        api::themes::ColorRole::Warning,
        api::themes::ColorRole::Success,
        api::themes::ColorRole::Info,
        api::themes::ColorRole::MutedBackground,
        api::themes::ColorRole::VcsAdded,
        api::themes::ColorRole::VcsModified,
        api::themes::ColorRole::VcsDeleted,
        api::themes::ColorRole::VcsRenamed,
        api::themes::ColorRole::VcsUntracked,
        api::themes::ColorRole::VcsIgnored,
        api::themes::ColorRole::VcsConflicted,
        api::themes::ColorRole::Graph1,
        api::themes::ColorRole::Graph2,
        api::themes::ColorRole::Graph3,
        api::themes::ColorRole::Graph4,
        api::themes::ColorRole::Graph5,
        api::themes::ColorRole::Graph6,
        api::themes::ColorRole::Graph7,
        api::themes::ColorRole::Graph8,
        api::themes::ColorRole::TerminalForeground,
        api::themes::ColorRole::TerminalBackground,
        api::themes::ColorRole::TerminalCursor,
        api::themes::ColorRole::TerminalSelection,
        api::themes::ColorRole::AnsiBlack,
        api::themes::ColorRole::AnsiRed,
        api::themes::ColorRole::AnsiGreen,
        api::themes::ColorRole::AnsiYellow,
        api::themes::ColorRole::AnsiBlue,
        api::themes::ColorRole::AnsiMagenta,
        api::themes::ColorRole::AnsiCyan,
        api::themes::ColorRole::AnsiWhite,
        api::themes::ColorRole::AnsiBrightBlack,
        api::themes::ColorRole::AnsiBrightRed,
        api::themes::ColorRole::AnsiBrightGreen,
        api::themes::ColorRole::AnsiBrightYellow,
        api::themes::ColorRole::AnsiBrightBlue,
        api::themes::ColorRole::AnsiBrightMagenta,
        api::themes::ColorRole::AnsiBrightCyan,
        api::themes::ColorRole::AnsiBrightWhite,
    ];
    let case = read::enumeration(
        value,
        &[
            "background",
            "foreground",
            "muted-foreground",
            "border",
            "accent",
            "accent-foreground",
            "focus-border",
            "selection",
            "caret",
            "link",
            "panel-background",
            "panel-foreground",
            "title-bar-background",
            "status-bar-background",
            "tab-bar-background",
            "tab-active-background",
            "tab-active-foreground",
            "row-hover-background",
            "row-selected-background",
            "popup-background",
            "popup-foreground",
            "input-border",
            "scrollbar",
            "error",
            "warning",
            "success",
            "info",
            "muted-background",
            "vcs-added",
            "vcs-modified",
            "vcs-deleted",
            "vcs-renamed",
            "vcs-untracked",
            "vcs-ignored",
            "vcs-conflicted",
            "graph1",
            "graph2",
            "graph3",
            "graph4",
            "graph5",
            "graph6",
            "graph7",
            "graph8",
            "terminal-foreground",
            "terminal-background",
            "terminal-cursor",
            "terminal-selection",
            "ansi-black",
            "ansi-red",
            "ansi-green",
            "ansi-yellow",
            "ansi-blue",
            "ansi-magenta",
            "ansi-cyan",
            "ansi-white",
            "ansi-bright-black",
            "ansi-bright-red",
            "ansi-bright-green",
            "ansi-bright-yellow",
            "ansi-bright-blue",
            "ansi-bright-magenta",
            "ansi-bright-cyan",
            "ansi-bright-white",
        ],
    )?;
    Ok(CASES[case])
}

pub(super) fn themes_theme(value: &Value<'_>) -> Result<api::themes::Theme, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::themes::Theme {
        id: fields.required("id", read::string)?,
        name_key: fields.required("name-key", read::string)?,
        appearance: fields.required("appearance", themes_appearance)?,
        colors: fields.list("colors", themes_theme_color)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn themes_theme_color(value: &Value<'_>) -> Result<api::themes::ThemeColor, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::themes::ThemeColor {
        role: fields.required("role", themes_color_role)?,
        color: fields.required("color", themes_color)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn tool_windows_cell_kind(
    value: &Value<'_>,
) -> Result<api::tool_windows::CellKind, Wrong> {
    const CASES: [api::tool_windows::CellKind; 4] = [
        api::tool_windows::CellKind::Text,
        api::tool_windows::CellKind::Number,
        api::tool_windows::CellKind::Check,
        api::tool_windows::CellKind::Icon,
    ];
    let case = read::enumeration(value, &["text", "number", "check", "icon"])?;
    Ok(CASES[case])
}

pub(super) fn tool_windows_content_kind(
    value: &Value<'_>,
) -> Result<api::tool_windows::ContentKind, Wrong> {
    let (case, payload) = read::variant(
        value,
        &[
            ("tree", false),
            ("list", false),
            ("text", false),
            ("table", true),
            ("form", false),
            ("native", true),
        ],
    )?;
    match case {
        0 => Ok(api::tool_windows::ContentKind::Tree),
        1 => Ok(api::tool_windows::ContentKind::List),
        2 => Ok(api::tool_windows::ContentKind::Text),
        3 => Ok(api::tool_windows::ContentKind::Table(read::within(
            read::payload(value, payload)?,
            "table",
            tool_windows_table_content,
        )?)),
        4 => Ok(api::tool_windows::ContentKind::Form),
        5 => Ok(api::tool_windows::ContentKind::Native(read::within(
            read::payload(value, payload)?,
            "native",
            tool_windows_native_content,
        )?)),
        _ => Err(read::no_case(value)),
    }
}

pub(super) fn tool_windows_dock(value: &Value<'_>) -> Result<api::tool_windows::Dock, Wrong> {
    const CASES: [api::tool_windows::Dock; 3] = [
        api::tool_windows::Dock::Left,
        api::tool_windows::Dock::Right,
        api::tool_windows::Dock::Bottom,
    ];
    let case = read::enumeration(value, &["left", "right", "bottom"])?;
    Ok(CASES[case])
}

pub(super) fn tool_windows_native_content(
    value: &Value<'_>,
) -> Result<api::tool_windows::NativeContent, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::tool_windows::NativeContent {
        key_context: fields.optional("key-context", read::string)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn tool_windows_table_column(
    value: &Value<'_>,
) -> Result<api::tool_windows::TableColumn, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::tool_windows::TableColumn {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        kind: fields.required("kind", tool_windows_cell_kind)?,
        width: fields.optional("width", read::u32)?,
        sortable: fields.flag("sortable")?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn tool_windows_table_content(
    value: &Value<'_>,
) -> Result<api::tool_windows::TableContent, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::tool_windows::TableContent {
        columns: fields.list("columns", tool_windows_table_column)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn tool_windows_tool_window(
    value: &Value<'_>,
) -> Result<api::tool_windows::ToolWindow, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::tool_windows::ToolWindow {
        id: fields.required("id", read::string)?,
        title_key: fields.required("title-key", read::string)?,
        location: fields.required("location", tool_windows_dock)?,
        icon: fields.optional("icon", icons_icon)?,
        toggle_command: fields.required("toggle-command", read::string)?,
        content: fields.required("content", tool_windows_content_kind)?,
        open_at_start: fields.flag("open-at-start")?,
        actions: fields.list("actions", tool_windows_window_action)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn tool_windows_window_action(
    value: &Value<'_>,
) -> Result<api::tool_windows::WindowAction, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::tool_windows::WindowAction {
        command: fields.required("command", read::string)?,
        icon: fields.required("icon", icons_icon)?,
    };
    fields.end()?;
    Ok(made)
}

pub(super) fn values_value_kind(value: &Value<'_>) -> Result<api::values::ValueKind, Wrong> {
    const CASES: [api::values::ValueKind; 5] = [
        api::values::ValueKind::Boolean,
        api::values::ValueKind::Integer,
        api::values::ValueKind::Number,
        api::values::ValueKind::Text,
        api::values::ValueKind::Texts,
    ];
    let case = read::enumeration(value, &["boolean", "integer", "number", "text", "texts"])?;
    Ok(CASES[case])
}

pub(super) fn vcs_vcs_provider(value: &Value<'_>) -> Result<api::vcs::VcsProvider, Wrong> {
    let mut fields: Fields<'_, '_> = read::table(value)?;
    let made = api::vcs::VcsProvider {
        id: fields.required("id", read::string)?,
        annotation_command: fields.optional("annotation-command", read::string)?,
        diff_command: fields.optional("diff-command", read::string)?,
        ignored: fields.list("ignored", read::string)?,
    };
    fields.end()?;
    Ok(made)
}
