//! What each of the languages is: the names of its files, its comments, its brackets and the lexer that colors it.

use webcyclone_core::api::{
    languages::{Delimiters, Language},
    manifest::Contribution,
};

/// A language that is colored, commented and typed, without a server.
struct Known {
    /// As the other editors call it, so that a language server knows it too.
    id: &'static str,
    /// The lexer of Rune.
    lexer: &'static str,
    /// The key of its name.
    name: &'static str,
    extensions: &'static [&'static str],
    file_names: &'static [&'static str],
    comment: Option<&'static str>,
    block_comment: Option<(&'static str, &'static str)>,
    /// The brackets, which are closed as they are typed too.
    brackets: &'static [(&'static str, &'static str)],
    quotes: &'static [&'static str],
}

const ALL: &[(&str, &str)] = &[("{", "}"), ("[", "]"), ("(", ")")];
const OF_VALUES: &[(&str, &str)] = &[("{", "}"), ("[", "]")];
const BOTH_QUOTES: &[&str] = &["\"", "'"];
const EVERY_QUOTE: &[&str] = &["\"", "'", "`"];
const C_STYLE: Option<(&str, &str)> = Some(("/*", "*/"));
const TAGS: Option<(&str, &str)> = Some(("<!--", "-->"));

const NONE: Known = Known {
    id: "",
    lexer: "",
    name: "",
    extensions: &[],
    file_names: &[],
    comment: None,
    block_comment: None,
    brackets: ALL,
    quotes: BOTH_QUOTES,
};

static KNOWN: [Known; 18] = [
    Known {
        id: "yaml",
        lexer: "yaml",
        name: "editor.data.yaml",
        extensions: &["yaml", "yml"],
        file_names: &[".clang-format", ".yamllint"],
        comment: Some("#"),
        brackets: OF_VALUES,
        ..NONE
    },
    Known {
        id: "dotenv",
        lexer: "dotenv",
        name: "editor.data.dotenv",
        extensions: &["env"],
        file_names: &[
            ".env",
            ".env.ci",
            ".env.defaults",
            ".env.development",
            ".env.development.local",
            ".env.dist",
            ".env.example",
            ".env.local",
            ".env.production",
            ".env.production.local",
            ".env.sample",
            ".env.staging",
            ".env.template",
            ".env.test",
            ".env.test.local",
            ".flaskenv",
        ],
        comment: Some("#"),
        brackets: &[("{", "}")],
        ..NONE
    },
    Known {
        id: "shellscript",
        lexer: "shellscript",
        name: "editor.data.shell",
        extensions: &["sh", "bash", "zsh", "ksh", "command"],
        file_names: &[
            ".bash_aliases",
            ".bash_login",
            ".bash_logout",
            ".bash_profile",
            ".bashrc",
            ".envrc",
            ".profile",
            ".zlogin",
            ".zlogout",
            ".zprofile",
            ".zshenv",
            ".zshrc",
        ],
        comment: Some("#"),
        quotes: EVERY_QUOTE,
        ..NONE
    },
    Known {
        id: "sql",
        lexer: "sql",
        name: "editor.data.sql",
        extensions: &["sql", "ddl", "dml", "mysql", "pgsql", "psql"],
        comment: Some("--"),
        block_comment: C_STYLE,
        quotes: EVERY_QUOTE,
        ..NONE
    },
    Known {
        id: "graphql",
        lexer: "graphql",
        name: "editor.data.graphql",
        extensions: &["graphql", "gql", "graphqls"],
        comment: Some("#"),
        quotes: &["\""],
        ..NONE
    },
    Known {
        id: "prisma",
        lexer: "prisma",
        name: "editor.data.prisma",
        extensions: &["prisma"],
        comment: Some("//"),
        quotes: &["\""],
        ..NONE
    },
    Known {
        id: "toml",
        lexer: "toml",
        name: "editor.data.toml",
        extensions: &["toml"],
        file_names: &[
            "Cargo.lock",
            "Pipfile",
            "pdm.lock",
            "poetry.lock",
            "uv.lock",
        ],
        comment: Some("#"),
        brackets: OF_VALUES,
        ..NONE
    },
    Known {
        id: "xml",
        lexer: "xml",
        name: "editor.data.xml",
        extensions: &[
            "xml", "atom", "plist", "resx", "rss", "svg", "wsdl", "xhtml", "xlf", "xsd", "xsl",
            "xslt",
        ],
        block_comment: TAGS,
        brackets: &[],
        ..NONE
    },
    Known {
        id: "less",
        lexer: "less",
        name: "editor.data.less",
        extensions: &["less"],
        comment: Some("//"),
        block_comment: C_STYLE,
        ..NONE
    },
    Known {
        id: "sass",
        lexer: "sass",
        name: "editor.data.sass",
        extensions: &["sass"],
        comment: Some("//"),
        block_comment: C_STYLE,
        ..NONE
    },
    Known {
        id: "postcss",
        lexer: "postcss",
        name: "editor.data.postcss",
        extensions: &["pcss", "postcss"],
        block_comment: C_STYLE,
        ..NONE
    },
    Known {
        id: "vue",
        lexer: "vue",
        name: "editor.data.vue",
        extensions: &["vue"],
        block_comment: TAGS,
        quotes: EVERY_QUOTE,
        ..NONE
    },
    Known {
        id: "svelte",
        lexer: "svelte",
        name: "editor.data.svelte",
        extensions: &["svelte"],
        block_comment: TAGS,
        quotes: EVERY_QUOTE,
        ..NONE
    },
    Known {
        id: "astro",
        lexer: "astro",
        name: "editor.data.astro",
        extensions: &["astro"],
        block_comment: TAGS,
        quotes: EVERY_QUOTE,
        ..NONE
    },
    Known {
        id: "ini",
        lexer: "ini",
        name: "editor.data.ini",
        extensions: &["ini", "cfg"],
        file_names: &[".editorconfig", ".gitconfig", ".gitmodules", ".npmrc"],
        // The files of the names above take it as well as `#`, which the others do not have.
        comment: Some(";"),
        brackets: &[("[", "]")],
        ..NONE
    },
    Known {
        id: "properties",
        lexer: "properties",
        name: "editor.data.properties",
        extensions: &["properties", "conf"],
        comment: Some("#"),
        quotes: &[],
        ..NONE
    },
    Known {
        id: "makefile",
        lexer: "makefile",
        name: "editor.data.makefile",
        extensions: &["mk", "mak"],
        file_names: &["Makefile", "makefile", "GNUmakefile"],
        comment: Some("#"),
        ..NONE
    },
    Known {
        id: "diff",
        lexer: "diff",
        name: "editor.data.diff",
        extensions: &["diff", "patch", "rej"],
        brackets: &[],
        quotes: &[],
        ..NONE
    },
];

