//! `plugin.toml` (PL-2): the record `manifest` of the contract in TOML, plus what only a third-party plugin
//! has — the implementation, explicit activation events and permissions.
//!
//! The rule of the mapping, so that it can be generated from WIT (AR-2) instead of written by hand as here:
//!
//! - a field of a record is a key with the name WIT gives it: `name-key`, `toggle-command`;
//! - a case of `contribution` is an array of tables with the name of the case: `[[command]]`, `[[tool-window]]`;
//! - an `enum` and a case of a `variant` without payload are a string: `location = "bottom"`;
//! - a case with payload is a table with one key, the case: `icon = { action = "run" }`;
//! - an `option` is a key that may be absent, a `list` may be absent too and is then empty;
//! - a `value` is the TOML value of its kind: a string is `text`, an integer `integer`, and so on.
//!
//! Unknown keys are errors: a typo must not silently drop a permission or a contribution.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use toml::Spanned;
use webcyclone_plugin_api::{
    commands::{Command, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    languages::{Feature, LanguageProvider},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    notifications::{Notification, NotificationAction},
    pick_lists::PickList,
    processes::Process,
    search::{SearchKind, SearchSource},
    settings::{Setting, SettingChoice},
    status_bar::{Side, StatusItem},
    tool_windows::{ContentKind, Location, ToolWindow, WindowAction},
    values::{Value, ValueKind},
};

use crate::{activation::Activation, error, permissions::Requested};

/// The name of the manifest in the folder of a plugin.
pub const MANIFEST: &str = "plugin.toml";
/// The folder of the string resources: one TOML file a language, `en.toml` is required.
pub const STRINGS: &str = "strings";
/// Bigger files are refused before they are parsed: a manifest is a page, not a database.
pub const MAX_FILE: u64 = 1024 * 1024;

/// What runs when the plugin is woken (PL-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Implementation {
    /// TypeScript in the sandbox (PL-17).
    Ts,
    /// A Rust component (stage 6). Refused by stage 4.
    Rust,
}

/// A parsed `plugin.toml`.
#[derive(Clone, Debug)]
pub struct PluginToml {
    /// The record of the contract: the registry takes it as it is.
    pub manifest: Manifest,
    /// Absent: a plugin without code, such as themes or key bindings. It is never woken.
    pub implementation: Option<Implementation>,
    /// The entry file, relative to the folder: `src/main.ts` unless the manifest says otherwise.
    pub main: Option<String>,
    /// The events the manifest names on top of the ones its contributions give (see [`crate::activation`]).
    pub activation: Vec<Activation>,
    pub permissions: Requested,
    /// Where each contribution is in the file, to point an error of the registry at its line.
    pub places: Vec<ContributionPlace>,
}

/// A contribution and its line in `plugin.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContributionPlace {
    /// The case of `contribution`: `command`.
    pub case: &'static str,
    /// Its own id, if it has one.
    pub id: Option<String>,
    pub line: usize,
}

impl PluginToml {
    /// The line in `plugin.toml` of the contribution that an error of the registry names in its place
    /// (`plugin acme.todo, command acme.todo.toggle`).
    pub fn line_of(&self, error: &ApiError) -> Option<usize> {
        self.places
            .iter()
            .find(|place| place.id.as_deref().is_some_and(|id| error.place.ends_with(&format!(" {id}"))))
            .map(|place| place.line)
    }
}

/// Reads the folder of a plugin: `plugin.toml` and `strings/*.toml`. Reads the disk: not for the thread that
/// draws (AR-4).
pub fn read_folder(folder: &Path) -> Result<PluginToml, ApiError> {
    let manifest = folder.join(MANIFEST);
    let text = read_text(&manifest)?;
    let strings = read_strings(&folder.join(STRINGS))?;
    let parsed = parse(&text, strings, &manifest.display().to_string())?;
    if let Some(main) = &parsed.main {
        let file = folder.join(main);
        if !file.is_file() {
            return Err(error(
                "manifest.missing-main",
                format!("{}, main", manifest.display()),
                format!("there is no file {}", file.display()),
                "the entry file of the plugin inside its folder",
                format!("create {main} or name the entry file in `main`"),
            ));
        }
    }
    Ok(parsed)
}

