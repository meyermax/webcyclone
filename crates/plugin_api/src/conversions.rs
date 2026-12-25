//! Short ways to build and to read the generated types.

use std::{error::Error, fmt};

use crate::{
    background::BackgroundTask,
    code_insight::Hierarchy,
    commands::{Argument, Command},
    decorations::DecorationSource,
    dialogs::{Confirmation, TextPrompt},
    downloads::Download,
    errors::{ApiError, SourcePlace},
    keymap::KeyBinding,
    language_servers::LanguageServer,
    languages::{Feature, Language, LanguageProvider, Location, Target},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, FilePermissions, Permissions},
    menus::MenuItem,
    native_views::EditorView,
    notifications::Notification,
    pick_lists::PickList,
    processes::{EnvironmentVariable, Process, ProcessCommand},
    search::SearchSource,
    settings::Setting,
    status_bar::StatusItem,
    terminals::TerminalProvider,
    text::{Position, Range, TextEdit},
    texts::{Label, Message, MessageArgument},
    themes::{Color, Theme},
    tool_windows::{ListItem, ToolWindow, TreeNode},
    values::{Value, ValueKind},
    vcs::VcsProvider,
};

impl ApiError {
    /// An error without a place in the files of a plugin.
    pub fn new(
        code: impl Into<String>,
        place: impl Into<String>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            place: place.into(),
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
            source: None,
        }
    }

    /// The same error at a place in the files of a plugin.
    pub fn at(self, source: SourcePlace) -> Self {
        Self {
            source: Some(source),
            ..self
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            code,
            place,
            message,
            expected,
            fix,
            source,
        } = self;
        write!(f, "{code}: {place}: ")?;
        if let Some(source) = source {
            write!(f, "{source}: ")?;
        }
        write!(f, "{message}; expected: {expected}; fix: {fix}")
    }
}

impl SourcePlace {
    pub fn new(path: impl Into<String>, position: Position) -> Self {
        Self {
            path: path.into(),
            position,
        }
    }
}

impl fmt::Display for SourcePlace {
    /// As a person counts: `src/main.ts:12:5`, the line and the column from one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Position { line, character } = self.position;
        write!(f, "{}:{}:{}", self.path, line + 1, character + 1)
    }
}

impl Error for ApiError {}

impl Value {
    pub fn kind(&self) -> ValueKind {
        match self {
            Self::Boolean(_) => ValueKind::Boolean,
            Self::Integer(_) => ValueKind::Integer,
            Self::Number(_) => ValueKind::Number,
            Self::Text(_) => ValueKind::Text,
            Self::Texts(_) => ValueKind::Texts,
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Vec<String>> for Value {
    fn from(value: Vec<String>) -> Self {
        Self::Texts(value)
    }
}

impl fmt::Display for ValueKind {
    /// The name the kind has in the WIT files.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Text => "text",
            Self::Texts => "texts",
        })
    }
}

