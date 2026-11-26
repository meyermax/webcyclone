//! Which language a file is written in (ED-1), by its extension. From `prototype/stage0`.

use std::path::Path;

mod assist;
mod completion;
mod popup;
mod tools;
mod windows;

pub use assist::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    FIND_USAGES, FORMAT_ON_SAVE, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, GO_TO_TYPE_DECLARATION,
    NEXT_ERROR, OPTIMIZE_IMPORTS, PARAMETER_INFO, PREVIOUS_ERROR, QUICK_DOCUMENTATION, REFORMAT,
    RENAME, SHOW_ERROR_DESCRIPTION, SHOW_INTENTIONS, SHOW_USAGES, SIGNATURE_ID, assist, keys,
    of as assist_of,
};
pub(crate) use assist::{add_commands, contributions, is_command};
pub(crate) use tools::save;
pub use tools::{NOTE_ID, PICK_ID, RENAME_ID};
pub use windows::{FIND_WINDOW, PROBLEMS_WINDOW, TOGGLE_FIND, TOGGLE_PROBLEMS, connect_language};

/// No highlighting.
const PLAIN_TEXT: &str = "text";

/// The name of the language in gpui-kit. JSX has none of its own: the grammar of JavaScript reads it.
pub(crate) fn language_of(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|extension| extension.to_str());
    match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs" | "jsx") => "javascript",
        Some("json" | "jsonc") => "json",
        Some("css") => "css",
        Some("scss") => "scss",
        Some("html" | "htm") => "html",
        Some("md" | "markdown") => "markdown",
        _ => PLAIN_TEXT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ed1_the_language_follows_from_the_extension() {
        for (path, language) in [
            ("src/app.ts", "typescript"),
            ("src/App.tsx", "tsx"),
            ("index.js", "javascript"),
            ("Button.jsx", "javascript"),
            ("package.json", "json"),
            ("styles/main.css", "css"),
            ("styles/theme.scss", "scss"),
            ("public/index.html", "html"),
            ("README.md", "markdown"),
            ("LEGACY.TS", "typescript"),
            ("Makefile", PLAIN_TEXT),
            ("photo.png", PLAIN_TEXT),
            (".gitignore", PLAIN_TEXT),
        ] {
            assert_eq!(language_of(Path::new(path)), language, "{path}");
        }
    }
}