fn read_text(file: &Path) -> Result<String, ApiError> {
    let place = file.display().to_string();
    let metadata = fs::metadata(file).map_err(|reason| {
        error(
            "manifest.unreadable",
            &place,
            format!("the file cannot be read: {reason}"),
            "a file the user can read",
            "create the file or check its permissions",
        )
    })?;
    if metadata.len() > MAX_FILE {
        return Err(error(
            "manifest.too-big",
            &place,
            format!("the file has {} bytes", metadata.len()),
            format!("at most {MAX_FILE} bytes"),
            "keep only the manifest or the texts in the file",
        ));
    }
    let bytes = fs::read(file).map_err(|reason| {
        error("manifest.unreadable", &place, format!("the file cannot be read: {reason}"), "a file the user can read", "check the file")
    })?;
    String::from_utf8(bytes).map_err(|_| {
        error("manifest.not-utf8", &place, "the file is not UTF-8", "a text in UTF-8", "save the file as UTF-8")
    })
}

/// `strings/en.toml`, `strings/pt-BR.toml`: the name of a file is its language.
fn read_strings(folder: &Path) -> Result<Vec<StringResource>, ApiError> {
    let mut strings = Vec::new();
    let Ok(entries) = fs::read_dir(folder) else {
        return Ok(strings);
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    files.sort();
    for file in files {
        let (Some(stem), Some("toml")) = (
            file.file_stem().and_then(|stem| stem.to_str()),
            file.extension().and_then(|extension| extension.to_str()),
        ) else {
            continue;
        };
        if !is_locale(stem) {
            return Err(error(
                "manifest.invalid-locale",
                file.display().to_string(),
                format!("`{stem}` is not a language"),
                "a language tag such as `en`, `ru` or `pt-BR`",
                "rename the file after the language of its texts",
            ));
        }
        strings.push(StringResource {
            locale: stem.to_owned(),
            toml: read_text(&file)?,
        });
    }
    Ok(strings)
}

fn is_locale(text: &str) -> bool {
    let mut parts = text.split('-');
    let language = parts.next().unwrap_or_default();
    let language_ok = (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_lowercase());
    language_ok && parts.all(|part| (2..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Parses the text of `plugin.toml`. `file` names the file in errors.
pub fn parse(text: &str, strings: Vec<StringResource>, file: &str) -> Result<PluginToml, ApiError> {
    let lines = Lines::new(text);
    let raw: RawManifest = toml::from_str(text).map_err(|failure| from_toml(&failure, file, &lines))?;
    let at = |span: Range<usize>| format!("{file}, line {}", lines.line(span.start));
    // In the order of the file, whatever the case: the order of tool windows and status items is the one
    // the author wrote.
    let mut in_file: Vec<(usize, ContributionPlace, Contribution)> = Vec::new();
    macro_rules! each {
        ($field:ident, $case:literal, $id:expr, $convert:expr) => {
            for item in raw.$field {
                let span = item.span();
                let value = item.into_inner();
                let place = ContributionPlace { case: $case, id: $id(&value), line: lines.line(span.start) };
                let contribution = $convert(value, at(span.clone()))?;
                in_file.push((span.start, place, contribution));
            }
        };
    }
    each!(command, "command", |c: &RawCommand| Some(c.id.clone()), |c: RawCommand, _| Ok::<_, ApiError>(Contribution::Command(c.into())));
    each!(key_binding, "key-binding", |_: &RawKeyBinding| None::<String>, |b: RawKeyBinding, _| Ok::<_, ApiError>(Contribution::KeyBinding(b.into())));
    each!(setting, "setting", |s: &RawSetting| Some(s.key.clone()), |s: RawSetting, place| s.convert(place).map(Contribution::Setting));
    each!(tool_window, "tool-window", |w: &RawToolWindow| Some(w.id.clone()), |w: RawToolWindow, _| Ok::<_, ApiError>(Contribution::ToolWindow(w.into())));
    each!(menu_item, "menu-item", |_: &RawMenuItem| None::<String>, |m: RawMenuItem, _| Ok::<_, ApiError>(Contribution::MenuItem(m.into())));
    each!(document_listener, "document-listener", |_: &RawDocumentListener| None::<String>, |l: RawDocumentListener, _| Ok::<_, ApiError>(Contribution::DocumentListener(DocumentListener { languages: l.languages })));
    each!(project_listener, "project-listener", |_: &RawProjectListener| None::<String>, |l: RawProjectListener, _| Ok::<_, ApiError>(Contribution::ProjectListener(ProjectListener { file_changes: l.file_changes })));
    each!(language_provider, "language-provider", |p: &RawLanguageProvider| Some(p.id.clone()), |p: RawLanguageProvider, _| Ok::<_, ApiError>(Contribution::LanguageProvider(p.into())));
    each!(search_source, "search-source", |s: &RawSearchSource| Some(s.id.clone()), |s: RawSearchSource, _| Ok::<_, ApiError>(Contribution::SearchSource(SearchSource { id: s.id, kind: s.kind.into() })));
    each!(status_item, "status-item", |s: &RawStatusItem| Some(s.id.clone()), |s: RawStatusItem, _| Ok::<_, ApiError>(Contribution::StatusItem(StatusItem { id: s.id, side: s.side.into(), order: s.order })));
    each!(notification, "notification", |n: &RawNotification| Some(n.id.clone()), |n: RawNotification, _| Ok::<_, ApiError>(Contribution::Notification(n.into())));
    each!(process, "process", |p: &RawProcess| Some(p.id.clone()), |p: RawProcess, _| Ok::<_, ApiError>(Contribution::Process(Process { id: p.id })));
    each!(pick_list, "pick-list", |p: &RawPickList| Some(p.id.clone()), |p: RawPickList, _| Ok::<_, ApiError>(Contribution::PickList(PickList { id: p.id, title_key: p.title_key, placeholder_key: p.placeholder_key })));

    in_file.sort_by_key(|(start, _, _)| *start);
    let (places, contributions): (Vec<_>, Vec<_>) =
        in_file.into_iter().map(|(_, place, contribution)| (place, contribution)).unzip();
    let implementation = raw.implementation.map(|value| (value.span(), value.into_inner()));
    if let Some((span, Implementation::Rust)) = &implementation {
        return Err(error(
            "manifest.unsupported-implementation",
            at(span.clone()),
            "the implementation `rust` comes with stage 6",
            "`ts`",
            "write the plugin in TypeScript: implementation = \"ts\"",
        ));
    }
    let implementation = implementation.map(|(_, implementation)| implementation);
    let main = match (implementation, raw.main) {
        (Some(_), Some(main)) => Some(relative(main, &at)?),
        (Some(_), None) => Some("src/main.ts".to_owned()),
        (None, Some(main)) => {
            return Err(error(
                "manifest.main-without-implementation",
                at(main.span()),
                "the plugin names an entry file but no implementation",
                "both `implementation` and `main`, or neither",
                "add implementation = \"ts\" or remove `main`",
            ));
        }
        (None, None) => None,
    };
    let activation = crate::activation::parse(&raw.activation, &at)?;
    if implementation.is_none() && !activation.is_empty() {
        return Err(error(
            "manifest.activation-without-implementation",
            at(raw.activation[0].span()),
            "a plugin without code is never woken",
            "no `activation` in a plugin without `implementation`",
            "remove `activation` or add the implementation",
        ));
    }
    let permissions = match raw.permissions {
        Some(permissions) => {
            let span = permissions.span();
            Requested::parse(permissions.into_inner(), &at(span))?
        }
        None => Requested::default(),
    };
    Ok(PluginToml {
        manifest: Manifest {
            id: raw.id,
            name_key: raw.name_key,
            version: raw.version,
            api_version: raw.api_version,
            contributions,
            strings,
        },
        implementation,
        main,
        activation,
        permissions,
        places,
    })
}

/// A path inside the folder of the plugin.
fn relative(path: Spanned<String>, at: &dyn Fn(Range<usize>) -> String) -> Result<String, ApiError> {
    let span = path.span();
    let path = path.into_inner();
    let bad = path.is_empty() || path.starts_with('/') || path.split('/').any(|name| name.is_empty() || name == "." || name == "..");
    if bad {
        return Err(error(
            "manifest.invalid-path",
            at(span),
            format!("`{path}` is not a path inside the folder of the plugin"),
            "names joined with `/`, without `.`, `..` and a leading `/`",
            "write the path from the folder of the plugin: src/main.ts",
        ));
    }
    Ok(path)
}

/// An error of the TOML reader, with the line and the column, and what to do (AG-6).
fn from_toml(failure: &toml::de::Error, file: &str, lines: &Lines) -> ApiError {
    let message = failure.message().trim().to_owned();
    let place = match failure.span() {
        Some(span) => {
            let (line, column) = lines.line_and_column(span.start);
            format!("{file}, line {line}, column {column}")
        }
        None => file.to_owned(),
    };
    let expected_part = message.split_once("expected ").map(|(_, rest)| rest.to_owned());
    let (code, expected, fix) = if message.starts_with("unknown field") {
        let expected = expected_part.unwrap_or_else(|| "a key of the contract".into());
        ("manifest.unknown-key", expected, "correct the name of the key; the names are the ones of the WIT records, such as `title-key`".to_owned())
    } else if message.starts_with("missing field") {
        let key = message.split('`').nth(1).unwrap_or("the key").to_owned();
        ("manifest.missing-key", format!("the key `{key}`"), format!("add `{key}` to this table"))
    } else if message.starts_with("invalid type") {
        ("manifest.wrong-type", expected_part.unwrap_or_default(), "write the value with the type the key has".to_owned())
    } else if message.starts_with("unknown variant") {
        ("manifest.unknown-value", expected_part.unwrap_or_default(), "use one of the values the contract names".to_owned())
    } else if message.starts_with("invalid value") {
        ("manifest.invalid-value", expected_part.unwrap_or_default(), "correct the value".to_owned())
    } else {
        ("manifest.syntax", "a TOML document".to_owned(), "correct the syntax at this place".to_owned())
    };
    error(code, place, message, expected, fix)
}

/// Lines and columns from byte offsets.
struct Lines {
    starts: Vec<usize>,
    text_len: usize,
}

impl Lines {
    fn new(text: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        Self { starts, text_len: text.len() }
    }

    /// From 1.
    fn line(&self, offset: usize) -> usize {
        self.line_and_column(offset).0
    }

    /// Both from 1; the column in bytes.
    fn line_and_column(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.text_len);
        let line = self.starts.partition_point(|&start| start <= offset);
        (line, offset - self.starts[line - 1] + 1)
    }
}

// The raw records: the same names as WIT, read with serde. In the product a generator writes these from
// `manifest.wit` (AR-2); here only the cases that third-party plugins may have, or might get, are written.

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawManifest {
    id: String,
    name_key: String,
    version: String,
    api_version: String,
    implementation: Option<Spanned<Implementation>>,
    main: Option<Spanned<String>>,
    #[serde(default)]
    activation: Vec<Spanned<String>>,
    permissions: Option<Spanned<crate::permissions::RawPermissions>>,
    #[serde(default)]
    command: Vec<Spanned<RawCommand>>,
    #[serde(default)]
    key_binding: Vec<Spanned<RawKeyBinding>>,
    #[serde(default)]
    setting: Vec<Spanned<RawSetting>>,
    #[serde(default)]
    tool_window: Vec<Spanned<RawToolWindow>>,
    #[serde(default)]
    menu_item: Vec<Spanned<RawMenuItem>>,
    #[serde(default)]
    document_listener: Vec<Spanned<RawDocumentListener>>,
    #[serde(default)]
    project_listener: Vec<Spanned<RawProjectListener>>,
    #[serde(default)]
    language_provider: Vec<Spanned<RawLanguageProvider>>,
    #[serde(default)]
    search_source: Vec<Spanned<RawSearchSource>>,
    #[serde(default)]
    status_item: Vec<Spanned<RawStatusItem>>,
    #[serde(default)]
    notification: Vec<Spanned<RawNotification>>,
    #[serde(default)]
    process: Vec<Spanned<RawProcess>>,
    #[serde(default)]
    pick_list: Vec<Spanned<RawPickList>>,
}

/// A WIT enum read from a string with its WIT name.
macro_rules! wit_enum {
    ($raw:ident => $target:ident { $($variant:ident),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        enum $raw { $($variant),* }

        impl From<$raw> for $target {
            fn from(value: $raw) -> Self {
                match value { $($raw::$variant => $target::$variant),* }
            }
        }
    };
}

wit_enum!(RawLocation => Location { Left, Right, Bottom });
wit_enum!(RawSide => Side { Left, Right });
wit_enum!(RawSearchKind => SearchKind { Files, Symbols, Actions, Text });
wit_enum!(RawValueKind => ValueKind { Boolean, Integer, Number, Text, Texts });
wit_enum!(RawPlatform => Platform { Macos, Windows, Linux });
wit_enum!(RawFeature => Feature {
    Completion, Hover, Signatures, Declaration, Implementation, TypeDefinition, Usages, Rename, CodeActions,
    Formatting, DocumentSymbols, LineMarks,
});
wit_enum!(RawActionIcon => ActionIcon {
    Project, Structure, Problems, Find, Search, Settings, Refresh, ExpandAll, CollapseAll, Previous, Next, Close,
    Run, Stop, Branch, Tag, Stash, Package, Script, Terminal, Commit, History,
});
type RawSeverityTarget = webcyclone_plugin_api::diagnostics::Severity;
wit_enum!(RawSeverity => RawSeverityTarget { Error, Warning, Information, Hint });

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawIcon {
    File(String),
    Directory,
    Severity(RawSeverity),
    Action(RawActionIcon),
}

impl From<RawIcon> for Icon {
    fn from(icon: RawIcon) -> Self {
        match icon {
            RawIcon::File(name) => Icon::File(name),
            RawIcon::Directory => Icon::Directory,
            RawIcon::Severity(severity) => Icon::Severity(severity.into()),
            RawIcon::Action(action) => Icon::Action(action.into()),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawCommand {
    id: String,
    title_key: String,
    condition: Option<String>,
    #[serde(default)]
    parameters: Vec<RawParameter>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawParameter {
    name: String,
    kind: RawValueKind,
    #[serde(default)]
    required: bool,
}

impl From<RawCommand> for Command {
    fn from(command: RawCommand) -> Self {
        let parameters = command.parameters.into_iter();
        Command {
            id: command.id,
            title_key: command.title_key,
            condition: command.condition,
            parameters: parameters
                .map(|parameter| Parameter { name: parameter.name, kind: parameter.kind.into(), required: parameter.required })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawKeyBinding {
    command: String,
    keys: String,
    #[serde(default)]
    platforms: Vec<RawPlatform>,
    context: Option<String>,
}

impl From<RawKeyBinding> for KeyBinding {
    fn from(binding: RawKeyBinding) -> Self {
        KeyBinding {
            command: binding.command,
            keys: binding.keys,
            platforms: binding.platforms.into_iter().map(Into::into).collect(),
            context: binding.context,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawSetting {
    key: String,
    kind: RawValueKind,
    default: toml::Value,
    description_key: String,
    #[serde(default)]
    choices: Vec<RawChoice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawChoice {
    value: toml::Value,
    title_key: String,
}

impl RawSetting {
    fn convert(self, place: String) -> Result<Setting, ApiError> {
        let kind: ValueKind = self.kind.into();
        let default = value(&self.default, &kind, &place, "default")?;
        let choices = self.choices.into_iter().map(|choice| {
            Ok(SettingChoice { value: value(&choice.value, &kind, &place, "choices")?, title_key: choice.title_key })
        });
        Ok(Setting {
            key: self.key,
            kind,
            default,
            description_key: self.description_key,
            choices: choices.collect::<Result<_, ApiError>>()?,
        })
    }
}

/// A TOML value as a `value` of the contract of this kind.
fn value(toml_value: &toml::Value, kind: &ValueKind, place: &str, key: &str) -> Result<Value, ApiError> {
    let converted = match (kind, toml_value) {
        (ValueKind::Boolean, toml::Value::Boolean(value)) => Some(Value::Boolean(*value)),
        (ValueKind::Integer, toml::Value::Integer(value)) => Some(Value::Integer(*value)),
        (ValueKind::Number, toml::Value::Float(value)) => Some(Value::Number(*value)),
        (ValueKind::Number, toml::Value::Integer(value)) => Some(Value::Number(*value as f64)),
        (ValueKind::Text, toml::Value::String(value)) => Some(Value::Text(value.clone())),
        (ValueKind::Texts, toml::Value::Array(values)) => values
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .map(Value::Texts),
        _ => None,
    };
    converted.ok_or_else(|| {
        error(
            "manifest.wrong-type",
            format!("{place}, {key}"),
            format!("`{toml_value}` is not of the kind {kind:?} of the setting"),
            format!("a value of the kind {kind:?}: a TOML boolean, integer, number, string or array of strings"),
            "change the value or the kind",
        )
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawToolWindow {
    id: String,
    title_key: String,
    location: RawLocation,
    icon: Option<RawIcon>,
    toggle_command: String,
    content: RawContent,
    #[serde(default)]
    open_at_start: bool,
    #[serde(default)]
    actions: Vec<RawWindowAction>,
}

/// `native` is not here: a third-party plugin does not draw (AR-5).
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawContent {
    Tree,
    List,
    Text,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawWindowAction {
    command: String,
    icon: RawIcon,
}

impl From<RawToolWindow> for ToolWindow {
    fn from(window: RawToolWindow) -> Self {
        ToolWindow {
            id: window.id,
            title_key: window.title_key,
            location: window.location.into(),
            icon: window.icon.map(Into::into),
            toggle_command: window.toggle_command,
            content: match window.content {
                RawContent::Tree => ContentKind::Tree,
                RawContent::List => ContentKind::List,
                RawContent::Text => ContentKind::Text,
            },
            open_at_start: window.open_at_start,
            actions: window
                .actions
                .into_iter()
                .map(|action| WindowAction { command: action.command, icon: action.icon.into() })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawMenuItem {
    command: String,
    menu: RawMenu,
    #[serde(default)]
    group: i32,
    #[serde(default)]
    order: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawMenu {
    Editor,
    ToolWindow(String),
}

impl From<RawMenuItem> for MenuItem {
    fn from(item: RawMenuItem) -> Self {
        MenuItem {
            command: item.command,
            menu: match item.menu {
                RawMenu::Editor => Menu::Editor,
                RawMenu::ToolWindow(window) => Menu::ToolWindow(window),
            },
            group: item.group,
            order: item.order,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawDocumentListener {
    #[serde(default)]
    languages: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawProjectListener {
    #[serde(default)]
    file_changes: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawLanguageProvider {
    id: String,
    languages: Vec<String>,
    features: Vec<RawFeature>,
    #[serde(default)]
    completion_triggers: Vec<String>,
    #[serde(default)]
    signature_triggers: Vec<String>,
}

impl From<RawLanguageProvider> for LanguageProvider {
    fn from(provider: RawLanguageProvider) -> Self {
        LanguageProvider {
            id: provider.id,
            languages: provider.languages,
            features: provider.features.into_iter().map(Into::into).collect(),
            completion_triggers: provider.completion_triggers,
            signature_triggers: provider.signature_triggers,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawSearchSource {
    id: String,
    kind: RawSearchKind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawStatusItem {
    id: String,
    side: RawSide,
    #[serde(default)]
    order: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawNotification {
    id: String,
    severity: RawSeverity,
    text_key: String,
    #[serde(default)]
    actions: Vec<RawNotificationAction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawNotificationAction {
    title_key: String,
    command: String,
}

impl From<RawNotification> for Notification {
    fn from(notification: RawNotification) -> Self {
        Notification {
            id: notification.id,
            severity: notification.severity.into(),
            text_key: notification.text_key,
            actions: notification
                .actions
                .into_iter()
                .map(|action| NotificationAction { title_key: action.title_key, command: action.command })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawProcess {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawPickList {
    id: String,
    title_key: String,
    placeholder_key: Option<String>,
}
