//! Maps file paths to highlighter language names (ED-1).
//!
//! The names are the ones gpui-component 0.11.0 registers in its
//! `highlighter::Language` enum. JSX has no language of its own there: the
//! JavaScript grammar parses it. SCSS is an alias of the CSS grammar.

use std::path::Path;

/// Language used when the extension is unknown: plain text, no highlighting.
pub const PLAIN_TEXT: &str = "text";

/// Returns the highlighter language name for `path`, by file extension.
pub fn language_for_path(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);

    match extension.as_deref() {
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
    fn ed_1_maps_every_required_language() {
        let cases = [
            ("src/app.ts", "typescript"),
            ("src/App.tsx", "tsx"),
            ("index.js", "javascript"),
            ("Button.jsx", "javascript"),
            ("package.json", "json"),
            ("styles/main.css", "css"),
            ("styles/theme.scss", "scss"),
            ("public/index.html", "html"),
            ("README.md", "markdown"),
        ];
        for (path, expected) in cases {
            assert_eq!(language_for_path(Path::new(path)), expected, "{path}");
        }
    }

    #[test]
    fn ed_1_extension_match_ignores_case() {
        assert_eq!(language_for_path(Path::new("LEGACY.TS")), "typescript");
    }

    #[test]
    fn ed_1_unknown_or_missing_extension_is_plain_text() {
        assert_eq!(language_for_path(Path::new("Makefile")), PLAIN_TEXT);
        assert_eq!(language_for_path(Path::new("photo.png")), PLAIN_TEXT);
        assert_eq!(language_for_path(Path::new(".gitignore")), PLAIN_TEXT);
    }
}
