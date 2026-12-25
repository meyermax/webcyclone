//! Reformat with Prettier (L8, LG-097, docs/decisions/0209): the selection or the document in front, a file or a directory
//! of the tree, by Prettier of the project and by nobody else, whatever the settings say of formatting. It tells why it
//! does not format a file. Prettier that formats by itself is one of the providers, as Reformat Code asks them.

use std::path::Path;

use super::{
    reformat_file::selection_of,
    tidy::{self, Parts, Step, Then},
};
use crate::editor::Editor;

pub const REFORMAT: &str = "editor.reformat-with-prettier";
/// The same of a file or of a directory, by the menu of the tree; the arguments are the ones of [`super::bulk`].
pub const REFORMAT_FILES: &str = "editor.reformat-files-with-prettier";

/// The provider that is Prettier, asked by its name (crates/builtin/lsp).
pub const PROVIDER: &str = "lsp.prettier-asked";

/// The code of its error for a file that it does not know, or that the project leaves out.
pub const SKIPPED: &str = "lsp.prettier-skipped";

/// What Prettier reads, with the plugins people have for it, of the files that the editor has no language for.
const EXTENSIONS: [&str; 13] = [
    "yaml",
    "yml",
    "less",
    "vue",
    "svelte",
    "astro",
    "graphql",
    "gql",
    "hbs",
    "handlebars",
    "json5",
    "mdx",
    "webmanifest",
];

/// Whether many files at once are asked about this one. Every file without a language is `plaintext`, also a picture.
pub(in crate::editor) fn may_format(language: &str, path: &str) -> bool {
    let extension = Path::new(path).extension().and_then(|it| it.to_str());
    let is_read = |extension: &str| {
        let mut known = EXTENSIONS.iter();
        known.any(|known| known.eq_ignore_ascii_case(extension))
    };
    language != "plaintext" || extension.is_some_and(is_read)
}

/// The selection, or the whole document without one.
pub(in crate::editor) fn reformat(editor: &mut Editor) {
    let Some(id) = editor.front else {
        return;
    };
    let parts = selection_of(editor, id).map_or(Parts::Whole, Parts::Selected);
    tidy::start(editor, id, vec![Step::Prettier(parts)], Then::Say, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l8_which_files_many_at_once_are_asked_about() {
        for (language, path, may) in [
            ("typescript", "a.ts", true),
            ("plaintext", ".gitlab-ci.yml", true),
            ("plaintext", "deep/a.YAML", true),
            ("plaintext", "logo.png", false),
            ("plaintext", "Makefile", false),
            ("plaintext", ".yml", false),
        ] {
            assert_eq!(may_format(language, path), may, "{path}");
        }
    }
}