impl Argument {
    pub fn new(name: impl Into<String>, value: impl Into<Value>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

impl Color {
    /// An opaque color: `Color::rgb(0x1e1f22)`.
    pub const fn rgb(rgb: u32) -> Self {
        Self::rgba(rgb << 8 | 0xff)
    }

    /// `Color::rgba(0x1e1f2280)`.
    pub const fn rgba(rgba: u32) -> Self {
        let [red, green, blue, alpha] = rgba.to_be_bytes();
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

impl Position {
    pub const fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// `3:14`, both from zero as in the API.
impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.character)
    }
}

impl Range {
    pub const fn new(start: Position, end: Position) -> Self {
        Self { start, end }
    }

    /// Nothing but a place.
    pub const fn at(position: Position) -> Self {
        Self::new(position, position)
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.start, self.end)
    }
}

impl TextEdit {
    pub fn new(range: Range, new_text: impl Into<String>) -> Self {
        Self {
            range,
            new_text: new_text.into(),
        }
    }
}

impl Location {
    /// The arguments with which the command `editor.open-file` opens the file at this place.
    pub fn open_arguments(&self) -> Vec<Argument> {
        let Range { start, end } = self.range;
        let mut arguments = vec![
            Argument::new("path", self.path.clone()),
            Argument::new("line", i64::from(start.line)),
            Argument::new("character", i64::from(start.character)),
        ];
        if start != end {
            arguments.push(Argument::new("end-line", i64::from(end.line)));
            arguments.push(Argument::new("end-character", i64::from(end.character)));
        }
        arguments
    }
}

impl Hierarchy {
    /// What a provider must have to be asked.
    pub const fn feature(self) -> Feature {
        match self {
            Self::Calls => Feature::CallHierarchy,
            Self::Types => Feature::TypeHierarchy,
        }
    }
}

impl Target {
    /// What a provider must have to be asked.
    pub const fn feature(self) -> Feature {
        match self {
            Self::Declaration => Feature::Declaration,
            Self::Implementation => Feature::Implementation,
            Self::TypeDefinition => Feature::TypeDefinition,
            Self::Usages => Feature::Usages,
        }
    }
}

impl Message {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            arguments: Vec::new(),
        }
    }

    /// With `value` in the place of `%{name}`.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.arguments.push(MessageArgument {
            name: name.into(),
            value: value.into(),
        });
        self
    }
}

impl From<&str> for Label {
    /// Data.
    fn from(data: &str) -> Self {
        Self::Data(data.into())
    }
}

impl From<String> for Label {
    /// Data.
    fn from(data: String) -> Self {
        Self::Data(data)
    }
}

impl From<Message> for Label {
    fn from(message: Message) -> Self {
        Self::Message(message)
    }
}

impl TreeNode {
    /// A node without children and with nothing but a label: data or a text of the resources.
    pub fn new(id: impl Into<String>, label: impl Into<Label>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            matches: Vec::new(),
            detail: None,
            icon: None,
            expandable: false,
            expanded: false,
            busy: false,
            path: None,
            check: None,
        }
    }
}

impl ListItem {
    /// An item with nothing but a label: data or a text of the resources.
    pub fn new(id: impl Into<String>, label: impl Into<Label>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            matches: Vec::new(),
            detail: None,
            icon: None,
            check: None,
        }
    }
}

impl ProcessCommand {
    /// A program with its arguments, in the root of the project, with the environment of the application,
    /// without a pseudoterminal.
    pub fn new(
        program: impl Into<String>,
        arguments: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            arguments: arguments.into_iter().map(Into::into).collect(),
            directory: None,
            environment: Vec::new(),
            argv0: None,
            terminal: None,
        }
    }
}

impl EnvironmentVariable {
    /// Sets the variable.
    pub fn set(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: Some(value.into()),
        }
    }

    /// Removes the variable.
    pub fn remove(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: None,
        }
    }
}

impl Default for Permissions {
    /// Nothing.
    fn default() -> Self {
        Self {
            files: FilePermissions {
                read: Vec::new(),
                write: Vec::new(),
            },
            network: Vec::new(),
            processes: Vec::new(),
            clipboard: Vec::new(),
            secrets: false,
            commands: Vec::new(),
        }
    }
}

/// `Contribution::Command(command)` is `command.into()`, and so on.
macro_rules! contributions {
    ($($contribution:ident),* $(,)?) => {
        $(
            impl From<$contribution> for Contribution {
                fn from(contribution: $contribution) -> Self {
                    Self::$contribution(contribution)
                }
            }
        )*
    };
}

