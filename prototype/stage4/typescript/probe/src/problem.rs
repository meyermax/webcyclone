//! An error of a plugin's source with its place: what `api-error` of the contract can carry (AG-6).

use crate::position::{self, Position};

#[derive(Clone, Debug)]
pub struct Problem {
    /// `<area>.<reason>`, as `api-error.code`.
    pub code: &'static str,
    /// The file, relative to the folder of the plugin.
    pub file: String,
    pub position: Position,
    pub message: String,
    pub fix: String,
}

impl Problem {
    pub fn at(
        file: &str,
        source: &str,
        code: &'static str,
        offset: u32,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            file: file.to_owned(),
            position: position::of_offset(source, offset as usize),
            message: message.into(),
            fix: fix.into(),
        }
    }

    /// The fields of `api-error` (`crates/plugin_api/wit/errors.wit`).
    pub fn api_error(&self, plugin: &str) -> [(&'static str, String); 5] {
        [
            ("code", self.code.to_owned()),
            ("place", format!("plugin {plugin}, file {}:{}", self.file, self.position)),
            ("message", self.message.clone()),
            ("expected", expected(self.code).to_owned()),
            ("fix", self.fix.clone()),
        ]
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: [{}] {}", self.file, self.position, self.code, self.message)?;
        if !self.fix.is_empty() {
            write!(f, " — fix: {}", self.fix)?;
        }
        Ok(())
    }
}

fn expected(code: &str) -> &'static str {
    match code {
        "typescript.syntax" => "TypeScript that parses",
        "plugin.unsupported-syntax" => "TypeScript whose types can be erased (`erasableSyntaxOnly`)",
        "plugin.npm-import" => "an import of a file of the plugin or of `webcyclone:plugin`",
        "plugin.missing-file" => "a file of the plugin that exists",
        "plugin.outside" => "a file inside the folder of the plugin",
        "plugin.exception" => "a handler that returns or rejects with an error",
        _ => "",
    }
}
