//! The languages of documents (`documents.wit`).

use std::path::Path;

use crate::{
    api::{errors::ApiError, languages::Language},
    error::ErrorCode,
};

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

/// The extensions of the built-in languages, in small letters.
pub const EXTENSIONS: [(&str, &[&str]); 10] = [
    ("typescript", &["ts", "mts", "cts"]),
    ("typescriptreact", &["tsx"]),
    ("javascript", &["js", "mjs", "cjs"]),
    ("javascriptreact", &["jsx"]),
    ("json", &["json"]),
    ("jsonc", &["jsonc"]),
    ("css", &["css"]),
    ("scss", &["scss"]),
    ("html", &["html", "htm"]),
    ("markdown", &["md", "markdown"]),
];

/// Everything else.
pub(crate) const PLAIN_TEXT: &str = "plaintext";

/// Files whose extension is `json` and whose text has comments: `tsconfig.json` and `tsconfig.build.json`.
const JSON_WITH_COMMENTS: [&str; 8] = [
    "tsconfig",
    "jsconfig",
    ".babelrc",
    ".eslintrc",
    ".mocharc",
    "api-extractor",
    "babel.config",
    "devcontainer",
];
/// The directory of the settings of VS Code, whose files have comments too.
const OF_VS_CODE: &str = ".vscode";

/// The language of a file by its name among the ones of plugins (`languages.language`): its whole name first,
/// then its extension. A plugin cannot take what a built-in language has (`languages.taken`).
pub fn language_of_plugins<'a>(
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

/// The files of the grammar of a language of a plugin are in the folder of the plugin, and are files
/// (PL-11, docs/decisions/0077). The registry checks the form of the paths only: it answers at once and reads no
/// disk (AR-4). The reader of `plugin.toml` asks this for every language with a grammar before it registers the
/// plugin, on its own thread. A symbolic link that leads out of the folder is not in it.
pub fn check_grammar_files(
    folder: &Path,
    plugin: &str,
    language: &Language,
) -> Result<(), ApiError> {
    let Some(grammar) = &language.grammar else {
        return Ok(());
    };
    let place = format!("plugin {plugin}, language {}", language.id);
    let not_there = |file: &str, why: String| {
        Err(ErrorCode::LanguagesInvalidGrammar.error(
            &place,
            format!("`{file}` is not a file in the folder of the plugin: {why}"),
            "the module of the grammar and its queries in the folder of the plugin",
            "build the grammar with the SDK into the folder, or correct the path in the manifest",
        ))
    };
    let root = match folder.canonicalize() {
        Ok(root) => root,
        Err(error) => return not_there(&grammar.module, format!("the folder: {error}")),
    };
    let files = [
        Some(&grammar.module),
        Some(&grammar.highlights),
        grammar.folds.as_ref(),
        grammar.structure.as_ref(),
        grammar.injections.as_ref(),
    ];
    for file in files.into_iter().flatten() {
        let real = match root.join(file).canonicalize() {
            Ok(real) => real,
            Err(error) => return not_there(file, error.to_string()),
        };
        if !real.starts_with(&root) {
            return not_there(file, "it leads out of the folder".to_owned());
        }
        if !real.is_file() {
            return not_there(file, "it is not a file".to_owned());
        }
    }
    Ok(())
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
    let extension = lower(path.extension()).unwrap_or_default();
    let mut known = EXTENSIONS.into_iter();
    let found = known.find(|(_, extensions)| extensions.contains(&extension.as_str()));
    match found {
        Some(("json", _)) => {
            let name = lower(path.file_stem()).unwrap_or_default();
            let is = |stem: &str| name == stem || name.starts_with(&format!("{stem}."));
            let directory = path.parent().and_then(Path::file_name);
            let is_of_vs_code = directory.is_some_and(|name| name == OF_VS_CODE);
            match is_of_vs_code || JSON_WITH_COMMENTS.into_iter().any(is) {
                true => "jsonc",
                false => "json",
            }
        }
        Some((language, _)) => language,
        None => PLAIN_TEXT,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const FILES: [(&str, &str); 24] = [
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
        (".eslintrc.json", "jsonc"),
        ("a/.vscode/settings.json", "jsonc"),
        ("vscode/settings.json", "json"),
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

    /// PL-11: the module and the queries of a grammar are files in the folder of the plugin; a missing one, a
    /// directory and a link out of the folder are refused with the file named.
    #[test]
    fn pl11_the_files_of_a_grammar_are_in_the_folder_of_the_plugin() {
        use crate::api::languages::Grammar;

        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::create_dir_all(root.join("grammar/queries")).unwrap();
        std::fs::write(root.join("grammar/toml.wasm"), b"\0asm").unwrap();
        std::fs::write(
            root.join("grammar/queries/highlights.scm"),
            "(comment) @comment",
        )
        .unwrap();
        std::fs::write(outside.path().join("folds.scm"), "").unwrap();
        let language = |module: &str, highlights: &str, folds: Option<&str>| Language {
            grammar: Some(Grammar {
                module: module.into(),
                highlights: highlights.into(),
                folds: folds.map(str::to_owned),
                structure: None,
                injections: None,
            }),
            ..crate::testing::language("toml")
        };
        let check = |language: &Language| check_grammar_files(root, "acme.toml", language);

        check(&language(
            "grammar/toml.wasm",
            "grammar/queries/highlights.scm",
            None,
        ))
        .unwrap();
        check(&crate::testing::language("toml")).expect("no grammar, nothing to read");
        let refused = |language: Language, file: &str| {
            let error = check(&language).expect_err(file);
            assert_eq!(error.code, "languages.invalid-grammar", "{file}");
            assert_eq!(error.place, "plugin acme.toml, language toml");
            assert!(
                error
                    .message
                    .starts_with(&format!("`{file}` is not a file")),
                "{error}"
            );
        };
        refused(
            language(
                "grammar/missing.wasm",
                "grammar/queries/highlights.scm",
                None,
            ),
            "grammar/missing.wasm",
        );
        refused(
            language("grammar/toml.wasm", "grammar/queries", None),
            "grammar/queries",
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path().join("folds.scm"), root.join("folds.scm"))
                .unwrap();
            refused(
                language(
                    "grammar/toml.wasm",
                    "grammar/queries/highlights.scm",
                    Some("folds.scm"),
                ),
                "folds.scm",
            );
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