/// The lexer of Rune for one of them; `None` for any other language.
pub fn lexer_of(language: &str) -> Option<&'static str> {
    let known = KNOWN.iter().find(|known| known.id == language);
    known.map(|known| known.lexer)
}

pub fn contributions() -> Vec<Contribution> {
    let pair = |(open, close): (&str, &str)| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    let own = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
    let language = |known: &Known| {
        let brackets = known.brackets.iter().copied();
        let quotes = known.quotes.iter().map(|quote| (*quote, *quote));
        Language {
            id: known.id.into(),
            name_key: known.name.into(),
            extensions: own(known.extensions),
            file_names: own(known.file_names),
            comment: known.comment.map(str::to_owned),
            block_comment: known.block_comment.map(pair),
            brackets: brackets.clone().map(pair).collect(),
            auto_closing: brackets.chain(quotes).map(pair).collect(),
            grammar: None,
        }
    };
    KNOWN.iter().map(language).map(Contribution::from).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::editor::{code, data::language_of};

    const FILES: [(&str, &str); 34] = [
        ("docker-compose.yml", "yaml"),
        ("a/pnpm-lock.yaml", "yaml"),
        (".env", "dotenv"),
        ("api/.env.local", "dotenv"),
        ("prod.env", "dotenv"),
        ("deploy.sh", "shellscript"),
        (".zshrc", "shellscript"),
        ("migrations/1.sql", "sql"),
        ("schema.graphql", "graphql"),
        ("query.GQL", "graphql"),
        ("prisma/schema.prisma", "prisma"),
        ("Cargo.toml", "toml"),
        ("Cargo.lock", "toml"),
        ("pom.xml", "xml"),
        ("logo.svg", "xml"),
        ("theme.less", "less"),
        ("theme.sass", "sass"),
        ("theme.pcss", "postcss"),
        ("App.vue", "vue"),
        ("App.svelte", "svelte"),
        ("index.astro", "astro"),
        ("php.ini", "ini"),
        (".editorconfig", "ini"),
        (".npmrc", "ini"),
        ("messages.properties", "properties"),
        ("redis.conf", "properties"),
        ("Makefile", "makefile"),
        ("rules.mk", "makefile"),
        ("fix.patch", "diff"),
        // The parts beside this one, the built-in ones and none.
        ("api/Dockerfile", "dockerfile"),
        ("a.http", "http"),
        ("theme.scss", "scss"),
        ("LICENSE", "plaintext"),
        ("photo.png", "plaintext"),
    ];

    /// LG-001: the file says its language by its name, and Rune has a lexer for each of them.
    #[test]
    fn l1_lg001_the_files_beside_the_code_have_a_language_and_a_lexer() {
        for (path, language) in FILES {
            assert_eq!(language_of(path), language, "{path}");
        }
        let seen: BTreeSet<&str> = FILES.iter().map(|(_, language)| *language).collect();
        for known in &KNOWN {
            assert!(seen.contains(known.id), "{}: no file of it here", known.id);
            assert!(rune_kit::syntax::known(known.lexer), "{}", known.lexer);
            assert_eq!(code::lexer_of(known.id), Some(known.lexer));
        }
        assert_eq!(lexer_of("plaintext"), None);
    }
}