contributions!(
    Command,
    KeyBinding,
    Setting,
    ToolWindow,
    Theme,
    MenuItem,
    DocumentListener,
    ProjectListener,
    LanguageProvider,
    SearchSource,
    StatusItem,
    Notification,
    BackgroundTask,
    Process,
    Download,
    EditorView,
    VcsProvider,
    PickList,
    TextPrompt,
    TerminalProvider,
    Confirmation,
    Language,
    LanguageServer,
    DecorationSource,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag6_an_error_says_its_code_place_expectation_and_fix() {
        let error = ApiError::new(
            "area.reason",
            "plugin a",
            "it broke",
            "a whole one",
            "glue it",
        );
        assert_eq!(
            error.to_string(),
            "area.reason: plugin a: it broke; expected: a whole one; fix: glue it"
        );
    }

    /// AG-6: the place in the source of a plugin is a structure, which a person reads counted from one.
    #[test]
    fn ag6_an_error_in_the_source_of_a_plugin_says_where_as_a_person_counts() {
        let place = SourcePlace::new("src/main.ts", Position::new(11, 53));
        let error = ApiError::new(
            "plugin.exception",
            "plugin acme.hello",
            "boom",
            "no exception",
            "fix it",
        )
        .at(place.clone());
        assert_eq!(error.source, Some(place));
        assert_eq!(
            error.to_string(),
            "plugin.exception: plugin acme.hello: src/main.ts:12:54: boom; expected: no exception; fix: fix it"
        );
    }

    /// PL-9, QA-4: a node says data or a text of the resources; plain strings are data.
    #[test]
    fn pl9_a_label_is_data_unless_it_is_a_message() {
        assert_eq!(TreeNode::new("a", "a.ts").label, Label::Data("a.ts".into()));
        let note = ListItem::new("empty", Message::new("tree.empty"));
        assert_eq!(note.label, Label::Message(Message::new("tree.empty")));
        assert_eq!((note.check, TreeNode::new("a", "a").check), (None, None));
    }

    #[test]
    fn ar2_a_value_knows_its_kind_and_the_kind_has_the_name_from_the_wit_files() {
        let kinds = [
            (Value::from(true), "boolean"),
            (Value::from(1), "integer"),
            (Value::from(1.5), "number"),
            (Value::from("a"), "text"),
            (Value::from("a".to_owned()), "text"),
            (Value::from(vec!["a".to_owned()]), "texts"),
        ];
        for (value, kind) in kinds {
            assert_eq!(value.kind().to_string(), kind);
        }
    }

    #[test]
    fn ui5_a_color_is_read_from_its_usual_hexadecimal_form() {
        let color = Color::rgba(0x01020304);
        assert_eq!(
            (color.red, color.green, color.blue, color.alpha),
            (1, 2, 3, 4)
        );
        assert_eq!(Color::rgb(0xffe080), Color::rgba(0xffe080ff));
    }

    /// The names of the arguments are the ones in `commands.wit`.
    #[test]
    fn nav3_a_location_becomes_the_arguments_that_open_it() {
        let mut location = Location {
            path: "src/a.ts".into(),
            range: Range::new(Position::new(3, 14), Position::new(4, 0)),
        };
        let named = |location: &Location| {
            let arguments = location.open_arguments().into_iter();
            arguments
                .map(|argument| (argument.name, argument.value))
                .collect::<Vec<_>>()
        };
        let expected = [
            ("path", Value::from("src/a.ts")),
            ("line", Value::from(3)),
            ("character", Value::from(14)),
            ("end-line", Value::from(4)),
            ("end-character", Value::from(0)),
        ];
        let expected = expected.map(|(name, value)| (name.to_owned(), value));
        assert_eq!(named(&location), expected);
        location.range = Range::at(location.range.start);
        assert_eq!(named(&location), expected[..3]);

        let commands = include_str!("../wit/commands.wit");
        for (name, _) in &expected {
            assert!(commands.contains(&format!("`{name}")), "{name}");
        }
    }

    #[test]
    fn nav3_every_target_has_a_feature_of_its_own() {
        let targets = [
            (Target::Declaration, Feature::Declaration),
            (Target::Implementation, Feature::Implementation),
            (Target::TypeDefinition, Feature::TypeDefinition),
            (Target::Usages, Feature::Usages),
        ];
        for (target, feature) in targets {
            assert_eq!(target.feature(), feature);
        }
    }
}
