//! The command that writes a code style into the settings of the project (L46, LG-104, docs/decisions/0209). Whoever has read
//! the style of another program, as the plugin of the linters reads the rules of ESLint, runs it: a plugin writes no settings
//! itself. The others who work on the project have the style with it.

use webcyclone_core::{
    SettingsLayer, SettingsStore,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        values::ValueKind,
    },
};

pub const TAKE: &str = "editor.take-code-style";
/// Whose style it is; required, so that only a program runs the command.
const FROM: &str = "from";

/// The parameters with their settings.
const SETTINGS: [(&str, &str, ValueKind); 4] = [
    ("indent-size", "editor.indent-size", ValueKind::Integer),
    (
        "indent-with-tabs",
        "editor.indent-with-tabs",
        ValueKind::Boolean,
    ),
    ("quotes", "lsp.quotes", ValueKind::Text),
    ("semicolons", "lsp.semicolons", ValueKind::Text),
];

pub(super) fn contribution() -> Contribution {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let of_the_settings = SETTINGS.map(|(name, _, kind)| parameter(name, kind, false));
    let mut parameters = vec![parameter(FROM, ValueKind::Text, true)];
    parameters.extend(of_the_settings);
    Command {
        id: TAKE.into(),
        title_key: "editor.commands.take_code_style".into(),
        condition: None,
        parameters,
    }
    .into()
}

/// What is not said stays as it is.
pub(super) async fn take(settings: &SettingsStore, args: &[Argument]) -> Result<(), ApiError> {
    for (name, key, _) in SETTINGS {
        if let Some(said) = args.iter().find(|argument| argument.name == name) {
            let written = settings.set(SettingsLayer::Project, key, said.value.clone())?;
            written.await?;
        }
    }
    Ok(())
}
