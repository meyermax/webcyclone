//! The languages of documents (`documents.wit`).

use std::path::Path;

use crate::api::languages::Language;

/// All of them.
pub const LANGUAGES: [&str; 11] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
    "json",
    "jsonc",
    "css",
    "scss",
    "html",
    "markdown",
    PLAIN_TEXT,
];

/// Everything else.
pub(crate) const PLAIN_TEXT: &str = "plaintext";

/// Files whose extension is `json` and whose text has comments.
const JSON_WITH_COMMENTS: [&str; 2] = ["tsconfig", "jsconfig"];

/// The language of a file by its name among the ones of plugins (`languages.language`): its whole name first,
/// then its extension. A plugin cannot take what a built-in language has (`languages.taken`).
pub(crate) fn language_of_plugins<'a>(
    path: &str,
    languages: impl IntoIterator<Item = &'a Language> + Clone,
) -> Option<&'a str> {
    let path = Path::new(path);
    let name = path.file_name()?.to_str()?;
    let by_name = languages
        .clone()
        .into_iter()
        .find(|language| language.file_names.iter().any(|own| own == name));
    let extension = path.extension().and_then(std::ffi::OsStr::to_str);
    let extension = extension.map(str::to_ascii_lowercase);
    let by_extension = || {
        let extension = extension.as_deref()?;
        let mut languages = languages.into_iter();
        languages.find(|language| language.extensions.iter().any(|own| own == extension))
    };
    by_name
        .or_else(by_extension)
        .map(|language| language.id.as_str())
}

/// The language a file is written in, by its name, among the built-in ones: [`Registry::language_of`] knows
/// the ones of plugins too.
///
/// [`Registry::language_of`]: crate::Registry::language_of
pub fn language_of(path: &str) -> &'static str {
    let path = Path::new(path);
    let lower = |part: Option<&std::ffi::OsStr>| {
        let part = part.and_then(std::ffi::OsStr::to_str);
        part.map(str::to_ascii_lowercase)
    };
    match lower(path.extension()).as_deref() {
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "typescriptreact",
        Some("js" | "mjs" | "cjs") => "javascript",
        Some("jsx") => "javascriptreact",
        Some("json") => {
            let name = lower(path.file_stem()).unwrap_or_default();
            let is = |stem: &str| name == stem || name.starts_with(&format!("{stem}."));
            if JSON_WITH_COMMENTS.into_iter().any(is) {
                "jsonc"
            } else {
                "json"
            }
        }
        Some("jsonc") => "jsonc",
        Some("css") => "css",
        Some("scss") => "scss",
        Some("html" | "htm") => "html",
        Some("md" | "markdown") => "markdown",
        _ => PLAIN_TEXT,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const FILES: [(&str, &str); 21] = [
        ("src/app.ts", "typescript"),
        ("a.mts", "typescript"),
        ("a.cts", "typescript"),
        ("src/App.tsx", "typescriptreact"),
        ("index.js", "javascript"),
        ("index.mjs", "javascript"),
        ("Button.jsx", "javascriptreact"),
        ("package.json", "json"),
        ("tsconfig.json", "jsonc"),
        ("tsconfig.build.json", "jsonc"),
        ("tsconfigs.json", "json"),
        ("a.jsonc", "jsonc"),
        ("styles/main.css", "css"),
        ("styles/theme.scss", "scss"),
        ("public/index.html", "html"),
        ("README.md", "markdown"),
        ("/lib/LEGACY.TS", "typescript"),
        ("Makefile", "plaintext"),
        (".gitignore", "plaintext"),
        ("каталог/файл.tsx", "typescriptreact"),
        ("", "plaintext"),
    ];

    #[test]
    fn pl6_the_language_follows_from_the_name_of_the_file() {
        for (path, language) in FILES {
            assert_eq!(language_of(path), language, "{path}");
        }
    }

    #[test]
    fn pl6_the_languages_are_the_ones_of_the_contract() {
        let found: BTreeSet<_> = FILES.iter().map(|(_, language)| *language).collect();
        assert_eq!(found, LANGUAGES.into_iter().collect());
        let wit = include_str!("../../plugin_api/wit/documents.wit");
        for language in LANGUAGES {
            assert!(wit.contains(&format!("`{language}`")), "{language}");
        }
    }
}
