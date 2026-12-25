//! The programs of a project that check and format its files through the [`crate::service`] (L6, L8, L46,
//! docs/decisions/0209): their packages, their settings and the languages they look at. The first of the checkers of a
//! language that the project uses is the one that checks: a project has one.

use crate::{live, prettier};

/// The languages of the style sheets.
pub(crate) const STYLES: [&str; 2] = ["css", "scss"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tool {
    Eslint,
    Stylelint,
    /// The three that projects had before ESLint: they check when a project has no ESLint.
    Standard,
    Tslint,
    Jshint,
    Prettier,
}

/// The settings of a tool.
pub(crate) struct Keys {
    /// Whether it runs.
    pub(crate) when: &'static str,
    /// Its package, when it can be named.
    pub(crate) package: Option<&'static str>,
    /// Its configuration, when it can be named.
    pub(crate) config: Option<&'static str>,
    /// The masks of its files.
    pub(crate) files: Option<&'static str>,
    /// The page of the settings.
    pub(crate) page: &'static str,
}

impl Tool {
    /// In the order of the list of the services.
    pub(crate) const ALL: [Self; 6] = [
        Self::Eslint,
        Self::Standard,
        Self::Tslint,
        Self::Jshint,
        Self::Stylelint,
        Self::Prettier,
    ];

    /// The ones that check a language, the first one first.
    pub(crate) fn of(language: &str) -> &'static [Self] {
        match language {
            "javascript" | "javascriptreact" => &[Self::Eslint, Self::Standard, Self::Jshint],
            "typescript" | "typescriptreact" => &[Self::Eslint, Self::Tslint],
            language if STYLES.contains(&language) => &[Self::Stylelint],
            _ => &[],
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Eslint => "ESLint",
            Self::Stylelint => "Stylelint",
            Self::Standard => "Standard",
            Self::Tslint => "TSLint",
            Self::Jshint => "JSHint",
            Self::Prettier => "Prettier",
        }
    }

    /// Its name for the script, its package, and the source of its problems.
    pub(crate) fn package(self) -> &'static str {
        match self {
            Self::Eslint => "eslint",
            Self::Stylelint => "stylelint",
            Self::Standard => "standard",
            Self::Tslint => "tslint",
            Self::Jshint => "jshint",
            Self::Prettier => "prettier",
        }
    }

    /// The group of the list of the services, a key of the resources.
    pub(crate) fn group(self) -> &'static str {
        match self {
            Self::Eslint => "services.eslint",
            Self::Stylelint => "services.stylelint",
            Self::Standard => "services.standard",
            Self::Tslint => "services.tslint",
            Self::Jshint => "services.jshint",
            Self::Prettier => "services.prettier",
        }
    }

    pub(crate) fn keys(self) -> Keys {
        match self {
            Self::Eslint => Keys {
                when: live::ESLINT,
                package: Some(live::PACKAGE),
                config: Some(live::CONFIG),
                files: Some(live::FILES),
                page: "eslint",
            },
            Self::Stylelint => Keys {
                when: live::STYLELINT,
                package: Some(live::STYLELINT_PACKAGE),
                config: Some(live::STYLELINT_CONFIG),
                files: Some(live::STYLELINT_FILES),
                page: "stylelint",
            },
            // They have one switch; whoever needs more has ESLint.
            Self::Standard | Self::Tslint | Self::Jshint => Keys {
                when: live::OLD_LINTERS,
                package: None,
                config: None,
                // Whoever leaves a file out for ESLint does not want another one there.
                files: Some(live::FILES),
                page: "eslint",
            },
            Self::Prettier => Keys {
                when: prettier::WHEN,
                package: Some(prettier::PACKAGE),
                config: None,
                files: Some(prettier::FILES),
                page: "prettier",
            },
        }
    }
}

/// Whether the plugin hears of the documents of a language for the checkers only: TypeScript does not know it.
pub(crate) fn is_of_styles(language: &str) -> bool {
    STYLES.contains(&language)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L46: a checker has a language, and what it has is in the list of the services.
    #[test]
    fn l46_every_tool_has_its_place() {
        let languages = [
            "javascript",
            "typescript",
            "javascriptreact",
            "typescriptreact",
            "css",
            "scss",
        ];
        for tool in Tool::ALL {
            let is_checker = languages
                .iter()
                .any(|language| Tool::of(language).contains(&tool));
            assert_eq!(is_checker, tool != Tool::Prettier, "{tool:?}");
        }
        assert!(Tool::of("markdown").is_empty());
        assert!(is_of_styles("scss") && !is_of_styles("typescript"));
    }
}
