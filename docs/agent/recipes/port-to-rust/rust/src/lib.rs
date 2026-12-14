use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

use api::{notifications, settings, texts::MessageArgument, values::Value};

struct Letters;

impl Plugin for Letters {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(command_run))
    }
}

webcyclone_plugin_sdk::export!(Letters);

async fn command_run(command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    if command != "acme.letters.count" {
        return Err(webcyclone_plugin_sdk::error(
            "acme.letters.unknown-command",
            format!("the plugin has no code for the command {command}"),
            "handle the command in src/main.ts",
        ));
    }
    let word = match settings::get("acme.letters.word")? {
        Value::Text(word) => word,
        _ => String::new(),
    };
    // `word.length` of TypeScript counts units of UTF-16, not bytes nor characters.
    let count = word.encode_utf16().count();
    notifications::show(
        "acme.letters.counted",
        &[
            MessageArgument { name: "word".into(), value: word },
            MessageArgument { name: "count".into(), value: count.to_string() },
        ],
    )
}
