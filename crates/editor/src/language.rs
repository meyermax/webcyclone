//! Which language a file is written in (ED-1), by its extension. From `prototype/stage0`.

use std::path::Path;

mod assist;
mod completion;
mod popup;

pub use assist::{
    Assist, COMPLETE, COMPLETE_WHILE_TYPING, COMPLETION_DOCUMENTATION_ID, COMPLETION_LIST_ID,
    PARAMETER_INFO, QUICK_DOCUMENTATION, SIGNATURE_ID, assist, keys, of as assist_of,
};
pub(crate) use assist::{add_commands, contributions, is_command};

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
